//! The sound of songs at YouTube, without a page. `yt-dlp` knows where it is; it is fetched once, looked at
//! for a new version every few days, and lies in the folder `tools`. When YouTube asks for a riddle to be
//! solved, `QuickJS` is fetched to solve it. The sound itself is read piece by piece while it plays.
use crate::{online, sound};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant, SystemTime},
};
use symphonia::core::io::MediaSource;
use windows::Win32::System::{
    Com::{CoInitializeEx, COINIT_MULTITHREADED},
    Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW},
};

type Tried<T> = Result<T, Box<dyn std::error::Error>>;

struct Tool {
    repo: &'static str,
    asset: &'static str,
    file: &'static str,
}
const FINDER: Tool = Tool { repo: "yt-dlp/yt-dlp", asset: "yt-dlp.exe", file: "yt-dlp.exe" };
const SOLVER: Tool = Tool { repo: "quickjs-ng/quickjs", asset: "qjs-windows-x86_64.exe", file: "qjs.exe" };
const STALE: Duration = Duration::from_secs(3 * 24 * 60 * 60);
/// One at a time, or two songs would fetch it twice.
static FETCHING: Mutex<()> = Mutex::new(());

impl Tool {
    /// Where it is, fetched if it is not there. `anew`: look for a new version now.
    fn path(&self, dir: &Path, anew: bool) -> Tried<PathBuf> {
        let _one = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
        let to = dir.join("tools").join(self.file);
        let sum = to.with_extension("sum");
        let age = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
        let have = to.exists();
        if have && age(&sum).is_some_and(|a| a < if anew { Duration::from_secs(3600) } else { STALE }) {
            return Ok(to);
        }
        match self.fetch(&to, &sum) {
            // The old one may still do.
            Err(e) if have => eprintln!("No new {} {e}", self.file),
            r => r?,
        }
        Ok(to)
    }
    fn fetch(&self, to: &Path, kept: &Path) -> Tried<()> {
        let v: Value = serde_json::from_slice(&online::fresh(&format!("https://api.github.com/repos/{}/releases/latest", self.repo))?)?;
        let (url, sum) = asset(&v, self.repo, self.asset).ok_or("the release is not as expected")?;
        fs::create_dir_all(to.parent().ok_or("no folder")?)?;
        if !to.exists() || fs::read_to_string(kept).ok().as_deref() != Some(&sum) {
            let bytes = online::fresh(&url)?;
            if crate::update::sum(&bytes) != sum {
                return Err("What arrived is not what was published".into());
            }
            let half = to.with_extension("part");
            fs::write(&half, bytes)?;
            fs::rename(half, to)?;
        }
        Ok(fs::write(kept, sum)?)
    }
}
fn asset(v: &Value, repo: &str, name: &str) -> Option<(String, String)> {
    let a = v["assets"].as_array()?.iter().find(|a| a["name"] == name)?;
    let (url, sum) = (a["browser_download_url"].as_str()?, a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase());
    (url.starts_with(&format!("https://github.com/{repo}/releases/download/")) && sum.len() == 64).then(|| (url.into(), sum))
}

