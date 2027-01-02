//! RustyPipe looks up YouTube audio. Only if it cannot supply a playable stream do we
//! fetch or run yt-dlp, with QuickJS as a last resort. Both feed the same range reader.
mod pipe;

use crate::{online, sound};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        mpsc::{channel, RecvTimeoutError},
        Arc, Condvar, Mutex, Once, OnceLock,
    },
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
    fn path(&'static self, dir: &Path, anew: bool) -> Tried<PathBuf> {
        let to = dir.join("tools").join(self.file);
        let sum = to.with_extension("sum");
        let young = |most: Duration| {
            let age = fs::metadata(&sum).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
            to.exists() && age.is_some_and(|a| a < most)
        };
        if !anew && to.exists() {
            if !young(STALE) {
                // Nobody waits for the new one while the old one still does.
                let dir = dir.to_owned();
                thread::spawn(move || {
                    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                    if let Err(e) = self.path(&dir, true) {
                        eprintln!("No new {} {e}", self.file);
                    }
                });
            }
            return Ok(to);
        }
        let _one = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
        if young(Duration::from_secs(3600)) {
            return Ok(to);
        }
        let have = to.exists();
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
            // One that runs cannot be written over, but it can be moved out of the way.
            let old = to.with_extension("old");
            let _ = fs::remove_file(&old);
            if fs::rename(&half, to).is_err() {
                fs::rename(to, &old)?;
                fs::rename(&half, to)?;
            }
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
    media_url(url).then(|| Place { url: url.into(), size: size.parse().unwrap_or(0), length: length.parse().unwrap_or(0.0) })
}
fn media_url(url: &str) -> bool {
    let Some((host, _)) = url.strip_prefix("https://").and_then(|s| s.split_once('/')) else { return false };
    host.ends_with(".googlevideo.com") && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}
const PATIENCE: Duration = Duration::from_secs(30);
/// Only kinds that `sound` can read, the best first: Opus keeps the high notes that the other one leaves out.
const KINDS: &str = "774/141/251/bestaudio[acodec=opus]/140/bestaudio[ext=m4a]";
fn start(tool: &Path, solver: Option<&Path>) -> io::Result<Child> {
    let mut c = Command::new(tool);
    c.args(["--ignore-config", "--no-playlist", "--no-warnings", "--no-js-runtimes", "--socket-timeout", "15", "--extractor-retries", "0"]);
    if let Some(s) = solver {
        // The last one, a video, is often refused, so it is only taken if nothing helps.
        c.arg("--js-runtimes").arg(format!("quickjs:{}", s.display())).arg("-f").arg(format!("{KINDS}/best[ext=mp4][acodec^=mp4a]"));
    } else {
        // Lists of other kinds would only take time.
        c.args(["--extractor-args", "youtube:skip=hls,dash,translated_subs", "-f", KINDS]);
    }
    c.args(["--print", "%(filesize,filesize_approx)s %(duration)s %(url)s", "-a", "-"]);
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0).spawn()
}

