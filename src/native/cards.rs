//! What lies over the window: the settings, the menu of a song, lists to choose from, and questions. Each is a
//! card with a layer of its own. The last one has the keys and the pointer, and goes when something else is pressed.
use super::{library::Get, *};
use crate::{draw::leftwards, listen, song};
use std::collections::HashSet;

/// The buttons of the toolbar, in their usual order. The settings are always there.
pub(super) const TOOLS: [(&str, &str, Spot, &str); 7] = [
    ("openTop", "Add files", Spot::Add, "openTop"),
    ("folder", "Select folder", Spot::Folder, "folder"),
    ("color", "Accent color", Spot::Hue, ""),
    ("theme", "Theme", Spot::Theme, "theme"),
    ("motion", "Motion", Spot::Still, "motion"),
    ("queue", "Queue", Spot::Queue, "queue"),
    ("help", "Shortcuts", Spot::Help, "help"),
];
const MODES: [&str; 3] = ["light", "dark", "auto"];
const GLASS: [&str; 3] = ["frost", "clear", "solid"];
#[rustfmt::skip]
const SLEEP: [(&str, u64); 11] = [
    ("Off", 0), ("5 minutes", 5), ("10 minutes", 10), ("15 minutes", 15), ("20 minutes", 20), ("30 minutes", 30), ("45 minutes", 45), ("1 hour", 60), ("1½ hours", 90), ("2 hours", 120), ("After this song", 0),
];
/// The last seconds get quieter.
const DROWSY: f32 = 20.0;
const KEYS: [(&str, &str); 20] = [
    ("Home page", "Ctrl+H"),
    ("Find a song", "Ctrl+K"),
    ("Play or pause", "Space / K"),
    ("Previous / next", "P / N"),
    ("Seek 5 seconds", "← / →"),
    ("Volume", "↓ / ↑"),
    ("Mute", "M"),
    ("Lyrics", "L"),
    ("Favourite", "H"),
    ("Lyrics sooner / later", "[ / ]"),
    ("Full screen", "F"),
    ("Quiet voice", "V"),
    ("Mini player", "I"),
    ("Equalizer", "E"),
    ("Shuffle / repeat", "S / R"),
    ("Queue / search", "Q / Ctrl+F"),
    ("Add files / folder", "Ctrl+O / Ctrl+Shift+O"),
    ("Settings", "Ctrl+,"),
    ("Song menu", "Right click / Shift+F10"),
    ("Shortcuts", "?"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Which {
    Sleep,
    Glass,
    Sway,
    Size,
    /// When to wake somebody, and on which days.
    Dawn,
    Days,
    /// The search on the desktop: how large it is, of what glass, and where.
    BarSize,
    BarLook,
    BarPlace,
    /// In which language the lyrics are explained, and how much room songs may take.
    Tongue,
    Space,
    /// Whose Chrome.
    Person,
}
/// What something on a card does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Do {
    Toggle(&'static str),
    Ask(Which),
    Choose(Which, usize),
    Mode(usize),
    Hue(usize),
    Buttons,
    Keys,
    Done,
    Reset,
    Show(usize),
    Up(usize),
    Down(usize),
    Song(Act),
    Field(usize),
    Save,
    Clear,
    Pin,
    /// Look for a new version, and fetch it.
    News,
    Fetch,
    Get(Get),
    /// A song of the search: in the queue, or found.
    Own(usize),
    Found(usize),
    Radio,
    NoTune,
    /// Go on with what was guessed, or look for something again, or forget all that was looked for.
    Guess(usize),
    Past(usize),
    NoPast,
    /// Something on the page of an artist.
    Singer(singer::On),
    /// And on the first page.
    Home(home::On),
    /// An artist, an album or a playlist, and a song to be here without playing it.
    Star(usize),
    Whole(usize),
    Take(usize),
    /// The record or the search of the desktop goes back to its place.
    DeskHome,
    BarHome,
    /// Another list, and what is done with one.
    Shelf(Shelf),
    Start(bool),
    Put(usize),
    Name(Option<usize>),
    Drop(usize),
    /// AcoustID may know songs by their sound, or no longer.
    Ear,
    /// Files and a folder for the queue.
    Files,
    Folder,
    Report,
    CopyReport,
    SaveReport,
    Phone,
    NewCode,
    /// A line of the lyrics as a picture, with fewer or more of them, and as text.
    Share(usize),
    Lines(bool),
    CopyQuote,
    KeepQuote,
    /// A playlist from another place.
    Link,
    /// Listening together: the card, a new room, somebody else's, the invitation, and the end.
    Mates,
    Meet,
    Join,
    Invite,
    Leave,
    /// A look back, and at the year after or before.
    Years,
    Year(bool),
    CopyLine(Option<usize>),
    /// The equalizer, whether it is on, one of its sounds, and one of its sliders.
    Tones,
    Tone,
    Sound(usize),
    Band(usize),
    /// What Rusty should know in the voice of the user, and all of it forgotten.
    Voice,
    Teach(Option<usize>),
    Unlearn,
    /// What it can be heard with, and one of them.
    Outs,
    Out(Option<usize>),
    /// No phone any more, and whether this PC is heard beside one.
    Far,
    Here,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Act {
    Play,
    Next,
    First,
    Last,
    Remove,
    Reveal,
    Open,
    CopyFile,
    CopyPath,
    CopyName,
    More,
    Web,
    Cover,
    Wrong,
    Details,
    Rename,
    Recycle,
    Keep,
    Drop,
    Love,
    /// Into a playlist.
    Into,
    Queue,
    /// What is it, from its sound?
    Listen,
    /// Songs like this one.
    Radio,
}

/// A line of text that somebody writes.
#[derive(Default)]
pub(super) struct Field {
    text: Vec<char>,
    at: usize,
    /// All of it is chosen, and goes when something is written.
    all: bool,
}
impl Field {
    pub(super) fn new(s: &str, all: bool) -> Field {
        let text: Vec<char> = s.chars().collect();
        Field { at: text.len(), text, all }
    }
    pub(super) fn choose(&mut self) {
        self.all = !self.text.is_empty();
    }
    pub(super) fn draw(&self, g: &mut Painter, a: Rect, st: TextStyle, on: bool, accent: Color) {
        let at: usize = self.text[..self.at].iter().map(|c| c.len_utf16()).sum();
        g.field(&self.string(), a, st, on.then_some(at), (self.all && on).then_some(accent.alpha(0.35)));
    }
    pub(super) fn string(&self) -> String {
        self.text.iter().collect()
    }
    fn clear(&mut self) {
        if std::mem::take(&mut self.all) {
            self.text.clear();
            self.at = 0;
        }
    }
    pub(super) fn write(&mut self, s: &str) {
        self.clear();
        for c in s.chars().filter(|c| !c.is_control()) {
            if self.text.len() < 120 {
                self.text.insert(self.at, c);
                self.at += 1;
            }
        }
    }
    pub(super) fn key(&mut self, key: &Key) {
        // Left is forwards in Arabic.
        let back = if leftwards(&self.string()) { Key::ArrowRight } else { Key::ArrowLeft };
        match key {
            Key::Backspace | Key::Delete if self.all => self.clear(),
            Key::Backspace if self.at > 0 => {
                self.at -= 1;
                self.text.remove(self.at);
            }
            Key::Delete if self.at < self.text.len() => drop(self.text.remove(self.at)),
            Key::ArrowLeft | Key::ArrowRight => self.at = if *key == back { self.at.saturating_sub(1) } else { (self.at + 1).min(self.text.len()) },
            Key::Home => self.at = 0,
            Key::End => self.at = self.text.len(),
            _ => return,
        }
        self.all = false;
    }
}

/// A letter for a field, or what Ctrl does with one. `own` is the window it is in. Says whether it was for it.
pub(super) fn write_into(f: &mut Field, own: isize, c: char) -> bool {
    match c {
        '\u{1}' => f.all = true,
        '\u{3}' | '\u{18}' => {
            if f.all && song::copy_text(own, &f.string()).is_ok() && c == '\u{18}' {
                f.clear();
            }
        }
        '\u{16}' => f.write(&song::paste_text(own).unwrap_or_default()),
        _ if !c.is_control() => f.write(&c.to_string()),
        _ => return false,
    }
    true
}

pub(super) enum What {
    Settings,
    Buttons,
    Keys,
    Song {
        path: PathBuf,
        at: (f32, f32),
        sure: bool,
    },
    Queue {
        at: (f32, f32),
    },
    Details {
        path: PathBuf,
        rows: Vec<(String, String)>,
    },
    Rename {
        path: PathBuf,
        /// From its sound, so it is to be agreed with.
        known: bool,
        fields: [Field; 2],
        on: usize,
    },
    /// The equalizer.
    Tones,
    /// The words Rusty learns.
    Teach,
    /// Headphones and speakers.
    Outs {
        at: (f32, f32),
    },
    /// The code for a phone.
    Phone,
    /// What can be done with lyrics, and some of them as a picture.
    Words {
        at: (f32, f32),
        line: Option<usize>,
    },
    Share {
        path: PathBuf,
        first: usize,
        count: usize,
    },
    Year,
    /// Listening together.
    Mates,
    Clear,
    /// A playlist goes.
    Drop(usize),
    Name {
        list: Option<usize>,
        song: Option<PathBuf>,
        field: Field,
    },
    /// All lists, and those a song can be put in.
    Shelves {
        at: (f32, f32),
    },
    Into {
        path: PathBuf,
        at: (f32, f32),
    },
    Report {
        text: String,
        fell: bool,
    },
    News,
    /// The songs on this PC.
    Finder,
    Chrome,
    /// The search at the top.
    Tune,
    /// The page of an artist.
    Singer,
    Home,
    Pick {
        which: Which,
        by: Rect,
    },
}
pub(super) struct Card {
    pub(super) what: What,
    pub(super) layer: Layer,
    area: Rect,
    /// In the window, also of what is scrolled away.
    pub(super) spots: Vec<(Rect, Spot)>,
    scroll: f32,
    high: f32,
}

impl Card {
    pub(super) fn is_settings(&self) -> bool {
        matches!(self.what, What::Settings)
    }
    pub(super) fn is_tones(&self) -> bool {
        matches!(self.what, What::Tones)
    }
    pub(super) fn is_news(&self) -> bool {
        matches!(self.what, What::News)
    }
    pub(super) fn is_chrome(&self) -> bool {
        matches!(self.what, What::Chrome)
    }
    pub(super) fn what(&self) -> &What {
        &self.what
    }
    /// Turned so that this much of it, from there on, can be seen.
    pub(super) fn reveal(&mut self, y: f32, high: f32) {
        self.scroll = self.scroll.clamp((y + high + 8.0 - self.area.h).max(0.0), (y - TOP - 28.0).max(0.0).max(y + high + 8.0 - self.area.h));
    }
    pub(super) fn top(&mut self) {
        self.scroll = 0.0;
    }
    fn is_singer(&self) -> bool {
        matches!(self.what, What::Singer | What::Home)
    }
    /// It has a head that stays when the rest is turned.
    fn has_top(&self) -> bool {
        matches!(self.what, What::Settings | What::Buttons | What::Keys | What::Tones | What::Teach | What::Finder | What::Chrome | What::Tune)
    }
}

enum Kind {
    Switch(&'static str, bool),
    Value(String),
    Modes,
    Hues,
    Go,
    /// Something to press that says how it is.
    State(String),
    /// Only how it is.
    Says(String),
    Bad,
    Place(usize),
}
struct Cell {
    tile: &'static str,
    color: u32,
    pub(super) label: String,
    kind: Kind,
    act: Option<Do>,
}
struct Group {
    title: &'static str,
    cells: Vec<Cell>,
    note: &'static str,
}
const CELL: f32 = 46.0;
pub(super) const TOP: f32 = 52.0;

pub(super) struct Item {
    pub(super) icon: &'static str,
    pub(super) label: String,
    pub(super) act: Spot,
    pub(super) bad: bool,
    /// It is the one that is chosen.
    pub(super) on: bool,
    pub(super) note: String,
}
impl Item {
    pub(super) fn new(icon: &'static str, label: impl Into<String>, act: Do) -> Item {
        Item { icon, label: label.into(), act: Spot::Do(act), bad: false, on: false, note: String::new() }
    }
}
pub(super) fn item(icon: &'static str, label: impl Into<String>, act: Act) -> Option<Item> {
    Some(Item::new(icon, label, Do::Song(act)))
}

impl Player {
    // The toolbar, as the user wants it.
    pub(super) fn order(&self) -> Vec<usize> {
        let told: Vec<usize> = self.prefs.all["tools"].as_array().into_iter().flatten().filter_map(|v| TOOLS.iter().position(|t| Some(t.0) == v.as_str())).collect();
        let whole = told.iter().collect::<HashSet<_>>().len() == TOOLS.len() && told.len() == TOOLS.len();
        if whole {
            told
        } else {
            (0..TOOLS.len()).collect()
        }
    }
    pub(super) fn hidden(&self, i: usize) -> bool {
        match self.prefs.all["hidden"].as_array() {
            Some(all) => all.iter().any(|v| v.as_str() == Some(TOOLS[i].0)),
            None => !matches!(TOOLS[i].0, "motion" | "queue"),
        }
    }
    /// Files, colours and the theme are in the settings, so the bar has less on it. Once, for those who have chosen
    /// their buttons before; who wants them back switches them on.
    pub(super) fn clear_bar(&mut self) {
        if !self.prefs.on("clearBar", false) {
            if let Some(mut all) = self.prefs.all["hidden"].as_array().cloned() {
                all.extend(["openTop", "folder", "color", "theme"].map(Value::from).into_iter().filter(|n| !all.contains(n)).collect::<Vec<_>>());
                self.prefs.set("hidden", all);
            }
            self.prefs.set("clearBar", true);
        }
    }
    /// How large the buttons are: small, usual, large.
    pub(super) fn unit(&self) -> f32 {
        [32.0, 36.0, 44.0][(self.prefs.number("size", 1.0) as usize).min(2)]
    }
    pub(super) fn glass(&self) -> usize {
        GLASS.iter().position(|g| Some(*g) == self.prefs.all["glass"].as_str()).unwrap_or(0)
    }
    pub(super) fn mode(&self) -> usize {
        MODES.iter().position(|m| Some(*m) == self.prefs.all["mode"].as_str()).unwrap_or(1)
    }
    pub(super) fn set_mode(&mut self, i: usize) {
        self.prefs.set("mode", MODES[i]);
        self.theme();
    }
    pub(super) fn set_calm(&mut self, calm: bool) {
        self.prefs.set("calm", calm);
        self.turn_record();
    }

    // Falling asleep.
    pub(super) fn stay_awake(&mut self) {
        (self.sleep, self.sleep_kind) = (None, 0);
        self.sound.sleep(1.0);
        self.fresh = true;
    }
    pub(super) fn fall_asleep(&mut self, i: usize) {
        let i = i.min(SLEEP.len() - 1);
        self.stay_awake();
        self.sleep_kind = i;
        self.sleep = (SLEEP[i].1 > 0).then(|| Instant::now() + Duration::from_secs(SLEEP[i].1 * 60));
    }
    /// By its minutes; none of them means after this song. Says how that is called.
    pub(super) fn sleep_in(&mut self, minutes: u64) -> &'static str {
        let i = SLEEP.iter().rposition(|s| s.1 == minutes).unwrap_or(0);
        self.fall_asleep(i);
        SLEEP[i].0
    }
    /// The times to choose from, and how many minutes are left.
    pub(super) fn sleeps() -> [&'static str; SLEEP.len()] {
        SLEEP.map(|s| s.0)
    }
    pub(super) fn sleep_left(&self) -> u64 {
        self.sleep.map_or(0, |t| t.saturating_duration_since(Instant::now()).as_secs().div_ceil(60))
    }
    /// The song ended; says whether that was the last for today.
    pub(super) fn sleeps_now(&mut self) -> bool {
        let last = self.sleep_kind == SLEEP.len() - 1;
        if last {
            self.stay_awake();
        }
        last
    }
    pub(super) fn sleeps_after(&self) -> bool {
        self.sleep_kind == SLEEP.len() - 1
    }
    pub(super) fn drowse(&mut self) {
        let Some(until) = self.sleep.filter(|_| self.playing) else { return };
        let left = until.saturating_duration_since(Instant::now()).as_secs_f32();
        if left == 0.0 {
            // The others may stay awake.
            self.leave_room();
            self.play(false);
            self.stay_awake();
        } else {
            self.sound.sleep(left / DROWSY);
        }
    }

    // Cards come and go.
    pub(super) fn open(&mut self, what: What) {
        let Ok(layer) = self.gfx.layer() else { return };
        let put = || -> Win<()> {
            let all = self.glass.above.Children()?;
            all.InsertAtTop(&layer.visual)?;
            for top in [&self.toast, &self.tip] {
                all.Remove(&top.visual)?;
                all.InsertAtTop(&top.visual)?;
            }
            Ok(())
        };
        if let Err(e) = put() {
            eprintln!("Nothing can be opened {e}");
            return;
        }
        self.typing = false;
        // Those that come from a point grow out of it.
        let from = match &what {
            What::Song { at, .. } | What::Queue { at } | What::Outs { at } | What::Shelves { at } | What::Into { at, .. } | What::Words { at, .. } => Some(*at),
            What::Pick { by, .. } => Some((by.right() - 24.0, by.cy())),
            What::Tune => Some((self.tunes_room().0.cx(), 0.0)),
            _ => None,
        };
        let n = self.cards.len();
        self.forget(|k| matches!(k, Go::Card(i, _) if i == n) || matches!(k, Go::On(Spot::Do(_)) | Go::Mode | Go::Shelf));
        // What is chosen can be seen at once.
        let scroll = if let What::Pick { which, .. } = what { self.choices(which).1 as f32 * 38.0 - 148.0 } else { 0.0 };
        self.cards.push(Card { what, layer, area: Rect::default(), spots: vec![], scroll, high: 0.0 });
        let n = self.cards.len() - 1;
        self.draw_card(n);
        let c = &self.cards[n];
        let grow = if from.is_some() && !matches!(c.what, What::Tune) { 0.6 } else { 0.95 };
        let from = from.unwrap_or(if matches!(c.what, What::Settings) { (c.area.right(), c.area.y) } else { (c.area.cx(), c.area.cy()) });
        if self.live && matches!(c.what, What::Buttons | What::Keys | What::Tones | What::Teach) && n > 0 {
            // A page comes from the side.
            if let Ok(v) = c.layer.visual.cast::<Visual>() {
                self.slide(&v, c.layer.placed(), (64.0, 0.0), false, 380);
                self.fade(&v, Some(0.0), 1.0, 150);
            }
        } else if self.live {
            let at = ((from.0 - c.area.x).clamp(0.0, c.area.w), (from.1 - c.area.y).clamp(0.0, c.area.h));
            let _ = self.rise(&c.layer, (at.0 * self.scale(), at.1 * self.scale()), grow);
        }
        self.over = None;
        self.dirty = true;
    }
    fn rise(&self, l: &Layer, from: (f32, f32), small: f32) -> Win<()> {
        let c = &self.gfx.compositor;
        let soft = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.22, Y: 1.0 }, Vector2 { X: 0.36, Y: 1.0 })?;
        let time = |ms: i64| TimeSpan { Duration: ms * 10_000 };
        let light = c.CreateScalarKeyFrameAnimation()?;
        light.InsertKeyFrame(0.0, 0.0)?;
        light.InsertKeyFrame(1.0, 1.0)?;
        light.SetDuration(time(160))?;
        let v: CompositionObject = l.visual.cast()?;
        v.StartAnimation(h!("Opacity"), &light)?;
        l.visual.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        let wide = c.CreateVector3KeyFrameAnimation()?;
        wide.InsertKeyFrame(0.0, Vector3 { X: small, Y: small, Z: 1.0 })?;
        wide.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 }, &soft)?;
        wide.SetDuration(time(340))?;
        v.StartAnimation(h!("Scale"), &wide)?;
        Ok(())
    }
    pub(super) fn close(&mut self) {
        let Some(c) = self.cards.pop() else { return };
        if matches!(c.what, What::Finder | What::Chrome) {
            self.library.closed(c.is_chrome());
        }
        if matches!(c.what, What::Teach) {
            self.lesson(None);
        }
        if let Ok(v) = c.layer.visual.cast::<Visual>() {
            let k = self.scale();
            if matches!(c.what, What::Buttons | What::Keys | What::Tones | What::Teach) && !self.cards.is_empty() {
                self.slide(&v, c.layer.placed(), (64.0, 0.0), true, 260);
            } else {
                self.grow(&v, (c.area.w * k, c.area.h * k), 1.0, 0.95, 260);
            }
            self.fade(&v, None, 0.0, 120);
        }
        self.leaving.push((c.layer, Instant::now() + Duration::from_millis(130)));
        self.over = None;
        (self.dirty, self.fresh) = (true, true);
    }
    pub(super) fn close_all(&mut self) {
        while !self.cards.is_empty() {
            self.close();
        }
    }
    /// Those that have faded away are let go.
    pub(super) fn sweep(&mut self) {
        let (gone, still): (Vec<_>, Vec<_>) = std::mem::take(&mut self.leaving).into_iter().partition(|l| l.1 <= Instant::now());
        self.leaving = still;
        for (l, _) in gone {
            let _ = self.glass.above.Children().and_then(|c| c.Remove(&l.visual));
        }
    }
    pub(super) fn draw_cards(&mut self) {
        (self.fresh, self.moving) = (false, Default::default());
        self.alive.set(self.alive.get() & !(1 << CARDS));
        for n in 0..self.cards.len() {
            self.draw_card(n);
        }
    }
    fn draw_card(&mut self, n: usize) {
        let mut c = self.cards.remove(n);
        let thumb = match &c.what {
            What::Song { path, .. } => self.picture(&path.clone(), 72),
            What::Share { path, .. } => self.picture(&path.clone(), 480),
            What::Details { path, .. } => self.picture(&path.clone(), 256),
            _ => None,
        };
        self.part.set(CARDS);
        (c.area, c.high) = self.room(&c.what);
        c.scroll = c.scroll.clamp(0.0, (c.high - c.area.h).max(0.0));
        if c.has_top() || c.is_news() || c.is_singer() {
            // It grows with what is on it.
            let go = |k: u8, to: f32| self.glide(Go::Card(n, k), to, to, 75.0);
            let a = c.area;
            c.area = rect(go(1, a.x), go(2, a.y), go(3, a.w), go(4, a.h));
        }
        let scroll = self.glide(Go::Card(n, 0), c.scroll, c.scroll, 62.0);
        let covers = if c.is_chrome() { self.chrome_covers(scroll, c.area.h) } else { HashMap::new() };
        let past = if matches!(c.what, What::Year) { self.year_covers() } else { vec![] };
        let own = if matches!(c.what, What::Tune) { self.tune_covers() } else { HashMap::new() };
        let sung = match c.what {
            What::Singer => self.singer_covers(),
            What::Home => self.home_covers(),
            _ => vec![],
        };
        let (scale, p, a, mut spots) = (self.scale(), self.palette, c.area, vec![]);
        let round = match c.what {
            What::Settings | What::Buttons | What::Keys | What::Tones | What::Teach | What::Finder | What::Chrome | What::Tune | What::Singer | What::Home => 24.0,
            What::Song { .. } | What::Queue { .. } | What::Outs { .. } | What::Shelves { .. } | What::Into { .. } | What::Words { .. } => 14.0,
            _ => 16.0,
        };
        let me = &*self;
        let done = c.layer.paint(a.w, a.h, scale, |g| {
            let all = rect(0.0, 0.0, a.w, a.h);
            let back = match (&c.what, me.dark) {
                (What::Pick { .. }, true) => rgb(0x2c2c30),
                (What::Pick { .. }, _) => rgb(0xfbfbfd),
                (_, true) => p.solid.mix(p.text, 0.035),
                _ => rgb(0xf0f0f5),
            };
            g.fill(all, round, back);
            g.stroke(all, round, 1.0, if me.dark { p.rim } else { Color::BLACK.alpha(0.12) });
            let y = -scroll;
            match &c.what {
                What::Settings => me.draw_groups(g, a, y, "Settings", &me.settings(), &mut spots),
                What::Buttons => me.draw_groups(g, a, y, "Buttons", &me.buttons(), &mut spots),
                What::Keys => me.draw_keys(g, a, y, &mut spots),
                What::Song { path, sure, .. } => me.draw_menu(g, a, y, Some(path), thumb.as_deref(), &me.song_menu(path, *sure), &mut spots),
                What::Queue { .. } => me.draw_menu(g, a, y, None, None, &me.queue_menu(), &mut spots),
                What::Details { path, rows } => me.draw_details(g, a, y, path, rows, thumb.as_deref(), &mut spots),
                What::Rename { path, known, fields, on } => me.draw_rename(g, a, (web::of(path).is_some(), *known), fields, *on, &mut spots),
                What::Outs { .. } => me.draw_menu(g, a, y, None, None, &me.outs_menu(), &mut spots),
                What::Tones => me.draw_tones(g, a, y, &mut spots),
                What::Teach => me.draw_teach(g, a, y, &mut spots),
                What::Phone => me.draw_phone(g, a, y, &mut spots),
                What::Words { line, .. } => me.draw_menu(g, a, y, None, None, &me.words_menu(*line), &mut spots),
                What::Share { path, first, count } => me.draw_share(g, a, (path, *first, *count), thumb.as_deref(), &mut spots),
                What::Mates => me.draw_mates(g, a, &mut spots),
                What::Year => me.draw_year(g, a, &past, &mut spots),
                What::Clear => me.draw_clear(g, a, None, &mut spots),
                What::Drop(n) => me.draw_clear(g, a, Some(*n), &mut spots),
                What::Shelves { .. } => me.draw_menu(g, a, y, None, None, &me.shelves_menu(), &mut spots),
                What::Into { path, .. } => me.draw_menu(g, a, y, None, None, &me.menu_into(path), &mut spots),
                What::Name { list, field, .. } => me.draw_naming(g, a, *list, field, &mut spots),
                What::Report { text, fell } => me.draw_report(g, a, y, text, *fell, &mut spots),
                What::News => me.draw_news(g, a, y, &mut spots),
                What::Finder => me.draw_finder(g, a, y, &mut spots),
                What::Chrome => me.draw_chrome(g, a, y, &covers, &mut spots),
                What::Tune => me.draw_tunes(g, a, y, &own, &mut spots),
                What::Singer => me.draw_singer(g, a, y, &sung, &mut spots),
                What::Home => me.draw_home(g, a, y, &sung, &mut spots),
                What::Pick { which, .. } => me.draw_pick(g, a, y, *which, &mut spots),
            }
        });
        if let Err(e) = done {
            eprintln!("Cannot draw a card {e}");
        }
        let _ = c.layer.place(at(a.x, a.y, scale));
        c.spots = spots.into_iter().map(|(r, s): (Rect, Spot)| (r.offset(a.x, a.y), s)).collect();
        self.cards.insert(n, c);
    }
    /// Where a card lies, and how high all of it is.
    fn room(&self, what: &What) -> (Rect, f32) {
        let (w, h) = self.size();
        let middle = |wide: f32, high: f32| {
            let (wide, view) = (wide.min(w - 32.0), high.min(h - 32.0));
            (rect((w - wide) / 2.0, (h - view) / 2.0, wide, view), high)
        };
        // Beside the pointer, within the window.
        let near = |(x, y): (f32, f32), wide: f32, high: f32| {
            let view = high.min(h - 16.0);
            let left = if x + wide + 8.0 > w { (x - wide).min(w - wide - 8.0) } else { x };
            (rect(left.max(8.0), y.min(h - view - 8.0).max(8.0), wide, view), high)
        };
        // A page of the settings is as large as they are, or they would look out from under it.
        let under = self.cards.first().filter(|c| c.is_settings() && !matches!(what, What::Settings)).map_or(0.0, |c| c.area.h);
        let panel = |high: f32| {
            let (wide, view) = (384f32.min(w - 32.0), high.max(under).min(h - self.unit() - 48.0));
            (rect(w - 16.0 - wide, self.unit() + 24.0, wide, view), high)
        };
        let wide = 384f32.min(w - 32.0);
        match what {
            What::Settings => panel(self.groups_high(&self.settings(), wide)),
            What::Buttons => panel(self.groups_high(&self.buttons(), wide)),
            What::Keys => panel(TOP + KEYS.len() as f32 * 40.0 + 16.0),
            What::Song { path, at, sure } => near(*at, 236.0, 12.0 + 52.0 + 42.0 + menu_high(&self.song_menu(path, *sure))),
            What::Queue { at } => near(*at, 236.0, 12.0 + menu_high(&self.queue_menu())),
            What::Details { rows, .. } => middle(380.0, 16.0 + 38.0 + 100.0 + self.facts_high(rows, 380f32.min(w - 32.0)) + 32.0 + 44.0),
            What::Rename { .. } => middle(380.0, 16.0 + 40.0 + 2.0 * 74.0 + 36.0 + 18.0),
            What::Outs { at } => near(*at, 272.0, 12.0 + menu_high(&self.outs_menu())),
            What::Tones => panel(self.tones_high(wide)),
            What::Teach => panel(self.teach_high(wide)),
            What::Phone => middle(320.0, self.phone_high(320f32.min(w - 32.0)).1),
            What::Words { at, line } => near(*at, 236.0, self.words_menu_high(*line)),
            What::Share { .. } => middle(340.0, self.share_high()),
            What::Mates => middle(380.0, self.mates_high(380f32.min(w - 32.0)).1),
            What::Year => middle(((self.year_high() - 118.0) * 0.8 + 32.0).max(340.0), self.year_high()),
            What::Clear | What::Drop(_) => middle(320.0, 158.0),
            What::Shelves { at } => near(*at, 268.0, 12.0 + menu_high(&self.shelves_menu())),
            What::Into { path, at } => near(*at, 236.0, 12.0 + menu_high(&self.menu_into(path))),
            What::Name { .. } => middle(340.0, 168.0),
            What::Report { text, .. } => {
                let (told, text) = self.report_high(text, 460f32.min(w - 32.0));
                let all = 64.0 + told + text + 66.0;
                let (r, _) = middle(460.0, all.min(440.0));
                (r, all)
            }
            What::Finder => middle(400.0, self.finder_high()),
            What::Chrome => middle(420.0, self.chrome_high()),
            What::Singer => {
                let (wide, high) = self.singer_room();
                middle(wide, high)
            }
            What::Home => {
                let (wide, high) = self.home_room();
                middle(wide, high)
            }
            What::Tune => self.tunes_room(),
            What::News => {
                let (text, notes) = self.news_high(340f32.min(w - 32.0));
                middle(340.0, 52.0 + text + notes + 72.0)
            }
            What::Pick { which, by } => {
                let high = self.choices(*which).0.len() as f32 * 38.0 + 10.0;
                // Times are many.
                let view = if high > 500.0 { 333.0 } else { high };
                let below = by.bottom() + 4.0 + view <= h - 12.0;
                let y = if below { by.bottom() + 4.0 } else { (by.y - 4.0 - view).max(12.0) };
                let x = (w - 12.0).min(by.right() + 6.0) - 208.0;
                (rect(x.max(12.0), y, 208.0, view.min(h - 24.0)), high)
            }
        }
    }

    // The settings.
    fn settings(&self) -> Vec<Group> {
        let switch = |tile, color, label: &str, name: &'static str, on| Cell { tile, color, label: label.into(), kind: Kind::Switch(name, on), act: Some(Do::Toggle(name)) };
        let value = |tile, color, label: &str, which| {
            let (all, on) = self.choices(which);
            Cell { tile, color, label: label.into(), kind: Kind::Value(all[on].clone()), act: Some(Do::Ask(which)) }
        };
        let go = |tile, color, label: &str, act| Cell { tile, color, label: label.into(), kind: Kind::Go, act: Some(act) };
        let on = |name, usual| self.prefs.on(name, usual);
        let left = self.sleep.map(|t| {
            let s = t.saturating_duration_since(Instant::now()).as_secs();
            if s > 60 {
                format!(" · {} min left", s.div_ceil(60))
            } else {
                format!(" · {s} s left")
            }
        });
        let mut sleep = value("tile-moon", 0x5e5ce6, "Sleep timer", Which::Sleep);
        sleep.label += &left.unwrap_or_default();
        let mut mornings = vec![value("tile-sun", 0xffb800, "Wake up with music", Which::Dawn)];
        mornings.extend((self.dawns().1 > 0).then(|| value("tile-bell", 0xff9500, "Days", Which::Days)));
        let equal = Cell { tile: "motion", color: 0xaf52de, label: "Equalizer".into(), kind: Kind::State(self.tone_name().into()), act: Some(Do::Tones) };
        vec![
            Group {
                title: "Playback",
                cells: vec![Some(switch("tile-blend", 0xff375f, "Blend songs", "blend", on("blend", true))), on("blend", true).then(|| switch("motion", 0x0a84ff, "Mix on the beat", "dj", on("dj", true))), Some(switch("tile-loud", 0xff9500, "Same loudness", "level", on("level", true))), Some(equal), Some(sleep)].into_iter().flatten().collect(),
                note: "On the beat, the next song comes in with a bar of the one before, and is as fast as that at first. That works if both have a clear beat and are about equally fast; the others are blended as usual. Recitations are never blended. Same loudness works for files, not for songs from YouTube.",
            },
            Group {
                title: "Morning",
                cells: mornings,
                note: "Plays your queue at that time and gets louder over a minute. Rusty Music has to be running then, also closed beside the clock. If the PC sleeps, Windows wakes it, unless its power settings forbid that; a PC that is shut down stays off.",
            },
            Group {
                title: "Appearance",
                cells: [
                    Some(Cell { tile: "tile-sun", color: 0x0a84ff, label: "Theme".into(), kind: Kind::Modes, act: None }),
                    Some(switch("image", 0x34c759, "Color from the cover", "coverHue", on("coverHue", true))),
                    Some(Cell { tile: "tile-brush", color: 0xbf5af2, label: if on("coverHue", true) { "Without a cover" } else { "Accent color" }.into(), kind: Kind::Hues, act: None }),
                    self.glass.frosted.then(|| value("tile-drop", 0x32ade6, "Glass", Which::Glass)),
                    Some(switch("tile-record", 0xff6b35, "3D record in the window", "vinyl", on("vinyl", true))),
                    Some(switch("motion", 0x30b0c7, "Reduce motion", "calm", on("calm", false))),
                ]
                .into_iter()
                .flatten()
                .collect(),
                note: "",
            },
            Group {
                title: "Lyrics",
                cells: vec![value("tile-words", 0xff375f, "Moving words", Which::Sway), value("tile-letters", 0x0a84ff, "Translation", Which::Tongue), switch("tile-sun", 0xff9500, "Light behind the words", "wordLight", on("wordLight", true))],
                note: "Words jump as high as the voice is loud, in the colours of the cover. Click a word to play the song from there. For a translation under each line, the lyrics are sent to Google Translate, once for each song.",
            },
            Group {
                title: "Desktop",
                cells: {
                    let (desk, over) = (on("desk", true), on("deskOver", false));
                    let mut all = vec![switch("tile-record", 0xff6b35, "Show on desktop", "desk", desk)];
                    // What only matters for what is switched on.
                    all.extend(desk.then(|| switch("tile-cube", 0xaf52de, "Record in 3D", "deskDeep", on("deskDeep", true))));
                    all.extend(desk.then(|| switch("tile-layers", 0x5e5ce6, "Show over windows", "deskOver", over)));
                    all.extend((desk && over).then(|| switch("tile-hand", 0x30b0c7, "Controls over windows", "deskHands", on("deskHands", true))));
                    all.extend((desk && self.put_at("deskAt").is_some()).then(|| go("move", 0xff9500, "Put the record back", Do::DeskHome)));
                    all
                },
                note: "A record on the wallpaper, behind your windows. Carry it anywhere by the ring around it, or by the arrows that appear beside its buttons; a double-click there sends it back into its corner. Put the needle on to play and take it off to pause, turn the record to another part of the song, double-click to keep a moment, and scroll to flick through what you played last. Over windows it keeps clear of their buttons to close, maximize and minimize; without controls every click goes through it.",
            },
            Group {
                title: "Mini player",
                cells: vec![switch("tile-screen", 0x34c759, "Show above all windows", "mini", on("mini", false))],
                note: "A small strip with the cover, the line that is sung and the buttons. Carry it anywhere; click the cover for the large window. It hides while a film or a game fills the screen. The key I shows and hides it.",
            },
            Group {
                title: "Search on the desktop",
                cells: {
                    let bar = on("bar", true);
                    let mut all = vec![switch("searchIcon", 0x007aff, "Glass search bar", "bar", bar)];
                    if bar {
                        all.extend([value("tile-letters", 0x8e8e93, "Size", Which::BarSize), value("tile-drop", 0x32ade6, "Glass", Which::BarLook), value("tile-grid", 0x5856d6, "Place", Which::BarPlace)]);
                        all.extend(self.put_at("barAt").is_some().then(|| go("move", 0xff9500, "Put the bar back", Do::BarHome)));
                    }
                    all
                },
                note: "Looks like a part of the wallpaper, behind your windows. Click it and write, and it grows into a card with songs, artists, albums and playlists; Enter plays the first song, Esc closes it. Drag it to any other place.",
            },
            Group {
                title: "Online",
                cells: {
                    let mut all = vec![switch("image", 0x34c759, "Find covers", "online", on("online", true)), switch("tile-words", 0xffb800, "Find lyrics", "words", on("words", true)), switch("heart", 0xff2d55, "Likes and plays", "counts", on("counts", true))];
                    all.extend(listen::key(&self.dir).map(|_| {
                        let state = if listen::person(&self.dir).is_some() { "Connected" } else { "Connect" };
                        Cell { tile: "ear", color: 0x5856d6, label: "Know songs by their sound".into(), kind: Kind::State(state.into()), act: Some(Do::Ear) }
                    }));
                    all.extend(self.writes.then(|| switch("tile-scribe", 0xaf52de, "Write missing lyrics (AI)", "scribe", on("scribe", true))));
                    all
                },
                note: "Covers send the names of songs without one to Deezer and YouTube. Lyrics send the artist and title of the songs you play to LRCLIB and YouTube Music, and Arabic ones to Deezer for their other spelling. Likes and plays ask YouTube about the song that plays; the name of a file is only sent if covers may be found too. The search sends what you write, also while you write it, to YouTube Music, and to YouTube if little is found there. What you looked for lately stays on this PC.",
            },
            Group {
                title: "Songs from the web",
                cells: vec![
                    switch("offline", 0x5ac8fa, "Download played songs", "offline", on("offline", false)),
                    switch("heart", 0xff2d55, "Download favourites", "keeps", on("keeps", false)),
                    value("tile-layers", 0x8e8e93, "Room for them", Which::Space),
                    Cell { tile: "chart", color: 0x34c759, label: "Used".into(), kind: Kind::Says(format!("{:.0} MB", self.keeper.size() as f64 / 1e6)), act: None },
                ],
                note: "Downloaded songs play without the internet and begin at once. They need about 1 MB a minute, stay in Rusty Music, and are for your own ears only. The arrow beside a song in the queue downloads just that one; a tick says that it is here. A right click removes it again. When the room is full, those you have not heard for the longest time go first; favourites stay.",
            },
            Group {
                title: "For you",
                cells: vec![switch("tile-grid", 0x5856d6, "Start with the home page", "home", on("home", true)), switch("tile-star", 0xff2d92, "Suggest songs", "suggest", on("suggest", true)), switch("chart", 0x5e5ce6, "Remember listening time", "diary", on("diary", true)), go("tile-star", 0xff9500, "Your year in music", Do::Years)],
                note: "The home page opens with a click on the name of the player too. It asks YouTube Music about the artists you hear most, and once a day about those you follow. Mixes ask it for songs that suit a mood, and for some that go with yours. Suggestions count on this PC what you play, for this and for the lists “Most played” and “Not heard for a month”. Point at the record on the desktop, and three songs that could come next appear around it. If the queue has too few, the name of the song that plays is sent to YouTube Music for more. Listening time is kept for each day on this PC only, for a look back at your year. Switching either off forgets it.",
            },
            Group {
                title: "Together",
                cells: vec![Cell { tile: "tile-mates", color: 0xff2d55, label: "Listen together".into(), kind: Kind::State(self.mates_state()), act: Some(Do::Mates) }],
                note: "Hear the same as a friend somewhere else, at the same moment. Only the names of songs and where they are in them are sent, not the music, and only while you do this. They are encrypted: only who has your invitation can read them, not the public servers (EMQX and HiveMQ) that pass them on. For a file of yours, the same song is looked for at YouTube, so that your friend can hear it.",
            },
            Group {
                title: "Friends",
                cells: crate::discord::number(&self.dir).map(|_| switch("tile-mates", 0x5865f2, "Show the song in Discord", "discord", on("discord", false))).into_iter().collect(),
                note: "While a song plays, your friends see its name, its artist and its cover beside your name there. Discord has to be open on this PC.",
            },
            Group {
                title: "Phone",
                cells: {
                    let mut all = vec![switch("phone", 0x34c759, "Phone remote", "phone", on("phone", false))];
                    all.extend(on("phone", false).then(|| go("tile-grid", 0x5856d6, "Show the code", Do::Phone)));
                    all
                },
                note: "Your phone becomes a remote with covers, lyrics, playlists, the search and these settings, in its browser. It works in your own network only, and only for phones that scanned the code. Use it at home: in a foreign Wi-Fi others could listen in.",
            },
            Group {
                title: "Voice",
                cells: {
                    let mut all = vec![switch("mic", 0xff375f, "Rusty, next", "call", on("call", false))];
                    all.extend(on("call", false).then(|| Cell { tile: "tile-loud", color: 0x5e5ce6, label: "Listens".into(), kind: Kind::Says(self.calls_state()), act: None }));
                    let known = match self.calls.knows() {
                        0 => "New".into(),
                        n => format!("{n} words"),
                    };
                    all.extend(on("call", false).then(|| Cell { tile: "tile-star", color: 0x34c759, label: "Teach it your voice".into(), kind: Kind::State(known), act: Some(Do::Voice) }));
                    all.extend(on("call", false).then(|| switch("tile-layers", 0xff9f0a, "Keep learning", "learns", on("learns", true))));
                    all.extend(on("call", false).then(|| switch("music", 0x0a84ff, "Rusty, play…", "named", on("named", false))));
                    all.extend((on("call", false) && on("named", false)).then(|| Cell { tile: "tile-words", color: 0x5ac8fa, label: "Model for names".into(), kind: Kind::Says(self.names_state()), act: None }));
                    all
                },
                note: "Say “Rusty” and then: next, go back, pause, play, louder, quieter, volume fifty, mute, shuffle, repeat this song, start again, I love this song, what song is this, show the lyrics, more like this, or sleep in twenty minutes. In Arabic: رستي التالي، السابق، توقف، تشغيل، ارفع الصوت، اخفض الصوت. If it does not understand you, teach it your voice; with “Keep learning” it also remembers how you said what it understood, so it gets better by itself. While this is on, the microphone is used all the time, but only on this PC: no sound is kept, and nothing is sent. The first time, 9 MB are fetched for it.\n\nWith “Rusty, play…” you can also say what to play: “Rusty, play Fairuz”, or رستي شغل فيروز. After an artist more songs follow, like a radio. Arabic is understood better too, also “رستي وقف بعد عشرين دقيقة”. Your own songs come first; for anything else, the name is looked for at YouTube Music, like one you write into the search. It needs a larger model, 292 MB to fetch once, and about 700 MB of memory for a moment while it writes down what was said.",
            },
            Group {
                title: "Music",
                cells: {
                    let mut all = vec![go("openTop", 0xfa2d48, "Add files…", Do::Files), go("folder", 0xff9500, "Add a folder…", Do::Folder), go("searchIcon", 0x007aff, "Songs on this PC", Do::Get(Get::Search))];
                    all.extend(self.chrome.then(|| go("web", 0x30d158, "Music from Chrome", Do::Get(Get::Chrome))));
                    all
                },
                note: "",
            },
            Group {
                title: "Toolbar",
                cells: vec![value("tile-letters", 0x8e8e93, "Button size", Which::Size), switch("music", 0xfa2d48, "Search bar", "pill", on("pill", true)), switch("speaker", 0x34c759, "Headphones and speakers", "outs", on("outs", true)), go("tile-grid", 0x5856d6, "Buttons", Do::Buttons)],
                note: "",
            },
            Group {
                title: "Program",
                cells: vec![
                    go("tile-pin", 0x0a84ff, "Pin to taskbar", Do::Pin),
                    switch("tile-stays", 0xff9500, "Keep playing when closed", "stays", on("stays", true)),
                    switch("tile-battery", 0x34c759, "Save power on battery", "spares", on("spares", true)),
                    switch("tile-bell", 0xff3b30, "Update automatically", "updates", on("updates", true)),
                    Cell { tile: "tile-update", color: 0x34c759, label: "Check for updates".into(), kind: Kind::State(self.news.state.clone()), act: Some(Do::News) },
                    go("info", 0x8e8e93, "Report a problem", Do::Report),
                ],
                note: "Closed, the player goes on beside the clock; right-click its icon to quit. It asks GitHub for a new version when it opens and every six hours, and changes to it once nothing plays.",
            },
            Group {
                title: "",
                cells: vec![go("tile-keys", 0x636366, "Keyboard shortcuts", Do::Keys), Cell { tile: "", color: 0, label: "Reset toolbar and glass".into(), kind: Kind::Bad, act: Some(Do::Reset) }],
                note: "",
            },
        ]
        .into_iter()
        .filter(|g: &Group| !g.cells.is_empty())
        .collect()
    }
    fn buttons(&self) -> Vec<Group> {
        let cells = self.order().into_iter().enumerate().map(|(n, i)| Cell { tile: "", color: 0, label: TOOLS[i].1.into(), kind: Kind::Place(n), act: Some(Do::Show(i)) }).collect();
        vec![Group { title: "", cells, note: "The arrows change the order in the toolbar." }]
    }
    /// What there is to choose from, and what is chosen.
    fn choices(&self, which: Which) -> (Vec<String>, usize) {
        let own = |all: &[&str]| all.iter().map(|s| s.to_string()).collect();
        match which {
            Which::Sleep => (own(&SLEEP.map(|s| s.0)), self.sleep_kind),
            Which::Dawn => self.dawns(),
            Which::Days => self.dawn_days(),
            Which::Glass => (own(&["Frosted", "Clear", "Solid"]), self.glass()),
            Which::Sway => (own(&["Off", "Soft", "Strong"]), self.sways()),
            Which::Size => (own(&["Compact", "Regular", "Large"]), (self.prefs.number("size", 1.0) as usize).min(2)),
            Which::BarSize => (own(&["Small", "Regular", "Wide"]), self.bar_choice("barSize", 1)),
            Which::BarLook => (own(&["Frosted", "Clear", "Tinted"]), self.bar_choice("barLook", 0)),
            Which::BarPlace => (own(&["Top", "Middle", "Bottom"]), self.bar_choice("barPlace", 0)),
            Which::Tongue => (own(&crate::tongue::ALL.map(|t| t.0)), self.tongue()),
            Which::Space => (own(&home::ROOMS.map(|r| r.0)), (self.prefs.number("space", 0.0) as usize).min(home::ROOMS.len() - 1)),
            Which::Person => (self.library.people.iter().map(|p| p.1.clone()).collect(), self.library.people.iter().position(|p| p.0 == self.library.who).unwrap_or(0)),
        }
    }
    fn note_high(&self, note: &str, wide: f32) -> f32 {
        if note.is_empty() {
            0.0
        } else {
            self.gfx.shared.measure(note, 12.0, 400, Some(wide - 56.0)).1 + 7.0
        }
    }
    fn groups_high(&self, all: &[Group], wide: f32) -> f32 {
        let each = |g: &Group| if g.title.is_empty() { 0.0 } else { 23.0 } + g.cells.len() as f32 * CELL + self.note_high(g.note, wide) + 20.0;
        TOP + 12.0 + all.iter().map(each).sum::<f32>() - 4.0
    }
    pub(super) fn cell_colors(&self) -> (Color, Color, Color) {
        if self.dark {
            (Color::WHITE.alpha(0.078), Color::WHITE.alpha(0.14), Color::WHITE.alpha(0.1))
        } else {
            (Color::WHITE, rgb(0xe4e4ea), Color::BLACK.alpha(0.1))
        }
    }
    pub(super) fn hot(&self, what: Do) -> bool {
        self.over == Some(Spot::Do(what))
    }
    pub(super) fn draw_top(&self, g: &Painter, a: Rect, title: &str, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        g.text(title, rect(0.0, 0.0, a.w, TOP), style(16.0, 600, p.text).middle());
        g.fill(rect(0.0, TOP - 1.0, a.w, 1.0), 0.0, self.cell_colors().2);
        let done = rect(a.w - 68.0, 10.0, 56.0, 32.0);
        let faint = |on: bool| p.accent.alpha(if on { 0.7 } else { 1.0 });
        if title == "Buttons" {
            let back = rect(8.0, 10.0, 92.0, 32.0);
            g.icon("tile-back", rect(back.x, back.cy() - 9.0, 18.0, 18.0), faint(self.hot(Do::Done)), false);
            g.text("Settings", rect(back.x + 20.0, back.y, 72.0, 32.0), style(15.0, 400, faint(self.hot(Do::Done))));
            spots.push((back, Spot::Do(Do::Done)));
        } else {
            g.text("Done", done, style(15.0, 600, faint(self.hot(Do::Done))).middle());
            spots.push((done, Spot::Do(Do::Done)));
        }
    }
    fn draw_groups(&self, g: &mut Painter, a: Rect, scroll: f32, title: &str, all: &[Group], spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        let (cell, press, split) = self.cell_colors();
        g.clip(rect(1.0, TOP, a.w - 2.0, a.h - TOP - 1.0));
        let mut y = scroll + TOP + 12.0;
        for group in all {
            if !group.title.is_empty() {
                g.text(group.title, rect(28.0, y, a.w - 56.0, 17.0), style(12.5, 500, p.dim));
                y += 23.0;
            }
            let box_ = rect(14.0, y, a.w - 28.0, group.cells.len() as f32 * CELL);
            g.fill(box_, 14.0, cell);
            for (i, c) in group.cells.iter().enumerate() {
                let r = rect(box_.x, y + i as f32 * CELL, box_.w, CELL);
                let warm = c.act.filter(|_| matches!(c.kind, Kind::Go | Kind::Value(_) | Kind::State(_) | Kind::Bad)).map_or(0.0, |d| self.warm(Spot::Do(d)));
                if warm > 0.0 {
                    // The corners of the group stay round.
                    g.clip(r);
                    let (up, down) = (if i == 0 { 0.0 } else { 14.0 }, if i + 1 == group.cells.len() { 0.0 } else { 14.0 });
                    g.fill(rect(r.x, r.y - up, r.w, r.h + up + down), 14.0, press.alpha(press.a * warm));
                    g.unclip();
                }
                if i > 0 {
                    let x = if c.tile.is_empty() { 14.0 } else { 52.0 };
                    g.fill(rect(r.x + x, r.y, r.w - x, 1.0), 0.0, split);
                }
                if let Some(d) = c.act {
                    spots.push((r, Spot::Do(d)));
                }
                self.draw_cell(g, r, c, spots);
            }
            y = box_.bottom();
            if !group.note.is_empty() {
                let high = self.note_high(group.note, a.w);
                g.text(group.note, rect(28.0, y + 7.0, a.w - 56.0, high), TextStyle { wrap: true, ..style(12.0, 400, p.dim) });
                y += high;
            }
            y += 20.0;
        }
        g.unclip();
        self.draw_top(g, a, title, spots);
    }
    fn draw_cell(&self, g: &Painter, r: Rect, c: &Cell, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        let mut x = r.x + 14.0;
        if !c.tile.is_empty() {
            let t = rect(r.x + 12.0, r.cy() - 14.0, 28.0, 28.0);
            let col = rgb(c.color);
            g.fill_gradient(t, 7.0, &[(0.0, col.mix(Color::WHITE, 0.16)), (1.0, col)], false);
            g.icon(c.tile, t.center(17.0, 17.0), Color::WHITE, false);
            x = t.right() + 12.0;
        }
        let end = r.right() - 14.0;
        let mut right;
        match &c.kind {
            Kind::Switch(name, on) => {
                right = end - 48.0;
                self.switch(g, right, r.cy(), name, *on);
            }
            Kind::Place(n) => {
                let Some(Do::Show(i)) = c.act else { return };
                right = end - 48.0;
                self.switch(g, right, r.cy(), TOOLS[i].0, !self.hidden(i));
                for (k, icon, act, may) in [(1.0, "down", Do::Down(*n), n + 1 < TOOLS.len()), (2.0, "up", Do::Up(*n), *n > 0)] {
                    let b = rect(right - 8.0 - k * 32.0, r.cy() - 15.0, 30.0, 30.0);
                    let press = self.cell_colors().1;
                    g.fill(b, 15.0, press.alpha(press.a * self.warm(Spot::Do(act))));
                    g.icon(icon, b.center(18.0, 18.0), p.accent.alpha(if may { 1.0 } else { 0.35 }), false);
                    if may {
                        spots.push((b, Spot::Do(act)));
                    }
                }
                right -= 76.0;
            }
            Kind::Value(v) => {
                g.icon("tile-choose", rect(end - 12.0, r.cy() - 8.0, 16.0, 16.0), rgb(0x8e8e93), false);
                let wide = g.measure(v, 14.5, 400) + 2.0;
                right = end - 17.0 - wide;
                g.text(v, rect(right, r.y, wide, r.h), style(14.5, 400, p.dim).right());
            }
            Kind::Modes => {
                let names = ["Light", "Dark", "Auto"];
                let each = 52.0;
                let all = rect(end - 3.0 * each - 4.0, r.cy() - 15.0, 3.0 * each + 4.0, 30.0);
                g.fill(all, 9.0, rgb(0x787880).alpha(0.24));
                let first = rect(all.x + 2.0, all.y + 2.0, each, 26.0);
                self.pill(g, first.offset(self.glide(Go::Mode, self.mode() as f32, self.mode() as f32, 60.0) * each, 0.0));
                for (i, name) in names.into_iter().enumerate() {
                    let b = first.offset(i as f32 * each, 0.0);
                    let on = self.mode() == i;
                    g.text(name, b, style(13.0, if on { 600 } else { 400 }, p.text).middle());
                    spots.push((b, Spot::Do(Do::Mode(i))));
                }
                right = all.x;
            }
            Kind::Hues => {
                for (i, hue) in HUES.into_iter().enumerate() {
                    let x = end - 12.0 - (HUES.len() - 1 - i) as f32 * 34.0;
                    let col = Palette::new(self.dark, rgb(hue), 0.62).accent;
                    let on = self.lit(Spot::Do(Do::Hue(i)), self.prefs.number("hue", 0.0) as usize == i);
                    let ring = 12.0 + 4.0 * on;
                    g.stroke(rect(x - ring, r.cy() - ring, 2.0 * ring, 2.0 * ring), ring, 2.0, col.alpha(on));
                    g.circle(x, r.cy(), 12.0, col);
                    spots.push((rect(x - 17.0, r.cy() - 17.0, 34.0, 34.0), Spot::Do(Do::Hue(i))));
                }
                right = end - 100.0;
            }
            Kind::Go | Kind::State(_) => {
                g.icon("tile-go", rect(end - 13.0, r.cy() - 8.0, 16.0, 16.0), p.dim.alpha(p.dim.a * 0.7), false);
                right = end - 16.0;
                if let Kind::State(s) = &c.kind {
                    let wide = g.measure(s, 13.0, 400) + 2.0;
                    right -= wide;
                    g.text(s, rect(right, r.y, wide, r.h), style(13.0, 400, p.dim).right());
                }
            }
            Kind::Says(s) => {
                let wide = g.measure(s, 13.0, 400).min(end - x - 80.0) + 2.0;
                right = end - wide;
                g.text(s, rect(right, r.y, wide, r.h), style(13.0, 400, p.dim).right());
            }
            Kind::Bad => return g.text(&c.label, r, style(14.5, 400, self.bad()).middle()),
        }
        // What is left of a sleep is said in a quieter voice.
        let (label, more) = c.label.split_once(" · ").map_or((c.label.as_str(), String::new()), |(l, m)| (l, format!(" · {m}")));
        g.text(label, rect(x, r.y, right - x - 8.0, r.h), style(14.5, 400, p.text));
        let wide = g.measure(label, 14.5, 400);
        g.text(&more, rect(x + wide, r.y, right - x - wide - 8.0, r.h), style(12.5, 400, p.dim));
    }
    /// What lies behind the one of several that is chosen.
    pub(super) fn pill(&self, g: &Painter, b: Rect) {
        g.fill(b.offset(0.0, 1.0), 7.0, Color::BLACK.alpha(0.14));
        g.fill(b, 7.0, if self.dark { rgb(0x7a7a82) } else { Color::WHITE });
    }
    pub(super) fn bad(&self) -> Color {
        rgb(if self.dark { 0xff6961 } else { 0xd70015 })
    }
    pub(super) fn switch(&self, g: &Painter, x: f32, cy: f32, name: &'static str, on: bool) {
        let goal = on as u8 as f32;
        let k = self.glide(Go::Knob(name), goal, goal, 55.0);
        let back = rgb(0x787880).alpha(0.32).mix(rgb(0x34c759), k);
        g.fill(rect(x, cy - 14.5, 48.0, 29.0), 14.5, back);
        g.circle(x + 14.5 + 19.0 * k, cy + 1.0, 12.8, Color::BLACK.alpha(0.13));
        g.circle(x + 14.5 + 19.0 * k, cy, 12.5, Color::WHITE);
    }
    fn draw_keys(&self, g: &mut Painter, a: Rect, scroll: f32, spots: &mut Vec<(Rect, Spot)>) {
        let (p, (cell, _, split)) = (self.palette, self.cell_colors());
        g.clip(rect(1.0, TOP, a.w - 2.0, a.h - TOP - 1.0));
        let all = rect(14.0, TOP + scroll, a.w - 28.0, KEYS.len() as f32 * 40.0);
        g.fill(all, 14.0, cell);
        for (i, (what, key)) in KEYS.into_iter().enumerate() {
            let r = rect(all.x, all.y + i as f32 * 40.0, all.w, 40.0);
            if i > 0 {
                g.fill(rect(r.x + 14.0, r.y, r.w - 14.0, 1.0), 0.0, split);
            }
            g.text(what, r.inset(14.0, 0.0), style(14.0, 400, p.text));
            let wide = g.measure(key, 13.0, 400) + 18.0;
            let k = rect(r.right() - 12.0 - wide, r.cy() - 13.0, wide, 26.0);
            g.fill(k, 9.0, p.card);
            g.stroke(k, 9.0, 1.0, p.line);
            g.text(key, k, style(13.0, 400, p.text).middle());
        }
        g.unclip();
        self.draw_top(g, a, "Keyboard shortcuts", spots);
    }
    fn draw_pick(&self, g: &mut Painter, a: Rect, scroll: f32, which: Which, spots: &mut Vec<(Rect, Spot)>) {
        let (p, (all, on)) = (self.palette, self.choices(which));
        g.clip(rect(1.0, 1.0, a.w - 2.0, a.h - 2.0));
        let lit = |i: usize| self.hot(Do::Choose(which, i));
        for (i, name) in all.iter().enumerate() {
            let r = rect(5.0, 5.0 + scroll + i as f32 * 38.0, a.w - 10.0, 38.0);
            g.fill(r, 11.0, p.text.alpha(0.13 * self.warm(Spot::Do(Do::Choose(which, i)))));
            if !lit(i) && i > 0 && !lit(i - 1) {
                g.fill(rect(r.x + 36.0, r.y, r.w - 44.0, 1.0), 0.0, p.text.alpha(0.09));
            }
            if i == on {
                g.icon("tick", rect(r.x + 9.0, r.cy() - 9.0, 18.0, 18.0), p.accent, false);
            }
            g.text(name, rect(r.x + 36.0, r.y, r.w - 44.0, r.h), style(14.5, if i == on { 600 } else { 400 }, p.text));
            spots.push((r, Spot::Do(Do::Choose(which, i))));
        }
        g.unclip();
    }

    // The menu of a song.
    fn place_of(&self, path: &Path) -> Option<usize> {
        self.files.iter().position(|t| t.path == path)
    }
    fn song_menu(&self, path: &Path, sure: bool) -> Vec<Option<Item>> {
        let Some(i) = self.place_of(path) else { return vec![] };
        let (t, file) = (&self.files[i], web::of(path).is_none());
        let mut all = self.love_items(i);
        all.push(None);
        if file {
            all.extend([
                item("folder", "Show in folder", Act::Reveal),
                item("openWith", "Open with…", Act::Open),
                None,
                item("copy", "Copy the file", Act::CopyFile),
                item("path", "Copy the path", Act::CopyPath),
            ]);
        } else {
            all.extend([item("web", format!("Open on {}", t.format()), Act::Web)]);
            all.push(if self.keeper.has(path) {
                item("offline", "Remove the download", Act::Drop)
            } else if let Some(part) = self.keeper.comes(path) {
                item("offline", format!("Stop downloading · {:.0} %", part * 100.0), Act::Drop)
            } else {
                item("offline", "Download", Act::Keep)
            });
            all.extend([None, item("path", "Copy the link", Act::CopyPath)]);
        }
        all.extend([item("tile-record", "Start a radio", Act::Radio), item("music", "Copy the name", Act::CopyName), None]);
        if !t.artist.is_empty() {
            all.push(item("person", format!("More from {}", t.artist), Act::More));
        }
        if file {
            if listen::key(&self.dir).is_some() {
                all.push(item("ear", "Listen and identify", Act::Listen));
            }
            all.push(item("web", "Find on YouTube", Act::Web));
        }
        all.push(item("image", "Save the cover…", Act::Cover));
        if online::seen(&self.covers.0, path) {
            all.push(item("remove", "Wrong cover", Act::Wrong));
        }
        if file {
            all.push(item("info", "Details", Act::Details));
        }
        all.extend([None, item("rename", if file { "Rename the file…" } else { "Rename…" }, Act::Rename)]);
        if file {
            all.push(item("trash", if sure { "Click again to be sure" } else { "Move to the recycle bin" }, Act::Recycle).map(|i| Item { bad: true, ..i }));
        }
        all
    }
    fn queue_menu(&self) -> Vec<Option<Item>> {
        if self.shelf != Shelf::Queue {
            return self.shelf_menu();
        }
        let of = |icon, label: &str, act, bad| Some(Item { act, bad, ..Item::new(icon, label, Do::Done) });
        let mut all = vec![of("openTop", "Add files…", Spot::Add, false), of("folder", "Add a folder…", Spot::Folder, false)];
        if self.queued > 0 {
            all.extend([None, of("remove", "Clear the queue…", Spot::Clear, true)]);
        }
        all
    }
    #[allow(clippy::too_many_arguments)]
    fn draw_menu(&self, g: &mut Painter, a: Rect, scroll: f32, path: Option<&Path>, thumb: Option<&Bitmap>, all: &[Option<Item>], spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        g.clip(rect(1.0, 1.0, a.w - 2.0, a.h - 2.0));
        let mut y = 6.0 + scroll;
        let song = path.and_then(|path| self.place_of(path));
        if let Some(i) = song {
            let t = &self.files[i];
            let pic = rect(12.0, y + 5.0, 38.0, 38.0);
            g.fill(pic, 8.0, p.track);
            if let Some(b) = thumb {
                g.image(b, pic, 8.0, 1.0);
            }
            let w = rect(pic.right() + 11.0, pic.y, a.w - pic.right() - 23.0, 19.0);
            g.text(&t.title, w, style(14.0, 600, p.text));
            g.text(&if t.artist.is_empty() { t.format() } else { t.artist.clone() }, w.offset(0.0, 19.0), style(12.0, 400, p.dim));
            y += 52.0;
            let on = self.now == Some(i);
            let each = (a.w - 12.0) / 5.0;
            for (k, (name, act, may)) in [
                (if on && self.playing { "pause" } else { "play" }, Act::Play, true),
                ("playNext", Act::Next, !on),
                ("toTop", Act::First, !self.at_end(i, true)),
                ("toEnd", Act::Last, !self.at_end(i, false)),
                ("remove", Act::Remove, self.held_by(i).is_some()),
            ]
            .into_iter()
            .enumerate()
            {
                let b = rect(6.0 + k as f32 * each, y, each - 2.0, 32.0);
                let (warm, size) = if may { (self.warm(Spot::Do(Do::Song(act))), 16.0 * self.size_of(Spot::Do(Do::Song(act)))) } else { (0.0, 16.0) };
                g.fill(b, 8.0, p.track.alpha(p.track.a * warm));
                g.icon(name, b.center(size, size), p.text.alpha(if may { 1.0 } else { 0.35 }), false);
                if may {
                    spots.push((b, Spot::Do(Do::Song(act))));
                }
            }
            g.fill(rect(6.0, y + 37.0, a.w - 12.0, 1.0), 0.0, p.line);
            y += 42.0;
        }
        for i in all {
            let Some(i) = i else {
                g.fill(rect(14.0, y + 5.0, a.w - 28.0, 1.0), 0.0, p.line);
                y += 11.0;
                continue;
            };
            let r = rect(6.0, y, a.w - 12.0, 29.0);
            g.fill(r, 8.0, p.track.alpha(p.track.a * self.warm(i.act)));
            let col = if i.bad {
                self.bad()
            } else if i.on {
                p.accent
            } else {
                p.text
            };
            g.icon(i.icon, rect(r.x + 10.0, r.cy() - 8.0, 16.0, 16.0), col, false);
            let end = if i.on { 24.0 } else { 0.0 } + if i.note.is_empty() { 0.0 } else { g.measure(&i.note, 12.0, MONO) + 8.0 };
            g.text(&i.label, rect(r.x + 37.0, r.y, r.w - 47.0 - end, r.h), style(13.0, if i.on { 600 } else { 400 }, col));
            g.text(&i.note, rect(r.right() - 70.0, r.y, 60.0, r.h), style(12.0, MONO, p.dim).right());
            if i.on {
                g.icon("tick", rect(r.right() - end - 2.0, r.cy() - 7.5, 15.0, 15.0), p.accent, false);
            }
            spots.push((r, i.act));
            y += 29.0;
        }
        g.unclip();
    }

    // Questions and answers in the middle.
    fn facts_high(&self, rows: &[(String, String)], wide: f32) -> f32 {
        rows.iter().map(|r| self.gfx.shared.measure(&r.1, 13.0, 400, Some(wide - 32.0 - 96.0)).1 + 6.0).sum::<f32>() + 26.0
    }
    #[allow(clippy::too_many_arguments)]
    fn draw_details(&self, g: &mut Painter, a: Rect, scroll: f32, path: &Path, rows: &[(String, String)], cover: Option<&Bitmap>, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        self.headline(g, a, "Details", spots);
        g.clip(rect(1.0, 50.0, a.w - 2.0, a.h - 50.0 - 60.0));
        let mut y = 56.0 + scroll;
        let pic = rect(22.0, y, 84.0, 84.0);
        g.fill(pic, 12.0, p.track);
        if let Some(b) = cover {
            g.image(b, pic, 12.0, 1.0);
        }
        let name = self.place_of(path).map_or(String::new(), |i| self.files[i].name());
        let high = self.gfx.shared.measure(&name, 14.0, 600, Some(a.w - 138.0)).1.min(80.0);
        g.text(&name, rect(118.0, pic.cy() - high / 2.0, a.w - 138.0, high), TextStyle { wrap: true, ..style(14.0, 600, p.text) });
        y += 96.0;
        g.fill(rect(16.0, y, a.w - 32.0, 1.0), 0.0, p.line);
        y += 12.0;
        for (name, value) in rows {
            let high = self.gfx.shared.measure(value, 13.0, 400, Some(a.w - 128.0)).1;
            let wrap = |c| TextStyle { wrap: true, ..style(13.0, 400, c) };
            g.text(name, rect(16.0, y, 90.0, high), wrap(p.dim));
            g.text(value, rect(112.0, y, a.w - 128.0, high), wrap(p.text));
            y += high + 6.0;
        }
        g.unclip();
        let b = rect(16.0, a.h - 52.0, 116.0, 36.0);
        self.button(g, b, "Copy path", false, Do::Song(Act::CopyPath), spots);
        self.button(g, rect(a.w - 156.0, b.y, 140.0, 36.0), "Show in folder", true, Do::Song(Act::Reveal), spots);
    }
    pub(super) fn headline(&self, g: &Painter, a: Rect, title: &str, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        g.text(title, rect(16.0, 14.0, a.w - 70.0, 32.0), style(19.0, 600, p.text));
        let x = rect(a.w - 48.0, 14.0, 32.0, 32.0);
        g.fill(x, 8.0, p.track.alpha(p.track.a * self.warm(Spot::Do(Do::Done))));
        g.icon("remove", x.center(16.0, 16.0), p.text, false);
        spots.push((x, Spot::Do(Do::Done)));
    }
    pub(super) fn button(&self, g: &Painter, b: Rect, label: &str, main: bool, act: Do, spots: &mut Vec<(Rect, Spot)>) {
        let (p, warm) = (self.palette, self.warm(Spot::Do(act)));
        let size = 1.0 - (1.0 - self.size_of(Spot::Do(act))) * 0.4;
        g.fill(b.center(b.w * size, b.h * size), 8.0, if main { p.accent.alpha(1.0 - 0.12 * warm) } else { p.card.mix(p.track, warm) });
        g.text(label, b, style(14.0, if main { 600 } else { 400 }, if main { p.on_accent } else { p.text }).middle());
        spots.push((b, Spot::Do(act)));
    }
    fn draw_rename(&self, g: &mut Painter, a: Rect, (web, known): (bool, bool), fields: &[Field; 2], on: usize, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        self.headline(
            g,
            a,
            if known {
                "What AcoustID knows it as"
            } else if web {
                "Rename"
            } else {
                "Rename the file"
            },
            spots,
        );
        let mut y = 56.0;
        for (i, name) in ["Title", "Artist"].into_iter().enumerate() {
            g.text(name, rect(16.0, y, a.w - 32.0, 20.0), style(13.0, 400, p.dim));
            let b = rect(16.0, y + 24.0, a.w - 32.0, 36.0);
            g.fill(b, 10.0, p.card);
            g.stroke(b, 10.0, if i == on { 2.0 } else { 1.0 }, if i == on { p.accent } else { p.line });
            let f = &fields[i];
            f.draw(g, b.inset(11.0, 0.0), style(14.0, 400, p.text), i == on, p.accent);
            spots.push((b, Spot::Do(Do::Field(i))));
            y += 74.0;
        }
        self.button(g, rect(16.0, y, 90.0, 36.0), "Cancel", false, Do::Done, spots);
        self.button(g, rect(a.w - 116.0, y, 100.0, 36.0), "Rename", true, Do::Save, spots);
    }
    fn draw_clear(&self, g: &mut Painter, a: Rect, list: Option<usize>, spots: &mut Vec<(Rect, Spot)>) {
        let (p, n) = (self.palette, self.queued);
        g.text(if list.is_some() { "Delete the playlist?" } else { "Clear the queue?" }, rect(16.0, 16.0, a.w - 32.0, 26.0), style(17.0, 600, p.text).middle());
        let text = if let Some(n) = list {
            format!("“{}” is gone then. Its songs stay.", self.shelf_name(Shelf::Own(n)))
        } else if n == 1 {
            "The song leaves the queue. Its file stays on this PC.".into()
        } else {
            format!("All {n} songs leave the queue. Your files stay on this PC.")
        };
        g.text(&text, rect(20.0, 48.0, a.w - 40.0, 44.0), TextStyle { wrap: true, ..style(13.0, 400, p.dim).middle() });
        let half = (a.w - 40.0) / 2.0;
        self.button(g, rect(16.0, a.h - 52.0, half, 36.0), "Cancel", false, Do::Done, spots);
        let b = rect(24.0 + half, a.h - 52.0, half, 36.0);
        g.fill(b, 8.0, rgb(0xe5484d).alpha(1.0 - 0.12 * self.warm(Spot::Do(Do::Clear))));
        g.text(if list.is_some() { "Delete" } else { "Clear" }, b, style(14.0, 600, Color::WHITE).middle());
        spots.push((b, Spot::Do(Do::Clear)));
    }

    fn news_text(&self) -> String {
        match &self.news.why {
            Some(why) => format!("{why}. Nothing was changed."),
            None if self.news.fetching => "Getting the new version…".into(),
            None => "A new version is here. The player closes for a moment and opens on the same song.".into(),
        }
    }
    /// How high the text and the list of what is new are.
    fn news_high(&self, wide: f32) -> (f32, f32) {
        let high = |s: &str, w: f32| self.gfx.shared.measure(s, 13.0, 400, Some(w)).1;
        let notes = self.news.fresh.iter().flat_map(|r| &r.notes).map(|n| high(n, wide - 62.0) + 5.0).sum::<f32>();
        (high(&self.news_text(), wide - 40.0), if notes > 0.0 { notes + 14.0 } else { 0.0 })
    }
    fn draw_news(&self, g: &mut Painter, a: Rect, scroll: f32, spots: &mut Vec<(Rect, Spot)>) {
        let (p, (high, _)) = (self.palette, self.news_high(a.w));
        let Some(new) = &self.news.fresh else { return };
        g.clip(rect(1.0, 1.0, a.w - 2.0, a.h - 62.0));
        g.text(&format!("Rusty Music {}", new.version), rect(16.0, 16.0 + scroll, a.w - 32.0, 26.0), style(17.0, 600, p.text).middle());
        g.text(&self.news_text(), rect(20.0, 48.0 + scroll, a.w - 40.0, high), TextStyle { wrap: true, ..style(13.0, 400, p.dim).middle() });
        let mut y = 48.0 + scroll + high + 14.0;
        for n in &new.notes {
            let high = self.gfx.shared.measure(n, 13.0, 400, Some(a.w - 62.0)).1;
            g.circle(29.0, y + 9.0, 2.2, p.accent);
            g.text(n, rect(40.0, y, a.w - 62.0, high), TextStyle { wrap: true, ..style(13.0, 400, p.text) });
            y += high + 5.0;
        }
        g.unclip();
        let (half, y) = ((a.w - 40.0) / 2.0, a.h - 52.0);
        self.button(g, rect(16.0, y, half, 36.0), "Later", false, Do::Done, spots);
        if !self.news.fetching {
            self.button(g, rect(24.0 + half, y, half, 36.0), "Update", true, Do::Fetch, spots);
        }
    }

    // What is done on them.
    pub(super) fn perform(&mut self, what: Do) {
        match what {
            Do::Done => self.close(),
            Do::Toggle(name) => {
                let on = !self.prefs.on(name, !matches!(name, "calm" | "deskOver" | "offline" | "phone" | "call" | "mini" | "keeps" | "discord"));
                self.prefs.set(name, on);
                match name {
                    "calm" => self.set_calm(on),
                    "level" => self.sound.loud(self.track().map_or(1.0, |t| self.loud_of(&t.path))),
                    "online" => {
                        self.may_find.store(on, Relaxed);
                        if let Some(t) = self.track() {
                            let _ = self.painter.send((t.path.clone(), 0));
                        }
                        self.find_covers();
                    }
                    "vinyl" => self.no_vinyl = false,
                    "coverHue" => self.set_follows(on),
                    "counts" => self.ask_counts(),
                    "desk" | "deskDeep" | "deskOver" | "deskHands" => self.desk_changed(),
                    "bar" => self.quest_changed(),
                    "suggest" => {
                        self.thought = None;
                        if !on {
                            self.forget_plays();
                        }
                    }
                    "diary" if !on => self.forget_time(),
                    "updates" => self.updates_changed(),
                    "phone" => {
                        self.phone_changed();
                        if on {
                            self.open(What::Phone);
                        }
                    }
                    "mini" => self.mini_changed(),
                    "keeps" => self.keep_favourites(),
                    "discord" => self.discord_changed(),
                    "call" => self.calls_changed(),
                    "learns" => self.calls_learn(),
                    "named" => self.calls_names(),
                    "words" if on => self.find_words(),
                    "words" => self.sheet = Sheet::None,
                    "scribe" if on => self.write_words(),
                    "scribe" if self.writing => {
                        self.stop_writing();
                        self.sheet = Sheet::None;
                    }
                    _ => (),
                }
            }
            Do::Ask(which) => {
                let by = self.cards.last().and_then(|c| c.spots.iter().find(|s| s.1 == Spot::Do(what))).map(|s| s.0);
                if let Some(by) = by {
                    self.open(What::Pick { which, by: rect(if which == Which::Person { by.x + 116.0 } else { by.right() - 100.0 }, by.y + 7.0, 86.0, 32.0) });
                }
            }
            Do::Choose(which, i) => {
                self.close();
                match which {
                    Which::Glass => self.prefs.set("glass", GLASS[i]),
                    Which::Sway => self.prefs.set("sway", i),
                    Which::Size => self.prefs.set("size", i),
                    Which::BarSize => self.prefs.set("barSize", i),
                    Which::BarLook => self.prefs.set("barLook", i),
                    Which::BarPlace => {
                        self.prefs.set("barPlace", i);
                        self.quest_home();
                    }
                    Which::Tongue => {
                        self.prefs.set("tongue", i);
                        self.find_meaning();
                    }
                    Which::Space => {
                        self.prefs.set("space", i);
                        self.make_room();
                        self.keep_favourites();
                    }
                    Which::Person => {
                        if let Some(who) = self.library.people.get(i).map(|p| p.0.clone()) {
                            self.read_history(who);
                        }
                    }
                    Which::Sleep => self.fall_asleep(i),
                    Which::Dawn => self.set_dawn(i),
                    Which::Days => self.set_dawn_days(i),
                }
                if matches!(which, Which::BarSize | Which::BarLook | Which::BarPlace) {
                    self.quest_changed();
                }
                self.draw_record();
            }
            Do::Mode(i) => self.set_mode(i),
            Do::Hue(i) => {
                self.prefs.set("hue", i);
                self.set_follows(false);
            }
            Do::Buttons => self.open(What::Buttons),
            Do::Keys => self.open(What::Keys),
            Do::Reset => {
                for name in ["tools", "hidden", "size", "pill", "outs", "glass"] {
                    self.prefs.set(name, Value::Null);
                }
                self.draw_record();
                self.say("The toolbar is as it was");
            }
            Do::Show(i) => {
                let hidden: Vec<&str> = (0..TOOLS.len()).filter(|n| self.hidden(*n) != (*n == i)).map(|n| TOOLS[n].0).collect();
                self.prefs.set("hidden", hidden);
            }
            Do::Up(n) | Do::Down(n) => {
                let mut all = self.order();
                all.swap(n, if what == Do::Up(n) { n - 1 } else { n + 1 });
                self.prefs.set("tools", all.into_iter().map(|i| TOOLS[i].0).collect::<Vec<_>>());
            }
            Do::Get(what) => self.gets(what),
            Do::Field(n) if self.cards.last().is_some_and(Card::is_chrome) => self.library.on = Some(n),
            Do::Field(n) => {
                if let Some(Card { what: What::Rename { on, fields, .. }, .. }) = self.cards.last_mut() {
                    fields[*on].all = false;
                    *on = n;
                }
            }
            Do::Save if matches!(self.cards.last(), Some(Card { what: What::Name { .. }, .. })) => self.name_list(),
            Do::Save => self.rename(),
            Do::Shelf(s) => {
                self.close();
                self.show_shelf(s);
            }
            Do::Start(shuffled) => {
                self.close_all();
                self.play_shelf(shuffled);
            }
            Do::Put(n) => {
                if let Some(Card { what: What::Into { path, .. }, .. }) = self.cards.last() {
                    let path = path.clone();
                    self.close();
                    self.put_into(n, &path);
                }
            }
            Do::Name(list) => {
                let song = match self.cards.last() {
                    Some(Card { what: What::Into { path, .. }, .. }) => Some(path.clone()),
                    _ => None,
                };
                self.close_all();
                let name = list.map_or(String::new(), |n| self.shelf_name(Shelf::Own(n)));
                self.open(What::Name { list, song, field: Field::new(&name, !name.is_empty()) });
            }
            Do::Drop(n) => {
                self.close_all();
                self.open(What::Drop(n));
            }
            Do::Phone => self.open_phone(),
            Do::NewCode => self.new_code(),
            Do::Share(i) => {
                self.close();
                self.share(i);
            }
            Do::Lines(more) => self.more_lines(more),
            Do::CopyQuote => self.copy_quote(),
            Do::KeepQuote => self.keep_quote(),
            Do::Link => {
                self.open_tunes();
                self.say("Paste the link of a playlist from YouTube or Spotify");
            }
            Do::Mates => self.open(What::Mates),
            Do::Meet => {
                self.close();
                self.enter_room(None);
            }
            Do::Join => {
                self.open_tunes();
                self.say("Paste the invitation");
            }
            Do::Invite => self.invite(),
            Do::Leave => {
                self.leave_room();
                self.close();
                self.say("You listen alone again");
            }
            Do::Years => self.open_year(),
            Do::Year(later) => self.other_year(later),
            Do::CopyLine(i) => {
                self.close();
                self.copy_line(i);
            }
            Do::Outs => self.open_outs(),
            Do::Far => self.leave_phone(),
            Do::Here => self.switch_here(),
            Do::Out(i) => self.choose_out(i),
            Do::Tones => {
                if matches!(self.cards.last(), Some(Card { what: What::Outs { .. }, .. })) {
                    self.close();
                }
                self.open_tones();
            }
            Do::Voice => self.open(What::Teach),
            Do::Teach(word) => self.teach(word),
            Do::Unlearn => {
                self.lesson(None);
                self.calls.ask(crate::call::Ask::Forget);
            }
            Do::Tone => self.switch_tones(),
            Do::Sound(i) => self.pick_tone(i),
            // It followed the pointer already.
            Do::Band(_) => (),
            Do::Ear if listen::person(&self.dir).is_some() => {
                listen::leave(&self.dir);
                self.say("AcoustID is no longer connected");
                self.draw_cards();
            }
            Do::Ear => self.join_ear(None),
            Do::Files => self.ask_files(),
            Do::Folder => self.ask_folder(),
            Do::Report => self.report_now(),
            Do::CopyReport => self.copy_report(),
            Do::SaveReport => self.save_report(),
            Do::Pin => self.pin(),
            Do::News => self.ask_for_news(),
            Do::Fetch => self.get_news(),
            Do::Clear => {
                let list = match self.cards.last() {
                    Some(Card { what: What::Drop(n), .. }) => Some(*n),
                    _ => None,
                };
                self.close_all();
                match list {
                    Some(n) => self.drop_list(n),
                    None => self.clear_queue(),
                }
            }
            Do::Song(act) => self.song(act),
            Do::Own(i) => self.play_own(i),
            Do::Found(i) => self.play_found(i),
            Do::Radio => self.play_radio(),
            Do::NoTune => self.clear_tunes(),
            Do::Guess(i) => self.play_guess(i),
            Do::Past(i) => self.play_past(i),
            Do::NoPast => self.forget_words(),
            Do::Star(i) => self.play_star(i),
            Do::Singer(on) => self.with_singer(on),
            Do::Home(on) => self.with_home(on),
            Do::Whole(i) => self.get_whole(i),
            Do::Take(i) => self.fetch_found(i),
            Do::DeskHome => self.desk_home(),
            Do::BarHome => self.quest_home(),
        }
        (self.dirty, self.fresh) = (true, true);
    }
    fn song(&mut self, act: Act) {
        let Some(Card { what: What::Song { path, sure, at }, .. }) = self.cards.last_mut() else {
            // The details have two of these as well.
            if let Some(Card { what: What::Details { path, .. }, .. }) = self.cards.last() {
                let path = path.clone();
                self.with_file(act, &path);
            }
            return;
        };
        // What cannot be undone is asked once more, in its own place.
        if act == Act::Recycle && !std::mem::replace(sure, true) {
            return;
        }
        let (path, at) = (path.clone(), *at);
        self.close();
        let Some(i) = self.place_of(&path) else { return };
        match act {
            Act::Love => self.love(i),
            Act::Into => self.open(What::Into { path, at }),
            Act::Queue => self.add_to_queue(path),
            Act::Play if self.now == Some(i) => self.play(!self.playing),
            Act::Play => self.select(i, true, None),
            Act::Next => {
                self.up_next.retain(|p| *p != path);
                self.up_next.insert(0, path);
                let title = self.files[i].title.clone();
                self.say(&format!("Plays next · {title}"));
            }
            Act::First | Act::Last => self.shift(i, act == Act::First),
            Act::Remove => self.take_out(i),
            Act::Keep => self.fetch(i),
            Act::Drop => {
                let here = self.keeper.has(&path);
                self.fetched.remove(&path);
                match self.keeper.forget(&path) {
                    Ok(()) => self.say(if here { "The download is removed" } else { "Not downloaded" }),
                    Err(_) => self.say("The song is being played"),
                }
            }
            Act::Radio => self.radio_from(i),
            Act::More => self.meet(&self.files[i].artist.clone()),
            Act::Details => {
                let all = song::details(&path);
                let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
                let rows = all.as_array().into_iter().flatten().map(|r| (text(&r[0]), text(&r[1]))).collect();
                self.open(What::Details { path, rows });
            }
            Act::Listen => {
                let Some(key) = listen::key(&self.dir) else { return };
                let Some(user) = listen::person(&self.dir) else { return self.join_ear(Some(path.to_owned())) };
                let (path, proxy) = (path.to_owned(), self.proxy.clone());
                thread::spawn(move || {
                    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                    let _ = proxy.send_event(Action::Heard(path.clone(), said(listen::who(&key, &user, &path))));
                });
                self.say("Listening…");
            }
            Act::Rename => {
                let t = &self.files[i];
                let fields = [Field::new(&t.title, true), Field::new(&t.artist, false)];
                self.open(What::Rename { path, known: false, fields, on: 0 });
            }
            Act::Recycle => {
                // A video that is shown holds its file.
                if self.now == Some(i) {
                    self.film = None;
                }
                if song::recycle(self.window.hwnd(), &path) {
                    self.lose(&path);
                } else {
                    self.say("The file was not removed");
                }
            }
            _ => self.with_file(act, &path),
        }
    }
    /// What leaves the queue as it is.
    fn with_file(&mut self, act: Act, path: &Path) {
        let Some(name) = self.place_of(path).map(|i| self.files[i].name()) else { return };
        let own = self.window.hwnd();
        let busy = "The clipboard is busy";
        let say = |r: windows::core::Result<()>, good: &'static str, bad: &'static str| if r.is_ok() { good } else { bad };
        let words = match act {
            Act::Reveal => say(song::reveal(path), "", "The file is missing"),
            Act::Open => say(song::open_with(path), "", "Windows could not open the file"),
            Act::Web => say(song::find_online(path), "", "There is no browser to open"),
            Act::CopyFile => say(song::copy_file(own, path), "File copied", busy),
            Act::CopyPath => match web::link(path) {
                Some(link) => say(song::copy_text(own, &link), "Link copied", busy),
                None => say(song::copy_text(own, &path.to_string_lossy()), "Path copied", busy),
            },
            Act::CopyName => say(song::copy_text(own, &name), "Name copied", busy),
            Act::Wrong => {
                let gone = online::reject(&self.covers.0, path);
                let _ = self.proxy.send_event(Action::Cover(path.into()));
                if gone.is_ok() {
                    "Cover removed"
                } else {
                    "Could not remove the cover"
                }
            }
            Act::Cover => {
                let art = art(&self.covers, path.into());
                let ending = art.mime[6..].replace("jpeg", "jpg");
                let (dialog, proxy) = (rfd::FileDialog::new().set_parent(&self.window), self.proxy.clone());
                thread::spawn(move || {
                    let Some(to) = dialog.add_filter("Picture", &[&ending]).set_file_name(format!("{name}.{ending}")).save_file() else { return };
                    let done = fs::write(&to, &*art.bytes).is_ok();
                    let _ = proxy.send_event(Action::Say(if done { "Cover saved" } else { "Could not save the cover" }.into()));
                });
                ""
            }
            _ => "",
        };
        if !words.is_empty() {
            self.say(words);
        }
    }
    /// AcoustID answers only who has allowed it, in the browser and only once. What was to be heard is heard then.
    fn join_ear(&mut self, song: Option<PathBuf>) {
        let Some(key) = listen::key(&self.dir) else { return };
        if std::mem::replace(&mut self.joins, true) {
            return self.say("Allow it in the browser first");
        }
        let (dir, proxy) = (self.dir.clone(), self.proxy.clone());
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let new = said(listen::join(&dir, &key, |page| {
                if let Err(e) = song::browse(page) {
                    eprintln!("No browser opens {e}");
                }
            }));
            let _ = proxy.send_event(Action::Joined(new.clone().map(drop)));
            if let (Ok(user), Some(path)) = (new, song) {
                let what = said(listen::who(&key, &user, &path));
                let _ = proxy.send_event(Action::Heard(path, what));
            }
        });
        self.say("AcoustID asks for your permission once, in the browser");
    }
    pub(super) fn joined(&mut self, done: Result<(), String>) {
        self.joins = false;
        self.say(done.as_ref().map_or_else(|e| e.as_str(), |_| "AcoustID is connected"));
        self.draw_cards();
    }
    /// What AcoustID says about a song.
    pub(super) fn known(&mut self, path: PathBuf, what: Result<Option<(String, String)>, String>) {
        let Some(i) = self.place_of(&path) else { return };
        match what {
            Err(e) => self.say(&e),
            Ok(None) => self.say("Nobody knows this recording"),
            Ok(Some((title, artist))) if self.files[i].title == title && self.files[i].artist == artist => self.say(&format!("It is {artist} - {title}")),
            Ok(Some((title, artist))) => {
                self.close_all();
                self.open(What::Rename { path, known: true, fields: [Field::new(&title, true), Field::new(&artist, false)], on: 0 });
            }
        }
    }
    fn rename(&mut self) {
        let Some(Card { what: What::Rename { path, fields, .. }, .. }) = self.cards.last() else { return };
        let (old, [title, artist]) = (path.clone(), [0, 1].map(|i| fields[i].string().trim().to_owned()));
        if title.is_empty() {
            return;
        }
        let name = if artist.is_empty() { title } else { format!("{artist} - {title}") };
        self.close();
        let Some(i) = self.place_of(&old) else { return };
        if self.now == Some(i) {
            self.film = None;
        }
        let made = match web::of(&old) {
            Some((service, id)) => Ok(web::path(service, id, &name)),
            None => song::rename(&old, &name),
        };
        match made {
            Ok(new) => {
                online::follow(&self.covers.0, &old, &new);
                self.files[i] = Track::new(new.clone());
                self.up_next.iter_mut().chain(&mut self.frozen).filter(|p| **p == old).for_each(|p| *p = new.clone());
                self.follow_name(&old, &new);
                self.save();
                if self.may_find.load(Relaxed) {
                    let _ = self.finder.send(online::Ask::Again(new.clone()));
                }
                let _ = self.proxy.send_event(Action::Cover(new));
                if self.now == Some(i) {
                    self.keep_place();
                    self.publish();
                    if self.ready {
                        self.find_words();
                    }
                }
            }
            Err(e) => self.say(match e.kind() {
                std::io::ErrorKind::AlreadyExists => "A file with that name is already there",
                std::io::ErrorKind::NotFound => "The file is missing",
                _ => "Windows could not rename the file",
            }),
        }
    }

    // The pointer and the keys.
    pub(super) fn card_spot(&self) -> Option<(Rect, Spot)> {
        let (c, (x, y)) = (self.cards.last()?, self.pointer);
        // What is turned away lies under the head and the foot, and cannot be touched there.
        let body = !c.has_top() || (c.area.y + TOP..c.area.bottom() - self.foot(c)).contains(&y);
        c.spots.iter().rev().find(|(r, s)| r.contains(x, y) && c.area.contains(x, y) && (body || stays(*s))).copied()
    }
    fn foot(&self, c: &Card) -> f32 {
        if matches!(c.what, What::Finder | What::Chrome) {
            self.library.foot(c.is_chrome())
        } else {
            0.0
        }
    }
    /// Pressed beside the last card. Nobody knows where, if the pointer came back to the very same place.
    pub(super) fn beside(&self) -> bool {
        self.pointer.0 >= 0.0 && self.cards.last().is_some_and(|c| !c.area.contains(self.pointer.0, self.pointer.1))
    }
    /// Away with it, and nothing else. The pages of the settings go with them.
    pub(super) fn dismiss(&mut self) {
        if self.cards.last().is_some_and(|c| matches!(c.what, What::Buttons | What::Keys | What::Tones | What::Teach)) {
            self.close_all();
        } else {
            self.close();
        }
    }
    pub(super) fn turn_card(&mut self, by: f32) {
        // Where all of the page is seen, the wheel is free for the sliders.
        if self.cards.last().is_some_and(|c| c.high <= c.area.h + 1.0) && self.nudge_band(by.signum()) {
            return;
        }
        if let Some(c) = self.cards.last_mut() {
            c.scroll = (c.scroll - by).clamp(0.0, (c.high - c.area.h).max(0.0));
            self.fresh = true;
        }
    }
    /// The menu for what is under the pointer.
    pub(super) fn context(&mut self) {
        if !self.cards.is_empty() {
            return self.close();
        }
        let (at, l) = (self.pointer, self.places());
        let inside = |a: Rect| a.contains(at.0, at.1);
        let info = rect(l.song.x, l.song.y, l.song.w, l.record.bottom() - l.song.y);
        if self.lyrics_on() && !self.covered() && inside(self.words_in(&l)) {
            let line = match self.spot() {
                Some((_, Spot::Line(i))) => self.words_at(i),
                _ => None,
            };
            return self.open(What::Words { at, line });
        }
        let song = match self.spot().map(|s| s.1) {
            Some(Spot::Row(i) | Spot::Remove(i) | Spot::Heart(i) | Spot::Keep(i)) => Some(i),
            // One that is not here yet has nothing that could be done with it, but it can be played.
            Some(Spot::Idea(i)) => self.ideas.get(i).and_then(|s| self.place_of(&s.0)),
            Some(Spot::Play) if inside(l.head) => self.now,
            _ if !self.covered() && inside(info) => self.now,
            _ => None,
        };
        match song {
            Some(i) => self.menu_of(i, at),
            None if l.list.is_some_and(inside) && !self.queue_menu().is_empty() => self.open(What::Queue { at }),
            None => (),
        }
    }
    pub(super) fn menu_of(&mut self, i: usize, at: (f32, f32)) {
        self.open(What::Song { path: self.files[i].path.clone(), at, sure: false });
    }
    /// A key while a card is open.
    pub(super) fn card_key(&mut self, key: &Key) {
        let foot = self.cards.last().map_or(0.0, |c| self.foot(c));
        let Some(c) = self.cards.last_mut() else { return };
        self.fresh = true;
        if matches!(c.what, What::Tune) {
            return self.tune_key(key);
        }
        if c.is_chrome() {
            match key {
                Key::Escape if self.library.empties() => return,
                Key::Enter if self.library.link().is_some() => return self.follow_written(),
                Key::Tab | Key::ArrowDown | Key::ArrowUp => self.library.on = None,
                _ => {
                    if let Some(f) = self.library.field().filter(|_| *key != Key::Escape && *key != Key::Enter) {
                        return f.key(key);
                    }
                }
            }
        }
        if let What::Name { field, .. } = &mut c.what {
            match key {
                Key::Escape => self.close(),
                Key::Enter => self.perform(Do::Save),
                _ => field.key(key),
            }
            return;
        }
        if let What::Rename { fields, on, .. } = &mut c.what {
            match key {
                Key::Escape => self.close(),
                Key::Enter => self.perform(Do::Save),
                Key::Tab => {
                    fields[*on].all = false;
                    *on = 1 - *on;
                    fields[*on].all = true;
                }
                _ => fields[*on].key(key),
            }
            return;
        }
        let up = match key {
            Key::ArrowUp => 1.0,
            Key::ArrowDown => -1.0,
            _ => 0.0,
        };
        if up != 0.0 && self.nudge_band(up) {
            return;
        }
        let Some(c) = self.cards.last_mut() else { return };
        let n = c.spots.len();
        let i = c.spots.iter().position(|s| Some(s.1) == self.over);
        let to = match key {
            Key::Escape => return self.close(),
            Key::Enter => {
                if let Some(s) = self.over.filter(|_| i.is_some()) {
                    self.act(s);
                }
                return;
            }
            Key::ArrowDown | Key::ArrowRight | Key::Tab => i.map_or(0, |i| i + 1),
            Key::ArrowUp | Key::ArrowLeft => i.map_or(n - 1, |i| i + n - 1),
            Key::Home => 0,
            Key::End => n - 1,
            _ => return,
        };
        let (r, s) = c.spots[to % n];
        // It has to be seen.
        let top = c.area.y + if c.has_top() { TOP } else { 4.0 };
        if !stays(s) {
            c.scroll += (r.y - top - 8.0).min(0.0) + (r.bottom() + 8.0 + foot - c.area.bottom()).max(0.0);
        }
        self.over = Some(s);
    }
    pub(super) fn card_char(&mut self, c: char) {
        let own = self.window.hwnd();
        let over = self.over;
        let tune = self.cards.last().is_some_and(|c| matches!(c.what, What::Tune));
        let field = match self.cards.last_mut().map(|c| &mut c.what) {
            Some(What::Rename { fields, on, .. }) => Some(&mut fields[*on]),
            Some(What::Name { field, .. }) => Some(field),
            Some(What::Tune) => Some(&mut self.tunes.field),
            // The space bar presses what the arrows lead to, unless somebody is writing.
            Some(What::Chrome) if c != ' ' || self.library.on.is_some() => self.library.write(),
            _ => None,
        };
        let Some(f) = field else {
            if c == ' ' {
                if let Some(s @ Spot::Do(_)) = over {
                    self.act(s);
                }
            }
            return;
        };
        if !write_into(f, own, c) {
            return;
        }
        self.fresh = true;
        if tune {
            self.tune_written();
        }
    }

    // What something is called, for those who wait with the pointer on it.
    fn called(&self, s: Spot) -> Option<std::borrow::Cow<'static, str>> {
        if s == Spot::Counts {
            let c = self.counts();
            let all = [c.likes.map(|n| format!("{} likes", facts::whole(n))), c.plays.map(|n| format!("{} plays", facts::whole(n)))];
            let mine = self.track().map_or(0, |t| self.plays.count(&remote::id(&t.path)).0);
            let mine = (mine > 0).then(|| format!("{mine} by you"));
            return Some(all.into_iter().flatten().chain(mine).collect::<Vec<_>>().join(" · ").into());
        }
        if let Spot::Idea(i) = s {
            // It has no room for that itself.
            let (path, why) = self.ideas.get(i)?;
            return Some(format!("{} · {why}", self.name_of(path)).into());
        }
        self.named(s).map(Into::into)
    }
    fn named(&self, s: Spot) -> Option<&'static str> {
        Some(match s {
            Spot::Do(Do::Song(a)) => match a {
                Act::Play if self.playing => "Play or pause",
                Act::Play => "Play",
                Act::Next => "Play next",
                Act::First => "Move to the top",
                Act::Last => "Move to the end",
                Act::Remove if self.shelf == Shelf::Queue => "Remove from the queue",
                Act::Remove => "Remove from the list",
                _ => return None,
            },
            Spot::Tune => "Find a song (Ctrl+K)",
            Spot::Do(Do::Outs) => "What you hear it with",
            Spot::Settings => "Settings (Ctrl+,)",
            Spot::Add => "Add files (Ctrl+O)",
            Spot::Folder => "Select folder (Ctrl+Shift+O)",
            Spot::Hue => "Change accent",
            Spot::Artist => "Songs, albums and radio of this artist",
            Spot::Fold => "Show or hide",
            Spot::Theme => ["Theme · light", "Theme · dark", "Theme · auto"][self.mode()],
            Spot::Still => "Motion",
            Spot::Queue => "Toggle queue (Q)",
            Spot::Help => "Keyboard shortcuts (?)",
            Spot::Minimize => "Minimize",
            Spot::Maximize => "Maximize",
            Spot::Close => "Close",
            Spot::Remove(_) if self.shelf == Shelf::Queue => "Remove from the queue",
            Spot::Remove(_) => "Remove from the list",
            Spot::Keep(_) => "Download",
            Spot::Heart(_) | Spot::Love => "Favourite (H)",
            Spot::Shelves => "Playlists",
            Spot::Do(Do::Start(shuffled)) => ["Play all", "Shuffle"][shuffled as usize],
            Spot::Lyrics => "Lyrics (L)",
            Spot::Sooner => "Lyrics sooner ([)",
            Spot::Later => "Lyrics later (])",
            Spot::Full => "Full screen (F)",
            Spot::Voice => "Makes the singing quiet (V)",
            Spot::Shuffle => "Shuffle (S)",
            Spot::Prev => "Previous (P)",
            Spot::Next => "Next (N)",
            Spot::Repeat => ["Repeat off", "Repeat queue", "Repeat track"][self.repeat as usize],
            Spot::Mute => "Mute (M)",
            Spot::Speed => "Playback speed",
            _ => return None,
        })
    }
    pub(super) fn hide_tip(&mut self) {
        if std::mem::take(&mut self.tip_on) {
            if let Ok(v) = self.tip.visual.cast::<Visual>() {
                self.fade(&v, None, 0.0, 90);
            }
        }
        self.tip_at = self.over.and_then(|s| self.called(s)).map(|_| Instant::now() + Duration::from_millis(650));
    }
    pub(super) fn show_tip(&mut self) {
        self.tip_at = None;
        let Some(text) = self.over.filter(|_| self.down.is_none()).and_then(|s| self.called(s)) else { return };
        let (p, scale, (w, h)) = (self.palette, self.scale(), self.size());
        let wide = self.gfx.shared.measure(&text, 12.0, 400, None).0 + 20.0;
        let _ = self.tip.paint(wide, 26.0, scale, |g| {
            let a = rect(0.0, 0.0, wide, 26.0);
            g.fill(a, 8.0, if self.dark { rgb(0x2c2c30) } else { rgb(0xfbfbfd) });
            g.stroke(a, 8.0, 1.0, p.rim);
            g.text(&text, a, style(12.0, 400, p.text).middle());
        });
        let of = |all: &[(Rect, Spot)]| all.iter().rev().find(|s| Some(s.1) == self.over).map(|s| s.0);
        let Some(by) = self.cards.last().map_or_else(|| self.spots.iter().find_map(|s| of(s)), |c| of(&c.spots)) else { return };
        let x = (by.cx() - wide / 2.0).clamp(8.0, (w - wide - 8.0).max(8.0));
        let y = if by.bottom() + 40.0 > h { by.y - 34.0 } else { by.bottom() + 8.0 };
        let _ = self.tip.place(at(x, y, scale));
        self.tip_on = true;
        if let Ok(v) = self.tip.visual.cast::<Visual>() {
            let up = if by.bottom() + 40.0 > h { 5.0 } else { -5.0 };
            self.slide(&v, self.tip.placed(), (0.0, up), false, 220);
            self.fade(&v, Some(0.0), 1.0, 120);
        }
    }
}
impl Player {
    /// The time and the line of the lyrics that are at the pointer, above the line of the song.
    pub(super) fn seek_tip(&mut self) {
        let ((time, line), (p, _), scale, l) = (self.heard_at(self.pointer.0), self.tone(), self.scale(), self.places());
        let measure = |s: &str, size: f32, weight: u16| self.gfx.shared.measure(s, size, weight, None).0;
        let wide = line.as_deref().map_or(0.0, |s| measure(s, 14.0, 600)).clamp(measure(&time, 12.0, 600), 340.0) + 24.0;
        let high = if line.is_some() { 48.0 } else { 26.0 };
        let _ = self.tip.paint(wide, high, scale, |g| {
            let a = rect(0.0, 0.0, wide, high);
            g.fill(a, 11.0, if self.dark || self.full { rgb(0x2c2c30) } else { rgb(0xfbfbfd) });
            g.stroke(a, 11.0, 1.0, p.rim);
            g.text(&time, rect(0.0, if line.is_some() { 5.0 } else { 0.0 }, wide, if line.is_some() { 16.0 } else { 26.0 }), style(12.0, 600, if line.is_some() { p.dim } else { p.text }).middle());
            if let Some(line) = &line {
                g.text(line, rect(12.0, 21.0, wide - 24.0, 21.0), style(14.0, 600, p.text).middle());
            }
        });
        let x = (self.pointer.0.clamp(l.seek.x, l.seek.right()) - wide / 2.0).clamp(8.0, (self.size().0 - wide - 8.0).max(8.0));
        let _ = self.tip.place(at(x, l.seek.y - high - 2.0, scale));
        self.tip_at = None;
        if !std::mem::replace(&mut self.tip_on, true) {
            if let Ok(v) = self.tip.visual.cast::<Visual>() {
                self.fade(&v, Some(0.0), 1.0, 120);
            }
        }
    }
}
/// These are not turned with the rest of a card.
fn stays(s: Spot) -> bool {
    matches!(s, Spot::Do(Do::Done | Do::NoTune | Do::Singer(singer::On::Back) | Do::Ask(Which::Person))) || matches!(s, Spot::Do(Do::Get(g)) if g.stays())
}
pub(super) fn menu_high(all: &[Option<Item>]) -> f32 {
    all.iter().map(|i| if i.is_some() { 29.0 } else { 11.0 }).sum()
}

