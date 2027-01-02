//! The first page: where it was left, mixes for a mood, what was played lately, the artists that are heard most, and
//! what those have brought out. Also who is followed, and the favourites that are kept on this PC.
use super::{
    mixes::MOODS,
    singer::{columns, GAP, HEAD, SIDE},
    *,
};
use crate::{
    lists::Shelf,
    music::{Person, Whole},
};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum On {
    Open,
    /// Go on with what was played last.
    Go,
    Mix(usize),
    Recent(usize),
    New(usize),
    Artist(usize),
}
#[derive(Default)]
pub(super) struct Home {
    recent: Vec<PathBuf>,
    artists: Vec<String>,
    news: Vec<(String, Whole, bool)>,
    /// Small pictures by their addresses, and which were asked for.
    faces: HashMap<String, Rc<Bitmap>>,
    asked: std::collections::HashSet<String>,
    /// When to look for what is new.
    due: Option<Instant>,
    /// Favourites that could not be fetched.
    failed: std::collections::HashSet<PathBuf>,
}
const WIDE: f32 = 720.0;
const MOOD: f32 = 78.0;
const TILES: usize = 12;
/// This long something is new.
const NEW: u64 = 30 * 24 * 60 * 60;
/// How much room the songs may take, in megabytes.
pub(super) const ROOMS: [(&str, u64); 6] = [("No limit", 0), ("500 MB", 500), ("1 GB", 1000), ("2 GB", 2000), ("5 GB", 5000), ("10 GB", 10000)];

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Mixes,
    Recent,
    News,
    Artists,
}
fn first_of(artist: &str) -> &str {
    artist.split([',', '&']).next().unwrap_or_default().trim()
}
fn greeting() -> &'static str {
    match unsafe { GetLocalTime() }.wHour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

impl Player {
    pub(super) fn go_home(&mut self) {
        self.gather();
        self.close_all();
        self.open(cards::What::Home);
        let faces: Vec<String> = self.home.artists.clone();
        let due = self.people.due(&faces, suggest::now());
        if !due.is_empty() && self.may_find.load(Relaxed) {
            crate::ask_people(self.proxy.clone(), due);
        }
    }
    fn at_home(&self) -> bool {
        self.cards.iter().any(|c| matches!(c.what(), cards::What::Home))
    }
    /// What stands on it, which follows from what was heard.
    fn gather(&mut self) {
        let mut there = std::collections::HashSet::new();
        let mut recent: Vec<(u64, &PathBuf)> = self.files.iter().map(|t| (self.plays.count(&remote::id(&t.path)).1, &t.path)).filter(|r| r.0 > 0 && there.insert(r.1)).collect();
        recent.sort_by_key(|r| std::cmp::Reverse(r.0));
        self.home.recent = recent.into_iter().take(TILES).map(|r| r.1.clone()).collect();
        let mut names = HashMap::<String, (String, u32)>::new();
        for (i, t) in self.files.iter().enumerate().filter(|t| !t.1.artist.is_empty() && !alone(&t.1.path)) {
            let name = first_of(&t.artist);
            // What only a radio brought here is not theirs yet.
            let worth = (i < self.queued) as u32 + 4 * self.plays.count(&remote::id(&t.path)).0 + if self.lists.has(Shelf::Loved, &t.path) { 6 } else { 0 };
            if worth == 0 {
                continue;
            }
            names.entry(name.to_lowercase()).or_insert((name.into(), 0)).1 += worth;
        }
        let mut names: Vec<(String, u32)> = names.into_values().filter(|n| !n.0.is_empty()).collect();
        names.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        // Who is followed stands first.
        let mut artists: Vec<String> = self.people.followed().map(|o| o.name.clone()).collect();
        for (n, _) in names {
            if artists.len() >= TILES {
                break;
            }
            if !artists.iter().any(|a| a.to_lowercase() == n.to_lowercase()) {
                artists.push(n);
            }
        }
        let (now, year) = (suggest::now(), crate::diary::today()[..4].parse::<u32>().unwrap_or(0));
        let mut news: Vec<(u64, u32, String, Whole)> = artists
            .iter()
            .filter_map(|a| self.people.of(a))
            .filter_map(|o| Some((if now.saturating_sub(o.came) < NEW { o.came } else { 0 }, crate::people::year(o.last.as_ref()?), o.name.clone(), o.last.clone()?)))
            .filter(|n| n.0 > 0 || n.1 + 1 >= year)
            .collect();
        news.sort_by_key(|n| std::cmp::Reverse((n.0, n.1)));
        self.home.news = news.into_iter().take(TILES).map(|n| (n.2, n.3, n.0 > 0)).collect();
        self.home.artists = artists;
        let arts = self.home.artists.iter().filter_map(|a| self.people.of(a)?.art.clone()).chain(self.home.news.iter().filter_map(|n| n.1.art.clone()));
        let want: Vec<String> = arts.collect::<std::collections::HashSet<_>>().into_iter().filter(|u| self.home.asked.insert(u.clone())).collect();
        if !want.is_empty() && self.may_find.load(Relaxed) {
            crate::show_people(self.proxy.clone(), self.dir.clone(), want);
        }
    }
    pub(super) fn met(&mut self, name: &str, found: Option<&Person>) {
        let new = self.people.learn(name, found, suggest::now());
        if let Some(w) = new.filter(|_| self.people.of(name).is_some_and(|o| o.follows)) {
            let text = format!("{} · {}", w.name, name);
            match &self.tray {
                Some(t) => t.tell("New music", &text),
                None => self.say(&format!("New: {text}")),
            }
        }
        if self.at_home() {
            self.gather();
            self.fresh = true;
        }
    }
    pub(super) fn face_came(&mut self, url: String, picture: Vec<u8>) {
        self.home.faces.insert(url, Bitmap::new(crate::FACE, crate::FACE, picture));
        self.fresh |= self.at_home();
    }
    /// Once a day it is asked whether those who are followed have something new.
    pub(super) fn run_people(&mut self) {
        let due = *self.home.due.get_or_insert_with(|| Instant::now() + Duration::from_secs(25));
        if due > Instant::now() {
            return;
        }
        self.home.due = Some(Instant::now() + Duration::from_secs(30 * 60));
        let names: Vec<String> = self.people.followed().map(|o| o.name.clone()).collect();
        let names = self.people.due(&names, suggest::now());
        if !names.is_empty() {
            crate::ask_people(self.proxy.clone(), names);
        }
        self.keep_favourites();
    }
    pub(super) fn people_due(&self) -> Option<Instant> {
        self.home.due
    }
    pub(super) fn with_home(&mut self, on: On) {
        match on {
            On::Open if self.at_home() => self.close_all(),
            On::Open => self.go_home(),
            On::Go => {
                self.close_all();
                self.play(true);
            }
            On::Mix(i) => self.play_mix(i),
            On::Recent(i) => {
                if let Some(path) = self.home.recent.get(i).cloned() {
                    self.close_all();
                    self.play_path(path);
                }
            }
            On::New(i) => {
                if let Some((name, w, _)) = self.home.news.get(i).cloned() {
                    self.close_all();
                    self.get_list(Whole { by: name, ..w });
                }
            }
            On::Artist(i) => {
                if let Some(name) = self.home.artists.get(i).cloned() {
                    self.meet(&name);
                }
            }
        }
    }

