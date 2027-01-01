//! The page of an artist: a large picture, the songs that most people play, your own, the albums, and others like
//! them. It opens at once with your own songs, and the rest comes from YouTube Music.
use super::{
    tune::{path_of, ROW},
    *,
};
use crate::{
    lists::Shelf,
    music::{self, among, core, Person, Seed, Whole},
};

/// What can be pressed there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum On {
    Radio,
    /// Be told when they have something new.
    Follow,
    /// The own songs, in any order, or all of them in the list.
    Mix,
    All,
    Song(usize),
    Take(usize),
    Own(usize),
    Album(usize),
    Single(usize),
    Other(usize),
    Back,
}
#[derive(Default)]
pub(super) struct Singer {
    name: String,
    turn: u32,
    asks: bool,
    found: Option<Person>,
    /// By the numbers that `pictures` gives them.
    art: HashMap<usize, Rc<Bitmap>>,
    /// Those whose pages were open before.
    before: Vec<String>,
}
const WIDE: f32 = 720.0;
pub(super) const HEAD: f32 = 36.0;
pub(super) const SIDE: f32 = 20.0;
pub(super) const GAP: f32 = 14.0;
/// The large picture has this size, and its card that form.
const WALL: (u32, u32) = (1440, 560);
/// So many of each.
const SONGS: usize = 5;
const OWN: usize = 4;
const TILES: usize = 24;

/// The large one, then those of the songs, the albums, the singles and the others.
pub fn pictures(p: &Person) -> Vec<(String, u32, u32)> {
    let one = |art: &Option<String>, w, h| (art.as_deref().map_or(String::new(), |u| music::sized(u, w, h)), w, h);
    let tiles = p.albums.iter().take(TILES).chain(p.singles.iter().take(TILES)).chain(p.others.iter().take(TILES)).map(|w| one(&w.art, 264, 264));
    std::iter::once(one(&p.art, WALL.0, WALL.1)).chain(p.songs.iter().take(SONGS).map(|k| one(&k.art, 88, 88))).chain(tiles).collect()
}
/// What one part of the page is, where it begins, and how high it is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Songs,
    Own,
    Albums,
    Singles,
    Others,
    Ghosts,
}
/// How many stand beside each other, and how wide each is.
pub(super) fn columns(wide: f32) -> (usize, f32) {
    let n = ((wide - 2.0 * SIDE + GAP) / (118.0 + GAP)).floor().max(2.0);
    (n as usize, (wide - 2.0 * SIDE + GAP) / n - GAP)
}

