//! Covers from the internet, for songs that have none of their own. Deezer is asked for the album and, if it
//! does not know the song, YouTube for the video. They get the name of the song and nothing else, once: what
//! they find is kept, and so is that they found nothing. Then the sound may say what the song is.
use crate::{cover::Art, listen, music, remote, song::escape, web};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        mpsc::{channel, RecvTimeoutError, Sender},
        Arc, Condvar, Mutex,
    },
    time::Duration,
};
use windows::{
    core::{h, Result, HSTRING},
    Foundation::Uri,
    Storage::Streams::{DataReader, IBuffer, UnicodeEncoding},
    Web::Http::{
        Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior, HttpCookieUsageBehavior},
        HttpClient, HttpMethod, HttpRequestMessage, HttpStatusCode, HttpStringContent,
    },
    Win32::{
        Globalization::{NormalizationKD, NormalizeString},
        System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
    },
};

/// After this long a song nobody knew may be asked for again.
const AGAIN: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const WRONG: &[u8] = b"wrong";
/// Written for a song nobody knew; another one when there is somebody new to ask.
const UNKNOWN: &[u8] = b"3";
/// Between two songs, to be a quiet guest.
const PACE: Duration = Duration::from_millis(1200);

pub enum Ask {
    /// The song that is on.
    Now(PathBuf),
    /// One with another name than before, even if it has a cover.
    Again(PathBuf),
    /// All others, the most wanted first. An empty list is the end of it.
    All(VecDeque<PathBuf>),
}
/// One thread that looks for one cover after the other and says which it found.
pub fn worker(dir: PathBuf, found: impl Fn(PathBuf) + Send + 'static) -> Sender<Ask> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let (mut todo, mut rest, mut trouble) = (VecDeque::new(), Duration::ZERO, 0);
        loop {
            let ask = if todo.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(rest) };
            let again = matches!(ask, Ok(Ask::Again(_)));
            let song = match ask {
                Ok(Ask::All(list)) => {
                    todo = list;
                    continue;
                }
                Ok(Ask::Now(song) | Ask::Again(song)) => Some(song),
                Err(RecvTimeoutError::Timeout) => todo.pop_front(),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let Some(song) = song.filter(|s| (again || wanted(&dir, s)) && crate::cover::own(s).is_none()) else {
                rest = Duration::ZERO;
                continue;
            };
            rest = PACE;
            match fetch(&dir, &song) {
                Ok(yes) => {
                    trouble = 0;
                    if yes {
                        found(song);
                    }
                }
                Err(e) => {
                    // Perhaps there is no internet. Wait longer every time, and give up in the end.
                    eprintln!("Cannot look for a cover {e}");
                    trouble += 1;
                    rest = Duration::from_secs(15 << trouble.min(5));
                    if trouble > 9 {
                        todo.clear();
                    } else if !todo.contains(&song) {
                        todo.push_back(song);
                    }
                }
            }
        }
    });
    tx
}

