//! "Rusty, play …": whatever comes then is written down, by a larger model that knows Arabic as well as English. It is
//! fetched only when somebody wants this, and it is in the memory only while it is needed.
use super::{net::Model, phrase::Phrases, Say, Tried, RATE};
use crate::{online, update};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread,
    time::Duration,
};

const FROM: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-v2-int8-2026-02-05.tar.bz2";
const PACKED: u64 = 292_313_120;
const FILE: &str = "model.int8.onnx";
const SIZE: u64 = 365_841_453;
const SUM: &str = "e3042b2f3b3ef0af2211bf99d2b4bf94a21f5ac0e9898827e7dd6d003a860e91";

/// The model knows the letters of 1600 languages. These are the ones for here, with their places in what it says.
pub const LETTERS: usize = 10_288;
pub const SPACE: usize = 4;
#[rustfmt::skip]
pub const LATIN: [(char, usize); 27] = [
    ('\'', 7668), ('a', 3859), ('b', 3425), ('c', 40), ('d', 7699), ('e', 2802), ('f', 10104), ('g', 4039), ('h', 8345), ('i', 1489), ('j', 9597), ('k', 9308), ('l', 9354), ('m', 1422), ('n', 3401),
    ('o', 5262), ('p', 7851), ('q', 2545), ('r', 3270), ('s', 6500), ('t', 276), ('u', 9755), ('v', 6513), ('w', 2917), ('x', 4496), ('y', 5054), ('z', 9798),
];
#[rustfmt::skip]
pub const ARABIC: [(char, usize); 36] = [
    ('ء', 2945), ('آ', 6160), ('أ', 9990), ('ؤ', 5002), ('إ', 5285), ('ئ', 862), ('ا', 1577), ('ب', 8592), ('ة', 4335), ('ت', 9632), ('ث', 4640), ('ج', 380), ('ح', 4329), ('خ', 5292), ('د', 3038),
    ('ذ', 4132), ('ر', 8065), ('ز', 3026), ('س', 6975), ('ش', 233), ('ص', 2106), ('ض', 6711), ('ط', 1672), ('ظ', 2938), ('ع', 5171), ('غ', 4857), ('ف', 8621), ('ق', 745), ('ك', 7403), ('ل', 6886),
    ('م', 3376), ('ن', 183), ('ه', 5221), ('و', 6481), ('ى', 9540), ('ي', 4164),
];

/// The best way to write it with these letters, and how well that fits.
fn read(rows: &[f32], letters: &[(char, usize)]) -> (f32, String) {
    let (mut text, mut last, mut fits) = (String::new(), None, 0.0);
    for row in rows.as_chunks::<LETTERS>().0 {
        let any = [(None, 0), (Some(' '), SPACE)].into_iter().chain(letters.iter().map(|l| (Some(l.0), l.1)));
        let (best, value) = any.map(|(c, i)| (c, row[i])).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((None, 0.0));
        let top = row.iter().copied().fold(f32::MIN, f32::max);
        fits += value - top - row.iter().map(|v| (v - top).exp()).sum::<f32>().ln();
        if best != last {
            text.extend(best);
        }
        last = best;
    }
    (fits, text.trim().to_owned())
}
/// How well each letter fits at each moment.
fn letters(model: &Model, mut sound: Vec<f32>) -> Tried<Vec<f32>> {
    let n = sound.len().max(1) as f32;
    let mean = sound.iter().sum::<f32>() / n;
    let wide = (sound.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / n + 1e-5).sqrt();
    sound.iter_mut().for_each(|s| *s = (*s - mean) / wide);
    model.rows(&mut sound)
}
fn written(rows: &[f32]) -> String {
    let (latin, arabic) = (read(rows, &LATIN), read(rows, &ARABIC));
    if arabic.0 > latin.0 {
        arabic.1
    } else {
        latin.1
    }
}
/// What somebody wanted.
#[derive(Clone, Debug, PartialEq)]
pub enum Meant {
    Song(String),
    Do(Say),
}
fn meant(rows: &[f32], phrases: &Phrases, guess: Option<Say>, name: bool) -> Option<Meant> {
    let text = written(rows);
    match (wanted(&text, name), phrases.find(rows, guess)) {
        // "Play …" may have a command in it that is only the end of a name.
        (Some(_), Some(s @ (Say::Like | Say::Shuffle))) => Some(Meant::Do(s)),
        (Some(n), _) => Some(Meant::Song(n)),
        (None, Some(s)) => Some(Meant::Do(s)),
        // Somebody was asked which song, and says only that.
        (None, None) if name => Some(text).filter(|t| t.chars().count() > 1).map(Meant::Song),
        (None, None) => after_play(&text, name).filter(|r| r.trim().is_empty()).map(|_| Meant::Do(Say::Play)),
    }
}