impl Player {
    pub(super) fn meet(&mut self, name: &str) {
        let name = name.split([',', '&']).next().unwrap_or_default().trim();
        if name.is_empty() {
            return;
        }
        self.show();
        self.close_all();
        self.singer.before.clear();
        self.look_at_singer(name);
        self.open(What::Singer);
    }
    fn look_at_singer(&mut self, name: &str) {
        let s = &mut self.singer;
        *s = singer::Singer { name: name.into(), turn: s.turn + 1, asks: true, before: std::mem::take(&mut s.before), ..Default::default() };
        crate::meet(self.proxy.clone(), s.turn, name.into());
        self.over = None;
        self.fresh = true;
    }
    pub(super) fn singer_came(&mut self, turn: u32, found: Option<Person>) {
        if turn == self.singer.turn {
            (self.singer.asks, self.singer.found) = (false, found);
            self.fresh = true;
        }
    }
    pub(super) fn singer_art(&mut self, turn: u32, i: usize, picture: Vec<u8>) {
        if turn != self.singer.turn {
            return;
        }
        let Some((_, w, h)) = self.singer.found.as_ref().and_then(|p| pictures(p).into_iter().nth(i)) else { return };
        self.singer.art.insert(i, Bitmap::new(w, h, picture));
        self.fresh = true;
    }
    /// Those of this artist that are here, each once. The most played come first.
    fn own_of(&self, name: &str) -> Vec<usize> {
        let mut there = std::collections::HashSet::new();
        let mut all: Vec<usize> = (0..self.files.len()).filter(|i| among(&self.files[*i].artist, name) && there.insert(core(&self.files[*i].title))).collect();
        all.sort_by_key(|i| std::cmp::Reverse(self.plays.count(&remote::id(&self.files[*i].path)).0));
        all
    }
    pub(super) fn singer_covers(&mut self) -> Vec<Option<Rc<Bitmap>>> {
        let own: Vec<PathBuf> = self.own_of(&self.singer.name).into_iter().take(OWN).map(|i| self.files[i].path.clone()).collect();
        own.iter().map(|p| self.picture(p, 72)).collect()
    }
    pub(super) fn with_singer(&mut self, on: On) {
        let of = |me: &Player, f: fn(&Person) -> &Vec<Whole>, i: usize| me.singer.found.as_ref().and_then(|p| f(p).get(i)).cloned();
        let name = self.singer.found.as_ref().map_or(self.singer.name.clone(), |p| p.name.clone());
        match on {
            On::Radio => {
                self.close_all();
                // As the own songs call them, or those would not be found.
                self.tune_in(Seed::Artist(self.singer.name.clone()));
            }
            On::Follow => {
                let on = !self.people.of(&name).is_some_and(|o| o.follows);
                self.people.follow(&name, on);
                if let Some(p) = &self.singer.found {
                    // What is there now is no news.
                    self.people.learn(&name, Some(p), suggest::now());
                }
                self.say(&if on { format!("You will hear when {name} has new music") } else { format!("{name} is no longer followed") });
            }
            On::Mix => {
                self.close_all();
                self.begin_mix(&self.singer.name.clone());
            }
            On::All => {
                self.close_all();
                self.queue_open = true;
                self.show_shelf(Shelf::Queue);
                (self.find, self.scroll) = (self.singer.name.clone(), 0.0);
                self.draw_record();
            }
            On::Own(i) => {
                if let Some(i) = self.own_of(&self.singer.name).get(i).copied() {
                    self.close_all();
                    self.select(i, true, None);
                }
            }
            On::Song(i) => {
                if let Some(k) = self.singer.found.as_ref().and_then(|p| p.songs.get(i)).cloned() {
                    self.close_all();
                    self.play_known(k);
                }
            }
            On::Take(i) => {
                if let Some(path) = self.singer.found.as_ref().and_then(|p| p.songs.get(i)).map(path_of) {
                    self.fetch_path(path);
                }
            }
            On::Album(i) | On::Single(i) => {
                let w = of(self, if matches!(on, On::Album(_)) { |p| &p.albums } else { |p| &p.singles }, i);
                if let Some(w) = w {
                    self.close_all();
                    // Below it stands its year and not who sings.
                    self.get_list(Whole { by: name, ..w });
                }
            }
            On::Other(i) => {
                if let Some(w) = of(self, |p| &p.others, i) {
                    self.singer.before.push(self.singer.name.clone());
                    self.look_at_singer(&w.name);
                    self.cards.iter_mut().for_each(Card::top);
                }
            }
            On::Back => {
                if let Some(name) = self.singer.before.pop() {
                    self.look_at_singer(&name);
                    self.cards.iter_mut().for_each(Card::top);
                }
            }
        }
    }

