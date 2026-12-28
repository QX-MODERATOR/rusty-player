//! The sound of songs at YouTube, without a page. `yt-dlp` knows where it is; it is fetched once, looked at
//! for a new version every few days, and lies in the folder `tools`. When YouTube asks for a riddle to be
//! solved, `QuickJS` is fetched to solve it. The sound itself is read piece by piece while it plays.
use crate::{online, sound};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Seek, SeekFrom},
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
    Threading::CREATE_NO_WINDOW,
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
fn ask(tool: &Path, solver: Option<&Path>, id: &str) -> Tried<Place> {
    let mut c = Command::new(tool);
    c.args(["--ignore-config", "--no-playlist", "--no-warnings", "--no-js-runtimes", "--socket-timeout", "15"]);
    if let Some(s) = solver {
        c.arg("--js-runtimes").arg(format!("quickjs:{}", s.display()));
    }
    // Only kinds that `sound` can read.
    c.args(["-f", "140/bestaudio[ext=m4a]/best[ext=mp4][acodec^=mp4a]", "--print", "%(filesize,filesize_approx)s %(duration)s %(url)s"]);
    c.arg("--").arg(format!("https://www.youtube.com/watch?v={id}"));
    let out = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0).output()?;
    String::from_utf8_lossy(&out.stdout).lines().find_map(place).ok_or_else(|| {
        let all = String::from_utf8_lossy(&out.stderr).into_owned();
        why(&all).into()
    })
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
}
fn find(dir: &Path, id: &str) -> Tried<Place> {
    if let Some(p) = known(|k| k.get(id).filter(|p| p.1.elapsed() < GOOD).map(|p| p.0.clone())) {
        return Ok(p);
    }
    // Most songs come without a riddle, and much sooner.
    let tool = FINDER.path(dir, false)?;
    let p = ask(&tool, None, id).or_else(|first| {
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
/// Ask for the place of a song that comes soon.
pub fn expect(dir: PathBuf, id: String) {
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Err(e) = find(&dir, &id) {
            eprintln!("The next song {e}");
        }
    });
}
/// The first piece. The server refuses one now and then, and gives it a moment later.
fn begin(url: &str) -> Tried<(Vec<u8>, Option<u64>)> {
    for wait in [400, 900, 1800] {
        if let Ok(b) = online::part(url, 0, PIECE) {
            return Ok(b);
        }
        thread::sleep(Duration::from_millis(wait));
    }
    online::part(url, 0, PIECE)
}
pub fn song(dir: PathBuf, id: String) -> sound::Open {
    Box::new(move || {
        let mut p = find(&dir, &id)?;
        let first = match begin(&p.url) {
            Ok(b) => b,
            // The address became old, or belongs to another network.
            Err(_) => {
                known(|k| k.remove(&id));
                p = find(&dir, &id)?;
                begin(&p.url)?
            }
        };
        let size = first.1.unwrap_or(p.size);
        if size == 0 {
            return Err("YouTube did not say how long it is".into());
        }
        let length = (p.length > 0.0).then_some(p.length);
        Ok(sound::Source { media: Box::new(Far::new(p.url, size, first.0)), length })
    })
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
    fn new(url: String, size: u64, first: Vec<u8>) -> Far {
        let begin = Pieces { have: HashMap::from([(0, Arc::new(first))]), ..Default::default() };
        let pieces = Arc::new((Mutex::new(begin), Condvar::new()));
        let theirs = pieces.clone();
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            fill(&url, size, &theirs);
        });
        Far { pieces, at: 0, size }
    }
}
fn fill(url: &str, size: u64, pieces: &(Mutex<Pieces>, Condvar)) {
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
        let came = online::part(url, next * PIECE, PIECE.min(size - next * PIECE));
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
                thread::sleep(Duration::from_millis(400 << tries));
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
}