/// "Play" as people say it whose language has no such word: bli, belay, بلاي. Only right after the name, as it could be
/// anything elsewhere.
fn plays(word: &str) -> bool {
    let bare = |s: &str, v: &str| s.chars().filter(|c| !v.contains(*c)).collect::<String>();
    let latin = word.starts_with(['b', 'p']) && word.chars().count() <= 6 && ["bl", "pl"].contains(&&bare(word, "aeiouy")[..]);
    let arabic = word.starts_with('ب') && word.chars().count() <= 5 && bare(word, "ايى") == "بل";
    latin || arabic || ["شاغل", "شغل", "شغلي", "شغيل"].contains(&word)
}
/// What comes after "play", out of all that was said. It is empty if nothing does. `name`: whether it should be only
/// the name of a song, which may begin with something like it.
fn after_play(text: &str, name: bool) -> Option<&str> {
    let mut at = 0;
    for (n, w) in text.split(' ').enumerate().take(4) {
        at += w.len() + 1;
        // Its own name may be cut off.
        if (n > 0 || !name) && plays(w) {
            return Some(text.get(at..).unwrap_or(""));
        }
    }
    let start = |w: &str| text.find(w).filter(|i| text[..*i].chars().count() <= 24).map(|i| i + w.len());
    let rest = &text[["play", "plac", "بلاي", "شغيل", "شغل", "شغ"].into_iter().find_map(start)?..];
    // "Playing" is said about music, not to a player.
    if rest.starts_with("ing") {
        return None;
    }
    // "Played", "place": it only sounded so.
    Some(["ed ", "e ", "d ", "ي "].into_iter().find_map(|e| rest.strip_prefix(e)).unwrap_or(rest))
}
/// What shall be played, if that was said.
fn wanted(text: &str, name: bool) -> Option<String> {
    let rest = after_play(text, name)?;
    let mut rest = rest.strip_prefix(" لي ").unwrap_or(rest).trim();
    for w in ["the song ", "song "] {
        rest = rest.strip_prefix(w).unwrap_or(rest).trim();
    }
    // "The song" in Arabic, which often runs into what is before and after it.
    if let Some(i) = rest.find("غني").filter(|i| (1..=3).contains(&rest[..*i].chars().count())) {
        rest = rest[i + "غني".len()..].trim_start_matches(['ة', 'ه', 'ا', 'ت']).trim();
    }
    let any = ["music", "some music", "the music", "song", "a song", "something", "it", "موسيقى", "موسيقي"];
    (rest.chars().count() > 1 && !any.contains(&rest)).then(|| rest.to_owned())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ready {
    /// So many percent of it are here.
    Fetching(u32),
    Yes,
    Fails(String),
}
fn there(dir: &Path) -> bool {
    fs::metadata(dir.join(FILE)).is_ok_and(|m| m.len() == SIZE)
}
/// In pieces, so that a bad connection, or an end in the middle, does not mean to begin again. `false` if it is not
/// what was published; trying again would not help then.
fn fetch(dir: &Path, quit: &AtomicBool, tell: &dyn Fn(Ready)) -> Tried<bool> {
    fs::create_dir_all(dir)?;
    let packed = dir.join("model.part");
    let mut to = File::options().create(true).append(true).open(&packed)?;
    let (mut at, mut many, mut told) = (to.metadata()?.len(), 4 << 20, u32::MAX);
    while at < PACKED && !quit.load(Relaxed) {
        let done = (at * 100 / PACKED) as u32;
        if done != told {
            told = done;
            tell(Ready::Fetching(done));
        }
        match online::part(FROM, at, many.min(PACKED - at)) {
            Ok((bytes, whole)) if whole.is_none_or(|w| w == PACKED) && !bytes.is_empty() => {
                to.write_all(&bytes)?;
                at += bytes.len() as u64;
            }
            Ok(_) => return Ok(false),
            // Perhaps it is only slow.
            Err(e) if many <= 256 << 10 => return Err(e),
            Err(_) => many /= 2,
        }
    }
    drop(to);
    if quit.load(Relaxed) {
        return Ok(true);
    }
    let half = dir.join("model.half");
    let done = unpack(File::open(&packed)?, &half);
    if let Err(e) = &done {
        eprintln!("The model for names cannot be unpacked {e}");
    }
    let right = done.is_ok() && update::sum(&fs::read(&half)?) == SUM;
    let _ = fs::remove_file(&packed);
    if !right {
        let _ = fs::remove_file(&half);
        return Ok(false);
    }
    fs::rename(half, dir.join(FILE))?;
    Ok(true)
}
/// The model out of the archive. Its files stand one after the other, each with a head of 512 bytes.
fn unpack(from: impl Read, to: &Path) -> Tried<()> {
    let mut all = BufReader::new(bzip2::read::BzDecoder::new(from));
    let mut head = [0; 512];
    loop {
        all.read_exact(&mut head)?;
        let text = |a: usize, b: usize| String::from_utf8_lossy(&head[a..b]).trim_matches(['\0', ' ']).to_owned();
        let (name, size) = (text(0, 100), text(124, 136));
        if name.is_empty() {
            return Err("The model is not in there".into());
        }
        let size = u64::from_str_radix(&size, 8)?;
        if name.ends_with(FILE) {
            let mut out = File::create(to)?;
            return if io::copy(&mut (&mut all).take(size), &mut out)? == size { Ok(()) } else { Err("The model is not whole".into()) };
        }
        io::copy(&mut (&mut all).take(size.next_multiple_of(512)), &mut io::sink())?;
    }
}

enum Job {
    /// It will be needed in a moment.
    Soon,
    Write(u32, Vec<f32>, Option<Say>, bool),
}
pub enum Done {
    Ready(Ready),
    /// The number it was asked with, and what was meant.
    Wrote(u32, Option<Meant>),
}
/// Works on its own, so that nobody has to wait for it.
pub struct Clerk {
    ask: Sender<Job>,
    pub done: Receiver<Done>,
    quit: Arc<AtomicBool>,
}
/// So long the model stays when nobody asks.
const STAYS: Duration = Duration::from_secs(30);
impl Clerk {
    /// `dir` is the folder with the engine.
    pub fn new(dir: PathBuf) -> Clerk {
        let ((ask, asked), (tell, done), quit) = (channel(), channel(), Arc::new(AtomicBool::new(false)));
        let over = quit.clone();
        thread::spawn(move || {
            let ready = |r| drop(tell.send(Done::Ready(r)));
            let home = dir.join("names");
            while !there(&home) {
                match fetch(&home, &over, &ready) {
                    Ok(true) => (),
                    Ok(false) => return ready(Ready::Fails("Not the right file".into())),
                    Err(e) => {
                        eprintln!("The model for names did not come {e}");
                        ready(Ready::Fails("No connection".into()));
                        (0..120).filter(|_| !over.load(Relaxed)).for_each(|_| thread::sleep(Duration::from_millis(250)));
                    }
                }
                if over.load(Relaxed) {
                    return;
                }
            }
            ready(Ready::Yes);
            let (mut model, phrases) = (None, Phrases::new());
            loop {
                let job = match asked.recv_timeout(STAYS) {
                    Ok(j) => j,
                    Err(RecvTimeoutError::Timeout) => {
                        model = None;
                        continue;
                    }
                    Err(_) => return,
                };
                if model.is_none() {
                    let threads = thread::available_parallelism().map_or(2, |n| n.get() as i32 / 2).clamp(1, 4);
                    model = Model::open(&dir, &home.join(FILE), threads).inspect_err(|e| eprintln!("The model for names does not open {e}")).ok();
                }
                if let Job::Write(turn, sound, guess, name) = job {
                    let rows = model.as_ref().and_then(|m| letters(m, sound).inspect_err(|e| eprintln!("Not written down {e}")).ok());
                    let _ = tell.send(Done::Wrote(turn, rows.and_then(|r| meant(&r, &phrases, guess, name))));
                }
            }
        });
        Clerk { ask, done, quit }
    }
    pub fn soon(&self) {
        let _ = self.ask.send(Job::Soon);
    }
    /// `guess`: what it may have been. `name`: whether it is only the name of a song.
    pub fn write(&self, turn: u32, sound: Vec<f32>, guess: Option<Say>, name: bool) {
        let _ = self.ask.send(Job::Write(turn, sound, guess, name));
    }
}
impl Drop for Clerk {
    fn drop(&mut self) {
        self.quit.store(true, Relaxed);
    }
}
/// The longest that is written down.
pub const LONGEST: usize = RATE * 9;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_name_is_what_comes_after_play() {
        let all = [
            ("rusty playshape of you", "shape of you"),
            ("rusty played ispasido", "ispasido"),
            ("rusti play demons", "demons"),
            ("رستي شغلم كلثوم", "م كلثوم"),
            ("رستي شغل أغنية فيروز", "فيروز"),
            ("رستي شغلة اغنية فيروز", "فيروز"),
            ("رستي شغل غنيلي شوي", "غنيلي شوي"),
            ("rusti belai michael jackson", "michael jackson"),
            ("risty beli cold play", "cold play"),
            ("رستي بلاي محمد عبدة", "محمد عبدة"),
            ("rst bli mnm", "mnm"),
        ];
        for (said, name) in all {
            assert_eq!(wanted(said, false).as_deref(), Some(name));
        }
        assert_eq!(wanted("rusty play", false), None);
        assert_eq!(wanted("رستي تشغيل", false), None);
        assert_eq!(wanted("ste tasaly", false), None);
        assert_eq!((wanted("رستي بلاي", false), after_play("رستي بلاي", false)), (None, Some("")));
        assert_eq!(wanted("rusty turn it up", false), None);
        assert_eq!(after_play("blue", true), None);
        assert_eq!(wanted("belai in the end", false).as_deref(), Some("in the end"));
        assert_eq!(wanted("what a nice day", false), None);
        assert_eq!(wanted("rusty play music", false), None);
        assert_eq!(wanted("a dusty old book about playing music", false), None);
    }
    /// Prints what is said in the recordings that are listed in `RUSTY_CALLS`. The model is in `RUSTY_CALL_DIR`.
    #[test]
    #[ignore = "needs the model and recordings"]
    fn it_writes() {
        let env = |n| std::env::var(n).unwrap();
        let dir = PathBuf::from(env("RUSTY_CALL_DIR"));
        let (model, phrases) = (Model::open(&dir, &dir.join("names").join(FILE), 3).unwrap(), Phrases::new());
        for file in fs::read_to_string(env("RUSTY_CALLS")).unwrap().lines() {
            let rows = letters(&model, super::super::tests::wav(file)).unwrap();
            println!("TEXT|{file}|{}|{:?}", written(&rows), meant(&rows, &phrases, None, false));
        }
    }
    /// `RUSTY_FETCH` is an empty folder.
    #[test]
    #[ignore = "fetches 292 MB"]
    fn the_model_comes() {
        let dir = PathBuf::from(std::env::var_os("RUSTY_FETCH").unwrap());
        let (quit, began) = (AtomicBool::new(false), std::time::Instant::now());
        // It is ended in the middle once, and goes on from there.
        let tell = |r: Ready| {
            if r == Ready::Fetching(20) && !quit.load(Relaxed) {
                quit.store(true, Relaxed);
            }
            println!("{:.1} {r:?}", began.elapsed().as_secs_f32());
        };
        assert!(fetch(&dir, &quit, &tell).unwrap() && !there(&dir));
        println!("ended with {} bytes", fs::metadata(dir.join("model.part")).unwrap().len());
        assert!(fetch(&dir, &AtomicBool::new(false), &|r| println!("{:.1} {r:?}", began.elapsed().as_secs_f32())).unwrap());
        assert!(there(&dir) && !dir.join("model.part").exists() && !dir.join("model.half").exists());
    }
    #[test]
    fn letters_are_read_once() {
        let mut rows = vec![0.0; LETTERS * 6];
        for (i, l) in [6500, 6500, 0, 6500, SPACE, 3859].into_iter().enumerate() {
            rows[i * LETTERS + l] = 9.0;
        }
        assert_eq!(read(&rows, &LATIN).1, "ss a");
        assert!(read(&rows, &LATIN).0 > read(&rows, &ARABIC).0);
    }
}
