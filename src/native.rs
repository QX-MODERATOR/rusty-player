//! The player without a page: its window is drawn by `draw`, its songs are played by `sound`.
mod cards;
mod disc;
mod library;
mod news;

use crate::{
    art,
    color::{rgb, Color, Palette},
    cover::Art,
    draw::{decode, rect, Align, Bitmap, Gfx, Layer, Painter, Rect, TextStyle, MONO},
    glass::Glass,
    history, kind, lyrics, online, pin, remote, scan_folder,
    session::Session,
    song,
    sound::{self, Heard, Sound},
    suggest, tube, update, web, Action, Covers, HUES, TYPES,
};
use cards::{Card, Do, What, TOOLS};
use disc::{Disc, Listened};
use library::{Get, Library};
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
    window::{CursorIcon, ResizeDirection, Theme, Window, WindowBuilder},
};
use windows::{
    core::{h, Interface, Result as Win},
    Foundation::TimeSpan,
    Win32::{
        System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
        UI::WindowsAndMessaging::{MSG, WM_CHAR, WM_LBUTTONDOWN, WM_RBUTTONUP},
    },
    UI::Composition::{AnimationController, AnimationIterationBehavior, CompositionObject, ContainerVisual},
};
use windows_numerics::{Vector2, Vector3};

