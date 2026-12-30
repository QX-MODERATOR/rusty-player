//! How long each song was heard on each day. It stays on this PC, for a look back at the year.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Diary {
    /// The names of the songs, which may be gone by then.
    names: BTreeMap<String, String>,
    days: BTreeMap<String, BTreeMap<String, u32>>,
}
/// What was heard most in a year.
#[derive(Debug, Default, PartialEq)]
pub struct Year {
    pub seconds: u64,
    /// How many songs, artists and days there were.
    pub heard: usize,
    pub sang: usize,
    pub days: usize,
    /// The first of them, with how long each was heard.
    pub songs: Vec<(String, u64)>,
    pub artists: Vec<(String, u64)>,
}
/// Who skips a song has not heard it.
const HEARD: u64 = 30;
/// By the clock of this PC.
pub fn today() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}
impl Diary {
    pub fn load(file: &Path) -> Diary {
        fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn heard(&mut self, day: &str, id: &str, name: &str, seconds: u32) {
        if seconds > 0 {
            *self.days.entry(day.into()).or_default().entry(id.into()).or_default() += seconds;
            self.names.insert(id.into(), name.into());
        }
    }
    pub fn year(&self, most: usize) -> Year {
        // One song may have come from several places.
        let mut songs = BTreeMap::<&str, u64>::new();
        for (id, s) in self.days.values().flatten() {
            *songs.entry(self.names.get(id).map_or("", |n| n)).or_default() += *s as u64;
        }
        let seconds = songs.values().sum();
        songs.retain(|n, s| !n.is_empty() && *s >= HEARD);
        let mut artists = BTreeMap::<String, (&str, u64)>::new();
        for (n, s) in &songs {
            if let Some((a, _)) = n.split_once(" - ") {
                artists.entry(a.to_lowercase()).or_insert((a, 0)).1 += s;
            }
        }
        let first = |all: Vec<(&str, u64)>| {
            let mut all: Vec<_> = all.into_iter().map(|(n, s)| (n.to_owned(), s)).collect();
            all.sort_by_key(|a| std::cmp::Reverse(a.1));
            all.truncate(most);
            all
        };
        let days = self.days.values().filter(|d| d.values().map(|s| *s as u64).sum::<u64>() >= HEARD).count();
        Year { seconds, heard: songs.len(), sang: artists.len(), days, songs: first(songs.into_iter().collect()), artists: first(artists.into_values().collect()) }
    }
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let part = file.with_extension("part");
        fs::write(&part, serde_json::to_vec(self)?)?;
        fs::rename(part, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_year_adds_up() {
        let mut d = Diary::default();
        for (day, id, name, s) in [("1", "a", "A - B", 40), ("2", "a2", "A - B", 40), ("2", "c", "a - C", 50), ("3", "d", "D", 10), ("4", "e", "E - F - G", 60)] {
            d.heard(day, id, name, s);
        }
        let y = d.year(2);
        assert_eq!((y.seconds, y.heard, y.sang, y.days), (200, 3, 2, 3));
        assert_eq!(y.songs, [("A - B".into(), 80), ("E - F - G".into(), 60)]);
        assert_eq!(y.artists, [("A".into(), 130), ("E".into(), 60)]);
        assert_eq!(Diary::default().year(5), Year::default());
    }
    #[test]
    fn a_day_adds_up() {
        let file = std::env::temp_dir().join(format!("rusty-diary-{}.json", std::process::id()));
        let mut d = Diary::load(&file);
        d.heard("2027-01-01", "a", "A - B", 40);
        d.heard("2027-01-01", "a", "A - C", 20);
        d.heard("2027-01-02", "b", "D", 0);
        d.save(&file).unwrap();
        let d = Diary::load(&file);
        assert_eq!((d.days["2027-01-01"]["a"], d.days.len(), &d.names["a"][..]), (60, 1, "A - C"));
        fs::remove_file(file).unwrap();
        assert!(today().len() == 10 && today().starts_with("20"));
    }
}
