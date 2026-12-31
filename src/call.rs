//! "Rusty, next." The microphone is only looked at on this PC, for these few sentences: nothing of it is kept or
//! sent. The voice model is part of the player; the engine for it is fetched once, when this is switched on.
mod echo;
mod engine;
mod learn;
mod mic;
mod net;
mod phrase;
mod spell;
mod words;

use crate::{online, sound::Tap, update};
use echo::{Echo, STEP};
use engine::{Engine, Stream};
use learn::{Found, Heard, Pupil, Taught, Teacher};
pub use learn::{TIMES, WORDS};
use net::Net;
pub use spell::Ready;
use spell::{Clerk, Done, Meant, LONGEST};
use std::{
    collections::VecDeque,
    error::Error,
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{channel, Receiver, Sender},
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
    /// A name may follow this one, but not the next.
    Play,
    On,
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
    /// The words of the song, shown or not.
    Words(bool),
    /// Songs like this one.
    Like,
    /// It ends after so many minutes, or after this song.
    Sleep(u8),
    Never,
}
/// What counts of that which the larger model has understood, after the small one heard `or`, or "stop" (`when`).
/// It must never turn "play" or "stop" into another song.
fn settled(meant: Option<Meant>, or: Option<Say>, when: bool) -> Option<Meant> {
    let other = |s: &Say| matches!(s, Say::Next | Say::Back);
    match meant {
        // Only what sounds like it is worth hearing after that, and when to stop, or that it shall not.
        Some(Meant::Do(s)) if when => matches!(s, Say::Louder | Say::Quieter | Say::Sleep(_) | Say::Never).then_some(Meant::Do(s)),
        Some(Meant::Song(_)) if when => None,
        Some(Meant::Do(s)) if or == Some(Say::Play) && other(&s) => Some(Meant::Do(Say::Play)),
        // "Play the next song" is no name.
        Some(Meant::Song(n)) => {
            let bare = n.strip_prefix("the ").unwrap_or(&n);
            let says = SAYS.iter().find(|s| s.0 == bare && other(&s.1));
            Some(says.map_or(Meant::Song(n.clone()), |s| Meant::Do(s.1)))
        }
        m => m,
    }
}
const SAYS: [(&str, Say); 57] = [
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
    ("continue", Say::On),
    ("resume", Say::On),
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
    ("show lyrics", Say::Words(true)),
    ("show the lyrics", Say::Words(true)),
    ("hide lyrics", Say::Words(false)),
    ("hide the lyrics", Say::Words(false)),
    ("more like this", Say::Like),
    ("sleep after this song", Say::Sleep(0)),
    ("sleep in five minutes", Say::Sleep(5)),
    ("sleep in ten minutes", Say::Sleep(10)),
    ("sleep in fifteen minutes", Say::Sleep(15)),
    ("sleep in twenty minutes", Say::Sleep(20)),
    ("sleep in thirty minutes", Say::Sleep(30)),
    ("sleep in half an hour", Say::Sleep(30)),
    ("sleep in forty five minutes", Say::Sleep(45)),
    ("sleep in one hour", Say::Sleep(60)),
    ("sleep in an hour", Say::Sleep(60)),
    ("never mind", Say::Never),
];
const NAME: &str = "rusty";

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
    /// This, and not "stop", as it was understood before.
    Rather(Say),
    /// Nothing came.
    Nothing,
    /// Which of the words are known in the voice of the user.
    Known(Vec<bool>),
    /// This word was shown so many times now.
    Shown(usize, usize),
    /// It was too different from the times before.
    Other,
    /// The microphone is switched off, or on again.
    Muted(bool),
    /// While a word is shown: somebody speaks.
    Hears(bool),
    /// Play this, whatever it is.
    Song(String),
    /// A song was wanted, but not understood. It listens for the name.
    Which,
    /// How far the model for that is.
    Names(Ready),
}
pub enum Ask {
    /// The name of a song comes now, and nothing before it.
    Which,
    /// Whether songs can be asked for by their names.
    Names(bool),
    /// Listen how this word is said, or no longer.
    Teach(Option<usize>),
    Forget,
    /// Whether it learns from what it hears.
    Learn(bool),
}