/// YouTube takes those who ask too much for a machine, and then refuses everything for a while. To go on asking would
/// only make that longer, so it is left alone, longer each time. Until when, and for how long that was.
#[derive(Clone, Copy)]
struct Cooldown {
    until: Instant,
    delay: Duration,
    media: bool,
}
static REFUSED: Mutex<Option<Cooldown>> = Mutex::new(None);
const REFUSES: &str = "YouTube refuses this internet connection for now";
fn refusal() -> std::sync::MutexGuard<'static, Option<Cooldown>> {
    REFUSED.lock().unwrap_or_else(|e| e.into_inner())
}
/// For how long nobody is asked any more.
pub fn refused() -> Option<Duration> {
    refusal().and_then(|r| r.until.checked_duration_since(Instant::now()))
}
/// Spread retries over time, with no extra requests or delay on successful transfers.
fn jitter(ms: u64) -> Duration {
    use std::hash::{BuildHasher, RandomState};
    Duration::from_millis(RandomState::new().hash_one(()) % (ms + 1))
}
fn cooldown(previous: Option<Cooldown>, now: Instant, media: bool, retry_after: Duration) -> Cooldown {
    // Several requests already in flight count as one. A later Retry-After can extend the pause.
    let requested = now.checked_add(retry_after).unwrap_or(now);
    if let Some(old) = previous.filter(|r| r.until > now) {
        return Cooldown { until: old.until.max(requested), media: old.media || media, ..old };
    }
    let delay = previous.map_or(Duration::from_secs(120), |r| (r.delay * 2).min(Duration::from_secs(3600)));
    Cooldown { until: (now + delay + jitter(15_000)).max(requested), delay, media }
}
fn note_refusal() {
    let mut r = refusal();
    *r = Some(cooldown(*r, Instant::now(), false, Duration::ZERO));
}
/// What is said then.
pub fn refusal_text(left: Duration) -> String {
    format!("{REFUSES}. Please try again in {} min", left.as_secs().div_ceil(60).max(1))
}
/// Whether that is why a song did not come.
pub fn is_refusal(why: &str) -> bool {
    why.starts_with(REFUSES)
}
fn ask(tool: &Path, solver: Option<&Path>, id: &str) -> Tried<Place> {
    if let Some(left) = refused() {
        return Err(refusal_text(left).into());
    }
    let mut child = start(tool, solver)?;
    let (tell, told) = channel();
    if let Some(mut to) = child.stdin.take() {
        writeln!(to, "https://www.youtube.com/watch?v={id}")?;
    }
    let (out, bad) = (child.stdout.take(), child.stderr.take());
    let bad = thread::spawn(move || {
        let mut b = vec![];
        let _ = bad.map(|mut f| f.read_to_end(&mut b));
        String::from_utf8_lossy(&b).into_owned()
    });
    thread::spawn(move || {
        let lines = out.into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok);
        for p in lines.filter_map(|l| place(&l)) {
            // It tidies up after that, which takes half a second more.
            let _ = tell.send(p);
        }
    });
    let said = told.recv_timeout(PATIENCE);
    if said == Err(RecvTimeoutError::Timeout) {
        let _ = child.kill();
    }
    thread::spawn(move || child.wait());
    match said {
        Ok(p) => Ok(p),
        Err(RecvTimeoutError::Timeout) => Err("YouTube does not answer".into()),
        Err(_) => {
            let why = why(&bad.join().unwrap_or_default());
            if is_refusal(&why) {
                note_refusal();
                return Err(refusal_text(refused().unwrap_or_default()).into());
            }
            Err(why.into())
        }
    }
}
/// Check the error message, not the video ID, which can itself contain the digits 429.
fn blocked(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    ["not a bot", "unusual traffic", "too many requests", "http error 429", "http 429", "rate limit exceeded"].iter().any(|s| lower.contains(s))
}
/// What went wrong, in a few words.
fn why(said: &str) -> String {
    if said.lines().any(|line| line.starts_with("ERROR") && blocked(line)) {
        return REFUSES.into();
    }
    let line = said.lines().rfind(|l| l.starts_with("ERROR")).unwrap_or("YouTube did not answer");
    let l = line.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| l.contains(w));
    if has(&["age-restricted", "confirm your age", "sign in"]) {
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

/// Addresses are good for some hours, also when the player was closed in the meantime.
type Known = HashMap<String, (Place, SystemTime)>;
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
const GOOD: Duration = Duration::from_secs(4 * 60 * 60);
fn young(p: &(Place, SystemTime)) -> bool {
    p.1.elapsed().is_ok_and(|e| e < GOOD)
}
fn known<T>(f: impl FnOnce(&mut Known) -> T) -> T {
    f(KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}
fn list(dir: &Path) -> PathBuf {
    dir.join("tools").join("known.json")
}
fn remembered(text: &[u8]) -> Known {
    let v: Value = serde_json::from_slice(text).unwrap_or_default();
    let one = |v: &Value| {
        let p = place(&format!("{} {} {}", v["size"].as_u64()?, v["length"].as_f64()?, v["url"].as_str()?))?;
        Some((v["id"].as_str()?.to_owned(), (p, SystemTime::UNIX_EPOCH + Duration::from_secs(v["at"].as_u64()?))))
    };
    v.as_array().into_iter().flatten().filter_map(one).filter(|k| young(&k.1)).collect()
}
fn remember(dir: &Path) {
    let all: Vec<Value> = known(|k| {
        let since = |t: SystemTime| t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        k.iter().map(|(id, (p, t))| json!({"id": id, "url": p.url, "size": p.size, "length": p.length, "at": since(*t)})).collect()
    });
    let _ = fs::create_dir_all(dir.join("tools"));
    let _ = fs::write(list(dir), Value::from(all).to_string());
}
#[cfg(test)]
pub fn forget() {
    known(|k| k.clear());
    STARTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
/// The number of the video with a song that is only known by name.
pub fn same(name: &str) -> Tried<String> {
    static SAME: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let all = || SAME.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(id) = all().get_or_insert_default().get(name) {
        return Ok(id.clone());
    }
    if let Some(left) = refused() {
        return Err(refusal_text(left).into());
    }
    let id = online::whole(name)?.ok_or("YouTube does not have this song")?;
    all().get_or_insert_default().insert(name.into(), id.clone());
    Ok(id)
}

/// Its place, how large it is, and its first piece: with these it begins at once.
type Start = (Place, u64, Vec<u8>);
/// Playback, preloading and offline saving share one lookup and one pair of range probes per video.
type Lookup = OnceLock<Result<Start, String>>;
struct Pending {
    id: String,
    begun: Instant,
    lookup: Arc<Lookup>,
}
type Starts = Mutex<Vec<Pending>>;
static STARTS: Starts = Mutex::new(vec![]);
const READY: usize = 8;
const REUSE: Duration = Duration::from_secs(90);

fn shared_start(starts: &Starts, id: &str, fetch: impl FnOnce() -> Tried<Start>) -> Tried<Start> {
    let lookup = {
        let mut all = starts.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|p| p.lookup.get().is_none() || p.begun.elapsed() < REUSE);
        if let Some(p) = all.iter().find(|p| p.id == id) {
            p.lookup.clone()
        } else {
            if all.len() >= READY {
                if let Some(i) = all.iter().position(|p| p.lookup.get().is_some()) {
                    all.remove(i);
                }
            }
            let lookup = Arc::new(OnceLock::new());
            all.push(Pending { id: id.into(), begun: Instant::now(), lookup: lookup.clone() });
            lookup
        }
    };
    // Never hold the list lock over network I/O. A different song can start immediately.
    match lookup.get_or_init(|| fetch().map_err(|e| e.to_string())) {
        Ok(start) => Ok(start.clone()),
        Err(e) => {
            starts.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| !Arc::ptr_eq(&p.lookup, &lookup));
            Err(e.clone().into())
        }
    }
}
fn begin(dir: &Path, id: &str) -> Tried<Start> {
    if let Some(left) = media_pause() {
        return Err(refusal_text(left).into());
    }
    shared_start(&STARTS, id, || good(dir, id, None))
}
fn renew(dir: &Path, id: &str, size: u64) -> Tried<Place> {
    STARTS.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p.id != id);
    known(|k| k.remove(id));
    Ok(good(dir, id, Some(size))?.0)
}