    // The favourites are fetched one after the other, as long as there is room.
    pub(super) fn room_for_songs(&self) -> u64 {
        ROOMS[(self.prefs.number("space", 0.0) as usize).min(ROOMS.len() - 1)].1 * 1_000_000
    }
    pub(super) fn keep_favourites(&mut self) {
        if !self.prefs.on("keeps", false) || self.keeper.busy() || self.power.battery || tube::refused().is_some() || !online::connected() {
            return;
        }
        let room = self.room_for_songs();
        if room > 0 && self.keeper.size() + 6_000_000 > room {
            return;
        }
        let next = self.lists.songs(Shelf::Loved).into_iter().flatten().find(|p| web::of(p).is_some() && !self.keeper.has(p) && !self.home.failed.contains(*p));
        if let Some(p) = next.cloned() {
            self.keeper.keep(&p);
        }
    }
    /// One is here, or could not be had.
    pub(super) fn one_kept(&mut self, song: &Path, gone: bool) {
        if gone && tube::refused().is_none() {
            self.home.failed.insert(song.into());
        }
        self.make_room();
        self.keep_favourites();
    }
    /// What was not heard for the longest time goes first, but no favourite and not what plays.
    pub(super) fn make_room(&mut self) {
        let room = self.room_for_songs();
        if room == 0 || self.keeper.size() <= room {
            return;
        }
        let now = self.track().map(|t| t.path.clone());
        let mut all: Vec<(u64, PathBuf)> = self
            .files
            .iter()
            .map(|t| &t.path)
            .filter(|p| self.keeper.has(p) && Some(*p) != now.as_ref() && !self.lists.has(Shelf::Loved, p))
            .map(|p| (self.plays.count(&remote::id(p)).1, p.clone()))
            .collect();
        all.sort();
        for (_, p) in all {
            if self.keeper.size() <= room {
                break;
            }
            if let Err(e) = self.keeper.forget(&p) {
                eprintln!("Cannot make room {e}");
            }
        }
    }