/// Where YouTube has the picture of a song, for those it has shown already.
static SHOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
pub fn shown(id: &str, url: &str) {
    if url.contains(".googleusercontent.com/") {
        SHOWN.lock().unwrap().get_or_insert_default().insert(id.to_owned(), url.to_owned());
    }
}
/// That picture, as large as it is ever needed.
fn shows(id: &str) -> Option<Art> {
    let url = SHOWN.lock().unwrap().as_ref()?.get(id)?.clone();
    Art::new(music::picture(&music::sized(&url, 544, 544))?)
}
/// Pictures for songs of YouTube that somebody looks at just now. They come at once, several at a time and the last
/// one that was asked for first. One that is only the picture of a video goes when the finder has a better one.
pub struct Glances(Arc<(Mutex<Seen>, Condvar)>);
#[derive(Default)]
struct Seen {
    todo: Vec<PathBuf>,
    asked: HashSet<PathBuf>,
}
impl Glances {
    pub fn new(dir: PathBuf, found: impl Fn(PathBuf) + Send + Clone + 'static) -> Glances {
        let all: Arc<(Mutex<Seen>, Condvar)> = Default::default();
        for _ in 0..4 {
            let (all, dir, found) = (all.clone(), dir.clone(), found.clone());
            std::thread::spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                loop {
                    let mut seen = all.0.lock().unwrap();
                    let song = loop {
                        match seen.todo.pop() {
                            Some(s) => break s,
                            None => seen = all.1.wait(seen).unwrap(),
                        }
                    };
                    drop(seen);
                    match glance(&dir, &song) {
                        Ok(true) => found(song),
                        Ok(false) => (),
                        Err(e) => {
                            eprintln!("No picture of a song {e}");
                            std::thread::sleep(Duration::from_secs(1));
                            // Who looks again may ask again.
                            all.0.lock().unwrap().asked.remove(&song);
                        }
                    }
                }
            });
        }
        Glances(all)
    }
    pub fn ask(&self, dir: &Path, song: &Path) {
        if web::of(song).is_none_or(|w| w.0 != web::YOUTUBE) || seen(dir, song) || fs::read(file(dir, song, "none")).is_ok_and(|b| b == WRONG) {
            return;
        }
        let mut all = self.0 .0.lock().unwrap();
        if all.asked.insert(song.into()) {
            all.todo.push(song.into());
            self.0 .1.notify_one();
        }
    }
}
fn glance(dir: &Path, song: &Path) -> Tried<bool> {
    let Some((_, id)) = web::of(song).filter(|_| !seen(dir, song)) else { return Ok(false) };
    let (art, ending) = match shows(id) {
        Some(a) => (a, "jpg"),
        None => (still(id).ok_or("it did not come")?, "still"),
    };
    fs::create_dir_all(dir)?;
    keep(dir, song, ending, &art)?;
    Ok(true)
}
fn keep(dir: &Path, song: &Path, ending: &str, art: &Art) -> io::Result<()> {
    // Two may bring the same one.
    let half = file(dir, song, &format!("{ending}.part"));
    fs::write(&half, &*art.bytes)?;
    fs::rename(half, file(dir, song, ending))
}