/// So much is heard once more when something begins: the engine wants to know what was before a word.
const BEFORE: usize = RATE * 5 / 4;
/// It waits for so long after its name, and listens for so long after it got silent.
const WAITS: usize = RATE * 6;
const STAYS: usize = RATE * 3 / 2;
/// Who goes on speaking after the name is not told that somebody listens, only who waits, or at the latest after this.
const STILL: usize = RATE * 3 / 10;
const SPEAKS: usize = RATE;
/// "Play" was heard, or something unknown after the name: what is said until it is silent for so long may be a song.
const ENDS: usize = RATE * 6 / 10;
/// After a word that is only checked it does not wait so long, and so much of what follows may still be its end.
const ALONE: usize = RATE * 35 / 100;
/// "Back" sounds like the middle of some Arabic sentences, which would go on at once.
const GOES_ON: usize = RATE / 8;
/// Who says "play" and thinks about the name has so long.
const THINKS: usize = RATE * 11 / 10;
/// And who was asked for it.
const ANSWERS: usize = RATE * 6;
const REST: usize = RATE * 15 / 100;
/// Who says no more than its name and one word needs less than this.
const SHORT: usize = RATE;
/// "Rusty, play" is not longer than this.
const CALLED: usize = RATE * 5 / 2;

/// Somebody may be saying the name of a song.
struct Song {
    /// How much of what was heard since then was loud.
    loud: usize,
    /// It was "play" for certain, and only a name may still come.
    sure: bool,
    /// What was understood, and what is done if it was no song. The larger model has to agree with a guess.
    say: Say,
    guess: bool,
}
/// The sound that may have the name of a song in it, and what is done otherwise.
struct Named {
    sound: Vec<f32>,
    say: Option<Say>,
    /// It came after "stop", which is done already: perhaps it says when.
    when: bool,
    /// Done only if the larger model agrees.
    guess: Option<Say>,
    /// It should be the name of a song, and nothing else.
    name: bool,
}

