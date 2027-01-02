//! The player without a page: its window is drawn by `draw`, its songs are played by `sound`.
mod afar;
mod call;
mod cards;
mod chant;
mod chorus;
mod dawn;
mod disc;
mod film;
mod home;
mod library;
mod mates;
pub mod mini;
mod mixes;
mod motion;
mod news;
mod pulse;
pub mod quest;
mod radio;
mod rest;
mod shelf;
pub mod singer;
mod teach;
mod tones;
mod tune;
mod wave;
mod year;

use crate::lists::{Lists, Shelf};
use crate::{
    art,
    color::{rgb, Color, Palette},
    cover::Art,
    draw::{decode, rect, Align, Bitmap, Gfx, Layer, Painter, Rect, TextStyle, MONO},
    facts,
    glass::Glass,
    heed, history,
    keep::{self, Keeper},
    kind, lyrics, online, pin, power, remote, scan_folder, scribe,
    session::Session,
    song,
    sound::{self, Heard, Sound},
    suggest, tube, update, web, Action, Covers, HUES, TYPES,
};
use cards::{Card, Do, What, TOOLS};
use disc::{Disc, Listened};
use library::{Get, Library};
use motion::*;
use news::News;
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{channel, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{ElementState, Event, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    keyboard::{Key, KeyCode, ModifiersState},
    platform::windows::{EventLoopBuilderExtWindows, IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{CursorIcon, Fullscreen, ResizeDirection, Theme, Window, WindowBuilder},
};
use windows::{
    core::{h, Interface, Result as Win},
    Foundation::TimeSpan,
    Win32::{
        Graphics::Dwm::DwmFlush,
        System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
        UI::WindowsAndMessaging::{MSG, WM_CHAR, WM_LBUTTONDOWN, WM_RBUTTONUP},
    },
    UI::Composition::{AnimationController, AnimationIterationBehavior, CompositionEasingFunction, CompositionObject, ContainerVisual, Visual},
};
use windows_numerics::{Vector2, Vector3};

const PICTURE: f32 = 33.0;
/// The waveform remembers five seconds, 48 values each.
const HISTORY: usize = 240;
const BANDS: usize = 64;
const BLEND: f64 = 5.0;
const ROW: f32 = 48.0;
/// How high the songs that could come next are.
const IDEAS: f32 = 78.0;
/// The same while it is folded.
const FOLDED: f32 = 30.0;
const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

struct Track {
    path: PathBuf,
    title: String,
    artist: String,
}
impl Track {
    fn new(path: PathBuf) -> Track {
        let (title, artist) = remote::names(&path);
        Track { path, title, artist }
    }
    fn name(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} - {}", self.artist, self.title)
        }
    }
    fn format(&self) -> String {
        match web::of(&self.path) {
            Some((web::SPOTIFY, _)) => "Spotify".into(),
            Some(_) => "YouTube".into(),
            None => self.path.extension().unwrap_or_default().to_string_lossy().to_uppercase(),
        }
    }
}

/// What can be touched.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Move,
    Add,
    Folder,
    Hue,
    Theme,
    Still,
    Queue,
    Minimize,
    Maximize,
    Close,
    Row(usize),
    /// One of the songs that could come next.
    Idea(usize),
    /// Shows them or not.
    Fold,
    /// Who sings the song that is on, and how many like it.
    Artist,
    Counts,
    Remove(usize),
    Heart(usize),
    /// Fetch a song of the web, to have it here.
    Keep(usize),
    /// The heart of the song that is on.
    Love,
    /// Another list.
    Shelves,
    List,
    Search,
    Clear,
    Lyrics,
    /// The lyrics come at the wrong moment.
    Sooner,
    Later,
    Live,
    Spectrum,
    Vinyl,
    /// The record in the window.
    Record,
    Film,
    Full,
    /// Who sings, quiet or not.
    Voice,
    Seek,
    Shuffle,
    Prev,
    Play,
    Next,
    Repeat,
    Mute,
    Volume,
    Speed,
    Line(usize),
    /// The search at the top.
    Tune,
    Settings,
    Help,
    /// On a card.
    Do(Do),
}
impl Spot {
    /// What it does, for those who wait with the pointer on it.
    fn button(self) -> bool {
        !matches!(self, Spot::Move | Spot::List | Spot::Counts | Spot::Search | Spot::Row(_) | Spot::Do(Do::Field(_)))
    }
}

#[derive(Debug, PartialEq)]
struct Verse {
    at: f64,
    words: Vec<(String, f64, f64)>,
}
fn stamp(s: &str) -> Option<f64> {
    let (m, s) = s.split_once(':')?;
    Some(m.parse::<u32>().ok()? as f64 * 60.0 + s.parse::<f64>().ok().filter(|s| *s >= 0.0)?)
}
/// Lines with times, or the bare lines if there are none.
fn verses(text: &str) -> Result<Vec<Verse>, Vec<String>> {
    let mut lines: Vec<(f64, &str)> = vec![];
    for row in text.lines() {
        let (mut rest, mut times) = (row.trim(), vec![]);
        while let Some((tag, r)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            times.extend(stamp(tag));
            rest = r.trim_start();
        }
        lines.extend(times.into_iter().map(|t| (t, rest)));
    }
    if lines.is_empty() {
        return Err(text.lines().map(|l| l.trim().to_owned()).collect());
    }
    let sooner = lyrics::sooner(text);
    lines.iter_mut().for_each(|l| l.0 = (l.0 - sooner).max(0.0));
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ends: Vec<f64> = (0..lines.len()).map(|i| lines.get(i + 1).map_or(lines[i].0 + 6.0, |l| l.0)).collect();
    // Some songs are sung slowly, and their words must not run ahead.
    let mut paces: Vec<f64> = lines.iter().zip(&ends).filter(|(l, _)| !l.1.is_empty()).map(|(l, next)| (next - l.0) * 0.92 / lyrics::size(l.1)).collect();
    paces.sort_by(f64::total_cmp);
    let pace = paces.get(paces.len() / 2).map_or(0.0, |p| p * 1.15).clamp(0.13, 0.6);
    Ok(breaks(lines.iter().zip(ends).map(|((at, row), next)| Verse { at: *at, words: timed(row, *at, next, pace, sooner) }).collect()))
}
/// An empty line wherever nobody sings for a while, also before the first one.
fn breaks(all: Vec<Verse>) -> Vec<Verse> {
    let mut out: Vec<Verse> = vec![];
    for v in all {
        let over = match out.last() {
            None => (v.at >= 3.0).then_some(0.0),
            Some(l) => l.words.last().map(|w| w.2 + 0.5).filter(|end| v.at - end >= 6.0),
        };
        if let Some(at) = over.filter(|_| !v.words.is_empty()) {
            out.push(Verse { at, words: vec![] });
        }
        out.push(v);
    }
    out
}
/// From when to when nobody sings, if this line is a break that is long enough to wait for its end.
fn pause_of(all: &[Verse], i: usize) -> Option<(f64, f64)> {
    let (v, next) = (all.get(i)?, all[i..].iter().find(|v| !v.words.is_empty())?);
    Some((v.at, next.at)).filter(|p| v.words.is_empty() && p.1 - p.0 >= 2.6)
}
/// When each word begins and ends. Some lyrics say so; for the others the time of the line is shared out.
fn timed(row: &str, at: f64, next: f64, pace: f64, sooner: f64) -> Vec<(String, f64, f64)> {
    let told: Vec<(f64, String)> = row.split('<').filter_map(|p| p.split_once('>')).filter_map(|(t, w)| Some((stamp(t)? - sooner, w.trim().to_owned()))).collect();
    if told.iter().any(|t| !t.1.is_empty()) {
        let ends = told.iter().skip(1).map(|t| t.0).chain([next]);
        return told.iter().zip(ends).filter(|(t, _)| !t.1.is_empty()).map(|(t, e)| (t.1.clone(), t.0, e)).collect();
    }
    let words: Vec<&str> = row.split_whitespace().collect();
    let size = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).count() as f64 + 1.5;
    let all: f64 = words.iter().map(|w| size(w)).sum();
    // Nobody sings through the whole of a long pause.
    let time = ((next - at) * 0.92).min(0.5 + all * pace);
    let mut from = at;
    words
        .iter()
        .map(|w| {
            let to = from + time * size(w) / all;
            (w.to_string(), std::mem::replace(&mut from, to), to)
        })
        .collect()
}
enum Sheet {
    None,
    Timed(Rc<Vec<Verse>>),
    Plain(Vec<String>),
}

/// The strength of each band, from low to high, 0 to 1.
fn bands(seen: &[[f32; 2]]) -> [f32; BANDS] {
    const N: usize = 1024;
    let mut re: Vec<f32> = seen[seen.len() - N..]
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let x = std::f32::consts::TAU * i as f32 / N as f32;
            (s[0] + s[1]) / 2.0 * (0.42 - 0.5 * x.cos() + 0.08 * (2.0 * x).cos())
        })
        .collect();
    let mut im = vec![0.0f32; N];
    heed::fft(&mut re, &mut im);
    std::array::from_fn(|i| {
        let at = |i: usize| 511f32.powf(i as f32 / BANDS as f32);
        let peak = (at(i) as usize..at(i + 1).ceil() as usize).map(|j| re[j].hypot(im[j]) / N as f32).fold(0.0, f32::max);
        // From -100 to -30 decibels, as a browser shows it.
        ((20.0 * peak.max(1e-7).log10() + 100.0) / 70.0).clamp(0.0, 1.0)
    })
}

struct Prefs {
    file: PathBuf,
    all: Value,
}
/// The settings as the player with a page kept them, all of them text, as they are called here.
fn taken_over(old: &Value, songs: &[PathBuf]) -> Value {
    let mut all = json!({});
    for (name, v) in old.as_object().into_iter().flatten() {
        let Some(text) = v.as_str() else { continue };
        let inner = || serde_json::from_str::<Value>(text).unwrap_or_default();
        let yes = Value::from(!matches!(text, "false" | "no"));
        match &name[..] {
            "blend" | "calm" | "chrome" | "desk" | "deskDeep" | "deskHands" | "deskOver" | "level" | "offline" | "online" | "stays" | "suggest" | "told" | "scribe" | "spares" | "updates" => {
                all[name] = yes
            }
            "singing" => all["lyrics"] = yes,
            "lyrics" => all["words"] = yes,
            "display" => all["spectrum"] = (text == "spectrum").into(),
            "glass" | "mode" | "version" => all[name] = text.into(),
            "hue" | "volume" | "loud" => all[name] = inner(),
            "toolbar" => {
                let bar = inner();
                all["tools"] = bar["order"].clone();
                all["hidden"] = bar["hidden"].clone();
                all["pill"] = bar["now"].as_bool().unwrap_or(true).into();
                all["size"] = ["Compact", "Regular", "Large"].iter().position(|s| bar["size"] == *s).unwrap_or(1).into();
            }
            // There by name, here by path.
            "crate" => {
                let path = |n: &Value| songs.iter().find(|p| p.file_stem().is_some_and(|s| n == &*s.to_string_lossy())).map(|p| Value::from(p.to_string_lossy()));
                all[name] = inner().as_array().into_iter().flatten().filter_map(path).collect();
            }
            _ => (),
        }
    }
    all
}
impl Prefs {
    fn load(file: PathBuf) -> Prefs {
        let read = |f: &Path| fs::read(f).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let all = read(&file).filter(Value::is_object).unwrap_or_else(|| {
            // The first time, those of the player with a page.
            let page = file.parent().map(|d| d.with_file_name("Rusty Player")).unwrap_or_default();
            let songs: Vec<PathBuf> = read(&page.join("queue.json")).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            taken_over(&read(&page.join("prefs.json")).unwrap_or_default(), &songs)
        });
        Prefs { file, all }
    }
    fn on(&self, name: &str, usual: bool) -> bool {
        self.all[name].as_bool().unwrap_or(usual)
    }
    fn number(&self, name: &str, usual: f64) -> f64 {
        self.all[name].as_f64().unwrap_or(usual)
    }
    fn set(&mut self, name: &str, value: impl Into<Value>) {
        self.all[name] = value.into();
        if let Err(e) = fs::write(&self.file, self.all.to_string()) {
            eprintln!("Cannot keep the settings {e}");
        }
    }
}

/// The song, the line, how far it is scrolled, the size and the colour of the words.
type Sung = (u64, Option<usize>, f32, Rect, f32, Color, Vec<usize>, Color);

struct Player {
    window: Window,
    glass: Glass,
    gfx: Rc<Gfx>,
    /// The parts of the window, the record, the name of the song before, the bars of the song that is on in the
    /// queue, and a short message.
    layers: [Layer; PARTS],
    record: Layer,
    left: Layer,
    bars: Layer,
    toast: Layer,
    /// What belongs to the song and to the queue, to be moved as one.
    deck: ContainerVisual,
    /// Where the picture of a video is, and what follows it.
    stage: ContainerVisual,
    film: Option<film::Film>,
    /// The record in the window, whether files have it too, and whether it cannot be.
    inside: Option<disc::Inside>,
    on_vinyl: bool,
    no_vinyl: bool,
    /// The video has all of the screen; its controls are shown; when the pointer moved.
    full: bool,
    controls: bool,
    moved: Instant,
    film_at: Option<Instant>,
    side: ContainerVisual,
    /// Whether they are shown, and the words.
    shows: (bool, bool, bool),
    /// How much of its room the queue has taken from the song.
    open: f32,
    /// Covers that are still looked for.
    asked: std::collections::HashSet<(PathBuf, u32)>,
    /// Those on their way that show a cover the song no longer has.
    stale: std::collections::HashSet<(PathBuf, u32)>,
    /// A new song comes from this side.
    came: Option<f32>,
    /// What the ground and the record were painted for.
    ground: Option<(Rect, f32, bool, Palette, [f32; 2])>,
    label: Option<(PathBuf, bool, Color)>,
    glides: RefCell<Vec<Glide>>,
    rows: RefCell<HashMap<u64, Row>>,
    rows_at: Instant,
    round: Cell<u32>,
    /// The part that is painted, those that have to be painted again, and those where something moves.
    part: Cell<usize>,
    parts: Cell<u16>,
    alive: Cell<u16>,
    live: bool,
    /// The colours before these, and since when.
    shade: Option<(Palette, f32, Instant)>,
    /// Where the bars of the song that is on are, if all of its row shows.
    beat: Cell<Option<(f32, f32)>>,
    /// Where the knob of the song was painted.
    /// What moves with the sound, the clock for it, and when its time was written.
    wave: Option<wave::Wave>,
    even: (f64, Instant, u64),
    clocked: i64,
    pulse: pulse::Pulse,
    rest: rest::Rest,
    rate: f32,
    /// The screen is ready for a picture.
    ripe: bool,
    /// When the levels were measured, and when the words were drawn.
    measured: Instant,
    sang: Instant,
    highs: RefCell<(u64, u32, Vec<f32>)>,
    /// What the words were painted for, how much of the line was sung, and where it is.
    sung: Option<(Sung, f32, Rect)>,
    /// The line that is sung, whose words move, and how far the lines are scrolled just now.
    chant: Option<chant::Chant>,
    leaf_now: Cell<f32>,
    turning: Option<AnimationController>,
    dir: PathBuf,
    /// The queue, and after it what is only in a playlist.
    files: Vec<Track>,
    queued: usize,
    lists: Lists,
    /// What the list shows, and what plays. Those that follow from what was heard stay as they were chosen.
    shelf: Shelf,
    from: Shelf,
    frozen: Vec<PathBuf>,
    lies: RefCell<Option<Rc<Vec<usize>>>>,
    /// Where the song is in the list it came from.
    place: usize,
    /// The phones.
    afar: afar::Afar,
    /// Who speaks to it.
    calls: call::Calls,
    chorus: chorus::Chorus,
    tones: tones::Tones,
    diary: Option<(PathBuf, crate::diary::Diary)>,
    /// What was left when it ended badly.
    fell: Option<String>,
    now: Option<usize>,
    sound: Sound,
    playing: bool,
    volume: f32,
    muted: bool,
    speed: f64,
    shuffled: bool,
    repeat: u8,
    before: Vec<usize>,
    /// Counts the songs that were loaded, so late news of old ones are known.
    turn: u64,
    ready: bool,
    expected: Option<u64>,
    /// The song that chance has chosen to come next.
    drawn: Option<PathBuf>,
    /// A song the pointer rests on, and since when.
    rests: Option<(PathBuf, Instant)>,
    keeper: Keeper,
    /// Those somebody pressed the button for, and wants to hear about.
    fetched: std::collections::HashSet<PathBuf>,
    /// On battery, and whether Windows saves power then.
    power: power::Power,
    blended: bool,
    failures: u32,
    facts: facts::Facts,
    /// The colour of the cover that is on.
    tint: Option<Color>,
    /// The place of the small record has the cover, as the large one is there.
    square: bool,
    /// The pointer is at the song.
    near: bool,
    /// The song that is on has failed and waits for somebody to press play. Whether it was tried once more already.
    dead: bool,
    mended: bool,
    /// When the song was asked for.
    begun: Instant,
    prefs: Prefs,
    palette: Palette,
    dark: bool,
    queue_open: bool,
    spots: [Vec<(Rect, Spot)>; PARTS],
    over: Option<Spot>,
    down: Option<Spot>,
    pointer: (f32, f32),
    scroll: f32,
    find: String,
    typing: bool,
    pictures: HashMap<(PathBuf, u32), Option<Rc<Bitmap>>>,
    painter: Sender<(PathBuf, u32)>,
    envelope: [f32; HISTORY],
    tick: i64,
    peaks: [f32; 2],
    levels: [f32; BANDS],
    spectrum: bool,
    sheet: Sheet,
    /// Whether Whisper is there to write down what nobody has written, who does it, and whether it does now.
    writes: bool,
    scribe: scribe::Scribe,
    writing: bool,
    singing: bool,
    /// How far the words are scrolled, and when somebody did it by hand.
    leaf: f32,
    leafed: Option<Instant>,
    message: Option<Instant>,
    dirty: bool,
    second: i64,
    session: Option<Session>,
    covers: Covers,
    proxy: EventLoopProxy<Action>,
    keys: ModifiersState,
    /// The key that the last letter came from, as the keyboard counts them.
    pressed: u8,
    cards: Vec<Card>,
    leaving: Vec<(Layer, Instant)>,
    /// The cards have to be drawn again, once or for as long as something moves there.
    fresh: bool,
    moving: Cell<bool>,
    tunes: tune::Tunes,
    /// How many seconds later the lines come than somebody wrote down.
    late: f64,
    tip: Layer,
    tip_on: bool,
    tip_at: Option<Instant>,
    sleep: Option<Instant>,
    sleep_kind: usize,
    dawn: dawn::Dawn,
    mates: mates::Mates,
    /// The year that is looked back at.
    look: Option<year::Look>,
    radio: radio::Radio,
    singer: singer::Singer,
    up_next: Vec<PathBuf>,
    may_find: Arc<AtomicBool>,
    finder: Sender<online::Ask>,
    /// The whole song, for the picture while it does not play.
    overview: Option<Vec<f32>>,
    grooves: Option<Rc<Vec<f32>>>,
    /// Its loud and its quiet parts, for the line where one can jump.
    hills: Vec<f32>,
    /// The record on the desktop, when to look at the other windows again, and whether this one can be seen.
    desk: Option<crate::desk::Desk<Disc>>,
    /// The search on the desktop.
    quest: Option<quest::Quest>,
    quest_failed: bool,
    desk_failed: bool,
    look_at: Instant,
    sight: bool,
    plays: suggest::Plays,
    listened: Listened,
    /// For which song and queue it was thought about what could come next.
    thought: Option<(Option<PathBuf>, usize)>,
    /// What it came to, with the reasons, and whether they are new.
    ideas: Vec<(PathBuf, String)>,
    ideas_came: bool,
    /// Songs of YouTube that go well with this one, for when there are too few here.
    hints: (Option<PathBuf>, Vec<PathBuf>),
    /// The beat at the end of this song, and that at the beginning of the next one, and how they meet.
    tail: Option<crate::beats::Beat>,
    head: Option<(PathBuf, crate::beats::Beat)>,
    meets: Option<(PathBuf, crate::beats::Meet)>,
    home: home::Home,
    mini: Option<mini::Mini>,
    /// What the lines of the song mean, one for each.
    meant: Vec<String>,
    /// Who is told what plays, and the song they know of.
    discord: Option<(crate::discord::Discord, Option<u64>)>,
    people: crate::people::People,
    /// It is waited until AcoustID is allowed.
    joins: bool,
    news: News,
    library: Library,
    /// Whether there is a Chrome with a history.
    chrome: bool,
    /// The icon beside the clock, while the window is away.
    tray: Option<crate::tray::Tray>,
    /// This was all.
    quit: bool,
}

