//! What is known about a song beside its name: how long it is, and how many at YouTube like it and have played it.
//! It is kept, so that the queue does not have to ask each time.
use crate::{keep, music, online, sound, tube, web, Action};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{channel, Sender},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tao::event_loop::EventLoopProxy;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Counts {
    pub likes: Option<u64>,
    pub plays: Option<u64>,
}
impl Counts {
    pub fn any(&self) -> bool {
        self.likes.is_some() || self.plays.is_some()
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Fact {
    long: Option<f64>,
    counts: Counts,
    /// When they were asked for, in seconds.
    at: u64,
}
/// They grow slowly.
const DAY: u64 = 24 * 60 * 60;
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Something was found out about a song.
#[derive(Debug)]
pub enum Fresh {
    Long(Vec<(PathBuf, f64)>),
    Counts(PathBuf, Counts),
}
pub struct Facts {
    file: PathBuf,
    all: HashMap<PathBuf, Fact>,
    asked: HashSet<PathBuf>,
    long: Sender<Vec<PathBuf>>,
    counts: Sender<(PathBuf, String, f64)>,
}
impl Facts {
    pub fn new(dir: &Path, tell: EventLoopProxy<Action>) -> Facts {
        let file = dir.join("facts.json");
        let all = fs::read(&file).map(|b| read(&b)).unwrap_or_default();
        let (long, want) = channel::<Vec<PathBuf>>();
        let teller = tell.clone();
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            for songs in want {
                let (far, here): (Vec<PathBuf>, Vec<PathBuf>) = songs.into_iter().partition(|p| web::of(p).is_some());
                for some in here.chunks(24) {
                    let known = some.iter().filter_map(|p| Some((p.clone(), sound::length(p)?))).collect();
                    let _ = teller.send_event(Action::Fresh(Fresh::Long(known)));
                }
                for some in far.chunks(40) {
                    match lengths(some) {
                        Ok(known) => drop(teller.send_event(Action::Fresh(Fresh::Long(known)))),
                        Err(e) => eprintln!("Nobody says how long they are {e}"),
                    }
                }
            }
        });
        let (counts, want) = channel::<(PathBuf, String, f64)>();
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            while let Ok(mut song) = want.recv() {
                // Who goes through the queue quickly wants only the last one.
                thread::sleep(Duration::from_millis(400));
                while let Ok(newer) = want.try_recv() {
                    song = newer;
                }
                let (path, name, long) = song;
                match counted(&path, &name, long) {
                    Ok(c) => drop(tell.send_event(Action::Fresh(Fresh::Counts(path, c)))),
                    Err(e) => eprintln!("Nobody says how many like it {e}"),
                }
            }
        });
        Facts { file, all, asked: HashSet::new(), long, counts }
    }
    pub fn long(&self, song: &Path) -> Option<f64> {
        self.all.get(song)?.long
    }
    pub fn counts(&self, song: &Path) -> Counts {
        self.all.get(song).map_or(Counts::default(), |f| f.counts)
    }
    /// Find out how long these are, if it is not known. Once each.
    pub fn measure<'a>(&mut self, songs: impl Iterator<Item = &'a PathBuf>) {
        let new: Vec<PathBuf> = songs.filter(|p| self.long(p).is_none() && !self.asked.contains(*p)).cloned().collect();
        if !new.is_empty() {
            self.asked.extend(new.iter().cloned());
            let _ = self.long.send(new);
        }
    }
    /// It is on, so its length is sure.
    pub fn lasts(&mut self, song: &Path, long: f64) {
        if long > 0.0 && self.long(song).is_none_or(|l| (l - long).abs() > 1.0) {
            self.all.entry(song.into()).or_default().long = Some(long);
            self.save();
        }
    }
    pub fn count(&mut self, song: &Path, name: String, long: f64) {
        if self.all.get(song).is_none_or(|f| now().saturating_sub(f.at) > DAY) {
            let _ = self.counts.send((song.into(), name, long));
        }
    }
    pub fn learn(&mut self, new: Fresh) {
        match new {
            Fresh::Long(all) => all.into_iter().for_each(|(p, l)| self.all.entry(p).or_default().long = Some(l)),
            Fresh::Counts(p, c) => {
                let f = self.all.entry(p).or_default();
                (f.counts, f.at) = (c, now());
            }
        }
        self.save();
    }
    fn save(&self) {
        let one = |(p, f): (&PathBuf, &Fact)| json!({"song": p, "long": f.long, "likes": f.counts.likes, "plays": f.counts.plays, "at": f.at});
        let all: Vec<Value> = self.all.iter().map(one).collect();
        let half = self.file.with_extension("part");
        if let Err(e) = fs::write(&half, Value::from(all).to_string()).and_then(|()| fs::rename(&half, &self.file)) {
            eprintln!("Cannot keep what is known {e}");
        }
    }
}
fn read(text: &[u8]) -> HashMap<PathBuf, Fact> {
    let v: Value = serde_json::from_slice(text).unwrap_or_default();
    let one = |v: &Value| {
        let counts = Counts { likes: v["likes"].as_u64(), plays: v["plays"].as_u64() };
        Some((PathBuf::from(v["song"].as_str()?), Fact { long: v["long"].as_f64(), counts, at: v["at"].as_u64().unwrap_or(0) }))
    };
    v.as_array().into_iter().flatten().filter_map(one).collect()
}
/// How long songs of YouTube are, all at once. Spotify does not say it.
fn lengths(songs: &[PathBuf]) -> online::Tried<Vec<(PathBuf, f64)>> {
    let of = |p: &PathBuf| web::of(p).filter(|w| w.0 == web::YOUTUBE).map(|w| w.1.to_owned());
    let ids: Vec<String> = songs.iter().filter_map(of).collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let known = music::lengths(&ids)?;
    Ok(songs.iter().filter_map(|p| Some((p.clone(), *known.get(&of(p)?)?))).collect())
}
/// For a file it has to be surely the same song: its name, who sings it, and how long it is.
fn counted(song: &Path, name: &str, long: f64) -> online::Tried<Counts> {
    let id = match web::of(song) {
        Some((web::YOUTUBE, id)) => id.to_owned(),
        Some(_) => keep::video(song).or_else(|_| tube::same(name))?,
        None => {
            let same = |k: &music::Known| online::extra(name, &k.title, &k.artist) == Some(0) && (k.long - long).abs() <= 3.0;
            match music::songs(name)?.into_iter().find(same) {
                Some(k) => k.id,
                None => return Ok(Counts::default()),
            }
        }
    };
    online::counts(&id)
}
/// As short as people say it: 950, 44K, 3.3B.
pub fn short(n: u64) -> String {
    let Some((unit, name)) = [(1_000_000_000u64, "B"), (1_000_000, "M"), (1000, "K")].into_iter().find(|u| n >= u.0) else { return n.to_string() };
    // Not more than there are.
    match n * 10 / unit {
        t if t < 100 && t % 10 > 0 => format!("{}.{}{name}", t / 10, t % 10),
        t => format!("{}{name}", t / 10),
    }
}
/// All of it, in groups of three.
pub fn whole(n: u64) -> String {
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
/// How long a song is, for a narrow place.
pub fn clock(s: f64) -> String {
    let s = s as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_are_short() {
        let all = [0, 950, 1000, 1999, 44_139, 999_999, 1_000_000, 19_420_411, 3_295_522_871];
        assert_eq!(all.map(short), ["0", "950", "1K", "1.9K", "44K", "999K", "1M", "19M", "3.2B"]);
        assert_eq!([0, 950, 1000, 19_420_411].map(whole), ["0", "950", "1,000", "19,420,411"]);
        assert_eq!([7.9, 367.0, 3725.0].map(clock), ["0:07", "6:07", "1:02:05"]);
    }
    #[test]
    fn what_was_kept_comes_back() {
        let all = read(br#"[{"song":"a","long":3.5,"likes":7,"plays":null,"at":9},{"song":"b"},{"x":1}]"#);
        assert_eq!(all[Path::new("a")], Fact { long: Some(3.5), counts: Counts { likes: Some(7), plays: None }, at: 9 });
        assert_eq!((all.len(), all[Path::new("b")]), (2, Fact::default()));
        assert!(read(b"nothing").is_empty());
    }
    #[test]
    #[ignore = "asks the internet"]
    fn youtube_says_it() {
        let song = web::path(web::YOUTUBE, "YQHsXMglC9A", "Adele - Hello");
        println!("{:?}", lengths(std::slice::from_ref(&song)).unwrap());
        let c = counted(&song, "Adele - Hello", 367.0).unwrap();
        println!("{c:?} {:?}", counted(Path::new("Adele - Hello.mp3"), "Adele - Hello", 295.5));
        assert!(c.likes.unwrap() > 1_000_000 && c.plays > c.likes);
    }
}
