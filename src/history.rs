//! The songs in the history of Chrome. It is a database in a file, and is read only when the user has agreed
//! and asks for it: a copy, which is gone again at once, and of that only the pages of YouTube and Spotify.
//! What is music and what is not has to be guessed from the titles. SQLite is a part of Windows.
use crate::web::{self, Place};
use serde_json::Value;
use std::{
    collections::HashMap,
    ffi::{c_char, c_int, c_void, CString},
    fs, io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};

pub fn chrome() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Google/Chrome/User Data")).filter(|d| d.join("Local State").is_file())
}
/// The people who use Chrome here, as folder and name; the one who used it last is first.
pub fn profiles(chrome: &Path) -> Vec<(String, String)> {
    let state: Value = fs::read(chrome.join("Local State")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let last = state["profile"]["last_used"].as_str().unwrap_or("Default");
    let mut all: Vec<(String, String)> = state["profile"]["info_cache"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(dir, _)| !dir.contains(['/', '\\', ':']) && !dir.starts_with('.') && chrome.join(dir).join("History").is_file())
        .map(|(dir, p)| (dir.clone(), p["name"].as_str().unwrap_or(dir).to_owned()))
        .collect();
    all.sort_by_key(|p| p.0 != last);
    all
}

#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "system" {
    fn sqlite3_open_v2(name: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, len: c_int, out: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(q: *mut c_void) -> c_int;
    fn sqlite3_column_text(q: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(q: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_column_int64(q: *mut c_void, i: c_int) -> i64;
    fn sqlite3_finalize(q: *mut c_void) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
}
const ROW: c_int = 100;
const DONE: c_int = 101;
/// To read and write: what Chrome was in the middle of is undone in the copy.
const OPEN: c_int = 2;
/// Only the pages in question ever leave the file.
const PAGES: &std::ffi::CStr =
    c"SELECT url, title, visit_count, last_visit_time FROM urls WHERE url LIKE 'https://%.youtube.com/%' OR url LIKE 'https://youtube.com/%' OR url LIKE 'https://open.spotify.com/%' ORDER BY last_visit_time DESC";

struct Page {
    url: String,
    title: String,
    visits: u32,
    /// Seconds since 1970; Chrome counts millionths since 1601.
    last: u64,
}
/// A copy with what belongs to it, that goes when it is no longer needed.
struct Copy(PathBuf);
impl Copy {
    const PARTS: [&str; 3] = ["", "-journal", "-wal"];
    fn part(&self, end: &str) -> PathBuf {
        PathBuf::from(format!("{}{end}", self.0.display()))
    }
    fn of(file: &Path, to: PathBuf) -> io::Result<Copy> {
        let copy = Copy(to);
        copy.clear();
        for end in Self::PARTS {
            match fs::copy(format!("{}{end}", file.display()), copy.part(end)) {
                Err(e) if end.is_empty() || e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(copy)
    }
    fn clear(&self) {
        for end in Self::PARTS.into_iter().chain(["-shm"]) {
            let _ = fs::remove_file(self.part(end));
        }
    }
}
impl Drop for Copy {
    fn drop(&mut self) {
        self.clear();
    }
}
fn pages(file: &Path) -> io::Result<Vec<Page>> {
    let name = CString::new(file.to_string_lossy().as_bytes())?;
    let (mut db, mut q, mut all) = (null_mut(), null_mut(), vec![]);
    // The text belongs to the database until the next step, so it is copied at once.
    let end = unsafe {
        let mut end = sqlite3_open_v2(name.as_ptr(), &mut db, OPEN, null());
        if end == 0 {
            end = sqlite3_prepare_v2(db, PAGES.as_ptr(), -1, &mut q, null_mut());
        }
        if end == 0 {
            let text = |i| {
                let t = sqlite3_column_text(q, i);
                if t.is_null() {
                    return String::new();
                }
                String::from_utf8_lossy(std::slice::from_raw_parts(t, sqlite3_column_bytes(q, i).max(0) as usize)).into_owned()
            };
            loop {
                end = sqlite3_step(q);
                if end != ROW {
                    break;
                }
                all.push(Page {
                    url: text(0),
                    title: text(1),
                    visits: sqlite3_column_int64(q, 2).clamp(1, 100_000) as u32,
                    last: (sqlite3_column_int64(q, 3) / 1_000_000 - 11_644_473_600).max(0) as u64,
                });
            }
        }
        sqlite3_finalize(q);
        sqlite3_close(db);
        end
    };
    if end == DONE {
        Ok(all)
    } else {
        Err(io::Error::other(format!("SQLite says {end}")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Song,
    Unsure,
    Other,
}
#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub plays: u32,
    /// When it was played last.
    pub last: u64,
    pub verdict: Verdict,
}
#[derive(Default)]
pub struct Findings {
    /// Songs first, the most played on top. Nothing that is surely something else.
    pub songs: Vec<Found>,
    pub videos: usize,
    pub reels: usize,
}
pub fn read(chrome: &Path, profile: &str, dir: &Path) -> io::Result<Findings> {
    clear(dir);
    let copy = Copy::of(&chrome.join(profile).join("History"), dir.join(format!("history-{}.tmp", std::process::id())))?;
    Ok(sort(pages(&copy.0)?))
}

/// A copy from a time that ended too early must not stay.
pub fn clear(dir: &Path) {
    for f in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.starts_with("history-") && name.contains(".tmp") {
            let _ = fs::remove_file(f.path());
        }
    }
}

/// These say that it is music, and those that it is not. Whole words, small, nothing between them but spaces.
const MUSIC: &[&str] = &[
    "official video",
    "official music video",
    "official audio",
    "official lyric video",
    "official lyrics video",
    "official visualizer",
    "music video",
    "lyric",
    "lyrics",
    "letra",
    "audio",
    "feat",
    "ft",
    "remix",
    "slowed",
    "reverb",
    "sped up",
    "nightcore",
    "mashup",
    "cover",
    "acoustic",
    "instrumental",
    "karaoke",
    "visualizer",
    "prod",
    "song",
    "songs",
    "ost",
    "soundtrack",
    "clip officiel",
    "clipe oficial",
    "video oficial",
    "playlist",
    "اغنية",
    "أغنية",
    "اغاني",
    "أغاني",
    "مهرجان",
    "شيلة",
    "شيله",
    "كلمات",
    "كليب",
    "حصريا",
    "حصرياً",
    "موال",
    "نشيد",
    "انشودة",
    "أنشودة",
    "ريمكس",
    "سورة",
    "تلاوة",
    "القرآن",
    "القران",
    "клип",
    "песня",
    "песни",
    "премьера клипа",
];
const OTHER: &[&str] = &[
    "trailer",
    "teaser",
    "gameplay",
    "tutorial",
    "how to",
    "review",
    "unboxing",
    "vlog",
    "podcast",
    "episode",
    "ep",
    "highlights",
    "reaction",
    "reacts",
    "reacting",
    "news",
    "interview",
    "documentary",
    "full movie",
    "full match",
    "explained",
    "course",
    "lesson",
    "walkthrough",
    "speedrun",
    "livestream",
    "live stream",
    "funny",
    "compilation",
    "challenge",
    "asmr",
    "recipe",
    "season",
    "shorts",
    "meme",
    "memes",
    "part",
    "guide",
    "tips",
    "tricks",
    "minecraft",
    "fortnite",
    "roblox",
    "making of",
    "behind the scenes",
    "حلقة",
    "الحلقة",
    "حلقه",
    "الحلقه",
    "مسلسل",
    "فيلم",
    "شرح",
    "مباراة",
    "ملخص",
    "اهداف",
    "أهداف",
    "بودكاست",
    "اخبار",
    "أخبار",
    "برنامج",
    "مراجعة",
    "طريقة",
    "كيف",
    "وثائقي",
    "لعبة",
    "درس",
    "обзор",
    "серия",
    "трейлер",
];
/// Guess from the title, from how often it was played and from the place it was played at.
fn judge(title: &str, plays: u32, radio: bool) -> Verdict {
    let marks = |c: char| ('\u{64b}'..='\u{65f}').contains(&c);
    let words: Vec<_> = title.to_lowercase().split(|c: char| !c.is_alphanumeric() && !marks(c)).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    let line = format!(" {} ", words.join(" "));
    let says = |list: &[&str]| list.iter().any(|w| line.contains(&format!(" {w} ")));
    // Somebody - something.
    let pair = [" - ", " \u{2013} ", " \u{2014} "].iter().find_map(|d| title.split_once(d)).is_some_and(|(a, b)| !a.trim().is_empty() && !b.trim().is_empty() && a.split_whitespace().count() <= 6);
    let mut sure = 0;
    sure += if says(MUSIC) { 3 } else { 0 };
    sure -= if says(OTHER) { 6 } else { 0 };
    sure += if radio { 3 } else { 0 };
    sure += if pair { 1 } else { 0 };
    // A video is seen once; a song comes back.
    sure += match plays {
        0..=2 => 0,
        3..=5 => 1,
        _ => 2,
    };
    match sure {
        2.. => Verdict::Song,
        ..=-2 => Verdict::Other,
        _ => Verdict::Unsure,
    }
}
fn sort(pages: Vec<Page>) -> Findings {
    struct Seen {
        title: String,
        plays: u32,
        last: u64,
        music: bool,
        radio: bool,
    }
    let (mut all, mut order, mut out) = (HashMap::<(&str, String), Seen>::new(), vec![], Findings::default());
    for p in &pages {
        let (key, music, radio) = match web::place(&p.url) {
            Some(Place::Video { id, music, radio }) => ((web::YOUTUBE, id.to_owned()), music, radio),
            Some(Place::Track(id)) => ((web::SPOTIFY, id.to_owned()), true, false),
            Some(Place::Reel) => {
                out.reels += 1;
                continue;
            }
            Some(Place::Podcast) => {
                out.videos += 1;
                continue;
            }
            None => continue,
        };
        let title = web::title(&p.title);
        // The same one under several addresses, the last visit first.
        let s = all.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            Seen { title: String::new(), plays: 0, last: 0, music: false, radio: false }
        });
        if s.title.is_empty() {
            s.title = title;
        }
        s.plays += p.visits;
        s.last = s.last.max(p.last);
        s.music |= music;
        s.radio |= radio;
    }
    for key in order {
        let s = &all[&key];
        // Removed, or never loaded.
        if s.title.is_empty() {
            continue;
        }
        let verdict = if s.music { Verdict::Song } else { judge(&s.title, s.plays, s.radio) };
        if verdict == Verdict::Other {
            out.videos += 1;
        } else {
            out.songs.push(Found { path: web::path(key.0, &key.1, &s.title), plays: s.plays, last: s.last, verdict });
        }
    }
    out.songs.sort_by_key(|f| (f.verdict, std::cmp::Reverse(f.plays)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn music_is_told_from_videos() {
        for (title, plays) in [
            ("Adele - Hello (Official Music Video)", 1),
            ("Alan Walker - Faded", 4),
            ("lofi beats", 9),
            ("مهرجان دخلنا البحر", 1),
            ("سورة طه اسلام صبحي", 1),
            ("Интонация - Дорога (клип)", 1),
            ("Blinding Lights (slowed + reverb)", 1),
        ] {
            assert_eq!(judge(title, plays, false), Verdict::Song, "{title}");
        }
        for (title, plays) in [
            ("GTA 6 - Official Trailer", 2),
            ("Minecraft - Part 3", 1),
            ("How to fix a bike", 4),
            ("المسلسل التركي الحلقة 12", 1),
            ("Real Madrid vs Barcelona | Highlights", 1),
            ("Full Movie - Audio", 1),
        ] {
            assert_eq!(judge(title, plays, false), Verdict::Other, "{title}");
        }
        for title in ["Alan Walker - Faded", "My cat", "Departed", "Episodes"] {
            assert_eq!(judge(title, 1, false), Verdict::Unsure, "{title}");
        }
        assert_eq!(judge("Departed", 1, true), Verdict::Song, "in a radio of songs");
    }
    /// The columns of Chrome that matter here.
    fn chrome_of(dir: &Path, rows: &[(&str, &str, u32)]) {
        fs::create_dir_all(dir.join("Default")).unwrap();
        fs::write(dir.join("Local State"), r#"{"profile":{"last_used":"Default","info_cache":{"Profile 1":{"name":"Gone"},"Default":{"name":"Me"},"../x":{"name":"No"}}}}"#).unwrap();
        let file = dir.join("Default/History");
        let _ = fs::remove_file(&file);
        let mut sql = "CREATE TABLE urls(id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR, visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER);".to_owned();
        for (i, (url, title, n)) in rows.iter().enumerate() {
            sql += &format!("INSERT INTO urls VALUES({i},'{url}','{}',{n},0,{},0);", title.replace('\'', "''"), 1000 - i);
        }
        let (name, sql) = (CString::new(file.to_str().unwrap()).unwrap(), CString::new(sql).unwrap());
        unsafe {
            let mut db = null_mut();
            assert_eq!(sqlite3_open_v2(name.as_ptr(), &mut db, 6, null()), 0);
            let mut at = sql.as_ptr();
            while *at != 0 {
                let (mut q, mut next) = (null_mut(), null());
                assert_eq!(sqlite3_prepare_v2(db, at, -1, &mut q, &mut next), 0);
                assert_eq!(sqlite3_step(q), DONE);
                sqlite3_finalize(q);
                at = next;
            }
            assert_eq!(sqlite3_close(db), 0);
        }
    }
    #[test]
    fn a_history_is_read_and_left_alone() {
        let dir = std::env::temp_dir().join(format!("rusty-history-{}", std::process::id()));
        chrome_of(
            &dir,
            &[
                ("https://www.youtube.com/watch?v=aaaaaaaaaaa&t=9", "(2) Adele - Hello (Official Video) - YouTube", 2),
                ("https://www.youtube.com/watch?v=aaaaaaaaaaa", "YouTube", 3),
                ("https://www.youtube.com/watch?v=bbbbbbbbbbb", "Cat''s day - YouTube", 1),
                ("https://www.youtube.com/watch?v=ccccccccccc", "GTA 6 Trailer - YouTube", 1),
                ("https://www.youtube.com/shorts/ddddddddddd", "Dance #shorts - YouTube", 8),
                ("https://open.spotify.com/track/7qiZfU4dY1lWllzX7mPBI3", "Shape of You - song and lyrics by Ed Sheeran | Spotify", 7),
                ("https://bank.example/account", "My account", 50),
            ],
        );
        assert_eq!(profiles(&dir), vec![("Default".to_owned(), "Me".to_owned())]);
        let before = fs::read(dir.join("Default/History")).unwrap();
        fs::write(dir.join("history-1.tmp-journal"), "from a crash").unwrap();
        let f = read(&dir, "Default", &dir).unwrap();
        let names: Vec<_> = f.songs.iter().map(|s| (s.path.file_stem().unwrap().to_str().unwrap(), s.plays, s.verdict)).collect();
        assert_eq!(names[..2], [("Ed Sheeran - Shape of You", 7, Verdict::Song), ("Adele - Hello (Official Video)", 5, Verdict::Song)]);
        assert_eq!((f.songs.len(), f.songs[2].verdict, f.videos, f.reels), (3, Verdict::Unsure, 1, 1));
        assert_eq!(fs::read(dir.join("Default/History")).unwrap(), before);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "the copy is gone");
        fs::write(dir.join("Default/History"), b"something else").unwrap();
        assert!(read(&dir, "Default", &dir).is_err() && read(&dir, "Nobody", &dir).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