    // How it looks.
    fn home_parts(&self, wide: f32) -> Vec<(Part, f32, f32)> {
        let (h, (_, each)) = (&self.home, columns(wide));
        let tiles = HEAD + each + 54.0;
        let moods = MOODS.len().div_ceil(moods_in(wide)) as f32 * (MOOD + 10.0);
        let all = [(Part::Mixes, 1, HEAD + moods + 6.0), (Part::Recent, h.recent.len(), tiles), (Part::News, h.news.len(), tiles), (Part::Artists, h.artists.len(), HEAD + each + 34.0)];
        let mut y = 84.0 + if self.track().is_some() { 74.0 } else { 0.0 };
        all.into_iter()
            .filter(|a| a.1 > 0)
            .map(|(part, _, high)| {
                y += high;
                (part, y - high, high)
            })
            .collect()
    }
    pub(super) fn home_room(&self) -> (f32, f32) {
        let wide = WIDE.min(self.size().0 - 32.0);
        (wide, self.home_parts(wide).last().map_or(300.0, |p| p.1 + p.2) + 8.0)
    }
    /// The cover of the song that is on, then those that were played lately.
    pub(super) fn home_covers(&mut self) -> Vec<Option<Rc<Bitmap>>> {
        let now = self.track().map(|t| t.path.clone());
        let many = columns(self.home_room().0).0;
        let recent: Vec<PathBuf> = self.home.recent.iter().take(many).cloned().collect();
        std::iter::once(now.and_then(|p| self.picture(&p, 256))).chain(recent.iter().map(|p| self.picture(p, 256)).collect::<Vec<_>>()).collect()
    }
    pub(super) fn draw_home(&self, g: &mut Painter, a: Rect, scroll: f32, covers: &[Option<Rc<Bitmap>>], spots: &mut Vec<(Rect, Spot)>) {
        let (p, h, (n, each)) = (self.palette, &self.home, columns(a.w));
        g.clip(rect(1.0, 1.0, a.w - 2.0, a.h - 2.0));
        if scroll > -240.0 {
            g.fill_gradient(rect(0.0, scroll, a.w, 240.0), 24.0, &[(0.0, p.accent.alpha(0.26)), (1.0, p.accent.alpha(0.0))], false);
        }
        g.text(greeting(), rect(SIDE, scroll + 20.0, a.w - 2.0 * SIDE - 40.0, 46.0), style(30.0, 700, p.text));
        if let Some(t) = self.track() {
            let (r, spot) = (rect(SIDE, scroll + 80.0, a.w - 2.0 * SIDE, 64.0), Spot::Do(Do::Home(On::Go)));
            let warm = self.warm(spot);
            g.fill(r, 16.0, p.text.alpha(0.07 + 0.05 * warm));
            let pic = rect(r.x + 9.0, r.cy() - 23.0, 46.0, 46.0);
            g.fill(pic, 9.0, p.track);
            match covers.first().and_then(|c| c.as_deref()) {
                Some(b) => g.image(b, pic, 9.0, 1.0),
                None => g.icon("music", pic.center(20.0, 20.0), p.dim, false),
            }
            let line = rect(pic.right() + 14.0, r.cy() - 21.0, r.w - 140.0, 21.0);
            g.text(&t.title, line, style(15.5, 600, p.text));
            let how = if self.playing { "Playing now" } else { "Go on where you left off" };
            g.text(&if t.artist.is_empty() { how.to_owned() } else { format!("{} · {how}", t.artist) }, line.offset(0.0, 22.0), style(12.5, 400, p.dim));
            let b = rect(r.right() - 52.0, r.cy() - 19.0, 38.0, 38.0);
            g.circle(b.cx(), b.cy(), 19.0 * self.size_of(spot), p.accent);
            g.icon(if self.playing { "pause" } else { "play" }, b.center(17.0, 17.0), p.on_accent, true);
            spots.push((r, spot));
        }
        for (part, top, high) in self.home_parts(a.w) {
            let y = top + scroll;
            if y > a.h || y + high < 0.0 {
                // The arrows lead there all the same.
                spots.push((rect(SIDE, y + HEAD, a.w - 2.0 * SIDE, high - HEAD), Spot::Do(Do::Home(self.first_in(part)))));
                continue;
            }
            let title = match part {
                Part::Mixes => "Mixes for you",
                Part::Recent => "Played lately",
                Part::News => "From your artists",
                Part::Artists => "Your artists",
            };
            g.text(title, rect(SIDE, y + 6.0, 300.0, HEAD - 8.0), style(17.0, 700, p.text));
            let y = y + HEAD;
            let tile = |i: usize| rect(SIDE + i as f32 * (each + GAP), y, each, each);
            match part {
                Part::Mixes => {
                    let n = moods_in(a.w);
                    let wide = (a.w - 2.0 * SIDE + 10.0) / n as f32 - 10.0;
                    for (i, m) in MOODS.iter().enumerate() {
                        let spot = Spot::Do(Do::Home(On::Mix(i)));
                        let r = rect(SIDE + (i % n) as f32 * (wide + 10.0), y + (i / n) as f32 * (MOOD + 10.0), wide, MOOD);
                        let k = self.size_of(spot);
                        let b = r.center(r.w * k, r.h * k);
                        g.fill_gradient(b, 17.0, &[(0.0, rgb(m.colors.0)), (1.0, rgb(m.colors.1))], true);
                        g.fill(b, 17.0, Color::WHITE.alpha(0.14 * self.warm(spot)));
                        g.icon(m.icon, rect(b.x + 14.0, b.y + 13.0, 20.0, 20.0), Color::WHITE, false);
                        g.text(m.name, rect(b.x + 14.0, b.bottom() - 33.0, b.w - 24.0, 22.0), style(15.5, 700, Color::WHITE));
                        spots.push((r, spot));
                    }
                }
                Part::Recent => {
                    for (i, path) in h.recent.iter().take(n).enumerate() {
                        let t = self.files.iter().find(|t| t.path == *path);
                        let words = t.map_or(("", ""), |t| (&t.title[..], &t.artist[..]));
                        self.draw_tile(g, tile(i), (covers.get(i + 1).and_then(|c| c.as_deref()), words.0, words.1), ("play", false), On::Recent(i), spots);
                    }
                }
                Part::News => {
                    for (i, (name, w, new)) in h.news.iter().take(n).enumerate() {
                        let pic = w.art.as_ref().and_then(|u| h.faces.get(u)).map(|b| &**b);
                        self.draw_tile(g, tile(i), (pic, &w.name, name), ("plus", false), On::New(i), spots);
                        if *new {
                            let b = rect(tile(i).x + 8.0, y + 8.0, 40.0, 20.0);
                            g.fill(b, 10.0, rgb(0xff3b4a));
                            g.text("New", b, style(11.5, 700, Color::WHITE).middle());
                        }
                    }
                }
                Part::Artists => {
                    for (i, name) in h.artists.iter().take(n).enumerate() {
                        let pic = self.people.of(name).and_then(|o| h.faces.get(o.art.as_ref()?)).map(|b| &**b);
                        self.draw_tile(g, tile(i), (pic, name, ""), ("person", true), On::Artist(i), spots);
                    }
                }
            }
        }
        let done = Spot::Do(Do::Done);
        let r = rect(a.w - 46.0, 14.0, 32.0, 32.0);
        g.circle(r.cx(), r.cy(), 16.0 * self.size_of(done), p.solid.mix(p.text, 0.14 + 0.1 * self.warm(done)));
        g.icon("remove", r.center(16.0, 16.0), p.text, false);
        spots.push((r, done));
        g.unclip();
    }
    fn first_in(&self, part: Part) -> On {
        match part {
            Part::Mixes => On::Mix(0),
            Part::Recent => On::Recent(0),
            Part::News => On::New(0),
            Part::Artists => On::Artist(0),
        }
    }
    fn draw_tile(&self, g: &Painter, r: Rect, (picture, title, about): (Option<&Bitmap>, &str, &str), (icon, round): (&str, bool), on: On, spots: &mut Vec<(Rect, Spot)>) {
        let (p, spot) = (self.palette, Spot::Do(Do::Home(on)));
        let (warm, size) = (self.warm(spot), self.size_of(spot));
        let pic = r.center(r.w * size, r.h * size);
        let corner = if round { pic.w / 2.0 } else { 12.0 };
        g.fill(pic, corner, p.track);
        match picture {
            Some(b) => g.image(b, pic, corner, 1.0),
            None => g.icon(if round { "person" } else { "music" }, pic.center(28.0, 28.0), p.dim, false),
        }
        g.fill(pic, corner, Color::BLACK.alpha(0.3 * warm));
        g.icon(icon, pic.center(26.0, 26.0), Color::WHITE.alpha(warm), icon == "play");
        let line = rect(r.x, r.bottom() + 6.0, r.w, 18.0);
        if round {
            g.text(title, line, style(13.0, 600, p.text).middle());
        } else {
            g.text(title, line, style(13.0, 600, p.text));
            g.text(about, line.offset(0.0, 17.0), style(12.0, 400, p.dim));
        }
        spots.push((rect(r.x, r.y, r.w, r.h + 40.0), spot));
    }
}
fn moods_in(wide: f32) -> usize {
    if wide < 560.0 {
        3
    } else {
        MOODS.len()
    }
}