/// Songs that may come soon, the first one first.
struct Plan {
    wanted: Vec<PathBuf>,
    runs: bool,
}
static PLAN: Mutex<Plan> = Mutex::new(Plan { wanted: vec![], runs: false });
fn planned() -> std::sync::MutexGuard<'static, Plan> {
    PLAN.lock().unwrap_or_else(|e| e.into_inner())
}
/// Make these ready, one after the other, and forget what else was wanted.
pub fn plan(dir: &Path, songs: Vec<PathBuf>) {
    let mut p = planned();
    p.wanted = songs;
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
    if refused().is_some() || crate::keep::file(dir, song).is_some() {
        return Ok(());
    }
    let id = crate::keep::video(song)?;
    begin(dir, &id).map(|_| ())
}
/// A lookup refusal can leave a playing song intact. A media server's 429 stops range requests too.
fn media_pause() -> Option<Duration> {
    refusal().filter(|r| r.media).and_then(|r| r.until.checked_duration_since(Instant::now()))
}
fn piece(url: &str, from: u64, many: u64) -> Tried<(Vec<u8>, Option<u64>)> {
    if let Some(left) = media_pause() {
        return Err(refusal_text(left).into());
    }
    online::part(url, from, many).map_err(|e| {
        let Some(limit) = e.downcast_ref::<online::RateLimited>() else { return e };
        let mut r = refusal();
        let now = Instant::now();
        let pause = cooldown(*r, now, true, limit.0);
        *r = Some(pause);
        refusal_text(pause.until.duration_since(now)).into()
    })
}
/// Retry a failed transfer once on a new connection, unless YouTube asked us to wait.
fn part(url: &str, from: u64, many: u64) -> Tried<(Vec<u8>, Option<u64>)> {
    piece(url, from, many).or_else(|e| {
        if is_refusal(&e.to_string()) {
            return Err(e);
        }
        thread::sleep(Duration::from_millis(200) + jitter(200));
        piece(url, from, many)
    })
}
/// Some addresses only serve the first minute. Check both ends before caching a new one.
fn probe(mut p: Place, expected: Option<u64>) -> Tried<Start> {
    let end = |size: u64| -> Tried<()> {
        let (bytes, _) = part(&p.url, size - 1000, 1000)?;
        if bytes.len() != 1000 {
            return Err("YouTube did not send the end of the song".into());
        }
        Ok(())
    };
    let (first, whole) = thread::scope(|s| {
        let last = (p.size > PIECE).then(|| {
            s.spawn(|| {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                end(p.size).is_ok()
            })
        });
        (part(&p.url, 0, PIECE), last.is_some_and(|l| l.join().unwrap_or(false)))
    });
    let (first, all) = first?;
    let size = all.unwrap_or(p.size);
    if size == 0 || first.len() as u64 != size.min(PIECE) {
        return Err("YouTube did not send the first piece of the song".into());
    }
    if expected.is_some_and(|old| old != size) {
        return Err("it is another file now".into());
    }
    if size > PIECE && !(whole && size == p.size) {
        end(size)?;
    }
    p.size = size;
    Ok((p, size, first))
}

