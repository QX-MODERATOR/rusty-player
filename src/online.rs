//! Covers from the internet, for songs that have none of their own. Deezer is asked for the album. It
//! gets the name of the song and nothing else, once: what it finds is kept, and so is that it found nothing. Then the sound may say what the song is.
use crate::{cover::Art, listen, remote, song::escape};
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{channel, RecvTimeoutError, Sender},
    time::Duration,
};
use windows::{
    core::{h, Result, HSTRING},
    Foundation::Uri,
    Storage::Streams::{DataReader, IBuffer, UnicodeEncoding},
    Web::Http::{
        Filters::{HttpBaseProtocolFilter, HttpCookieUsageBehavior},
        HttpClient, HttpStringContent,
    },
    Win32::Globalization::{NormalizationKD, NormalizeString},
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

fn file(dir: &Path, song: &Path, ending: &str) -> PathBuf {
    dir.join(format!("{}.{ending}", remote::file_id(song)))
}
pub fn has(dir: &Path, song: &Path) -> bool {
    file(dir, song, "jpg").is_file()
}
pub fn kept(dir: &Path, song: &Path) -> Option<Art> {
    Art::new(fs::read(file(dir, song, "jpg")).ok()?)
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
    fs::remove_file(file(dir, song, "jpg"))
}
/// The file of a song has another name now. It keeps its cover until there is a better one, and what was
/// not found under the old name may be found under the new one.
pub fn follow(dir: &Path, old: &Path, new: &Path) {
    let _ = fs::rename(file(dir, old, "jpg"), file(dir, new, "jpg"));
    for s in [old, new] {
        let _ = fs::remove_file(file(dir, s, "none"));
    }
}
/// Look for it and keep it. An error means that nobody could be asked, so the next time tries again.
fn fetch(dir: &Path, song: &Path) -> Tried<bool> {
    fs::create_dir_all(dir)?;
    let name = song.file_stem().unwrap_or_default().to_string_lossy();
    let mut art = search(&name)?;
    if let (None, Some(key)) = (&art, dir.parent().and_then(listen::key)) {
        // The name does not help; perhaps the sound does.
        if let Some((title, artist)) = listen::who(&key, song)?.filter(|n| !n.1.is_empty()) {
            art = search(&format!("{artist} - {title}"))?;
        }
    }
    let Some(art) = art else {
        fs::write(file(dir, song, "none"), UNKNOWN)?;
        return Ok(false);
    };
    let half = file(dir, song, "part");
    fs::write(&half, &*art.bytes)?;
    fs::rename(half, file(dir, song, "jpg"))?;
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
pub fn get(url: &str) -> Result<Vec<u8>> {
    read(&client()?.GetBufferAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?)
}
/// Send a form. What comes back may be a refusal, which says why.
pub fn post(url: &str, form: &str) -> Result<Vec<u8>> {
    let body = HttpStringContent::CreateFromStringWithEncodingAndMediaType(&HSTRING::from(form), UnicodeEncoding::Utf8, h!("application/x-www-form-urlencoded"))?;
    let answer = client()?.PostAsync(&Uri::CreateUri(&HSTRING::from(url))?, &body)?.join()?;
    read(&answer.Content()?.ReadAsBufferAsync()?.join()?)
}
fn read(buffer: &IBuffer) -> Result<Vec<u8>> {
    let mut bytes = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}
fn search(name: &str) -> Tried<Option<Art>> {
    match album(said(name))? {
        Some(url) => Ok(Some(Art::new(get(&url)?).ok_or("not a picture")?)),
        None => Ok(None),
    }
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
/// The number of a video at YouTube.
fn number(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn picture(url: &str) -> bool {
    // Two slashes are an album without a picture.
    url.strip_prefix("https://").is_some_and(|u| !u.contains("//") && u.split('/').next().is_some_and(|host| host.ends_with(".dzcdn.net")))
}
/// A name without what a downloader wrote around it or the number of the video.
pub fn said(name: &str) -> &str {
    let name = name.strip_prefix("y2mate.com").map_or(name, |n| n.trim_start_matches([' ', '-']));
    if let Some((rest, _)) = name.trim_end().strip_suffix(']').and_then(|n| n.rsplit_once('[')).filter(|(_, i)| number(i) && i.bytes().any(|b| b.is_ascii_digit() || b == b'_')) {
        return rest;
    }
    let at = name.len().saturating_sub(12);
    if let Some(id) = name.get(at..).and_then(|e| e.strip_prefix('_')).filter(|i| number(i)) {
        let has = |f: fn(&u8) -> bool| id.as_bytes().iter().any(f);
        if has(u8::is_ascii_digit) && has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) {
            return &name[..at];
        }
    }
    let end = name.trim_end();
    let copy = end.strip_suffix(')').and_then(|n| n.rsplit_once('(')).filter(|(_, n)| n.trim_end_matches(" kbps").bytes().all(|b| b.is_ascii_digit()) && (n.len() == 1 || n.ends_with("kbps")));
    copy.map_or(end, |c| c.0)
}
/// Words that say something about the file, not about the song.
const NOISE: &str =
    " lyrics lyric letra official video audio music song hd hq 4k mv kbps visualizer visualiser clip explicit clean version remaster remastered full prod by ft feat featuring with and the a an x ";
fn noise(w: &str) -> bool {
    NOISE.contains(&format!(" {w} "))
}
/// Small letters without accents, so that everybody's spelling is the same.
fn words(s: &str) -> Vec<String> {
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
    fn what_downloaders_wrote_goes() {
        assert_eq!(said("y2mate.com - بدر العزي  كلمني (1)"), "بدر العزي  كلمني ");
        assert_eq!(said("A - B_M3sxUE4eIac"), "A - B");
        assert_eq!(said("Wasi واسي (192 kbps)"), "Wasi واسي ");
        assert_eq!(said("A - B [ATv_PvyMh4s]"), "A - B ");
        assert_eq!(said("سورة"), "سورة");
        assert_eq!(said("Song_understands"), "Song_understands");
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
