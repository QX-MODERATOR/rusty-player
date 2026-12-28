//! All songs on this computer, and only songs: no voice messages, ringtones, or sounds of games and programs.
//! Many threads walk through the folders at once and leave out whole trees where there is no music. What is
//! left is opened to see how long it is and how it sounds.
use lofty::file::AudioFile;
use std::{
    collections::HashSet,
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        Condvar, Mutex,
    },
    time::Duration,
};
use windows::{core::HSTRING, Win32::Storage::FileSystem::GetDriveTypeW};

const AUDIO: [&str; 7] = ["mp3", "m4a", "flac", "ogg", "opus", "aac", "wav"];
/// A minute of music is larger than this.
const LEAST: u64 = 600_000;
/// Folders of Windows and of programs.
const NOT: [&str; 18] = [
    "windows",
    "windows.old",
    "program files",
    "program files (x86)",
    "programdata",
    "appdata",
    "perflogs",
    "recovery",
    "system volume information",
    "node_modules",
    "site-packages",
    "venv",
    "steamapps",
    "steamlibrary",
    "epic games",
    "riot games",
    "xboxgames",
    "windowsapps",
];
/// What the folders of chats, recorders and sounds have in their names.
const TALK: [&str; 18] = [
    "whatsapp",
    "telegram",
    "messenger",
    "viber",
    "voice",
    "recording",
    "recorder",
    "ringtone",
    "notification",
    "alarms",
    "sound effect",
    "soundeffect",
    "sfx",
    "sample",
    "podcast",
    "واتساب",
    "تسجيل",
    "نغمات",
];
/// Files that only lie in the folder of a program, a game or somebody's work.
const WORK: [&str; 7] = [".git", "package.json", "cargo.toml", "unityplayer.dll", "steam_api64.dll", "steam_api.dll", "unins000.exe"];

pub fn drives() -> Vec<PathBuf> {
    // 3 is a disk that stays in the computer.
    (b'A'..=b'Z').map(|c| format!("{}:\\", c as char)).filter(|d| unsafe { GetDriveTypeW(&HSTRING::from(d.as_str())) } == 3).map(PathBuf::from).collect()
}
fn skipped(name: &str) -> bool {
    name.starts_with(['.', '$']) || NOT.contains(&name) || TALK.iter().any(|t| name.contains(t))
}
/// Names that phones and recorders give.
fn spoken(stem: &str) -> bool {
    let chat = stem.rsplit_once("-wa").is_some_and(|(_, n)| n.starts_with(|c: char| c.is_ascii_digit()));
    let lesson = ["tutorial", "gameplay"].iter().any(|w| stem.contains(w));
    chat || lesson
        || ["ptt-", "aud-", "audio_20", "audio-20", "record", "new recording", "voice", "memo", "call_", "call recording"].iter().any(|s| stem.starts_with(s))
        || TALK.iter().any(|t| stem.contains(t) && *t != "voice" && *t != "sample")
}

/// Everything one folder has: the folders to go on with, and what may be songs.
fn look(dir: &Path) -> (Vec<PathBuf>, Vec<(PathBuf, u64)>) {
    let (mut dirs, mut files) = (vec![], vec![]);
    let Ok(entries) = fs::read_dir(dir) else { return (dirs, files) };
    for e in entries.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().to_lowercase();
        if WORK.contains(&name.as_str()) {
            return (vec![], vec![]);
        }
        // Hidden, of the system, a link, or only in a cloud.
        if m.file_attributes() & (0x2 | 0x4 | 0x400 | 0x1000 | 0x40_0000) != 0 {
            continue;
        }
        if m.is_dir() {
            if !skipped(&name) {
                dirs.push(e.path());
            }
        } else if let Some((stem, ending)) = name.rsplit_once('.') {
            if m.len() >= LEAST && AUDIO.contains(&ending) && !spoken(stem) {
                files.push((e.path(), m.len()));
            }
        }
    }
    (dirs, files)
}
/// From a minute to four hours, and better than speech is recorded.
fn music(path: &Path) -> bool {
    let Ok(f) = lofty::read_from_path(path) else { return false };
    let p = f.properties();
    let rate = p.audio_bitrate().or(p.overall_bitrate()).unwrap_or(0);
    let long = (Duration::from_secs(60)..Duration::from_secs(4 * 3600)).contains(&p.duration());
    long && p.sample_rate().is_none_or(|r| r >= 32_000) && rate >= 64 && (p.channels() != Some(1) || rate > 100)
}

