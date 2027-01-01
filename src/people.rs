//! The artists of this player: what they look like, who is followed, and what they have brought out. It lies in one
//! small file, so that the home page is there at once, and YouTube Music is asked about each only once a day.
use crate::music::{Person, Whole};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const DAY: u64 = 24 * 60 * 60;
/// So many are remembered that nobody follows.
const MANY: usize = 60;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct One {
    pub name: String,
    pub art: Option<String>,
    pub follows: bool,
    asked: u64,
    /// The numbers of the albums and singles that are no news any more.
    known: Vec<String>,
    /// The latest of them, and when it came, if that was while somebody looked.
    pub last: Option<Whole>,
    pub came: u64,
}
pub struct People {
    file: PathBuf,
    pub all: Vec<One>,
}
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
/// The year an album says it is from.
pub fn year(w: &Whole) -> u32 {
    w.by.rsplit(" • ").next().and_then(|y| y.trim().parse().ok()).unwrap_or(0)
}
impl People {
    pub fn load(file: PathBuf) -> People {
        People { all: fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(), file }
    }
    fn save(&self) {
        let part = self.file.with_extension("part");
        let done = serde_json::to_vec(&self.all).map_err(io::Error::from).and_then(|b| fs::write(&part, b)).and_then(|()| fs::rename(&part, &self.file));
        if let Err(e) = done {
            eprintln!("Cannot keep the artists {e}");
        }
    }
    pub fn of(&self, name: &str) -> Option<&One> {
        self.all.iter().find(|o| same(&o.name, name))
    }
    fn one(&mut self, name: &str) -> &mut One {
        let at = self.all.iter().position(|o| same(&o.name, name)).unwrap_or_else(|| {
            self.all.push(One { name: name.into(), ..Default::default() });
            self.all.len() - 1
        });
        &mut self.all[at]
    }
    pub fn follow(&mut self, name: &str, on: bool) {
        self.one(name).follows = on;
        self.save();
    }
    pub fn followed(&self) -> impl Iterator<Item = &One> {
        self.all.iter().filter(|o| o.follows)
    }
    /// Those of them about whom nobody was asked today.
    pub fn due(&self, names: &[String], now: u64) -> Vec<String> {
        names.iter().filter(|n| self.of(n).is_none_or(|o| now.saturating_sub(o.asked) > DAY)).cloned().collect()
    }
    /// What YouTube Music says about one of them. Gives the latest album or single, if it is new.
    pub fn learn(&mut self, name: &str, found: Option<&Person>, now: u64) -> Option<Whole> {
        let one = self.one(name);
        one.asked = now;
        let mut new = None;
        if let Some(p) = found {
            one.art = p.art.clone().or(one.art.take());
            // The newest stand first in each of the two; an album is more than its single.
            let last = [p.albums.first(), p.singles.first()].into_iter().flatten().rev().max_by_key(|w| year(w)).cloned();
            let first = one.known.is_empty();
            if let Some(w) = last {
                if !first && !one.known.contains(&w.id) {
                    one.came = now;
                    new = Some(w.clone());
                }
                one.last = Some(w);
            }
            one.known = p.albums.iter().chain(&p.singles).map(|w| w.id.clone()).collect();
        }
        if self.all.len() > MANY {
            let old = self.all.iter().filter(|o| !o.follows).map(|o| o.asked).min();
            if let Some(at) = self.all.iter().position(|o| !o.follows && Some(o.asked) == old) {
                self.all.remove(at);
            }
        }
        self.save();
        new
    }
}
/// The picture at an address, from the folder if it was there before.
pub fn picture(dir: &Path, url: &str) -> Option<Vec<u8>> {
    let name = url.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let file = dir.join("people").join(format!("{name:016x}.jpg"));
    fs::read(&file).ok().or_else(|| {
        let new = crate::music::picture(url)?;
        let _ = fs::create_dir_all(dir.join("people")).and_then(|()| fs::write(&file, &new));
        Some(new)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_was_not_there_before_is_new() {
        let to = std::env::temp_dir().join(format!("rusty-people-{}.json", std::process::id()));
        let _ = fs::remove_file(&to);
        let w = |id: &str, by: &str| Whole { id: id.into(), name: id.into(), by: by.into(), album: true, art: None };
        let mut all = People::load(to.clone());
        all.follow("Adele", true);
        let mut p = Person { name: "Adele".into(), albums: vec![w("30", "Album • 2021")], singles: vec![w("easy", "Single • 2021")], ..Default::default() };
        assert!(all.learn("adele", Some(&p), 100).is_none());
        assert_eq!(all.of("Adele").unwrap().last.as_ref().unwrap().id, "30");
        p.singles.insert(0, w("new", "Single • 2027"));
        assert_eq!(all.learn("Adele", Some(&p), 200).unwrap().id, "new");
        assert!(all.learn("Adele", Some(&p), 300).is_none());
        let names = ["Adele".to_owned(), "Fairuz".to_owned()];
        assert_eq!((all.due(&names, 400), all.due(&names, 400 + 2 * DAY).len()), (vec!["Fairuz".to_owned()], 2));
        let again = People::load(to.clone());
        assert!(again.followed().count() == 1 && again.of("adele").unwrap().came == 200);
        fs::remove_file(to).unwrap();
    }
}