fn file(dir: &Path, song: &Path, ending: &str) -> PathBuf {
    dir.join(format!("{}.{ending}", remote::file_id(song)))
}
pub fn has(dir: &Path, song: &Path) -> bool {
    file(dir, song, "jpg").is_file()
}
/// The same, or at least the picture of its video.
pub fn seen(dir: &Path, song: &Path) -> bool {
    has(dir, song) || file(dir, song, "still").is_file()
}
pub fn kept(dir: &Path, song: &Path) -> Option<Art> {
    ["jpg", "still"].iter().find_map(|e| Art::new(fs::read(file(dir, song, e)).ok()?))
}
/// Whether there is a reason to ask for it.
pub fn wanted(dir: &Path, song: &Path) -> bool {
    let none = file(dir, song, "none");
    let asked = fs::read(&none).is_ok_and(|b| b == WRONG || b == UNKNOWN && fs::metadata(&none).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < AGAIN)));
    !asked && !has(dir, song)
}
/// It was the cover of something else; it does not come back.
pub fn reject(dir: &Path, song: &Path) -> io::Result<()> {
    fs::write(file(dir, song, "none"), WRONG)?;
    for ending in ["jpg", "still"] {
        match fs::remove_file(file(dir, song, ending)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => (),
        }
    }
    Ok(())
}
/// The file of a song has another name now. It keeps its cover until there is a better one, and what was
/// not found under the old name may be found under the new one.
pub fn follow(dir: &Path, old: &Path, new: &Path) {
    for ending in ["jpg", "still"] {
        let _ = fs::rename(file(dir, old, ending), file(dir, new, ending));
    }
    for s in [old, new] {
        let _ = fs::remove_file(file(dir, s, "none"));
    }
}
/// Look for it and keep it. An error means that nobody could be asked, so the next time tries again.
fn fetch(dir: &Path, song: &Path) -> Tried<bool> {
    fs::create_dir_all(dir)?;
    let name = song.file_stem().unwrap_or_default().to_string_lossy();
    let place = web::of(song);
    let mut art = match place {
        // The album is nicer, but the picture of the video is surely the right one.
        Some((web::YOUTUBE, id)) => match shows(id) {
            Some(art) => Some(art),
            None => match album(&name)? {
                Some(url) => Art::new(get(&url)?),
                None => still(id),
            },
        },
        _ => search(&name)?,
    };
    let keys = dir.parent().and_then(|d| listen::key(d).zip(listen::person(d)));
    if let (None, None, Some((key, user))) = (&art, place, keys) {
        // The name does not help; perhaps the sound does.
        if let Some((title, artist)) = listen::who(&key, &user, song)?.filter(|n| !n.1.is_empty()) {
            art = search(&format!("{artist} - {title}"))?;
        }
    }
    let Some(art) = art else {
        fs::write(file(dir, song, "none"), UNKNOWN)?;
        return Ok(false);
    };
    keep(dir, song, "jpg", &art)?;
    let _ = fs::remove_file(file(dir, song, "still"));
    Ok(true)
}
pub type Tried<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn client() -> Result<HttpClient> {
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowUI(false)?;
    filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies)?;
    let client = HttpClient::Create(&filter)?;
    client.DefaultRequestHeaders()?.TryAppendWithoutValidation(h!("User-Agent"), h!("Mozilla/5.0"))?;
    Ok(client)
}
/// The same as it is there now, and not as Windows remembers it.
pub fn fresh(url: &str) -> Result<Vec<u8>> {
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowUI(false)?;
    filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies)?;
    filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
    filter.CacheControl()?.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    let client = HttpClient::Create(&filter)?;
    client.DefaultRequestHeaders()?.TryAppendWithoutValidation(h!("User-Agent"), h!("Mozilla/5.0"))?;
    read(&client.GetBufferAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?)
}
pub fn get(url: &str) -> Result<Vec<u8>> {
    read(&client()?.GetBufferAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?)
}
/// What was asked for, but nobody waits for ever: some servers never answer.
macro_rules! soon {
    ($ask:expr) => {{
        let (ask, begun) = ($ask, std::time::Instant::now());
        while ask.Status()?.0 == 0 {
            if begun.elapsed() > PATIENCE {
                let _ = ask.Cancel();
                return Err("the server does not answer".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        ask.GetResults()?
    }};
}
const PATIENCE: Duration = Duration::from_secs(12);
/// For tests: no piece comes while the file `RUSTY_BREAK` is there, and with something in it there is no internet either.
#[cfg(debug_assertions)]
fn broken() -> Option<bool> {
    fs::metadata(std::env::var_os("RUSTY_BREAK")?).ok().map(|m| m.len() > 0)
}
#[derive(Debug)]
pub struct RateLimited(pub Duration);
impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the server answered 429")
    }
}
impl std::error::Error for RateLimited {}

fn retry_after(headers: &windows::Web::Http::Headers::HttpResponseHeaderCollection) -> Result<Duration> {
    let after = headers.RetryAfter()?;
    // Windows reports both forms of Retry-After in 100 ns ticks. Prefer the server's clock.
    let ticks = if let Ok(delta) = after.Delta() {
        delta.Value()?.Duration
    } else {
        let until = after.Date()?.Value()?.UniversalTime;
        let now = headers
            .Date()
            .and_then(|d| d.Value())
            .map_or_else(|_| 116_444_736_000_000_000 + (std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos() / 100) as i64, |date| date.UniversalTime);
        until.saturating_sub(now)
    };
    Ok(Duration::from_millis((ticks.max(0) as u64).div_ceil(10_000)))
}

/// So many bytes of a file from there on, and how many it has.
pub fn part(url: &str, from: u64, many: u64) -> Tried<(Vec<u8>, Option<u64>)> {
    #[cfg(debug_assertions)]
    if broken().is_some() {
        return Err("it is broken".into());
    }
    // Reuse healthy connections. On any early return the next attempt gets a fresh client.
    thread_local!(static CLIENT: std::cell::Cell<Option<HttpClient>> = const { std::cell::Cell::new(None) });
    let client = CLIENT.take().map_or_else(client, Ok)?;
    let ask = HttpRequestMessage::Create(&HttpMethod::Get()?, &Uri::CreateUri(&HSTRING::from(url))?)?;
    ask.Headers()?.TryAppendWithoutValidation(h!("Range"), &HSTRING::from(format!("bytes={from}-{}", from + many - 1)))?;
    let answer = soon!(client.SendRequestAsync(&ask)?);
    if answer.StatusCode()? == HttpStatusCode::TooManyRequests {
        return Err(RateLimited(answer.Headers().and_then(|h| retry_after(&h)).unwrap_or_default()).into());
    }
    if answer.StatusCode()? != HttpStatusCode::PartialContent {
        return Err(format!("the server answered {}", answer.StatusCode()?.0).into());
    }
    let whole = answer.Content()?.Headers()?.ContentRange()?.Length().and_then(|l| l.Value()).ok();
    let bytes = read(&soon!(answer.Content()?.ReadAsBufferAsync()?))?;
    if bytes.is_empty() || whole.is_some_and(|size| bytes.len() as u64 != many.min(size.saturating_sub(from))) {
        return Err("the server sent an incomplete piece".into());
    }
    CLIENT.set(Some(client));
    Ok((bytes, whole))
}
/// Whether there is an internet to ask.
pub fn connected() -> bool {
    #[cfg(debug_assertions)]
    if broken() == Some(true) {
        return false;
    }
    use windows::Networking::Connectivity::{NetworkConnectivityLevel as Level, NetworkInformation};
    let level = NetworkInformation::GetInternetConnectionProfile().and_then(|p| p.GetNetworkConnectivityLevel());
    level.is_ok_and(|l| l != Level::None && l != Level::LocalAccess)
}
/// Send a form. What comes back may be a refusal, which says why.
pub fn post(url: &str, form: &str) -> Result<Vec<u8>> {
    send(url, form, h!("application/x-www-form-urlencoded"))
}
pub fn post_json(url: &str, body: &Value) -> Tried<Value> {
    Ok(serde_json::from_slice(&send(url, &body.to_string(), h!("application/json"))?)?)
}
fn send(url: &str, body: &str, kind: &HSTRING) -> Result<Vec<u8>> {
    let body = HttpStringContent::CreateFromStringWithEncodingAndMediaType(&HSTRING::from(body), UnicodeEncoding::Utf8, kind)?;
    let answer = client()?.PostAsync(&Uri::CreateUri(&HSTRING::from(url))?, &body)?.join()?;
    read(&answer.Content()?.ReadAsBufferAsync()?.join()?)
}
fn read(buffer: &IBuffer) -> Result<Vec<u8>> {
    let mut bytes = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}
fn search(name: &str) -> Tried<Option<Art>> {
    let (name, video) = said(name);
    // Some downloaders leave the number of the video in the name.
    if let Some(art) = video.and_then(still) {
        return Ok(Some(art));
    }
    if let Some(url) = album(name)? {
        return Ok(Some(Art::new(get(&url)?).ok_or("not a picture")?));
    }
    Ok(clip(name)?.and_then(|id| still(&id)))
}
/// Where the cover of the album is, if one of the answers is surely this song.
fn album(name: &str) -> Tried<Option<String>> {
    for q in queries(name) {
        let found: Value = serde_json::from_slice(&get(&format!("https://api.deezer.com/search?limit=15&q={}", escape(&q)))?)?;
        let songs = found["data"].as_array().ok_or("no answer")?;
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let best = songs.iter().filter_map(|s| Some((extra(name, &text(&s["title"]), &text(&s["artist"]["name"]))?, s))).min_by_key(|b| b.0);
        if let Some(url) = best.map(|b| text(&b.1["album"]["cover_big"])).filter(|u| picture(u)) {
            return Ok(Some(url));
        }
    }
    Ok(None)
}
/// The number of the video that has the same name.
fn clip(name: &str) -> Tried<Option<String>> {
    other(name, "")
}
/// The same, but not this one.
pub fn other(name: &str, but: &str) -> Tried<Option<String>> {
    let q = words(name).join(" ");
    if q.is_empty() {
        return Ok(None);
    }
    Ok(results(&q)?.into_iter().filter(|c| c.0 != but).map(|(id, title)| (alike(name, &title), id)).filter(|c| c.0 >= 0.6).max_by(|a, b| a.0.total_cmp(&b.0)).map(|c| c.1))
}
fn results(q: &str) -> Tried<Vec<(String, String)>> {
    let page = String::from_utf8_lossy(&get(&format!("https://www.youtube.com/results?hl=en&search_query={}", escape(q)))?).into_owned();
    if !page.contains("ytInitialData") {
        return Err("another page than expected".into());
    }
    Ok(clips(&page))
}
/// The videos YouTube has for these words, the best one first.
pub fn videos(q: &str) -> Tried<Vec<(String, String)>> {
    results(q).map(|mut all| {
        all.reverse();
        all
    })
}
/// Number and title of every video on a page of results. Of equal ones the first shall win, so they are turned around.
fn clips(page: &str) -> Vec<(String, String)> {
    let mut all: Vec<_> = page
        .split("\"videoRenderer\":{\"videoId\":\"")
        .skip(1)
        .filter_map(|v| {
            let id = v.get(..11).filter(|i| number(i))?;
            let title = v.split_once("\"title\":{\"runs\":[{\"text\":")?.1;
            Some((id.to_owned(), serde_json::Deserializer::from_str(title).into_iter::<String>().next()?.ok()?))
        })
        .collect();
    all.reverse();
    all
}
/// Whether YouTube itself calls a video music, and how many seconds it has. `None`: it does not say.
pub fn music(id: &str) -> Tried<Option<(bool, u32)>> {
    let page = String::from_utf8_lossy(&get(&format!("https://www.youtube.com/watch?hl=en&v={id}"))?).into_owned();
    Ok(category(&page))
}
fn category(page: &str) -> Option<(bool, u32)> {
    let text = |k: &str| page.split_once(k)?.1.split('"').next();
    Some((text("\"category\":\"")? == "Music", text("\"lengthSeconds\":\"")?.parse().ok()?))
}
/// How many like a video, and how often it was played. Some do not show the first.
pub fn counts(id: &str) -> Tried<crate::facts::Counts> {
    let page = String::from_utf8_lossy(&get(&format!("https://www.youtube.com/watch?hl=en&v={id}"))?).into_owned();
    Some(counted(&page, id)).filter(|c| c.any()).ok_or_else(|| "YouTube does not say it".into())
}
fn counted(page: &str, id: &str) -> crate::facts::Counts {
    let number = |k: &str| page.split_once(k)?.1.split('"').next()?.parse().ok();
    crate::facts::Counts { likes: number(&format!("\"externalVideoId\":\"{id}\",\"likeCount\":\"")), plays: number("\"viewCount\":\"") }
}
/// The number of the video that has this song.
pub fn whole(name: &str) -> Tried<Option<String>> {
    clip(name)
}
/// What a song behind a link is called: `Artist - Title`.
pub fn title_of(service: &str, id: &str) -> Tried<String> {
    if service == web::SPOTIFY {
        let page = String::from_utf8_lossy(&get(&format!("https://open.spotify.com/track/{id}"))?).into_owned();
        let title = page.split_once("<title").and_then(|t| t.1.split_once('>')).and_then(|t| t.1.split_once("</title>")).ok_or("no title")?.0;
        let title = [("&#x27;", "'"), ("&#39;", "'"), ("&quot;", "\""), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")].iter().fold(title.to_owned(), |t, (a, b)| t.replace(a, b));
        return Some(web::title(&title)).filter(|t| t.contains(" - ")).ok_or_else(|| "no such song".into());
    }
    let link = escape(&format!("https://www.youtube.com/watch?v={id}"));
    let about: Value = serde_json::from_slice(&get(&format!("https://www.youtube.com/oembed?format=json&url={link}"))?)?;
    let (title, by) = (about["title"].as_str().ok_or("no such video")?, about["author_name"].as_str().unwrap_or_default());
    // These channels are made by YouTube, one for every artist.
    Ok(match by.strip_suffix(" - Topic") {
        Some(artist) => format!("{artist} - {title}"),
        None => title.to_owned(),
    })
}
fn number(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
/// The picture of a video: the large one, or the one that they all have.
fn still(id: &str) -> Option<Art> {
    ["hq720", "mqdefault"].iter().find_map(|size| Art::new(get(&format!("https://i.ytimg.com/vi/{id}/{size}.jpg")).ok()?))
}
fn picture(url: &str) -> bool {
    // Two slashes are an album without a picture.
    url.strip_prefix("https://").is_some_and(|u| !u.contains("//") && u.split('/').next().is_some_and(|host| host.ends_with(".dzcdn.net")))
}
/// A name without what a downloader wrote around it, and the number of the video if it is in there.
pub fn said(name: &str) -> (&str, Option<&str>) {
    let name = name.strip_prefix("y2mate.com").map_or(name, |n| n.trim_start_matches([' ', '-']));
    if let Some((rest, id)) = name.trim_end().strip_suffix(']').and_then(|n| n.rsplit_once('[')).filter(|(_, i)| number(i) && i.bytes().any(|b| b.is_ascii_digit() || b == b'_')) {
        return (rest, Some(id));
    }
    let at = name.len().saturating_sub(12);
    if let Some(id) = name.get(at..).and_then(|e| e.strip_prefix('_')).filter(|i| number(i)) {
        let has = |f: fn(&u8) -> bool| id.as_bytes().iter().any(f);
        if has(u8::is_ascii_digit) && has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) {
            return (&name[..at], Some(id));
        }
    }
    let end = name.trim_end();
    let copy = end.strip_suffix(')').and_then(|n| n.rsplit_once('(')).filter(|(_, n)| n.trim_end_matches(" kbps").bytes().all(|b| b.is_ascii_digit()) && (n.len() == 1 || n.ends_with("kbps")));
    (copy.map_or(end, |c| c.0), None)
}
/// How much of two names is the same, from 0 to 1. Part 5 is never part 6.
fn alike(a: &str, b: &str) -> f32 {
    let set = |s: &str| words(s).into_iter().filter(|w| !noise(w)).collect::<HashSet<_>>();
    let (a, b) = (set(a), set(b));
    let parts = |s: &HashSet<String>| s.iter().filter(|w| w.len() < 3 && w.bytes().all(|b| b.is_ascii_digit())).cloned().collect::<HashSet<_>>();
    let both = a.intersection(&b).count();
    if both < 2 || parts(&a) != parts(&b) {
        return 0.0;
    }
    both as f32 / a.union(&b).count() as f32
}

/// Words that say something about the file, not about the song.
const NOISE: &str =
    " lyrics lyric letra official video audio music song hd hq 4k mv kbps visualizer visualiser clip explicit clean version remaster remastered full prod by ft feat featuring with and the a an x ";
pub fn noise(w: &str) -> bool {
    NOISE.contains(&format!(" {w} "))
}
/// Small letters without accents, so that everybody's spelling is the same.
pub fn words(s: &str) -> Vec<String> {
    let s: Vec<u16> = s.chars().filter(|c| !"'’`".contains(*c)).collect::<String>().encode_utf16().collect();
    let mut apart = vec![0; s.len() * 4 + 16];
    let n = unsafe { NormalizeString(NormalizationKD, &s, Some(&mut apart)) };
    let s = if n > 0 { &apart[..n as usize] } else { &s[..] };
    let marks = |c: &char| matches!(*c as u32, 0x300..=0x36f | 0x64b..=0x65f);
    let s: String = String::from_utf16_lossy(s).chars().filter(|c| !marks(c)).flat_map(char::to_lowercase).filter(|c| !marks(c)).map(|c| if c == 'ı' { 'i' } else { c }).collect();
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}
/// All of the name, then only what is left without guests and remarks.
pub fn queries(name: &str) -> Vec<String> {
    let of = |s: &str| words(s).into_iter().filter(|w| !["official", "lyrics", "lyric", "video", "audio", "hd", "hq", "4k", "kbps"].contains(&w.as_str())).collect::<Vec<_>>().join(" ");
    let lower = name.to_ascii_lowercase();
    // Lowering ASCII keeps every place where it was.
    let end = ["(", "[", " ft ", " ft. ", " feat ", " feat. ", " official ", " lyrics"].iter().filter_map(|m| lower.find(m)).filter(|i| *i > 0).min().unwrap_or(name.len());
    let mut all = vec![of(name), of(&name[..end])];
    all.dedup();
    all.retain(|q| !q.is_empty());
    all
}
/// How many words a song that was found has too many, or `None` if it is another one: its title and its
/// artist must both be in the name, and the name must not say much else.
pub fn extra(name: &str, title: &str, artist: &str) -> Option<usize> {
    let set = |s: &str| words(s).into_iter().collect::<HashSet<_>>();
    let core = title.split(['(', '[']).next().filter(|t| !words(t).is_empty()).unwrap_or(title);
    let first = artist.split([',', '&']).next().unwrap_or(artist);
    let (mine, core, first) = (set(name), set(core), set(first));
    if core.is_empty() || first.is_empty() || !core.is_subset(&mine) || !first.is_subset(&mine) || core.union(&first).count() < 2 {
        return None;
    }
    let theirs: HashSet<_> = set(title).union(&set(artist)).cloned().collect();
    let left = mine.iter().filter(|w| !theirs.contains(*w) && !noise(w)).count();
    (left <= mine.intersection(&theirs).count()).then(|| set(title).iter().filter(|w| !mine.contains(*w) && !noise(w)).count())
}

#[cfg(test)]
mod tests {
    #[test]
    fn retry_after_accepts_seconds_and_server_dates() {
        use super::*;
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for value in ["180", "Wed, 21 Oct 2015 07:31:00 GMT"] {
            let response = windows::Web::Http::HttpResponseMessage::new().unwrap();
            let headers = response.Headers().unwrap();
            headers.TryAppendWithoutValidation(h!("Date"), h!("Wed, 21 Oct 2015 07:28:00 GMT")).unwrap();
            headers.TryAppendWithoutValidation(h!("Retry-After"), &HSTRING::from(value)).unwrap();
            assert_eq!(retry_after(&headers).unwrap(), Duration::from_secs(180));
        }
    }

    #[test]
    fn a_page_says_how_many_like_it() {
        let page = r#""viewCount":"3295522871","x":{"externalVideoId":"other","likeCount":"5"},"externalVideoId":"YQHsXMglC9A","likeCount":"19420411"}"#;
        let c = super::counted(page, "YQHsXMglC9A");
        assert_eq!((c.likes, c.plays), (Some(19420411), Some(3295522871)));
        assert!(!super::counted("Before you continue", "a").any());
    }
    #[test]
    fn a_page_says_whether_it_is_music() {
        assert_eq!(super::category(r#"{"lengthSeconds":"212","x":1,"category":"Music","y":"category"}"#), Some((true, 212)));
        assert_eq!(super::category(r#""category":"Gaming" "lengthSeconds":"9""#), Some((false, 9)));
        assert_eq!(super::category("Before you continue"), None);
    }
    use super::*;
    #[test]
    fn only_the_song_itself_will_do() {
        assert_eq!(extra("Alan Walker  Lily ft K391 Official Video", "Lily", "Alan Walker, K-391 & Emelie Hollow"), Some(0));
        assert_eq!(extra("Taylor Swift - Blank Space", "Blank Space (Voice Memo)", "Taylor Swift"), Some(2));
        assert_eq!(extra("Justin Bieber - What Do You Mean_", "What Do You Mean?", "Justin Bieber"), Some(0));
        assert_eq!(extra("Beyoncé - Déjà Vu", "Deja Vu", "Beyonce"), Some(0));
        assert_eq!(extra("My Baby Love song popular music in YouTube", "Baby (feat. Ludacris)", "Justin Bieber"), None);
        assert_eq!(extra("FloyyMenor - GATA ONLY ft. Cris MJ", "QUE LE DÉ", "NES & Cris MJ"), None);
        assert_eq!(extra("one two three four five six Baby Love", "Love", "Baby"), None);
        assert_eq!(extra("Hello", "Hello", "Hello"), None);
        assert_eq!(extra("Adele - Hello", "Hello", ""), None);
    }
    #[test]
    fn what_is_asked() {
        assert_eq!(queries("Serena_Safari (Official Video)"), ["serena safari"]);
        assert_eq!(queries("A - B ft. C [HD]"), ["a b ft c", "a b"]);
        assert!(queries("(!)").is_empty());
        assert!(picture("https://cdn-images.dzcdn.net/images/cover/ab/500x500.jpg"));
        assert!(!picture("https://cdn-images.dzcdn.net/images/cover//500x500.jpg"));
        assert!(!picture("http://a.dzcdn.net/a.jpg") && !picture("https://example.com/.dzcdn.net/a.jpg"));
    }
    #[test]
    fn a_video_with_the_same_name() {
        assert_eq!(said("y2mate.com - بدر العزي  كلمني (1)"), ("بدر العزي  كلمني ", None));
        assert_eq!(said("A - B_M3sxUE4eIac"), ("A - B", Some("M3sxUE4eIac")));
        assert_eq!(said("Wasi واسي (192 kbps)"), ("Wasi واسي ", None));
        assert_eq!(said("A - B [ATv_PvyMh4s]"), ("A - B ", Some("ATv_PvyMh4s")));
        assert_eq!(said("سورة"), ("سورة", None));
        assert_eq!(said("Song_understands"), ("Song_understands", None));
        assert_eq!(alike("خواطر 6  أغنية الشارة", "خواطر 6 | اغنية الشارة"), 1.0);
        assert_eq!(alike("خواطر 5 أغنية الشارة", "خواطر 6 أغنية الشارة"), 0.0);
        assert!(alike("One Two Three", "One Two Four Five Six") < 0.6 && alike("Hello", "Hello") == 0.0);
        let page = r#"x"videoRenderer":{"videoId":"M3sxUE4eIac","a":1,"title":{"runs":[{"text":"A \"b\" \u0026 c"}]}},"videoRenderer":{"videoId":"bad"}"#;
        assert_eq!(clips(page), [("M3sxUE4eIac".to_owned(), "A \"b\" & c".to_owned())]);
    }
    #[test]
    fn it_is_asked_once_and_a_wrong_one_stays_away() {
        let dir = std::env::temp_dir().join(format!("rusty-online-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (Path::new("A - B.mp3"), Path::new("A - C.mp3"));
        assert!(wanted(&dir, a));
        fs::write(file(&dir, a, "jpg"), [0xff, 0xd8, 0xff, 0]).unwrap();
        assert!(!wanted(&dir, a) && kept(&dir, a).is_some());
        follow(&dir, a, b);
        assert!(wanted(&dir, a) && has(&dir, b));
        fs::write(file(&dir, a, "none"), UNKNOWN).unwrap();
        follow(&dir, a, Path::new("A - D.mp3"));
        assert!(wanted(&dir, a) && wanted(&dir, Path::new("A - D.mp3")), "another name, another chance");
        reject(&dir, b).unwrap();
        assert!(!wanted(&dir, b) && kept(&dir, b).is_none());
        fs::write(file(&dir, a, "none"), "").unwrap();
        assert!(wanted(&dir, a), "there is somebody new to ask");
        fs::write(file(&dir, a, "none"), UNKNOWN).unwrap();
        assert!(!wanted(&dir, a));
        fs::remove_dir_all(dir).unwrap();
    }
    /// `RUSTY_NAMES` is a file with a name on every line.
    #[test]
    #[ignore = "asks the internet"]
    fn who_is_found() {
        for name in fs::read_to_string(std::env::var("RUSTY_NAMES").unwrap()).unwrap().lines() {
            println!("{name} -> {:?}", search(name).map(|a| a.map(|a| a.bytes.len())));
            std::thread::sleep(Duration::from_millis(700));
        }
    }
}
