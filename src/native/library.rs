//! Where songs come from: a search through this PC, the history of Chrome, and links. Each shows what it found, to
//! choose from. The history is read only when the user has allowed it and opens its card.
use super::{
    cards::{Card, Do, Field, Which, TOP},
    *,
};
use crate::{
    history::{self, Verdict},
    search::{self, Search},
};
use std::{collections::HashSet, sync::atomic::AtomicUsize};

const PLACE: f32 = 48.0;
const SONG: f32 = 58.0;
/// The button that stays below what is turned.
pub(super) const FOOT: f32 = 66.0;
const TALLY: f32 = 78.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Get {
    /// Search this PC.
    Search,
    Place(usize),
    TakePlaces,
    /// The songs of Chrome.
    Chrome,
    Allow,
    Refuse,
    Forget,
    /// Those that are surely songs, or the others.
    Shelf(bool),
    Song(usize),
    Hear(usize),
    Sort,
    TakeSongs,
}
impl Get {
    /// These stay where they are when the card is turned.
    pub fn stays(self) -> bool {
        matches!(self, Get::TakePlaces | Get::TakeSongs)
    }
}

/// A folder with songs that are not in the queue.
struct Found {
    songs: Vec<PathBuf>,
    name: String,
    some: String,
    chosen: bool,
}
struct Memory {
    path: PathBuf,
    title: String,
    artist: String,
    spotify: bool,
    plays: u32,
    last: u64,
    /// It is in the queue.
    here: bool,
    sure: bool,
    chosen: bool,
    asked: bool,
    /// YouTube says that it is no song.
    other: bool,
}
#[derive(PartialEq)]
enum State {
    Ask,
    Reads,
    Failed(String),
    Found,
}
pub(super) struct Library {
    hunt: Option<Arc<Search>>,
    /// Folders looked through, and songs found.
    far: (usize, usize),
    places: Vec<Found>,
    note: String,
    state: State,
    /// Who uses Chrome here, as folder and name, and whose history this is.
    pub people: Vec<(String, String)>,
    pub who: String,
    songs: Vec<Memory>,
    left: String,
    sure: bool,
    /// What is looked for, and a link; and which of them is written in.
    fields: [Field; 2],
    pub on: Option<usize>,
    /// How many YouTube was asked about, while it is.
    sorting: Option<usize>,
    /// Another number stops those that ask.
    turn: Arc<AtomicUsize>,
    /// When to ask about Chrome by itself.
    pub offer: Option<Instant>,
    sweep: Instant,
}
impl Library {
    pub fn new() -> Library {
        Library {
            hunt: None,
            far: (0, 0),
            places: vec![],
            note: String::new(),
            state: State::Ask,
            people: vec![],
            who: String::new(),
            songs: vec![],
            left: String::new(),
            sure: true,
            fields: Default::default(),
            on: None,
            sorting: None,
            turn: Arc::default(),
            offer: None,
            sweep: Instant::now(),
        }
    }
    /// The songs that are shown, by their numbers.
    fn shown(&self) -> Vec<usize> {
        let find = self.fields[0].string().trim().to_lowercase();
        let fits = |m: &Memory| format!("{} {}", m.title, m.artist).to_lowercase().contains(&find);
        self.songs.iter().enumerate().filter(|(_, m)| !m.other && m.sure == self.sure && fits(m)).map(|(i, _)| i).collect()
    }
    fn shelf(&self, sure: bool) -> usize {
        self.songs.iter().filter(|m| !m.other && m.sure == sure).count()
    }
    fn chosen(&self) -> impl Iterator<Item = &Memory> {
        self.songs.iter().filter(|m| m.chosen && !m.here && !m.other)
    }
    /// Whether there is something YouTube could be asked about.
    fn sorts(&self) -> bool {
        self.sorting.is_some() || !self.sure && self.songs.iter().any(|m| !m.sure && !m.other && !m.asked && !m.spotify)
    }
    pub fn field(&mut self) -> Option<&mut Field> {
        if matches!(self.state, State::Ask | State::Reads) {
            return None;
        }
        self.on.map(|i| &mut self.fields[i])
    }
    /// Somebody writes: without having chosen where, it is what they look for.
    pub fn write(&mut self) -> Option<&mut Field> {
        if self.state == State::Found {
            self.on.get_or_insert(0);
        }
        self.field()
    }
    pub fn link(&self) -> Option<String> {
        (self.on == Some(1)).then(|| self.fields[1].string())
    }
    /// Escape empties the search first.
    pub fn empties(&mut self) -> bool {
        let full = self.on == Some(0) && !self.fields[0].string().is_empty();
        if full {
            self.fields[0] = Field::default();
        }
        full
    }
    pub fn foot(&self, chrome: bool) -> f32 {
        let has = if chrome { self.state == State::Found } else { !self.places.is_empty() };
        if has {
            FOOT
        } else {
            0.0
        }
    }
    fn stop_search(&mut self) {
        if let Some(h) = self.hunt.take() {
            h.stop();
        }
    }
    fn stop_asking(&mut self) {
        self.turn.fetch_add(1, Relaxed);
        self.sorting = None;
    }
    /// Its card was closed.
    pub fn closed(&mut self, chrome: bool) {
        if chrome {
            self.stop_asking();
            self.on = None;
        } else {
            self.stop_search();
        }
    }
}
fn many(n: usize, one: &str) -> String {
    format!("{} {one}{}", count(n), if n == 1 { "" } else { "s" })
}
/// With a comma for every three digits.
fn count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
/// The number of a song at YouTube or Spotify, from a link.
fn linked(text: &str) -> Option<(&'static str, String)> {
    match web::place(text.trim())? {
        web::Place::Video { id, .. } => Some((web::YOUTUBE, id.to_owned())),
        web::Place::Track(id) => Some((web::SPOTIFY, id.to_owned())),
        _ => None,
    }
}
/// The same colour for the same name, every time.
fn tint(name: &str) -> f32 {
    name.chars().fold(7, |n: u32, c| (n * 31 + c as u32) % 360) as f32
}

