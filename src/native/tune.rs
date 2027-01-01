//! The search: write the name of a song, and play it at once. Your own songs come first, then what YouTube Music
//! knows, which the program asks: songs, who sings, albums and playlists. At the top of the window the list grows out
//! of the bar, as a card that covers it; on the desktop out of the glass there, see quest.rs.
use super::{
    cards::{Field, TOP},
    *,
};
use crate::{
    alike::Ranker,
    music::{self, Found, Known},
};

/// How long nobody writes before somebody is asked, and before somebody guesses how it goes on.
const REST: Duration = Duration::from_millis(300);
const HINT: Duration = Duration::from_millis(110);
pub(super) const ROW: f32 = 54.0;
const HEAD: f32 = 30.0;
const CHIPS: f32 = 44.0;
/// So many songs come before the artists and albums.
const FIRST: usize = 6;
/// So many searches are remembered.
const PAST: usize = 8;
const WIDE: f32 = 700.0;
#[derive(Default)]
pub(super) struct Tunes {
    pub field: Field,
    /// What was asked for last; answers to anything else come too late.
    words: String,
    turn: u32,
    pub due: Option<Instant>,
    pub hint: Option<Instant>,
    asks: bool,
    /// Enter was pressed before there was an answer: the first song is played.
    first: bool,
    found: Option<Found>,
    guesses: Vec<String>,
    /// Those of the songs that are here that fit, the best first, and where they were.
    own: Vec<(usize, PathBuf)>,
    art: HashMap<usize, Rc<Bitmap>>,
    /// The arrows chose what is lit.
    pub led: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Line {
    Head(&'static str),
    /// It was written in a wrong way, and this was looked for.
    Meant,
    /// How it could go on.
    Chips,
    /// Something that was looked for before.
    Past(usize),
    Own(usize),
    Found(usize),
    /// The radio of who sings, if that was written, and of the others.
    Radio,
    Star(usize),
    /// An album or a playlist.
    Whole(usize),
    Ghost,
    Nothing,
}
impl Line {
    pub(super) fn high(self) -> f32 {
        match self {
            Line::Head(_) | Line::Meant => HEAD,
            Line::Chips => CHIPS,
            Line::Past(_) => 40.0,
            _ => ROW,
        }
    }
    fn act(self) -> Option<Do> {
        match self {
            Line::Own(i) => Some(Do::Own(i)),
            Line::Found(i) => Some(Do::Found(i)),
            Line::Radio => Some(Do::Radio),
            Line::Star(i) => Some(Do::Star(i)),
            Line::Whole(i) => Some(Do::Whole(i)),
            Line::Past(i) => Some(Do::Past(i)),
            _ => None,
        }
    }
}

impl Tunes {
    /// The song that was found there.
    pub(super) fn path(&self, i: usize) -> Option<PathBuf> {
        self.found.as_ref()?.songs.get(i).map(path_of)
    }
}
impl Player {
    pub(super) fn open_tunes(&mut self) {
        if self.cards.last().is_some_and(|c| matches!(c.what(), What::Tune)) {
            return;
        }
        self.shut_quest();
        self.close_all();
        self.begin_tunes();
        self.open(What::Tune);
    }
    pub(super) fn begin_tunes(&mut self) {
        self.tunes.field.choose();
        self.tunes.led = false;
        self.own_tunes();
    }
    pub(super) fn end_tunes(&mut self) {
        self.close_all();
        self.shut_quest();
        let turn = self.tunes.turn + 1;
        self.tunes = Tunes { turn, ..Default::default() };
    }
    /// Something was written.
    pub(super) fn tune_written(&mut self) {
        let words = self.tunes.field.string().trim().to_owned();
        self.fresh = true;
        if words == self.tunes.words {
            return;
        }
        // One that is written letter by letter may not be whole yet; that takes Enter.
        let pasted = words.chars().count() > self.tunes.words.chars().count() + 8;
        let link = |w: &str| w.starts_with("https://") || crate::room::read(w).is_some();
        if pasted && link(&words) && self.follow(&words) {
            return self.end_tunes();
        }
        let t = &mut self.tunes;
        t.turn += 1;
        (t.first, t.led) = (false, false);
        t.asks = words.chars().count() > 1 && !words.starts_with("https://");
        t.due = t.asks.then(|| Instant::now() + REST);
        t.hint = t.asks.then(|| Instant::now() + HINT);
        if !t.asks {
            (t.found, t.guesses) = (None, vec![]);
            t.art.clear();
        }
        t.words = words;
        if t.asks {
            tube::warm(&self.dir, 60);
        }
        self.over = None;
        self.own_tunes();
        for c in self.cards.iter_mut() {
            c.top();
        }
        self.quest_top();
    }
    /// Which of the songs that are here fit.
    fn own_tunes(&mut self) {
        let words = &self.tunes.words;
        let mut all: Vec<(f32, usize)> = vec![];
        if words.chars().count() > 1 {
            let r = Ranker::new(words);
            all.extend(self.files.iter().enumerate().map(|(i, t)| (r.rank(&t.title, &t.artist), i)).filter(|r| r.0 > 0.0));
            // Of equal ones the first in the queue.
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
        }
        self.tunes.own = all.into_iter().take(4).map(|(_, i)| (i, self.files[i].path.clone())).collect();
    }
    pub(super) fn ask_tunes(&mut self) {
        if self.tunes.hint.is_some_and(|d| d <= Instant::now()) {
            self.tunes.hint = None;
            crate::guess(self.proxy.clone(), self.tunes.turn, self.tunes.words.clone());
        }
        if self.tunes.due.is_some_and(|d| d <= Instant::now()) {
            self.tunes.due = None;
            crate::look_for(self.proxy.clone(), self.tunes.turn, self.tunes.words.clone());
        }
    }
    pub(super) fn guesses_came(&mut self, turn: u32, all: Vec<String>) {
        let t = &mut self.tunes;
        if turn == t.turn && t.words.chars().count() > 1 {
            let words = t.words.to_lowercase();
            t.guesses = all.into_iter().filter(|g| g.to_lowercase() != words).take(6).collect();
            self.fresh = true;
        }
    }
    pub(super) fn tunes_came(&mut self, turn: u32, all: Found) {
        let t = &mut self.tunes;
        if turn != t.turn || !t.asks {
            return;
        }
        t.asks = false;
        t.art.clear();
        t.found = Some(all);
        self.fresh = true;
        // Most often it is the first one that is wanted.
        let best = self.tunes.path(0).filter(|_| self.tunes.own.is_empty());
        self.rests = best.map(|p| (p, Instant::now() + Duration::from_millis(700)));
        if self.tunes.first {
            self.play_first();
        }
    }
    pub(super) fn tune_art(&mut self, turn: u32, i: usize, picture: Vec<u8>) {
        if turn == self.tunes.turn {
            self.tunes.art.insert(i, Bitmap::new(88, 88, picture));
            self.fresh = true;
        }
    }
    /// What was looked for lately, the last one first.
    fn past(&self) -> Vec<&str> {
        self.prefs.all["sought"].as_array().into_iter().flatten().filter_map(Value::as_str).take(PAST).collect()
    }
    /// It was of use, so it may be again.
    fn remember_words(&mut self) {
        let words = self.tunes.words.trim().to_owned();
        if words.chars().count() < 2 || words.starts_with("https://") {
            return;
        }
        let old: Vec<String> = self.past().into_iter().filter(|p| p.to_lowercase() != words.to_lowercase()).map(str::to_owned).collect();
        self.prefs.set("sought", std::iter::once(words).chain(old).take(PAST).collect::<Vec<_>>());
    }
    pub(super) fn forget_words(&mut self) {
        self.prefs.set("sought", Vec::<String>::new());
    }
    /// Look for this instead.
    pub(super) fn write_words_of(&mut self, words: &str) {
        self.tunes.field = Field::new(words, false);
        self.tune_written();
        // Nobody writes on, so nobody has to wait.
        self.tunes.due = self.tunes.asks.then(Instant::now);
    }
    pub(super) fn play_guess(&mut self, i: usize) {
        if let Some(w) = self.tunes.guesses.get(i).cloned() {
            self.write_words_of(&w);
        }
    }
    pub(super) fn play_past(&mut self, i: usize) {
        if let Some(w) = self.past().get(i).map(|w| w.to_string()) {
            self.write_words_of(&w);
        }
    }
    pub(super) fn lines(&self) -> Vec<Line> {
        let t = &self.tunes;
        if t.words.chars().count() < 2 {
            let n = self.past().len();
            return (n > 0).then_some(Line::Head("Lately")).into_iter().chain((0..n).map(Line::Past)).collect();
        }
        let mut all = vec![];
        if !t.guesses.is_empty() {
            all.push(Line::Chips);
        }
        let own: Vec<usize> = t.own.iter().filter(|(i, p)| self.files.get(*i).is_some_and(|f| f.path == *p)).map(|o| o.0).collect();
        if !own.is_empty() {
            all.push(Line::Head("Your songs"));
            all.extend(own.iter().map(|i| Line::Own(*i)));
        }
        if self.sung().is_some() {
            all.extend([Line::Head("Radio"), Line::Radio]);
        }
        let Some(f) = &t.found else {
            if t.asks {
                all.push(Line::Head("Songs"));
                all.extend([Line::Ghost; 5]);
            }
            return all;
        };
        if f.meant.is_some() {
            all.push(Line::Meant);
        }
        let there = |k: &Known| own.iter().any(|i| web::of(&self.files[*i].path).is_some_and(|w| w.1 == k.id));
        let mut part = |name, some: Vec<Line>| {
            if !some.is_empty() {
                all.push(Line::Head(name));
                all.extend(some);
            }
        };
        let mut songs: Vec<Line> = f.songs.iter().enumerate().filter(|(_, k)| !there(k)).map(|(i, _)| Line::Found(i)).collect();
        let more = songs.split_off(songs.len().min(FIRST));
        part("Songs", songs);
        let sung = self.sung();
        part("Artists", (0..f.people.len()).filter(|i| sung.is_none_or(|s| s != f.people[*i].name)).map(Line::Star).collect());
        part("Albums and playlists", (0..f.lists.len()).map(Line::Whole).collect());
        part("More songs", more);
        if all.iter().all(|l| l.act().is_none()) {
            all.push(if t.asks { Line::Ghost } else { Line::Nothing });
        }
        all
    }
    /// The artist whose name was written.
    fn sung(&self) -> Option<&str> {
        let first = |k: &'_ Known| k.artist.split([',', '&']).next().unwrap_or_default().trim().len();
        let f = self.tunes.found.as_ref()?;
        let words = f.meant.as_deref().unwrap_or(&self.tunes.words);
        f.songs.iter().find(|k| music::sings(&k.artist, music::whose(words))).map(|k| &k.artist[..first(k)])
    }
    /// The page of somebody that was found.
    pub(super) fn play_star(&mut self, i: usize) {
        if let Some(name) = self.tunes.found.as_ref().and_then(|f| f.people.get(i)).map(|p| p.name.clone()) {
            self.remember_words();
            self.end_tunes();
            self.meet(&name);
        }
    }
    /// Get an album or a playlist, as if its link had been pasted.
    pub(super) fn get_whole(&mut self, i: usize) {
        let Some(w) = self.tunes.found.as_ref().and_then(|f| f.lists.get(i)).cloned() else { return };
        self.remember_words();
        self.end_tunes();
        self.show();
        self.get_list(w);
    }
    pub(super) fn get_list(&mut self, w: music::Whole) {
        self.say(if w.album { "Getting the album…" } else { "Getting the playlist…" });
        let tell = self.proxy.clone();
        thread::spawn(move || {
            let all = music::whole(&w).map_err(|e| eprintln!("Cannot get the list {e}")).ok();
            let _ = tell.send_event(Action::Listed(all));
        });
    }
    /// Fetch one that was found, without playing it. It goes to the end of the queue.
    pub(super) fn fetch_found(&mut self, i: usize) {
        let Some(path) = self.tunes.found.as_ref().and_then(|f| f.songs.get(i)).map(path_of) else { return };
        self.fetch_path(path);
        // Their places may be others now.
        self.own_tunes();
    }
    pub(super) fn fetch_path(&mut self, path: PathBuf) {
        let at = |me: &Player| me.files.iter().position(|t| web::same(&t.path, &path));
        if at(self).is_none() {
            let mut queue = self.queue();
            queue.push(path.clone());
            self.line_up(queue);
            self.save();
        }
        if let Some(n) = at(self) {
            self.fetch(n);
        }
    }
    pub(super) fn play_radio(&mut self) {
        if let Some(name) = self.sung().map(str::to_owned) {
            self.remember_words();
            self.end_tunes();
            self.tune_in(music::Seed::Artist(name));
        }
    }
    fn play_first(&mut self) {
        // A song is meant, and not the whole radio of somebody.
        let all: Vec<Do> = self.lines().into_iter().filter_map(Line::act).collect();
        if let Some(act) = all.iter().find(|a| matches!(a, Do::Own(_) | Do::Found(_))).or(all.first()) {
            self.perform(*act);
        }
    }
    pub(super) fn play_own(&mut self, i: usize) {
        self.remember_words();
        self.end_tunes();
        self.select(i, true, None);
    }
    pub(super) fn play_found(&mut self, i: usize) {
        let Some(k) = self.tunes.found.as_ref().and_then(|f| f.songs.get(i)).cloned() else { return };
        self.remember_words();
        self.end_tunes();
        self.play_known(k);
    }
    pub(super) fn play_known(&mut self, k: Known) {
        if let Some(i) = self.files.iter().position(|t| web::of(&t.path).is_some_and(|w| w.1 == k.id)) {
            return self.select(i, true, None);
        }
        self.open_files(vec![path_of(&k)]);
    }
    pub(super) fn clear_tunes(&mut self) {
        self.tunes.field = Field::default();
        self.tune_written();
    }
    /// A key while it is open.
    pub(super) fn tune_key(&mut self, key: &Key) {
        match key {
            Key::Escape => self.end_tunes(),
            Key::Enter if self.tunes.words.starts_with("https://") || crate::room::read(&self.tunes.words).is_some() => {
                if self.follow(&self.tunes.words.clone()) {
                    self.end_tunes();
                } else {
                    self.say("That is no link to YouTube or Spotify");
                }
            }
            Key::Enter => match self.over {
                Some(Spot::Do(act)) if self.tunes.led => self.perform(act),
                _ if self.tunes.asks => self.tunes.first = true,
                _ => self.play_first(),
            },
            Key::ArrowDown | Key::ArrowUp | Key::Tab => {
                let (mut y, mut all) = (0.0, vec![]);
                for l in self.lines() {
                    all.extend(l.act().map(|a| (y, a)));
                    y += l.high();
                }
                if all.is_empty() {
                    return;
                }
                let on = all.iter().position(|a| self.tunes.led && self.over == Some(Spot::Do(a.1)));
                let n = all.len();
                let (y, act) = all[if *key == Key::ArrowUp { on.map_or(n - 1, |i| (i + n - 1) % n) } else { on.map_or(0, |i| (i + 1) % n) }];
                self.over = Some(Spot::Do(act));
                self.tunes.led = true;
                match self.cards.last_mut() {
                    Some(c) => c.reveal(TOP + y, ROW),
                    None => self.reveal_quest(y),
                }
                self.fresh = true;
            }
            _ => {
                self.tunes.field.key(key);
                self.tune_written();
            }
        }
    }
    pub(super) fn tunes_room(&self) -> (Rect, f32) {
        let (w, h) = self.size();
        let bar = self.spots.iter().flatten().find(|s| s.1 == Spot::Tune).map_or(rect(w / 2.0, 14.0, 0.0, 36.0), |s| s.0);
        let wide = WIDE.min(w - 24.0);
        let high = TOP + self.lines().iter().map(|l| l.high()).sum::<f32>() + if self.lines().is_empty() { 0.0 } else { 8.0 };
        let y = (bar.cy() - TOP / 2.0).max(8.0);
        (rect((bar.cx() - wide / 2.0).clamp(12.0, (w - wide - 12.0).max(12.0)), y, wide, high.min(h - y - 16.0)), high)
    }
    pub(super) fn draw_tunes(&self, g: &mut Painter, a: Rect, scroll: f32, covers: &HashMap<PathBuf, Rc<Bitmap>>, spots: &mut Vec<(Rect, Spot)>) {
        self.draw_lines(g, rect(1.0, TOP, a.w - 2.0, (a.h - TOP - 1.0).max(0.0)), scroll, self.palette, covers, spots);
        let b = rect(8.0, 8.0, a.w - 16.0, TOP - 16.0);
        g.fill(b, b.h / 2.0, self.palette.text.alpha(0.08));
        self.draw_words_in(g, b, self.palette, true, spots);
    }
    /// The bar with what is written: `b` is all of it.
    pub(super) fn draw_words_in(&self, g: &mut Painter, b: Rect, p: Palette, on: bool, spots: &mut Vec<(Rect, Spot)>) {
        let t = &self.tunes;
        let size = if b.h > 40.0 { 16.0 } else { 14.5 };
        let side = size + 1.5;
        g.icon("searchIcon", rect(b.x + b.h * 0.33, b.cy() - side / 2.0, side, side), if t.asks { p.accent } else { p.dim }, false);
        let from = b.h * 0.33 + side + 10.0;
        let line = rect(b.x + from, b.y, b.w - from - 38.0, b.h);
        if !on || t.field.string().is_empty() {
            g.text(if on { "Songs, artists, albums, or a link" } else { "Search music" }, line.offset(3.0, 0.0), style(size, 400, p.dim));
        } else {
            let x = rect(b.right() - b.h / 2.0 - 13.0, b.cy() - 11.0, 22.0, 22.0);
            let spot = Spot::Do(Do::NoTune);
            g.circle(x.cx(), x.cy(), 9.0, p.text.alpha(0.14 + 0.12 * self.warm(spot)));
            g.icon("remove", x.center(10.0, 10.0), p.text, false);
            spots.push((x, spot));
        }
        if on {
            t.field.draw(g, line, style(size, 400, p.text), true, p.accent);
        }
    }
    /// What was found. `a` is where it can be seen; it is moved up by `scroll`, which is below zero.
    pub(super) fn draw_lines(&self, g: &mut Painter, a: Rect, scroll: f32, p: Palette, covers: &HashMap<PathBuf, Rc<Bitmap>>, spots: &mut Vec<(Rect, Spot)>) {
        let t = &self.tunes;
        let empty = Found::default();
        let found = t.found.as_ref().unwrap_or(&empty);
        let picture = |i: usize| t.art.get(&i).map(|b| &**b);
        let mut y = a.y + scroll;
        let lines = self.lines();
        g.clip(a);
        for l in &lines {
            let r = rect(a.x + 8.0, y, a.w - 16.0, l.high());
            y += r.h;
            if r.bottom() < a.y || r.y > a.bottom() {
                continue;
            }
            // Only the part that can be seen can be touched.
            let mut touch = |r: Rect, s: Spot| {
                let (top, end) = (r.y.max(a.y), r.bottom().min(a.bottom()));
                if end > top {
                    spots.push((rect(r.x, top, r.w, end - top), s));
                }
            };
            let pic = rect(r.x + 8.0, r.cy() - 21.0, 42.0, 42.0);
            let words = rect(pic.right() + 12.0, r.cy() - 20.0, r.right() - pic.right() - 118.0, 21.0);
            let mut round = 9.0;
            let (title, about, cover, long) = match *l {
                Line::Head(name) => {
                    g.text(name, rect(r.x + 8.0, r.y + 4.0, r.w - 16.0, r.h - 4.0), style(12.5, 600, p.dim));
                    if matches!(lines.get(1), Some(Line::Past(_))) {
                        let b = rect(r.right() - 62.0, r.y + 4.0, 54.0, r.h - 4.0);
                        g.text("Forget", b, style(12.5, 500, p.accent.alpha(0.75 + 0.25 * self.warm(Spot::Do(Do::NoPast)))).right());
                        touch(b, Spot::Do(Do::NoPast));
                    }
                    continue;
                }
                Line::Meant => {
                    let meant = found.meant.as_deref().unwrap_or_default();
                    g.text(&format!("Showing what was found for “{meant}”"), rect(r.x + 8.0, r.y + 4.0, r.w - 16.0, r.h - 4.0), style(12.5, 500, p.accent));
                    continue;
                }
                Line::Chips => {
                    let mut x = r.x + 6.0;
                    for (i, guess) in t.guesses.iter().enumerate() {
                        let wide = g.measure(guess, 13.0, 500).min(260.0) + 26.0;
                        if x + wide > r.right() - 4.0 {
                            break;
                        }
                        let (b, spot) = (rect(x, r.y + 8.0, wide, 28.0), Spot::Do(Do::Guess(i)));
                        g.fill(b, 14.0, p.text.alpha(0.08 + 0.08 * self.warm(spot)));
                        g.text(guess, b.inset(12.0, 0.0), style(13.0, 500, p.text).middle());
                        touch(b, spot);
                        x += wide + 6.0;
                    }
                    continue;
                }
                Line::Past(i) => {
                    let past = self.past();
                    let Some(name) = past.get(i) else { continue };
                    let spot = Spot::Do(Do::Past(i));
                    g.fill(r, 11.0, p.text.alpha(0.1 * self.warm(spot)));
                    g.icon("searchIcon", rect(r.x + 14.0, r.cy() - 7.0, 14.0, 14.0), p.dim, false);
                    g.text(name, rect(r.x + 42.0, r.y, r.w - 60.0, r.h), style(14.5, 400, p.text));
                    touch(r, spot);
                    continue;
                }
                Line::Nothing => {
                    g.text(&format!("Nothing was found for “{}”", t.words), r, style(14.0, 400, p.dim).middle());
                    continue;
                }
                Line::Ghost => {
                    g.fill(pic, 9.0, p.track);
                    g.fill(rect(words.x, words.y + 4.0, 190.0, 11.0), 5.5, p.track);
                    g.fill(rect(words.x, words.y + 25.0, 110.0, 9.0), 4.5, p.track);
                    continue;
                }
                Line::Own(i) => {
                    let f = &self.files[i];
                    let about = if f.artist.is_empty() {
                        if i < self.queued {
                            "In your queue".into()
                        } else {
                            "In your lists".into()
                        }
                    } else {
                        f.artist.clone()
                    };
                    (f.title.clone(), about, covers.get(&f.path).map(|b| &**b), 0.0)
                }
                Line::Radio => {
                    let name = self.sung().unwrap_or_default();
                    round = 21.0;
                    let of = found.people.iter().position(|w| music::sings(&w.name, name));
                    (format!("{name} radio"), "More and more songs, without end".into(), of.and_then(|i| picture(found.songs.len() + i)), 0.0)
                }
                Line::Found(i) => {
                    let Some(k) = found.songs.get(i) else { continue };
                    let about = [&k.artist, &k.from].into_iter().filter(|s| !s.is_empty()).map(|s| &s[..]).collect::<Vec<_>>().join(" · ");
                    (k.title.clone(), about, picture(i), k.long)
                }
                Line::Star(i) => {
                    let Some(w) = found.people.get(i) else { continue };
                    round = 21.0;
                    (w.name.clone(), "Artist".into(), picture(found.songs.len() + i), 0.0)
                }
                Line::Whole(i) => {
                    let Some(w) = found.lists.get(i) else { continue };
                    let kind = if w.album { "Album" } else { "Playlist" };
                    (w.name.clone(), if w.by.is_empty() { kind.into() } else { format!("{kind} · {}", w.by) }, picture(found.songs.len() + found.people.len() + i), 0.0)
                }
            };
            let Some(spot) = l.act().map(Spot::Do) else { continue };
            let down = if let Line::Found(i) = *l { found.songs.get(i).map(|k| (Spot::Do(Do::Take(i)), path_of(k))) } else { None };
            let warm = self.warm(spot).max(down.as_ref().map_or(0.0, |d| self.warm(d.0)));
            g.fill(r, 13.0, p.text.alpha(0.1 * warm));
            g.fill(pic, round, p.track);
            match cover {
                Some(b) => g.image(b, pic, round, 1.0),
                None => g.icon(
                    match l {
                        Line::Radio => "tile-record",
                        Line::Star(_) => "person",
                        Line::Whole(_) => "playlist",
                        _ => "music",
                    },
                    pic.center(18.0, 18.0),
                    p.dim,
                    false,
                ),
            }
            g.text(&title, words, style(14.5, 600, p.text));
            g.text(&about, words.offset(0.0, 21.0), style(12.5, 400, p.dim));
            if long > 0.0 {
                let long = format!("{}:{:02}", long as u32 / 60, long as u32 % 60);
                g.text(&long, rect(r.right() - 118.0, r.y, 44.0, r.h), style(12.5, 400, p.dim).right());
            }
            touch(r, spot);
            if let Some((down, path)) = down {
                let b = rect(r.right() - 68.0, r.cy() - 16.0, 30.0, 32.0);
                self.draw_down(g, b, (down, self.keeper.has(&path), self.keeper.comes(&path)), p, 1.0);
                touch(b, down);
            }
            let end = rect(r.right() - 32.0, r.cy() - 8.0, 16.0, 16.0);
            let (sign, full) = match l {
                Line::Whole(_) => ("plus", false),
                Line::Star(_) => ("tile-go", false),
                _ => ("play", true),
            };
            g.icon(sign, end, p.accent.alpha(0.35 + 0.65 * warm), full);
        }
        let high: f32 = lines.iter().map(|l| l.high()).sum();
        if high > a.h + 8.0 {
            let bar = (a.h * a.h / high).max(28.0);
            g.fill(rect(a.right() - 6.0, a.y + (a.h - bar) * (-scroll / (high - a.h)).clamp(0.0, 1.0), 3.0, bar), 1.5, p.track);
        }
        g.unclip();
    }
    /// The covers of those that are in the queue.
    pub(super) fn tune_covers(&mut self) -> HashMap<PathBuf, Rc<Bitmap>> {
        let own: Vec<PathBuf> = self.lines().into_iter().filter_map(|l| if let Line::Own(i) = l { Some(self.files[i].path.clone()) } else { None }).collect();
        own.into_iter().filter_map(|p| self.picture(&p, 72).map(|b| (p, b))).collect()
    }
}
/// One that was found, as a song of the queue. Its picture is known as well.
pub(super) fn path_of(k: &Known) -> PathBuf {
    if let Some(url) = &k.art {
        online::shown(&k.id, url);
    }
    web::path("youtube", &k.id, &if k.artist.is_empty() { k.title.clone() } else { format!("{} - {}", k.artist, k.title) })
}