/// A lookup only counts as a success when the returned file can actually be read.
fn resolve(primary: impl FnOnce() -> Tried<Place>, fallback: impl Fn(bool) -> Tried<Place>, check: impl Fn(Place) -> Tried<Start>) -> Tried<Start> {
    match primary().and_then(&check) {
        Err(e) if !is_refusal(&e.to_string()) => {}
        done => return done,
    }
    match fallback(false).and_then(&check) {
        Err(e) if !is_refusal(&e.to_string()) && !e.to_string().contains("not available") => fallback(true).and_then(check),
        done => done,
    }
}

fn good(dir: &Path, id: &str, expected: Option<u64>) -> Tried<Start> {
    if !online::connected() {
        return Err("No internet connection".into());
    }
    static READ: Once = Once::new();
    READ.call_once(|| known(|k| k.extend(remembered(&fs::read(list(dir)).unwrap_or_default()))));
    if let Some(p) = known(|k| k.get(id).filter(|p| young(p)).map(|p| p.0.clone())) {
        if let Ok(start) = probe(p, expected) {
            return Ok(start);
        }
        known(|k| k.remove(id));
    }
    if let Some(left) = refused() {
        return Err(refusal_text(left).into());
    }
    let fallback = |solve| {
        if !online::connected() {
            return Err("No internet connection".into());
        }
        if let Some(left) = refused() {
            return Err(refusal_text(left).into());
        }
        let tool = FINDER.path(dir, solve)?;
        let solver = solve.then(|| SOLVER.path(dir, false)).transpose()?;
        ask(&tool, solver.as_deref(), id)
    };
    let start = resolve(|| pipe::find(id), fallback, |p| probe(p, expected))?;
    // A successful request that was already in flight must not cancel a newer refusal.
    refusal().take_if(|r| r.until <= Instant::now());
    known(|k| {
        k.retain(|_, p| young(p));
        k.insert(id.into(), (start.0.clone(), SystemTime::now()))
    });
    remember(dir);
    Ok(start)
}

pub fn song(dir: PathBuf, id: String) -> sound::Open {
    Box::new(move || {
        let (p, size, first) = begin(&dir, &id)?;
        let length = (p.length > 0.0).then_some(p.length);
        let named = id.clone();
        // An address may also become old while the song is paused.
        let anew = move || renew(&dir, &id, size).ok().map(|p| p.url);
        let far = Far::new(p.url, size, first, anew);
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((named, Arc::downgrade(&far.pieces), size));
        Ok(sound::Source { media: Box::new(far), length })
    })
}
type Shared = (Mutex<Pieces>, Condvar);
/// The song that was begun last, with its pieces.
static LAST: Mutex<Option<(String, std::sync::Weak<Shared>, u64)>> = Mutex::new(None);
/// The same song once more, out of the pieces of the one that plays, if that is this one. What is missing is fetched
/// now and not later, so nothing is fetched twice.
pub fn beside(id: &str) -> Option<sound::Open> {
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (_, pieces, size) = last.as_ref().filter(|l| l.0 == id && l.2 <= KEPT as u64 * PIECE)?;
    let (pieces, size) = (pieces.upgrade()?, *size);
    pieces.0.lock().unwrap_or_else(|e| e.into_inner()).whole = true;
    pieces.1.notify_all();
    Some(Box::new(move || Ok(sound::Source { media: Box::new(Far { pieces, at: 0, size, leads: false }), length: None })))
}