/// How far it is, for others to look at.
#[derive(Default)]
pub struct Search {
    stop: AtomicBool,
    folders: AtomicUsize,
    songs: AtomicUsize,
    over: AtomicBool,
}
/// The songs that are not known yet, by folder; the fullest folder first.
pub fn by_folder(songs: Vec<PathBuf>, known: &[PathBuf]) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let small = |p: &Path| p.to_string_lossy().to_lowercase();
    let known: HashSet<_> = known.iter().map(|p| small(p)).collect();
    let mut groups: Vec<(PathBuf, Vec<PathBuf>)> = vec![];
    for s in songs {
        let Some(dir) = s.parent().filter(|_| !known.contains(&small(&s))).map(Path::to_owned) else { continue };
        match groups.iter_mut().find(|g| g.0 == dir) {
            Some(g) => g.1.push(s),
            None => groups.push((dir, vec![s])),
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
    groups
}
impl Search {
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
    /// How far it is after a while; `None` when it has ended.
    pub fn wait(&self, time: Duration) -> Option<(usize, usize)> {
        std::thread::sleep(time);
        (!self.over.load(Relaxed) && !self.stop.load(Relaxed)).then(|| (self.folders.load(Relaxed), self.songs.load(Relaxed)))
    }
    pub fn run(&self, roots: Vec<PathBuf>) -> Vec<PathBuf> {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 12);
        // Folders to look at, and how many are being looked at.
        let (todo, more) = (Mutex::new((roots, 0usize)), Condvar::new());
        let (seen, songs) = (Mutex::new(HashSet::new()), Mutex::new(vec![]));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| loop {
                    let dir = {
                        let mut t = todo.lock().unwrap();
                        loop {
                            if self.stop.load(Relaxed) {
                                return;
                            }
                            if let Some(d) = t.0.pop() {
                                t.1 += 1;
                                break d;
                            }
                            if t.1 == 0 {
                                return;
                            }
                            t = more.wait(t).unwrap();
                        }
                    };
                    let (dirs, files) = look(&dir);
                    self.folders.fetch_add(1, Relaxed);
                    todo.lock().unwrap().0.extend(dirs);
                    more.notify_all();
                    for (path, size) in files {
                        // A copy in another folder is the same song.
                        let name = path.file_name().unwrap_or_default().to_ascii_lowercase();
                        if !self.stop.load(Relaxed) && music(&path) && seen.lock().unwrap().insert((name, size)) {
                            self.songs.fetch_add(1, Relaxed);
                            songs.lock().unwrap().push(path);
                        }
                    }
                    todo.lock().unwrap().1 -= 1;
                    more.notify_all();
                });
            }
        });
        self.over.store(true, Relaxed);
        let mut songs = songs.into_inner().unwrap();
        songs.sort();
        songs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_songs_are_found() {
        let root = std::env::temp_dir().join(format!("rusty-search-{}", std::process::id()));
        // Silence of this many seconds.
        let wav = |to: &str, rate: u32, secs: u32| {
            let to = root.join(to);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            let n = rate * 4 * secs;
            let mut b =
                [&b"RIFF"[..], &(36 + n).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 2, 0], &rate.to_le_bytes(), &(rate * 4).to_le_bytes(), &[4, 0, 16, 0], b"data", &n.to_le_bytes()]
                    .concat();
            b.resize(44 + n as usize, 0);
            fs::write(to, b).unwrap();
        };
        wav("Music/A - Song.wav", 44100, 61);
        wav("Copy/A - Song.wav", 44100, 61);
        wav("Music/short.wav", 44100, 20);
        wav("Music/speech.wav", 16000, 70);
        wav("Music/AUD-20200101-WA0001.wav", 44100, 61);
        wav("WhatsApp Audio/B.wav", 44100, 61);
        wav("Game/data/C.wav", 44100, 61);
        fs::write(root.join("Game/UnityPlayer.dll"), "").unwrap();
        fs::write(root.join("Music/broken.mp3"), vec![0; 700_000]).unwrap();
        let s = Search::default();
        let found = s.run(vec![root.clone()]);
        assert!(found.len() == 1 && found[0].ends_with("A - Song.wav"), "{found:?}");
        assert_eq!(s.songs.load(Relaxed), 1);
        assert!(by_folder(found.clone(), &[PathBuf::from(found[0].to_string_lossy().to_uppercase())]).is_empty());
        assert_eq!(by_folder(found.clone(), &[]), [(found[0].parent().unwrap().to_owned(), found.clone())]);
        assert!(s.wait(Duration::ZERO).is_none());
        s.stop();
        assert!(s.run(vec![root.clone()]).is_empty());
        fs::remove_dir_all(root).unwrap();
        assert!(spoken("ptt-20200101-wa0003") && spoken("recording (3)") && !spoken("the voice within") && !spoken("a-wall"));
        assert!(skipped("whatsapp business") && skipped("$recycle.bin") && !skipped("my music"));
    }
    #[test]
    #[ignore = "goes through the whole computer"]
    fn this_computer() {
        let (s, at) = (Search::default(), std::time::Instant::now());
        let found = s.run(drives());
        println!("{:?}: {} folders, {} songs", at.elapsed(), s.folders.load(Relaxed), found.len());
        let mut by = std::collections::BTreeMap::<_, Vec<_>>::new();
        found.iter().for_each(|f| by.entry(f.parent().unwrap()).or_default().push(f.file_name().unwrap().to_string_lossy()));
        by.iter().for_each(|(d, f)| println!("{:4} {}   {:?}", f.len(), d.display(), &f[..f.len().min(3)]));
    }
}