    fn parts(&self, wide: f32) -> Vec<(Part, f32, f32)> {
        let (own, (n, each)) = (self.own_of(&self.singer.name).len(), columns(wide));
        let empty = Person::default();
        let p = self.singer.found.as_ref().unwrap_or(&empty);
        let rows = |many: usize| HEAD + many as f32 * ROW + 8.0;
        // Names and a second line below each.
        let tiles = |many: usize, most: usize| HEAD + many.div_ceil(n).min(most) as f32 * (each + 50.0);
        let all = [
            (Part::Songs, p.songs.len(), rows(p.songs.len().min(SONGS))),
            (Part::Ghosts, self.singer.asks as usize, rows(SONGS)),
            (Part::Own, own, rows(own.min(OWN))),
            (Part::Albums, p.albums.len(), tiles(p.albums.len(), 2)),
            (Part::Singles, p.singles.len(), tiles(p.singles.len(), 1)),
            (Part::Others, p.others.len(), tiles(p.others.len(), 1)),
        ];
        let mut y = self.wall_high(wide) + 64.0;
        all.into_iter()
            .filter(|a| a.1 > 0)
            .map(|(part, _, high)| {
                y += high;
                (part, y - high, high)
            })
            .collect()
    }
    fn wall_high(&self, wide: f32) -> f32 {
        (wide * WALL.1 as f32 / WALL.0 as f32).min(self.size().1 * 0.42).round()
    }
    pub(super) fn singer_room(&self) -> (f32, f32) {
        let wide = WIDE.min(self.size().0 - 32.0);
        (wide, self.parts(wide).last().map_or(self.wall_high(wide) + 64.0 + 70.0, |p| p.1 + p.2) + 8.0)
    }
    pub(super) fn draw_singer(&self, g: &mut Painter, a: Rect, scroll: f32, own_covers: &[Option<Rc<Bitmap>>], spots: &mut Vec<(Rect, Spot)>) {
        let (p, s) = (self.palette, &self.singer);
        let empty = Person::default();
        let found = s.found.as_ref().unwrap_or(&empty);
        let picture = |i: usize| s.art.get(&i).map(|b| &**b);
        g.clip(rect(1.0, 1.0, a.w - 2.0, a.h - 2.0));
        let high = self.wall_high(a.w);
        // It goes more slowly than the rest, and is cut where the page begins.
        let wall = rect(0.0, scroll * 0.55, a.w, high);
        if high + scroll > 0.0 {
            g.clip(rect(1.0, 1.0, a.w - 2.0, high + scroll));
            let come = self.lit(Spot::Do(Do::Singer(On::All)), picture(0).is_some());
            let quiet = p.solid.mix(p.accent, 0.3);
            g.fill_gradient(rect(0.0, 0.0, a.w, high + 40.0), 24.0, &[(0.0, quiet.mix(p.accent, 0.35)), (1.0, quiet.mix(p.solid, 0.6))], false);
            if let Some(b) = picture(0) {
                // Its lower corners are out of sight.
                g.image(b, rect(wall.x, wall.y.min(0.0), wall.w, wall.h + 40.0), 24.0, come);
            }
            let dark = |k: f32| Color::BLACK.alpha(k);
            g.fill_gradient(rect(0.0, high + scroll - 150.0, a.w, 150.0), 0.0, &[(0.0, dark(0.0)), (0.55, dark(0.42)), (1.0, dark(0.72))], false);
            g.unclip();
        }
        let name = if found.name.is_empty() { &s.name } else { &found.name };
        let y = high + scroll;
        let line = rect(SIDE, y - 78.0, a.w - 2.0 * SIDE, 46.0);
        g.text(name, line, style(36.0, 700, Color::WHITE));
        let about = if s.asks { "Looking at YouTube Music…" } else { &found.heard };
        g.text(about, rect(line.x, line.bottom() + 2.0, line.w, 20.0), style(13.5, 500, Color::WHITE.alpha(0.78)));
        // What can be done with all of it.
        let own = self.own_of(&s.name);
        let mut x = SIDE;
        let b = y + 14.0;
        let follows = self.people.of(name).is_some_and(|o| o.follows);
        let follow = if follows { ("tick", "Following") } else { ("tile-bell", "Follow") };
        for (on, icon, label, main) in [(On::Radio, "tile-record", "Radio", true), (On::Follow, follow.0, follow.1, false), (On::Mix, "shuffle", "Shuffle yours", false)] {
            if on == On::Mix && own.len() < 2 || on == On::Follow && s.found.is_none() {
                continue;
            }
            let spot = Spot::Do(Do::Singer(on));
            let (warm, size) = (self.warm(spot), 1.0 - (1.0 - self.size_of(spot)) * 0.4);
            let wide = g.measure(label, 14.5, 600) + 56.0;
            let r = rect(x, b, wide, 38.0);
            g.fill(r.center(r.w * size, r.h * size), 19.0, if main { p.accent.alpha(1.0 - 0.12 * warm) } else { p.text.alpha(0.1 + 0.08 * warm) });
            let ink = if main { p.on_accent } else { p.text };
            g.icon(icon, rect(r.x + 16.0, r.cy() - 8.5, 17.0, 17.0), ink, false);
            g.text(label, rect(r.x + 40.0, r.y, r.w - 46.0, r.h), style(14.5, 600, ink));
            spots.push((r, spot));
            x += wide + 10.0;
        }
        let parts = self.parts(a.w);
        if parts.is_empty() {
            g.text("YouTube Music knows nobody with this name", rect(0.0, y + 64.0, a.w, 50.0), style(14.0, 400, p.dim).middle());
        }
        let mut at = 1;
        let firsts = [found.songs.len().min(SONGS), found.albums.len().min(TILES), found.singles.len().min(TILES), found.others.len().min(TILES)].map(|many| {
            at += many;
            at - many
        });
        for (part, top, _) in parts {
            let y = top + scroll;
            let title = match part {
                Part::Songs | Part::Ghosts => "Top songs",
                Part::Own => "Your songs",
                Part::Albums => "Albums",
                Part::Singles => "Singles",
                Part::Others => "Others like this",
            };
            g.text(title, rect(SIDE, y + 6.0, 300.0, HEAD - 8.0), style(17.0, 700, p.text));
            let y = y + HEAD;
            match part {
                Part::Ghosts => {
                    for i in 0..SONGS {
                        let r = rect(SIDE, y + i as f32 * ROW, a.w - 2.0 * SIDE, ROW);
                        g.fill(rect(r.x, r.cy() - 21.0, 42.0, 42.0), 9.0, p.track);
                        g.fill(rect(r.x + 54.0, r.cy() - 15.0, 190.0 - 22.0 * (i % 3) as f32, 11.0), 5.5, p.track);
                        g.fill(rect(r.x + 54.0, r.cy() + 7.0, 90.0, 9.0), 4.5, p.track);
                    }
                }
                Part::Songs => {
                    for (i, k) in found.songs.iter().take(SONGS).enumerate() {
                        let r = rect(SIDE - 8.0, y + i as f32 * ROW, a.w - 2.0 * SIDE + 16.0, ROW);
                        let (path, down) = (path_of(k), Spot::Do(Do::Singer(On::Take(i))));
                        let end = self.draw_line(g, r, (On::Song(i), &k.title, &k.from), picture(firsts[0] + i), self.warm(down), spots);
                        let b = rect(end - 32.0, r.cy() - 16.0, 30.0, 32.0);
                        self.draw_down(g, b, (down, self.keeper.has(&path), self.keeper.comes(&path)), p, 1.0);
                        spots.push((b, down));
                    }
                }
                Part::Own => {
                    let all = Spot::Do(Do::Singer(On::All));
                    let label = format!("Show all {}", own.len());
                    let wide = g.measure(&label, 13.0, 500) + 4.0;
                    let r = rect(a.w - SIDE - wide, y - HEAD + 6.0, wide, HEAD - 8.0);
                    g.text(&label, r, style(13.0, 500, p.accent.alpha(0.75 + 0.25 * self.warm(all))).right());
                    spots.push((r, all));
                    for (n, i) in own.iter().take(OWN).enumerate() {
                        let t = &self.files[*i];
                        let played = self.plays.count(&remote::id(&t.path)).0;
                        let about = if played > 0 { format!("{played} by you") } else { t.artist.clone() };
                        let r = rect(SIDE - 8.0, y + n as f32 * ROW, a.w - 2.0 * SIDE + 16.0, ROW);
                        self.draw_line(g, r, (On::Own(n), &t.title, &about), own_covers.get(n).and_then(|b| b.as_deref()), 0.0, spots);
                    }
                }
                Part::Albums => self.draw_tiles(g, (a, y), (&found.albums, 2, On::Album), |i| picture(firsts[1] + i), spots),
                Part::Singles => self.draw_tiles(g, (a, y), (&found.singles, 1, On::Single), |i| picture(firsts[2] + i), spots),
                Part::Others => self.draw_tiles(g, (a, y), (&found.others, 1, On::Other), |i| picture(firsts[3] + i), spots),
            }
        }
        // They stay when the page is turned.
        let mut round = |r: Rect, icon: &str, spot: Spot| {
            g.circle(r.cx(), r.cy(), 16.0 * self.size_of(spot), Color::BLACK.alpha(0.42 + 0.2 * self.warm(spot)));
            g.icon(icon, r.center(16.0, 16.0), Color::WHITE, false);
            spots.push((r, spot));
        };
        round(rect(a.w - 46.0, 14.0, 32.0, 32.0), "remove", Spot::Do(Do::Done));
        if !s.before.is_empty() {
            round(rect(14.0, 14.0, 32.0, 32.0), "tile-back", Spot::Do(Do::Singer(On::Back)));
        }
        g.unclip();
    }
    /// One song. Says where its end is free.
    fn draw_line(&self, g: &Painter, r: Rect, (on, title, about): (On, &str, &str), cover: Option<&Bitmap>, more: f32, spots: &mut Vec<(Rect, Spot)>) -> f32 {
        let (p, spot) = (self.palette, Spot::Do(Do::Singer(on)));
        let warm = self.warm(spot).max(more);
        g.fill(r, 13.0, p.text.alpha(0.1 * warm));
        let pic = rect(r.x + 8.0, r.cy() - 21.0, 42.0, 42.0);
        g.fill(pic, 9.0, p.track);
        match cover {
            Some(b) => g.image(b, pic, 9.0, 1.0),
            None => g.icon("music", pic.center(18.0, 18.0), p.dim, false),
        }
        let words = rect(pic.right() + 12.0, r.cy() - 20.0, r.right() - pic.right() - 88.0, 21.0);
        g.text(title, words, style(14.5, 600, p.text));
        g.text(about, words.offset(0.0, 21.0), style(12.5, 400, p.dim));
        g.icon("play", rect(r.right() - 30.0, r.cy() - 8.0, 16.0, 16.0), p.accent.alpha(0.35 + 0.65 * warm), true);
        spots.push((r, spot));
        r.right() - 36.0
    }
    /// Albums are square, and who sings is round.
    fn draw_tiles<'a>(&self, g: &Painter, (a, y): (Rect, f32), (all, most, on): (&[Whole], usize, fn(usize) -> On), picture: impl Fn(usize) -> Option<&'a Bitmap>, spots: &mut Vec<(Rect, Spot)>) {
        let (p, (n, each)) = (self.palette, columns(a.w));
        for (i, w) in all.iter().enumerate().take((n * most).min(TILES)) {
            let r = rect(SIDE + (i % n) as f32 * (each + GAP), y + (i / n) as f32 * (each + 50.0), each, each);
            let spot = Spot::Do(Do::Singer(on(i)));
            let (warm, size) = (self.warm(spot), self.size_of(spot));
            let pic = r.center(each * size, each * size);
            let round = if w.album { 12.0 } else { pic.w / 2.0 };
            g.fill(pic, round, p.track);
            match picture(i) {
                Some(b) => g.image(b, pic, round, 1.0),
                None => g.icon(if w.album { "playlist" } else { "person" }, pic.center(26.0, 26.0), p.dim, false),
            }
            g.fill(pic, round, Color::BLACK.alpha(0.3 * warm));
            g.icon(if w.album { "plus" } else { "person" }, pic.center(24.0, 24.0), Color::WHITE.alpha(warm), false);
            let line = rect(r.x, r.bottom() + 5.0, r.w, 18.0);
            let (name, about) = (style(13.0, 600, p.text), style(12.0, 400, p.dim));
            let about_it = w.by.rsplit(" • ").next().unwrap_or_default();
            if w.album {
                g.text(&w.name, line, name);
                g.text(about_it, line.offset(0.0, 17.0), about);
            } else {
                g.text(&w.name, line, name.middle());
            }
            spots.push((rect(r.x, r.y, r.w, r.h + 40.0), spot));
        }
    }
}