/// All of a song, to be kept. `still` is told how much is there, and says whether somebody wants it.
pub fn whole(dir: &Path, id: &str, to: &mut fs::File, still: &dyn Fn(f32) -> bool) -> Tried<()> {
    if let Some(left) = refused() {
        return Err(refusal_text(left).into());
    }
    let (mut p, size, first) = begin(dir, id)?;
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
            Err(e) if is_refusal(&e.to_string()) => return Err(e),
            other => {
                tries += 1;
                if tries > 3 {
                    return Err(other.err().unwrap_or_else(|| "nothing came".into()));
                }
                p = renew(dir, id, size)?;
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
    /// All of them are wanted, when those that are needed next are here.
    whole: bool,
}
/// A file that lies at a server, read as if it were here.
struct Far {
    pieces: Arc<(Mutex<Pieces>, Condvar)>,
    at: u64,
    size: u64,
    /// What it reads is heard, so that comes first.
    leads: bool,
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
        Far { pieces, at: 0, size, leads: true }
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
            if let Some(n) = (0..last).find(|n| p.whole && !p.have.contains_key(n)) {
                break n;
            }
            p = pieces.1.wait(p).unwrap_or_else(|e| e.into_inner());
        };
        drop(p);
        let came = piece(&url, next * PIECE, PIECE.min(size - next * PIECE));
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
                if tries > 5 || is_refusal(&e.to_string()) {
                    p.failed = Some(e.to_string());
                    pieces.1.notify_all();
                    return;
                }
                drop(p);
                thread::sleep(Duration::from_millis(150 << tries) + jitter(100 << tries));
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
        if !self.leads {
            return;
        }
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
        if self.leads {
            p.want = n;
            self.pieces.1.notify_all();
        }
        let piece = loop {
            if let Some(b) = p.have.get(&n) {
                break b.clone();
            }
            if let Some(e) = &p.failed {
                return Err(io::Error::other(e.clone()));
            }
            if p.gone {
                return Err(io::Error::other("another song plays"));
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
    #[test]
    fn only_addresses_of_youtube_are_followed() {
        let p = place("4267501 264 https://rr1---sn-x.googlevideo.com/videoplayback?a=b").unwrap();
        assert_eq!((p.size, p.length), (4267501, 264.0));
        assert_eq!(place("NA 264 https://rr1.googlevideo.com/v").unwrap().size, 0);
        assert!(place("1 2 https://example.com/x.googlevideo.com").is_none() && place("ERROR").is_none());
        assert!(place("1 2 http://rr1.googlevideo.com/v").is_none());
        assert!(place("1 2 https://example.com?.googlevideo.com/v").is_none());
        assert!(place("1 2 https://example.com\\rr1.googlevideo.com/v").is_none());
    }
    fn candidate(name: &str) -> Place {
        Place { url: format!("https://{name}.googlevideo.com/audio"), size: 1, length: 1.0 }
    }
    #[test]
    fn playback_preload_and_save_share_a_lookup() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Barrier,
        };
        let starts = Starts::default();
        let calls = AtomicUsize::new(0);
        let start = Barrier::new(3);
        thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    start.wait();
                    let data = shared_start(&starts, "song", || {
                        calls.fetch_add(1, Ordering::Relaxed);
                        Ok((candidate("pipe"), 1, vec![42]))
                    })
                    .unwrap();
                    assert_eq!(data.2, [42]);
                });
            }
        });
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        starts.lock().unwrap()[0].begun -= REUSE;
        assert!(shared_start(&starts, "song", || Err("timed out".into())).is_err());
        assert!(shared_start(&starts, "song", || Ok((candidate("fresh"), 1, vec![2]))).is_ok());
    }
    #[test]
    fn a_challenge_in_an_earlier_error_stops_retries() {
        assert!(is_refusal(&why("ERROR: HTTP Error 429: Too Many Requests\nERROR: no formats")));
        assert!(is_refusal(&why("ERROR: Our systems detected unusual traffic")));
        assert!(!is_refusal(&why("ERROR: [youtube] abc429defgh: Video unavailable")));
    }
    #[test]
    fn rustypipe_success_never_starts_the_fallback() {
        let start = resolve(|| Ok(candidate("pipe")), |_| panic!("unexpected yt-dlp"), |p| Ok((p, 1, vec![1]))).unwrap();
        assert_eq!(start.0, candidate("pipe"));
    }
    #[test]
    fn missing_or_unreadable_streams_fall_back() {
        for primary in [Err("timeout".into()), Ok(candidate("broken"))] {
            let start = resolve(
                || primary,
                |solve| {
                    assert!(!solve);
                    Ok(candidate("fallback"))
                },
                |p| if p == candidate("broken") { Err("403".into()) } else { Ok((p, 1, vec![1])) },
            )
            .unwrap();
            assert_eq!(start.0, candidate("fallback"));
        }
    }
    #[test]
    fn quickjs_is_the_last_resort() {
        let attempts = std::cell::RefCell::new(Vec::new());
        let start = resolve(
            || Err("no audio".into()),
            |solve| {
                attempts.borrow_mut().push(solve);
                if solve {
                    Ok(candidate("solved"))
                } else {
                    Err("no URL".into())
                }
            },
            |p| Ok((p, 1, vec![1])),
        )
        .unwrap();
        assert_eq!(attempts.into_inner(), [false, true]);
        assert_eq!(start.0, candidate("solved"));
    }
    #[test]
    fn refusals_stop_both_engines() {
        let err = resolve(|| Err(REFUSES.into()), |_| panic!("unexpected yt-dlp"), |_| unreachable!()).unwrap_err();
        assert!(is_refusal(&err.to_string()));
        let err = resolve(
            || Err("no audio".into()),
            |solve| {
                assert!(!solve);
                Err(REFUSES.into())
            },
            |_| unreachable!(),
        )
        .unwrap_err();
        assert!(is_refusal(&err.to_string()));
    }
    #[test]
    fn simultaneous_refusals_only_increase_the_wait_once() {
        let now = Instant::now();
        let first = cooldown(None, now, false, Duration::ZERO);
        assert!((120..=135).contains(&first.until.duration_since(now).as_secs()));
        assert!(!first.media);
        let same = cooldown(Some(first), now, true, Duration::ZERO);
        assert!(same.media);
        assert_eq!((same.until, same.delay), (first.until, first.delay));
        let extended = cooldown(Some(same), now, true, Duration::from_secs(600));
        assert_eq!(extended.until, now + Duration::from_secs(600));
        let next = cooldown(Some(extended), extended.until, false, Duration::ZERO);
        assert_eq!(next.delay, Duration::from_secs(240));
        assert!(!next.media);
    }

    #[test]
    fn backoff_is_bounded_but_respects_a_longer_server_pause() {
        let mut pause = cooldown(None, Instant::now(), false, Duration::ZERO);
        for _ in 0..10 {
            pause = cooldown(Some(pause), pause.until, false, Duration::ZERO);
        }
        assert_eq!(pause.delay, Duration::from_secs(3600));
        let requested = Duration::from_secs(7200);
        let later = cooldown(Some(pause), pause.until, true, requested);
        assert_eq!(later.until, pause.until + requested);
    }
    #[test]
    fn addresses_are_remembered_for_some_hours() {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        let one = |id: &str, url: &str, at: u64| json!({"id": id, "url": url, "size": 5, "length": 2.5, "at": at});
        let good = "https://rr1.googlevideo.com/v";
        let all = remembered(json!([one("a", good, now - 60), one("b", good, now - 20000), one("c", "https://example.com/v", now), {"id": "d"}]).to_string().as_bytes());
        assert_eq!((all.len(), &all["a"].0), (1, &Place { url: good.into(), size: 5, length: 2.5 }));
        assert!(remembered(b"nothing").is_empty());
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
        assert!(is_refusal(&why("ERROR: Sign in to confirm you’re not a bot")) && is_refusal(&refusal_text(Duration::from_secs(61))));
        assert!(refusal_text(Duration::from_secs(61)).ends_with("2 min"));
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
        known(|k| k.clear());
        let next = ["f3JzHb6XGUc", "JGwWNGJdvx8"];
        plan(&dir, next.iter().map(|id| crate::web::path("youtube", id, "a - b")).collect());
        let t = Instant::now();
        while planned().runs && t.elapsed().as_secs() < 50 {
            thread::sleep(Duration::from_millis(100));
        }
        println!("made ready in {:?}", t.elapsed());
        next.iter().for_each(|id| println!("ready {:?}", begin(id)));
    }
}