impl Player {
    pub(super) fn gets(&mut self, what: Get) {
        match what {
            Get::Search => self.search_pc(),
            Get::Place(i) => {
                if let Some(p) = self.library.places.get_mut(i) {
                    p.chosen ^= true;
                }
            }
            Get::TakePlaces => {
                let songs: Vec<PathBuf> = std::mem::take(&mut self.library.places).into_iter().filter(|p| p.chosen).flat_map(|p| p.songs).collect();
                self.close_all();
                if !songs.is_empty() {
                    self.add(songs);
                }
            }
            Get::Chrome => self.open_chrome(),
            Get::Allow => {
                self.prefs.set("chrome", true);
                self.read_history(String::new());
            }
            Get::Refuse | Get::Forget => {
                self.prefs.set("chrome", false);
                (self.library.songs, self.library.people) = (vec![], vec![]);
                self.close_all();
                self.say(if what == Get::Refuse { "Your history stays unread" } else { "Rusty Music does not read your history any more" });
            }
            Get::Shelf(sure) => {
                self.library.sure = sure;
                self.turn_card(f32::MAX);
            }
            Get::Song(i) => {
                if let Some(m) = self.library.songs.get_mut(i).filter(|m| !m.here) {
                    m.chosen ^= true;
                }
            }
            Get::Hear(i) => {
                let Some(m) = self.library.songs.get(i) else { return };
                let (path, id) = (m.path.clone(), remote::id(&m.path));
                self.close_all();
                match self.files.iter().position(|t| remote::id(&t.path) == id) {
                    Some(i) => self.select(i, true, None),
                    None => self.open_files(vec![path]),
                }
            }
            Get::Sort => self.sort_songs(),
            Get::TakeSongs => {
                let all: Vec<PathBuf> = self.library.chosen().map(|m| m.path.clone()).collect();
                if self.prefs.on("suggest", true) {
                    // Chrome knows for longer what is liked.
                    for m in self.library.chosen() {
                        self.plays.known(&remote::id(&m.path), m.plays, m.last);
                    }
                    let _ = self.plays.save(&self.dir.join("plays.json"));
                    self.thought = None;
                }
                self.close_all();
                if !all.is_empty() {
                    self.add(all);
                }
            }
        }
    }

    // This PC.
    fn search_pc(&mut self) {
        self.close_all();
        self.library.stop_search();
        let new = Arc::new(Search::default());
        let l = &mut self.library;
        (l.hunt, l.far, l.places) = (Some(new.clone()), (0, 0), vec![]);
        l.note = "Looking through your folders".into();
        l.sweep = Instant::now();
        let tell = self.proxy.clone();
        thread::spawn(move || {
            let (at, watched, news) = (Instant::now(), new.clone(), tell.clone());
            // It says how far it is until it has ended.
            thread::spawn(move || {
                while let Some((folders, songs)) = watched.wait(Duration::from_millis(80)) {
                    let _ = news.send_event(Action::Searching(folders, songs));
                }
            });
            let songs = new.run(search::drives());
            let _ = tell.send_event(Action::Searched(new, songs, at.elapsed()));
        });
        self.open(What::Finder);
    }
    pub(super) fn searching(&mut self, folders: usize, songs: usize) {
        if self.library.hunt.is_some() {
            self.library.far = (folders, songs);
            self.library.note = format!("{} looked through", many(folders, "folder"));
            self.fresh = true;
        }
    }
    pub(super) fn searched(&mut self, which: &Arc<Search>, songs: Vec<PathBuf>, time: Duration) {
        // An older search has nothing to say any more.
        if !self.library.hunt.as_ref().is_some_and(|h| Arc::ptr_eq(h, which)) {
            return;
        }
        self.library.hunt = None;
        let (all, known): (usize, Vec<PathBuf>) = (songs.len(), self.files[..self.queued].iter().map(|t| t.path.clone()).collect());
        let place = |(dir, songs): (PathBuf, Vec<PathBuf>)| Found {
            name: dir.file_name().map_or(dir.to_string_lossy(), |n| n.to_string_lossy()).into_owned(),
            some: songs.iter().take(4).map(|s| remote::names(s).0).collect::<Vec<_>>().join(" · "),
            songs,
            chosen: true,
        };
        self.library.places = search::by_folder(songs, &known).into_iter().map(place).collect();
        let new = self.library.places.iter().map(|p| p.songs.len()).sum::<usize>();
        self.library.far.1 = new;
        let old = if all > new { format!(" · {} in your queue", count(all - new)) } else { String::new() };
        self.library.note = format!("new song{} in {:.1} seconds{old}", if new == 1 { "" } else { "s" }, time.as_secs_f32());
        self.fresh = true;
    }

