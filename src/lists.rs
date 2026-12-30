//! Favourites and playlists. They hold only where the songs are, and lie in one small file.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// What the list beside the song shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shelf {
    #[default]
    Queue,
    Loved,
    /// These two follow from what was played.
    Most,
    Rested,
    /// Songs of one artist, or like one song, that go on without end.
    Radio,
    /// What was heard together with others.
    Mates,
    Own(usize),
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    pub name: String,
    pub songs: Vec<PathBuf>,
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    loved: Vec<PathBuf>,
    lists: Vec<List>,
    radio: List,
    mates: Vec<PathBuf>,
}
pub struct Lists {
    file: PathBuf,
    all: Kept,
}
impl Lists {
    pub fn load(file: PathBuf) -> Lists {
        let all = match fs::read(&file).map(|b| serde_json::from_slice(&b)) {
            Ok(Ok(all)) => all,
            Ok(Err(e)) => {
                // Somebody made these by hand, so what cannot be read is put aside and not written over.
                eprintln!("Cannot read the playlists {e}");
                let _ = fs::rename(&file, file.with_extension("broken"));
                Kept::default()
            }
            Err(_) => Kept::default(),
        };
        Lists { file, all }
    }
    pub fn save(&self) -> io::Result<()> {
        let part = self.file.with_extension("part");
        fs::write(&part, serde_json::to_vec_pretty(&self.all)?)?;
        fs::rename(part, &self.file)
    }
    pub fn own(&self) -> &[List] {
        &self.all.lists
    }
    /// The songs of one that somebody has put together.
    pub fn songs(&self, s: Shelf) -> Option<&Vec<PathBuf>> {
        match s {
            Shelf::Loved => Some(&self.all.loved),
            Shelf::Radio => Some(&self.all.radio.songs),
            Shelf::Mates => Some(&self.all.mates),
            Shelf::Own(i) => self.all.lists.get(i).map(|l| &l.songs),
            _ => None,
        }
    }
    fn songs_mut(&mut self, s: Shelf) -> Option<&mut Vec<PathBuf>> {
        match s {
            Shelf::Loved => Some(&mut self.all.loved),
            Shelf::Radio => Some(&mut self.all.radio.songs),
            Shelf::Mates => Some(&mut self.all.mates),
            Shelf::Own(i) => self.all.lists.get_mut(i).map(|l| &mut l.songs),
            _ => None,
        }
    }
    pub fn radio(&self) -> &List {
        &self.all.radio
    }
    pub fn tune(&mut self, radio: List) {
        self.all.radio = radio;
    }
    pub fn has(&self, s: Shelf, song: &Path) -> bool {
        self.songs(s).is_some_and(|l| l.iter().any(|p| p == song))
    }
    /// The one loved last comes first; in the others it comes last.
    pub fn put(&mut self, s: Shelf, song: &Path) {
        if self.has(s, song) {
            return;
        }
        if let Some(l) = self.songs_mut(s) {
            l.insert(if s == Shelf::Loved { 0 } else { l.len() }, song.into());
        }
    }
    pub fn take(&mut self, s: Shelf, song: &Path) {
        if let Some(l) = self.songs_mut(s) {
            l.retain(|p| p != song);
        }
    }
    pub fn shift(&mut self, s: Shelf, song: &Path, first: bool) {
        if let Some(l) = self.songs_mut(s) {
            if let Some(i) = l.iter().position(|p| p == song) {
                let p = l.remove(i);
                l.insert(if first { 0 } else { l.len() }, p);
            }
        }
    }
    /// Its place, or that of the one which has this name already.
    pub fn make(&mut self, name: &str) -> usize {
        self.all.lists.iter().position(|l| l.name == name).unwrap_or_else(|| {
            self.all.lists.push(List { name: name.into(), songs: vec![] });
            self.all.lists.len() - 1
        })
    }
    pub fn name(&mut self, i: usize, name: &str) {
        if let Some(l) = self.all.lists.get_mut(i) {
            l.name = name.into();
        }
    }
    pub fn drop(&mut self, i: usize) {
        if i < self.all.lists.len() {
            self.all.lists.remove(i);
        }
    }
    /// A song has another name now.
    pub fn follow(&mut self, old: &Path, new: &Path) {
        for l in self.all.lists.iter_mut().map(|l| &mut l.songs).chain([&mut self.all.loved, &mut self.all.radio.songs, &mut self.all.mates]) {
            l.iter_mut().filter(|p| **p == old).for_each(|p| *p = new.into());
        }
    }
    /// Its file is gone.
    pub fn lose(&mut self, song: &Path) {
        for l in self.all.lists.iter_mut().map(|l| &mut l.songs).chain([&mut self.all.loved, &mut self.all.radio.songs, &mut self.all.mates]) {
            l.retain(|p| p != song);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_are_kept() {
        let file = std::env::temp_dir().join(format!("rusty-lists-{}.json", std::process::id()));
        let mut l = Lists::load(file.clone());
        let [a, b, c] = ["a.mp3", "ب.mp3", "c.mp3"].map(Path::new);
        for p in [a, b, a] {
            l.put(Shelf::Loved, p);
        }
        let i = l.make("سفر");
        assert_eq!((l.make("x"), l.make("سفر")), (1, 0));
        for p in [a, b] {
            l.put(Shelf::Own(i), p);
        }
        l.shift(Shelf::Own(i), a, false);
        l.follow(b, c);
        l.save().unwrap();
        let mut l = Lists::load(file.clone());
        assert_eq!((l.songs(Shelf::Loved).unwrap(), l.songs(Shelf::Own(0)).unwrap()), (&vec![c.into(), a.into()], &vec![c.into(), a.into()]));
        l.lose(c);
        l.drop(1);
        assert!(!l.has(Shelf::Loved, c) && l.has(Shelf::Own(0), a) && l.own().len() == 1 && l.songs(Shelf::Queue).is_none());
        // What cannot be read is not lost.
        fs::write(&file, "{").unwrap();
        assert!(Lists::load(file.clone()).own().is_empty() && !file.exists());
        assert_eq!(fs::read(file.with_extension("broken")).unwrap(), b"{");
        fs::remove_file(file.with_extension("broken")).unwrap();
    }
}
