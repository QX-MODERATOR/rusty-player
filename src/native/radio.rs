//! A radio: all songs of one artist, the own ones and those of YouTube, or songs like one song. When it comes to its
//! end, that of an artist begins again in another order, and the other one asks for more. It is a list of its own, so the queue stays as it is.
use super::*;
use crate::{
    alike::alike,
    lists::{List, Shelf},
    music::{among, core, scatter, sings, weave, Known, Seed},
};

/// When so few are left, it asks for more; and so many that were heard stay.
const FEW: usize = 5;
const HEARD: usize = 50;
/// It does not ask again before, if nothing came.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Radio {
    pub(super) turn: u32,
    /// Since when somebody is asked, and whether it is for the beginning.
    pub(super) asked: Option<Instant>,
    pub(super) begins: bool,
    /// What it will be called, while the one before still plays.
    pub(super) name: String,
}

fn dice() -> usize {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() as usize)
}

impl Player {
    fn set_radio(&mut self, name: &str, songs: Vec<PathBuf>) {
        self.lists.tune(List { name: name.into(), songs });
        self.keep_lists();
    }
    /// The songs that are here already begin at once, and the others follow.
    pub(super) fn tune_in(&mut self, seed: Seed) {
        let name = match &seed {
            Seed::Artist(n) => n,
            Seed::Song(_, n) => n.rsplit_once(" - ").map_or(&n[..], |n| n.1),
        }
        .to_owned();
        let own = if let Seed::Artist(n) = &seed { self.sung_by(n) } else { vec![] };
        self.radio = Radio { turn: self.radio.turn + 1, asked: Some(Instant::now()), begins: own.is_empty(), name: name.clone() };
        self.prefs.set("radioOf", if let Seed::Artist(n) = &seed { Value::from(n.clone()) } else { Value::Null });
        if own.is_empty() {
            self.answer(&format!("Looking for {name} radio…"));
        } else {
            self.begin_radio(&name, own);
        }
        crate::tune_in(self.proxy.clone(), self.radio.turn, seed);
    }
    pub(super) fn begin_radio(&mut self, name: &str, songs: Vec<PathBuf>) {
        self.set_radio(name, songs);
        let all = self.on_shelf(Shelf::Radio);
        self.play_all(Shelf::Radio, &all, self.shuffled);
        self.lies.take();
        self.show_shelf(Shelf::Radio);
        self.answer(&mixes::title_of(name));
    }
    /// Only the songs of this artist that are here.
    pub(super) fn begin_mix(&mut self, name: &str) {
        let own = self.sung_by(name);
        if !own.is_empty() {
            self.radio = Radio { turn: self.radio.turn + 1, name: name.into(), ..Default::default() };
            self.prefs.set("radioOf", name);
            self.begin_radio(name, own);
        }
    }
    /// Those of this artist, in any order.
    fn sung_by(&self, name: &str) -> Vec<PathBuf> {
        let mut there = std::collections::HashSet::new();
        // The same song may be in several lists.
        let mut all: Vec<PathBuf> = self.files.iter().filter(|t| among(&t.artist, name) && there.insert(core(&t.title))).map(|t| t.path.clone()).collect();
        scatter(&mut all, dice());
        all
    }
    /// Songs like this one follow it.
    pub(super) fn radio_from(&mut self, i: usize) {
        let Some((path, name)) = self.files.get(i).map(|t| (t.path.clone(), t.name())) else { return };
        let id = web::of(&path).filter(|w| w.0 == web::YOUTUBE).map(|w| w.1.to_owned());
        let title = self.files[i].title.clone();
        self.prefs.set("radioOf", Value::Null);
        self.set_radio(&title, vec![path.clone()]);
        let Some(i) = self.files.iter().position(|t| t.path == path) else { return };
        if self.now == Some(i) {
            // It just goes on.
            self.comes_from(Shelf::Radio);
            self.play(true);
        } else {
            self.play_all(Shelf::Radio, &[i], false);
        }
        self.lies.take();
        self.show_shelf(Shelf::Radio);
        self.radio = Radio { turn: self.radio.turn + 1, asked: Some(Instant::now()), begins: false, name: title.clone() };
        self.answer(&format!("{title} radio"));
        crate::tune_in(self.proxy.clone(), self.radio.turn, Seed::Song(id, name));
    }
    pub(super) fn radio_came(&mut self, turn: u32, all: Vec<Known>) {
        if turn != self.radio.turn {
            return;
        }
        let name = self.radio.name.clone();
        let begins = std::mem::take(&mut self.radio.begins);
        if all.is_empty() {
            // It is asked again later, unless this was the beginning.
            if begins {
                self.answer(&format!("There is no radio for {name}"));
            }
            return;
        }
        self.radio.asked = None;
        let there = if begins { vec![] } else { self.lists.radio().songs.clone() };
        let known: Vec<(String, String)> = there.iter().filter_map(|p| self.files.iter().find(|t| t.path == *p)).map(|t| (t.title.clone(), t.artist.clone())).collect();
        // Of one artist there are hundreds, whose names are written the same.
        let whose = self.radio_of();
        let titles: std::collections::HashSet<String> = known.iter().map(|k| core(&k.0)).collect();
        let same = |k: &Known| match whose {
            Some(_) => titles.contains(&core(&k.title)),
            None => known.iter().any(|(t, a)| sings(a, &k.artist) && alike(t, &k.title) > 0.85),
        };
        let new = |k: &Known| !there.iter().any(|p| web::of(p).is_some_and(|w| w.1 == k.id)) && !same(k);
        let more: Vec<PathBuf> = all.into_iter().filter(new).map(|k| tune::path_of(&k)).collect();
        if begins {
            return self.begin_radio(&name, more);
        }
        // Those that were heard, then the others with the own ones among them.
        let at = self.track().and_then(|t| there.iter().position(|p| *p == t.path)).map_or(0, |i| i + 1);
        let mut songs = there[at.saturating_sub(HEARD)..at].to_vec();
        songs.extend(weave(more, there[at..].to_vec()));
        self.set_radio(&name, songs);
        self.lies.take();
        self.prepare();
        self.dirty = true;
    }
    /// The artist, if it is the radio of one.
    fn radio_of(&self) -> Option<String> {
        self.prefs.all["radioOf"].as_str().map(str::to_owned)
    }
    /// Before it ends, it asks for more, like the last one.
    pub(super) fn radio_goes_on(&mut self) {
        if self.from != Shelf::Radio || self.radio.asked.is_some_and(|t| t.elapsed() < PATIENCE) {
            return;
        }
        let songs = &self.lists.radio().songs;
        let left = self.track().and_then(|t| songs.iter().rev().position(|p| *p == t.path));
        if left.is_none_or(|l| l >= FEW) {
            return;
        }
        if self.radio_of().is_some() {
            // Nobody else belongs here, so what was heard comes again.
            let (name, all) = (self.lists.radio().name.clone(), songs.clone());
            let at = self.track().and_then(|t| all.iter().position(|p| *p == t.path)).unwrap_or(0);
            let mut again = all[..at].to_vec();
            scatter(&mut again, dice());
            self.set_radio(&name, all[at..].iter().cloned().chain(again).collect());
            self.lies.take();
            self.dirty = true;
            return;
        }
        let Some(last) = songs.last().and_then(|p| self.files.iter().find(|t| t.path == *p)) else { return };
        let id = web::of(&last.path).filter(|w| w.0 == web::YOUTUBE).map(|w| w.1.to_owned());
        let (seed, name) = (Seed::Song(id, last.name()), self.lists.radio().name.clone());
        self.radio = Radio { turn: self.radio.turn + 1, asked: Some(Instant::now()), begins: false, name };
        crate::tune_in(self.proxy.clone(), self.radio.turn, seed);
    }
}