/// Why AcoustID did not answer, in words for the window.
fn said<T>(what: Result<T, Box<dyn std::error::Error>>) -> Result<T, String> {
    what.map_err(|e| Some(e.to_string()).filter(|e| e.starts_with("AcoustID")).unwrap_or_else(|| "AcoustID could not be reached".into()))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::icon;
    #[test]
    fn a_line_can_be_written() {
        let mut f = Field::new("abc", true);
        f.write("x\ny");
        assert_eq!((f.string().as_str(), f.at), ("xy", 2));
        f.key(&Key::ArrowLeft);
        f.write("z");
        f.key(&Key::Delete);
        assert_eq!(f.string(), "xz");
        f.key(&Key::Home);
        f.key(&Key::Backspace);
        f.key(&Key::End);
        f.key(&Key::Backspace);
        assert_eq!((f.string().as_str(), f.at), ("x", 1));
        // In Arabic the arrow to the left goes on.
        let mut f = Field::new("أنا", false);
        f.key(&Key::Home);
        f.key(&Key::ArrowLeft);
        assert_eq!(f.at, 1);
        f.write(&"ا".repeat(300));
        assert_eq!(f.text.len(), 120);
    }
    #[test]
    fn everything_has_its_icon() {
        let none = icon("no such icon");
        for name in [
            "blend", "loud", "moon", "sun", "brush", "drop", "words", "letters", "record", "layers", "hand", "star", "pin", "stays", "bell", "update", "screen", "lock", "grid", "keys", "back", "go",
            "choose",
        ] {
            assert_ne!(icon(&format!("tile-{name}")), none, "{name}");
        }
        assert!(TOOLS.iter().filter(|t| !t.3.is_empty()).all(|t| icon(t.3) != none));
    }
}
