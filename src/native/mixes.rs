//! Mixes: one for the day, out of what is heard most here and what goes well with it, and one for each mood. Those
//! take the lists YouTube Music has for a mood, and among them the songs of this player that are as lively as that.
use super::{tune::path_of, *};
use crate::{
    beats::Beats,
    music::{self, scatter, weave, Seed},
};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};

pub(super) struct Mood {
    pub(super) name: &'static str,
    pub(super) icon: &'static str,
    pub(super) colors: (u32, u32),
    /// The page of YouTube Music, and the lists of it that are meant. The second ones are for who hears Arabic songs.
    place: &'static str,
    lists: &'static [&'static str],
    arabic: &'static [&'static str],
    /// Which of the own songs, if the calmest is 0 and the liveliest 1.
    own: (f32, f32),
}
pub(super) const MOODS: [Mood; 5] = [
    Mood { name: "Daily", icon: "tile-star", colors: (0xff5f6d, 0xffa35c), place: "", lists: &[], arabic: &[], own: (0.0, 1.0) },
    Mood {
        name: "Calm",
        icon: "tile-drop",
        colors: (0x2f80ed, 0x56ccf2),
        place: "Chill",
        lists: &["Super Chill", "Unwind", "Soft Touch", "Low Key", "Acoustic Pop", "Mellow Indie", "Soothing Soul"],
        arabic: &["Classy Arabic", "Tarab", "El Zaman El Gameel"],
        own: (0.0, 0.34),
    },
    Mood {
        name: "Energy",
        icon: "motion",
        colors: (0xf2501e, 0xf9c02d),
        place: "Energize",
        lists: &["Pump-Up Pop", "Dance Pop Bangers", "Huge Dance Hits", "Feeling Epic EDM", "EDM Anthems", "Dance Hits", "All-Time Pumped-Up Hits"],
        arabic: &["Arabic EDM Anthems", "Khaleeji Party", "Egyptian Party Starters", "Iraqi Party", "Mahraganat"],
        own: (0.66, 1.0),
    },
    Mood {
        name: "Focus",
        icon: "tile-layers",
        colors: (0x11998e, 0x38d39f),
        place: "Focus",
        lists: &["Lofi Loft", "Lofi Flow State", "Living Room Lofi", "Ambient Focus", "deep chill", "Classical Focus"],
        arabic: &["Egyptian Instrumental"],
        own: (0.05, 0.45),
    },
    Mood {
        name: "Night",
        icon: "tile-moon",
        colors: (0x3a1c71, 0xa44fbf),
        place: "Chill",
        lists: &["Chill R&B", "Innerwaves", "Easy Modern Soul", "deep chill", "Relaxing Evening", "Acoustic Soul"],
        arabic: &["3am Ya Sayyad", "Sad Arabic Pop"],
        own: (0.12, 0.55),
    },
];
/// So many of each there are at most, and so many have to be known before their mood says anything.
const THEIRS: usize = 45;
const OWN: usize = 14;
const KNOWN: usize = 6;
/// A song of this player: where it is, and how often it was played.
type Mine = (PathBuf, u32);