#[derive(Clone, Debug, PartialEq)]
struct Place {
    url: String,
    size: u64,
    length: f64,
}
fn place(line: &str) -> Option<Place> {
    let mut p = line.trim().splitn(3, ' ');
    let (size, length, url) = (p.next()?, p.next()?, p.next()?);
    let host = url.strip_prefix("https://")?.split('/').next()?;
    host.ends_with(".googlevideo.com").then(|| Place { url: url.into(), size: size.parse().unwrap_or(0), length: length.parse().unwrap_or(0.0) })
}
/// It takes three seconds, or a little more on a slow line.
const PATIENCE: Duration = Duration::from_secs(30);
fn ask(tool: &Path, solver: Option<&Path>, id: &str) -> Tried<Place> {
    let mut c = Command::new(tool);
    c.args(["--ignore-config", "--no-playlist", "--no-warnings", "--no-js-runtimes", "--socket-timeout", "15"]);
    if let Some(s) = solver {
        c.arg("--js-runtimes").arg(format!("quickjs:{}", s.display()));
    }
    // Only kinds that `sound` can read. The last one, a video, is often refused, so it is only taken if nothing helps.
    let kinds = if solver.is_some() { "140/bestaudio[ext=m4a]/best[ext=mp4][acodec^=mp4a]" } else { "140/bestaudio[ext=m4a]" };
    c.args(["-f", kinds, "--print", "%(filesize,filesize_approx)s %(duration)s %(url)s"]);
    c.arg("--").arg(format!("https://www.youtube.com/watch?v={id}"));
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0).spawn()?;
    let all = |from: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut b = vec![];
            let _ = from.map(|mut f| f.read_to_end(&mut b));
            String::from_utf8_lossy(&b).into_owned()
        })
    };
    let out = all(child.stdout.take().map(|o| Box::new(o) as _));
    let bad = all(child.stderr.take().map(|o| Box::new(o) as _));
    let begun = Instant::now();
    while child.try_wait()?.is_none() {
        if begun.elapsed() > PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            return Err("YouTube does not answer".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    let (out, bad) = (out.join().unwrap_or_default(), bad.join().unwrap_or_default());
    out.lines().find_map(place).ok_or_else(|| why(&bad).into())
}
/// What went wrong, in a few words.
fn why(said: &str) -> String {
    let line = said.lines().rfind(|l| l.starts_with("ERROR")).unwrap_or("YouTube did not answer");
    let l = line.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| l.contains(w));
    if has(&["not a bot", "429"]) {
        "YouTube does not answer this PC just now"
    } else if has(&["age", "sign in"]) {
        "YouTube asks for an account for this one"
    } else if has(&["country"]) {
        "This video is not available in this country"
    } else if has(&["private", "unavailable", "removed", "terminated"]) {
        "This video is not available"
    } else {
        eprintln!("{line}");
        "YouTube did not give the sound of this one"
    }
    .into()
}