const PICTURE: Duration = Duration::from_millis(33);
/// The waveform remembers five seconds, 48 values each.
const HISTORY: usize = 240;
const BANDS: usize = 64;
const BLEND: f64 = 5.0;
const ROW: f32 = 48.0;
/// How high the songs that could come next are.
const IDEAS: f32 = 132.0;
const APPEAR: Duration = Duration::from_millis(260);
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
    Remove(usize),
    List,
    Search,
    Clear,
    Lyrics,
    Live,
    Spectrum,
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
    Settings,
    Help,
    /// On a card.
    Do(Do),
}
impl Spot {
    /// What it does, for those who wait with the pointer on it.
    fn button(self) -> bool {
        !matches!(self, Spot::Move | Spot::List | Spot::Search | Spot::Row(_) | Spot::Do(Do::Field(_)))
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
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ends: Vec<f64> = (0..lines.len()).map(|i| lines.get(i + 1).map_or(lines[i].0 + 6.0, |l| l.0)).collect();
    Ok(lines.iter().zip(ends).map(|((at, row), next)| Verse { at: *at, words: timed(row, *at, next) }).collect())
}
/// When each word begins and ends. Some lyrics say so; for the others the time of the line is shared out.
fn timed(row: &str, at: f64, next: f64) -> Vec<(String, f64, f64)> {
    let told: Vec<(f64, String)> = row.split('<').filter_map(|p| p.split_once('>')).filter_map(|(t, w)| Some((stamp(t)?, w.trim().to_owned()))).collect();
    if told.iter().any(|t| !t.1.is_empty()) {
        let ends = told.iter().skip(1).map(|t| t.0).chain([next]);
        return told.iter().zip(ends).filter(|(t, _)| !t.1.is_empty()).map(|(t, e)| (t.1.clone(), t.0, e)).collect();
    }
    let words: Vec<&str> = row.split_whitespace().collect();
    let size = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).count() as f64 + 1.5;
    let all: f64 = words.iter().map(|w| size(w)).sum();
    // Nobody sings through the whole of a long pause.
    let time = ((next - at) * 0.92).min(0.5 + all * 0.13);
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
    for i in 0..N {
        let j = i.reverse_bits() >> (usize::BITS - N.trailing_zeros());
        if i < j {
            re.swap(i, j);
        }
    }
    let mut half = 1;
    while half < N {
        for k in 0..half {
            let (s, c) = (-std::f32::consts::PI * k as f32 / half as f32).sin_cos();
            for a in (k..N).step_by(half * 2) {
                let b = a + half;
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        half *= 2;
    }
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
impl Prefs {
    fn load(file: PathBuf) -> Prefs {
        let all = fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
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

struct Player {
    window: Window,
    glass: Glass,
    gfx: Rc<Gfx>,
    /// All that stands still, the moving picture of the sound, the record, the words, and a short message.
    base: Layer,
    wave: Layer,
    record: Layer,
    words: Layer,
    toast: Layer,
    turning: Option<AnimationController>,
    dir: PathBuf,
    files: Vec<Track>,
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
    expected: Option<PathBuf>,
    blended: bool,
    failures: u32,
    prefs: Prefs,
    palette: Palette,
    dark: bool,
    queue_open: bool,
    spots: Vec<(Rect, Spot)>,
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
    cards: Vec<Card>,
    leaving: Vec<(Layer, Instant)>,
    /// The cards have to be drawn again, and how far their switches have come.
    fresh: bool,
    moving: Cell<bool>,
    knobs: RefCell<HashMap<&'static str, f32>>,
    tip: Layer,
    tip_at: Option<Instant>,
    sleep: Option<Instant>,
    sleep_kind: usize,
    up_next: Vec<PathBuf>,
    may_find: Arc<AtomicBool>,
    finder: Sender<online::Ask>,
    /// The whole song, for the picture while it does not play.
    overview: Option<Vec<f32>>,
    grooves: Option<Rc<Vec<f32>>>,
    /// The record on the desktop, when to look at the other windows again, and whether this one can be seen.
    desk: Option<crate::desk::Desk<Disc>>,
    desk_failed: bool,
    look_at: Instant,
    sight: bool,
    plays: suggest::Plays,
    listened: Listened,
    /// For which song and queue it was thought about what could come next.
    thought: Option<(Option<PathBuf>, usize)>,
    /// What it came to, with the reasons, and since when they are shown.
    ideas: Vec<(PathBuf, String)>,
    ideas_at: Instant,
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
        let high = self.unit() + 11.0;
        let head = rect(PAD, PAD, w - 2.0 * PAD, high);
        let main = rect(PAD, PAD + high + GAP, w - 2.0 * PAD, h - 2.0 * PAD - high - GAP);
        // A small window shows one of them.
        let narrow = w < 800.0;
        let side = if narrow { main.w } else { (main.w * 0.34).clamp(300.0, 400.0) };
        let list = (self.queue_open && !(narrow && self.files.is_empty())).then(|| rect(main.right() - side, main.y, side, main.h));
        let song = if self.queue_open && !narrow { rect(main.x, main.y, main.w - side - GAP, main.h) } else { main };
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
    fn shown(&self) -> Vec<usize> {
        let find = self.find.to_lowercase();
        (0..self.files.len()).filter(|i| find.is_empty() || self.files[*i].title.to_lowercase().contains(&find) || self.files[*i].artist.to_lowercase().contains(&find)).collect()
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
        let _ = self.painter.send(key);
        None
    }
    fn lyrics_on(&self) -> bool {
        self.singing && !matches!(self.sheet, Sheet::None)
    }

    // What the music does.
    fn save(&self) {
        let all: Vec<&PathBuf> = self.files.iter().map(|t| &t.path).collect();
        let half = self.dir.join("queue.part");
        let done = serde_json::to_vec(&all).map_err(std::io::Error::other).and_then(|b| fs::write(&half, b)).and_then(|()| fs::rename(&half, self.dir.join("queue.json")));
        if let Err(e) = done {
            eprintln!("Cannot keep the queue {e}");
        }
    }
    fn keep_place(&self) {
        if let Some(t) = self.track() {
            let _ = fs::write(self.dir.join("place.json"), json!({"path": t.path, "at": self.sound.at().0}).to_string());
        }
    }
    fn select(&mut self, i: usize, play: bool, blend: Option<f32>) {
        let Some(t) = self.files.get(i) else { return };
        let path = t.path.clone();
        self.now = Some(i);
        self.turn += 1;
        (self.ready, self.blended) = (false, false);
        (self.sheet, self.leaf, self.leafed) = (Sheet::None, 0.0, None);
        self.envelope = [0.0; HISTORY];
        self.levels = [0.0; BANDS];
        (self.tick, self.peaks) = (-1, [0.0; 2]);
        (self.overview, self.grooves, self.listened) = (None, None, Listened::default());
        self.up_next.retain(|p| *p != path);
        self.sound.load(self.turn, opened(&self.dir, &path), self.loud_of(&path), blend);
        self.play(play);
        let _ = self.painter.send((path.clone(), 0));
        if let Some(at) = self.shown().iter().position(|n| *n == i) {
            self.reveal(at);
        }
        self.draw_record();
        self.dirty = true;
    }
    /// Where the songs are in the queue.
    fn list_in(&self, a: Rect) -> Rect {
        let ideas = if self.has_ideas() { IDEAS } else { 0.0 };
        rect(a.x + 10.0, a.y + 94.0, a.w - 20.0, (a.h - 94.0 - 42.0 - ideas).max(0.0))
    }
    /// A low window keeps its room for the queue.
    fn has_ideas(&self) -> bool {
        !self.ideas.is_empty() && self.size().1 >= 510.0
    }
    fn reveal(&mut self, at: usize) {
        let Some(l) = self.places().list else { return };
        let (high, top) = (self.list_in(l).h, at as f32 * ROW);
        self.scroll = self.scroll.clamp((top + ROW - high).max(0.0), top);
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
        self.playing = on && self.now.is_some();
        self.sound.play(self.playing);
        self.turn_record();
        self.dirty = true;
        if !self.playing {
            self.keep_place();
        }
        self.publish();
    }
    fn next(&mut self, by: i64, ended: bool, blend: Option<f32>) {
        let (Some(now), n) = (self.now, self.files.len()) else { return };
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
                    Some(b) if b < n => b,
                    _ => return self.sound.seek(0.0),
                }
            } else {
                // Those not heard yet, then all of them again.
                let mut left: Vec<usize> = (0..n).filter(|i| *i != now && !self.before.contains(i)).collect();
                if left.is_empty() {
                    if ended && self.repeat == 0 {
                        return self.play(false);
                    }
                    self.before.clear();
                    left = (0..n).filter(|i| *i != now).collect();
                }
                self.before.push(now);
                let dice = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as usize / 100);
                left[dice % left.len()]
            }
        } else {
            if ended && self.repeat == 0 && now + 1 == n {
                return self.play(false);
            }
            (now as i64 + by).rem_euclid(n as i64) as usize
        };
        self.select(to, true, blend);
    }
    fn seek(&mut self, to: f64) {
        self.sound.seek(to);
        self.tick = -1;
        self.leafed = None;
        self.second = -1;
        self.publish();
    }
    fn add(&mut self, paths: Vec<PathBuf>) {
        let first = self.files.len();
        let known: std::collections::HashSet<PathBuf> = self.files.iter().map(|t| t.path.clone()).collect();
        let new: Vec<PathBuf> = paths.into_iter().flat_map(|p| if p.is_dir() { scan_folder(p) } else { vec![p] }).filter(|p| kind(p).is_some() && !known.contains(p)).collect();
        let n = new.len();
        self.files.extend(new.into_iter().map(Track::new));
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
    fn remove(&mut self, i: usize) {
        if i >= self.files.len() {
            return;
        }
        self.files.remove(i);
        self.before.clear();
        match self.now {
            Some(n) if n == i => {
                self.now = None;
                self.sound.stop();
                if self.files.is_empty() {
                    self.play(false);
                } else {
                    self.select(i.min(self.files.len() - 1), self.playing, None);
                }
            }
            Some(n) if n > i => self.now = Some(n - 1),
            _ => (),
        }
        self.save();
        self.dirty = true;
    }
    fn set_volume(&mut self, v: f32) {
        (self.volume, self.muted) = (v.clamp(0.0, 1.0), false);
        self.sound.volume(self.volume);
        self.dirty = true;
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
        let _ = done.and_then(|()| self.toast.visual.SetOffset(at((w - wide) / 2.0, 68.0, scale))).and_then(|()| self.toast.visual.SetIsVisible(true));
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
        self.palette = Palette::new(self.dark, rgb(HUES[self.prefs.number("hue", 0.0) as usize % HUES.len()]), 0.62);
        self.draw_record();
        self.dirty = true;
    }
    fn draw_record(&mut self) {
        let (scale, p, l) = (self.scale(), self.palette, self.places());
        let label = self.track().map(|t| t.path.clone()).and_then(|t| self.picture(&t, 256));
        let d = l.record.w;
        let _ = self.record.paint(d, d, scale, |g| {
            let (c, all) = (d / 2.0, rect(0.0, 0.0, d, d));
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
        let _ = v.SetOffset(at(l.record.x, l.record.y, scale));
        let _ = v.SetIsVisible(self.now.is_some() && !self.covered());
    }
    /// In a small window the queue lies over the song.
    fn covered(&self) -> bool {
        // An empty queue has less to offer than the ways to fill it.
        self.queue_open && !self.files.is_empty() && self.size().0 < 800.0
    }
    /// Windows turns the record; it costs this program nothing.
    fn turn_record(&mut self) {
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
    fn draw(&mut self) {
        self.dirty = false;
        let (scale, p, (w, h), l) = (self.scale(), self.palette, self.size(), self.places());
        let max = self.window.is_maximized();
        let mut spots: Vec<(Rect, Spot)> = vec![];
        let shown = self.shown();
        let covered = self.covered();
        // The pictures of the rows that can be seen.
        let mut thumbs = HashMap::new();
        if let Some(a) = l.list {
            let box_ = self.list_in(a);
            self.scroll = self.scroll.min((shown.len() as f32 * ROW - box_.h).max(0.0)).max(0.0);
            let first = (self.scroll / ROW) as usize;
            for i in shown.iter().skip(first).take((box_.h / ROW) as usize + 2) {
                let path = self.files[*i].path.clone();
                if let Some(b) = self.picture(&path, 72) {
                    thumbs.insert(*i, b);
                }
            }
        }
        let ideas: Vec<_> = if l.list.is_some() && self.has_ideas() { self.ideas.iter().map(|i| i.0.clone()).collect() } else { vec![] };
        let ideas: Vec<_> = ideas.iter().map(|p| self.picture(p, 72)).collect();
        let web = self.track().is_some_and(|t| web::of(&t.path).is_some());
        let stage = self.track().filter(|_| web).map(|t| t.path.clone()).and_then(|t| self.picture(&t, 480));
        let (time, length) = self.sound.at();
        let me = &*self;
        let hot = |s: Spot| me.over == Some(s);
        let done = self.base.paint(w, h, scale, |g| {
            let all = rect(0.0, 0.0, w, h);
            let round = if max { 0.0 } else { 28.0 };
            let glass = me.glass();
            g.fill(all, round, p.solid.alpha([if me.dark { 0.68 } else { 0.78 }, 0.45, 1.0][glass]));
            let light = |a: f32| [(0.0, p.accent.alpha(a)), (0.66, p.accent.alpha(0.0)), (1.0, p.accent.alpha(0.0))];
            if glass < 2 {
                g.glow(all, round, (w * 0.08, -h * 0.25), (w * 1.3, h * 1.77), &light(0.26));
                g.glow(all, round, (w * 0.95, h * 1.15), (w * 1.34, h * 1.63), &light(0.15));
            }
            if !max {
                g.stroke(all, round, 6.0, Color::WHITE.alpha(0.09));
                g.stroke(all, round, 5.0, rgb(0x050506));
                g.stroke(all, round, 1.5, rgb(0x8d8d96));
            }
            let pane = |g: &Painter, a: Rect| {
                g.fill(
                    a,
                    18.0,
                    if glass == 2 {
                        p.solid.mix(p.text, 0.05)
                    } else {
                        p.solid.alpha(if glass == 1 {
                            0.35
                        } else if me.dark {
                            0.45
                        } else {
                            0.38
                        })
                    },
                );
                g.fill_gradient(a, 18.0, &[(0.0, Color::WHITE.alpha(0.05)), (0.65, Color::WHITE.alpha(0.0))], false);
                g.stroke(a, 18.0, 1.0, p.line);
                g.fill_gradient(rect(a.x + 14.0, a.y, a.w - 28.0, 1.0), 0.0, &[(0.0, p.rim.alpha(0.0)), (0.1, p.rim), (0.9, p.rim), (1.0, p.rim.alpha(0.0))], true);
            };
            // The bar at the top.
            pane(g, l.head);
            spots.push((l.head, Spot::Move));
            let logo = l.head.x + 13.0;
            if let Some(b) = &me.logo().filter(|_| w > 500.0) {
                g.image(b, rect(logo, l.head.cy() - 16.0, 32.0, 32.0), 0.0, 1.0);
            }
            if w > 920.0 {
                g.text("Rusty Music", rect(logo + 40.0, l.head.y, 120.0, l.head.h), style(16.0, 600, p.text));
            }
            let mut right = l.head.right() - 5.0;
            let moves = !me.prefs.on("calm", false);
            let mut tools: Vec<(Spot, &str, bool)> = me
                .order()
                .into_iter()
                .filter(|i| !me.hidden(*i))
                .map(|i| (TOOLS[i].2, TOOLS[i].3, matches!(TOOLS[i].2, Spot::Still) && moves || matches!(TOOLS[i].2, Spot::Queue) && me.queue_open))
                .collect();
            tools.push((Spot::Settings, "edit", me.cards.iter().any(|c| c.is_settings())));
            // Smaller, rather than out of the window.
            let side = (me.unit() - 4.0).min((l.head.w - 34.0 - if w > 500.0 { 48.0 } else { 0.0 }) / (tools.len() + 3) as f32 - 3.0);
            let mut capsule = |g: &Painter, all: &[(Spot, &str, bool)]| {
                let wide = all.len() as f32 * (side + 3.0) + 3.0;
                let a = rect(right - wide, l.head.cy() - side / 2.0 - 3.0, wide, side + 6.0);
                right = a.x - 12.0;
                g.fill(a, a.h / 2.0, p.text.alpha(0.06));
                g.stroke(a, a.h / 2.0, 1.0, p.text.alpha(0.05));
                for (i, (spot, name, on)) in all.iter().enumerate() {
                    let b = rect(a.x + 3.0 + i as f32 * (side + 3.0), a.y + 3.0, side, side);
                    let hot = hot(*spot);
                    let back = match (on, hot, spot) {
                        (_, true, Spot::Close) => rgb(0xe5484d),
                        (true, _, _) => p.accent.alpha(if hot { 0.3 } else { 0.2 }),
                        _ => p.text.alpha(if hot { 0.13 } else { 0.0 }),
                    };
                    g.fill(b, side / 2.0, back);
                    if *spot == Spot::Hue {
                        g.circle(b.cx(), b.cy(), 11.0, p.accent.alpha(0.55));
                        g.circle(b.cx(), b.cy(), 9.8, p.solid);
                        g.circle(b.cx(), b.cy(), 8.0, p.accent);
                    } else {
                        let side = if matches!(spot, Spot::Minimize | Spot::Maximize | Spot::Close) { 15.0 } else { 17.0 };
                        g.icon(name, b.center(side, side), if *on { p.accent } else { p.text.alpha(if hot { 1.0 } else { 0.82 }) }, false);
                    }
                    spots.push((b, *spot));
                }
            };
            capsule(g, &[(Spot::Minimize, "minimize", false), (Spot::Maximize, if max { "restore" } else { "maximize" }, false), (Spot::Close, "remove", false)]);
            capsule(g, &tools);
            // The song that is on, once more.
            if let Some(t) = me.track().filter(|_| w > 700.0 && me.prefs.on("pill", true)) {
                let wide = (g.measure(&t.title, 13.0, 400) + 52.0).min(300.0).min(right - logo - 170.0);
                let a = rect((right - wide - 40.0).min(l.head.cx() - wide / 2.0), l.head.cy() - 16.0, wide, 32.0);
                if wide > 80.0 {
                    g.fill(a, 16.0, if hot(Spot::Play) { p.track } else { p.card });
                    g.icon(if me.playing { "pause" } else { "play" }, rect(a.x + 14.0, a.cy() - 8.0, 16.0, 16.0), p.accent, true);
                    g.text(&t.title, rect(a.x + 38.0, a.y, a.w - 52.0, a.h), style(13.0, 400, p.dim));
                    spots.push((a, Spot::Play));
                }
            }
            if !covered {
                pane(g, l.song);
                me.draw_song(g, &l, &mut spots, stage.as_deref(), (time, length), web);
            }
            if let Some(a) = l.list {
                pane(g, a);
                me.draw_list(g, a, &shown, &thumbs, &mut spots);
                me.draw_ideas(g, a, &ideas, &mut spots);
            }
        });
        if let Err(e) = done {
            eprintln!("Cannot draw {e}");
            if self.gfx.recover() {
                self.draw_record();
            }
            self.dirty = true;
        }
        // They are still coming.
        self.dirty |= !ideas.is_empty() && self.ideas_at.elapsed() < APPEAR;
        self.spots = spots;
        let there = self.now.is_some() && !covered;
        let _ = self.wave.visual.SetIsVisible(there && !web && !self.lyrics_on());
        let _ = self.wave.visual.SetOffset(at(l.scope.x, l.scope.y, scale));
        let _ = self.words.visual.SetIsVisible(there && self.lyrics_on());
        let _ = self.words.visual.SetOffset(at(l.scope.x, l.scope.y, scale));
        let _ = self.record.visual.SetIsVisible(there);
        self.move_pictures(false);
    }
    fn logo(&self) -> Option<Rc<Bitmap>> {
        self.pictures.get(&(PathBuf::new(), 64)).cloned().flatten()
    }
    fn draw_song(&self, g: &mut Painter, l: &Places, spots: &mut Vec<(Rect, Spot)>, stage: Option<&Bitmap>, (time, length): (f64, f64), web: bool) {
        let p = self.palette;
        let hot = |s: Spot| self.over == Some(s);
        let Some(t) = self.track() else {
            let mid = l.song;
            g.icon("music", rect(mid.cx() - 24.0, mid.cy() - 96.0, 48.0, 48.0), p.accent, false);
            g.text("Open your music", rect(mid.x, mid.cy() - 36.0, mid.w, 40.0), style(28.0, 600, p.text).middle());
            g.text("Drop audio here", rect(mid.x, mid.cy() + 4.0, mid.w, 24.0), style(14.0, 400, p.dim).middle());
            let mut all = vec![("Find my songs", Spot::Do(Do::Get(Get::Search))), ("Open files", Spot::Add), ("Select folder", Spot::Folder)];
            all.extend(self.chrome.then_some(("From Chrome", Spot::Do(Do::Get(Get::Chrome)))));
            // In one row, or in two.
            let row = if mid.w > all.len() as f32 * 140.0 + 24.0 { all.len() } else { 2 };
            for (i, (name, spot)) in all.into_iter().enumerate() {
                let b = rect(mid.cx() - row as f32 * 70.0 + 4.0 + (i % row) as f32 * 140.0, mid.cy() + 44.0 + (i / row) as f32 * 52.0, 132.0, 44.0);
                g.fill(
                    b,
                    12.0,
                    if i == 0 {
                        p.accent
                    } else if hot(spot) {
                        p.track
                    } else {
                        p.card
                    },
                );
                g.text(name, b, style(14.0, 600, if i == 0 { p.on_accent } else { p.text }).middle());
                spots.push((b, spot));
            }
            return;
        };
        let info = rect(l.record.right() + 16.0, l.record.y, l.song.right() - 16.0 - l.record.right() - 16.0, l.record.h);
        let line = rect(info.x, info.y + 2.0, info.w, 24.0);
        g.circle(line.x + 4.0, line.cy(), 4.0, if self.playing { p.accent } else { p.dim });
        let status = if !self.ready {
            "Loading"
        } else if self.playing {
            "Now playing"
        } else {
            "Paused"
        };
        g.text(status, rect(line.x + 16.0, line.y, 140.0, line.h), style(13.0, 400, p.dim));
        let mut end = line.right();
        if !matches!(self.sheet, Sheet::None) {
            let b = rect(end - 62.0, line.y, 62.0, 24.0);
            let on = self.singing;
            g.fill(
                b,
                12.0,
                if on {
                    p.accent
                } else if hot(Spot::Lyrics) {
                    p.track
                } else {
                    p.card
                },
            );
            g.text("Lyrics", b, style(12.0, 500, if on { p.on_accent } else { p.text }).middle());
            spots.push((b, Spot::Lyrics));
            end = b.x - 12.0;
        }
        g.text(&t.format(), rect(end - 90.0, line.y, 90.0, line.h), style(12.0, MONO, p.dim).right());
        let size = if l.record.h < 70.0 { 18.0 } else { (l.song.w * 0.048).clamp(21.0, 32.0) };
        g.text(&t.title, rect(info.x, line.bottom() + 3.0, info.w, size * 1.35), style(size, 600, p.text));
        g.text(&t.artist, rect(info.x, line.bottom() + 5.0 + size * 1.35, info.w, 20.0), style(14.0, 400, p.dim));
        // The waveform, the cover or the words; the moving parts have layers of their own.
        let a = l.scope;
        if a.h > 30.0 && !self.lyrics_on() {
            g.fill(a, 14.0, p.solid.alpha(if self.dark { 0.48 } else { 0.31 }));
            if web {
                g.clip(a.inset(1.0, 1.0));
                if let Some(b) = stage {
                    // Its own light around it.
                    g.image(b, a, 14.0, 0.16);
                    let side = (a.h * 0.78).min(240.0);
                    let c = a.center(side, side);
                    for i in 0..10 {
                        let out = 14.0 - i as f32 * 1.4;
                        g.fill(c.inset(-out, -out).offset(0.0, 6.0), 14.0 + out, Color::BLACK.alpha(0.035));
                    }
                    g.image(b, c, 14.0, 1.0);
                }
                g.unclip();
            } else {
                for (i, (name, spot, on)) in [("Waveform", Spot::Live, !self.spectrum), ("Spectrum", Spot::Spectrum, self.spectrum)].into_iter().enumerate() {
                    let b = rect(a.x + 14.0 + i as f32 * 82.0, a.y + 10.0, 78.0, 28.0);
                    g.fill(
                        b,
                        8.0,
                        if on {
                            p.track
                        } else if hot(spot) {
                            p.card
                        } else {
                            Color::WHITE.alpha(0.0)
                        },
                    );
                    g.text(name, b, style(12.0, 400, if on { p.text } else { p.dim }).middle());
                    spots.push((b, spot));
                }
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
                    let b = rect(
                        if i == 0 {
                            x
                        } else if i == 4 {
                            x - 60.0
                        } else {
                            x - 30.0
                        },
                        w.bottom() + 36.0,
                        60.0,
                        16.0,
                    );
                    let s = style(11.0, MONO, p.dim);
                    g.text(
                        name,
                        b,
                        if i == 0 {
                            s
                        } else if i == 4 {
                            s.right()
                        } else {
                            s.middle()
                        },
                    );
                }
            }
            g.stroke(a, 14.0, 1.0, p.line);
        }
        // Where the song is.
        let clock = |t: f64| format!("{}:{:02}", t as u64 / 60, t as u64 % 60);
        let s = style(13.0, MONO, p.dim);
        let side = if length >= 3600.0 { 52.0 } else { 40.0 };
        g.text(&clock(time), rect(l.seek.x, l.seek.y, side, 24.0), s);
        g.text(&clock(length), rect(l.seek.right() - side, l.seek.y, side, 24.0), s.right());
        let bar = l.seek.inset(side + 3.0, 0.0);
        self.slider(g, bar, if length > 0.0 { (time / length) as f32 } else { 0.0 }, hot(Spot::Seek));
        spots.push((bar, Spot::Seek));
        // And what can be done with it.
        let y = l.strip.cy();
        let mut x = l.strip.x;
        for (spot, name, wide, on) in [
            (Spot::Shuffle, "shuffle", 36.0, self.shuffled),
            (Spot::Prev, "prev", 36.0, false),
            (Spot::Play, if self.playing { "pause" } else { "play" }, 48.0, true),
            (Spot::Next, "next", 36.0, false),
            (Spot::Repeat, "repeat", 36.0, self.repeat > 0),
        ] {
            let b = rect(x, y - wide / 2.0, wide, wide);
            x += wide + 4.0;
            let (hot, main) = (hot(spot), spot == Spot::Play);
            if main {
                let grown = if self.down == Some(spot) {
                    1.5
                } else if hot {
                    -1.5
                } else {
                    0.0
                };
                g.circle(b.cx(), b.cy(), 24.0 - grown, p.accent);
            } else if hot {
                g.fill(b, 8.0, p.card);
            }
            let quiet = matches!(spot, Spot::Shuffle | Spot::Repeat);
            let col = if main {
                p.on_accent
            } else if on {
                p.accent
            } else if quiet {
                p.dim
            } else {
                p.text
            };
            let side = if quiet { 18.0 } else { 20.0 };
            g.icon(name, b.center(side, side), col, !quiet);
            if spot == Spot::Repeat && self.repeat == 2 {
                g.text("1", rect(b.right() - 12.0, b.y + 2.0, 12.0, 14.0), style(10.0, 700, p.accent));
            }
            spots.push((b, spot));
        }
        let wide = (l.strip.right() - x - 12.0).min(208.0);
        if wide > 110.0 {
            let s = rect(l.strip.right() - wide, y - 18.0, wide, 36.0);
            let m = rect(s.x, s.y, 36.0, 36.0);
            if hot(Spot::Mute) {
                g.fill(m, 8.0, p.card);
            }
            let loud = if self.muted { 0.0 } else { self.volume };
            g.icon(if loud > 0.0 { "mute" } else { "silent" }, m.center(18.0, 18.0), p.text, false);
            let r = rect(s.right() - 52.0, s.y + 2.0, 52.0, 32.0);
            g.fill(r, 8.0, if hot(Spot::Speed) { p.track } else { p.card });
            g.text(&format!("{}×", self.speed), r, style(13.0, MONO, p.text).middle());
            let v = rect(m.right() + 8.0, y - 12.0, r.x - m.right() - 24.0, 24.0);
            self.slider(g, v, loud, hot(Spot::Volume));
            spots.extend([(m, Spot::Mute), (r, Spot::Speed), (v, Spot::Volume)]);
        }
    }
    fn slider(&self, g: &Painter, a: Rect, part: f32, hot: bool) {
        let (p, part) = (self.palette, part.clamp(0.0, 1.0));
        let line = rect(a.x, a.cy() - 2.0, a.w, 4.0);
        g.fill(line, 2.0, p.track);
        let x = a.x + 6.0 + (a.w - 12.0) * part;
        g.fill(rect(line.x, line.y, x - line.x, 4.0), 2.0, p.accent);
        g.circle(x, a.cy(), if hot { 7.8 } else { 6.0 }, p.accent);
    }
    fn meter(&self, g: &Painter, a: Rect, part: f32, col: Color) {
        let mut x = 0.0;
        while x < a.w * part {
            g.fill(rect(a.x + x, a.y, 6f32.min(a.w * part - x), a.h), 0.0, col);
            x += 8.0;
        }
    }
    fn draw_list(&self, g: &mut Painter, a: Rect, shown: &[usize], thumbs: &HashMap<usize, Rc<Bitmap>>, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        let hot = |s: Spot| self.over == Some(s);
        let inner = a.inset(10.0, 12.0);
        g.text("Queue", rect(inner.x, inner.y, 80.0, 32.0), style(20.0, 600, p.text));
        g.text(&self.files.len().to_string(), rect(inner.x + 68.0, inner.y, 60.0, 32.0), style(13.0, MONO, p.dim));
        let add = rect(inner.right() - 76.0, inner.y, 76.0, 32.0);
        let folder = rect(add.x - 70.0, inner.y, 62.0, 32.0);
        for (b, name, spot) in [(folder, "Folder", Spot::Folder), (add, "Add files", Spot::Add)] {
            g.fill(b, 8.0, if hot(spot) { p.track } else { p.card });
            g.text(name, b, style(13.0, 600, p.text).middle());
            spots.push((b, spot));
        }
        let s = rect(inner.x, inner.y + 40.0, inner.w, 34.0);
        g.fill(s, 8.0, p.solid.alpha(if self.dark { 0.48 } else { 0.31 }));
        g.stroke(s, 8.0, 1.0, if self.typing { p.accent } else { p.line });
        g.icon("searchIcon", rect(s.x + 12.0, s.cy() - 9.0, 18.0, 18.0), p.dim, false);
        let words = rect(s.x + 38.0, s.y, s.w - 50.0, s.h);
        if self.find.is_empty() && !self.typing {
            g.text("Search queue", words, style(14.0, 400, p.dim));
        } else {
            g.text(&format!("{}{}", self.find, if self.typing { "▏" } else { "" }), words, style(14.0, 400, p.text));
        }
        spots.push((s, Spot::Search));
        let list = self.list_in(a);
        spots.push((list, Spot::List));
        if shown.is_empty() {
            let text = if self.files.is_empty() { "Songs you add come here" } else { "No songs match" };
            g.text(text, list, style(14.0, 400, p.dim).middle());
        }
        g.clip(list);
        for (n, i) in shown.iter().enumerate().skip((self.scroll / ROW) as usize).take((list.h / ROW) as usize + 2) {
            let r = rect(list.x, list.y + n as f32 * ROW - self.scroll, list.w, ROW);
            let (t, on) = (&self.files[*i], self.now == Some(*i));
            let (under, off) = (hot(Spot::Row(*i)), hot(Spot::Remove(*i)));
            if on {
                g.fill(r, 10.0, p.accent.alpha(0.1));
                g.fill(rect(r.x, r.y + 8.0, 2.0, ROW - 16.0), 1.0, p.accent);
            } else if under || off {
                g.fill(r, 10.0, p.card);
            }
            if on {
                for k in 0..3 {
                    let high = if self.playing { 0.16 + 0.84 * self.envelope[HISTORY - 1 - k * 3].min(1.0) } else { [0.4, 0.8, 0.55][k] } * 20.0;
                    g.fill(rect(r.x + 14.0 + k as f32 * 5.0, r.cy() - high / 2.0, 3.0, high), 0.0, p.accent);
                }
            } else {
                g.text(&(i + 1).to_string(), rect(r.x + 4.0, r.y, 32.0, ROW), style(12.0, MONO, p.dim).middle());
            }
            let pic = rect(r.x + 44.0, r.cy() - 17.0, 34.0, 34.0);
            g.fill(pic, 8.0, p.track);
            if let Some(b) = thumbs.get(i) {
                g.image(b, pic, 8.0, 1.0);
            }
            let words = rect(pic.right() + 8.0, r.y, r.right() - pic.right() - 44.0, ROW);
            let two = !t.artist.is_empty();
            g.text(&t.title, rect(words.x, words.y + if two { 6.0 } else { 0.0 }, words.w, if two { 18.0 } else { ROW }), style(13.0, 600, if on { p.accent } else { p.text }));
            if two {
                g.text(&t.artist, rect(words.x, words.y + 24.0, words.w, 17.0), style(12.0, 400, p.dim));
            }
            let x = rect(r.right() - 32.0, r.cy() - 14.0, 28.0, 28.0);
            if off {
                g.fill(x, 8.0, p.track);
            }
            g.icon("remove", x.center(16.0, 16.0), p.dim.alpha(p.dim.a * if on || under || off { 1.0 } else { 0.48 }), false);
            // Only the part in the list can be touched.
            let (top, end) = (r.y.max(list.y), r.bottom().min(list.bottom()));
            if end > top {
                spots.push((rect(r.x, top, r.w, end - top), Spot::Row(*i)));
                spots.push((rect(x.x, x.y.max(list.y), x.w, (x.bottom().min(list.bottom()) - x.y.max(list.y)).max(0.0)), Spot::Remove(*i)));
            }
        }
        g.unclip();
        let all = shown.len() as f32 * ROW;
        if all > list.h {
            let high = (list.h * list.h / all).max(24.0);
            g.fill(rect(a.right() - 7.0, list.y + (list.h - high) * self.scroll / (all - list.h), 3.0, high), 1.5, p.track);
        }
        if !self.files.is_empty() {
            let c = rect(a.cx() - 50.0, a.bottom() - 36.0, 100.0, 28.0);
            if hot(Spot::Clear) {
                g.fill(c, 8.0, p.card);
            }
            g.text("Clear queue", c, style(13.0, 400, p.dim).middle());
            spots.push((c, Spot::Clear));
        }
    }
    /// Three songs that could come next, beneath the queue.
    fn draw_ideas(&self, g: &mut Painter, a: Rect, pictures: &[Option<Rc<Bitmap>>], spots: &mut Vec<(Rect, Spot)>) {
        if pictures.is_empty() {
            return;
        }
        let p = self.palette;
        let part = if self.prefs.on("calm", false) { 1.0 } else { (self.ideas_at.elapsed().as_secs_f32() / APPEAR.as_secs_f32()).min(1.0) };
        let come = 1.0 - (1.0 - part).powi(3);
        let faint = |c: Color| c.alpha(c.a * come);
        let all = rect(a.x + 10.0, a.bottom() - 42.0 - IDEAS, a.w - 20.0, IDEAS);
        g.fill(rect(all.x, all.y, all.w, 1.0), 0.0, p.line);
        let y = all.y + 8.0 * (1.0 - come);
        g.text("Could come next", rect(all.x + 4.0, y + 8.0, all.w - 8.0, 18.0), style(12.0, 600, faint(p.dim)));
        let wide = (all.w - 8.0) / 3.0;
        for (i, ((path, why), picture)) in self.ideas.iter().zip(pictures).enumerate() {
            let b = rect(all.x + i as f32 * (wide + 4.0), y + 30.0, wide, 99.0);
            if self.over == Some(Spot::Idea(i)) {
                g.fill(b, 12.0, p.track);
            }
            let pic = rect(b.cx() - 24.0, b.y + 7.0, 48.0, 48.0);
            g.fill(pic, 10.0, faint(p.track));
            if let Some(b) = picture {
                g.image(b, pic, 10.0, come);
            }
            let words = b.inset(4.0, 0.0);
            let title = self.files.iter().find(|t| t.path == *path).map_or("", |t| &t.title);
            g.text(title, rect(words.x, pic.bottom() + 5.0, words.w, 17.0), style(12.0, 600, faint(p.text)).middle());
            g.text(why, rect(words.x, pic.bottom() + 22.0, words.w, 15.0), style(11.0, 400, faint(p.dim)).middle());
            spots.push((b, Spot::Idea(i)));
        }
    }

    /// The next picture of what moves.
    fn move_pictures(&mut self, live: bool) {
        let (time, length) = self.sound.at();
        if live {
            let seen = self.sound.seen();
            let (mut sum, mut top) = (0.0, 0f32);
            for c in 0..2 {
                let high = seen.iter().fold(0f32, |m, s| m.max(s[c].abs()));
                sum += seen.iter().map(|s| s[c] * s[c]).sum::<f32>();
                top = top.max(high);
                self.peaks[c] = high.max(self.peaks[c] * 0.88);
            }
            // Of loud recordings the changes would not be seen otherwise.
            let level = (0.4 * top + 1.6 * (sum / (2 * seen.len()) as f32).sqrt()).min(1.0);
            let tick = (time * 48.0) as i64;
            let n = if self.tick < 0 { 1 } else { (tick - self.tick).clamp(0, HISTORY as i64) } as usize;
            self.envelope.copy_within(n.., 0);
            self.envelope[HISTORY - n.max(1)..].fill(level);
            self.tick = tick;
            if self.spectrum || self.desk.is_some() {
                for (l, new) in self.levels.iter_mut().zip(bands(&seen)) {
                    *l = *l * 0.6 + new * 0.4;
                }
            }
        }
        if self.now.is_none() || self.covered() || !self.sight {
            return;
        }
        if self.lyrics_on() {
            return self.sing(time);
        }
        if self.track().is_some_and(|t| web::of(&t.path).is_some()) {
            return;
        }
        let (scale, p, l) = (self.scale(), self.palette, self.places());
        let (w, k) = (l.wave.offset(-l.scope.x, -l.scope.y), l.scope);
        if w.h < 8.0 {
            return;
        }
        let me = &*self;
        let whole = self.overview.as_ref().filter(|_| !self.playing || self.prefs.on("calm", false));
        let done = if length > 0.0 { (time / length) as f32 } else { 0.0 };
        let _ = self.wave.paint(k.w, k.h, scale, |g| {
            let clock = format!("{}:{:02}", time as u64 / 60, time as u64 % 60);
            g.text(&clock, rect(k.w - 134.0, 8.0, 120.0, 32.0), style(20.0, MONO, p.text).right());
            if me.spectrum {
                let pitch = w.w / BANDS as f32;
                for (i, v) in me.levels.iter().enumerate() {
                    let high = (v * (w.h - 8.0)).max(2.0);
                    g.fill(rect(w.x + i as f32 * pitch, w.bottom() - high, (pitch - 2.0).max(1.0), high), 0.0, p.accent.alpha(0.55 + 0.45 * v));
                }
            } else {
                let bars = HISTORY.min((w.w / 3.0) as usize).max(1);
                let pitch = w.w / bars as f32;
                for i in 0..bars {
                    let part = &whole.map_or(&me.envelope[..], |w| w)[i * HISTORY / bars..((i + 1) * HISTORY / bars).max(i * HISTORY / bars + 1)];
                    let v = part.iter().fold(0f32, |m, v| m.max(*v));
                    if v > 1e-4 {
                        let high = (v * w.h * 0.46).max(1.0);
                        g.fill(
                            rect(w.x + (i as f32 * pitch).floor(), w.cy() - high, (pitch - 1.0).max(1.0), high * 2.0),
                            0.0,
                            p.accent.alpha(match whole {
                                Some(_) if (i as f32 / bars as f32) < done => 1.0,
                                Some(_) => 0.52,
                                None => 0.45 + 0.55 * i as f32 / bars as f32,
                            }),
                        );
                    }
                }
            }
            for (i, peak) in me.peaks.iter().enumerate() {
                let part = if me.playing { (1.0 + 20.0 * peak.max(1e-5).log10() / 48.0).clamp(0.0, 1.0) } else { 0.0 };
                me.meter(g, rect(w.x + 20.0, w.bottom() + 9.0 + i as f32 * 15.0, w.w - 20.0, 8.0), part, p.accent);
            }
        });
    }
    fn sing(&mut self, time: f64) {
        let (scale, p, a) = (self.scale(), self.palette, self.places().scope);
        let free = self.leafed.is_none_or(|l| l.elapsed().as_secs() >= 4);
        let time = time + 0.3;
        let wide = a.w - 24.0;
        let mut goal = None;
        let mut spots = vec![];
        let (leaf, me) = (self.leaf, &*self);
        let _ = self.words.paint(a.w, a.h, scale, |g| {
            match &me.sheet {
                Sheet::Timed(all) => {
                    let on = all.iter().rposition(|v| v.at <= time);
                    let mut y = a.h * 0.4 - leaf;
                    for (i, v) in all.iter().enumerate() {
                        let far = on.map_or(i as f32 + 1.0, |o| (i as f32 - o as f32).abs());
                        // Near the edges they fade away.
                        let edge = ((y + 14.0).min(a.h - y - 14.0) / 46.0).clamp(0.0, 1.0);
                        let quiet = p.text.alpha(edge * (0.5 - 0.07 * far).max(0.16));
                        let words: Vec<(&str, Color)> = v
                            .words
                            .iter()
                            .map(|(w, from, to)| {
                                let part = if on == Some(i) { ((time - from) / (to - from).max(0.05)).clamp(0.0, 1.0) as f32 } else { 0.0 };
                                (w.as_str(), quiet.mix(p.text.alpha(edge), part))
                            })
                            .collect();
                        let high = if words.is_empty() { 26.0 } else { g.verse(&words, rect(12.0, y, wide, 0.0), 20.0, 600, true) };
                        if on == Some(i) {
                            goal = Some(y + leaf - a.h * 0.4);
                        }
                        if y > 0.0 && y + high < a.h {
                            spots.push((rect(a.x, a.y + y, a.w, high), Spot::Line(i)));
                        }
                        y += high + 15.0;
                    }
                }
                Sheet::Plain(all) => {
                    let mut y = 8.0 - leaf;
                    g.text("These lyrics have no times. Scroll to follow", rect(12.0, y, wide, 20.0), style(12.0, 400, p.dim));
                    y += 32.0;
                    for row in all {
                        let edge = ((y + 14.0).min(a.h - y - 14.0) / 40.0).clamp(0.0, 1.0);
                        y += if row.is_empty() { 16.0 } else { g.verse(&[(row, p.text.alpha(0.86 * edge))], rect(12.0, y, wide, 0.0), 17.0, 500, true) + 8.0 };
                    }
                }
                Sheet::None => (),
            }
        });
        self.spots.retain(|s| !matches!(s.1, Spot::Line(_)));
        self.spots.extend(spots);
        if let Some(to) = goal.filter(|_| free) {
            self.leaf += (to - self.leaf) * if (to - self.leaf).abs() > a.h * 2.0 { 1.0 } else { 0.16 };
        }
    }

    // What somebody does.
    fn spot(&self) -> Option<(Rect, Spot)> {
        if !self.cards.is_empty() {
            return self.card_spot();
        }
        let (x, y) = self.pointer;
        self.spots.iter().rev().find(|(a, _)| a.contains(x, y)).copied()
    }
    fn edge(&self) -> Option<ResizeDirection> {
        if self.window.is_maximized() || !self.cards.is_empty() {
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
        if let (Some(s @ (Spot::Seek | Spot::Volume)), Some((a, _))) = (self.down, self.spots.iter().find(|s| Some(s.1) == self.down).copied()) {
            let part = ((self.pointer.0 - a.x - 6.0) / (a.w - 12.0)).clamp(0.0, 1.0);
            if s == Spot::Volume {
                self.set_volume(part);
            } else if self.sound.at().1 > 0.0 {
                self.seek(self.sound.at().1 * part as f64);
                self.dirty = true;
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
        if over != self.over {
            self.over = over;
            if self.cards.is_empty() {
                self.dirty = true;
            }
            self.fresh = true;
            self.hide_tip();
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
            Spot::Help => self.open(What::Keys),
            Spot::Close => self.shut(),
            Spot::Minimize => self.window.set_minimized(true),
            Spot::Maximize => self.window.set_maximized(!self.window.is_maximized()),
            Spot::Add => self.ask_files(),
            Spot::Folder => self.ask_folder(),
            Spot::Hue => {
                let n = (self.prefs.number("hue", 0.0) as usize + 1) % HUES.len();
                self.prefs.set("hue", n);
                self.theme();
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
                self.prefs.set("queue", self.queue_open);
                self.draw_record();
            }
            Spot::Row(i) if self.now == Some(i) => self.play(!self.playing),
            Spot::Row(i) => self.select(i, true, None),
            Spot::Remove(i) => self.remove(i),
            Spot::Idea(i) => {
                if let Some(i) = self.ideas.get(i).and_then(|s| self.files.iter().position(|t| t.path == s.0)) {
                    self.select(i, true, None);
                }
            }
            Spot::Clear => self.open(What::Clear),
            Spot::Lyrics => {
                self.singing = !self.singing;
                self.prefs.set("lyrics", self.singing);
            }
            Spot::Live | Spot::Spectrum => {
                self.spectrum = spot == Spot::Spectrum;
                self.prefs.set("spectrum", self.spectrum);
            }
            Spot::Shuffle => {
                self.shuffled = !self.shuffled;
                self.before.clear();
                self.say(if self.shuffled { "Shuffle on" } else { "Shuffle off" });
            }
            Spot::Prev => self.next(-1, false, None),
            Spot::Next => self.next(1, false, None),
            Spot::Play if self.now.is_none() && self.files.is_empty() => self.ask_files(),
            Spot::Play if self.now.is_none() => self.select(0, true, None),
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
                self.publish();
            }
            Spot::Line(i) => {
                if let Sheet::Timed(all) = &self.sheet {
                    let to = all[i].at;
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
        if !self.cards.is_empty() {
            return self.card_key(key);
        }
        if self.typing {
            match key {
                Key::Escape => (self.typing, self.find) = (false, String::new()),
                Key::Enter => {
                    self.typing = false;
                    if let Some(i) = self.shown().first().copied() {
                        self.select(i, true, None);
                    }
                }
                Key::Backspace => drop(self.find.pop()),
                _ => return,
            }
            self.scroll = 0.0;
            self.dirty = true;
            return;
        }
        let (at, _) = self.sound.at();
        match key {
            Key::ArrowLeft => self.seek((at - 5.0).max(0.0)),
            Key::ArrowRight => self.seek(at + 5.0),
            Key::ArrowUp => self.set_volume(self.volume + 0.05),
            Key::ArrowDown => self.set_volume(self.volume - 0.05),
            _ => (),
        }
    }
    fn chars(&mut self, typed: &RefCell<Vec<u16>>) {
        let new = std::mem::take(&mut *typed.borrow_mut());
        char::decode_utf16(new).flatten().for_each(|c| self.char(c));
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
            (self.scroll, self.dirty) = (0.0, true);
            return;
        }
        if self.typing && !c.is_control() {
            self.find.push(c);
            (self.scroll, self.dirty) = (0.0, true);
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
            _ => match c.to_ascii_lowercase() {
                ' ' | 'k' => Spot::Play,
                '?' => Spot::Help,
                'n' => Spot::Next,
                'p' => Spot::Prev,
                'm' => Spot::Mute,
                's' => Spot::Shuffle,
                'r' => Spot::Repeat,
                'q' => Spot::Queue,
                'l' => Spot::Lyrics,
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
            Some(Spot::Row(_) | Spot::Remove(_) | Spot::List) => self.scroll = (self.scroll - by).max(0.0),
            Some(Spot::Volume | Spot::Mute) => self.set_volume(self.volume + by.signum() * 0.05),
            _ if self.lyrics_on() && self.places().scope.contains(self.pointer.0, self.pointer.1) => {
                self.leaf = (self.leaf - by).max(0.0);
                self.leafed = Some(Instant::now());
            }
            _ => return,
        }
        self.dirty = true;
    }
    fn find_words(&mut self) {
        let length = self.sound.at().1;
        let Some(t) = self.track().filter(|_| self.prefs.on("words", true)) else { return };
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
    /// A file is listened to once as a whole: how loud it is, and what it looks like.
    fn study(&self, length: f64) {
        let Some(t) = self.track().filter(|t| web::of(&t.path).is_none() && length <= 1800.0) else { return };
        let (path, proxy) = (t.path.clone(), self.proxy.clone());
        thread::spawn(move || match sound::study(sound::file(path.clone())) {
            Ok(all) => drop(proxy.send_event(Action::Studied(path, all))),
            Err(e) => eprintln!("Cannot study a song {e}"),
        });
    }
    fn studied(&mut self, path: PathBuf, sound::Study { look, loud, grooves }: sound::Study) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if self.prefs.all["loud"][&name].as_f64() != Some(loud as f64) {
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
                self.turn_record();
                self.publish();
                self.find_words();
                self.study(length);
            }
            Heard::Ended(id) if id == self.turn && self.sleeps_now() => self.play(false),
            Heard::Ended(id) if id == self.turn => self.next(1, true, None),
            Heard::Failed(id, why) if id == self.turn => {
                let web = self.track().is_some_and(|t| web::of(&t.path).is_some());
                eprintln!("A song failed: {why}");
                self.say(if web { &why } else { "Unable to open this file · Check location or codec" });
                self.failures += 1;
                // The next one, but not for ever.
                if self.playing && self.failures < 4 && self.files.len() > 1 {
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
        if self.ready && self.playing && length >= 30.0 && left < 30.0 {
            // Where a song of the web is takes seconds to find out.
            if let Some(t) = self.now.filter(|_| !self.shuffled).and_then(|n| self.files.get((n + 1) % self.files.len())) {
                if self.expected.as_ref() != Some(&t.path) {
                    if let Some((web::YOUTUBE, id)) = web::of(&t.path) {
                        tube::expect(self.dir.clone(), id.into());
                    }
                    self.expected = Some(t.path.clone());
                }
            }
            let last = self.repeat == 0 && !self.shuffled && self.now == Some(self.files.len() - 1);
            if left <= BLEND
                && !self.blended
                && self.repeat != 2
                && !last
                && length <= 900.0
                && self.prefs.on("blend", true)
                && self.files.len() > 1
                && !self.sleeps_after()
                && !self.track().is_some_and(|t| alone(&t.path))
            {
                self.blended = true;
                // Quickly, before something that is not mixed with anything.
                let then = self.up_next.first().cloned().or_else(|| self.now.filter(|_| !self.shuffled).and_then(|n| self.files.get(n + 1)).map(|t| t.path.clone()));
                self.next(1, true, Some(if then.is_some_and(|p| alone(&p)) { 0.6 } else { BLEND as f32 }));
            }
        }
        self.move_pictures(self.ready && !self.prefs.on("calm", false));
        self.drowse();
        self.listen(at, length);
        if self.playing && self.ready {
            if let Some(d) = &mut self.desk {
                d.view.dance(&self.levels);
            }
        }
        if at as i64 != self.second {
            self.second = at as i64;
            self.dirty = true;
            // The sleep timer counts down there.
            self.fresh |= self.sleep.is_some();
        }
    }
}
/// Recitations and prayers are not mixed with anything.
fn alone(path: &Path) -> bool {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    words.iter().any(|w| matches!(*w, "quran" | "koran" | "surah" | "surat" | "sura" | "recitation"))
        || ["qur'an", "qur’an", "قرآن", "القران", "سورة", "تلاوة", "أذان", "اذان", "دعاء", "رقية"].iter().any(|w| name.contains(w))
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
fn opened(dir: &Path, path: &Path) -> sound::Open {
    match web::of(path) {
        None => sound::file(path.into()),
        Some((web::YOUTUBE, id)) => tube::song(dir.into(), id.into()),
        // Spotify gives its songs only to its own player, so the same song is played from YouTube.
        Some(_) => {
            let (dir, name) = (dir.to_owned(), path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            Box::new(move || {
                let id = online::whole(&name)?.ok_or("YouTube does not have this song")?;
                tube::song(dir, id)()
            })
        }
    }
}

pub fn run(dir: PathBuf, mut given: Vec<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    // One that was out of the way stays there after an update.
    let (small, behind, away) = update::follows(&mut given);
    pin::name(pin::NATIVE);
    update::clean();
    fs::create_dir_all(&dir)?;
    let asked = (given.first() == Some(&PathBuf::from("--play"))).then(|| given.get(1).map_or(String::new(), |id| id.to_string_lossy().into_owned()));
    // One that is open already does it.
    if asked.as_ref().map_or_else(|| remote::open(&dir, &given), |id| remote::ask(&dir, id)) {
        return Ok(());
    }
    if asked.is_some() {
        given.clear();
    }
    // What is typed, from Windows itself: the events of the window do not always say which letter it was.
    let typed: Rc<RefCell<Vec<u16>>> = Rc::default();
    let hears = typed.clone();
    // Where a button is pressed, too: a pointer that left and came back to the same place is not told of otherwise.
    let pressed: Rc<Cell<(i16, i16)>> = Rc::default();
    let feels = pressed.clone();
    let events = EventLoopBuilder::<Action>::with_user_event()
        .with_msg_hook(move |m| {
            let m = unsafe { &*(m as *const MSG) };
            if m.message == WM_CHAR {
                hears.borrow_mut().push(m.wParam.0 as u16);
            } else if (WM_LBUTTONDOWN..=WM_RBUTTONUP).contains(&m.message) {
                feels.set((m.lParam.0 as i16, (m.lParam.0 >> 16) as i16));
            }
            false
        })
        .build();
    let proxy = events.create_proxy();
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
    let layers = (gfx.layer()?, gfx.layer()?, gfx.layer()?, gfx.layer()?, gfx.layer()?, gfx.layer()?);
    let all: &ContainerVisual = &glass.above;
    for l in [&layers.0, &layers.1, &layers.2, &layers.3, &layers.4, &layers.5] {
        all.Children()?.InsertAtTop(&l.visual)?;
    }
    all.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
    let covers: Covers = Arc::new((dir.join("covers"), Default::default()));
    let (teller, theirs) = (proxy.clone(), covers.clone());
    let finder = online::worker(covers.0.clone(), move |song| drop(teller.send_event(Action::Cover(song))));
    let (painter, wanted) = channel::<(PathBuf, u32)>();
    let teller = proxy.clone();
    let prefs = Prefs::load(dir.join("settings.json"));
    let may_find = Arc::new(AtomicBool::new(prefs.on("online", true)));
    let (may, asks) = (may_find.clone(), finder.clone());
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for (path, side) in wanted {
            // The song that is on: look for its cover, if it has none.
            if side == 0 {
                if may.load(Relaxed) && crate::cover::own(&path).is_none() && online::kept(&theirs.0, &path).is_none() {
                    let _ = asks.send(online::Ask::Now(path));
                }
                continue;
            }
            let made = if path.as_os_str().is_empty() { decode(include_bytes!("../assets/toolbar.png"), side) } else { decode(&art(&theirs, path.clone()).bytes, side) };
            match made {
                Ok(p) => drop(teller.send_event(Action::Picture(path, side, p))),
                Err(e) => eprintln!("A cover cannot be shown {e}"),
            }
        }
    });
    let teller = proxy.clone();
    let sound = Sound::new(move |h| drop(teller.send_event(Action::Sound(h))));
    // The first time, the songs of the player with a page; that one keeps its own.
    let queue = Some(dir.join("queue.json")).filter(|q| q.exists()).unwrap_or_else(|| dir.with_file_name("Rusty Player").join("queue.json"));
    let files: Vec<PathBuf> = fs::read(queue).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let session = Session::attach(window.hwnd(), proxy.clone()).map_err(|e| eprintln!("Windows media controls unavailable {e}")).ok();
    let volume = prefs.number("volume", 0.75) as f32;
    let mut p = Player {
        window,
        glass,
        gfx,
        base: layers.0,
        wave: layers.1,
        record: layers.2,
        words: layers.3,
        toast: layers.4,
        turning: None,
        files: files.into_iter().filter(|p| kind(p).is_some()).map(Track::new).collect(),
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
        blended: false,
        failures: 0,
        palette: Palette::new(true, rgb(HUES[0]), 0.62),
        dark: true,
        queue_open: prefs.on("queue", true),
        singing: prefs.on("lyrics", true),
        spectrum: prefs.on("spectrum", false),
        prefs,
        spots: vec![],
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
        leaf: 0.0,
        leafed: None,
        message: None,
        dirty: true,
        second: -1,
        session,
        covers,
        proxy,
        keys: ModifiersState::empty(),
        cards: vec![],
        leaving: vec![],
        fresh: false,
        moving: Cell::new(false),
        knobs: RefCell::default(),
        tip: layers.5,
        tip_at: None,
        sleep: None,
        sleep_kind: 0,
        up_next: vec![],
        may_find,
        finder,
        overview: None,
        grooves: None,
        desk: None,
        desk_failed: false,
        look_at: Instant::now(),
        sight: true,
        plays: suggest::Plays::load(&dir.join("plays.json")),
        listened: Listened::default(),
        thought: None,
        ideas: vec![],
        ideas_at: Instant::now(),
        news: News::new(),
        library: Library::new(),
        chrome: history::chrome().is_some(),
        tray: None,
        quit: false,
        dir,
    };
    p.sound.volume(volume);
    p.picture(Path::new(""), 64);
    p.theme();
    let first = given.is_empty() && asked.is_none();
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
    let fit = |p: &Player| drop(p.glass.fit(p.window.inner_size(), p.window.scale_factor(), p.window.is_maximized()));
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
    history::clear(&p.dir);
    if first && !away && p.chrome && p.prefs.all["chrome"].is_null() {
        p.library.offer = Some(Instant::now() + Duration::from_millis(1500));
    }
    if let Err(e) = remote::listen(&p.dir, p.proxy.clone()) {
        eprintln!("Others cannot open songs here {e}");
    }
    let mut frame = Instant::now();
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
                Action::Studied(path, all) => p.studied(path, all),
                Action::Look => {
                    // Windows puts the others in their places first.
                    p.look_at = p.look_at.min(Instant::now() + Duration::from_millis(60));
                }
                Action::Hand(what, by) => {
                    p.news.touch();
                    p.touch_desk(what, by);
                }
                Action::Searching(folders, songs) => p.searching(folders, songs),
                Action::Searched(which, songs, time) => p.searched(&which, songs, time),
                Action::Recalled(people, who, what) => p.recalled(people, who, what),
                Action::Checked(i, music) => p.checked(i, music),
                Action::CheckedAll => p.checked_all(),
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
                Action::Heard(path, what) => p.known(path, what),
                Action::Picture(path, side, bytes) => {
                    let on = p.track().is_some_and(|t| t.path == path);
                    p.pictures.insert((path, side), Some(Bitmap::new(side, side, bytes)));
                    if on && side == 256 {
                        p.draw_record();
                    }
                    p.fresh = true;
                    p.dirty = true;
                }
                Action::Cover(path) => {
                    *p.covers.1.lock().unwrap() = None;
                    p.pictures.retain(|k, _| k.0 != path);
                    if let Some(d) = &mut p.desk {
                        d.view.forget(&path);
                    }
                    if p.track().is_some_and(|t| t.path == path) {
                        p.draw_record();
                        p.publish();
                    }
                    p.dirty = true;
                }
                Action::Words(path, Some(text)) if p.track().is_some_and(|t| t.path == path) => {
                    p.sheet = match verses(&text) {
                        Ok(v) => Sheet::Timed(v.into()),
                        Err(plain) => Sheet::Plain(plain),
                    };
                    p.dirty = true;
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
                    p.pointer = (position.x as f32 / s, position.y as f32 / s);
                    p.hover();
                }
                WindowEvent::CursorLeft { .. } if p.down.is_none() => {
                    p.pointer = (-1.0, -1.0);
                    p.dirty |= p.over.take().is_some();
                    p.fresh = true;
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
                    p.dirty = true;
                }
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                    let down = p.down.take();
                    if down == Some(Spot::Volume) {
                        p.prefs.set("volume", p.volume);
                    }
                    if let Some(d) = down.filter(|_| down == p.spot().map(|s| s.1)) {
                        p.act(d);
                    }
                    p.dirty = true;
                }
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => p.context(),
                _ => (),
            },
            Event::LoopDestroyed => {
                p.keep_place();
                p.tray = None;
            }
            Event::MainEventsCleared => {
                p.chars(&typed);
                p.run_news();
                if p.library.offer.is_some_and(|t| t <= Instant::now()) {
                    p.offer_chrome();
                }
                if p.message.is_some_and(|m| m <= Instant::now()) {
                    p.message = None;
                    let _ = p.toast.visual.SetIsVisible(false);
                }
                if p.looks().is_some_and(|_| p.look_at <= Instant::now()) || p.desk.is_some() && !p.wants_desk() {
                    p.look(target);
                    p.look_at = Instant::now() + p.looks().unwrap_or(crate::LOOK);
                }
                if p.playing && frame <= Instant::now() {
                    // If nobody sees it, songs still follow each other.
                    let live = p.sight && !p.window.is_minimized() || p.desk_seen();
                    frame = Instant::now() + if live { PICTURE } else { Duration::from_millis(250) };
                    p.step();
                }
                p.feed_desk();
                if p.tip_at.is_some_and(|t| t <= Instant::now()) {
                    p.show_tip();
                }
                p.sweep();
                if p.dirty {
                    p.draw();
                }
                if p.fresh || p.moving.get() {
                    p.draw_cards();
                }
                if p.quit {
                    *flow = ControlFlow::Exit;
                } else {
                    let soon = (p.moving.get() || p.dirty).then(|| Instant::now() + Duration::from_millis(16));
                    let look = p.looks().map(|_| p.look_at);
                    let next = [p.playing.then_some(frame), p.message, p.tip_at, soon, look, p.news_due(), p.library.offer, p.desk.as_ref().and_then(|d| d.view.due())]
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
    fn words_have_times() {
        let v = verses("[ar:x]\n[00:10.00]one three\n[00:05.50][00:20]again\n").unwrap();
        assert_eq!(v.iter().map(|v| v.at).collect::<Vec<_>>(), [5.5, 10.0, 20.0]);
        let w = &v[1].words;
        assert!(w[0].0 == "one" && w[0].1 == 10.0 && w[0].2 == w[1].1 && w[1].2 < 20.0);
        let told = verses("[00:01.00]<00:01.00>a <00:02.00>b\n[00:03]c").unwrap();
        assert_eq!(told[0].words, [("a".into(), 1.0, 2.0), ("b".into(), 2.0, 3.0)]);
        assert_eq!(verses("a\n b"), Err(vec!["a".into(), "b".into()]));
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