/// Finds the sentences in a sound. While it is silent, it does nothing.
struct Listener<'a> {
    engine: &'a Engine,
    whole: String,
    rest: String,
    /// One waits for a whole sentence and one for the name, as either finds some that the other one does not.
    both: Option<[Stream<'a>; 2]>,
    /// What comes after the name, and for how long.
    then: Option<(Stream<'a>, usize)>,
    /// How long nobody has spoken, and whether it said that it listens.
    still: usize,
    told: bool,
    before: VecDeque<f32>,
    /// How loud it is when nobody speaks.
    floor: f32,
    /// And when somebody does.
    most: f32,
    awake: usize,
    asleep: bool,
    /// Knows other languages, and the voice of the user.
    pupil: Option<Pupil<'a>>,
    /// Whether names of songs are wanted, all that was said last, and one that is said now.
    names: bool,
    tape: VecDeque<f32>,
    /// Which of the last steps were loud.
    voice: VecDeque<usize>,
    song: Option<Song>,
    /// How long ago it heard the word that all of this is about, and how much was loud since somebody was asked
    /// what was said.
    age: usize,
    spoke: usize,
    /// It waits for a name so long, and so much of it was heard.
    which: Option<(usize, usize)>,
    /// How much was loud since its name was heard, unless that was looked at already.
    after: Option<usize>,
    /// "Stop" was said, and this long ago; so much was loud since then.
    stopped: Option<(usize, usize)>,
    named: Option<Named>,
}
impl<'a> Listener<'a> {
    fn new(engine: &'a Engine, pupil: Option<Pupil<'a>>) -> Listener<'a> {
        let whole = all_spoken(&format!("{NAME} "), 1.5);
        Listener {
            engine,
            whole,
            rest: all_spoken("", 1.0),
            both: None,
            then: None,
            before: VecDeque::new(),
            floor: 1e-6,
            most: 0.0,
            awake: 0,
            asleep: true,
            still: 0,
            told: false,
            pupil,
            names: false,
            tape: VecDeque::new(),
            voice: VecDeque::new(),
            song: None,
            age: 0,
            spoke: 0,
            which: None,
            after: None,
            stopped: None,
            named: None,
        }
    }
    /// Nobody speaks, and it waits for nothing.
    fn rests(&self) -> bool {
        self.both.is_none() && self.then.is_none() && self.song.is_none() && self.stopped.is_none() && self.which.is_none()
    }
    /// Begin again: what was heard until now is over.
    fn done(&mut self) {
        (self.both, self.then, self.after, self.song, self.which) = (None, None, None, None, None);
        self.before.clear();
    }
    /// The larger model has answered it, so the patterns need not.
    fn over(&mut self) {
        self.done();
        if let Some(p) = &mut self.pupil {
            p.forget();
        }
    }
    /// The last sound, so many samples of it.
    fn last(&self, many: usize) -> Vec<f32> {
        self.tape.iter().skip(self.tape.len().saturating_sub(many.min(LONGEST))).copied().collect()
    }
    /// "Play" was all until now, but the name may follow.
    fn plays(&mut self) {
        self.over();
        self.song = Some(Song { loud: self.spoke, sure: true, say: Say::Play, guess: false });
    }
    /// The next thing that is said is a name.
    fn asks(&mut self) {
        self.over();
        self.which = Some((ANSWERS, 0));
    }
    fn write(&mut self, long: usize, say: Option<Say>, guess: Option<Say>) {
        (self.age, self.spoke) = (long, 0);
        self.named = Some(Named { sound: self.last(long + CALLED), say, when: false, guess, name: false });
    }
    /// "Play" was heard, and now it depends on what follows.
    fn song(&mut self, new: usize) -> Option<Told> {
        let s = self.song.as_mut()?;
        if self.still == 0 {
            s.loud += new;
        }
        let (say, guess, sure, quiet) = (s.say, s.guess, s.sure, s.loud <= REST);
        let wait = match say {
            Say::Back if quiet && !guess => GOES_ON,
            Say::Play if sure && quiet => THINKS,
            Say::Play => ENDS,
            _ if guess || quiet && self.voice.iter().sum::<usize>() < SHORT => ALONE,
            _ => ENDS,
        };
        if self.still < wait && self.age < LONGEST - CALLED {
            return None;
        }
        self.song = None;
        if quiet && !guess && (sure || say != Say::Play) {
            return Some(Told::Do(say));
        }
        self.write(self.age, (!guess).then_some(say), guess.then_some(say));
        None
    }
    /// Somebody was asked for the name of a song.
    fn answer(&mut self, new: usize) -> Option<Told> {
        let (left, loud) = self.which.as_mut()?;
        *left = left.saturating_sub(new);
        if self.still == 0 {
            *loud += new;
        }
        let (left, loud) = (*left, *loud);
        if loud > REST * 2 && (self.still >= ENDS || left == 0) {
            self.which = None;
            self.named = Some(Named { sound: self.last(ANSWERS - left + RATE / 4), say: None, when: false, guess: None, name: true });
        } else if left == 0 {
            self.which = None;
            return Some(Told::Nothing);
        }
        None
    }
    fn hear(&mut self, new: &[f32]) -> Option<Told> {
        self.before.extend(new);
        self.before.drain(..self.before.len().saturating_sub(BEFORE));
        let power = new.iter().map(|s| s * s).sum::<f32>() / new.len() as f32;
        self.floor = if power < self.floor { self.floor * 0.7 + power * 0.3 } else { (self.floor * 1.004).max(1e-9) };
        // Some microphones are wholly silent between the words. What they whisper then is not loud beside a voice.
        self.most = power.max(self.most * 0.985);
        let loud = power > (self.floor * 2.5 + 1e-8).max(self.most * 1e-3);
        self.still = if loud { 0 } else { self.still + new.len() };
        if self.names {
            self.tape.extend(new);
            self.tape.drain(..self.tape.len().saturating_sub(LONGEST));
            self.voice.push_back(if loud { new.len() } else { 0 });
            self.voice.drain(..self.voice.len().saturating_sub(CALLED / new.len()));
        }
        self.age = self.age.saturating_add(new.len());
        self.spoke += if loud { new.len() } else { 0 };
        if self.song.is_some() {
            return self.song(new.len());
        }
        if self.which.is_some() {
            return self.answer(new.len());
        }
        if let Some((long, much)) = &mut self.stopped {
            (*long, *much) = (*long + new.len(), *much + if loud { new.len() } else { 0 });
            let (long, much) = (*long, *much);
            if self.still >= ENDS || long >= LONGEST - CALLED {
                self.stopped = None;
                // Or "stop" was only the end of something longer.
                if much > REST * 2 || self.voice.iter().sum::<usize>() >= SHORT * 6 / 5 {
                    self.named = Some(Named { sound: self.last(long + CALLED), say: None, when: true, guess: None, name: false });
                }
            }
        }
        self.awake = if loud { STAYS } else { self.awake.saturating_sub(new.len()) };
        if self.awake == 0 && self.then.is_none() {
            self.both = None;
            self.asleep = true;
            if let Some(p) = &mut self.pupil {
                p.rest();
            }
            return None;
        }
        let fresh = self.both.is_none();
        let [whole, name] = self.both.get_or_insert_with(|| [self.engine.stream(&self.whole), self.engine.stream(&spoken(NAME, 1.5))]);
        let old: &[f32] = if fresh { self.before.make_contiguous() } else { new };
        let (mut said, mut named) = (whole.hear(old), name.hear(old).is_some_and(|n| n == NAME));
        let (mut told, mut shown, mut clear, mut guess) = (None, None, true, false);
        if let Some(p) = &mut self.pupil {
            if named {
                p.named();
            }
            match p.hear(if self.asleep { self.before.make_contiguous() } else { new }, self.then.is_some()) {
                Some(Found::Name) => named = true,
                Some(Found::Word(s, c, own)) => (shown, clear, guess) = (Some(s), c, !own),
                None => (),
            }
        }
        self.asleep = false;
        let mut since = None;
        if let Some((s, left)) = &mut self.then {
            said = said.or(s.hear(new));
            *left = left.saturating_sub(new.len());
            if !self.told && (self.still >= STILL || *left <= WAITS - SPEAKS) {
                self.told = true;
                told = Some(Told::Name);
            }
            if let Some(a) = &mut self.after {
                *a += if loud { new.len() } else { 0 };
                // Its name may have been understood only after the rest was said.
                if self.still >= ENDS && (*a > REST * 2 || self.voice.iter().sum::<usize>() >= SHORT * 4 / 5) {
                    // Something was said that is not one of the sentences.
                    since = Some(WAITS - *left + RATE * 3 / 2);
                    *a = 0;
                    self.voice.clear();
                }
            }
            if *left == 0 {
                self.then = None;
                told = Some(Told::Nothing);
            }
        } else if named && said.is_none() {
            let mut s = self.engine.stream(&self.rest);
            said = s.hear(self.before.make_contiguous());
            self.then = Some((s, WAITS));
            self.told = false;
            self.after = self.names.then_some(0);
        }
        if let Some(many) = since {
            self.write(many - CALLED.min(many), None, None);
        }
        let say = said.and_then(|s| {
            let s = s.strip_prefix(NAME).unwrap_or(&s).trim().to_owned();
            SAYS.iter().find(|w| w.0 == s).map(|w| w.1)
        });
        // شغل, "play", sounds a little like "shuffle".
        let doubt = say.is_none() && !clear || say == Some(Say::Shuffle);
        let said_none = say.is_none();
        let say = say.or(shown);
        if let Some(s) = say {
            // The next sentence may begin at once; only what was heard until now is over.
            let told = self.told && self.then.is_some();
            self.done();
            self.stopped = (self.names && s == Say::Pause).then_some((0, 0));
            if let Some(p) = self.pupil.as_mut().filter(|_| shown.is_none()) {
                p.forget();
            }
            let guess = guess && said_none;
            if self.names && (matches!(s, Say::Play | Say::Back) || doubt || guess) {
                (self.stopped, self.named) = (None, None);
                self.age = 0;
                self.song = Some(Song { loud: 0, sure: false, say: s, guess });
                // The music gets quieter for the rest of it.
                return (!told).then_some(Told::Name);
            }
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
pub struct Call(Arc<AtomicBool>, Sender<Ask>);
impl Call {
    pub fn new(dir: PathBuf, tap: Tap, tell: impl Fn(Told) + Send + 'static) -> Call {
        let quit = Arc::new(AtomicBool::new(false));
        let over = quit.clone();
        let (ask, asked) = channel();
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let tell = |t: Told| {
                if !over.load(Relaxed) {
                    tell(t);
                }
            };
            let mut said = String::new();
            while !over.load(Relaxed) {
                let wait = match run(&dir, &tap, &tell, &over, &asked) {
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
        Call(quit, ask)
    }
    pub fn ask(&self, what: Ask) {
        let _ = self.1.send(what);
    }
}
impl Drop for Call {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}
/// What was shown on purpose, and what was heard in passing.
const OWN: &str = "voice.bin";
const MORE: &str = "heard.bin";
/// All that is done with what the microphone hears.
struct Ear<'a> {
    engine: &'a Engine,
    net: &'a Net,
    listener: Listener<'a>,
    dir: PathBuf,
    own: Taught,
    /// What was heard since then, whether that is wanted, and the last of it, which may still be taken back.
    more: Taught,
    learns: bool,
    last: Option<(Heard, usize)>,
    stale: bool,
    /// The word that is shown just now, and how it was said until now.
    teach: Option<(usize, Teacher, Vec<learn::Shown>)>,
    others: usize,
    /// Writes down the names of songs, if that is wanted, which one it is asked for, what is done if it was
    /// none, and whether the clerk is ready.
    clerk: Option<Clerk>,
    turn: u32,
    or: Option<Say>,
    when: bool,
    /// What may be learned if the larger model agrees.
    heard: Option<Heard>,
    /// How many answers are still to come.
    #[cfg(test)]
    open: usize,
    waits: bool,
}
impl<'a> Ear<'a> {
    fn new(engine: &'a Engine, net: &'a Net, dir: &Path, tell: &dyn Fn(Told)) -> Ear<'a> {
        let (own, more) = (Taught::load(&dir.join(OWN)), Taught::load(&dir.join(MORE)));
        tell(Told::Known(own.known()));
        let listener = Listener::new(engine, Some(Pupil::new(net, &own, &more)));
        Ear {
            engine,
            net,
            listener,
            dir: dir.to_owned(),
            own,
            more,
            learns: false,
            last: None,
            stale: false,
            teach: None,
            others: 0,
            clerk: None,
            turn: 0,
            or: None,
            when: false,
            heard: None,
            #[cfg(test)]
            open: 0,
            waits: false,
        }
    }
    fn renew(&mut self) {
        let nothing = Taught::read(b"", WORDS.len());
        self.listener = Listener::new(self.engine, Some(Pupil::new(self.net, &self.own, if self.learns { &self.more } else { &nothing })));
        self.listener.names = self.waits;
        self.stale = false;
    }
    /// What the clerk has done since.
    fn written(&mut self, tell: &dyn Fn(Told)) {
        while let Some(d) = self.clerk.as_ref().and_then(|c| c.done.try_recv().ok()) {
            self.wrote(d, tell);
        }
    }
    fn wrote(&mut self, d: Done, tell: &dyn Fn(Told)) {
        #[cfg(test)]
        if matches!(d, Done::Wrote(..)) {
            self.open -= 1;
        }
        match d {
            Done::Ready(r) => {
                self.waits = r == Ready::Yes;
                self.listener.names = self.waits;
                tell(Told::Names(r));
            }
            Done::Wrote(turn, meant) if turn == self.turn => match settled(meant, self.or, self.when) {
                // It has stopped already. Something else may have been meant: when to stop, or not that at all.
                Some(Meant::Do(s)) if self.when => {
                    self.last = None;
                    self.listener.over();
                    tell(Told::Rather(s));
                }
                // Whoever says "play" may still think about the name.
                Some(Meant::Do(Say::Play)) if !self.when => self.listener.plays(),
                // More than "play" was said, so to go on with the last song would be wrong.
                None if self.or == Some(Say::Play) => {
                    self.listener.asks();
                    tell(Told::Which);
                }
                Some(m) if !self.when => {
                    self.last = self.heard.take().filter(|h| self.learns && m == Meant::Do(h.say)).map(|h| (h, RATE * 5));
                    self.listener.over();
                    tell(match m {
                        Meant::Song(n) => Told::Song(n),
                        Meant::Do(s) => Told::Do(s),
                    });
                }
                _ => tell(self.or.take().map_or(Told::Nothing, Told::Do)),
            },
            Done::Wrote(..) => (),
        }
    }
    fn asked(&mut self, what: Ask, tell: &dyn Fn(Told)) {
        match what {
            Ask::Teach(word) => {
                (self.teach, self.others) = (word.filter(|w| *w < WORDS.len()).map(|w| (w, Teacher::default(), vec![])), 0);
                self.renew();
            }
            Ask::Which => self.listener.asks(),
            Ask::Names(on) => {
                self.turn += 1;
                self.waits = false;
                self.clerk = on.then(|| Clerk::new(self.dir.clone()));
                self.renew();
            }
            Ask::Learn(on) => {
                (self.learns, self.last) = (on, None);
                self.renew();
            }
            Ask::Forget => {
                for f in [OWN, MORE] {
                    let _ = fs::remove_file(self.dir.join(f));
                }
                (self.own, self.more, self.last) = (Taught::load(&self.dir.join(OWN)), Taught::load(&self.dir.join(MORE)), None);
                self.renew();
                tell(Told::Known(self.own.known()));
            }
        }
    }
    /// Who says something else right afterwards was misunderstood, and nothing is learned from that.
    fn follow(&mut self, told: Option<&Told>, long: usize) -> Tried<()> {
        if !self.learns {
            return Ok(());
        }
        if let Some(Told::Do(s)) = told {
            self.last = self.last.take().filter(|l| l.0.say == *s).map(|l| (l.0, 0));
        }
        if let Some((h, _)) = self.last.take_if(|l| {
            l.1 = l.1.saturating_sub(long);
            l.1 == 0
        }) {
            if let Some(i) = WORDS.iter().position(|w| *w == Some(h.say)) {
                self.more.add(0, h.name);
                self.more.add(i, h.word);
                self.more.save(&self.dir.join(MORE))?;
                self.stale = true;
            }
        }
        if let Some(Told::Do(_)) = told {
            let checked = self.heard.take().filter(|h| Some(&Told::Do(h.say)) == told);
            self.last = self.listener.pupil.as_mut().and_then(|p| p.heard.take()).or(checked).map(|h| (h, RATE * 5));
        }
        if self.stale && self.listener.rests() {
            self.renew();
        }
        Ok(())
    }
    fn hear(&mut self, sound: &[f32], tell: &dyn Fn(Told)) -> Tried<()> {
        let Some((word, teacher, shown)) = &mut self.teach else {
            self.written(tell);
            let sings = self.listener.song.is_some();
            let told = self.listener.hear(sound);
            if let Some(c) = &self.clerk {
                if let Some(n) = self.listener.named.take() {
                    self.turn += 1;
                    (self.or, self.when) = (n.say, n.when);
                    // It may not be learned by the next command.
                    self.heard = self.listener.pupil.as_mut().and_then(|p| p.heard.take());
                    #[cfg(test)]
                    {
                        self.open += 1;
                    }
                    c.write(self.turn, n.sound, n.guess, n.name);
                } else if !sings && self.listener.song.is_some() {
                    c.soon();
                }
                if matches!(told, Some(Told::Do(_))) {
                    // It was one of the sentences after all.
                    self.turn += 1;
                }
            }
            self.follow(told.as_ref(), sound.len())?;
            if let Some(t) = told {
                tell(t);
            }
            return Ok(());
        };
        let was = teacher.hears();
        let said = teacher.hear(sound);
        if teacher.hears() != was {
            tell(Told::Hears(!was));
        }
        let Some(said) = said else { return Ok(()) };
        let look = learn::look(self.net, &said)?;
        if look.looks.len() < 4 {
            return Ok(());
        }
        // Somebody else speaking, or a slip of the tongue. If it goes on, the times before were the wrong ones.
        if shown.iter().any(|s| learn::differ(s, &look) > learn::OTHER) {
            self.others += 1;
            if self.others < 2 {
                tell(Told::Other);
                return Ok(());
            }
            shown.clear();
        }
        self.others = 0;
        shown.push(look);
        let (word, n) = (*word, shown.len());
        if n >= TIMES {
            self.own.learn(word, std::mem::take(shown));
            self.own.save(&self.dir.join(OWN))?;
            // It is said in another way from now on.
            self.more.words[word].clear();
            self.more.save(&self.dir.join(MORE))?;
            self.teach = None;
        }
        tell(Told::Shown(word, n));
        Ok(())
    }
}

/// Until another microphone or other loudspeakers are used.
fn run(dir: &Path, tap: &Tap, tell: &dyn Fn(Told), quit: &AtomicBool, asked: &Receiver<Ask>) -> Tried<()> {
    set_up(dir, tell)?;
    let (engine, net) = (Engine::new(dir, TOKENS)?, Net::new(dir)?);
    let mut ear = Ear::new(&engine, &net, dir, tell);
    // For tests: a file is what the microphone hears, as if it were said now.
    if let Some(file) = std::env::var_os("RUSTY_MIC").filter(|_| cfg!(debug_assertions)) {
        return pretend(ear, &fs::read(file)?, tell, quit, asked);
    }
    let mut pair = mic::Pair::open(tap.through().as_deref())?;
    tell(Told::State(State::Listens(pair.name.clone())));
    let mut echo = Echo::new();
    let mut looked = Instant::now();
    let (mut muted, mut asked_at) = (false, Instant::now());
    while !quit.load(Relaxed) {
        pair.wait()?;
        if asked_at.elapsed().as_millis() >= 300 && {
            asked_at = Instant::now();
            pair.muted() != muted
        } {
            muted = !muted;
            tell(Told::Muted(muted));
        }
        asked.try_iter().for_each(|a| ear.asked(a, tell));
        while let Some((mut sound, played)) = pair.step() {
            echo.run(&mut sound, &played);
            ear.hear(&sound, tell)?;
        }
        // Who shows a word is not interrupted.
        if looked.elapsed().as_secs() >= 2 && ear.teach.is_none() {
            looked = Instant::now();
            if !pair.same(tap.through().as_deref()) {
                break;
            }
        }
    }
    Ok(())
}
fn pretend(mut ear: Ear, file: &[u8], tell: &dyn Fn(Told), quit: &AtomicBool, asked: &Receiver<Ask>) -> Tried<()> {
    tell(Told::State(State::Listens("A file".into())));
    let began = Instant::now();
    let tell = |t: Told| {
        eprintln!("{:.2} {t:?}", began.elapsed().as_secs_f32());
        tell(t);
    };
    for (n, s) in file[44..].as_chunks::<{ STEP * 2 }>().0.iter().enumerate() {
        while began.elapsed().as_secs_f32() < (n * STEP) as f32 / RATE as f32 && !quit.load(Relaxed) {
            thread::sleep(Duration::from_millis(5));
        }
        asked.try_iter().for_each(|a| ear.asked(a, &tell));
        let sound: [f32; STEP] = std::array::from_fn(|i| i16::from_le_bytes([s[i * 2], s[i * 2 + 1]]) as f32 / 32768.0);
        ear.hear(&sound, &tell)?;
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
    pub(super) fn wav(path: &str) -> Vec<f32> {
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
        let (engine, net) = (Engine::new(&dir, TOKENS).unwrap(), Net::new(&dir).unwrap());
        // For comparing: without what was shown, or with the patterns of some voices only.
        let own = std::env::var_os("RUSTY_OWN").map_or_else(|| Taught::read(b"", WORDS.len()), |f| Taught::load(Path::new(&f)));
        let more = std::env::var_os("RUSTY_MORE").map_or_else(|| Taught::read(b"", WORDS.len()), |f| Taught::load(Path::new(&f)));
        let pupil = || std::env::var_os("RUSTY_ENGLISH").is_none().then(|| Pupil::new(&net, &own, &more));
        let gain: f32 = std::env::var("RUSTY_GAIN").map_or(1.0, |g| g.parse().unwrap());
        // With `RUSTY_OUT` what was understood is kept there, as if nobody had taken it back.
        let (out, mut kept) = (std::env::var_os("RUSTY_OUT"), more.clone());
        let (mut time, mut busy) = (0.0, Duration::ZERO);
        // With `RUSTY_NAMES` names of songs are written down as well.
        let clerk = std::env::var_os("RUSTY_NAMES").map(|_| Clerk::new(dir.clone()));
        for f in fs::read_to_string(std::env::var("RUSTY_CALLS").unwrap()).unwrap().lines() {
            // Afterwards it is quiet for a moment, as in a room.
            let mut all = wav(f);
            all.extend((0..RATE).map(|i| (i * 7919 % 101) as f32 * 1e-5 - 5e-4));
            let (mut l, mut began) = (Listener::new(&engine, pupil()), Instant::now());
            l.names = clerk.is_some();
            println!("FILE|{f}");
            let mut at = 0;
            for s in all.as_chunks::<STEP>().0 {
                at += STEP;
                let mut done = false;
                match l.hear(&s.map(|s| s * gain)).inspect(|t| done |= matches!(t, Told::Do(_))) {
                    Some(Told::Do(s)) => {
                        println!("DO|{f}|{s:?}|{:.2}|{:.2}", at as f32 / RATE as f32, all.len() as f32 / RATE as f32 - 1.0);
                        if let Some(h) = l.pupil.as_mut().and_then(|p| p.heard.take()) {
                            println!("KEPT|{f}|{:?}", h.say);
                            kept.add(0, h.name);
                            kept.add(WORDS.iter().position(|w| *w == Some(h.say)).unwrap(), h.word);
                        }
                    }
                    Some(Told::Name) => println!("NAME|{f}|{:.2}", at as f32 / RATE as f32),
                    _ => (),
                }
                if let Some((clerk, n)) = clerk.as_ref().zip(l.named.take()).filter(|_| !done) {
                    let (now, t) = (Instant::now(), at as f32 / RATE as f32);
                    clerk.write(0, n.sound, n.guess, n.name);
                    let name = clerk.done.iter().find_map(|d| if let Done::Wrote(_, n) = d { Some(n) } else { None }).unwrap();
                    let name = name.filter(|m| !n.when || matches!(m, Meant::Do(s) if *s != Say::Pause));
                    let song = if let Some(Meant::Song(s)) = &name { s } else { "-" };
                    println!("SONG|{f}|{song}|{t:.2}|{:?}|{:.2}", n.say, now.elapsed().as_secs_f32());
                    began += now.elapsed();
                    match (name, n.say) {
                        (Some(Meant::Song(_)), _) => l.over(),
                        (Some(Meant::Do(s)), _) | (None, Some(s)) => {
                            l.over();
                            println!("DO|{f}|{s:?}|{:.2}|{:.2}", t + now.elapsed().as_secs_f32(), all.len() as f32 / RATE as f32 - 1.0);
                        }
                        _ => (),
                    }
                }
            }
            busy += began.elapsed();
            time += all.len() as f32 / RATE as f32;
        }
        if let Some(o) = out {
            kept.save(Path::new(&o)).unwrap();
        }
        println!("BUSY {:.1} % of {time:.0} s", busy.as_secs_f32() / time * 100.0);
    }
    /// The same with the larger model, and all that is asked and answered with it. It does not have to be quick here, so
    /// the recording waits while the model works.
    #[test]
    #[ignore = "needs the model and recordings"]
    fn it_is_asked() {
        let dir = PathBuf::from(std::env::var_os("RUSTY_CALL_DIR").unwrap());
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (engine, net) = (Engine::new(&dir, TOKENS).unwrap(), Net::new(&dir).unwrap());
        let mut clerk = Some(Clerk::new(dir.clone()));
        for f in fs::read_to_string(std::env::var("RUSTY_CALLS").unwrap()).unwrap().lines() {
            let mut all = wav(f);
            all.extend((0..RATE * 2).map(|i| (i * 7919 % 101) as f32 * 1e-5 - 5e-4));
            let mut ear = Ear::new(&engine, &net, &dir, &|_| ());
            ear.clerk = clerk.take();
            (ear.waits, ear.listener.names) = (true, true);
            println!("FILE|{f}");
            for (n, s) in all.as_chunks::<STEP>().0.iter().enumerate() {
                let tell = |t: Told| {
                    let (at, long) = ((n + 1) as f32 * STEP as f32 / RATE as f32, all.len() as f32 / RATE as f32 - 2.0);
                    match t {
                        Told::Do(s) | Told::Rather(s) => println!("DO|{f}|{s:?}|{at:.2}|{long:.2}"),
                        Told::Song(s) => println!("SONG|{f}|{s}|{at:.2}|{long:.2}"),
                        Told::Which => println!("WHICH|{f}|Which|{at:.2}|{long:.2}"),
                        _ => (),
                    }
                };
                let turn = ear.turn;
                ear.hear(s, &tell).unwrap();
                while ear.turn != turn && ear.open > 0 {
                    let d = ear.clerk.as_ref().unwrap().done.recv().unwrap();
                    ear.wrote(d, &tell);
                }
            }
            clerk = ear.clerk.take();
        }
    }
    #[test]
    fn play_and_stop_never_become_another_song() {
        let to = |s| Some(Meant::Do(s));
        for s in [Say::Next, Say::Back, Say::Again, Say::Play] {
            assert_eq!(settled(to(s), None, true), None);
        }
        assert_eq!(settled(Some(Meant::Song("hello".into())), None, true), None);
        assert_eq!(settled(to(Say::Sleep(10)), None, true), to(Say::Sleep(10)));
        assert_eq!(settled(to(Say::Next), Some(Say::Play), false), to(Say::Play));
        assert_eq!(settled(to(Say::Next), None, false), to(Say::Next));
        assert_eq!(settled(Some(Meant::Song("the next song".into())), Some(Say::Play), false), to(Say::Next));
        let song = Some(Meant::Song("next to me".into()));
        assert_eq!(settled(song.clone(), Some(Say::Play), false), song);
    }
    /// Makes the file with the Arabic sentences: `RUSTY_SHOWN` is a folder with `voice_word_time.wav`, `RUSTY_LEAVE` a
    /// voice that is left out, `RUSTY_OUT` the file.
    #[test]
    #[ignore]
    fn it_learns_arabic() {
        let var = |n| std::env::var(n).unwrap_or_default();
        let (net, mut all) = (Net::new(Path::new(&var("RUSTY_CALL_DIR"))).unwrap(), Taught::read(b"", learn::ARABIC.len()));
        let mut shown: Vec<Vec<learn::Shown>> = learn::ARABIC.iter().map(|_| vec![]).collect();
        let mut files: Vec<PathBuf> = fs::read_dir(var("RUSTY_SHOWN")).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        for f in files {
            let name = f.file_stem().unwrap().to_string_lossy().into_owned();
            let mut parts = name.rsplit('_');
            let (_, word, voice) = (parts.next(), parts.next().unwrap(), parts.next().unwrap());
            if voice != var("RUSTY_LEAVE") {
                shown[word.parse::<usize>().unwrap()].push(learn::look(&net, &wav(&f.to_string_lossy())).unwrap());
            }
        }
        shown.into_iter().enumerate().for_each(|(i, s)| all.learn(i, s));
        all.save(Path::new(&var("RUSTY_OUT"))).unwrap();
    }
    #[test]
    fn what_was_shown_is_kept() {
        let file = std::env::temp_dir().join(format!("rusty-voice-{}.bin", std::process::id()));
        let mut t = Taught::load(&file);
        assert!(t.known().iter().all(|k| !k));
        t.words[2] = vec![vec![std::array::from_fn(|i| i as f32 / 100.0 - 1.0); 5]; TIMES];
        t.save(&file).unwrap();
        let again = Taught::load(&file);
        assert!(again.known()[2] && again.words[2][1].len() == 5);
        assert!(again.words[2][0][4].iter().zip(&t.words[2][0][4]).all(|(a, b)| (a - b).abs() < 0.02));
        // Half a file is no reason to fail.
        let bytes = fs::read(&file).unwrap();
        fs::write(&file, &bytes[..bytes.len() - 331]).unwrap();
        assert_eq!(Taught::load(&file).words[2].len(), TIMES - 1);
        let _ = fs::remove_file(file);
    }
}