/// Addresses are good for some hours.
type Known = HashMap<String, (Place, Instant)>;
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
const GOOD: Duration = Duration::from_secs(4 * 60 * 60);
fn known<T>(f: impl FnOnce(&mut Known) -> T) -> T {
    f(KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}
#[cfg(test)]
pub fn forget() {
    known(|k| k.clear());
    planned().ready.clear();
}
/// Where the sound is. `solve`: ask with everything there is, because it was refused before.
fn find(dir: &Path, id: &str, solve: bool) -> Tried<Place> {
    if let Some(p) = known(|k| k.get(id).filter(|p| p.1.elapsed() < GOOD).map(|p| p.0.clone())) {
        return Ok(p);
    }
    // Most songs come without a riddle, and much sooner.
    let tool = FINDER.path(dir, false)?;
    let easy = if solve { Err("".into()) } else { ask(&tool, None, id) };
    let p = easy.or_else(|first: Box<dyn std::error::Error>| {
        if first.to_string().contains("not available") {
            return Err(first);
        }
        // Perhaps YouTube changed something, and the new version knows it.
        ask(&FINDER.path(dir, true)?, Some(&SOLVER.path(dir, false)?), id)
    })?;
    known(|k| {
        k.retain(|_, p| p.1.elapsed() < GOOD);
        k.insert(id.into(), (p.clone(), Instant::now()))
    });
    Ok(p)
}
/// The number of the video with a song that is only known by name.
pub fn same(name: &str) -> Tried<String> {
    static SAME: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let all = || SAME.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(id) = all().get_or_insert_default().get(name) {
        return Ok(id.clone());
    }
    let id = online::whole(name)?.ok_or("YouTube does not have this song")?;
    all().get_or_insert_default().insert(name.into(), id.clone());
    Ok(id)
}

/// Its place, how large it is, and its first piece: with these it begins at once.
type Start = (Place, u64, Vec<u8>);
/// Songs that may come soon, the first one first, and those that are ready.
struct Plan {
    wanted: Vec<PathBuf>,
    busy: Option<String>,
    runs: bool,
    ready: Vec<(String, Start, Instant)>,
}
static PLAN: (Mutex<Plan>, Condvar) = (Mutex::new(Plan { wanted: vec![], busy: None, runs: false, ready: vec![] }), Condvar::new());
const READY: usize = 8;
fn planned() -> std::sync::MutexGuard<'static, Plan> {
    PLAN.0.lock().unwrap_or_else(|e| e.into_inner())
}
/// Make these ready, one after the other, and forget what else was wanted. `first`: they only come before the others.
pub fn plan(dir: &Path, songs: Vec<PathBuf>, first: bool) {
    let mut p = planned();
    if first {
        let rest = std::mem::replace(&mut p.wanted, songs);
        p.wanted.extend(rest);
    } else {
        p.wanted = songs;
    }
    if p.runs || p.wanted.is_empty() {
        return;
    }
    p.runs = true;
    let dir = dir.to_owned();
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        loop {
            let song = {
                let mut p = planned();
                p.ready.retain(|r| r.2.elapsed() < GOOD);
                if p.wanted.is_empty() {
                    p.runs = false;
                    return;
                }
                p.wanted.remove(0)
            };
            if let Err(e) = prepare(&dir, &song) {
                eprintln!("The next song {e}");
            }
        }
    });
}
fn prepare(dir: &Path, song: &Path) -> Tried<()> {
    if crate::keep::file(dir, song).is_some() {
        return Ok(());
    }
    let id = crate::keep::video(song)?;
    {
        let mut p = planned();
        if p.ready.iter().any(|r| r.0 == id) {
            return Ok(());
        }
        p.busy = Some(id.clone());
    }
    let done = good(dir, &id);
    let mut p = planned();
    p.busy = None;
    PLAN.1.notify_all();
    let start = done?;
    if p.ready.len() >= READY {
        p.ready.remove(0);
    }
    p.ready.push((id, start, Instant::now()));
    Ok(())
}
/// What was made ready. If that is just being done, it is waited for.
fn ready(id: &str) -> Option<Start> {
    let mut p = planned();
    while p.busy.as_deref() == Some(id) {
        p = PLAN.1.wait(p).unwrap_or_else(|e| e.into_inner());
    }
    p.ready.iter().find(|r| r.0 == id && r.2.elapsed() < GOOD).map(|r| r.1.clone())
}
/// Twice, as the server refuses a piece now and then.
fn part(url: &str, from: u64, many: u64) -> Tried<(Vec<u8>, Option<u64>)> {
    online::part(url, from, many).or_else(|_| {
        thread::sleep(Duration::from_millis(300));
        online::part(url, from, many)
    })
}
/// An address that works, how large the file is, and its first piece. YouTube has some that only give the first
/// minute, about one in six, so the end is asked for as well; a new one is most likely good.
fn good(dir: &Path, id: &str) -> Tried<Start> {
    let once = |solve: bool| -> Tried<_> {
        let p = find(dir, id, solve)?;
        let whole = || -> Tried<_> {
            let (first, all) = part(&p.url, 0, PIECE)?;
            let size = all.unwrap_or(p.size);
            if size == 0 {
                return Err("YouTube did not say how long it is".into());
            }
            if size > PIECE {
                part(&p.url, size - 1000, 1000)?;
            }
            Ok((size, first))
        };
        match whole() {
            Ok((size, first)) => Ok((p, size, first)),
            Err(e) => {
                known(|k| k.remove(id));
                Err(e)
            }
        }
    };
    let mut last = None;
    for solve in [false, false, false, true] {
        match once(solve) {
            Err(e) if !e.to_string().contains("not available") => last = Some(e),
            done => return done,
        }
    }
    Err(last.unwrap_or_else(|| "YouTube does not answer".into()))
}
pub fn song(dir: PathBuf, id: String) -> sound::Open {
    Box::new(move || {
        let (p, size, first) = ready(&id).map_or_else(|| good(&dir, &id), Ok)?;
        let length = (p.length > 0.0).then_some(p.length);
        // An address may also become old while the song is paused.
        let anew = move || {
            known(|k| k.remove(&id));
            planned().ready.retain(|r| r.0 != id);
            good(&dir, &id).ok().filter(|n| n.1 == size).map(|n| n.0.url)
        };
        Ok(sound::Source { media: Box::new(Far::new(p.url, size, first, anew)), length })
    })
}

