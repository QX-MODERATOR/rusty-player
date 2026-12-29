//! "Hey Rusty, next." The microphone is only looked at on this PC, for these few sentences: nothing of it is kept or
//! sent. The voice model is part of the player; the engine for it is fetched once, when this is switched on.
mod echo;
mod engine;
mod mic;
mod words;

use crate::{online, sound::Tap, update};
use echo::{Echo, STEP};
use engine::{Engine, Stream};
use std::{
    collections::VecDeque,
    error::Error,
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::{
    Com::{CoInitializeEx, COINIT_MULTITHREADED},
    Threading::CREATE_NO_WINDOW,
};

/// What the engine wants, samples a second.
const RATE: usize = 16_000;
type Tried<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Say {
    Next,
    Back,
    Play,
    Pause,
    Louder,
    Quieter,
    Mute,
    Level(u8),
    Shuffle,
    Repeat,
    Again,
    Love,
    What,
    Never,
}
const SAYS: [(&str, Say); 42] = [
    ("next", Say::Next),
    ("go next", Say::Next),
    ("next song", Say::Next),
    ("skip", Say::Next),
    ("skip this song", Say::Next),
    ("back", Say::Back),
    ("go back", Say::Back),
    ("previous", Say::Back),
    ("previous song", Say::Back),
    ("play", Say::Play),
    ("play music", Say::Play),
    ("continue", Say::Play),
    ("resume", Say::Play),
    ("pause", Say::Pause),
    ("stop", Say::Pause),
    ("stop the music", Say::Pause),
    ("louder", Say::Louder),
    ("volume up", Say::Louder),
    ("turn it up", Say::Louder),
    ("quieter", Say::Quieter),
    ("volume down", Say::Quieter),
    ("turn it down", Say::Quieter),
    ("mute", Say::Mute),
    ("volume ten", Say::Level(10)),
    ("volume twenty", Say::Level(20)),
    ("volume thirty", Say::Level(30)),
    ("volume forty", Say::Level(40)),
    ("volume fifty", Say::Level(50)),
    ("volume sixty", Say::Level(60)),
    ("volume seventy", Say::Level(70)),
    ("volume eighty", Say::Level(80)),
    ("volume ninety", Say::Level(90)),
    ("volume hundred", Say::Level(100)),
    ("shuffle", Say::Shuffle),
    ("repeat this song", Say::Repeat),
    ("start again", Say::Again),
    ("start over", Say::Again),
    ("i love this song", Say::Love),
    ("i like this song", Say::Love),
    ("what song is this", Say::What),
    ("what is playing", Say::What),
    ("never mind", Say::Never),
];
const NAME: &str = "hey rusty";

/// A sentence as the engine wants it: how it is spoken, how much it is preferred, and what it is called.
fn spoken(what: &str, score: f32) -> String {
    let sound = |w: &str| words::SOUNDS.iter().find(|s| s.0 == w).map_or("", |s| s.1);
    let all: Vec<_> = what.split(' ').map(sound).collect();
    format!("{} :{score:.1} #0.1 @{}", all.join(" "), what.replace(' ', "_"))
}
fn all_spoken(name: &str, score: f32) -> String {
    // The end of the name sounds a little like it.
    let sure = |s: String| if s.ends_with("@back") { s.replace("#0.1", "#0.35") } else { s };
    SAYS.iter().map(|s| sure(spoken(&format!("{name}{}", s.0), score))).collect::<Vec<_>>().join("\n")
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Fetching,
    /// With this microphone.
    Listens(String),
    Fails(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    State(State),
    /// Its name was heard, and it waits for what comes.
    Name,
    Do(Say),
    /// Nothing came.
    Nothing,
}

/// So much is heard once more when something begins: the engine wants to know what was before a word.
const BEFORE: usize = RATE * 5 / 4;
/// It waits for so long after its name, and listens for so long after it got silent.
const WAITS: usize = RATE * 6;
const STAYS: usize = RATE * 3 / 2;

/// Finds the sentences in a sound. While it is silent, it does nothing.
struct Listener<'a> {
    engine: &'a Engine,
    whole: String,
    rest: String,
    /// One waits for a whole sentence and one for the name, as either finds some that the other one does not.
    both: Option<[Stream<'a>; 2]>,
    /// What comes after the name, and for how long.
    then: Option<(Stream<'a>, usize)>,
    before: VecDeque<f32>,
    /// How loud it is when nobody speaks.
    floor: f32,
    awake: usize,
    deaf: usize,
}
impl<'a> Listener<'a> {
    fn new(engine: &'a Engine) -> Listener<'a> {
        let whole = all_spoken(&format!("{NAME} "), 1.5);
        Listener { engine, whole, rest: all_spoken("", 1.0), both: None, then: None, before: VecDeque::new(), floor: 1e-6, awake: 0, deaf: 0 }
    }
    fn hear(&mut self, new: &[f32]) -> Option<Told> {
        self.before.extend(new);
        self.before.drain(..self.before.len().saturating_sub(BEFORE));
        let power = new.iter().map(|s| s * s).sum::<f32>() / new.len() as f32;
        self.floor = if power < self.floor { self.floor * 0.7 + power * 0.3 } else { (self.floor * 1.004).max(1e-9) };
        // The end of a sentence is not the beginning of another.
        if self.deaf > 0 {
            self.deaf = self.deaf.saturating_sub(new.len());
            if self.deaf == 0 {
                self.before.clear();
            }
            return None;
        }
        self.awake = if power > self.floor * 2.5 + 1e-8 { STAYS } else { self.awake.saturating_sub(new.len()) };
        if self.awake == 0 && self.then.is_none() {
            self.both = None;
            return None;
        }
        let fresh = self.both.is_none();
        let [whole, name] = self.both.get_or_insert_with(|| [self.engine.stream(&self.whole), self.engine.stream(&spoken(NAME, 1.5))]);
        let old: &[f32] = if fresh { self.before.make_contiguous() } else { new };
        let (mut said, named) = (whole.hear(old), name.hear(old).is_some_and(|n| n == NAME));
        let mut told = None;
        if let Some((s, left)) = &mut self.then {
            said = said.or(s.hear(new));
            *left = left.saturating_sub(new.len());
            if *left == 0 {
                self.then = None;
                told = Some(Told::Nothing);
            }
        } else if named && said.is_none() {
            let mut s = self.engine.stream(&self.rest);
            said = s.hear(self.before.make_contiguous());
            self.then = Some((s, WAITS));
            told = Some(Told::Name);
        }
        let say = said.and_then(|s| {
            let s = s.strip_prefix(NAME).unwrap_or(&s).trim().to_owned();
            SAYS.iter().find(|w| w.0 == s).map(|w| w.1)
        });
        if let Some(s) = say {
            (self.both, self.then, self.deaf) = (None, None, RATE / 2);
            return Some(Told::Do(s));
        }
        told
    }
}

/// The engine as it was published, with nothing else that has to be there.
const FROM: &str = "https://api.nuget.org/v3-flatcontainer/org.k2fsa.sherpa.onnx.runtime.win-x64/2.0.4/org.k2fsa.sherpa.onnx.runtime.win-x64.2.0.4.nupkg";
const SUM: &str = "0be6ec94ff038281433a58a7f88d28f44efd33f6b2e7d72d2200e02df3f7d40d";
const PARTS: [(&str, &str); 2] =
    [("onnxruntime.dll", "7f66f939a881baf4f46a2216496798edf4a1429878b646d12674aa62f27d8a25"), ("sherpa-onnx-c-api.dll", "ed3560d8abd22766f97c873c00e51701fa92be2a2b9a20646e21a8cde681fb6a")];
const MODEL: [(&str, &[u8]); 3] =
    [("encoder.onnx", include_bytes!("../assets/call/encoder.onnx")), ("decoder.onnx", include_bytes!("../assets/call/decoder.onnx")), ("joiner.onnx", include_bytes!("../assets/call/joiner.onnx"))];
const TOKENS: &str = include_str!("../assets/call/tokens.txt");

fn right(dir: &Path) -> bool {
    PARTS.iter().all(|(name, sum)| fs::read(dir.join(name)).is_ok_and(|b| update::sum(&b) == *sum))
}
/// All that is needed, in a folder of its own.
fn set_up(dir: &Path, tell: &dyn Fn(Told)) -> Tried<()> {
    fs::create_dir_all(dir)?;
    for (name, what) in MODEL {
        if fs::read(dir.join(name)).ok().as_deref() != Some(what) {
            fs::write(dir.join(name), what)?;
        }
    }
    if right(dir) {
        return Ok(());
    }
    tell(Told::State(State::Fetching));
    let all = online::fresh(FROM).map_err(|e| format!("The engine did not come: {e}"))?;
    if update::sum(&all) != SUM {
        return Err("What arrived is not what was published".into());
    }
    let packed = dir.join("engine.zip");
    fs::write(&packed, all)?;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").ok_or("no Windows")?).join("System32").join("tar.exe");
    let done = Command::new(tar).arg("-xf").arg("engine.zip").args(["--strip-components", "3", "runtimes/win-x64/native"]).current_dir(dir).creation_flags(CREATE_NO_WINDOW.0).status();
    let _ = fs::remove_file(packed);
    if !done?.success() || !right(dir) {
        return Err("The engine could not be unpacked".into());
    }
    Ok(())
}

/// It listens as long as this is there.
pub struct Call(Arc<AtomicBool>);
impl Call {
    pub fn new(dir: PathBuf, tap: Tap, tell: impl Fn(Told) + Send + 'static) -> Call {
        let quit = Arc::new(AtomicBool::new(false));
        let over = quit.clone();
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let tell = |t: Told| {
                if !over.load(Relaxed) {
                    tell(t);
                }
            };
            let mut said = String::new();
            while !over.load(Relaxed) {
                let wait = match run(&dir, &tap, &tell, &over) {
                    Ok(()) => 0,
                    Err(e) => {
                        let e = e.to_string();
                        if e != said {
                            eprintln!("Nobody listens {e}");
                            tell(Told::State(State::Fails(e.clone())));
                            said = e;
                        }
                        // A microphone may be plugged in, or the internet may be back.
                        20
                    }
                };
                if wait == 0 {
                    said.clear();
                }
                for _ in 0..wait {
                    if !over.load(Relaxed) {
                        thread::sleep(Duration::from_millis(250));
                    }
                }
            }
        });
        Call(quit)
    }
}
impl Drop for Call {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}
/// Until another microphone or other loudspeakers are used.
fn run(dir: &Path, tap: &Tap, tell: &dyn Fn(Told), quit: &AtomicBool) -> Tried<()> {
    set_up(dir, tell)?;
    let engine = Engine::new(dir, TOKENS)?;
    // For tests: a file is what the microphone hears, as if it were said now.
    if let Some(file) = std::env::var_os("RUSTY_MIC").filter(|_| cfg!(debug_assertions)) {
        return pretend(&engine, &fs::read(file)?, tell, quit);
    }
    let mut pair = mic::Pair::open(tap.through().as_deref())?;
    tell(Told::State(State::Listens(pair.name.clone())));
    let (mut echo, mut listener) = (Echo::new(), Listener::new(&engine));
    let mut looked = Instant::now();
    while !quit.load(Relaxed) {
        pair.wait()?;
        while let Some((mut sound, played)) = pair.step() {
            echo.run(&mut sound, &played);
            if let Some(t) = listener.hear(&sound) {
                tell(t);
            }
        }
        if looked.elapsed().as_secs() >= 2 {
            looked = Instant::now();
            if !pair.same(tap.through().as_deref()) {
                break;
            }
        }
    }
    Ok(())
}
fn pretend(engine: &Engine, file: &[u8], tell: &dyn Fn(Told), quit: &AtomicBool) -> Tried<()> {
    tell(Told::State(State::Listens("A file".into())));
    let (mut listener, began) = (Listener::new(engine), Instant::now());
    for (n, s) in file[44..].as_chunks::<{ STEP * 2 }>().0.iter().enumerate() {
        while began.elapsed().as_secs_f32() < (n * STEP) as f32 / RATE as f32 && !quit.load(Relaxed) {
            thread::sleep(Duration::from_millis(5));
        }
        let sound: [f32; STEP] = std::array::from_fn(|i| i16::from_le_bytes([s[i * 2], s[i * 2 + 1]]) as f32 / 32768.0);
        if let Some(t) = listener.hear(&sound) {
            eprintln!("{:.2} {t:?}", began.elapsed().as_secs_f32());
            tell(t);
        }
    }
    while !quit.load(Relaxed) {
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_word_has_a_sound() {
        for (what, _) in SAYS.iter().chain([&(NAME, Say::Never)]) {
            for w in what.split(' ') {
                let s = words::SOUNDS.iter().find(|s| s.0 == w).unwrap_or_else(|| panic!("{w}"));
                assert!(s.1.split(' ').all(|p| TOKENS.lines().any(|t| t.split(' ').next() == Some(p))), "{w}");
            }
        }
        assert_eq!(spoken("go back", 1.5), "G OW1 B AE1 K :1.5 #0.1 @go_back");
    }
    /// A file with two sides has what was played on the right, which is taken away.
    fn wav(path: &str) -> Vec<f32> {
        let b = fs::read(path).unwrap();
        let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
        let all: Vec<f32> = b[at..].as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s) as f32 / 32768.0).collect();
        if b[22] == 1 {
            return all;
        }
        let (mut echo, mut out, mut was) = (Echo::new(), vec![], vec![]);
        for s in all.as_chunks::<{ STEP * 2 }>().0 {
            let mut sound = std::array::from_fn(|i| s[i * 2]);
            was.extend(sound);
            echo.run(&mut sound, &std::array::from_fn(|i| [s[i * 2 + 1]; 2]));
            out.extend(sound);
        }
        let loud = |s: &[f32]| s[RATE * 3..RATE * 6].iter().map(|s| s * s).sum::<f32>();
        println!("LESS {:.1}", 10.0 * (loud(&was) / loud(&out)).log10());
        out
    }
    /// `RUSTY_CALLS` is a list of files, `RUSTY_CALL_DIR` a folder for the engine, `RUSTY_GAIN` how loud they are.
    #[test]
    #[ignore]
    fn it_hears() {
        let dir = PathBuf::from(std::env::var_os("RUSTY_CALL_DIR").unwrap());
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        set_up(&dir, &|t| println!("{t:?}")).unwrap();
        let engine = Engine::new(&dir, TOKENS).unwrap();
        let gain: f32 = std::env::var("RUSTY_GAIN").map_or(1.0, |g| g.parse().unwrap());
        let (mut time, mut busy) = (0.0, Duration::ZERO);
        for f in fs::read_to_string(std::env::var("RUSTY_CALLS").unwrap()).unwrap().lines() {
            let (all, mut l, began) = (wav(f), Listener::new(&engine), Instant::now());
            let mut at = 0;
            for s in all.as_chunks::<STEP>().0 {
                at += STEP;
                match l.hear(&s.map(|s| s * gain)) {
                    Some(Told::Do(s)) => println!("DO|{f}|{s:?}|{:.2}|{:.2}", at as f32 / RATE as f32, all.len() as f32 / RATE as f32),
                    Some(Told::Name) => println!("NAME|{f}"),
                    _ => (),
                }
            }
            busy += began.elapsed();
            time += all.len() as f32 / RATE as f32;
        }
        println!("BUSY {:.1} % of {time:.0} s", busy.as_secs_f32() / time * 100.0);
    }
}