const PAD: f32 = 14.0;
const GAP: f32 = 10.0;

struct Places {
    head: Rect,
    song: Rect,
    list: Option<Rect>,
    record: Rect,
    scope: Rect,
    wave: Rect,
    seek: Rect,
    strip: Rect,
}

/// Letters, each with the key it came from.
type Typed = Vec<(u16, u8)>;
/// The letter for a shortcut. One of another script, as on an Arabic keyboard, counts as what is on the same key
/// of an English one.
fn latin(c: char, key: u8) -> char {
    match (c, key) {
        _ if c.is_ascii() => c.to_ascii_lowercase(),
        ('؟', _) => '?',
        (_, 0x10..=0x1b) => char::from(b"qwertyuiop[]"[key as usize - 0x10]),
        (_, 0x1e..=0x26) => char::from(b"asdfghjkl"[key as usize - 0x1e]),
        (_, 0x2c..=0x32) => char::from(b"zxcvbnm"[key as usize - 0x2c]),
        _ => c,
    }
}

impl Player {
    fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }
    fn size(&self) -> (f32, f32) {
        let s = self.window.inner_size();
        (s.width as f32 / self.scale(), s.height as f32 / self.scale())
    }
    fn places(&self) -> Places {
        let (w, h) = self.size();
        if self.full {
            let wide = (w - 48.0).min(900.0);
            let (all, x) = (rect(0.0, 0.0, w, h), (w - wide) / 2.0 + 16.0);
            let strip = rect(x, h - 84.0, wide - 32.0, 48.0);
            let none = rect(0.0, 0.0, 0.0, 0.0);
            return Places {
                head: none,
                song: rect(x - 16.0, 0.0, wide, h),
                list: None,
                record: rect(0.0, 0.0, 72.0, 72.0),
                scope: all,
                wave: none,
                seek: rect(x, strip.y - 30.0, strip.w, 24.0),
                strip,
            };
        }
        let high = self.unit() + 11.0;
        let head = rect(PAD, PAD, w - 2.0 * PAD, high);
        let main = rect(PAD, PAD + high + GAP, w - 2.0 * PAD, h - 2.0 * PAD - high - GAP);
        // A small window shows one of them.
        let narrow = w < 800.0;
        let side = if narrow { main.w } else { (main.w * 0.34).clamp(300.0, 400.0) };
        let list = (self.queue_open && !(narrow && self.files.is_empty())).then(|| rect(main.right() - side, main.y, side, main.h));
        let song = rect(main.x, main.y, main.w - if narrow { 0.0 } else { (side + GAP) * self.open }, main.h);
        let inner = song.inset(16.0, 16.0);
        let record = rect(inner.x, inner.y, 0.0, 0.0);
        let d = if h < 510.0 { 64.0 } else { (inner.w * 0.16).clamp(72.0, 112.0) };
        let strip = rect(inner.x, inner.bottom() - 48.0, inner.w, 48.0);
        let seek = rect(inner.x, strip.y - 30.0, inner.w, 24.0);
        let top = inner.y + d + 12.0;
        let scope = rect(inner.x, top, inner.w, (seek.y - 12.0 - top).max(0.0));
        let wave = rect(scope.x + 14.0, scope.y + 46.0, scope.w - 28.0, (scope.h - 46.0 - 58.0).max(0.0));
        Places { head, song, list, record: rect(record.x, record.y, d, d), scope, wave, seek, strip }
    }
    fn track(&self) -> Option<&Track> {
        self.files.get(self.now?)
    }
    fn name_of(&self, path: &Path) -> String {
        self.files.iter().find(|t| t.path == path).map_or_else(|| Track::new(path.into()).name(), Track::name)
    }
    /// One of the songs that are here, or one that joins them.
    fn play_path(&mut self, path: PathBuf) {
        match self.files.iter().position(|t| web::same(&t.path, &path)) {
            Some(i) => self.select(i, true, None),
            None => self.open_files(vec![path]),
        }
    }
    fn shown(&self) -> Vec<usize> {
        let find = self.find.to_lowercase();
        self.lies().iter().copied().filter(|i| find.is_empty() || self.files[*i].title.to_lowercase().contains(&find) || self.files[*i].artist.to_lowercase().contains(&find)).collect()
    }
    fn picture(&mut self, path: &Path, side: u32) -> Option<Rc<Bitmap>> {
        let key = (path.to_owned(), side);
        if let Some(p) = self.pictures.get(&key) {
            return p.clone();
        }
        if self.pictures.len() > 300 {
            self.pictures.clear();
        }
        self.pictures.insert(key.clone(), None);
        self.asked.insert(key.clone());
        let _ = self.painter.send(key);
        None
    }
    fn lyrics_on(&self) -> bool {
        self.singing && !matches!(self.sheet, Sheet::None) && !self.filmed()
    }

    // What the music does.
    fn save(&self) {
        let all: Vec<&PathBuf> = self.files[..self.queued].iter().map(|t| &t.path).collect();
        let half = self.dir.join("queue.part");
        let done = serde_json::to_vec(&all).map_err(std::io::Error::other).and_then(|b| fs::write(&half, b)).and_then(|()| fs::rename(&half, self.dir.join("queue.json")));
        if let Err(e) = done {
            eprintln!("Cannot keep the queue {e}");
        }
        self.find_covers();
    }
    /// The other songs get their covers one after the other, those that come next before the rest.
    fn find_covers(&self) {
        let (now, may) = (self.now.unwrap_or(0).min(self.files.len()), self.may_find.load(Relaxed));
        let all = self.files[now..].iter().chain(&self.files[..now]).filter(|_| may).map(|t| t.path.clone()).collect();
        let _ = self.finder.send(online::Ask::All(all));
    }
    fn keep_place(&self) {
        if let Some(t) = self.track() {
            let _ = fs::write(self.dir.join("place.json"), json!({"path": t.path, "at": self.sound.at().0}).to_string());
        }
    }
    fn select(&mut self, i: usize, play: bool, blend: Option<f32>) {
        let Some(t) = self.files.get(i) else { return };
        let path = t.path.clone();
        self.note_time();
        self.came = Some(if self.now.is_none_or(|n| i >= n) { 1.0 } else { -1.0 });
        self.now = Some(i);
        self.follow_song(i);
        self.radio_goes_on();
        crate::report::trim(&self.dir);
        self.turn += 1;
        self.new_film();
        (self.ready, self.blended, self.dead, self.mended, self.begun) = (false, false, false, false, Instant::now());
        self.stop_writing();
        (self.sheet, self.leaf, self.leafed) = (Sheet::None, 0.0, None);
        self.envelope = [0.0; HISTORY];
        self.levels = [0.0; BANDS];
        (self.tick, self.peaks) = (-1, [0.0; 2]);
        (self.overview, self.grooves, self.listened) = (None, None, Listened::default());
        self.hills.clear();
        self.tail = None;
        self.meant.clear();
        self.up_next.retain(|p| *p != path);
        let (open, loud) = (opened(&self.dir, &path), self.loud_of(&path));
        match self.meets.take().filter(|m| blend.is_some() && m.0 == path) {
            Some((_, m)) => {
                if cfg!(debug_assertions) {
                    eprintln!("On the beat {m:?} at {:?}", self.sound.at());
                }
                self.sound.join(self.turn, open, loud, m);
            }
            None => self.sound.load(self.turn, open, loud, blend),
        }
        self.play(play);
        let _ = self.painter.send((path.clone(), 0));
        if let Some(at) = self.shown().iter().position(|n| *n == i) {
            self.reveal(at);
        }
        self.find_covers();
        self.draw_record();
        self.take_hue();
        self.forget(|k| k == Go::On(Spot::Counts));
        self.dirty = true;
        self.shared(true);
    }
    /// The same song once more from where it was, as what it came from is broken.
    fn mend(&mut self) {
        let Some(path) = self.track().map(|t| t.path.clone()) else { return };
        let at = self.sound.at().0;
        self.turn += 1;
        (self.ready, self.dead, self.mended, self.begun) = (false, false, true, Instant::now());
        self.sound.load(self.turn, opened(&self.dir, &path), self.loud_of(&path), None);
        self.sound.seek(at);
        self.dirty = true;
    }
    /// Whether the song still has to come from YouTube. One that comes at once is not worth a word.
    fn fetches(&self) -> bool {
        !self.ready && !self.dead && self.begun.elapsed() >= SOON && self.track().is_some_and(|t| web::of(&t.path).is_some())
    }
    fn fetches_from(&self) -> Option<Instant> {
        (!self.ready && !self.dead).then_some(self.begun + SOON).filter(|t| *t > Instant::now())
    }
    /// Where the songs are in the queue.
    fn list_in(&self, a: Rect) -> Rect {
        rect(a.x + 10.0, a.y + 94.0, a.w - 20.0, (a.h - 94.0 - 42.0 - self.ideas_high()).max(0.0))
    }
    fn ideas_high(&self) -> f32 {
        match (self.has_ideas(), self.prefs.on("ideas", true)) {
            (false, _) => 0.0,
            (_, false) => FOLDED,
            _ => IDEAS,
        }
    }
    /// A low window keeps its room for the queue.
    fn has_ideas(&self) -> bool {
        !self.ideas.is_empty() && self.size().1 >= 510.0
    }
    fn reveal(&mut self, at: usize) {
        let Some(l) = self.places().list else { return };
        let (high, top) = (self.list_in(l).h, at as f32 * ROW);
        self.scroll = turned_to(self.scroll, top, high);
    }
    fn play(&mut self, on: bool) {
        if on && self.sleep.is_some_and(|t| t <= Instant::now()) {
            self.stay_awake();
        }
        let (at, length) = self.sound.at();
        if on && !self.playing && length > 0.0 && at >= length - 0.05 {
            // It had ended.
            self.sound.seek(0.0);
        }
        if !on {
            self.note_time();
            self.risen();
        }
        self.playing = on && self.now.is_some();
        if self.playing && self.dead {
            self.mend();
        }
        self.sound.play(self.playing);
        self.turn_record();
        self.dirty = true;
        if !self.playing {
            self.keep_place();
        }
        self.publish();
        self.shared(false);
    }
    fn next(&mut self, by: i64, ended: bool, blend: Option<f32>) {
        if self.left_to_others(by, ended) {
            return;
        }
        let (Some(now), all) = (self.now, self.around()) else { return };
        let n = all.len();
        if n == 0 {
            return self.play(false);
        }
        if ended && self.repeat == 2 {
            self.sound.seek(0.0);
            return self.play(true);
        }
        let wanted = if by > 0 { self.up_next.iter().find_map(|p| self.files.iter().position(|t| t.path == *p)) } else { None };
        if let Some(to) = wanted {
            if self.shuffled {
                self.before.push(now);
            }
            return self.select(to, true, blend);
        }
        let to = if self.shuffled && n > 1 {
            if by < 0 {
                match self.before.pop() {
                    Some(b) if b < self.files.len() => b,
                    _ => return self.sound.seek(0.0),
                }
            } else {
                let drawn = self.drawn.take().and_then(|p| self.files.iter().position(|t| t.path == p)).filter(|i| *i != now && !self.before.contains(i) && all.contains(i));
                let to = match drawn.or_else(|| self.draw_lot(now)) {
                    Some(to) => to,
                    None if ended && self.repeat == 0 => return self.play(false),
                    None => {
                        self.before.clear();
                        self.draw_lot(now).unwrap_or(now)
                    }
                };
                self.before.push(now);
                to
            }
        } else {
            let to = self.onwards(&all, by);
            if ended && self.repeat == 0 && to >= n as i64 {
                return self.play(false);
            }
            all[to.rem_euclid(n as i64) as usize]
        };
        self.select(to, true, blend);
    }
    /// One of those not heard yet.
    fn draw_lot(&self, now: usize) -> Option<usize> {
        let left: Vec<usize> = self.around().into_iter().filter(|i| *i != now && !self.before.contains(i)).collect();
        let dice = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as usize / 100);
        left.get(dice % left.len().max(1)).copied()
    }
    /// Where a song of the web is takes seconds to find out, so it is done for those that come next.
    fn prepare(&mut self) {
        if let Some(next) = self.their_next() {
            return tube::plan(&self.dir, next.into_iter().take(1).collect());
        }
        let (Some(now), all) = (self.now, self.around()) else { return };
        let mut next = self.up_next.clone();
        if self.shuffled {
            if self.drawn.as_ref().is_none_or(|p| self.files.get(now).is_some_and(|t| t.path == *p)) {
                self.drawn = self.draw_lot(now).map(|i| self.files[i].path.clone());
            }
            next.extend(self.drawn.clone());
        } else {
            let to = self.onwards(&all, 1).max(0) as usize;
            next.extend((0..all.len().min(4).saturating_sub(1)).map(|i| self.files[all[(to + i) % all.len()]].path.clone()));
        }
        next.retain(|p| web::of(p).is_some());
        // Only one: YouTube refuses those who ask for too much, and most of the others would never be heard.
        next.truncate(1);
        tube::plan(&self.dir, next);
    }
    /// The hand is on a song, so it may be the next.
    fn rested(&mut self) {
        if self.rests.take().is_some() {
            // That asks nobody yet.
            tube::warm(&self.dir, 20);
        }
    }
    fn seek(&mut self, to: f64) {
        self.sound.seek(to);
        self.tick = -1;
        self.leafed = None;
        self.second = -1;
        self.publish();
        self.shared(false);
    }
    fn add(&mut self, paths: Vec<PathBuf>) {
        let mut queue = self.queue();
        let first = queue.len();
        let known: std::collections::HashSet<PathBuf> = queue.iter().cloned().collect();
        let new: Vec<PathBuf> = paths.into_iter().flat_map(|p| if p.is_dir() { scan_folder(p) } else { vec![p] }).filter(|p| kind(p).is_some() && !known.contains(p)).collect();
        let n = new.len();
        queue.extend(new);
        self.line_up(queue);
        self.rows_at = Instant::now();
        self.save();
        if n == 0 {
            return self.say("No new songs there");
        }
        self.say(&if n == 1 { "1 song added".into() } else { format!("{n} songs added") });
        if self.now.is_none() {
            self.select(first, true, None);
        }
        self.dirty = true;
    }
    fn set_volume(&mut self, v: f32) {
        (self.volume, self.muted) = (v.clamp(0.0, 1.0), false);
        self.sound.volume(self.volume);
        self.again(1 << STRIP);
    }
    fn publish(&mut self) {
        let (at, length) = self.sound.at();
        let state =
            self.track().map(|t| json!({"id": self.now, "title": t.title, "artist": t.artist, "playing": self.playing, "duration": length, "position": at, "speed": self.speed, "video": false}));
        let art = self.track().and_then(|t| Some((self.now?, art(&self.covers, t.path.clone()))));
        if let (Some(t), window) = (self.track(), &self.window) {
            window.set_title(&if t.artist.is_empty() { t.title.clone() } else { format!("{} · {}", t.title, t.artist) });
        }
        if let Some(s) = &mut self.session {
            let state = state.and_then(|v| serde_json::from_value(v).ok());
            if let Err(e) = s.update(state, |_| art.map(|a: (usize, Art)| a.1)) {
                eprintln!("Windows was not told {e}");
            }
        }
    }
    fn say(&mut self, what: &str) {
        let (scale, (w, _)) = (self.scale(), self.size());
        let p = self.palette;
        let wide = self.gfx.shared.measure(what, 14.0, 400, None).0 + 34.0;
        let done = self.toast.paint(wide, 44.0, scale, |g| {
            g.fill(rect(0.0, 0.0, wide, 44.0), 12.0, p.solid.alpha(0.96));
            g.stroke(rect(0.0, 0.0, wide, 44.0), 12.0, 1.0, p.rim);
            g.text(what, rect(0.0, 0.0, wide, 44.0), style(14.0, 400, p.text).middle());
        });
        let _ = done.and_then(|()| self.toast.place(at((w - wide) / 2.0, 68.0, scale)));
        if let Ok(v) = self.toast.visual.cast::<Visual>() {
            // One message after the other changes only the words.
            if self.message.is_none() {
                self.slide(&v, self.toast.placed(), (0.0, -12.0), false, 340);
            }
            self.fade(&v, self.message.is_none().then_some(0.0), 1.0, 160);
        }
        self.message = Some(Instant::now() + Duration::from_millis(2600));
    }

    // What it looks like.
    fn theme(&mut self) {
        self.dark = match self.mode() {
            0 => false,
            1 => true,
            _ => self.window.theme() == Theme::Dark,
        };
        self.fresh = true;
        let old = self.tone();
        if self.live {
            self.shade = Some((old.0, old.1, Instant::now()));
            self.cards.iter().for_each(|c| drop(c.layer.melt(320)));
        }
        self.palette = Palette::new(self.dark, self.hue(), 0.62);
        self.draw_record();
        self.dirty = true;
    }
    fn set_follows(&mut self, on: bool) {
        self.prefs.set("coverHue", on);
        self.take_hue();
        self.theme();
    }
    /// The colour of the cover, as soon as it is there; until then that of the one before.
    fn take_hue(&mut self) {
        let Some(path) = self.track().map(|t| t.path.clone()).filter(|_| self.follows_cover()) else { return };
        let Some(Some(b)) = self.pictures.get(&(path, 256)) else { return };
        let new = disc::main_hue(b);
        if std::mem::replace(&mut self.tint, new) != new {
            self.theme();
        }
    }
    fn follows_cover(&self) -> bool {
        self.prefs.on("coverHue", true)
    }
    fn hue(&self) -> Color {
        if let Some(c) = self.tint.filter(|_| self.follows_cover()) {
            return c;
        }
        rgb(HUES[self.prefs.number("hue", 0.0) as usize % HUES.len()])
    }
    fn draw_record(&mut self) {
        let (scale, p, l) = (self.scale(), self.palette, self.places());
        let mut path = self.track().map(|t| t.path.clone());
        let mut label = path.as_ref().and_then(|t| self.picture(t, 256));
        if let (Some(t), Some((old, ..))) = (&path, &self.label) {
            // The old cover stays until the new one is found.
            if self.asked.contains(&(t.clone(), 256)) && self.live {
                if t == old {
                    return;
                }
                path = Some(old.clone());
                label = self.pictures.get(&(old.clone(), 256)).cloned().flatten();
            }
        }
        let d = l.record.w;
        let now = path.map(|t| (t, label.is_some(), p.accent));
        if self.label != now && self.live && self.label.is_some() {
            // The new cover comes through the old one.
            let _ = self.record.melt(620);
        }
        self.label = now;
        let square = self.square;
        let _ = self.record.paint(d, d, scale, |g| {
            let (c, all) = (d / 2.0, rect(0.0, 0.0, d, d));
            if square {
                // The large record is there, so this is only its cover.
                g.fill(all, 14.0, p.accent);
                if let Some(b) = &label {
                    g.image(b, all, 14.0, 1.0);
                }
                return g.stroke(all, 14.0, 1.0, Color::WHITE.alpha(0.1));
            }
            g.circle(c, c, c, rgb(0x0c0d11));
            // The light in the grooves.
            for (x, y) in [(0.2, 0.12), (0.8, 0.88)] {
                g.glow(all.inset(2.0, 2.0), c, (d * x, d * y), (c * 0.75, c * 0.75), &[(0.0, Color::WHITE.alpha(0.24)), (1.0, Color::WHITE.alpha(0.0))]);
            }
            let mut r = c * 0.66;
            while r < c - 3.0 {
                g.stroke(all.inset(c - r, c - r), r, 0.6, Color::WHITE.alpha(0.07));
                r += 2.4;
            }
            g.stroke(all, c, 1.0, Color::WHITE.alpha(0.13));
            let mid = all.inset(d * 0.21, d * 0.21);
            g.circle(c, c, mid.w / 2.0 + 4.0, rgb(0x090a0e));
            g.circle(c, c, mid.w / 2.0, p.accent);
            if let Some(b) = &label {
                g.image(b, mid, mid.w / 2.0, 1.0);
            }
            g.circle(c, c, 5.0, Color::WHITE.alpha(0.33));
            g.circle(c, c, 3.0, rgb(0x17171c));
        });
        let v = &self.record.visual;
        let _ = v.SetCenterPoint(Vector3 { X: d * scale / 2.0, Y: d * scale / 2.0, Z: 0.0 });
        let _ = self.record.place(at(l.record.x, l.record.y, scale));
        let _ = v.SetIsVisible(self.now.is_some());
    }
    /// The large record becomes the small one when its place is needed, or gives it only its cover back.
    fn change_record(&mut self) {
        let _ = self.record.melt(260);
        self.draw_record();
        self.turn_record();
        let (l, k) = (self.places(), self.scale());
        let Ok(v) = self.record.visual.cast::<Visual>() else { return };
        let size = (l.record.w * k, l.record.h * k);
        if self.square || self.now.is_none() {
            return self.grow(&v, size, 0.9, 1.0, 420);
        }
        let large = l.scope.h * 0.74;
        self.slide(&v, self.record.placed(), (l.scope.cx() - l.record.cx(), l.scope.cy() - l.record.cy()), false, 560);
        self.grow(&v, size, large / l.record.w.max(1.0), 1.0, 560);
    }
    /// In a small window the queue lies over the song.
    fn covered(&self) -> bool {
        // An empty queue has less to offer than the ways to fill it.
        self.queue_open && !self.files.is_empty() && self.size().0 < 800.0 && !self.full
    }
    /// Windows turns the record; it costs this program nothing.
    fn turn_record(&mut self) {
        if self.square {
            // A cover stands upright.
            if self.turning.take().is_some() {
                if let Ok(v) = self.record.visual.cast::<CompositionObject>() {
                    let _ = v.StopAnimation(h!("RotationAngleInDegrees"));
                }
                let _ = self.record.visual.SetRotationAngleInDegrees(0.0);
            }
            return;
        }
        let on = self.playing && self.ready && !self.prefs.on("calm", false);
        let begin = || -> Win<AnimationController> {
            let c = &self.gfx.compositor;
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, 360.0, &c.CreateLinearEasingFunction()?)?;
            a.SetDuration(TimeSpan { Duration: 90_000_000 })?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            let v: CompositionObject = self.record.visual.cast()?;
            v.StartAnimation(h!("RotationAngleInDegrees"), &a)?;
            v.TryGetAnimationController(h!("RotationAngleInDegrees"))
        };
        if self.turning.is_none() && on {
            self.turning = begin().inspect_err(|e| eprintln!("The record stands still {e}")).ok();
        }
        if let Some(t) = &self.turning {
            let _ = if on { t.Resume() } else { t.Pause() };
        }
    }
    /// Paint one part of the window, and remember what can be touched there.
    fn put(&mut self, part: usize, a: Rect, draw: impl FnOnce(&Player, &mut Painter, &mut Vec<(Rect, Spot)>)) {
        let (mut spots, scale) = (vec![], self.scale());
        self.part.set(part);
        let me = &*self;
        let done = me.layers[part].paint_part(a, scale, |g| draw(me, g, &mut spots)).and_then(|()| me.layers[part].place(at(a.x, a.y, scale)));
        self.spots[part] = spots;
        if let Err(e) = done {
            eprintln!("Cannot draw {e}");
            if self.gfx.recover() {
                self.ground = None;
                self.draw_record();
            }
            self.dirty = true;
        }
    }
    /// The plate that something lies on.
    fn pane(&self, g: &Painter, a: Rect) {
        let ((p, dark), glass) = (self.tone(), self.glass());
        let goal = [0.38 + 0.07 * dark, 0.35, 1.0][glass];
        g.fill(a, 18.0, if glass == 2 { p.solid.mix(p.text, 0.05) } else { p.solid }.alpha(self.glide(Go::Glass(1), goal, goal, 80.0)));
        g.fill_gradient(a, 18.0, &[(0.0, Color::WHITE.alpha(0.05)), (0.65, Color::WHITE.alpha(0.0))], false);
        g.stroke(a, 18.0, 1.0, p.line);
        g.fill_gradient(rect(a.x + 14.0, a.y, a.w - 28.0, 1.0), 0.0, &[(0.0, p.rim.alpha(0.0)), (0.1, p.rim), (0.9, p.rim), (1.0, p.rim.alpha(0.0))], true);
    }
    /// Paint what changed, and set in motion what comes and goes.
    fn draw(&mut self) {
        // The song makes room for the queue, and takes it back.
        self.part.set(SONG);
        let goal = self.queue_open as u8 as f32;
        let open = self.glide(Go::Queue, goal, goal, 70.0);
        if open != self.open {
            self.open = open;
            self.again(1 << SONG | 1 << SCOPE | 1 << WAVE | 1 << WORDS | 1 << NAME | 1 << STRIP);
            self.draw_record();
        }
        let square = self.large_record();
        if square != self.square {
            self.square = square;
            self.change_record();
        }
        let all = std::mem::take(&mut self.dirty) || self.shade.is_some();
        let cards = self.alive.get() & 1 << CARDS;
        let parts = if all { u16::MAX } else { self.parts.get() | self.alive.get() };
        self.parts.set(0);
        self.alive.set(cards);
        let on = |part: usize| parts & 1 << part != 0;
        let (scale, (p, dark), (w, h), l) = (self.scale(), self.tone(), self.size(), self.places());
        let max = self.window.is_maximized();
        let covered = self.covered();
        let there = self.now.is_some();
        if on(BACK) && self.karaoke() {
            self.draw_karaoke();
        } else if on(BACK) {
            self.part.set(BACK);
            let glass = self.glass();
            let goal = if self.glass.frosted { [0.78 - 0.1 * dark, 0.45, 1.0][glass] } else { 1.0 };
            let (thick, glow) = (self.glide(Go::Glass(0), goal, goal, 80.0), self.glide(Go::Glass(2), (glass < 2) as u8 as f32, 1.0, 80.0));
            let ground = Some((rect(0.0, 0.0, w, h), scale, max, p, [thick, glow]));
            if self.ground != ground {
                self.ground = ground;
                self.put(BACK, rect(0.0, 0.0, w, h), |_, g, _| {
                    let all = rect(0.0, 0.0, w, h);
                    let round = if max { 0.0 } else { 28.0 };
                    g.fill(all, round, p.solid.alpha(thick));
                    let light = |a: f32| [(0.0, p.accent.alpha(a * glow)), (0.66, p.accent.alpha(0.0)), (1.0, p.accent.alpha(0.0))];
                    if glow > 0.0 {
                        g.glow(all, round, (w * 0.08, -h * 0.25), (w * 1.3, h * 1.77), &light(0.26));
                        g.glow(all, round, (w * 0.95, h * 1.15), (w * 1.34, h * 1.63), &light(0.15));
                    }
                    if !max {
                        g.stroke(all, round, 6.0, Color::WHITE.alpha(0.09));
                        g.stroke(all, round, 5.0, rgb(0x050506));
                        g.stroke(all, round, 1.5, rgb(0x8d8d96));
                    }
                });
            }
        }
        if on(HEAD) {
            self.put(HEAD, l.head, |me, g, spots| me.draw_head(g, l.head, max, spots));
        }
        let web = self.track().is_some_and(|t| web::of(&t.path).is_some()) || self.filmed();
        if covered {
            for i in [SONG, SCOPE, WAVE, WORDS, NAME, STRIP] {
                self.spots[i].clear();
            }
        } else {
            if on(SONG) {
                self.put(SONG, l.song, |me, g, spots| me.draw_song(g, &l, spots));
            }
            if there && on(SCOPE) && !self.lyrics_on() {
                let stage = self.track().filter(|_| web && !self.filmed()).map(|t| t.path.clone()).and_then(|t| self.picture(&t, 480));
                self.put(SCOPE, l.scope, |me, g, _| me.draw_scope(g, &l, stage.as_deref(), web));
            }
            if there && (on(NAME) || self.came.is_some()) {
                let a = name_in(&l);
                if self.came.is_some() {
                    // The name before goes the way this one comes.
                    std::mem::swap(&mut self.left, &mut self.layers[NAME]);
                }
                if self.karaoke() {
                    self.draw_front();
                } else {
                    self.put(NAME, a, |me, g, spots| me.draw_name(g, &l, spots));
                }
            }
            if there && on(STRIP) {
                self.put(STRIP, strip_in(&l, self.full), |me, g, spots| me.draw_strip(g, &l, spots));
                self.put_knob(&l);
            }
            if !there {
                for i in [SCOPE, WAVE, WORDS, NAME, STRIP] {
                    self.spots[i].clear();
                }
            }
        }
        match l.list {
            Some(a) => {
                let shown = self.shown();
                if on(LIST) {
                    self.put(LIST, a, |me, g, spots| me.draw_list(g, a, &shown, spots));
                }
                if on(ROWS) {
                    self.draw_rows(a, &shown);
                }
                if on(NEXT) {
                    let ideas: Vec<PathBuf> = if self.has_ideas() { self.ideas.iter().map(|i| i.0.clone()).collect() } else { vec![] };
                    let ideas: Vec<_> = ideas.iter().map(|p| self.picture(p, 72)).collect();
                    let high = self.ideas_high();
                    let b = rect(a.x + 10.0, a.bottom() - 42.0 - high, a.w - 20.0, high);
                    self.put(NEXT, b, |me, g, spots| me.draw_ideas(g, b, &ideas, spots));
                    if std::mem::take(&mut self.ideas_came) {
                        self.come(NEXT, (0.0, 10.0), 0.0, 360);
                    }
                }
            }
            None => [LIST, ROWS, NEXT].into_iter().for_each(|i| self.spots[i].clear()),
        }
        let sings = there && self.lyrics_on();
        for i in [SCOPE, WAVE, WORDS, NAME, STRIP] {
            let _ = self.layers[i].visual.SetIsVisible(there && !(i == WAVE && web));
        }
        let _ = self.record.visual.SetIsVisible(there);
        let _ = self.left.visual.SetIsVisible(there);
        let _ = self.layers[WAVE].place(at(l.scope.x, l.scope.y, scale));
        let words = self.words_in(&l);
        let _ = self.layers[WORDS].place(at(words.x, words.y, scale));
        self.place_film(l.scope);
        // All that a video in full screen covers.
        let bare = !self.full;
        for i in [HEAD, SONG] {
            let _ = self.layers[i].visual.SetIsVisible(bare);
        }
        let _ = self.layers[BACK].visual.SetIsVisible(bare || self.karaoke());
        let _ = self.side.SetIsVisible(bare);
        if self.full {
            for v in [&self.layers[NAME].visual, &self.layers[SCOPE].visual, &self.layers[WAVE].visual, &self.record.visual, &self.left.visual] {
                let _ = v.SetIsVisible(false);
            }
            if self.karaoke() {
                for v in [&self.layers[NAME].visual, &self.left.visual] {
                    let _ = v.SetIsVisible(there);
                }
            }
            // Those of the words stay as long as the words do, which are not painted again each time.
            for i in [HEAD, SONG, SCOPE, NAME, WAVE] {
                self.spots[i].clear();
            }
            if !self.karaoke() {
                self.spots[WORDS].clear();
            }
        }
        if there && !covered && self.filmed() {
            self.spots[SCOPE] = vec![(l.scope, Spot::Film)];
        }
        self.arrange((!covered, l.list.is_some(), sings), &l);
        if on(WAVE) || on(WORDS) {
            self.move_pictures(false);
        }
        self.shaded();
        // The rows may have moved under the pointer.
        if on(ROWS) && self.down.is_none() && self.cards.is_empty() && self.pointer.0 >= 0.0 {
            self.hover();
        }
    }
    /// A part of the window comes to its place, out of the dark.
    fn come(&self, part: usize, by: (f32, f32), from: f32, ms: i64) {
        let l = &self.layers[part];
        if let Ok(v) = l.visual.cast::<Visual>() {
            self.slide(&v, l.placed(), by, false, ms);
            self.fade(&v, Some(from), 1.0, ms / 2);
        }
    }
    /// The song, the queue and the words come and go, and one song takes the place of another.
    fn arrange(&mut self, now: (bool, bool, bool), l: &Places) {
        let was = std::mem::replace(&mut self.shows, now);
        let part = |v: bool| v as u8 as f32;
        let zero = Vector3::default();
        if let (Ok(deck), Ok(side)) = (self.deck.cast::<Visual>(), self.side.cast::<Visual>()) {
            if was.0 != now.0 {
                self.fade(&deck, None, part(now.0), 200);
            }
            if was.1 != now.1 {
                self.slide(&side, zero, (28.0, 0.0), !now.1, if now.1 { 380 } else { 260 });
                self.fade(&side, None, part(now.1), if now.1 { 200 } else { 110 });
            }
        }
        let k = self.scale();
        let size = |a: Rect| (a.w * k, a.h * k);
        let (words, all) = (self.words_in(l), self.size());
        let panel = if self.karaoke() { rect(0.0, 0.0, all.0, all.1) } else { l.song };
        self.show_light(now.2 && self.chants() || self.glows(), words, panel);
        if was.2 != now.2 {
            for (i, on) in [(SCOPE, !now.2), (WAVE, !now.2), (WORDS, now.2)] {
                let Ok(v) = self.layers[i].visual.cast::<Visual>() else { continue };
                self.fade(&v, None, part(on), if on { 420 } else { 260 });
                if on {
                    self.grow(&v, size(l.scope), 1.04, 1.0, 560);
                } else {
                    self.grow(&v, size(l.scope), 1.0, 0.97, 380);
                }
            }
        }
        let Some(from) = self.came.take().filter(|_| now.0) else { return };
        self.come(NAME, (from * 30.0, 0.0), 0.0, 420);
        if let Ok(v) = self.left.visual.cast::<Visual>() {
            self.slide(&v, self.left.placed(), (from * -30.0, 0.0), true, 300);
            self.fade(&v, Some(1.0), 0.0, 130);
        }
        if let Ok(v) = self.record.visual.cast::<Visual>() {
            self.grow(&v, size(l.record), 0.84, 1.0, 620);
        }
        if !now.2 {
            for i in [SCOPE, WAVE] {
                if let Ok(v) = self.layers[i].visual.cast::<Visual>() {
                    self.fade(&v, Some(0.35), 1.0, 320);
                    self.grow(&v, size(l.scope), 0.98, 1.0, 420);
                }
            }
        }
    }
    /// The bar at the top.
    fn draw_head(&self, g: &mut Painter, bar: Rect, max: bool, spots: &mut Vec<(Rect, Spot)>) {
        let ((p, _), w) = (self.tone(), self.size().0);
        self.pane(g, bar);
        spots.push((bar, Spot::Move));
        let logo = bar.x + 13.0;
        if let Some(b) = &self.logo().filter(|_| w > 500.0) {
            let home = Spot::Do(Do::Home(home::On::Open));
            let wide = if w > 920.0 { 140.0 } else { 38.0 };
            let r = rect(logo - 4.0, bar.cy() - 19.0, wide, 38.0);
            g.fill(r, 13.0, p.text.alpha(0.09 * self.warm(home)));
            let size = 32.0 * self.size_of(home);
            g.image(b, rect(logo, bar.cy() - 16.0, 32.0, 32.0).center(size, size), 0.0, 1.0);
            spots.push((r, home));
        }
        if w > 920.0 {
            g.text("Rusty Music", rect(logo + 40.0, bar.y, 120.0, bar.h), style(16.0, 600, p.text));
        }
        let mut right = bar.right() - 5.0;
        let moves = !self.prefs.on("calm", false);
        let mut tools: Vec<(Spot, &str, bool)> = self
            .order()
            .into_iter()
            .filter(|i| !self.hidden(*i))
            .map(|i| (TOOLS[i].2, TOOLS[i].3, matches!(TOOLS[i].2, Spot::Still) && moves || matches!(TOOLS[i].2, Spot::Queue) && self.queue_open))
            .collect();
        tools.push((Spot::Settings, "edit", self.cards.iter().any(|c| c.is_settings())));
        // Smaller, rather than out of the window.
        let side = (self.unit() - 4.0).min((bar.w - 34.0 - if w > 500.0 { 48.0 } else { 0.0 }) / (tools.len() + 3) as f32 - 3.0);
        let mut capsule = |g: &Painter, all: &[(Spot, &str, bool)]| {
            let wide = all.len() as f32 * (side + 3.0) + 3.0;
            let a = rect(right - wide, bar.cy() - side / 2.0 - 3.0, wide, side + 6.0);
            right = a.x - 12.0;
            g.fill(a, a.h / 2.0, p.text.alpha(0.06));
            g.stroke(a, a.h / 2.0, 1.0, p.text.alpha(0.05));
            for (i, (spot, name, on)) in all.iter().enumerate() {
                let b = rect(a.x + 3.0 + i as f32 * (side + 3.0), a.y + 3.0, side, side);
                let (warm, lit, size) = (self.warm(*spot), self.lit(*spot, *on), self.size_of(*spot));
                let round = b.center(side * size, side * size);
                if *spot == Spot::Close {
                    g.fill(round, side / 2.0, rgb(0xe5484d).alpha(warm));
                } else {
                    g.fill(round, side / 2.0, p.text.alpha(0.13 * warm).mix(p.accent.alpha(0.2 + 0.1 * warm), lit));
                }
                if *spot == Spot::Hue {
                    let size = size * (1.0 + 0.08 * warm);
                    g.circle(b.cx(), b.cy(), 11.0 * size, p.accent.alpha(0.55));
                    g.circle(b.cx(), b.cy(), 9.8 * size, p.solid);
                    g.circle(b.cx(), b.cy(), 8.0 * size, p.accent);
                } else {
                    let side = if matches!(spot, Spot::Minimize | Spot::Maximize | Spot::Close) { 15.0 } else { 17.0 } * size;
                    let quiet = p.text.alpha(0.82 + 0.18 * warm);
                    g.icon(name, b.center(side, side), if *spot == Spot::Close { quiet.mix(Color::WHITE, warm) } else { quiet.mix(p.accent, lit) }, false);
                }
                spots.push((b, *spot));
            }
        };
        capsule(g, &[(Spot::Minimize, "minimize", false), (Spot::Maximize, if max { "restore" } else { "maximize" }, false), (Spot::Close, "remove", false)]);
        capsule(g, &tools);
        // Any song can be looked for here.
        let left = logo + if w > 920.0 { 150.0 } else { 48.0 };
        let room = right - left;
        // What it is heard with stands before it: with its name, or if there is no room, only as a sign.
        let search = w > 620.0 && self.prefs.on("pill", true);
        let out = match self.out_wide(g) {
            _ if !self.prefs.on("outs", true) => 0.0,
            full if room >= full + if search { 190.0 } else { 0.0 } => full,
            _ if room >= 34.0 + if search { 130.0 } else { 0.0 } => 34.0,
            _ => 0.0,
        };
        let taken = if out > 0.0 { out + 8.0 } else { 0.0 };
        let wide = (room - taken).min(300.0);
        let x = (bar.cx() - wide / 2.0).min(right - wide).max(left + taken);
        if out > 0.0 {
            let x = if search { x - taken } else { right - out };
            self.draw_out(g, rect(x, bar.cy() - 17.0, out, 34.0), spots);
        }
        if search && wide > 110.0 {
            let a = rect(x, bar.cy() - 17.0, wide, 34.0);
            let warm = self.warm(Spot::Tune);
            g.fill(a, 17.0, p.text.alpha(0.07 + 0.04 * warm));
            g.stroke(a, 17.0, 1.0, p.text.alpha(0.05 + 0.05 * warm));
            g.icon("searchIcon", rect(a.x + 12.0, a.cy() - 8.0, 16.0, 16.0), p.dim, false);
            g.text("Search songs", rect(a.x + 38.0, a.y, a.w - 50.0, a.h), style(14.0, 400, p.dim));
            spots.push((a, Spot::Tune));
        }
    }
    /// To play or to pause; one becomes the other.
    fn sign(&self, g: &Painter, (x, y): (f32, f32), side: f32, col: Color) {
        let goal = self.playing as u8 as f32;
        let k = self.glide(Go::Sign, goal, goal, 55.0);
        for (name, k) in [("pause", k), ("play", 1.0 - k)] {
            let side = side * (0.55 + 0.45 * k);
            if k > 0.02 {
                g.icon(name, rect(x - side / 2.0, y - side / 2.0, side, side), col.alpha(col.a * k * k), true);
            }
        }
    }
    fn logo(&self) -> Option<Rc<Bitmap>> {
        self.pictures.get(&(PathBuf::new(), 64)).cloned().flatten()
    }
    /// The plate of the song and how it is, or how to begin.
    fn draw_song(&self, g: &mut Painter, l: &Places, spots: &mut Vec<(Rect, Spot)>) {
        let (p, _) = self.tone();
        self.pane(g, l.song);
        let Some(t) = self.track() else {
            let mid = l.song;
            g.icon("music", rect(mid.cx() - 24.0, mid.cy() - 96.0, 48.0, 48.0), p.accent, false);
            g.text("Open your music", rect(mid.x, mid.cy() - 36.0, mid.w, 40.0), style(28.0, 600, p.text).middle());
            g.text("Drop audio or video here", rect(mid.x, mid.cy() + 4.0, mid.w, 24.0), style(14.0, 400, p.dim).middle());
            let mut all = vec![("Find my songs", Spot::Do(Do::Get(Get::Search))), ("Open files", Spot::Add), ("Select folder", Spot::Folder)];
            all.extend(self.chrome.then_some(("From Chrome", Spot::Do(Do::Get(Get::Chrome)))));
            // In one row, or in two.
            let row = if mid.w > all.len() as f32 * 140.0 + 24.0 { all.len() } else { 2 };
            for (i, (name, spot)) in all.into_iter().enumerate() {
                let b = rect(mid.cx() - row as f32 * 70.0 + 4.0 + (i % row) as f32 * 140.0, mid.cy() + 44.0 + (i / row) as f32 * 52.0, 132.0, 44.0);
                let (warm, size) = (self.warm(spot), 1.0 - (1.0 - self.size_of(spot)) * 0.4);
                g.fill(b.center(b.w * size, b.h * size), 12.0, if i == 0 { p.accent.mix(p.text, 0.12 * warm) } else { p.card.mix(p.track, warm) });
                g.text(name, b, style(14.0, 600, if i == 0 { p.on_accent } else { p.text }).middle());
                spots.push((b, spot));
            }
            return;
        };
        let line = line_in(l);
        let goal = self.playing as u8 as f32;
        g.circle(line.x + 4.0, line.cy(), 4.0, p.dim.mix(p.accent, self.glide(Go::On(Spot::Move), goal, goal, 65.0)));
        let web = web::of(&t.path).is_some();
        let status = if self.dead && web && tube::refused().is_some() {
            "YouTube refuses just now"
        } else if self.dead {
            "Press play to try again"
        } else if !self.ready && web {
            "Fetching from YouTube"
        } else if !self.ready {
            "Loading"
        } else if self.playing {
            "Now playing"
        } else {
            "Paused"
        };
        let h = heart_in(l);
        g.fill(h, 10.0, p.card.alpha(p.card.a * self.warm(Spot::Love)));
        self.draw_heart(g, h, 21.0, Spot::Love, self.now.is_some_and(|i| self.loves(i)), p.dim);
        spots.push((h, Spot::Love));
        g.text(status, rect(line.x + 16.0, line.y, 200.0, line.h), style(13.0, 400, p.dim));
        // The button of the words comes with them.
        let film = self.filmed();
        if film {
            let b = rect(line.right() - 30.0, line.y - 3.0, 30.0, 30.0);
            g.fill(b, 8.0, p.card.mix(p.track, self.warm(Spot::Full)));
            let size = 16.0 * self.size_of(Spot::Full);
            g.icon("full", b.center(size, size), p.text, false);
            spots.push((b, Spot::Full));
        }
        let has = !matches!(self.sheet, Sheet::None) && !film;
        let come = self.glide(Go::Hot(Spot::Line(usize::MAX)), has as u8 as f32, 0.0, 70.0);
        if come > 0.0 {
            let b = rect(line.right() - 62.0, line.y, 62.0, 24.0);
            let (lit, size) = (self.lit(Spot::Lyrics, self.singing), self.size_of(Spot::Lyrics) * (0.7 + 0.3 * come));
            let faint = |c: Color| c.alpha(c.a * come);
            g.fill(b.center(b.w * size, b.h * size), 12.0, faint(p.card.mix(p.track, self.warm(Spot::Lyrics)).mix(p.accent, lit)));
            g.text("Lyrics", b, style(12.0, 500, faint(p.text.mix(p.on_accent, lit))).middle());
            if has {
                spots.push((b, Spot::Lyrics));
            }
        }
        // And the one for the whole screen, which moves aside for it.
        let whole = !film && line.w > 260.0;
        if whole {
            let b = rect(line.right() - 28.0 - 70.0 * come, line.y, 28.0, 24.0);
            let size = self.size_of(Spot::Full);
            g.fill(b.center(b.w * size, b.h * size), 12.0, p.card.mix(p.track, self.warm(Spot::Full)));
            g.icon("full", b.center(13.0 * size, 13.0 * size), p.text, false);
            spots.push((b, Spot::Full));
        }
        // When they come, for those that were timed for another recording.
        let may = has && self.singing && matches!(self.sheet, Sheet::Timed(_)) && line.w > 366.0;
        // Only while the pointer is there, for it is seldom needed.
        let shows = self.glide(Go::Hot(Spot::Later), (may && self.near) as u8 as f32, 0.0, 70.0);
        let moves = may && shows > 0.02;
        if moves {
            let b = rect(line.right() - 202.0, line.y, 96.0, 24.0);
            let faint = |c: Color| c.alpha(c.a * shows);
            g.fill(b, 12.0, p.text.alpha(0.08 * shows));
            g.text(&format!("{}{:.1} s", if self.late > 0.0 { "+" } else { "" }, self.late), b, style(12.0, 400, p.dim.alpha(p.dim.a * shows)).middle());
            for (sign, spot, x) in [("−", Spot::Sooner, b.x), ("+", Spot::Later, b.right() - 26.0)] {
                let r = rect(x, b.y, 26.0, 24.0);
                g.fill(r, 12.0, p.text.alpha(0.12 * self.warm(spot) * shows));
                g.text(sign, r, style(15.0 * self.size_of(spot), 400, faint(p.dim.mix(p.text, self.warm(spot)))).middle());
                if self.near {
                    spots.push((r, spot));
                }
            }
        }
        let taken = 74.0 * come + if whole { 38.0 } else { 0.0 } + if may { 104.0 * shows } else { 0.0 };
        g.text(&t.format(), rect(line.right() - taken.max(if film { 42.0 } else { 0.0 }) - 90.0, line.y, 90.0, line.h), style(12.0, MONO, p.dim).right());
    }
    /// What the song is called.
    fn draw_name(&self, g: &mut Painter, l: &Places, spots: &mut Vec<(Rect, Spot)>) {
        let ((p, _), a) = (self.tone(), name_in(l));
        let Some(t) = self.track() else { return };
        let size = letters(l);
        g.text(&t.title, rect(a.x, a.y, a.w, size * 1.35), style(size, 600, p.text));
        let y = a.y + 2.0 + size * 1.35;
        let mut x = a.x;
        if !t.artist.is_empty() {
            let (warm, wide) = (self.warm(Spot::Artist), (g.measure(&t.artist, 14.0, 500) + 2.0).min(a.w));
            let ink = p.text.alpha(0.86);
            g.text(&t.artist, rect(x, y, wide, 20.0), style(14.0, 500, ink.mix(p.accent, warm)));
            g.fill(rect(x, y + 18.5, wide - 2.0, 1.0), 0.0, p.accent.alpha(0.7 * warm));
            spots.push((rect(x, y, wide, 20.0), Spot::Artist));
            x += wide + 10.0;
        }
        // How many like it and have played it, as soon as somebody knows.
        let c = self.counts();
        let come = self.glide(Go::On(Spot::Counts), c.any() as u8 as f32, 0.0, 110.0);
        let (from, loved) = (x, self.lit(Spot::Love, self.now.is_some_and(|i| self.loves(i))));
        for (n, sign) in [(c.likes, "heart"), (c.plays, "play")] {
            let Some(text) = n.map(facts::short) else { continue };
            let wide = g.measure(&text, 13.0, 400) + 2.0;
            let dot = if x > a.x { 13.0 } else { 0.0 };
            if x + dot + 18.0 + wide > a.right() {
                break;
            }
            if dot > 0.0 {
                g.circle(x + 1.5, y + 10.5, 1.5, p.dim.alpha(p.dim.a * 0.7 * come));
                x += dot;
            }
            let (dim, spot) = (p.dim.alpha(p.dim.a * come), rect(x, y + 3.5, 14.0, 14.0));
            if sign == "heart" {
                // Yours is one of them.
                let side = 13.5 * (1.0 + 0.5 * (loved * std::f32::consts::PI).sin());
                g.icon(sign, spot.center(side, side), rgb(shelf::RED).alpha((0.85 + 0.15 * loved) * come), true);
            } else {
                g.icon(sign, spot.center(12.0, 12.0), dim, true);
            }
            g.text(&text, rect(x + 18.0, y, wide, 20.0), style(13.0, 400, dim));
            x += 18.0 + wide + 9.0;
        }
        if c.any() && x > from {
            spots.push((rect(from, y, x - from, 20.0), Spot::Counts));
        }
    }
    fn counts(&self) -> facts::Counts {
        self.track().filter(|_| self.prefs.on("counts", true)).map_or(Default::default(), |t| self.facts.counts(&t.path))
    }
    /// Who likes the song that is on.
    fn ask_counts(&mut self) {
        // The names of files go only out if their covers may be looked for, too.
        let may = |t: &&Track| self.prefs.on("counts", true) && (web::of(&t.path).is_some() || self.prefs.on("online", true));
        if let Some((path, name)) = self.track().filter(may).map(|t| (t.path.clone(), t.name())) {
            self.facts.count(&path, name, self.sound.at().1);
        }
    }
    /// The cover, or what the waveform is drawn on; that has a layer of its own.
    fn draw_scope(&self, g: &mut Painter, l: &Places, stage: Option<&Bitmap>, web: bool) {
        let ((p, dark), a) = (self.tone(), l.scope);
        if a.h <= 30.0 {
            return;
        }
        g.fill(a, 14.0, p.solid.alpha(0.31 + 0.17 * dark));
        if web {
            g.clip(a.inset(1.0, 1.0));
            if let Some(b) = stage.filter(|_| self.vinyl()) {
                g.image(b, a, 14.0, 0.1 * self.glide(Go::Stage, 1.0, 0.0, 110.0));
            } else if let Some(b) = stage {
                let come = self.glide(Go::Stage, 1.0, 0.0, 110.0);
                // Its own light around it.
                g.image(b, a, 14.0, 0.16 * come);
                let side = (a.h * 0.78).min(240.0) * (0.94 + 0.06 * come);
                let c = a.center(side, side);
                for i in 0..10 {
                    let out = 14.0 - i as f32 * 1.4;
                    g.fill(c.inset(-out, -out).offset(0.0, 6.0), 14.0 + out, Color::BLACK.alpha(0.035 * come));
                }
                g.image(b, c, 14.0, come);
            }
            g.unclip();
        } else if !self.vinyl() {
            let w = l.wave;
            for i in 0..=10 {
                g.fill(rect(w.x + (i as f32 * (w.w - 1.0) / 10.0).floor(), w.y, 1.0, w.h), 0.0, p.line);
            }
            for i in 0..=4 {
                g.fill(rect(w.x, w.y + (i as f32 * (w.h - 1.0) / 4.0).floor(), w.w, 1.0), 0.0, p.line);
            }
            for (i, name) in ["L", "R"].into_iter().enumerate() {
                let y = w.bottom() + 9.0 + i as f32 * 15.0;
                g.text(name, rect(w.x, y - 4.0, 12.0, 16.0), style(11.0, MONO, p.dim));
                self.meter(g, rect(w.x + 20.0, y, w.w - 20.0, 8.0), 1.0, p.track);
            }
            for (i, name) in ["−48", "−36", "−24", "−12", "0 dB"].into_iter().enumerate() {
                let x = w.x + 20.0 + (w.w - 20.0) * i as f32 / 4.0;
                let s = style(11.0, MONO, p.dim);
                let (x, s) = match i {
                    0 => (x, s),
                    4 => (x - 60.0, s.right()),
                    _ => (x - 30.0, s.middle()),
                };
                g.text(name, rect(x, w.bottom() + 36.0, 60.0, 16.0), s);
            }
        }
        g.stroke(a, 14.0, 1.0, p.line);
    }
    /// What the picture of the sound shows. `a` is where that is.
    fn draw_tabs(&self, g: &Painter, a: Rect) -> Vec<(Rect, Spot)> {
        let (p, _) = self.tone();
        let vinyl = self.vinyl();
        let goal = if vinyl { 2.0 } else { self.spectrum as u8 as f32 };
        let k = self.glide(Go::Tab, goal, goal, 60.0);
        let b = rect(a.x + 14.0, a.y + 10.0, 78.0, 28.0);
        g.fill(b.offset(82.0 * k, 0.0), 8.0, p.track);
        let mut all = vec![("Waveform", Spot::Live), ("Spectrum", Spot::Spectrum)];
        // The time stands on the other side.
        if vinyl || a.w > 400.0 && self.prefs.on("vinyl", true) && !self.no_vinyl {
            all.push(("Record", Spot::Vinyl));
        }
        let one = |(i, (name, spot)): (usize, (&str, Spot))| {
            let (b, on) = (b.offset(82.0 * i as f32, 0.0), (1.0 - (k - i as f32).abs()).max(0.0));
            g.fill(b, 8.0, p.card.alpha(p.card.a * self.warm(spot) * (1.0 - on)));
            g.text(name, b, style(12.0, 400, p.dim.mix(p.text, on)).middle());
            (b, spot)
        };
        all.into_iter().enumerate().map(one).collect()
    }
    /// Where the knob of the song is, from 0 to 1, and the line it is on.
    fn seek_at(&self, l: &Places) -> (f32, Rect) {
        let (time, length) = self.sound.at();
        let side = if length >= 3600.0 { 52.0 } else { 40.0 };
        (if length > 0.0 { (time / length) as f32 } else { 0.0 }, l.seek.inset(side + 3.0, 0.0))
    }
    /// The loud parts are high and the quiet ones low. They grow out of the line when they are known.
    fn draw_hills(&self, g: &Painter, bar: Rect, col: Color) {
        let high = 9.0 * self.hills_high();
        if high < 0.3 {
            return;
        }
        let n = self.hills.len() as f32 - 1.0;
        for side in [-1.0, 1.0] {
            let all: Vec<(f32, f32)> = self.hills.iter().enumerate().map(|(i, v)| (bar.x + 1.0 + (bar.w - 2.0) * i as f32 / n, bar.cy() + side * (1.0 + high * v))).collect();
            g.curve(&all, Some((bar.cy(), col)), 0.6, col.alpha(col.a * 0.5));
        }
    }
    fn hills_high(&self) -> f32 {
        let there = !self.hills.is_empty();
        self.glide(Go::Hills, there as u8 as f32, 0.0, 160.0) * there as u8 as f32
    }
    /// Where the pointer is on the line of the song.
    fn aims(&self) -> Option<f32> {
        let bar = self.seek_at(&self.places()).1;
        let on = self.over == Some(Spot::Seek) && self.down.is_none() && self.cards.is_empty() && self.sound.at().1 > 0.0;
        on.then(|| self.pointer.0.clamp(bar.x + 6.0, bar.right() - 6.0))
    }
    /// What is there when the pointer is at `x`: the time, and what is sung then.
    fn heard_at(&self, x: f32) -> (String, Option<String>) {
        let bar = self.seek_at(&self.places()).1;
        let time = self.sound.at().1 * ((x - bar.x - 6.0) / (bar.w - 12.0)).clamp(0.0, 1.0) as f64;
        let line = match &self.sheet {
            Sheet::Timed(all) => {
                let line = all.iter().rposition(|v| v.at <= time + 0.3).map(|i| all[i].words.iter().map(|w| &w.0[..]).collect::<Vec<_>>().join(" "));
                Some(line.filter(|l| !l.is_empty()).unwrap_or_else(|| "♪".into()))
            }
            _ => None,
        };
        (format!("{}:{:02}", time as u64 / 60, time as u64 % 60), line)
    }
    /// Where the song is, and what can be done with it.
    fn draw_strip(&self, g: &mut Painter, l: &Places, spots: &mut Vec<(Rect, Spot)>) {
        let (p, _) = self.tone();
        if self.full {
            let b = rect(l.song.x - 6.0, l.seek.y - 14.0, l.song.w + 12.0, l.strip.bottom() - l.seek.y + 26.0);
            g.fill(b, 22.0, p.solid.alpha(0.86));
            g.stroke(b, 22.0, 1.0, p.line);
        }
        let (time, length) = self.sound.at();
        let clock = |t: f64| format!("{}:{:02}", t as u64 / 60, t as u64 % 60);
        let s = style(13.0, MONO, p.dim);
        let (part, bar) = self.seek_at(l);
        let side = bar.x - l.seek.x - 3.0;
        g.text(&clock(time), rect(l.seek.x, l.seek.y, side, 24.0), s);
        g.text(&clock(length), rect(l.seek.right() - side, l.seek.y, side, 24.0), s.right());
        if self.down == Some(Spot::Seek) {
            self.snap(Go::Seek, part * bar.w);
        }
        // The rest of it moves by itself.
        self.draw_hills(g, bar, p.track);
        g.fill(rect(bar.x, bar.cy() - 2.0, bar.w, 4.0), 2.0, p.track);
        // How far it would jump.
        if let Some(x) = self.aims() {
            let from = bar.x + 6.0 + (bar.w - 12.0) * part;
            g.fill(rect(from.min(x), bar.cy() - 2.0, (x - from).abs(), 4.0), 2.0, p.text.alpha(0.28));
            g.fill(rect(x - 1.0, bar.cy() - 9.0, 2.0, 18.0), 1.0, p.text.alpha(0.75));
        }
        spots.push((bar, Spot::Seek));
        let y = l.strip.cy();
        let mut x = l.strip.x;
        for (spot, name, wide, on) in [
            (Spot::Shuffle, "shuffle", 36.0, self.shuffled),
            (Spot::Prev, "prev", 36.0, false),
            (Spot::Play, "", 48.0, true),
            (Spot::Next, "next", 36.0, false),
            (Spot::Repeat, "repeat", 36.0, self.repeat > 0),
        ] {
            let b = rect(x, y - wide / 2.0, wide, wide);
            x += wide + 4.0;
            let (warm, size) = (self.warm(spot), self.size_of(spot));
            if spot == Spot::Play {
                g.circle(b.cx(), b.cy(), (24.0 + 1.5 * warm) * size, p.accent);
                self.sign(g, (b.cx(), b.cy()), 20.0 * size, p.on_accent);
            } else {
                g.fill(b.center(wide * size, wide * size), 8.0, p.card.alpha(p.card.a * warm));
                let quiet = matches!(spot, Spot::Shuffle | Spot::Repeat);
                let side = if quiet { 18.0 } else { 20.0 } * size;
                let lit = self.lit(spot, on);
                g.icon(name, b.center(side, side), if quiet { p.dim } else { p.text }.mix(p.accent, lit), !quiet);
                if spot == Spot::Repeat && self.repeat == 2 {
                    g.text("1", rect(b.right() - 12.0, b.y + 2.0, 12.0, 14.0), style(10.0, 700, p.accent));
                }
            }
            spots.push((b, spot));
        }
        if self.karaoke() {
            let sings = !matches!(self.sheet, Sheet::None);
            let words = sings.then_some((Spot::Lyrics, "tile-words", "Lyrics", 90.0, self.singing));
            for (spot, icon, name, wide, on) in words.into_iter().chain([(Spot::Voice, "mic", "Quiet voice", 122.0, self.chorus.hush), (Spot::Full, "remove", "Close", 82.0, false)]) {
                if x + 12.0 + wide > l.strip.right() - 232.0 {
                    continue;
                }
                let b = rect(x + 12.0, y - 17.0, wide, 34.0);
                x += wide + 8.0;
                let (lit, size) = (self.lit(spot, on), self.size_of(spot));
                g.fill(b.center(b.w * size, b.h * size), 17.0, p.card.mix(p.track, self.warm(spot)).mix(p.accent, lit));
                let ink = p.text.mix(p.on_accent, lit);
                g.icon(icon, rect(b.x + 12.0, b.cy() - 8.0, 16.0, 16.0), ink, false);
                g.text(name, rect(b.x + 33.0, b.y, b.w - 36.0, b.h), style(13.0, 500, ink));
                spots.push((b, spot));
            }
        }
        let wide = (l.strip.right() - x - 12.0).min(208.0);
        if wide > 110.0 {
            let s = rect(l.strip.right() - wide, y - 18.0, wide, 36.0);
            let m = rect(s.x, s.y, 36.0, 36.0);
            g.fill(m, 8.0, p.card.alpha(p.card.a * self.warm(Spot::Mute)));
            let loud = if self.muted { 0.0 } else { self.volume };
            let size = 18.0 * self.size_of(Spot::Mute);
            g.icon(if loud > 0.0 { "mute" } else { "silent" }, m.center(size, size), p.text, false);
            let r = rect(s.right() - 52.0, s.y + 2.0, 52.0, 32.0);
            let size = self.size_of(Spot::Speed);
            g.fill(r.center(r.w * size, r.h * size), 8.0, p.card.mix(p.track, self.warm(Spot::Speed)));
            g.text(&format!("{}×", self.speed), r, style(13.0 * size, MONO, p.text).middle());
            let v = rect(m.right() + 8.0, y - 12.0, r.x - m.right() - 24.0, 24.0);
            if self.down == Some(Spot::Volume) {
                self.snap(Go::Loud, loud);
            }
            self.slider(g, v, self.glide(Go::Loud, loud, loud, 60.0), Spot::Volume);
            spots.extend([(m, Spot::Mute), (r, Spot::Speed), (v, Spot::Volume)]);
        }
    }
    fn slider(&self, g: &Painter, a: Rect, part: f32, spot: Spot) {
        let ((p, _), part) = (self.tone(), part.clamp(0.0, 1.0));
        let line = rect(a.x, a.cy() - 2.0, a.w, 4.0);
        g.fill(line, 2.0, p.track);
        let x = a.x + 6.0 + (a.w - 12.0) * part;
        g.fill(rect(line.x, line.y, x - line.x, 4.0), 2.0, p.accent);
        let held = self.glide(Go::Press(spot), (self.down == Some(spot)) as u8 as f32, 0.0, 60.0);
        g.circle(x, a.cy(), 6.0 + 1.8 * self.warm(spot).max(held), p.accent);
    }
    fn meter(&self, g: &Painter, a: Rect, part: f32, col: Color) {
        let mut x = 0.0;
        while x < a.w * part {
            g.fill(rect(a.x + x, a.y, 6f32.min(a.w * part - x), a.h), 0.0, col);
            x += 8.0;
        }
    }
    /// The plate of the queue, and what is above and beneath the songs.
    fn draw_list(&self, g: &mut Painter, a: Rect, shown: &[usize], spots: &mut Vec<(Rect, Spot)>) {
        let (p, dark) = self.tone();
        self.pane(g, a);
        let inner = a.inset(10.0, 12.0);
        self.draw_shelf(g, inner, spots);
        let s = rect(inner.x, inner.y + 40.0, inner.w, 34.0);
        g.fill(s, 8.0, p.solid.alpha(0.31 + 0.17 * dark));
        let lit = self.lit(Spot::Search, self.typing);
        g.stroke(s, 8.0, 1.0, p.line.mix(p.accent, lit));
        g.icon("searchIcon", rect(s.x + 12.0, s.cy() - 9.0, 18.0, 18.0), p.dim.mix(p.accent, lit), false);
        let words = rect(s.x + 38.0, s.y, s.w - 50.0, s.h);
        if self.find.is_empty() && !self.typing {
            g.text(if self.shelf == Shelf::Queue { "Search queue" } else { "Search here" }, words, style(14.0, 400, p.dim));
        } else {
            g.text(&format!("{}{}", self.find, if self.typing { "▏" } else { "" }), words, style(14.0, 400, p.text));
        }
        spots.push((s, Spot::Search));
        if shown.is_empty() {
            g.text(self.nothing_here(), self.list_in(a), TextStyle { wrap: true, ..style(14.0, 400, p.dim).middle() });
        }
        self.draw_end(g, a, spots);
    }
    /// The songs of the queue. `a` is all of its plate.
    fn draw_rows(&mut self, a: Rect, shown: &[usize]) {
        let list = self.list_in(a);
        self.scroll = self.scroll.min((shown.len() as f32 * ROW - list.h).max(0.0)).max(0.0);
        self.part.set(ROWS);
        let scroll = self.glide(Go::Scroll, self.scroll, self.scroll, 62.0).max(0.0);
        // One more on either side, for those that are on their way.
        let first = ((scroll / ROW) as usize).saturating_sub(1);
        let some: Vec<(usize, usize)> = shown.iter().copied().enumerate().skip(first).take((list.h / ROW) as usize + 4).collect();
        let covers: Vec<_> = some.iter().map(|(_, i)| self.files[*i].path.clone()).collect::<Vec<_>>().iter().map(|p| self.picture(p, 72)).collect();
        let on = self.now.and_then(|now| shown.iter().position(|i| *i == now));
        self.beat.set(None);
        self.facts.measure(some.iter().map(|(_, i)| &self.files[*i].path));
        let (lies, takes) = (self.lies(), !matches!(self.shelf, Shelf::Most | Shelf::Rested));
        self.put(ROWS, rect(list.x, list.y, list.w + 6.0, list.h), |me, g, spots| {
            let (p, _) = me.tone();
            spots.push((list, Spot::List));
            g.clip(rect(list.x, list.y, list.w + 6.0, list.h));
            if let Some(n) = on {
                let y = list.y - scroll + me.glide(Go::Mark, n as f32 * ROW, n as f32 * ROW, 70.0);
                g.fill(rect(list.x, y, list.w, ROW), 10.0, p.accent.alpha(0.1));
                g.fill(rect(list.x, y + 8.0, 2.0, ROW - 16.0), 1.0, p.accent);
            }
            for (nth, ((n, i), cover)) in some.iter().zip(&covers).enumerate() {
                let t = &me.files[*i];
                let (y, there, clear) = me.row_at(&t.path, *n, nth, cover.is_some());
                let r = rect(list.x + 14.0 * (1.0 - there), list.y + y - scroll, list.w, ROW);
                let on = me.now == Some(*i);
                let (warm, off, held) = (me.warm(Spot::Row(*i)), me.warm(Spot::Remove(*i)), me.warm(Spot::Heart(*i)));
                let fetch = me.warm(Spot::Keep(*i));
                let (under, lit) = (warm.max(off).max(held).max(fetch), me.lit(Spot::Row(*i), on));
                let faint = |c: Color| c.alpha(c.a * there);
                g.fill(r, 10.0, p.card.alpha(p.card.a * under * (1.0 - lit)));
                if on {
                    // Only whole ones move, for they are not cut at the end of the list.
                    if r.y >= list.y && r.bottom() <= list.bottom() {
                        me.beat.set(Some((r.x + 14.0, r.cy())));
                    } else {
                        for k in 0..3 {
                            let high = if me.playing { 0.16 + 0.84 * me.envelope[HISTORY - 1 - k * 3].min(1.0) } else { [0.4, 0.8, 0.55][k] } * 20.0;
                            g.fill(rect(r.x + 14.0 + k as f32 * 5.0, r.cy() - high / 2.0, 3.0, high), 1.0, p.accent);
                        }
                    }
                } else {
                    let nth = lies.iter().skip(*n).position(|l| l == i).map_or(0, |k| k + n + 1);
                    g.text(&nth.to_string(), rect(r.x + 4.0, r.y, 32.0, ROW), style(12.0, MONO, faint(p.dim)).middle());
                }
                let pic = rect(r.x + 44.0, r.cy() - 17.0, 34.0, 34.0);
                g.fill(pic, 8.0, faint(p.track));
                if let Some(b) = cover {
                    g.image(b, pic, 8.0, clear * there);
                }
                let (web, here, comes) = (web::of(&t.path).is_some(), me.keeper.has(&t.path), me.keeper.comes(&t.path));
                // How long it is, until the pointer comes and wants the button that takes it away.
                let long = me.facts.long(&t.path).map(facts::clock);
                let end = r.right()
                    - if long.is_some() {
                        42.0
                    } else if takes {
                        32.0
                    } else {
                        4.0
                    };
                // One of the web can be fetched, always at the same place.
                let down = rect(end - 26.0, r.cy() - 14.0, 26.0, 28.0);
                let end = if web { end - 26.0 } else { end };
                if web {
                    let there = there * if here || comes.is_some() { 1.0 } else { 0.55 + 0.45 * under.max(lit) };
                    me.draw_down(g, down, (Spot::Keep(*i), here, comes), p, there);
                }
                // The heart takes its room when it is there.
                let heart = rect(end - 26.0, r.cy() - 14.0, 26.0, 28.0);
                let loved = me.loves(*i);
                let room = 26.0 * me.lit(Spot::Heart(*i), loved).max(under);
                let words = rect(pic.right() + 8.0, r.y, end - pic.right() - 12.0 - room, ROW);
                let two = !t.artist.is_empty();
                let title = rect(words.x, words.y + if two { 6.0 } else { 0.0 }, words.w, if two { 18.0 } else { ROW });
                g.text(&t.title, title, style(13.0, 600, faint(p.text.mix(p.accent, lit))));
                if two {
                    g.text(&t.artist, rect(words.x, words.y + 24.0, words.w, 17.0), style(12.0, 400, faint(p.dim)));
                }
                me.draw_heart(g, heart, 15.0, Spot::Heart(*i), loved, p.dim.mix(rgb(shelf::RED), held).alpha(under));
                let x = rect(r.right() - 32.0, r.cy() - 14.0, 28.0, 28.0);
                if takes {
                    g.fill(x, 8.0, p.track.alpha(p.track.a * off));
                    g.icon("remove", x.center(16.0, 16.0), faint(p.dim.alpha(p.dim.a * under)), false);
                }
                if let Some(long) = &long {
                    let gone = if takes { under } else { 0.0 };
                    g.text(long, rect(r.right() - 60.0, r.y, 52.0, ROW), style(11.5, 400, faint(p.dim.alpha(p.dim.a * (1.0 - gone)))).right());
                }
                // Only the part in the list can be touched.
                let (top, end) = (r.y.max(list.y), r.bottom().min(list.bottom()));
                if end > top {
                    spots.push((rect(r.x, top, r.w, end - top), Spot::Row(*i)));
                    let seen = |x: Rect| rect(x.x, x.y.max(list.y), x.w, (x.bottom().min(list.bottom()) - x.y.max(list.y)).max(0.0));
                    spots.push((seen(heart), Spot::Heart(*i)));
                    if web {
                        spots.push((seen(down), Spot::Keep(*i)));
                    }
                    if takes {
                        spots.push((seen(x), Spot::Remove(*i)));
                    }
                }
            }
            let all = shown.len() as f32 * ROW;
            if all > list.h {
                let high = (list.h * list.h / all).max(24.0);
                g.fill(rect(list.right() + 3.0, list.y + (list.h - high) * (scroll / (all - list.h)).min(1.0), 3.0, high), 1.5, p.track);
            }
            g.unclip();
        });
        self.next_round();
        self.forget(|k| matches!(k, Go::On(Spot::Row(i) | Spot::Heart(i)) if !some.iter().any(|s| s.1 == i)));
        self.draw_bars();
    }
    /// Three songs that could come next, beneath the queue.
    fn draw_ideas(&self, g: &mut Painter, all: Rect, pictures: &[Option<Rc<Bitmap>>], spots: &mut Vec<(Rect, Spot)>) {
        if pictures.is_empty() {
            return;
        }
        let (p, _) = self.tone();
        g.fill(rect(all.x, all.y, all.w, 1.0), 0.0, p.line);
        let (open, warm) = (self.prefs.on("ideas", true), self.warm(Spot::Fold));
        let head = rect(all.x, all.y + 4.0, all.w, 24.0);
        g.text("Could come next", rect(head.x + 4.0, head.y, head.w - 36.0, head.h), style(12.0, 600, p.dim.mix(p.text, warm)));
        g.icon(if open { "down" } else { "tile-up" }, rect(head.right() - 22.0, head.cy() - 7.0, 14.0, 14.0), p.dim.mix(p.text, warm), false);
        spots.push((head, Spot::Fold));
        if !open {
            return;
        }
        let wide = (all.w - 8.0) / 3.0;
        for (i, ((path, _), picture)) in self.ideas.iter().zip(pictures).enumerate() {
            let b = rect(all.x + i as f32 * (wide + 4.0), all.y + 30.0, wide, 44.0);
            let (warm, size) = (self.warm(Spot::Idea(i)), self.size_of(Spot::Idea(i)));
            g.fill(b, 10.0, p.card.mix(p.track, warm));
            let side = 34.0 * (1.0 + 0.04 * warm) * size;
            let pic = rect(b.x + 22.0 - side / 2.0, b.cy() - side / 2.0, side, side);
            g.fill(pic, 7.0, p.track);
            if let Some(b) = picture {
                g.image(b, pic, 7.0, 1.0);
            }
            let words = rect(b.x + 45.0, b.y, b.w - 50.0, b.h);
            let title = &self.files.iter().find(|t| t.path == *path).map_or_else(|| Track::new(path.clone()).title, |t| t.title.clone());
            // In two lines, and no more.
            let high = |wrap| self.gfx.shared.measure(title, 12.0, 600, wrap).1;
            let (line, high) = (high(None), high(Some(words.w)).min(2.0 * high(None)));
            let a = rect(words.x, b.cy() - high / 2.0, words.w, high);
            g.clip(a);
            g.text(title, rect(a.x, a.y, a.w, high + line * 4.0), TextStyle { wrap: true, ..style(12.0, 600, p.text) });
            g.unclip();
            spots.push((b, Spot::Idea(i)));
        }
    }

    /// Nobody sings yet: three dots breathe, and fill one after the other until somebody does.
    fn draw_dots(&self, g: &Painter, a: Rect, (time, (from, to), side): (f64, (f64, f64), f32), col: Color) {
        let (k, left) = (a.h / 26.0, (to - time) as f32);
        // The very last moment they shrink, and make room for the words.
        let there = ((time - from) as f32 / 0.35).min(left / 0.35).clamp(0.0, 1.0);
        let part = ((time - from) / (to - from - 0.5).max(0.1)).clamp(0.0, 1.0) as f32 * 3.0;
        let breath = if self.prefs.on("calm", false) { 1.0 } else { 1.0 + 0.1 * (time as f32 * 2.4).sin() };
        let (step, x) = (19.0 * k, a.x + 6.0 * k + side * (a.w - 50.0 * k));
        for i in 0..3 {
            let nth = if side == 1.0 { 2 - i } else { i } as f32;
            let full = (part - nth).clamp(0.0, 1.0);
            g.circle(x + i as f32 * step, a.cy(), 5.2 * k * there * breath * (0.84 + 0.16 * full), col.alpha(col.a * (0.24 + 0.7 * full)));
        }
    }
    /// The next picture of what moves.
    fn move_pictures(&mut self, live: bool) {
        let length = self.sound.at().1;
        let time = self.even_time();
        if live {
            let seen = self.sound.seen();
            // What fades does so at the same pace, however many pictures there are.
            let gone = std::mem::replace(&mut self.measured, Instant::now()).elapsed().as_secs_f32().min(0.3) * 1000.0 / PICTURE;
            let (mut sum, mut top) = (0.0, 0f32);
            for c in 0..2 {
                let high = seen.iter().fold(0f32, |m, s| m.max(s[c].abs()));
                sum += seen.iter().map(|s| s[c] * s[c]).sum::<f32>();
                top = top.max(high);
                self.peaks[c] = high.max(self.peaks[c] * 0.88f32.powf(gone));
            }
            // Of loud recordings the changes would not be seen otherwise.
            let level = (0.4 * top + 1.6 * (sum / (2 * seen.len()) as f32).sqrt()).min(1.0);
            let tick = (time * 48.0) as i64;
            let n = if self.tick < 0 { 1 } else { (tick - self.tick).clamp(0, HISTORY as i64) } as usize;
            self.envelope.copy_within(n.., 0);
            self.envelope[HISTORY - n.max(1)..].fill(level);
            self.tick = tick;
            if self.spectrum || self.desk.is_some() {
                let keep = 0.6f32.powf(gone);
                for (l, new) in self.levels.iter_mut().zip(bands(&seen)) {
                    *l = *l * keep + new * (1.0 - keep);
                }
            }
        }
        self.draw_bars();
        if self.now.is_none() || self.covered() || !self.sight {
            return;
        }
        if self.karaoke() && !self.lyrics_on() {
            self.spots[WAVE].clear();
            self.spots[WORDS].clear();
            self.hide_wave();
            if self.glows() {
                let a = self.words_in(&self.places());
                self.chant_on(None, time, a);
            }
            return;
        }
        if self.lyrics_on() {
            self.spots[WAVE].clear();
            // A colour that changes softly needs fewer pictures than what moves.
            if live && !self.chants() && self.sang.elapsed().as_secs_f32() * 1000.0 < PICTURE * 0.7 {
                return;
            }
            self.sang = Instant::now();
            return self.sing(time);
        }
        if self.filmed() || self.track().is_some_and(|t| web::of(&t.path).is_some()) {
            self.hide_wave();
            self.spots[WAVE].clear();
            self.spots[WORDS].clear();
            return self.spot_vinyl();
        }
        self.part.set(WAVE);
        let (scale, (p, _), l) = (self.scale(), self.tone(), self.places());
        let (w, k) = (l.wave.offset(-l.scope.x, -l.scope.y), l.scope);
        if w.h < 8.0 {
            return self.hide_wave();
        }
        let done = if length > 0.0 { (time / length) as f32 } else { 0.0 };
        if self.vinyl() {
            self.hide_wave();
        } else {
            self.move_wave(w, time, done);
        }
        // The rest is another one only with every second.
        if live && self.clocked == time as i64 {
            return;
        }
        self.clocked = time as i64;
        let mut tabs = vec![];
        let me = &*self;
        let _ = self.layers[WAVE].paint(k.w, k.h, scale, |g| {
            tabs = me.draw_tabs(g, rect(0.0, 0.0, k.w, k.h));
            let clock = format!("{}:{:02}", time as u64 / 60, time as u64 % 60);
            g.text(&clock, rect(k.w - 134.0, 8.0, 120.0, 32.0), style(20.0, MONO, p.text).right());
        });
        self.spots[WORDS].clear();
        self.spots[WAVE] = tabs.into_iter().map(|(b, s)| (b.offset(k.x, k.y), s)).collect();
        self.spot_vinyl();
    }
    /// A click on the record plays or pauses.
    fn spot_vinyl(&mut self) {
        if let Some(a) = self.inside.as_ref().filter(|_| self.vinyl()).map(|i| i.touched()) {
            self.spots[WAVE].insert(0, (a, Spot::Record));
        }
    }
    fn sing(&mut self, time: f64) {
        self.part.set(WORDS);
        let heard = time;
        let (scale, (p, _), a) = (self.scale(), self.tone(), self.words_in(&self.places()));
        // For a whole screen they are larger, white, and in the middle.
        let (big, letter, middle) = (self.karaoke(), self.words_size(), self.words_look().middle);
        let (k, bright) = (letter / 20.0, if big { Color::WHITE } else { p.text });
        let free = self.leafed.is_none_or(|l| l.elapsed().as_secs() >= 4);
        let time = time + 0.3;
        let wide = a.w - 24.0;
        let mut goal = None;
        let mut spots = vec![];
        let (leaf, me) = (self.glide(Go::Leaf, self.leaf, self.leaf, if free { 150.0 } else { 60.0 }), &*self);
        // How high the lines are changes only with the song and the window, and is slow to find out.
        let mut highs = self.highs.borrow_mut();
        let kind = wide as u32 * 100 + letter as u32;
        if (highs.0, highs.1) != (self.turn, kind) {
            *highs = (self.turn, kind, vec![]);
        }
        let (mut now, mut done, mut line, mut pause) = (None, 0.0, rect(0.0, 0.0, 0.0, 0.0), None);
        if let Sheet::Timed(all) = &me.sheet {
            now = all.iter().rposition(|v| v.at <= time);
            done = now.map_or(0.0, |i| all[i].words.iter().map(|(_, from, to)| ((time - from) / (to - from).max(0.05)).clamp(0.0, 1.0) as f32).sum());
            pause = now.and_then(|i| pause_of(all, i));
        }
        // Whose words move is no part of what is painted here.
        me.leaf_now.set(leaf);
        drop(highs);
        let chants = self.chants();
        if chants {
            self.chant_on(now, heard, a);
            done = pause.map_or(0.0, |_| heard as f32);
        } else {
            self.chant_off();
            if pause.is_some() {
                done = heard as f32;
            }
        }
        let me = &*self;
        let mut highs = self.highs.borrow_mut();
        let chant = me.chant.as_ref().filter(|_| chants);
        let own = chant.map_or(vec![], |c| c.own());
        let state: Sung = (self.turn, now, leaf, a, scale, bright, own.clone(), chant.map_or(bright, |c| c.tint(0, 0)));
        // Most of the time only the line that is sung changes, or nothing.
        let same = me.sung.as_ref().filter(|s| s.0 == state && me.layers[WORDS].lasts());
        if same.is_some_and(|s| s.1 == done) {
            return;
        }
        let some = same.map(|s| s.2).filter(|r| r.h > 0.0 && (!chants || pause.is_some()));
        let _ = self.layers[WORDS].paint_only(rect(0.0, 0.0, a.w, a.h), some, scale, |g| {
            match &me.sheet {
                Sheet::Timed(all) => {
                    let on = now;
                    let mut y = a.h * 0.4 - leaf;
                    for (i, v) in all.iter().enumerate() {
                        let far = on.map_or(i as f32 + 1.0, |o| (i as f32 - o as f32).abs());
                        // Near the edges they fade away.
                        let edge = chant::edge_of(y, a.h, k);
                        let quiet = bright.alpha(edge * chant::quiet_of(far, big));
                        if let Some(high) = highs.2.get(i).filter(|h| y > a.h || y + **h < 0.0 || some.is_some() && on != Some(i)) {
                            // Nobody sees it.
                            if on == Some(i) {
                                goal = Some(y + leaf - a.h * 0.4);
                            }
                            y += high + 15.0 * k;
                            continue;
                        }
                        let words: Vec<(&str, Color)> = v
                            .words
                            .iter()
                            .enumerate()
                            .map(|(j, (w, from, to))| {
                                // What is over keeps its colour.
                                if let Some(c) = chant.filter(|_| on.is_some_and(|o| i < o)) {
                                    return (w.as_str(), c.tint(i, j).alpha(quiet.a));
                                }
                                let part = if on == Some(i) { ((time - from) / (to - from).max(0.05)).clamp(0.0, 1.0) as f32 } else { 0.0 };
                                (w.as_str(), quiet.mix(bright.alpha(edge), part))
                            })
                            .collect();
                        let place = rect(12.0, y, wide, 0.0);
                        let shown = !own.contains(&i);
                        let mut high = match words.len() {
                            0 => {
                                if let Some(p) = pause.filter(|_| on == Some(i)) {
                                    let side = match all[i..].iter().find_map(|v| v.words.first()) {
                                        _ if middle => 0.5,
                                        Some(w) if crate::draw::leftwards(&w.0) => 1.0,
                                        _ => 0.0,
                                    };
                                    me.draw_dots(g, rect(12.0, y, wide, 26.0 * k), (heard, p, side), bright.alpha(edge));
                                }
                                26.0 * k
                            }
                            _ if middle => g.verse_mid(&words, place, letter, 700, shown),
                            _ if big => g.verse(&words, place, letter, 700, shown),
                            _ => g.verse(&words, place, letter, 600, shown),
                        };
                        if let Some(means) = me.meant.get(i).filter(|m| !m.is_empty()) {
                            let (all, small) = ([(&means[..], quiet.alpha((quiet.a * 0.82).min(edge * 0.72)))], (letter * 0.62).max(12.5));
                            let place = rect(12.0, y + high + 3.0 * k, wide, 0.0);
                            // On the side where the line is.
                            high += 3.0 * k
                                + if middle { g.verse_mid(&all, place, small, 500, true) } else { g.verse_at(&all, place, small, 500, !v.words.first().is_some_and(|w| crate::draw::leftwards(&w.0))) };
                        }
                        if highs.2.len() == i {
                            highs.2.push(high);
                        }
                        if on == Some(i) {
                            goal = Some(y + leaf - a.h * 0.4);
                            line = rect(0.0, y - 3.0 * k, a.w, high + 6.0 * k);
                        }
                        if y > 0.0 && y + high < a.h {
                            spots.push((rect(a.x, a.y + y, a.w, high), Spot::Line(i)));
                        }
                        y += high + 15.0 * k;
                    }
                }
                Sheet::Plain(all) => {
                    let mut y = 8.0 - leaf;
                    let told = style(if big { 16.0 } else { 12.0 }, 400, if big { bright.alpha(0.6) } else { p.dim });
                    g.text("These lyrics have no times. Scroll to follow", rect(12.0, y, wide, 20.0), if middle { told.middle() } else { told });
                    y += 32.0 * k;
                    for row in all {
                        let edge = ((y + 14.0 * k).min(a.h - y - 14.0 * k) / (40.0 * k)).clamp(0.0, 1.0);
                        let (words, place) = ([(&row[..], bright.alpha(0.86 * edge))], rect(12.0, y, wide, 0.0));
                        y += match big {
                            _ if row.is_empty() => 16.0 * k,
                            true if middle => g.verse_mid(&words, place, letter * 0.8, 600, true) + 8.0 * k,
                            true => g.verse(&words, place, letter * 0.8, 600, true) + 8.0 * k,
                            false => g.verse(&words, place, 17.0, 500, true) + 8.0,
                        };
                    }
                }
                Sheet::None => (),
            }
        });
        let partly = some.is_some();
        drop(highs);
        self.sung = Some((state, done, line));
        if !partly {
            self.spots[WORDS] = spots;
        }
        if let Some(to) = goal.filter(|_| free) {
            if (to - self.leaf).abs() > a.h * 2.0 {
                self.snap(Go::Leaf, to);
            }
            if (to - self.leaf).abs() > 0.25 {
                self.leaf = to;
                self.again(1 << WORDS);
            }
        }
    }

    // What somebody does.
    fn spot(&self) -> Option<(Rect, Spot)> {
        if !self.cards.is_empty() {
            return self.card_spot();
        }
        let (x, y) = self.pointer;
        self.spots.iter().rev().flat_map(|part| part.iter().rev()).find(|(a, _)| a.contains(x, y)).copied()
    }
    fn edge(&self) -> Option<ResizeDirection> {
        if self.full || self.window.is_maximized() || !self.cards.is_empty() {
            return None;
        }
        let ((x, y), (w, h)) = (self.pointer, self.size());
        let side = |v: f32, all: f32, by: f32| {
            if v < by {
                -1
            } else if v > all - by {
                1
            } else {
                0
            }
        };
        let near = side(x, w, 6.0) != 0 || side(y, h, 6.0) != 0;
        Some(match (side(x, w, 20.0), side(y, h, 20.0)) {
            _ if !near => return None,
            (-1, -1) => ResizeDirection::NorthWest,
            (1, -1) => ResizeDirection::NorthEast,
            (-1, 1) => ResizeDirection::SouthWest,
            (1, 1) => ResizeDirection::SouthEast,
            (-1, _) => ResizeDirection::West,
            (1, _) => ResizeDirection::East,
            (_, -1) => ResizeDirection::North,
            _ => ResizeDirection::South,
        })
    }
    fn hover(&mut self) {
        if let Some(Spot::Do(Do::Band(i))) = self.down {
            return self.drag_band(i);
        }
        if let (Some(s @ (Spot::Seek | Spot::Volume)), Some((a, _))) = (self.down, self.spots.iter().flatten().find(|s| Some(s.1) == self.down).copied()) {
            let part = ((self.pointer.0 - a.x - 6.0) / (a.w - 12.0)).clamp(0.0, 1.0);
            if s == Spot::Volume {
                self.set_volume(part);
            } else if self.sound.at().1 > 0.0 {
                self.seek(self.sound.at().1 * part as f64);
                self.again(1 << STRIP);
                self.seek_tip();
            }
            return;
        }
        let edge = self.edge();
        let over = if edge.is_some() { None } else { self.spot().map(|s| s.1) };
        self.window.set_cursor_icon(match (edge, over) {
            (Some(ResizeDirection::North | ResizeDirection::South), _) => CursorIcon::NsResize,
            (Some(ResizeDirection::East | ResizeDirection::West), _) => CursorIcon::EwResize,
            (Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast), _) => CursorIcon::NwseResize,
            (Some(_), _) => CursorIcon::NeswResize,
            (_, Some(Spot::Search | Spot::Do(Do::Field(_)))) => CursorIcon::Text,
            (_, Some(s)) if s.button() || matches!(s, Spot::Row(_)) => CursorIcon::Hand,
            _ => CursorIcon::Default,
        });
        self.come_near();
        if over != self.over {
            if self.cards.is_empty() {
                self.touch(self.over);
                self.touch(over);
            }
            self.over = over;
            let song = match over {
                Some(Spot::Row(i)) => self.files.get(i).map(|t| t.path.clone()),
                Some(Spot::Idea(i)) => self.ideas.get(i).map(|t| t.0.clone()),
                Some(Spot::Do(Do::Found(i))) => self.tunes.path(i),
                Some(Spot::Do(Do::Own(i))) => self.files.get(i).map(|t| t.path.clone()),
                _ => None,
            };
            self.rests = song.filter(|p| web::of(p).is_some()).map(|p| (p, Instant::now() + Duration::from_millis(350)));
            self.fresh |= !self.cards.is_empty();
            self.hide_tip();
        }
        if self.aims().is_some() {
            self.again(1 << STRIP);
            self.seek_tip();
        }
    }
    /// Whether the pointer is at the song, or what is written there.
    fn come_near(&mut self) {
        let l = self.places();
        let near = self.pointer.0 >= 0.0 && self.cards.is_empty() && rect(l.song.x, l.song.y, l.song.w, l.seek.y - l.song.y).contains(self.pointer.0, self.pointer.1);
        if std::mem::replace(&mut self.near, near) != near && self.singing {
            self.again(1 << SONG);
        }
    }
    /// Says whether the program ends.
    fn act(&mut self, spot: Spot) {
        if !matches!(spot, Spot::Do(_)) {
            self.close_all();
        }
        match spot {
            Spot::Do(what) => self.perform(what),
            Spot::Settings => self.open(What::Settings),
            Spot::Tune => self.open_tunes(),
            Spot::Help => self.open(What::Keys),
            Spot::Close => self.shut(),
            Spot::Minimize => self.window.set_minimized(true),
            Spot::Maximize => self.window.set_maximized(!self.window.is_maximized()),
            Spot::Add => self.ask_files(),
            Spot::Folder => self.ask_folder(),
            Spot::Hue => {
                // That of the cover, each of the others, and again.
                let next = (self.prefs.number("hue", 0.0) as usize + 1) % HUES.len();
                let own = self.follows_cover() || next > 0;
                if own {
                    self.prefs.set("hue", if self.follows_cover() { 0 } else { next });
                }
                self.set_follows(!own);
                self.say(if own { "A colour of your own" } else { "The colour of the cover" });
            }
            Spot::Theme => {
                // Dark, light, as Windows has it, and again.
                let to = [2, 0, 1][self.mode()];
                self.set_mode(to);
                self.say(["Theme · light", "Theme · dark", "Theme · auto"][to]);
            }
            Spot::Still => {
                let calm = !self.prefs.on("calm", false);
                self.set_calm(calm);
                self.say(if calm { "Motion reduced" } else { "Motion on" });
            }
            Spot::Queue => {
                self.queue_open = !self.queue_open;
                self.rows_at = Instant::now();
                self.prefs.set("queue", self.queue_open);
                self.draw_record();
            }
            Spot::Row(i) => self.play_row(i),
            Spot::Remove(i) => self.take_out(i),
            Spot::Heart(i) => self.love(i),
            Spot::Keep(i) => self.fetch(i),
            Spot::Love => {
                if let Some(i) = self.now {
                    self.love(i);
                }
            }
            Spot::Shelves => {
                let at = self.places().list.map_or(self.pointer, |a| (a.x + 8.0, a.y + 48.0));
                self.open(What::Shelves { at });
            }
            Spot::Idea(i) => {
                if let Some(path) = self.ideas.get(i).map(|s| s.0.clone()) {
                    self.play_path(path);
                }
            }
            Spot::Fold => {
                self.prefs.set("ideas", !self.prefs.on("ideas", true));
                self.ideas_came = true;
                self.dirty = true;
            }
            Spot::Artist => {
                if let Some(name) = self.track().map(|t| t.artist.clone()) {
                    self.meet(&name);
                }
            }
            Spot::Counts => (),
            Spot::Film => {
                self.play(!self.playing);
                // Twice in a row for the whole screen.
                if self.film_at.replace(Instant::now()).is_some_and(|t| t.elapsed().as_millis() < 420) {
                    self.film_at = None;
                    self.fill(!self.full);
                }
            }
            Spot::Full => self.sing_along(),
            Spot::Voice => {
                self.quiet_voice(!self.chorus.hush);
                if !self.karaoke() {
                    self.say(if self.chorus.hush { "The voice gets quieter" } else { "The voice is back" });
                }
            }
            Spot::Clear => self.open(What::Clear),
            Spot::Lyrics => {
                self.singing = !self.singing;
                self.prefs.set("lyrics", self.singing);
            }
            Spot::Sooner | Spot::Later => {
                if let (Sheet::Timed(_), Some(path)) = (&self.sheet, self.track().map(|t| t.path.clone())) {
                    lyrics::nudge(&self.dir.join("lyrics"), &path, if spot == Spot::Later { 500 } else { -500 });
                    self.find_words();
                }
            }
            Spot::Record => self.play(!self.playing),
            Spot::Live | Spot::Spectrum | Spot::Vinyl => {
                self.on_vinyl = spot == Spot::Vinyl;
                self.prefs.set("onVinyl", self.on_vinyl);
                if !self.on_vinyl {
                    self.spectrum = spot == Spot::Spectrum;
                    self.prefs.set("spectrum", self.spectrum);
                }
                self.dirty = true;
            }
            Spot::Shuffle => {
                self.shuffled = !self.shuffled;
                self.before.clear();
                self.say(if self.shuffled { "Shuffle on" } else { "Shuffle off" });
            }
            Spot::Prev => self.next(-1, false, None),
            Spot::Next => self.next(1, false, None),
            Spot::Play if self.now.is_none() => match self.around().first() {
                Some(i) => self.select(*i, true, None),
                None => self.ask_files(),
            },
            Spot::Play => self.play(!self.playing),
            Spot::Repeat => {
                self.repeat = (self.repeat + 1) % 3;
                self.say(["Repeat off", "Repeat queue", "Repeat track"][self.repeat as usize]);
            }
            Spot::Mute => {
                self.muted = !self.muted;
                self.sound.volume(if self.muted { 0.0 } else { self.volume });
            }
            Spot::Speed => {
                let i = SPEEDS.iter().position(|s| *s == self.speed).unwrap_or(2);
                self.speed = SPEEDS[(i + 1) % SPEEDS.len()];
                self.sound.speed(self.speed);
                self.shared(false);
                self.publish();
            }
            Spot::Line(i) => {
                // A quick finger was not on it before, and its words are not known yet.
                if self.chants() && !self.covered() {
                    self.over = Some(spot);
                    let time = self.even_time();
                    self.sing(time);
                }
                if let Sheet::Timed(all) = &self.sheet {
                    // Where the pointer is, if its words are known.
                    let (a, k) = (self.words_in(&self.places()), self.words_size() / 20.0);
                    let highs = self.highs.borrow();
                    let y = a.y + a.h * 0.4 - self.leaf_now.get() + highs.2.iter().take(i).map(|h| h + 15.0 * k).sum::<f32>();
                    let word = self.chant.as_ref().filter(|_| self.chants()).and_then(|c| c.word_at(i, self.pointer.0 - a.x, self.pointer.1 - y));
                    drop(highs);
                    let to = word.unwrap_or(all[i].at);
                    self.seek(to);
                }
            }
            Spot::Search | Spot::Seek | Spot::Volume | Spot::Move | Spot::List => (),
        }
        self.dirty = true;
    }
    fn ask_files(&self) {
        let (dialog, proxy) = (rfd::FileDialog::new().set_parent(&self.window), self.proxy.clone());
        let endings: Vec<&str> = TYPES.iter().map(|t| t.0).collect();
        thread::spawn(move || {
            if let Some(files) = dialog.add_filter("Music", &endings).pick_files() {
                let _ = proxy.send_event(Action::Add(files));
            }
        });
    }
    fn ask_folder(&self) {
        let (dialog, proxy) = (rfd::FileDialog::new().set_parent(&self.window), self.proxy.clone());
        thread::spawn(move || {
            if let Some(folder) = dialog.pick_folder() {
                let _ = proxy.send_event(Action::Add(scan_folder(folder)));
            }
        });
    }
    fn key(&mut self, key: &Key, code: KeyCode) {
        if *key == Key::ContextMenu || code == KeyCode::F10 && self.keys.shift_key() {
            let l = self.places();
            if let (true, Some(i)) = (self.cards.is_empty(), self.now) {
                let from = if self.covered() { l.head } else { l.record };
                self.menu_of(i, (from.x + 40.0, from.cy()));
            }
            return;
        }
        if code == KeyCode::Comma && self.keys.control_key() {
            self.act(Spot::Settings);
            return;
        }
        if code == KeyCode::KeyH && self.keys.control_key() {
            return self.act(Spot::Do(Do::Home(home::On::Open)));
        }
        if code == KeyCode::KeyK && self.keys.control_key() {
            return self.open_tunes();
        }
        if !self.cards.is_empty() {
            return self.card_key(key);
        }
        if self.typing {
            match key {
                Key::Escape => (self.typing, self.find) = (false, String::new()),
                Key::Enter => {
                    self.typing = false;
                    if let Some(i) = self.shown().first().copied().filter(|i| self.now != Some(*i) || !self.playing) {
                        self.play_row(i);
                    }
                }
                Key::Backspace => drop(self.find.pop()),
                _ => return,
            }
            self.scroll = 0.0;
            self.dirty = true;
            self.rows_at = Instant::now();
            return;
        }
        let (at, _) = self.sound.at();
        match key {
            Key::Escape => self.fill(false),
            Key::ArrowLeft => self.seek((at - 5.0).max(0.0)),
            Key::ArrowRight => self.seek(at + 5.0),
            Key::ArrowUp => self.set_volume(self.volume + 0.05),
            Key::ArrowDown => self.set_volume(self.volume - 0.05),
            _ => (),
        }
    }
    fn chars(&mut self, typed: &RefCell<Typed>) {
        let new = std::mem::take(&mut *typed.borrow_mut());
        let mut keys = new.iter().map(|t| t.1);
        for c in char::decode_utf16(new.iter().map(|t| t.0)) {
            self.pressed = keys.next().unwrap_or(0);
            if let Ok(c) = c {
                if c.len_utf16() == 2 {
                    keys.next();
                }
                self.char(c);
            }
        }
    }
    /// A character, as the keyboard of the user has it. Ctrl and a letter come as one of the first 26.
    fn char(&mut self, c: char) {
        if !self.cards.is_empty() {
            return self.card_char(c);
        }
        if !self.typing && c == '\u{16}' {
            // A link that is pasted anywhere is played.
            let text = song::paste_text(self.window.hwnd()).unwrap_or_default();
            self.follow(&text);
            return;
        }
        if self.typing && c == '\u{16}' {
            self.find.extend(song::paste_text(self.window.hwnd()).unwrap_or_default().chars().filter(|c| !c.is_control()));
            (self.scroll, self.dirty, self.rows_at) = (0.0, true, Instant::now());
            return;
        }
        if self.typing && !c.is_control() {
            self.find.push(c);
            (self.scroll, self.dirty, self.rows_at) = (0.0, true, Instant::now());
            return;
        }
        let spot = match c {
            '\u{f}' if self.keys.shift_key() => Spot::Folder,
            '\u{f}' => Spot::Add,
            '\u{6}' => {
                (self.typing, self.dirty) = (true, true);
                return;
            }
            _ if self.typing => return,
            _ => match latin(c, self.pressed) {
                ' ' | 'k' => Spot::Play,
                '?' => Spot::Help,
                'n' => Spot::Next,
                'p' => Spot::Prev,
                'm' => Spot::Mute,
                's' => Spot::Shuffle,
                'r' => Spot::Repeat,
                'q' => Spot::Queue,
                'l' => Spot::Lyrics,
                'h' if self.now.is_some() => Spot::Love,
                '[' => Spot::Sooner,
                ']' => Spot::Later,
                'f' => Spot::Full,
                'e' => Spot::Do(Do::Tones),
                'v' if self.now.is_some() => Spot::Voice,
                'i' => Spot::Do(Do::Toggle("mini")),
                _ => return,
            },
        };
        self.act(spot);
    }
    fn wheel(&mut self, by: f32) {
        if !self.cards.is_empty() {
            return self.turn_card(by);
        }
        match self.spot().map(|s| s.1) {
            Some(Spot::Row(_) | Spot::Remove(_) | Spot::Heart(_) | Spot::Keep(_) | Spot::List) => self.scroll = (self.scroll - by).max(0.0),
            Some(Spot::Volume | Spot::Mute) => self.set_volume(self.volume + by.signum() * 0.05),
            _ if self.lyrics_on() && self.words_in(&self.places()).contains(self.pointer.0, self.pointer.1) => {
                self.leaf = (self.leaf - by).max(0.0);
                self.leafed = Some(Instant::now());
            }
            _ => return,
        }
        self.again(1 << STRIP | 1 << ROWS | 1 << WORDS);
    }
    fn find_words(&mut self) {
        let length = self.sound.at().1;
        if !self.prefs.on("words", true) {
            return self.write_words();
        }
        let Some(t) = self.track() else { return };
        let (path, dir, proxy) = (t.path.clone(), self.dir.join("lyrics"), self.proxy.clone());
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let words = lyrics::bring(&dir, &path, length).unwrap_or_else(|e| {
                eprintln!("No lyrics {e}");
                None
            });
            let _ = proxy.send_event(Action::Words(path, words));
        });
    }
    /// The language the lyrics are explained in.
    fn tongue(&self) -> usize {
        (self.prefs.number("tongue", 0.0) as usize).min(crate::tongue::ALL.len() - 1)
    }
    fn find_meaning(&mut self) {
        self.meaning_came(self.turn, vec![]);
        let to = crate::tongue::ALL[self.tongue()].1;
        let Sheet::Timed(all) = &self.sheet else { return };
        if to.is_empty() {
            return;
        }
        let lines: Vec<String> = all.iter().map(|v| v.words.iter().map(|w| &w.0[..]).collect::<Vec<_>>().join(" ")).collect();
        let (dir, proxy, turn) = (self.dir.clone(), self.proxy.clone(), self.turn);
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            match crate::tongue::meaning(&dir, &lines, to) {
                Ok(all) => drop(proxy.send_event(Action::Meaning(turn, all))),
                Err(e) => eprintln!("No translation {e}"),
            }
        });
    }
    fn meaning_came(&mut self, turn: u64, all: Vec<String>) {
        if turn == self.turn && self.meant != all {
            self.meant = all;
            // Every line has another height now.
            *self.highs.borrow_mut() = Default::default();
            self.sung = None;
            self.again(1 << WORDS);
        }
    }
    /// Whisper listens to it, if it is a file, nobody else knows the words, and it may.
    fn write_words(&mut self) {
        let Some(t) = self.track().filter(|t| web::of(&t.path).is_none()) else { return };
        // It keeps all of the processor busy, which a game needs more.
        if !self.writes || self.writing || !self.prefs.on("scribe", true) || self.filmed() || !matches!(self.sheet, Sheet::None) || crate::desk::film() {
            return;
        }
        let (scribe, song, dir, proxy) = (self.scribe.clone(), t.path.clone(), self.dir.clone(), self.proxy.clone());
        self.writing = true;
        thread::spawn(move || {
            if let Err(e) = scribe.write(&dir, &song, |words| drop(proxy.send_event(Action::Written(song.clone(), words)))) {
                eprintln!("Cannot write down the lyrics {e}");
            }
        });
    }
    fn stop_writing(&mut self) {
        if std::mem::take(&mut self.writing) {
            self.scribe.stop();
        }
    }
    /// A file is listened to once as a whole: how loud it is, and what it looks like.
    fn study(&self, length: f64) {
        let Some(t) = self.track().filter(|_| length <= 1800.0) else { return };
        let (path, proxy, dir) = (t.path.clone(), self.proxy.clone(), self.dir.clone());
        let id = web::of(&path).map(|w| w.1.to_owned());
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            // What was found out about a song is kept.
            if let Some(all) = fs::read(mixes::look_of(&dir, &path)).ok().and_then(|b| sound::Study::unpack(&b)) {
                return drop(proxy.send_event(Action::Studied(path, all.into())));
            }
            let open = match (id, keep::file(&dir, &path)) {
                (None, _) => Some(sound::file(path.clone())),
                (_, Some(f)) => Some(sound::file(f)),
                (Some(id), None) => {
                    // Who only looks for a song goes on sooner, and then the rest of it is not fetched.
                    thread::sleep(Duration::from_secs(5));
                    tube::beside(&id)
                }
            };
            match open.map(sound::study) {
                Some(Ok(all)) => {
                    mixes::keep_look(&dir, &path, &all);
                    let _ = proxy.send_event(Action::Studied(path, all.into()));
                }
                Some(Err(e)) => eprintln!("Cannot study a song {e}"),
                None => (),
            }
        });
    }
    fn studied(&mut self, path: PathBuf, sound::Study { look, loud, grooves, beats }: sound::Study) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if web::of(&path).is_none() && self.prefs.all["loud"][&name].as_f64() != Some(loud as f64) {
            let mut known = self.prefs.all["loud"].as_object().cloned().unwrap_or_default();
            // Not more than the songs of a lifetime.
            if known.len() > 3000 {
                known.clear();
            }
            known.insert(name, loud.into());
            self.prefs.set("loud", known);
        }
        if self.track().is_some_and(|t| t.path == path) {
            self.sound.loud(self.loud_of(&path));
            self.tail = Some(beats.tail);
            self.hills = sound::Study::hills(&grooves, 180);
            (self.overview, self.grooves) = (Some(look), Some(grooves.into()));
            self.dirty = true;
        }
    }
    fn loud_of(&self, path: &Path) -> f32 {
        if web::of(path).is_some() || !self.prefs.on("level", true) {
            return 1.0;
        }
        self.prefs.all["loud"][&*path.file_stem().unwrap_or_default().to_string_lossy()].as_f64().unwrap_or(1.0) as f32
    }
    fn heard(&mut self, h: Heard) {
        match h {
            Heard::Ready(id, length) if id == self.turn => {
                (self.ready, self.failures) = (true, 0);
                self.mates_ready();
                self.turn_record();
                self.publish();
                self.find_words();
                self.study(length);
                if let Some(path) = self.track().map(|t| t.path.clone()) {
                    self.facts.lasts(&path, length);
                }
                self.ask_counts();
                self.prepare();
                if self.prefs.on("offline", false) {
                    if let Some(t) = self.track() {
                        self.keeper.keep(&t.path);
                    }
                }
            }
            Heard::With(out) => self.heard_with(out),
            Heard::Ended(id) if id == self.turn && self.sleeps_now() => {
                self.leave_room();
                self.play(false);
            }
            Heard::Ended(id) if id == self.turn => self.next(1, true, None),
            Heard::Failed(id, why) if id == self.turn => {
                let web = self.track().is_some_and(|t| web::of(&t.path).is_some());
                eprintln!("A song failed: {why}");
                self.dead = true;
                if web && !online::connected() {
                    self.play(false);
                    self.say("No internet connection");
                    return;
                }
                // The next one would be refused as well.
                if tube::is_refusal(&why) {
                    self.play(false);
                    self.say(&why);
                    return;
                }
                // It was heard until now, so another address will do. To go on with the next would surprise.
                if web && self.ready && !self.mended {
                    return self.mend();
                }
                self.say(if web { &why } else { "Unable to open this file · Check location or codec" });
                self.failures += 1;
                if self.fails_alone() {
                    return;
                }
                // The next one, but not for ever.
                if self.playing && self.failures < 4 && self.around().len() > 1 {
                    self.next(1, false, None);
                } else {
                    self.play(false);
                }
            }
            _ => (),
        }
        self.dirty = true;
    }
    /// Once for every picture while it plays.
    fn step(&mut self) {
        let (at, length) = self.sound.at();
        let left = (length - at) / self.speed;
        if self.ready && self.playing && length >= 30.0 && left < 40.0 {
            // The queue may have changed since it began.
            if self.expected != Some(self.turn) {
                self.expected = Some(self.turn);
                self.prepare();
                self.ask_beat();
            }
            let meets = self.meeting();
            let all = self.around();
            let to = self.onwards(&all, 1);
            let last = self.repeat == 0 && !self.shuffled && to >= all.len() as i64;
            // It begins with a bar, for which it may have to wait.
            if left <= meets.as_ref().map_or(BLEND, |m| m.1.over + m.1.long + 0.4)
                && !self.blended
                && self.repeat != 2
                && !last
                && length <= 900.0
                && self.prefs.on("blend", true)
                && all.len() > 1
                && !self.sleeps_after()
                && !self.track().is_some_and(|t| alone(&t.path))
            {
                self.blended = true;
                // Quickly, before something that is not mixed with anything.
                let then = self.up_next.first().cloned().or_else(|| all.get(to as usize).filter(|_| !self.shuffled).and_then(|n| self.files.get(*n)).map(|t| t.path.clone()));
                let over = meets.as_ref().map(|m| m.1.over as f32);
                self.meets = meets;
                self.next(
                    1,
                    true,
                    Some(if let Some(over) = over {
                        over
                    } else if then.is_some_and(|p| alone(&p)) {
                        0.6
                    } else {
                        BLEND as f32
                    }),
                );
            }
        }
        self.move_pictures(self.ready && !self.prefs.on("calm", false));
        if self.now.is_some() && self.sight && !self.covered() {
            self.put_knob(&self.places());
        }
        self.drowse();
        self.brighten();
        self.listen(at, length);
        if self.playing && self.ready {
            if let Some(d) = &mut self.desk {
                d.view.dance(&self.levels);
            }
        }
        if at as i64 != self.second {
            self.second = at as i64;
            self.again(1 << STRIP);
            self.heed_voice();
            // The sleep timer counts down there.
            self.fresh |= self.sleep.is_some();
        }
    }
}
/// How far a list is turned so that the row at `top` is seen in it. A minimized window has no height for one at all.
fn turned_to(scroll: f32, top: f32, high: f32) -> f32 {
    scroll.max(top + ROW - high).min(top).max(0.0)
}
/// Recitations and prayers are not mixed with anything.
fn alone(path: &Path) -> bool {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    words.iter().any(|w| matches!(*w, "quran" | "koran" | "surah" | "surat" | "sura" | "recitation"))
        || ["qur'an", "qur’an", "قرآن", "القران", "سورة", "تلاوة", "أذان", "اذان", "دعاء", "رقية"].iter().any(|w| name.contains(w))
}
/// All of what is painted for the line of the song and the buttons beneath it.
fn strip_in(l: &Places, full: bool) -> Rect {
    let more = if full { 14.0 } else { 0.0 };
    rect(l.song.x + 6.0 - more, l.seek.y - 4.0 - more, l.song.w - 12.0 + 2.0 * more, l.strip.bottom() - l.seek.y + 10.0 + 2.0 * more)
}
/// Where the state of the song stands, its name beneath it, and how large that is.
fn line_in(l: &Places) -> Rect {
    let x = l.record.right() + 16.0;
    rect(x, l.record.y + 2.0, l.song.right() - 16.0 - x, 24.0)
}
fn name_in(l: &Places) -> Rect {
    let line = line_in(l);
    rect(line.x, line.bottom() + 3.0, line.w - 42.0, letters(l) * 1.35 + 22.0)
}
/// The heart beside its name.
fn heart_in(l: &Places) -> Rect {
    let n = name_in(l);
    rect(n.right() + 8.0, n.y + letters(l) * 0.675 - 17.0, 34.0, 34.0)
}
fn letters(l: &Places) -> f32 {
    if l.record.h < 70.0 {
        18.0
    } else {
        (l.song.w * 0.048).clamp(21.0, 32.0)
    }
}
fn at(x: f32, y: f32, scale: f32) -> Vector3 {
    Vector3 { X: (x * scale).round(), Y: (y * scale).round(), Z: 0.0 }
}
fn style(size: f32, weight: u16, color: Color) -> TextStyle {
    TextStyle { size, weight, color, align: Align::Left, wrap: false }
}
impl TextStyle {
    fn middle(self) -> TextStyle {
        TextStyle { align: Align::Center, ..self }
    }
    fn right(self) -> TextStyle {
        TextStyle { align: Align::Right, ..self }
    }
}
/// Within that a song comes that was made ready before.
const SOON: Duration = Duration::from_millis(250);
fn opened(dir: &Path, path: &Path) -> sound::Open {
    if web::of(path).is_none() {
        return sound::file(path.into());
    }
    if let Some(f) = keep::file(dir, path) {
        return sound::file(f);
    }
    let (dir, path) = (dir.to_owned(), path.to_owned());
    Box::new(move || {
        keep::video(&path).and_then(|id| tube::song(dir.clone(), id)()).or_else(|e| {
            if tube::is_refusal(&e.to_string()) {
                return Err(e);
            }
            eprintln!("Looking for another video, {e}");
            let other = keep::another(&path).ok_or(e)?;
            tube::song(dir, other)()
        })
    })
}