/// All of a song, to be kept. `still` is told how much is there, and says whether somebody wants it.
pub fn whole(dir: &Path, id: &str, to: &mut fs::File, still: &dyn Fn(f32) -> bool) -> Tried<()> {
    let (mut p, size, first) = ready(id).map_or_else(|| good(dir, id), Ok)?;
    to.write_all(&first)?;
    let (mut at, mut tries) = (first.len() as u64, 0);
    while at < size {
        if !still(at as f32 / size as f32) {
            return Err("nobody wants it".into());
        }
        match part(&p.url, at, (2 * PIECE).min(size - at)) {
            Ok((b, _)) if !b.is_empty() => {
                to.write_all(&b)?;
                (at, tries) = (at + b.len() as u64, 0);
            }
            other => {
                tries += 1;
                if tries > 3 {
                    return Err(other.err().unwrap_or_else(|| "nothing came".into()));
                }
                known(|k| k.remove(id));
                p = good(dir, id).ok().filter(|n| n.1 == size).ok_or("it is another file now")?.0;
            }
        }
    }
    Ok(to.sync_all()?)
}

const PIECE: u64 = 256 << 10;
/// So many pieces are fetched before they are needed, and so many are kept.
const AHEAD: u64 = 8;
const KEPT: usize = 80;
#[derive(Default)]
struct Pieces {
    have: HashMap<u64, Arc<Vec<u8>>>,
    want: u64,
    failed: Option<String>,
    gone: bool,
}
/// A file that lies at a server, read as if it were here.
struct Far {
    pieces: Arc<(Mutex<Pieces>, Condvar)>,
    at: u64,
    size: u64,
}
impl Far {
    fn new(url: String, size: u64, first: Vec<u8>, anew: impl Fn() -> Option<String> + Send + 'static) -> Far {
        let begin = Pieces { have: HashMap::from([(0, Arc::new(first))]), ..Default::default() };
        let pieces = Arc::new((Mutex::new(begin), Condvar::new()));
        let theirs = pieces.clone();
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            fill(url, size, &theirs, anew);
        });
        Far { pieces, at: 0, size }
    }
}
fn fill(mut url: String, size: u64, pieces: &(Mutex<Pieces>, Condvar), anew: impl Fn() -> Option<String>) {
    let mut tries = 0;
    loop {
        let mut p = pieces.0.lock().unwrap_or_else(|e| e.into_inner());
        let next = loop {
            if p.gone {
                return;
            }
            let last = size.div_ceil(PIECE);
            if let Some(n) = (p.want..(p.want + AHEAD).min(last)).find(|n| !p.have.contains_key(n)) {
                break n;
            }
            p = pieces.1.wait(p).unwrap_or_else(|e| e.into_inner());
        };
        drop(p);
        let came = online::part(&url, next * PIECE, PIECE.min(size - next * PIECE));
        let mut p = pieces.0.lock().unwrap_or_else(|e| e.into_inner());
        match came {
            Ok((bytes, _)) => {
                tries = 0;
                p.have.insert(next, Arc::new(bytes));
                // Those farthest from what plays go first.
                while p.have.len() > KEPT {
                    let want = p.want;
                    let Some(far) = p.have.keys().copied().max_by_key(|n| n.abs_diff(want)) else { break };
                    p.have.remove(&far);
                }
            }
            Err(e) => {
                tries += 1;
                if tries > 5 {
                    p.failed = Some(e.to_string());
                    pieces.1.notify_all();
                    return;
                }
                drop(p);
                thread::sleep(Duration::from_millis(200 << tries));
                if tries % 2 == 0 {
                    url = anew().unwrap_or(url);
                }
            }
        }
        pieces.1.notify_all();
    }
}
impl Drop for Far {
    fn drop(&mut self) {
        self.pieces.0.lock().unwrap_or_else(|e| e.into_inner()).gone = true;
        self.pieces.1.notify_all();
    }
}
impl Read for Far {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.size || to.is_empty() {
            return Ok(0);
        }
        let n = self.at / PIECE;
        let mut p = self.pieces.0.lock().unwrap_or_else(|e| e.into_inner());
        p.want = n;
        self.pieces.1.notify_all();
        let piece = loop {
            if let Some(b) = p.have.get(&n) {
                break b.clone();
            }
            if let Some(e) = &p.failed {
                return Err(io::Error::other(e.clone()));
            }
            p = self.pieces.1.wait(p).unwrap_or_else(|e| e.into_inner());
        };
        drop(p);
        let rest = piece.get((self.at % PIECE) as usize..).unwrap_or_default();
        let len = rest.len().min(to.len());
        to[..len].copy_from_slice(&rest[..len]);
        self.at += len as u64;
        Ok(len)
    }
}
impl Seek for Far {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.size.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}
impl MediaSource for Far {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_addresses_of_youtube_are_followed() {
        let p = place("4267501 264 https://rr1---sn-x.googlevideo.com/videoplayback?a=b").unwrap();
        assert_eq!((p.size, p.length), (4267501, 264.0));
        assert_eq!(place("NA 264 https://rr1.googlevideo.com/v").unwrap().size, 0);
        assert!(place("1 2 https://example.com/x.googlevideo.com").is_none() && place("ERROR").is_none());
        assert!(place("1 2 http://rr1.googlevideo.com/v").is_none());
    }
    #[test]
    fn a_tool_has_to_come_from_its_own_place() {
        let sum = "a".repeat(64);
        let of = |url: &str, digest: &str| asset(&json!({"assets":[{"name":"t.exe","browser_download_url":url,"digest":digest}]}), "a/b", "t.exe");
        assert_eq!(of("https://github.com/a/b/releases/download/1/t.exe", &format!("sha256:{sum}")).unwrap().1, sum);
        assert!(of("https://github.com/x/b/releases/download/1/t.exe", &format!("sha256:{sum}")).is_none());
        assert!(of("https://github.com/a/b/releases/download/1/t.exe", "sha256:12").is_none());
    }
    #[test]
    fn failures_are_said_in_words() {
        assert!(why("ERROR: [youtube] x: Video unavailable").contains("not available"));
        assert!(why("ERROR: Sign in to confirm you’re not a bot").contains("just now"));
        assert!(why("ERROR: Sign in to confirm your age").contains("account"));
    }
    /// `RUSTY_TOOLS` is a folder with `tools`. Each song is begun as usual, and another one after it was made ready.
    #[test]
    #[ignore = "asks YouTube"]
    fn songs_made_ready_begin_at_once() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let dir = PathBuf::from(std::env::var("RUSTY_TOOLS").unwrap());
        let begin = |id: &str| {
            let t = Instant::now();
            song(dir.clone(), id.into())().map(|_| t.elapsed().as_millis()).map_err(|e| e.to_string())
        };
        println!("cold {:?}", begin("9Bp8jTqyjJI"));
        let next = ["f3JzHb6XGUc", "JGwWNGJdvx8"];
        plan(&dir, next.iter().map(|id| crate::web::path("youtube", id, "a - b")).collect(), false);
        let t = Instant::now();
        while planned().runs && t.elapsed().as_secs() < 50 {
            thread::sleep(Duration::from_millis(100));
        }
        println!("made ready in {:?}", t.elapsed());
        next.iter().for_each(|id| println!("ready {:?}", begin(id)));
    }
}