    // Chrome.
    /// Once, by itself: when there is a Chrome and nobody has said yes or no.
    pub(super) fn offer_chrome(&mut self) {
        self.library.offer = None;
        if !self.playing && self.cards.is_empty() && !self.typing && self.window.is_visible() {
            self.open_chrome();
        }
    }
    fn open_chrome(&mut self) {
        self.close_all();
        self.library.state = State::Ask;
        if self.prefs.on("chrome", false) {
            self.read_history(String::new());
        }
        self.open(What::Chrome);
    }
    pub(super) fn read_history(&mut self, who: String) {
        self.library.stop_asking();
        let l = &mut self.library;
        (l.state, l.fields, l.on, l.sure, l.sweep) = (State::Reads, Default::default(), None, true, Instant::now());
        l.songs.clear();
        let (dir, tell) = (self.dir.clone(), self.proxy.clone());
        thread::spawn(move || {
            let chrome = history::chrome();
            let people = chrome.as_deref().map(history::profiles).unwrap_or_default();
            // Nobody else than those who are in the list.
            let who = people.iter().find(|p| p.0 == who).or(people.first()).map(|p| p.0.clone());
            let what = match (&who, chrome) {
                (Some(who), Some(chrome)) => history::read(&chrome, who, &dir).map_err(|e| {
                    eprintln!("Cannot read the history {e}");
                    "Chrome is using its history. Close Chrome and try again.".to_owned()
                }),
                _ => Err("Chrome has no history on this PC.".to_owned()),
            };
            let _ = tell.send_event(Action::Recalled(people, who.unwrap_or_default(), what));
        });
    }
    pub(super) fn recalled(&mut self, people: Vec<(String, String)>, who: String, what: Result<history::Findings, String>) {
        // The card may be gone, or the permission.
        if self.library.state != State::Reads || !self.prefs.on("chrome", false) || !self.cards.iter().any(Card::is_chrome) {
            return;
        }
        self.fresh = true;
        let mine: HashSet<String> = self.files[..self.queued].iter().map(|t| remote::id(&t.path)).collect();
        let l = &mut self.library;
        (l.people, l.who) = (people, who);
        let all = match what {
            Err(why) => return l.state = State::Failed(why),
            Ok(all) => all,
        };
        let parts: Vec<String> = [(all.videos, "other video"), (all.reels, "reel")].into_iter().filter(|p| p.0 > 0).map(|p| many(p.0, p.1)).collect();
        l.left = if parts.is_empty() { String::new() } else { format!(" · {} left out", parts.join(" and ")) };
        let memory = |f: history::Found| {
            let (title, artist) = remote::names(&f.path);
            let (here, sure) = (mine.contains(&remote::id(&f.path)), f.verdict == Verdict::Song);
            let spotify = matches!(web::of(&f.path), Some((web::SPOTIFY, _)));
            Memory { path: f.path, title, artist, spotify, plays: f.plays, last: f.last, here, sure, chosen: sure && !here, asked: false, other: false }
        };
        l.songs = all.songs.into_iter().map(memory).collect();
        l.sure = l.songs.iter().any(|m| m.sure);
        l.state = if l.songs.is_empty() { State::Failed(format!("songs you played{}", l.left)) } else { State::Found };
    }
    /// YouTube knows which of its videos are music. It is asked only when this is clicked.
    fn sort_songs(&mut self) {
        if self.library.sorting.is_some() {
            return;
        }
        self.library.sorting = Some(0);
        let turn = self.library.turn.fetch_add(1, Relaxed) + 1;
        let (now, tell) = (self.library.turn.clone(), self.proxy.clone());
        let open = |(i, m): (usize, &Memory)| (!m.sure && !m.other && !m.asked && !m.spotify).then(|| Some((i, web::of(&m.path)?.1.to_owned()))).flatten();
        let all: Vec<(usize, String)> = self.library.songs.iter().enumerate().filter_map(open).take(60).collect();
        thread::spawn(move || {
            for (i, id) in all {
                if now.load(Relaxed) != turn {
                    return;
                }
                // Less than a minute is a reel, whoever made it.
                let music = online::music(&id).ok().flatten().map(|(music, long)| music && long >= 60);
                let _ = tell.send_event(Action::Checked(i, music));
                thread::sleep(Duration::from_millis(400));
            }
            let _ = tell.send_event(Action::CheckedAll);
        });
    }
    pub(super) fn checked(&mut self, i: usize, music: Option<bool>) {
        let (Some(n), Some(m)) = (&mut self.library.sorting, self.library.songs.get_mut(i)) else { return };
        *n += 1;
        m.asked = true;
        if let Some(music) = music {
            (m.sure, m.chosen, m.other) = (music, music && !m.here, !music);
        }
        self.fresh = true;
    }
    pub(super) fn checked_all(&mut self) {
        self.library.sorting = None;
        self.fresh = true;
    }
    /// Play the song behind a link; false if it is none.
    pub(super) fn follow(&mut self, text: &str) -> bool {
        if let Some(code) = crate::room::read(text) {
            self.close_all();
            self.enter_room(Some(code));
            self.say("Going to your friend…");
            return true;
        }
        if let Some((service, kind, id)) = web::list(text) {
            self.say(if kind == "album" { "Getting the album…" } else { "Getting the playlist…" });
            let tell = self.proxy.clone();
            thread::spawn(move || {
                let all = crate::music::list((service, kind, &id)).map_err(|e| eprintln!("Cannot get the list {e}")).ok();
                let _ = tell.send_event(Action::Listed(all));
            });
            return true;
        }
        let Some((service, id)) = linked(text) else { return false };
        self.say("Following the link…");
        let tell = self.proxy.clone();
        thread::spawn(move || {
            let name = online::title_of(service, &id).map_err(|e| eprintln!("Cannot follow the link {e}")).ok();
            let _ = tell.send_event(Action::Linked(name.map(|n| web::path(service, &id, &n))));
        });
        true
    }
    /// The link that was written down there.
    pub(super) fn follow_written(&mut self) {
        let Some(text) = self.library.link() else { return };
        if self.follow(&text) {
            self.library.fields[1] = Field::default();
            self.close_all();
        } else {
            self.say("That is no link to YouTube or Spotify");
        }
    }