pub fn run(dir: PathBuf, mut given: Vec<PathBuf>, name: pin::Name) -> Result<(), Box<dyn std::error::Error>> {
    // One that was out of the way stays there after an update.
    let (small, behind, away) = update::follows(&mut given);
    pin::name(name);
    update::clean();
    fs::create_dir_all(&dir)?;
    let asked = (given.first() == Some(&PathBuf::from("--play"))).then(|| given.get(1).map_or(String::new(), |id| id.to_string_lossy().into_owned()));
    // One that is open already does it.
    let exe = std::env::current_exe()?;
    let brings = scribe::brings(&exe, &dir);
    if asked.as_ref().map_or_else(|| remote::open(&dir, &given), |id| remote::ask(&dir, id)) {
        // The one that is open finds it there.
        if brings {
            scribe::unpack(&exe, &dir)?;
        }
        return Ok(());
    }
    if asked.is_some() {
        given.clear();
    }
    let fell = crate::report::start(&dir);
    let page = dir.with_file_name("Rusty Player");
    if let Err(e) = crate::inherit::all(&page, &dir) {
        eprintln!("Cannot bring everything over {e}");
    }
    // What is typed, from Windows itself: the events of the window do not always say which letter it was.
    let typed: Rc<RefCell<Typed>> = Rc::default();
    let hears = typed.clone();
    // Where a button is pressed, too: a pointer that left and came back to the same place is not told of otherwise.
    let pressed: Rc<Cell<(i16, i16)>> = Rc::default();
    let feels = pressed.clone();
    let events = EventLoopBuilder::<Action>::with_user_event()
        .with_msg_hook(move |m| {
            let m = unsafe { &*(m as *const MSG) };
            if m.message == WM_CHAR && !quest::is(m.hwnd) {
                hears.borrow_mut().push((m.wParam.0 as u16, (m.lParam.0 >> 16) as u8));
            } else if (WM_LBUTTONDOWN..=WM_RBUTTONUP).contains(&m.message) {
                feels.set((m.lParam.0 as i16, (m.lParam.0 >> 16) as i16));
            }
            false
        })
        .build();
    let proxy = events.create_proxy();
    pin::enter_first();
    let logo = tao::window::Icon::from_resource(1, None).ok();
    let window = WindowBuilder::new()
        .with_decorations(false)
        .with_transparent(true)
        .with_undecorated_shadow(false)
        .with_no_redirection_bitmap(true)
        .with_taskbar_icon(logo.clone())
        .with_window_icon(logo)
        .with_title("Rusty Music")
        .with_inner_size(LogicalSize::new(960., 560.))
        .with_min_inner_size(LogicalSize::new(440., 460.))
        // One that stays behind others is there at once, or it would come before them.
        .with_visible((small || behind) && !away)
        .with_focused(!small && !behind)
        .build(&events)?;
    let glass = Glass::new(window.hwnd())?;
    let gfx = Gfx::new(glass.above.Compositor()?)?;
    let mut layers = vec![];
    for _ in 0..PARTS {
        layers.push(gfx.layer()?);
    }
    let layers: [Layer; PARTS] = layers.try_into().map_err(|_| "no layers")?;
    let (record, left, bars, toast, tip) = (gfx.layer()?, gfx.layer()?, gfx.layer()?, gfx.layer()?, gfx.layer()?);
    let all: &ContainerVisual = &glass.above;
    let (deck, side, stage) = (gfx.compositor.CreateContainerVisual()?, gfx.compositor.CreateContainerVisual()?, gfx.compositor.CreateContainerVisual()?);
    for l in [&layers[SONG], &layers[SCOPE], &layers[WAVE], &layers[WORDS], &record, &left, &layers[NAME]] {
        deck.Children()?.InsertAtTop(&l.visual)?;
    }
    deck.Children()?.InsertAtTop(&stage)?;
    deck.Children()?.InsertAtTop(&layers[STRIP].visual)?;
    for l in [&layers[LIST], &layers[ROWS], &bars, &layers[NEXT]] {
        side.Children()?.InsertAtTop(&l.visual)?;
    }
    all.Children()?.InsertAtTop(&layers[BACK].visual)?;
    all.Children()?.InsertAtTop(&layers[HEAD].visual)?;
    for part in [&deck, &side] {
        part.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        all.Children()?.InsertAtTop(part)?;
    }
    all.Children()?.InsertAtTop(&toast.visual)?;
    all.Children()?.InsertAtTop(&tip.visual)?;
    all.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
    let chant = chant::Chant::new(&gfx, &deck, &layers[SCOPE].visual).map_err(|e| eprintln!("The words do not move {e}")).ok();
    let wave = wave::Wave::new(&gfx, &layers[WAVE].visual, &bars.visual, &layers[STRIP].visual).map_err(|e| eprintln!("Nothing moves with the sound {e}")).ok();
    let covers: Covers = Arc::new((dir.join("covers"), Default::default()));
    let (teller, theirs) = (proxy.clone(), covers.clone());
    let finder = online::worker(covers.0.clone(), move |song| drop(teller.send_event(Action::Cover(song))));
    let (painter, wanted) = channel::<(PathBuf, u32)>();
    let teller = proxy.clone();
    let glances = online::Glances::new(covers.0.clone(), move |song| drop(teller.send_event(Action::Cover(song))));
    let teller = proxy.clone();
    let prefs = Prefs::load(dir.join("settings.json"));
    let may_find = Arc::new(AtomicBool::new(prefs.on("online", true)));
    let (may, asks) = (may_find.clone(), finder.clone());
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for (path, side) in wanted {
            // The song that is on: look for its cover, if it has none.
            if side == 0 {
                if may.load(Relaxed) && crate::cover::own(&path).is_none() && !online::has(&theirs.0, &path) {
                    let _ = asks.send(online::Ask::Now(path));
                }
                continue;
            }
            if may.load(Relaxed) {
                glances.ask(&theirs.0, &path);
            }
            let made = if path.as_os_str().is_empty() { decode(include_bytes!("../assets/toolbar.png"), side) } else { decode(&art(&theirs, path.clone()).bytes, side) };
            match made {
                Ok(p) => drop(teller.send_event(Action::Picture(path, side, p))),
                Err(e) => {
                    eprintln!("A cover cannot be shown {e}");
                    let _ = teller.send_event(Action::Picture(path, side, vec![]));
                }
            }
        }
    });
    let teller = proxy.clone();
    let sound = Sound::new(move |h| drop(teller.send_event(Action::Sound(h))));
    // The first time, the songs of the player with a page; that one keeps its own.
    let queue = Some(dir.join("queue.json")).filter(|q| q.exists()).unwrap_or_else(|| dir.with_file_name("Rusty Player").join("queue.json"));
    let files: Vec<PathBuf> = fs::read(queue).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    // It may have come over from the other player a moment ago.
    if scribe::brings(&exe, &dir) {
        let (tell, dir) = (proxy.clone(), dir.clone());
        thread::spawn(move || match scribe::unpack(&exe, &dir) {
            Ok(()) => drop(tell.send_event(Action::Writes)),
            Err(e) => eprintln!("Cannot unpack Whisper {e}"),
        });
    }
    let session = Session::attach(window.hwnd(), proxy.clone()).map_err(|e| eprintln!("Windows media controls unavailable {e}")).ok();
    let volume = prefs.number("volume", 0.75) as f32;
    let mut p = Player {
        window,
        glass,
        gfx,
        layers,
        record,
        left,
        bars,
        toast,
        deck,
        stage,
        film: None,
        inside: None,
        on_vinyl: prefs.on("onVinyl", false),
        no_vinyl: false,
        full: false,
        controls: true,
        moved: Instant::now(),
        film_at: None,
        side,
        shows: (true, true, true),
        open: 1.0,
        asked: Default::default(),
        stale: Default::default(),
        came: None,
        ground: None,
        label: None,
        glides: RefCell::default(),
        rows: RefCell::default(),
        rows_at: Instant::now(),
        round: Cell::new(0),
        part: Cell::new(0),
        parts: Cell::new(0),
        alive: Cell::new(0),
        live: false,
        shade: None,
        beat: Cell::new(None),
        wave,
        even: (0.0, Instant::now(), 0),
        clocked: -1,
        pulse: pulse::Pulse::new(proxy.clone()),
        rest: Default::default(),
        rate: pulse::rate(),
        ripe: false,
        measured: Instant::now(),
        sang: Instant::now(),
        highs: RefCell::default(),
        sung: None,
        chant,
        leaf_now: Cell::new(0.0),
        turning: None,
        files: vec![],
        queued: 0,
        lists: Lists::load(dir.join("lists.json")),
        shelf: Shelf::Queue,
        from: Shelf::Queue,
        frozen: vec![],
        lies: RefCell::default(),
        place: 0,
        afar: Default::default(),
        calls: Default::default(),
        chorus: Default::default(),
        tones: Default::default(),
        diary: None,
        fell,
        now: None,
        sound,
        playing: false,
        volume,
        muted: false,
        speed: 1.0,
        shuffled: false,
        repeat: 0,
        before: vec![],
        turn: 0,
        ready: false,
        expected: None,
        drawn: None,
        rests: None,
        keeper: Keeper::new(&dir, proxy.clone()),
        fetched: Default::default(),
        power: power::now(),
        blended: false,
        failures: 0,
        facts: facts::Facts::new(&dir, proxy.clone()),
        tint: None,
        square: false,
        near: false,
        dead: false,
        mended: false,
        begun: Instant::now(),
        palette: Palette::new(true, rgb(HUES[0]), 0.62),
        dark: true,
        queue_open: prefs.on("queue", true),
        singing: prefs.on("lyrics", true),
        spectrum: prefs.on("spectrum", false),
        prefs,
        spots: Default::default(),
        over: None,
        down: None,
        pointer: (-1.0, -1.0),
        scroll: 0.0,
        find: String::new(),
        typing: false,
        pictures: HashMap::new(),
        painter,
        envelope: [0.0; HISTORY],
        tick: -1,
        peaks: [0.0; 2],
        levels: [0.0; BANDS],
        sheet: Sheet::None,
        writes: scribe::ready(&dir),
        scribe: scribe::Scribe::default(),
        writing: false,
        leaf: 0.0,
        leafed: None,
        message: None,
        dirty: true,
        second: -1,
        session,
        covers,
        proxy,
        keys: ModifiersState::empty(),
        pressed: 0,
        cards: vec![],
        leaving: vec![],
        fresh: false,
        moving: Cell::new(false),
        tip,
        tunes: Default::default(),
        late: 0.0,
        tip_on: false,
        tip_at: None,
        sleep: None,
        sleep_kind: 0,
        dawn: dawn::Dawn::default(),
        mates: mates::Mates::default(),
        look: None,
        radio: radio::Radio::default(),
        singer: Default::default(),
        up_next: vec![],
        may_find,
        finder,
        overview: None,
        grooves: None,
        hills: vec![],
        desk: None,
        quest: None,
        quest_failed: false,
        desk_failed: false,
        look_at: Instant::now(),
        sight: true,
        plays: suggest::Plays::load(&dir.join("plays.json")),
        listened: Listened::default(),
        thought: None,
        ideas: vec![],
        ideas_came: false,
        hints: Default::default(),
        joins: false,
        tail: None,
        head: None,
        meets: None,
        home: Default::default(),
        mini: None,
        meant: vec![],
        discord: None,
        people: crate::people::People::load(dir.join("people.json")),
        news: News::new(),
        library: Library::new(),
        chrome: history::chrome().is_some(),
        tray: None,
        quit: false,
        dir,
    };
    p.line_up(files.into_iter().filter(|p| kind(p).is_some()).collect());
    p.clear_bar();
    p.shelf_again();
    p.phone_changed();
    p.calls_changed();
    p.dawn_changed();
    p.send_out();
    p.find_covers();
    p.sound.volume(volume);
    p.picture(Path::new(""), 64);
    p.theme();
    let first = given.is_empty() && asked.is_none();
    let greets = first && !away && !small && !behind;
    if given.is_empty() {
        // Where it was left, but silent.
        let place: Option<crate::Place> = fs::read(p.dir.join("place.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        if let Some((i, to)) = place.and_then(|l| Some((p.files.iter().position(|t| t.path == l.path)?, l.at))) {
            p.select(i, false, None);
            p.sound.seek(to);
        }
    } else {
        p.open_files(given);
    }
    if let Some(id) = asked {
        let _ = p.proxy.send_event(Action::Play(id));
    }
    let fit = |p: &Player| drop(p.glass.fit(p.window.inner_size(), p.window.scale_factor(), p.window.is_maximized() || p.full));
    fit(&p);
    p.draw();
    if away {
        p.hide();
    } else if small {
        p.window.set_minimized(true);
    } else if !behind {
        p.window.set_visible(true);
        p.window.set_focus();
    }
    p.welcome();
    p.learn_songs();
    p.discord_changed();
    if p.prefs.on("home", true) && greets && !p.files.is_empty() {
        p.go_home();
        p.draw_cards();
    }
    history::clear(&p.dir);
    if first && !away && p.chrome && p.prefs.all["chrome"].is_null() {
        p.library.offer = Some(Instant::now() + Duration::from_millis(1500));
    }
    if let Err(e) = remote::listen(&p.dir, p.proxy.clone()) {
        eprintln!("Others cannot open songs here {e}");
    }
    let mut frame = Instant::now();
    let mut running = false;
    crate::desk::watch(p.proxy.clone());
    let own = p.window.id();
    events.run(move |event, target, flow| {
        // The window of the record needs nothing but to be there.
        if matches!(&event, Event::WindowEvent { window_id, .. } if *window_id != own) {
            return;
        }
        if let Event::WindowEvent { event: WindowEvent::MouseInput { .. }, .. } = &event {
            let (s, (x, y)) = (p.scale(), pressed.get());
            p.pointer = (x as f32 / s, y as f32 / s);
        }
        if let Event::WindowEvent { event: WindowEvent::MouseInput { .. } | WindowEvent::CursorMoved { .. } | WindowEvent::KeyboardInput { .. } | WindowEvent::MouseWheel { .. }, .. } = &event {
            p.news.touch();
        }
        match event {
            Event::UserEvent(a) => match a {
                Action::Sound(h) => p.heard(h),
                Action::Add(files) => p.add(files),
                Action::Say(what) => p.say(&what),
                Action::Dawn => p.dawn_near(),
                Action::Room(n) => p.room_news(n),
                Action::Entered(room, code, new) => p.entered(room, code, new),
                Action::Same(name, id) => p.same_found(name, id),
                Action::Listed(all) => p.list_came(all),
                Action::Film => p.film_ready(),
                Action::Studied(path, all) => p.studied(path, *all),
                Action::Frame => {
                    p.pulse.came();
                    p.ripe = true;
                }
                Action::Look => {
                    // Windows puts the others in their places first.
                    p.look_at = p.look_at.min(Instant::now() + Duration::from_millis(60));
                }
                Action::Shades => {
                    if let Some(d) = &mut p.desk {
                        d.shades();
                    }
                }
                Action::Hand(what, by) => {
                    p.news.touch();
                    p.touch_desk(what, by);
                }
                Action::Quest(what) => {
                    p.news.touch();
                    p.feel_quest(what);
                }
                Action::Searching(folders, songs) => p.searching(folders, songs),
                Action::Searched(which, songs, time) => p.searched(&which, songs, time),
                Action::Recalled(people, who, what) => p.recalled(people, who, what),
                Action::Checked(i, music) => p.checked(i, music),
                Action::CheckedAll => p.checked_all(),
                Action::Tunes(turn, all) => p.tunes_came(turn, *all),
                Action::Guesses(turn, all) => p.guesses_came(turn, all),
                Action::TuneArt(turn, i, picture) => p.tune_art(turn, i, picture),
                Action::Heard(path, what) => p.known(path, what),
                Action::Joined(done) => p.joined(done),
                Action::Mixed(turn, songs) => p.mix_came(turn, songs),
                Action::Beat(path, beat) => p.head = Some((path, beat)),
                Action::Meaning(turn, all) => p.meaning_came(turn, all),
                Action::Mini(what) => p.touch_mini(what),
                Action::Met(name, found) => p.met(&name, found.as_deref()),
                Action::Face(url, picture) => p.face_came(url, picture),
                Action::Hints(path, all) => p.hints_came(path, all),
                Action::Singer(turn, found) => p.singer_came(turn, found.map(|f| *f)),
                Action::SingerArt(turn, i, picture) => p.singer_art(turn, i, picture),
                Action::Linked(Some(song)) => p.open_files(vec![song]),
                Action::Linked(None) => p.say("Nothing was found"),
                Action::News(what) => p.news_came(what),
                Action::Fetched(done) => p.news_fetched(done),
                Action::Pin(tries) => p.try_pin(tries),
                Action::Pinned(is) => p.say(if is { "Rusty Music stays in the taskbar" } else { "Not pinned" }),
                Action::Tray(what) => p.beside_clock(what),
                Action::Open(files) => {
                    p.show();
                    p.open_files(files);
                }
                Action::Play(id) => {
                    if let Some(i) = p.files.iter().position(|t| remote::is(&t.path, &id)) {
                        p.select(i, true, None);
                    }
                }
                Action::Picture(path, side, bytes) => {
                    let on = p.track().is_some_and(|t| t.path == path);
                    let key = (path, side);
                    let stale = p.stale.remove(&key);
                    // Asked for again already, so the right one comes after it.
                    if !(stale && p.pictures.contains_key(&key)) {
                        p.asked.remove(&key);
                    }
                    if !stale {
                        p.pictures.insert(key, (!bytes.is_empty()).then(|| Bitmap::new(side, side, bytes)));
                    }
                    if on && side == 256 {
                        p.draw_record();
                        p.take_hue();
                    }
                    if on && p.karaoke() {
                        p.again(1 << BACK);
                    }
                    p.fresh = true;
                    p.again(1 << HEAD | 1 << SCOPE | 1 << ROWS | 1 << NEXT);
                }
                Action::Fresh(new) => {
                    p.facts.learn(new);
                    p.again(1 << NAME | 1 << ROWS);
                }
                Action::Phone(what) => p.obey(what),
                Action::Call(what) => p.spoken_to(what),
                Action::Radio(turn, all) => p.radio_came(turn, all),
                Action::Meant(name, song) => p.song_came(&name, song.map(|s| *s)),
                Action::Cover(path) => {
                    p.afar.arts += 1;
                    *p.covers.1.lock().unwrap() = None;
                    p.pictures.retain(|k, _| k.0 != path);
                    let old: Vec<_> = p.asked.iter().filter(|k| k.0 == path).cloned().collect();
                    p.stale.extend(old);
                    if let Some(d) = &mut p.desk {
                        d.view.forget(&path);
                    }
                    if p.track().is_some_and(|t| t.path == path) {
                        p.draw_record();
                        p.publish();
                        let new = art(&p.covers, path);
                        if let Some(Err(e)) = p.session.as_mut().map(|s| s.recover(s.id, new)) {
                            eprintln!("Cover unavailable {e}");
                        }
                        p.dirty = true;
                    }
                    p.again(1 << ROWS | 1 << NEXT);
                    p.fresh |= !p.cards.is_empty();
                }
                Action::Words(path, Some(text)) if p.track().is_some_and(|t| t.path == path) => {
                    p.late = 0.0 - lyrics::sooner(&text);
                    p.sheet = match verses(&text) {
                        Ok(v) => Sheet::Timed(v.into()),
                        Err(plain) => Sheet::Plain(plain),
                    };
                    p.find_meaning();
                    p.dirty = true;
                }
                Action::Words(path, None) if p.track().is_some_and(|t| t.path == path) => p.write_words(),
                Action::Kept(path, gone) => {
                    match &gone {
                        None => {
                            p.keeper.came(&path);
                            if p.fetched.remove(&path) {
                                let name = p.files.iter().find(|t| t.path == path).map_or_else(String::new, |t| format!(" · {}", t.title));
                                p.say(&format!("Downloaded{name}"));
                            }
                        }
                        Some(e) => {
                            eprintln!("Cannot keep a song {e}");
                            let asked = p.fetched.remove(&path);
                            if asked {
                                p.say("This song could not be downloaded. Please try again");
                            }
                        }
                    }
                    p.one_kept(&path, gone.is_some());
                    (p.dirty, p.fresh) = (true, true);
                }
                Action::Keeping => {
                    p.again(1 << ROWS);
                    p.fresh |= !p.cards.is_empty();
                }
                Action::Writes => {
                    (p.writes, p.fresh) = (true, true);
                    if p.ready {
                        p.write_words();
                    }
                }
                // Again and again, with more lines every time.
                Action::Written(path, text) if p.writing && p.track().is_some_and(|t| t.path == path) => {
                    if let Ok(v) = verses(&text) {
                        (p.late, p.sheet, p.dirty) = (0.0, Sheet::Timed(v.into()), true);
                    }
                }
                Action::Transport(what) => match what.as_str() {
                    "play" => p.play(true),
                    "pause" | "stop" => p.play(false),
                    "next" => p.next(1, false, None),
                    "prev" => p.next(-1, false, None),
                    _ => {
                        if let Some(to) = what.strip_prefix("seek:").and_then(|s| s.parse().ok()) {
                            p.seek(to);
                        }
                    }
                },
                _ => (),
            },
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => p.shut(),
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    fit(&p);
                    p.dirty = true;
                    p.forget(|k| matches!(k, Go::Card(..)));
                    p.draw_record();
                    p.draw();
                    p.draw_cards();
                }
                WindowEvent::ThemeChanged(_) => p.theme(),
                WindowEvent::DroppedFile(f) => p.add(vec![f]),
                WindowEvent::ModifiersChanged(m) => p.keys = m,
                WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                    // What was typed before it comes first.
                    p.chars(&typed);
                    p.key(&event.logical_key, event.physical_key);
                    p.hide_tip();
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let s = p.scale();
                    let now = (position.x as f32 / s, position.y as f32 / s);
                    if now != p.pointer {
                        p.pointer = now;
                        p.stirred();
                    }
                    p.hover();
                }
                WindowEvent::CursorLeft { .. } if p.down.is_none() && !quest::quiet() => {
                    p.pointer = (-1.0, -1.0);
                    p.come_near();
                    let over = p.over.take();
                    p.touch(over);
                    p.fresh |= !p.cards.is_empty();
                    p.hide_tip();
                }
                WindowEvent::MouseWheel { delta, .. } => p.wheel(match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * ROW,
                    MouseScrollDelta::PixelDelta(d) => d.y as f32,
                    _ => 0.0,
                }),
                WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                    p.hide_tip();
                    if p.beside() {
                        p.dismiss();
                    } else if let Some(e) = p.edge() {
                        let _ = p.window.drag_resize_window(e);
                    } else {
                        p.down = p.spot().map(|s| s.1);
                        p.typing = p.down == Some(Spot::Search);
                        if p.down == Some(Spot::Move) {
                            p.down = None;
                            let _ = p.window.drag_window();
                        } else if p.down.is_some() {
                            p.hover();
                        }
                    }
                    p.touch(p.down);
                    p.again(1 << LIST);
                }
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                    let down = p.down.take();
                    if down == Some(Spot::Volume) {
                        p.prefs.set("volume", p.volume);
                    }
                    if let Some(Spot::Do(Do::Band(_))) = down {
                        p.drop_band();
                    }
                    if let Some(d) = down.filter(|_| down == p.spot().map(|s| s.1)) {
                        p.act(d);
                        // Even a quick click is seen.
                        if p.live {
                            p.snap(Go::Press(d), 1.0);
                        }
                    }
                    p.touch(down);
                }
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => p.context(),
                _ => (),
            },
            Event::LoopDestroyed => {
                p.keep_place();
                p.note_time();
                p.stop_writing();
                p.tray = None;
            }
            Event::MainEventsCleared => {
                p.wake();
                if running {
                    // In step with the screen.
                    let _ = unsafe { DwmFlush() };
                }
                p.chars(&typed);
                p.run_news();
                p.tell_fall();
                p.tell_phone();
                if p.library.offer.is_some_and(|t| t <= Instant::now()) {
                    p.offer_chrome();
                }
                if p.message.is_some_and(|m| m <= Instant::now()) {
                    p.message = None;
                    if let Ok(v) = p.toast.visual.cast::<Visual>() {
                        p.fade(&v, None, 0.0, 220);
                    }
                }
                if p.looks().is_some_and(|_| p.look_at <= Instant::now()) || p.desk.is_some() && !p.wants_desk() || p.quest.is_some() && !p.wants_quest() {
                    p.look(target);
                    p.look_at = Instant::now() + p.looks().unwrap_or(crate::LOOK);
                }
                let ripe = std::mem::take(&mut p.ripe);
                let live = p.playing && (p.sight && !p.window.is_minimized() || p.desk_seen());
                if live && ripe || p.playing && frame <= Instant::now() {
                    // If nobody sees it, or the screen is off, songs still follow each other.
                    frame = Instant::now() + Duration::from_millis(250);
                    p.step();
                }
                if ripe && !live && p.chant_moves() && p.lyrics_on() && !p.covered() {
                    let time = p.even_time();
                    p.sing(time);
                }
                p.feed_desk(ripe);
                p.run_film();
                p.run_rest();
                {
                    p.run_vinyl(ripe);
                }
                p.ask_tunes();
                p.run_dawn();
                p.run_mates();
                p.run_people();
                p.run_mini();
                p.run_discord();
                if p.rests.as_ref().is_some_and(|r| r.1 <= Instant::now()) {
                    p.rested();
                }
                if p.tip_at.is_some_and(|t| t <= Instant::now()) {
                    p.show_tip();
                }
                p.sweep();
                let ghosts = p.gfx.sweep();
                if p.restless() {
                    p.draw();
                }
                if p.fresh || p.moving.get() || p.alive.get() & 1 << CARDS != 0 {
                    p.draw_cards();
                    p.draw_quest();
                }
                p.run_quest();
                if p.quit {
                    *flow = ControlFlow::Exit;
                } else {
                    running = p.restless();
                    let turns = p.turns(live);
                    p.pulse.want(turns);
                    let soon = running.then(Instant::now);
                    let look = p.looks().map(|_| p.look_at);
                    let next = [
                        p.playing.then_some(frame),
                        p.message,
                        p.tip_at,
                        p.rests.as_ref().map(|r| r.1),
                        p.fetches_from(),
                        p.tunes.due,
                        p.tunes.hint,
                        soon,
                        look,
                        p.news_due(),
                        p.quest_due(),
                        p.rest_due(),
                        p.library.offer,
                        p.dawn_due(),
                        p.mates_due(),
                        p.people_due(),
                        ghosts,
                        p.desk.as_ref().and_then(|d| d.view.due()),
                        p.inside.as_ref().and_then(|i| i.due()),
                    ]
                    .into_iter()
                    .flatten()
                    .chain(p.leaving.iter().map(|l| l.1))
                    .min();
                    *flow = next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
                }
            }
            _ => (),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_row_is_found_in_any_window() {
        assert_eq!(turned_to(0.0, 1152.0, 480.0), 720.0);
        assert_eq!(turned_to(2000.0, 1152.0, 480.0), 1152.0);
        assert_eq!(turned_to(900.0, 1152.0, 480.0), 900.0);
        // Minimized, or too low for a single row.
        assert_eq!((turned_to(0.0, 1152.0, 0.0), turned_to(0.0, 0.0, 0.0), turned_to(5000.0, 1152.0, 20.0)), (1152.0, 0.0, 1152.0));
    }
    #[test]
    fn a_long_break_is_waited_for() {
        let word = |from: f64, to: f64| Verse { at: from, words: vec![("a".into(), from, to)] };
        let all = breaks(vec![word(5.0, 6.0), word(8.0, 9.0), word(20.0, 21.0)]);
        let empty: Vec<f64> = all.iter().filter(|v| v.words.is_empty()).map(|v| v.at).collect();
        assert_eq!(empty, [0.0, 9.5]);
        assert_eq!(pause_of(&all, 0), Some((0.0, 5.0)));
        assert!(pause_of(&all, 1).is_none() && breaks(vec![word(1.0, 2.0)]).len() == 1);
    }
    #[test]
    fn words_have_times() {
        let v = verses("[ar:x]\n[00:10.00]one three\n[00:05.50][00:20]again\n").unwrap();
        // The first is the wait for it.
        assert_eq!(v.iter().map(|v| v.at).collect::<Vec<_>>(), [0.0, 5.5, 10.0, 20.0]);
        let w = &v[2].words;
        assert!(w[0].0 == "one" && w[0].1 == 10.0 && w[0].2 == w[1].1 && w[1].2 < 20.0);
        let told = verses("[00:01.00]<00:01.00>a <00:02.00>b\n[00:03]c").unwrap();
        assert_eq!(told[0].words, [("a".into(), 1.0, 2.0), ("b".into(), 2.0, 3.0)]);
        assert_eq!(verses("a\n b"), Err(vec!["a".into(), "b".into()]));
    }
    #[test]
    fn settings_of_the_page_are_taken_over() {
        let bar = r#"{"order":["folder","openTop","color","theme","motion","queue","help"],"hidden":["help"],"size":"Large","now":false}"#;
        let old = json!({"blend": "false", "singing": "true", "lyrics": "false", "display": "spectrum", "hue": "2", "volume": "0.4", "mode": "light", "glass": "clear", "chrome": "no", "toolbar": bar, "crate": "[\"b\",\"gone\"]", "scribe": "true"});
        let new = taken_over(&old, &["C:/a.mp3".into(), "C:/b.mp3".into()]);
        assert_eq!(
            new,
            json!({"blend": false, "lyrics": true, "words": false, "spectrum": true, "hue": 2, "volume": 0.4, "mode": "light", "glass": "clear", "chrome": false,
                "tools": ["folder", "openTop", "color", "theme", "motion", "queue", "help"], "hidden": ["help"], "pill": false, "size": 2, "scribe": true, "crate": ["C:/b.mp3"]})
        );
        assert_eq!(taken_over(&Value::Null, &[]), json!({}));
    }
    #[test]
    fn a_tone_is_in_its_band() {
        let of = |hertz: f32| {
            let s: Vec<[f32; 2]> = (0..2048).map(|i| [(i as f32 * hertz * std::f32::consts::TAU / 48000.0).sin() * 0.5; 2]).collect();
            let b = bands(&s);
            (0..BANDS).max_by(|x, y| b[*x].total_cmp(&b[*y])).unwrap()
        };
        assert!(of(200.0) < of(1000.0) && of(1000.0) < of(8000.0));
        assert!(bands(&[[0.0; 2]; 2048]).iter().all(|b| *b == 0.0));
    }
}
