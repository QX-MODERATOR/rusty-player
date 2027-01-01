//! The queue, the favourites and the playlists: what the list shows, and what plays after a song. Songs that are only
//! in a playlist stand behind those of the queue in `files`, so a place there is good for all of them.
use super::{
    cards::{item, Act, Card, Do, Field, Item, What},
    *,
};
use crate::{diary, lists::Shelf, report};
use std::collections::HashSet;

/// Not heard for so long, a song may come back.
const REST: u64 = 30 * 24 * 60 * 60;
const MOST: usize = 50;
pub(super) const RED: u32 = 0xff3b4a;
/// Seconds of listening that are kept at once.
const HEARD: f64 = 300.0;

impl Player {
    /// The files again, with this as the queue. What is only in a playlist, or on, comes after it.
    pub(super) fn line_up(&mut self, queue: Vec<PathBuf>) {
        let was: Vec<PathBuf> = self.files.iter().map(|t| t.path.clone()).collect();
        let on = self.track().map(|t| t.path.clone());
        self.queued = queue.len();
        let mut there: HashSet<PathBuf> = queue.iter().cloned().collect();
        let own = (0..self.lists.own().len()).map(Shelf::Own).chain([Shelf::Loved, Shelf::Radio, Shelf::Mates]).filter_map(|s| self.lists.songs(s)).flatten();
        let more: Vec<PathBuf> = own.chain(&on).filter(|p| kind(p).is_some() && there.insert((*p).clone())).cloned().collect();
        let mut old: HashMap<PathBuf, Track> = std::mem::take(&mut self.files).into_iter().map(|t| (t.path.clone(), t)).collect();
        self.files = queue.into_iter().chain(more).map(|p| old.remove(&p).unwrap_or_else(|| Track::new(p))).collect();
        self.lies.take();
        self.afar.lists += 1;
        self.dirty = true;
        if self.files.iter().map(|t| &t.path).ne(&was) {
            let at: HashMap<&PathBuf, usize> = self.files.iter().enumerate().rev().map(|(i, t)| (&t.path, i)).collect();
            self.now = on.and_then(|p| at.get(&p).copied());
            self.before = self.before.iter().filter_map(|i| at.get(was.get(*i)?).copied()).collect();
            self.forget(|k| matches!(k, Go::On(Spot::Heart(_))));
        }
    }
    pub(super) fn queue(&self) -> Vec<PathBuf> {
        self.files[..self.queued].iter().map(|t| t.path.clone()).collect()
    }
    /// The playlists have changed.
    pub(super) fn keep_lists(&mut self) {
        if let Err(e) = self.lists.save() {
            eprintln!("Cannot keep the playlists {e}");
            self.say("The playlists cannot be saved");
        }
        self.line_up(self.queue());
    }
    fn find_all(&self, all: &[PathBuf]) -> Vec<usize> {
        let at: HashMap<&PathBuf, usize> = self.files.iter().enumerate().rev().map(|(i, t)| (&t.path, i)).collect();
        all.iter().filter_map(|p| at.get(p).copied()).collect()
    }
    pub(super) fn on_shelf(&self, s: Shelf) -> Vec<usize> {
        let counted = || {
            let all = self.files.iter().enumerate().map(|(i, t)| (i, self.plays.count(&remote::id(&t.path))));
            let mut all: Vec<_> = all.filter(|(_, c)| c.0 > 0).collect();
            all.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
            all
        };
        match s {
            Shelf::Queue => (0..self.queued).collect(),
            Shelf::Most => counted().into_iter().take(MOST).map(|c| c.0).collect(),
            Shelf::Rested => counted().into_iter().filter(|(_, c)| suggest::now().saturating_sub(c.1) > REST).map(|c| c.0).collect(),
            _ => self.find_all(self.lists.songs(s).map_or(&[], |l| l)),
        }
    }
    /// What the list shows, before anything is searched in it. It stays until something is changed, so that a song
    /// does not leave from under the hand because it was heard.
    pub(super) fn lies(&self) -> Rc<Vec<usize>> {
        self.lies.borrow_mut().get_or_insert_with(|| Rc::new(self.on_shelf(self.shelf))).clone()
    }
    /// Those that follow each other now.
    pub(super) fn around(&self) -> Vec<usize> {
        let all = match self.from {
            Shelf::Most | Shelf::Rested => self.find_all(&self.frozen),
            s => self.on_shelf(s),
        };
        if all.is_empty() {
            return self.on_shelf(Shelf::Queue);
        }
        all
    }
    /// Where in `all` it goes on from here. The song that is on may have left it.
    pub(super) fn onwards(&self, all: &[usize], by: i64) -> i64 {
        match all.iter().position(|i| Some(*i) == self.now) {
            Some(at) => at as i64 + by,
            None => self.place.min(all.len()) as i64 + if by > 0 { by - 1 } else { by },
        }
    }
    /// A song was chosen that does not have to be where the last one was.
    pub(super) fn follow_song(&mut self, i: usize) {
        let mut all = self.around();
        if !all.contains(&i) {
            self.comes_from(Shelf::Queue);
            all = self.around();
        }
        self.place = all.iter().position(|n| *n == i).unwrap_or(self.place);
    }
    pub(super) fn comes_from(&mut self, s: Shelf) {
        if self.from != s {
            self.before.clear();
            self.drawn = None;
        }
        self.from = s;
        self.prefs.set("from", self.key_of(s));
    }
    pub(super) fn key_of(&self, s: Shelf) -> String {
        match s {
            Shelf::Queue => String::new(),
            Shelf::Loved => "loved".into(),
            Shelf::Most => "most".into(),
            Shelf::Rested => "rested".into(),
            Shelf::Radio => "radio".into(),
            Shelf::Mates => "mates".into(),
            Shelf::Own(i) => format!("list {}", self.lists.own().get(i).map_or("", |l| &l.name)),
        }
    }
    /// The list it played from when it was closed.
    pub(super) fn shelf_again(&mut self) {
        let Some(s) = self.shelf_of(self.prefs.all["from"].as_str().unwrap_or_default()) else { return };
        (self.shelf, self.from) = (s, s);
        self.freeze(&self.lies());
    }
    pub(super) fn shelves(&self) -> Vec<Shelf> {
        let radio = (!self.lists.radio().songs.is_empty()).then_some(Shelf::Radio);
        let mates = self.lists.songs(Shelf::Mates).is_some_and(|s| !s.is_empty()).then_some(Shelf::Mates);
        [Shelf::Queue, Shelf::Loved, Shelf::Most, Shelf::Rested].into_iter().chain(radio).chain(mates).chain((0..self.lists.own().len()).map(Shelf::Own)).collect()
    }
    pub(super) fn shelf_of(&self, key: &str) -> Option<Shelf> {
        self.shelves().into_iter().find(|s| self.key_of(*s) == key)
    }
    fn freeze(&mut self, all: &[usize]) {
        self.frozen = all.iter().map(|i| self.files[*i].path.clone()).collect();
    }
    pub(super) fn play_row(&mut self, i: usize) {
        self.play_from(self.shelf, &self.lies(), i);
    }
    pub(super) fn play_from(&mut self, s: Shelf, all: &[usize], i: usize) {
        self.comes_from(s);
        self.freeze(all);
        if self.now == Some(i) {
            self.play(!self.playing);
        } else {
            self.select(i, true, None);
        }
    }
    /// All of the list, from the first or in any order.
    pub(super) fn play_shelf(&mut self, shuffled: bool) {
        self.play_all(self.shelf, &self.lies(), shuffled);
    }
    pub(super) fn play_all(&mut self, s: Shelf, all: &[usize], shuffled: bool) {
        let Some(first) = all.first().copied() else { return };
        self.comes_from(s);
        self.freeze(all);
        self.shuffled = shuffled;
        self.before.clear();
        let i = if shuffled { self.draw_lot(usize::MAX).unwrap_or(first) } else { first };
        self.select(i, true, None);
    }
    pub(super) fn show_shelf(&mut self, s: Shelf) {
        if self.shelf != s {
            self.shelf = s;
            self.lies.take();
            (self.find, self.typing, self.scroll) = (String::new(), false, 0.0);
            self.rows_at = Instant::now();
            if let Some(at) = self.lies().iter().position(|i| Some(*i) == self.now) {
                self.reveal(at);
            }
            self.dirty = true;
        }
    }
    pub(super) fn shelf_name(&self, s: Shelf) -> String {
        match s {
            Shelf::Queue => "Queue".into(),
            Shelf::Loved => "Favourites".into(),
            Shelf::Most => "Most played".into(),
            Shelf::Rested => "Not heard for a month".into(),
            Shelf::Radio => mixes::title_of(&self.lists.radio().name),
            Shelf::Mates => "Heard together".into(),
            Shelf::Own(i) => self.lists.own().get(i).map_or(String::new(), |l| l.name.clone()),
        }
    }
    /// What to say where there is nothing.
    pub(super) fn nothing_here(&self) -> &'static str {
        match self.shelf {
            _ if !self.find.is_empty() => "No songs match",
            Shelf::Queue => "Songs you add come here",
            Shelf::Loved => "Songs with a heart come here",
            Shelf::Radio => "Right-click a song to start its radio",
            Shelf::Mates => "What you hear with friends comes here",
            Shelf::Own(_) => "Right-click a song to add it here",
            _ if !self.prefs.on("suggest", true) => "“Suggest songs” in the settings counts them",
            Shelf::Most => "Songs you play come here",
            Shelf::Rested => "Songs you have not heard for a month come here",
        }
    }

    // What is done with songs.
    pub(super) fn loves(&self, i: usize) -> bool {
        self.files.get(i).is_some_and(|t| self.lists.has(Shelf::Loved, &t.path))
    }
    pub(super) fn love(&mut self, i: usize) {
        let Some(path) = self.files.get(i).map(|t| t.path.clone()) else { return };
        if self.lists.has(Shelf::Loved, &path) {
            self.lists.take(Shelf::Loved, &path);
        } else {
            self.lists.put(Shelf::Loved, &path);
            self.keep_favourites();
        }
        self.keep_lists();
    }
    /// The list a song can be moved in and taken out of: the one that is shown, or else the queue.
    pub(super) fn held_by(&self, i: usize) -> Option<Shelf> {
        let path = &self.files.get(i)?.path;
        if self.shelf != Shelf::Queue && self.lists.has(self.shelf, path) {
            return Some(self.shelf);
        }
        (i < self.queued).then_some(Shelf::Queue)
    }
    pub(super) fn take_out(&mut self, i: usize) {
        match self.held_by(i) {
            Some(Shelf::Queue) => self.remove(i),
            Some(s) => {
                let path = self.files[i].path.clone();
                self.lists.take(s, &path);
                self.keep_lists();
            }
            None => (),
        }
    }
    /// At the beginning or the end of its list already.
    pub(super) fn at_end(&self, i: usize, first: bool) -> bool {
        let Some(s) = self.held_by(i) else { return true };
        let all = self.on_shelf(s);
        let end = if first { all.first() } else { all.last() };
        end == Some(&i)
    }
    pub(super) fn shift(&mut self, i: usize, first: bool) {
        let Some(s) = self.held_by(i) else { return };
        let path = self.files[i].path.clone();
        if s != Shelf::Queue {
            self.lists.shift(s, &path, first);
            return self.keep_lists();
        }
        let mut all = self.queue();
        let p = all.remove(i);
        all.insert(if first { 0 } else { all.len() }, p);
        self.line_up(all);
        self.save();
    }
    /// Out of the queue.
    pub(super) fn remove(&mut self, i: usize) {
        if i >= self.files.len() {
            return;
        }
        let mut queue = self.queue();
        if i < queue.len() {
            queue.remove(i);
        }
        let all = self.around();
        if self.now == Some(i) && (self.from == Shelf::Queue || !all.contains(&i)) {
            let at = all.iter().position(|n| *n == i).unwrap_or(self.place);
            self.note_time();
            self.now = None;
            self.sound.stop();
            self.line_up(queue);
            let all = self.around();
            match all.get(at.min(all.len().saturating_sub(1))) {
                Some(i) => self.select(*i, self.playing, None),
                None => {
                    self.play(false);
                    self.new_film();
                }
            }
        } else {
            self.line_up(queue);
        }
        self.save();
    }
    /// The file is in the recycle bin.
    pub(super) fn lose(&mut self, path: &Path) {
        self.lists.lose(path);
        if let Err(e) = self.lists.save() {
            eprintln!("Cannot keep the playlists {e}");
        }
        if let Some(i) = self.files.iter().position(|t| t.path == path) {
            self.remove(i);
        }
    }
    pub(super) fn clear_queue(&mut self) {
        if self.from == Shelf::Queue {
            self.note_time();
            self.sound.stop();
            self.now = None;
            self.play(false);
            self.new_film();
        }
        self.line_up(vec![]);
        self.save();
    }
    pub(super) fn follow_name(&mut self, old: &Path, new: &Path) {
        self.lists.follow(old, new);
        self.keep_lists();
    }
    pub(super) fn add_to_queue(&mut self, path: PathBuf) {
        let mut all = self.queue();
        all.push(path);
        self.line_up(all);
        self.save();
        self.say("Added to the queue");
    }
    /// Into a playlist, or out of it again.
    pub(super) fn put_into(&mut self, n: usize, path: &Path) {
        let (s, name) = (Shelf::Own(n), self.shelf_name(Shelf::Own(n)));
        let has = self.lists.has(s, path);
        if has {
            self.lists.take(s, path);
        } else {
            self.lists.put(s, path);
        }
        self.keep_lists();
        self.say(&if has { format!("Taken out of {name}") } else { format!("Added to {name}") });
    }
    /// The songs of a list at YouTube or Spotify. If it is here already, only what is new is added.
    pub(super) fn list_came(&mut self, all: Option<(String, Vec<PathBuf>)>) {
        let Some((name, songs)) = all.filter(|a| !a.1.is_empty()) else { return self.say("This playlist cannot be read. Is it public?") };
        let name: String = name.trim().chars().take(80).collect();
        let n = self.lists.make(if name.is_empty() { "Playlist" } else { &name });
        let s = Shelf::Own(n);
        let before = self.lists.songs(s).map_or(0, Vec::len);
        for p in &songs {
            self.lists.put(s, p);
        }
        let new = self.lists.songs(s).map_or(0, Vec::len) - before;
        self.keep_lists();
        self.lies.take();
        self.show_shelf(s);
        self.dirty = true;
        let name = self.shelf_name(s);
        self.say(&match new {
            0 => format!("{name} is here already"),
            1 => format!("1 new song in {name}"),
            n if before > 0 => format!("{n} new songs in {name}"),
            n => format!("{name}, {n} songs"),
        });
    }
    /// A new playlist with one song, or into the one that has this name already.
    pub(super) fn make_list(&mut self, name: &str, path: Option<&Path>) {
        let name: String = name.trim().chars().take(80).collect();
        if name.is_empty() {
            return;
        }
        let n = self.lists.own().iter().position(|l| l.name == name).unwrap_or_else(|| self.lists.make(&name));
        if let Some(p) = path {
            self.lists.put(Shelf::Own(n), p);
        }
        self.keep_lists();
    }
    pub(super) fn drop_list(&mut self, n: usize) {
        self.lists.drop(n);
        let after = |s: Shelf| match s {
            Shelf::Own(i) if i == n => Shelf::Queue,
            Shelf::Own(i) if i > n => Shelf::Own(i - 1),
            s => s,
        };
        let (shelf, from) = (after(self.shelf), after(self.from));
        if self.shelf == Shelf::Own(n) {
            self.show_shelf(Shelf::Queue);
        }
        self.shelf = shelf;
        self.comes_from(from);
        self.keep_lists();
    }
    /// What was written becomes a playlist, or its new name.
    pub(super) fn name_list(&mut self) {
        let Some(Card { what: What::Name { list, song, field }, .. }) = self.cards.last() else { return };
        let (list, song, name) = (*list, song.clone(), field.string().trim().to_owned());
        if name.is_empty() {
            return;
        }
        let known = self.lists.own().iter().position(|l| l.name == name);
        if known.is_some_and(|k| Some(k) != list) && song.is_none() {
            return self.say("A playlist with that name is already there");
        }
        self.close();
        match list {
            Some(n) => {
                self.lists.name(n, &name);
                self.comes_from(self.from);
                self.keep_lists();
            }
            None => {
                let n = self.lists.make(&name);
                match song {
                    Some(p) => {
                        self.lists.put(Shelf::Own(n), &p);
                        self.keep_lists();
                        self.say(&format!("Added to {name}"));
                    }
                    None => {
                        self.keep_lists();
                        self.show_shelf(Shelf::Own(n));
                    }
                }
            }
        }
    }

    // Its menus.
    pub(super) fn shelves_menu(&self) -> Vec<Option<Item>> {
        let one = |icon, s: Shelf| {
            let n = if s == Shelf::Queue { self.queued } else { self.on_shelf(s).len() };
            Some(Item { on: self.shelf == s, note: n.to_string(), ..Item::new(icon, self.shelf_name(s), Do::Shelf(s)) })
        };
        let mut all = vec![one("queue", Shelf::Queue), None, one("heart", Shelf::Loved), one("chart", Shelf::Most), one("tile-moon", Shelf::Rested)];
        if !self.lists.radio().songs.is_empty() {
            all.push(one("tile-record", Shelf::Radio));
        }
        if self.lists.songs(Shelf::Mates).is_some_and(|s| !s.is_empty()) {
            all.push(one("tile-mates", Shelf::Mates));
        }
        all.push(None);
        all.extend((0..self.lists.own().len()).map(|i| one("playlist", Shelf::Own(i))));
        all.push(Some(Item::new("plus", "New playlist…", Do::Name(None))));
        all.push(Some(Item::new("web", "From a link…", Do::Link)));
        all
    }
    pub(super) fn menu_into(&self, path: &Path) -> Vec<Option<Item>> {
        let one = |(i, l): (usize, &crate::lists::List)| Some(Item { on: self.lists.has(Shelf::Own(i), path), ..Item::new("playlist", l.name.clone(), Do::Put(i)) });
        let mut all: Vec<_> = self.lists.own().iter().enumerate().map(one).collect();
        if !all.is_empty() {
            all.push(None);
        }
        all.push(Some(Item::new("plus", "New playlist…", Do::Name(None))));
        all
    }
    /// For a place in the list with no song on it.
    pub(super) fn shelf_menu(&self) -> Vec<Option<Item>> {
        let mut all = vec![];
        if !self.lies().is_empty() {
            all.extend([Some(Item::new("play", "Play all", Do::Start(false))), Some(Item::new("shuffle", "Shuffle", Do::Start(true)))]);
        }
        if let Shelf::Own(i) = self.shelf {
            all.extend([None, Some(Item::new("rename", "Rename the playlist…", Do::Name(Some(i)))), Some(Item { bad: true, ..Item::new("trash", "Delete the playlist…", Do::Drop(i)) })]);
        }
        if all.first().is_some_and(Option::is_none) {
            all.remove(0);
        }
        all
    }
    pub(super) fn love_items(&self, i: usize) -> Vec<Option<Item>> {
        let mut all = vec![item("heart", if self.loves(i) { "Remove from favourites" } else { "Add to favourites" }, Act::Love), item("playlist", "Add to a playlist…", Act::Into)];
        if i >= self.queued {
            all.push(item("queue", "Add to the queue", Act::Queue));
        }
        all
    }

    // How it looks.
    /// A heart, which fills and jumps a little when somebody means it.
    pub(super) fn draw_heart(&self, g: &Painter, b: Rect, side: f32, spot: Spot, loved: bool, quiet: Color) {
        let lit = self.lit(spot, loved);
        let side = side * self.size_of(spot) * (1.0 + 0.34 * (lit * std::f32::consts::PI).sin());
        g.icon("heart", b.center(side, side), quiet.alpha(quiet.a * (1.0 - lit)), false);
        g.icon("heart", b.center(side, side), rgb(RED).alpha(lit), true);
    }
    /// The button that fetches a song: an arrow, then a ring that fills, then a tick.
    pub(super) fn draw_down(&self, g: &Painter, b: Rect, (spot, here, comes): (Spot, bool, Option<f32>), p: Palette, there: f32) {
        let (warm, side) = (self.warm(spot), 16.0 * self.size_of(spot));
        let quiet = p.dim.mix(p.accent, warm);
        let quiet = quiet.alpha(quiet.a * there);
        if here {
            let q = side / 2.0;
            g.circle(b.cx(), b.cy(), q, p.accent.alpha(0.18 * there));
            g.icon("tick", b.center(side * 0.62, side * 0.62), p.accent.alpha(there), false);
        } else if let Some(part) = comes {
            let ring = b.center(side, side);
            g.stroke(ring, side / 2.0, 1.8, p.track.alpha(p.track.a * there));
            g.arc(b.cx(), b.cy(), side / 2.0 - 0.9, part.max(0.06), 1.8, p.accent.alpha(there));
            g.fill(b.center(5.0, 5.0), 1.2, quiet);
        } else {
            g.icon("offline", b.center(side, side), quiet, false);
        }
    }
    /// Fetch a song, or say why there is nothing to fetch.
    pub(super) fn fetch(&mut self, i: usize) {
        let Some((path, title)) = self.files.get(i).map(|t| (t.path.clone(), t.title.clone())) else { return };
        if self.keeper.has(&path) {
            self.say("It is downloaded and plays without the internet. A right click can remove it");
        } else if self.keeper.comes(&path).is_some() {
            self.fetched.remove(&path);
            let _ = self.keeper.forget(&path);
            self.say("Not downloaded");
        } else {
            self.keeper.keep(&path);
            self.fetched.insert(path);
            self.say(&format!("Downloading · {title}"));
        }
        self.dirty = true;
    }
    /// The name of the list, which opens the others, and what can be done with all of it.
    pub(super) fn draw_shelf(&self, g: &Painter, inner: Rect, spots: &mut Vec<(Rect, Spot)>) {
        let (p, _) = self.tone();
        let queue = self.shelf == Shelf::Queue;
        let mut end = inner.right();
        if queue {
            for (name, wide, spot) in [("Add files", 76.0, Spot::Add), ("Folder", 62.0, Spot::Folder)] {
                let b = rect(end - wide, inner.y, wide, 32.0);
                let size = 1.0 - (1.0 - self.size_of(spot)) * 0.5;
                g.fill(b.center(b.w * size, b.h * size), 8.0, p.card.mix(p.track, self.warm(spot)));
                g.text(name, b, style(13.0, 600, p.text).middle());
                spots.push((b, spot));
                end = b.x - 8.0;
            }
        } else if !self.lies().is_empty() {
            for (name, shuffled) in [("shuffle", true), ("play", false)] {
                let (b, spot) = (rect(end - 32.0, inner.y, 32.0, 32.0), Spot::Do(Do::Start(shuffled)));
                let (warm, size) = (self.warm(spot), self.size_of(spot));
                g.circle(b.cx(), b.cy(), (16.0 + warm) * size, if shuffled { p.card.mix(p.track, warm) } else { p.accent });
                g.icon(name, b.center(16.0 * size, 16.0 * size), if shuffled { p.text } else { p.on_accent }, !shuffled);
                spots.push((b, spot));
                end = b.x - 8.0;
            }
        }
        let (name, count) = (self.shelf_name(self.shelf), if queue { self.queued.to_string() } else { String::new() });
        let far = g.measure(&count, 13.0, MONO);
        let room = end - inner.x - 24.0 - if queue { far + 8.0 } else { 0.0 };
        // A long name is written smaller before it is cut.
        let size = (20.0 * (room - 6.0) / g.measure(&name, 20.0, 600).max(1.0)).clamp(13.5, 20.0);
        let wide = (g.measure(&name, size, 600) + 1.0).min(room);
        let b = rect(inner.x - 4.0, inner.y, wide + 26.0, 32.0);
        g.fill(b, 8.0, p.card.alpha(p.card.a * self.warm(Spot::Shelves)));
        g.text(&name, rect(inner.x, inner.y, wide, 32.0), style(size, 600, p.text));
        g.icon("down", rect(inner.x + wide + 3.0, b.cy() - 7.0, 15.0, 15.0), p.dim.mix(p.accent, self.warm(Spot::Shelves)), false);
        g.text(&count, rect(b.right() + 4.0, inner.y, far + 4.0, 32.0), style(13.0, MONO, p.dim));
        spots.push((b, Spot::Shelves));
    }
    /// What is beneath the songs.
    pub(super) fn draw_end(&self, g: &Painter, a: Rect, spots: &mut Vec<(Rect, Spot)>) {
        let (p, _) = self.tone();
        let mut one = |b: Rect, name: &str, spot| {
            g.fill(b, 8.0, p.card.alpha(p.card.a * self.warm(spot)));
            g.text(name, b, style(13.0, 400, p.dim).middle());
            spots.push((b, spot));
        };
        let y = a.bottom() - 36.0;
        match self.shelf {
            Shelf::Queue if self.queued == 0 => (),
            Shelf::Queue => one(rect(a.cx() - 50.0, y, 100.0, 28.0), "Clear queue", Spot::Clear),
            Shelf::Own(i) => {
                one(rect(a.cx() - 84.0, y, 80.0, 28.0), "Rename", Spot::Do(Do::Name(Some(i))));
                one(rect(a.cx() + 4.0, y, 80.0, 28.0), "Delete", Spot::Do(Do::Drop(i)));
            }
            _ => {
                let n = self.lies().len();
                let text = if n == 1 { "1 song".into() } else { format!("{n} songs") };
                g.text(&text, rect(a.x, y, a.w, 28.0), style(13.0, 400, p.dim).middle());
            }
        }
    }
    pub(super) fn draw_naming(&self, g: &mut Painter, a: Rect, list: Option<usize>, field: &Field, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        self.headline(g, a, if list.is_some() { "Rename the playlist" } else { "New playlist" }, spots);
        let b = rect(16.0, 60.0, a.w - 32.0, 36.0);
        g.fill(b, 10.0, p.card);
        g.stroke(b, 10.0, 2.0, p.accent);
        field.draw(g, b.inset(11.0, 0.0), style(14.0, 400, p.text), true, p.accent);
        if field.string().is_empty() {
            g.text("Name", b.inset(13.0, 0.0), style(14.0, 400, p.dim));
        }
        spots.push((b, Spot::Do(Do::Field(0))));
        self.button(g, rect(16.0, a.h - 52.0, 90.0, 36.0), "Cancel", false, Do::Done, spots);
        self.button(g, rect(a.w - 116.0, a.h - 52.0, 100.0, 36.0), if list.is_some() { "Rename" } else { "Create" }, true, Do::Save, spots);
    }

    // How long it was heard.
    pub(super) fn heard_for(&mut self, seconds: f64) {
        self.listened.real += seconds;
        if self.listened.real >= HEARD {
            self.note_time();
        }
    }
    pub(super) fn note_time(&mut self) {
        let seconds = std::mem::take(&mut self.listened.real).round() as u32;
        let Some(t) = self.track().filter(|_| seconds > 0 && self.prefs.on("diary", true)) else { return };
        let (id, name, day) = (remote::id(&t.path), t.name(), diary::today());
        let file = self.dir.join(format!("diary-{}.json", &day[..4]));
        if self.diary.as_ref().is_none_or(|d| d.0 != file) {
            self.diary = Some((file.clone(), diary::Diary::load(&file)));
        }
        if let Some((_, d)) = &mut self.diary {
            d.heard(&day, &id, &name, seconds);
            if let Err(e) = d.save(&file) {
                eprintln!("Cannot keep the listening time {e}");
            }
        }
    }
    pub(super) fn forget_time(&mut self) {
        self.diary = None;
        self.listened.real = 0.0;
        for f in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with("diary-") {
                let _ = fs::remove_file(f.path());
            }
        }
    }

    // What went wrong.
    pub(super) fn tell_fall(&mut self) {
        if self.fell.is_some() && self.cards.is_empty() && self.window.is_visible() && !self.window.is_minimized() {
            if let Some(text) = self.fell.take() {
                self.open(What::Report { text, fell: true });
            }
        }
    }
    pub(super) fn report_now(&mut self) {
        let text = report::now(&self.dir);
        self.open(What::Report { text, fell: false });
    }
    fn report_text(&self) -> Option<String> {
        match self.cards.last().map(Card::what) {
            Some(What::Report { text, .. }) => Some(text.replace('\n', "\r\n")),
            _ => None,
        }
    }
    pub(super) fn copy_report(&mut self) {
        let Some(text) = self.report_text() else { return };
        let done = song::copy_text(self.window.hwnd(), &text).is_ok();
        self.say(if done { "Report copied" } else { "The clipboard is busy" });
    }
    pub(super) fn save_report(&mut self) {
        let Some(text) = self.report_text() else { return };
        self.close();
        let (dialog, proxy) = (rfd::FileDialog::new().set_parent(&self.window), self.proxy.clone());
        thread::spawn(move || {
            let Some(to) = dialog.add_filter("Text", &["txt"]).set_file_name("Rusty Music report.txt").save_file() else { return };
            let done = fs::write(&to, text).is_ok();
            let _ = proxy.send_event(Action::Say(if done { "Report saved" } else { "Could not save the report" }.into()));
        });
    }
    const TOLD: &'static str = "This says where it happened and what the player said last. It stays on this PC: give it to those who help you, if you like, and read it before you do.";
    pub(super) fn report_high(&self, text: &str, wide: f32) -> (f32, f32) {
        let high = |s: &str, size, w| self.gfx.shared.measure(s, size, 400, Some(w)).1;
        (high(Self::TOLD, 13.0, wide - 32.0), high(text, 11.5, wide - 56.0) + 20.0)
    }
    pub(super) fn draw_report(&self, g: &mut Painter, a: Rect, scroll: f32, text: &str, fell: bool, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        self.headline(g, a, if fell { "The player closed by itself" } else { "Report a problem" }, spots);
        let (told, high) = self.report_high(text, a.w);
        let small = |size, c| TextStyle { wrap: true, ..style(size, 400, c) };
        g.text(Self::TOLD, rect(16.0, 52.0, a.w - 32.0, told), small(13.0, p.dim));
        let view = rect(16.0, 52.0 + told + 12.0, a.w - 32.0, a.h - told - 64.0 - 66.0);
        g.fill(view, 10.0, p.card);
        g.clip(view);
        g.text(text, rect(28.0, view.y + 10.0 + scroll, a.w - 56.0, high), small(11.5, p.text));
        g.unclip();
        let y = a.h - 52.0;
        self.button(g, rect(16.0, y, 90.0, 36.0), if fell { "Not now" } else { "Cancel" }, false, Do::Done, spots);
        self.button(g, rect(a.w - 206.0, y, 80.0, 36.0), "Copy", false, Do::CopyReport, spots);
        self.button(g, rect(a.w - 116.0, y, 100.0, 36.0), "Save…", true, Do::SaveReport, spots);
    }
}