    // What the cards look like.
    pub(super) fn finder_high(&self) -> f32 {
        let l = &self.library;
        TOP + TALLY + l.places.len() as f32 * PLACE + if l.places.is_empty() { 0.0 } else { 12.0 } + 46.0 + l.foot(false)
    }
    pub(super) fn chrome_high(&self) -> f32 {
        let l = &self.library;
        match l.state {
            State::Ask => TOP + 420.0,
            State::Reads => TOP + TALLY + 10.0,
            State::Failed(_) => TOP + TALLY + 2.0 * 48.0 + 20.0,
            State::Found => TOP + TALLY + 88.0 + l.shown().len() as f32 * SONG + 36.0 + if l.sorts() { 3.0 } else { 2.0 } * 48.0 + 14.0 + FOOT,
        }
    }
    /// The covers of the songs that can be seen and are in the queue. Nobody is asked for those of the others.
    pub(super) fn chrome_covers(&mut self, scroll: f32, view: f32) -> HashMap<usize, Rc<Bitmap>> {
        if self.library.state != State::Found {
            return HashMap::new();
        }
        let first = ((scroll - TALLY - 88.0) / SONG).max(0.0) as usize;
        let all: Vec<usize> = self.library.shown().into_iter().skip(first).take((view / SONG) as usize + 2).filter(|i| self.library.songs[*i].here).collect();
        all.into_iter().filter_map(|i| Some((i, self.picture(&self.library.songs[i].path.clone(), 72)?))).collect()
    }
    /// The number that was found, beside something that turns while it is looked for.
    fn tally(&self, g: &Painter, a: Rect, y: f32, number: &str, note: &str, live: bool) {
        let p = self.palette;
        let c = rect(18.0, y + 4.0, 58.0, 58.0);
        g.circle(c.cx(), c.cy(), 29.0, rgb(0x101014));
        for r in 1..=5 {
            let r = r as f32 * 5.0;
            g.stroke(rect(c.cx() - r, c.cy() - r, 2.0 * r, 2.0 * r), r, 1.0, Color::WHITE.alpha(0.12));
        }
        if live && !self.prefs.on("calm", false) {
            // A beam that goes round, brighter towards its front.
            let front = self.library.sweep.elapsed().as_secs_f32() / 1.1 * std::f32::consts::TAU;
            let n = (58.0 * g.scale).ceil() as usize;
            let mut px = Vec::with_capacity(n * n * 4);
            for i in 0..n * n {
                let at = |v: usize| (v as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let (x, y) = (at(i % n), at(i / n));
                let back = ((front - y.atan2(x)) / std::f32::consts::TAU).rem_euclid(1.0);
                let v = (1.0 - back / 0.45).max(0.0) * 0.85 * ((1.0 - x.hypot(y)) * 29.0).clamp(0.0, 1.0);
                px.extend([p.accent.b, p.accent.g, p.accent.r, 1.0].map(|c| (c * v * 255.0) as u8));
            }
            g.image(&Bitmap::new(n as u32, n as u32, px), c, 0.0, 1.0);
            self.moving.set(true);
        }
        g.circle(c.cx(), c.cy(), 9.3, p.accent);
        let w = rect(c.right() + 14.0, y + 6.0, a.w - c.right() - 28.0, 36.0);
        g.text(number, w, style(32.0, 600, p.text));
        g.text(note, rect(w.x, y + 43.0, w.w, 18.0), style(12.0, 400, p.dim));
    }
    /// `on` is how far it is chosen.
    fn tick(&self, g: &Painter, x: f32, cy: f32, on: f32, faint: f32) {
        let p = self.palette;
        g.stroke(rect(x, cy - 11.0, 22.0, 22.0), 11.0, 1.5, rgb(0x787880).alpha(0.6 * (1.0 - on)));
        if on > 0.02 {
            let k = 0.5 + 0.5 * on;
            g.circle(x + 11.0, cy, 11.0 * k, p.accent.alpha(faint * on));
            g.icon("tick", rect(x + 11.0 - 7.0 * k, cy - 7.0 * k, 14.0 * k, 14.0 * k), p.on_accent.alpha(p.on_accent.a * on), false);
        }
    }
    /// The large button below. It says how many there are.
    fn take(&self, g: &Painter, a: Rect, n: usize, none: &str, what: Get, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        let b = rect(14.0, a.h - FOOT + 8.0, a.w - 28.0, 46.0);
        if n == 0 {
            g.fill(b, 14.0, p.solid.mix(p.text, 0.16));
            return g.text(none, b, style(15.5, 600, p.dim).middle());
        }
        let (warm, size) = (self.warm(Spot::Do(Do::Get(what))), 1.0 - (1.0 - self.size_of(Spot::Do(Do::Get(what)))) * 0.25);
        g.fill(b.center(b.w * size, b.h * size), 14.0, p.accent.alpha(1.0 - 0.12 * warm));
        g.text(&format!("Add {}", many(n, "song")), b, style(15.5, 600, p.on_accent).middle());
        spots.push((b, Spot::Do(Do::Get(what))));
    }
    pub(super) fn draw_finder(&self, g: &mut Painter, a: Rect, scroll: f32, spots: &mut Vec<(Rect, Spot)>) {
        let (p, l) = (self.palette, &self.library);
        let foot = l.foot(false);
        g.clip(rect(1.0, TOP, a.w - 2.0, a.h - TOP - foot.max(1.0)));
        let mut y = TOP + scroll + 6.0;
        self.tally(g, a, y, &count(l.far.1), &l.note, l.hunt.is_some());
        y += TALLY - 6.0;
        if !l.places.is_empty() {
            g.fill(rect(14.0, y, a.w - 28.0, l.places.len() as f32 * PLACE), 14.0, self.cell_colors().0);
        }
        for (i, f) in l.places.iter().enumerate() {
            let r = rect(14.0, y + i as f32 * PLACE, a.w - 28.0, PLACE);
            let act = Spot::Do(Do::Get(Get::Place(i)));
            spots.push((r, act));
            if !g.sees(r) {
                continue;
            }
            if i > 0 {
                g.fill(rect(r.x + 46.0, r.y, r.w - 46.0, 1.0), 0.0, self.cell_colors().2);
            }
            g.fill(r.inset(3.0, 3.0), 11.0, p.text.alpha(0.06 * self.warm(act)));
            self.tick(g, r.x + 12.0, r.cy(), self.lit(act, f.chosen), 1.0);
            let n = count(f.songs.len());
            let wide = g.measure(&n, 13.0, 400) + 2.0;
            g.text(&n, rect(r.right() - 14.0 - wide, r.y, wide, r.h), style(13.0, 400, p.dim).right());
            let w = rect(r.x + 46.0, r.y + 6.0, r.w - 46.0 - 26.0 - wide, 19.0);
            g.text(&f.name, w, style(14.0, 600, p.text));
            g.text(&f.some, rect(w.x, w.y + 18.0, w.w, 17.0), style(12.0, 400, p.dim));
        }
        y += l.places.len() as f32 * PLACE + if l.places.is_empty() { 0.0 } else { 12.0 };
        let note = "Voice messages, WhatsApp audio, ringtones and sounds of games are left out.";
        g.text(note, rect(20.0, y, a.w - 40.0, 34.0), TextStyle { wrap: true, ..style(12.0, 400, p.dim) });
        g.unclip();
        if foot > 0.0 {
            let n = l.places.iter().filter(|f| f.chosen).map(|f| f.songs.len()).sum();
            self.take(g, a, n, "Choose a folder", Get::TakePlaces, spots);
        }
        self.draw_top(g, a, "Songs on this PC", spots);
    }
    fn draw_ask(&self, g: &mut Painter, a: Rect, y: f32, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        let tile = |g: &Painter, t: Rect, round: f32, name: &str, col: u32, size: f32| {
            let col = rgb(col);
            g.fill_gradient(t, round, &[(0.0, col.mix(Color::WHITE, 0.16)), (1.0, col)], false);
            g.icon(name, t.center(size, size), Color::WHITE, false);
        };
        tile(g, rect(a.w / 2.0 - 29.0, y + 14.0, 58.0, 58.0), 14.0, "web", 0x30d158, 34.0);
        g.text("Find the songs you played in Chrome?", rect(14.0, y + 84.0, a.w - 28.0, 26.0), style(18.0, 600, p.text).middle());
        let text = "Rusty Music can look in your history for music from YouTube and Spotify.";
        g.text(text, rect(28.0, y + 113.0, a.w - 56.0, 40.0), TextStyle { wrap: true, ..style(13.5, 400, p.dim).middle() });
        let all = rect(14.0, y + 166.0, a.w - 28.0, 3.0 * 52.0);
        g.fill(all, 14.0, self.cell_colors().0);
        for (i, (icon, col, name, more)) in [
            ("tile-screen", 0x0a84ff, "Stays on this PC", "Read only when you open this window"),
            ("searchIcon", 0xff9500, "Only YouTube and Spotify", "Other pages are not looked at"),
            ("tile-lock", 0x5e5ce6, "Nothing is sent", "Except the songs you choose to play or add"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(all.x, all.y + i as f32 * 52.0, all.w, 52.0);
            if i > 0 {
                g.fill(rect(r.x + 52.0, r.y, r.w - 52.0, 1.0), 0.0, self.cell_colors().2);
            }
            tile(g, rect(r.x + 12.0, r.cy() - 14.0, 28.0, 28.0), 7.0, icon, col, 17.0);
            g.text(name, rect(r.x + 52.0, r.y + 7.0, r.w - 62.0, 20.0), style(14.5, 400, p.text));
            g.text(more, rect(r.x + 52.0, r.y + 26.0, r.w - 62.0, 18.0), style(12.5, 400, p.dim));
        }
        let (yes, no) = (rect(14.0, all.bottom() + 14.0, all.w, 46.0), rect(14.0, all.bottom() + 64.0, all.w, 34.0));
        let hot = |w| self.hot(Do::Get(w));
        g.fill(yes, 14.0, p.accent.alpha(1.0 - 0.12 * self.warm(Spot::Do(Do::Get(Get::Allow)))));
        g.text("Allow", yes, style(16.0, 600, p.on_accent).middle());
        g.text("Not now", no, style(16.0, 600, p.accent.alpha(if hot(Get::Refuse) { 0.7 } else { 1.0 })).middle());
        spots.extend([(yes, Spot::Do(Do::Get(Get::Allow))), (no, Spot::Do(Do::Get(Get::Refuse)))]);
    }
    /// A line to write in, or what it is for.
    fn line(&self, g: &mut Painter, r: Rect, i: usize, hint: &str, spots: &mut Vec<(Rect, Spot)>) {
        let (p, f, on) = (self.palette, &self.library.fields[i], self.library.on == Some(i));
        if f.string().is_empty() {
            g.text(hint, r.offset(if on { 3.0 } else { 0.0 }, 0.0), style(14.5, 400, p.dim));
        }
        if on || !f.string().is_empty() {
            f.draw(g, r, style(14.5, 400, p.text), on, p.accent);
        }
        spots.push((r, Spot::Do(Do::Field(i))));
    }
    pub(super) fn draw_chrome(&self, g: &mut Painter, a: Rect, scroll: f32, covers: &HashMap<usize, Rc<Bitmap>>, spots: &mut Vec<(Rect, Spot)>) {
        let (p, l, (cell, press, split)) = (self.palette, &self.library, self.cell_colors());
        let foot = l.foot(true);
        g.clip(rect(1.0, TOP, a.w - 2.0, a.h - TOP - foot.max(1.0)));
        let mut y = TOP + scroll;
        match &l.state {
            State::Ask => self.draw_ask(g, a, y, spots),
            State::Reads => self.tally(g, a, y + 6.0, "…", "Reading your history", true),
            State::Failed(why) => self.tally(g, a, y + 6.0, "0", why, false),
            State::Found => {
                self.tally(g, a, y + 6.0, &count(l.shelf(true)), &format!("songs you played{}", l.left), false);
                y += TALLY;
                let find = rect(14.0, y, a.w - 28.0, 36.0);
                g.fill(find, 11.0, rgb(0x787880).alpha(0.24));
                g.icon("searchIcon", rect(find.x + 11.0, find.cy() - 8.0, 16.0, 16.0), p.dim, false);
                self.line(g, rect(find.x + 36.0, find.y, find.w - 46.0, find.h), 0, "Search", spots);
                y += 44.0;
                let tabs = rect(14.0, y, a.w - 28.0, 32.0);
                g.fill(tabs, 9.0, rgb(0x787880).alpha(0.24));
                let (half, goal) = ((tabs.w - 4.0) / 2.0, !l.sure as u8 as f32);
                self.pill(g, rect(tabs.x + 2.0 + half * self.glide(Go::Shelf, goal, goal, 60.0), tabs.y + 2.0, half, 28.0));
                for (i, (name, sure)) in [("Songs", true), ("Not sure", false)].into_iter().enumerate() {
                    let b = rect(tabs.x + 2.0 + i as f32 * (tabs.w - 4.0) / 2.0, tabs.y + 2.0, (tabs.w - 4.0) / 2.0, 28.0);
                    g.text(&format!("{name} {}", count(l.shelf(sure))), b, style(13.0, if l.sure == sure { 600 } else { 400 }, p.text).middle());
                    spots.push((b, Spot::Do(Do::Get(Get::Shelf(sure)))));
                }
                y += 44.0;
                let some = l.shown();
                if !some.is_empty() {
                    g.fill(rect(14.0, y, a.w - 28.0, some.len() as f32 * SONG), 14.0, cell);
                }
                for (n, i) in some.iter().enumerate() {
                    self.draw_memory(g, rect(14.0, y + n as f32 * SONG, a.w - 28.0, SONG), *i, n > 0, covers.get(i).map(|b| &**b), spots);
                }
                y += some.len() as f32 * SONG;
                let note = match (some.is_empty(), l.fields[0].string().trim().is_empty()) {
                    (false, _) => "Choose what to add to your queue, or play a song at once.",
                    (_, false) => "Nothing has that name.",
                    _ => "Nothing here.",
                };
                g.text(note, rect(28.0, y + 7.0, a.w - 56.0, 18.0), style(12.0, 400, p.dim));
                y += 36.0;
            }
        }
        if matches!(l.state, State::Found | State::Failed(_)) {
            if l.state != State::Found {
                y += TALLY + 6.0;
            }
            let sorts = l.state == State::Found && l.sorts();
            let n = if sorts { 3 } else { 2 };
            let all = rect(14.0, y, a.w - 28.0, n as f32 * 48.0);
            g.fill(all, 14.0, cell);
            let mut row = |g: &mut Painter, r: Rect, i: usize| {
                let tile = |g: &Painter, name: &str, col: u32| {
                    let t = rect(r.x + 12.0, r.cy() - 14.0, 28.0, 28.0);
                    g.fill_gradient(t, 7.0, &[(0.0, rgb(col).mix(Color::WHITE, 0.16)), (1.0, rgb(col))], false);
                    g.icon(name, t.center(17.0, 17.0), Color::WHITE, false);
                };
                let hot = |w| press.alpha(press.a * self.warm(Spot::Do(Do::Get(w))));
                match i {
                    0 => {
                        g.fill(r, 14.0, hot(Get::Sort));
                        tile(g, "tile-star", 0xff375f);
                        let text = l.sorting.map_or("Let YouTube sort these".into(), |n| if n == 0 { "Asking YouTube…".into() } else { format!("Asking YouTube… {n}") });
                        g.text(&text, rect(r.x + 52.0, r.y, r.w - 60.0, r.h), style(14.5, 400, p.text));
                        spots.push((r, Spot::Do(Do::Get(Get::Sort))));
                    }
                    1 => {
                        tile(g, "path", 0x0a84ff);
                        self.line(g, rect(r.x + 52.0, r.y, r.w - 62.0, r.h), 1, "Paste a link from YouTube or Spotify", spots);
                    }
                    _ => {
                        g.fill(r, 14.0, hot(Get::Forget));
                        g.text("Stop reading the history", r, style(14.5, 400, self.bad()).middle());
                        spots.push((r, Spot::Do(Do::Get(Get::Forget))));
                    }
                }
            };
            for k in 0..n {
                let r = rect(all.x, all.y + k as f32 * 48.0, all.w, 48.0);
                row(g, r, k + 3 - n);
                if k > 0 {
                    g.fill(rect(r.x + 14.0, r.y, r.w - 14.0, 1.0), 0.0, split);
                }
            }
        }
        g.unclip();
        if foot > 0.0 {
            self.take(g, a, l.chosen().count(), "Choose songs", Get::TakeSongs, spots);
        }
        self.draw_top(g, a, "Songs from Chrome", spots);
        if let Some((_, name)) = l.people.iter().find(|x| x.0 == l.who).filter(|_| l.people.len() > 1 && l.state != State::Ask) {
            let b = rect(12.0, 11.0, g.measure(name, 13.0, 400).min(76.0) + 24.0, 30.0);
            let what = Do::Ask(Which::Person);
            g.fill(b, 9.0, p.text.alpha(if self.hot(what) { 0.13 } else { 0.07 }));
            g.text(name, rect(b.x + 8.0, b.y, b.w - 24.0, b.h), style(13.0, 400, p.text));
            g.icon("tile-choose", rect(b.right() - 16.0, b.cy() - 6.0, 12.0, 12.0), p.dim, false);
            spots.push((b, Spot::Do(what)));
        }
    }
    fn draw_memory(&self, g: &Painter, r: Rect, i: usize, line: bool, cover: Option<&Bitmap>, spots: &mut Vec<(Rect, Spot)>) {
        let (p, m) = (self.palette, &self.library.songs[i]);
        let (all, hear) = (Spot::Do(Do::Get(Get::Song(i))), Spot::Do(Do::Get(Get::Hear(i))));
        let b = rect(r.right() - 42.0, r.cy() - 15.0, 30.0, 30.0);
        if !m.here {
            spots.push((r, all));
        }
        spots.push((b, hear));
        if !g.sees(r) {
            return;
        }
        if line {
            g.fill(rect(r.x + 98.0, r.y, r.w - 98.0, 1.0), 0.0, self.cell_colors().2);
        }
        self.tick(g, r.x + 12.0, r.cy(), self.lit(all, m.here || m.chosen), if m.here { 0.4 } else { 1.0 });
        let art = rect(r.x + 46.0, r.cy() - 21.0, 42.0, 42.0);
        match cover {
            Some(b) => g.image(b, art, 9.0, 1.0),
            None => {
                let h = tint(if m.artist.is_empty() { &m.title } else { &m.artist });
                g.fill_gradient(art, 9.0, &[(0.0, Color::from_hsl(h, 0.58, 0.56)), (1.0, Color::from_hsl((h + 46.0) % 360.0, 0.56, 0.32))], false);
                g.icon("music", art.center(19.0, 19.0), Color::WHITE.alpha(0.85), false);
            }
        }
        let lit = if m.here { 1.0 } else { self.warm(hear) };
        g.circle(b.cx(), b.cy(), 15.0 * self.size_of(hear), rgb(0x787880).alpha(0.22).mix(p.accent.alpha(0.2), lit));
        g.icon("play", b.center(15.0, 15.0), p.dim.mix(p.accent, lit), true);
        let n = format!("{}×", m.plays);
        let wide = g.measure(&n, 13.0, 400) + 2.0;
        g.text(&n, rect(b.x - 10.0 - wide, r.y, wide, r.h), style(13.0, 400, p.dim).right());
        let w = rect(art.right() + 10.0, r.y + 10.0, b.x - 20.0 - wide - art.right() - 10.0, 20.0);
        g.text(&m.title, w, style(14.5, 600, p.text));
        let site = match (m.here, m.spotify) {
            (true, _) => "In your queue",
            (_, true) => "Spotify",
            _ => "YouTube",
        };
        g.text(&if m.artist.is_empty() { site.to_owned() } else { format!("{} · {site}", m.artist) }, w.offset(0.0, 20.0), style(12.5, 400, p.dim));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_and_links_are_read() {
        assert_eq!([0, 999, 1000, 1234567].map(count), ["0", "999", "1,000", "1,234,567"]);
        assert_eq!((many(1, "song"), many(2, "song")), ("1 song".into(), "2 songs".into()));
        assert_eq!(linked(" https://youtu.be/dQw4w9WgXcQ?t=3\n"), Some((web::YOUTUBE, "dQw4w9WgXcQ".into())));
        assert_eq!(linked("https://www.youtube.com/shorts/dQw4w9WgXcQ"), None);
        assert_eq!(linked("https://example.com/watch?v=dQw4w9WgXcQ"), None);
        assert!(tint("a") == tint("a") && tint("Adele") < 360.0);
    }
    #[test]
    fn songs_are_kept_apart() {
        let song = |title: &str, sure, here| Memory {
            path: web::path(web::YOUTUBE, "dQw4w9WgXcQ", title),
            title: title.into(),
            artist: "Somebody".into(),
            spotify: false,
            plays: 1,
            last: 0,
            here,
            sure,
            chosen: sure && !here,
            asked: false,
            other: false,
        };
        let mut l = Library::new();
        l.songs = vec![song("One", true, false), song("Two", false, false), song("Three", true, true)];
        l.state = State::Found;
        assert_eq!((l.shown(), l.shelf(false), l.chosen().count(), l.sorts()), (vec![0, 2], 1, 1, false));
        l.write().unwrap().write("thr");
        assert_eq!(l.shown(), [2]);
        assert!(l.empties() && !l.empties());
        l.sure = false;
        assert!(l.shown() == [1] && l.sorts());
        l.songs[1].other = true;
        assert!(l.shown().is_empty() && !l.sorts());
        l.state = State::Ask;
        assert!(l.write().is_none(), "nothing to write in");
    }
}
