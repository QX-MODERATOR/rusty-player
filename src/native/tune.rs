//! The search at the top: write the name of a song, and play it at once. Songs of the queue come first, then those
//! of YouTube Music, which the program asks. The list grows out of the bar, as a card that covers it.
use super::{
    cards::{Field, TOP},
    *,
};
use crate::music::{self, Known};

/// How long nobody writes before somebody is asked.
const REST: Duration = Duration::from_millis(280);
const ROW: f32 = 52.0;
const HEAD: f32 = 28.0;
#[derive(Default)]
pub(super) struct Tunes {
    pub field: Field,
    /// What was asked for last; answers to anything else come too late.
    words: String,
    turn: u32,
    pub due: Option<Instant>,
    asks: bool,
    /// Enter was pressed before there was an answer: the first song is played.
    first: bool,
    found: Option<Vec<Known>>,
    art: HashMap<usize, Rc<Bitmap>>,
    /// The arrows chose what is lit.
    led: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    Head(&'static str),
    Own(usize),
    Found(usize),
    /// The radio of who sings, if that was written.
    Radio,
    Ghost,
    Nothing,
}
impl Line {
    fn high(self) -> f32 {
        if matches!(self, Line::Head(_)) {
            HEAD
        } else {
            ROW
        }
    }
    fn act(self) -> Option<Do> {
        match self {
            Line::Own(i) => Some(Do::Own(i)),
            Line::Found(i) => Some(Do::Found(i)),
            Line::Radio => Some(Do::Radio),
            _ => None,
        }
    }
}
pub(super) fn fits(name: &str, words: &str) -> bool {
    let name = name.to_lowercase();
    words.to_lowercase().split_whitespace().all(|w| name.contains(w))
}

impl Player {
    pub(super) fn open_tunes(&mut self) {
        if self.cards.last().is_some_and(|c| matches!(c.what(), What::Tune)) {
            return;
        }
        self.close_all();
        self.tunes.field.choose();
        self.tunes.led = false;
        self.open(What::Tune);
    }
    fn end_tunes(&mut self) {
        self.close_all();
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
        if !t.asks {
            t.found = None;
            t.art.clear();
        }
        t.words = words;
        self.over = None;
    }
    pub(super) fn ask_tunes(&mut self) {
        if self.tunes.due.is_some_and(|d| d <= Instant::now()) {
            self.tunes.due = None;
            crate::look_for(self.proxy.clone(), self.tunes.turn, self.tunes.words.clone());
        }
    }
    pub(super) fn tunes_came(&mut self, turn: u32, all: Vec<Known>) {
        let t = &mut self.tunes;
        if turn != t.turn || !t.asks {
            return;
        }
        t.asks = false;
        t.art.clear();
        t.found = Some(all);
        self.fresh = true;
        if self.tunes.first {
            self.play_first();
        }
    }
    pub(super) fn tune_art(&mut self, turn: u32, i: usize, bytes: &[u8]) {
        if turn == self.tunes.turn {
            if let Ok(p) = decode(bytes, 80) {
                self.tunes.art.insert(i, Bitmap::new(80, 80, p));
                self.fresh = true;
            }
        }
    }
    fn lines(&self) -> Vec<Line> {
        let t = &self.tunes;
        if t.words.chars().count() < 2 {
            return vec![];
        }
        let own: Vec<usize> = (0..self.files.len()).filter(|i| fits(&self.files[*i].name(), &t.words)).take(3).collect();
        let mut all = vec![];
        if !own.is_empty() {
            all.push(Line::Head("In your queue"));
            all.extend(own.iter().map(|i| Line::Own(*i)));
        }
        if self.sung().is_some() {
            all.extend([Line::Head("Radio"), Line::Radio]);
        }
        let there = |k: &Known| own.iter().any(|i| web::of(&self.files[*i].path).is_some_and(|w| w.1 == k.id));
        let found: Vec<Line> = match &t.found {
            Some(f) => f.iter().enumerate().filter(|(_, k)| !there(k)).map(|(i, _)| Line::Found(i)).collect(),
            None if t.asks => vec![Line::Ghost; 4],
            None => vec![],
        };
        if !found.is_empty() {
            all.push(Line::Head("Songs"));
            all.extend(found);
        }
        if all.is_empty() {
            all.push(if t.asks { Line::Ghost } else { Line::Nothing });
        }
        all
    }
    /// The artist whose name was written.
    fn sung(&self) -> Option<&str> {
        let first = |k: &'_ Known| k.artist.split([',', '&']).next().unwrap_or_default().trim().len();
        self.tunes.found.iter().flatten().find(|k| music::sings(&k.artist, &self.tunes.words)).map(|k| &k.artist[..first(k)])
    }
    pub(super) fn play_radio(&mut self) {
        if let Some(name) = self.sung().map(str::to_owned) {
            self.end_tunes();
            self.tune_in(music::Seed::Artist(name));
        }
    }
    fn play_first(&mut self) {
        if let Some(act) = self.lines().into_iter().find_map(Line::act) {
            self.perform(act);
        }
    }
    pub(super) fn play_own(&mut self, i: usize) {
        self.end_tunes();
        self.select(i, true, None);
    }
    pub(super) fn play_found(&mut self, i: usize) {
        let Some(k) = self.tunes.found.as_ref().and_then(|f| f.get(i)).cloned() else { return };
        self.end_tunes();
        self.play_known(k);
    }
    pub(super) fn play_known(&mut self, k: Known) {
        if let Some(i) = self.files.iter().position(|t| web::of(&t.path).is_some_and(|w| w.1 == k.id)) {
            return self.select(i, true, None);
        }
        let name = if k.artist.is_empty() { k.title } else { format!("{} - {}", k.artist, k.title) };
        self.open_files(vec![web::path("youtube", &k.id, &name)]);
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
                Some(Spot::Do(act @ (Do::Own(_) | Do::Found(_)))) if self.tunes.led => self.perform(act),
                _ if self.tunes.asks => self.tunes.first = true,
                _ => self.play_first(),
            },
            Key::ArrowDown | Key::ArrowUp | Key::Tab => {
                let (mut y, mut all) = (TOP, vec![]);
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
                if let Some(c) = self.cards.last_mut() {
                    c.reveal(y, ROW);
                }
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
        let wide = 440f32.min(w - 24.0);
        let high = TOP + self.lines().iter().map(|l| l.high()).sum::<f32>() + if self.lines().is_empty() { 0.0 } else { 8.0 };
        let y = (bar.cy() - TOP / 2.0).max(8.0);
        (rect((bar.cx() - wide / 2.0).clamp(12.0, (w - wide - 12.0).max(12.0)), y, wide, high.min(h - y - 16.0)), high)
    }
    pub(super) fn draw_tunes(&self, g: &mut Painter, a: Rect, scroll: f32, covers: &HashMap<PathBuf, Rc<Bitmap>>, spots: &mut Vec<(Rect, Spot)>) {
        let (p, t) = (self.palette, &self.tunes);
        let mut y = TOP + scroll;
        g.clip(rect(1.0, TOP, a.w - 2.0, (a.h - TOP - 1.0).max(0.0)));
        for l in self.lines() {
            let r = rect(8.0, y, a.w - 16.0, l.high());
            y += r.h;
            let pic = rect(r.x + 8.0, r.cy() - 20.0, 40.0, 40.0);
            let words = rect(pic.right() + 12.0, r.cy() - 19.0, r.right() - pic.right() - 60.0, 20.0);
            let (title, about, cover) = match l {
                Line::Head(name) => {
                    g.text(name, r.inset(8.0, 0.0), style(12.5, 600, p.dim));
                    continue;
                }
                Line::Nothing => {
                    g.text(&format!("Nothing was found for “{}”", t.words), r, style(14.0, 400, p.dim).middle());
                    continue;
                }
                Line::Ghost => {
                    g.fill(pic, 9.0, p.track);
                    g.fill(rect(words.x, words.y + 4.0, 170.0, 11.0), 5.5, p.track);
                    g.fill(rect(words.x, words.y + 24.0, 100.0, 9.0), 4.5, p.track);
                    continue;
                }
                Line::Own(i) => {
                    let f = &self.files[i];
                    (f.title.clone(), if f.artist.is_empty() { "In your queue".into() } else { f.artist.clone() }, covers.get(&f.path).map(|b| &**b))
                }
                Line::Radio => (format!("{} radio", self.sung().unwrap_or_default()), "More and more songs, without end".into(), None),
                Line::Found(i) => {
                    let Some(k) = t.found.as_ref().and_then(|f| f.get(i)) else { continue };
                    let who = if k.artist.is_empty() { "YouTube" } else { &k.artist };
                    let long = if k.long > 0.0 { format!(" · {}:{:02}", k.long as u32 / 60, k.long as u32 % 60) } else { String::new() };
                    (k.title.clone(), format!("{who}{long}"), t.art.get(&i).map(|b| &**b))
                }
            };
            let Some(spot) = l.act().map(Spot::Do) else { continue };
            let warm = self.warm(spot);
            g.fill(r, 12.0, p.text.alpha(0.1 * warm));
            g.fill(pic, 9.0, p.track);
            match cover {
                Some(b) => g.image(b, pic, 9.0, 1.0),
                None => g.icon(if l == Line::Radio { "tile-record" } else { "music" }, pic.center(18.0, 18.0), p.dim, false),
            }
            g.text(&title, words, style(14.5, 600, p.text));
            g.text(&about, words.offset(0.0, 20.0), style(12.5, 400, p.dim));
            g.icon("play", rect(r.right() - 32.0, r.cy() - 8.0, 16.0, 16.0), p.accent.alpha(0.35 + 0.65 * warm), true);
            spots.push((r, spot));
        }
        g.unclip();
        let b = rect(8.0, 8.0, a.w - 16.0, TOP - 16.0);
        g.fill(b, b.h / 2.0, p.text.alpha(0.08));
        g.icon("searchIcon", rect(b.x + 12.0, b.cy() - 8.0, 16.0, 16.0), if t.asks { p.accent } else { p.dim }, false);
        let line = rect(b.x + 38.0, b.y, b.w - 76.0, b.h);
        if t.field.string().is_empty() {
            g.text("Search songs, or paste a link", line.offset(3.0, 0.0), style(14.5, 400, p.dim));
        } else {
            let x = rect(b.right() - 30.0, b.cy() - 11.0, 22.0, 22.0);
            let spot = Spot::Do(Do::NoTune);
            g.circle(x.cx(), x.cy(), 9.0, p.text.alpha(0.14 + 0.12 * self.warm(spot)));
            g.icon("remove", x.center(10.0, 10.0), p.text, false);
            spots.push((x, spot));
        }
        t.field.draw(g, line, style(14.5, 400, p.text), true, p.accent);
    }
    /// The covers of those that are in the queue.
    pub(super) fn tune_covers(&mut self) -> HashMap<PathBuf, Rc<Bitmap>> {
        let own: Vec<PathBuf> = self.lines().into_iter().filter_map(|l| if let Line::Own(i) = l { Some(self.files[i].path.clone()) } else { None }).collect();
        own.into_iter().filter_map(|p| self.picture(&p, 72).map(|b| (p, b))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_word_has_to_be_there() {
        assert!(fits("Ed Sheeran - Shape of You", "shape ED") && !fits("Ed Sheeran - Shape of You", "shape of water"));
        assert!(fits("عمرو دياب - تملي معاك", "معاك"));
    }
}