pub(super) fn look_of(dir: &Path, song: &Path) -> PathBuf {
    dir.join("looks").join(remote::file_id(song))
}
pub(super) fn beats_of(dir: &Path, song: &Path) -> Option<Beats> {
    let all = fs::read(look_of(dir, song)).ok()?;
    Beats::unpack(all.get(all.len().checked_sub(crate::beats::SIZE)?..)?)
}
fn dice() -> usize {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() as usize / 64)
}
/// Those of them that suit a mood.
fn suits(dir: &Path, own: &[Mine], (from, to): (f32, f32)) -> Vec<PathBuf> {
    let mut all: Vec<(f32, &PathBuf)> = own.iter().filter_map(|(p, _)| Some((beats_of(dir, p)?.lively, p))).filter(|l| l.0 > 0.0).collect();
    if all.len() < KNOWN {
        return vec![];
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n = all.len() as f32;
    all[(n * from) as usize..((n * to).ceil() as usize).min(all.len())].iter().map(|a| a.1.clone()).collect()
}
fn make(dir: &Path, which: usize, mut own: Vec<Mine>) -> Vec<PathBuf> {
    let (mood, dice) = (&MOODS[which], dice());
    let mut theirs = vec![];
    let mut mine: Vec<PathBuf>;
    if which == 0 {
        // What is played most, and what goes with some of it.
        own.sort_by_key(|o| std::cmp::Reverse(o.1));
        own.truncate(40);
        let mut some: Vec<PathBuf> = own.into_iter().map(|o| o.0).collect();
        scatter(&mut some[..], dice);
        for song in some.iter().take(4) {
            let id = web::of(song).filter(|w| w.0 == web::YOUTUBE).map(|w| w.1.to_owned());
            let name = song.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let asked = music::station(&Seed::Song(id, name), dice, &mut |all| theirs.extend(all.into_iter().skip(1).take(THEIRS / 4)));
            if let Err(e) = asked {
                eprintln!("Nothing like one of the songs {e}");
            }
            thread::sleep(Duration::from_millis(250));
        }
        mine = some;
    } else {
        mine = suits(dir, &own, mood.own);
        let arabic = own.iter().filter(|o| o.0.file_stem().is_some_and(|n| n.to_string_lossy().chars().any(|c| ('\u{600}'..'\u{700}').contains(&c)))).count();
        let wanted = [(mood.lists, if arabic * 5 > own.len() { 1 } else { 2 }, mood.place), (mood.arabic, (arabic * 5 > own.len()) as usize, "Arabic")];
        for (names, many, place) in wanted.into_iter().filter(|w| w.1 > 0) {
            match music::mood(place, names, many, dice) {
                Ok(all) => theirs.extend(all),
                Err(e) => eprintln!("No lists for a mood {e}"),
            }
        }
        scatter(&mut mine, dice);
    }
    scatter(&mut theirs, dice / 3);
    theirs.truncate(THEIRS);
    mine.truncate(OWN);
    let mut there = std::collections::HashSet::new();
    let theirs: Vec<PathBuf> = theirs.iter().map(path_of).collect();
    let all = if theirs.is_empty() { mine } else { weave(theirs, mine) };
    all.into_iter().filter(|p| there.insert(remote::file_id(p))).collect()
}
/// What was mixed for a day.
fn daily(dir: &Path) -> Option<Vec<PathBuf>> {
    let (day, songs): (String, Vec<PathBuf>) = serde_json::from_slice(&fs::read(dir.join("daily.json")).ok()?).ok()?;
    (day == crate::diary::today() && !songs.is_empty()).then_some(songs)
}

impl Player {
    pub(super) fn play_mix(&mut self, which: usize) {
        self.close_all();
        let name = format!("{} mix", MOODS[which].name);
        self.radio = radio::Radio { turn: self.radio.turn + 1, name: name.clone(), ..Default::default() };
        self.prefs.set("radioOf", Value::Null);
        if let Some(songs) = daily(&self.dir).filter(|_| which == 0) {
            return self.begin_radio(&name, songs);
        }
        let mine = |(i, t): (usize, &Track)| {
            let times = self.plays.count(&remote::id(&t.path)).0;
            // What only a radio brought here is not theirs yet.
            (!alone(&t.path) && (times > 0 || i < self.queued)).then(|| (t.path.clone(), times))
        };
        let own: Vec<Mine> = self.files.iter().enumerate().filter_map(mine).collect();
        if which == 0 && own.is_empty() {
            return self.say("Play some songs first, and then there is a mix for you");
        }
        self.answer(&format!("Making your {}…", name.to_lowercase()));
        let (dir, proxy, turn) = (self.dir.clone(), self.proxy.clone(), self.radio.turn);
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let all = make(&dir, which, own);
            if which == 0 && !all.is_empty() {
                let _ = serde_json::to_vec(&(crate::diary::today(), &all)).map(|b| fs::write(dir.join("daily.json"), b));
            }
            let _ = proxy.send_event(Action::Mixed(turn, all));
        });
    }
    pub(super) fn mix_came(&mut self, turn: u32, songs: Vec<PathBuf>) {
        if turn != self.radio.turn {
            return;
        }
        let name = self.radio.name.clone();
        if songs.is_empty() {
            return self.answer("YouTube Music does not answer. Please try again");
        }
        self.begin_radio(&name, songs);
    }
    /// The songs on this PC are listened to one after the other, without hurry, so that their mood and beat are known.
    pub(super) fn learn_songs(&self) {
        let (dir, all) = (self.dir.clone(), self.files.iter().map(|t| t.path.clone()).filter(|p| web::of(p).is_none()).collect::<Vec<_>>());
        if all.is_empty() || !self.prefs.on("suggest", true) {
            return;
        }
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(90));
            // Windows gives it only what nobody else needs, also of the disk.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
            for song in all {
                if look_of(&dir, &song).is_file() {
                    continue;
                }
                while power::now().battery || power::now().scarce || crate::desk::film() {
                    thread::sleep(Duration::from_secs(60));
                }
                // One that cannot be read is tried again the next time.
                if let Ok(s) = sound::study(sound::file(song.clone())) {
                    keep_look(&dir, &song, &s);
                }
                thread::sleep(Duration::from_secs(3));
            }
        });
    }
}
pub(super) fn keep_look(dir: &Path, song: &Path, s: &sound::Study) {
    if let Err(e) = fs::create_dir_all(dir.join("looks")).and_then(|()| fs::write(look_of(dir, song), s.pack())) {
        eprintln!("Cannot keep what a song is like {e}");
    }
}
/// How a radio or a mix is called.
pub(super) fn title_of(name: &str) -> String {
    if name.ends_with(" mix") {
        name.to_owned()
    } else {
        format!("{name} radio")
    }
}
impl Player {
    /// The beat at the beginning of the song that comes next, before it comes.
    pub(super) fn ask_beat(&mut self) {
        let Some(path) = self.follows_now().filter(|p| self.head.as_ref().is_none_or(|h| h.0 != *p)) else { return };
        self.head = None;
        if !self.prefs.on("dj", true) || !self.prefs.on("blend", true) || alone(&path) || self.tail.is_none() {
            return;
        }
        let (dir, proxy) = (self.dir.clone(), self.proxy.clone());
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let beat = beats_of(&dir, &path).map(|b| Ok(b.head)).unwrap_or_else(|| {
                let open = match (web::of(&path), keep::file(&dir, &path)) {
                    (None, _) => sound::file(path.clone()),
                    (_, Some(f)) => sound::file(f),
                    _ => {
                        if let Some(left) = tube::refused() {
                            return Err(tube::refusal_text(left).into());
                        }
                        tube::song(dir.clone(), keep::video(&path)?)
                    }
                };
                sound::begin_of(open)
            });
            match beat {
                Ok(b) => drop(proxy.send_event(Action::Beat(path, b))),
                Err(e) => eprintln!("No beat of the next song {e}"),
            }
        });
    }
    /// The song that follows when this one ends.
    pub(super) fn follows_now(&self) -> Option<PathBuf> {
        if self.repeat == 2 || self.sleeps_after() {
            return None;
        }
        if let Some(p) = self.up_next.first() {
            return Some(p.clone());
        }
        if self.shuffled {
            return self.drawn.clone();
        }
        let all = self.around();
        let to = self.onwards(&all, 1);
        if self.repeat == 0 && to >= all.len() as i64 {
            return None;
        }
        all.get(to.rem_euclid(all.len().max(1) as i64) as usize).and_then(|i| self.files.get(*i)).map(|t| t.path.clone())
    }
    /// How the next one is laid on this one, if both have a beat that allows it.
    pub(super) fn meeting(&self) -> Option<(PathBuf, crate::beats::Meet)> {
        let (path, head) = self.head.as_ref().filter(|_| self.speed == 1.0 && self.prefs.on("dj", true))?;
        let m = crate::beats::meet(self.tail.as_ref()?, head)?;
        (self.follows_now().as_ref() == Some(path)).then(|| (path.clone(), m))
    }
}

/// What plays is shown to friends at Discord, if somebody wants that.
impl Player {
    pub(super) fn discord_changed(&mut self) {
        let number = crate::discord::number(&self.dir).filter(|_| self.prefs.on("discord", false));
        self.discord = number.map(|n| (crate::discord::Discord::new(n), None));
    }
    pub(super) fn run_discord(&mut self) {
        let Some((_, was)) = &self.discord else { return };
        let (at, length) = self.sound.at();
        // Who jumps in a song is somewhere else in it from then on.
        let begun = (suggest::now() as f64 - at) as u64 / 4;
        let now = (self.playing && self.ready).then(|| self.turn * 1_000_000_007 + begun);
        if was.map(|w| w / 1_000_000_007) == now.map(|n| n / 1_000_000_007) && was.zip(now).is_none_or(|(a, b)| a.abs_diff(b) < 2) {
            return;
        }
        let song = self.track().filter(|_| now.is_some()).map(|t| crate::discord::Song { path: t.path.clone(), title: t.title.clone(), artist: t.artist.clone(), at, length });
        if let Some((d, was)) = &mut self.discord {
            *was = now;
            d.tell(song);
        }
    }
}
