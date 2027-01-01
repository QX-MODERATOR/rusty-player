#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod alike;
mod beats;
mod call;
mod color;
mod cover;
mod desk;
mod diary;
mod discord;
mod draw;
mod ear;
mod facts;
mod far;
mod glass;
mod heed;
mod history;
mod hush;
mod inherit;
mod keep;
mod listen;
mod lists;
mod lyrics;
mod music;
mod name;
mod native;
mod online;
mod opus;
mod people;
mod phone;
mod pin;
mod power;
mod remote;
mod report;
mod room;
mod scribe;
mod search;
mod session;
mod song;
mod sound;
mod suggest;
mod timbre;
mod tongue;
mod tray;
mod tube;
mod update;
mod web;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

const TYPES: &[(&str, &str)] = &[
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("m4a", "audio/mp4"),
    ("flac", "audio/flac"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/ogg"),
    ("aac", "audio/aac"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
];
fn kind(path: &Path) -> Option<(&'static str, &'static str)> {
    if let Some((service, _)) = web::of(path) {
        return Some((service, "web"));
    }
    let ext = path.extension()?.to_str()?;
    TYPES.iter().copied().find(|(e, _)| ext.eq_ignore_ascii_case(e))
}
/// The accents to choose from.
const HUES: [u32; 3] = [0xffab69, 0x77dfc7, 0xbdaaff];
/// Look for songs, then for their pictures. Whoever asked knows by the number whether it is still wanted.
fn look_for(tell: tao::event_loop::EventLoopProxy<Action>, turn: u32, words: String) {
    /// What was found last: whoever deletes a letter again shall not wait, nor ask anybody.
    static KNOWN: std::sync::Mutex<Vec<(String, music::Found)>> = std::sync::Mutex::new(vec![]);
    SOUGHT.store(turn, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || {
        let key = words.to_lowercase();
        let known = KNOWN.lock().unwrap().iter().find(|k| k.0 == key).map(|k| k.1.clone());
        let all = known.unwrap_or_else(|| match music::search(&words) {
            Ok(all) => {
                let mut known = KNOWN.lock().unwrap();
                if known.len() >= 24 {
                    known.remove(0);
                }
                known.push((key, all.clone()));
                all
            }
            Err(e) => {
                eprintln!("Cannot look for songs {e}");
                Default::default()
            }
        });
        let pictures: Vec<Want> = all.pictures().into_iter().map(|u| (u.unwrap_or_default(), 88, 88)).collect();
        let _ = tell.send_event(Action::Tunes(turn, Box::new(all)));
        get_pictures(&pictures, &SOUGHT, turn, |i, p| drop(tell.send_event(Action::TuneArt(turn, i, p))));
    });
}
/// Where a picture is, how wide and how high it has to be.
type Want = (String, u32, u32);
/// A few at a time, from the top, as long as nobody asks for others.
fn get_pictures(all: &[Want], last: &std::sync::atomic::AtomicU32, turn: u32, tell: impl Fn(usize, Vec<u8>) + Sync) {
    use std::sync::atomic::Ordering::Relaxed;
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..5 {
            s.spawn(|| {
                let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
                loop {
                    let i = next.fetch_add(1, Relaxed);
                    let Some((url, w, h)) = all.get(i).filter(|_| last.load(Relaxed) == turn) else { return };
                    if let Some(p) = music::picture(url).and_then(|b| draw::decode_to(&b, *w, *h).ok()) {
                        tell(i, p);
                    }
                }
            });
        }
    });
}
/// The number of the last artist somebody looked at.
static MET: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// All about an artist, then the pictures.
fn meet(tell: tao::event_loop::EventLoopProxy<Action>, turn: u32, name: String) {
    MET.store(turn, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || {
        let found = music::person(&name).inspect_err(|e| eprintln!("Nothing about an artist {e}")).ok().flatten();
        let pictures = found.as_ref().map_or(vec![], native::singer::pictures);
        let _ = tell.send_event(Action::Singer(turn, found.map(Box::new)));
        get_pictures(&pictures, &MET, turn, |i, p| drop(tell.send_event(Action::SingerArt(turn, i, p))));
    });
}
/// One artist after the other, without hurry. Then the pictures that are wanted for the home page.
fn ask_people(tell: tao::event_loop::EventLoopProxy<Action>, names: Vec<String>) {
    std::thread::spawn(move || {
        for (i, name) in names.into_iter().enumerate() {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(900));
            }
            match music::person(&name) {
                Ok(found) => drop(tell.send_event(Action::Met(name, found.map(Box::new)))),
                Err(e) => eprintln!("Nothing about an artist {e}"),
            }
        }
    });
}
/// Small square pictures, by their addresses.
fn show_people(tell: tao::event_loop::EventLoopProxy<Action>, dir: PathBuf, urls: Vec<String>) {
    let next = Arc::new(Mutex::new(urls));
    for _ in 0..4 {
        let (next, tell, dir) = (next.clone(), tell.clone(), dir.clone());
        std::thread::spawn(move || {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            loop {
                let Some(url) = next.lock().unwrap().pop() else { return };
                if let Some(p) = people::picture(&dir, &music::sized(&url, FACE, FACE)).and_then(|b| draw::decode_to(&b, FACE, FACE).ok()) {
                    let _ = tell.send_event(Action::Face(url, p));
                }
            }
        });
    }
}
const FACE: u32 = 264;
/// The number of the last search. Pictures for others are not fetched any more.
static SOUGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// How others go on who begin like this.
fn guess(tell: tao::event_loop::EventLoopProxy<Action>, turn: u32, words: String) {
    std::thread::spawn(move || match music::guess(&words) {
        Ok(all) => drop(tell.send_event(Action::Guesses(turn, all))),
        Err(e) => eprintln!("Nobody guesses what is written {e}"),
    });
}
/// The same for a name that was spoken. The first one is played, so nobody waits for pictures.
fn look_for_heard(tell: tao::event_loop::EventLoopProxy<Action>, name: String) {
    std::thread::spawn(move || {
        let song = music::heard(&name).inspect_err(|e| eprintln!("Cannot look for what was said {e}")).unwrap_or_default();
        let _ = tell.send_event(Action::Meant(name, song.map(Box::new)));
    });
}
/// The songs of a radio, for whoever asked with this number.
fn tune_in(tell: tao::event_loop::EventLoopProxy<Action>, turn: u32, seed: music::Seed) {
    std::thread::spawn(move || {
        let dice = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis() as usize);
        let mut any = false;
        let mut came = |all: Vec<music::Known>| {
            any |= !all.is_empty();
            let _ = tell.send_event(Action::Radio(turn, all));
        };
        if let Err(e) = music::station(&seed, dice, &mut came) {
            eprintln!("No radio {e}");
        }
        if !any {
            let _ = tell.send_event(Action::Radio(turn, vec![]));
        }
    });
}
/// How often to see whether the window is covered.
const LOOK: Duration = Duration::from_secs(1);
/// The same while the record is above the windows, whose buttons it has to keep clear of.
const QUICK: Duration = Duration::from_millis(150);
fn scan_folder(root: PathBuf) -> Vec<PathBuf> {
    let mut stack = vec![root];
    let mut files = vec![];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            use std::os::windows::fs::MetadataExt;
            // Avoid following junctions or symbolic links into other trees.
            if meta.file_attributes() & 0x400 != 0 {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path())
            } else if meta.is_file() && kind(&entry.path()).is_some() {
                files.push(entry.path())
            }
        }
    }
    files.sort();
    files
}
/// The song that is on, and how far it is.
#[derive(serde::Serialize, serde::Deserialize)]
struct Place {
    path: PathBuf,
    at: f64,
}
/// The covers asked for last: the window and Windows want the same one.
type Covers = Arc<(PathBuf, Mutex<Option<(PathBuf, cover::Art)>>)>;
fn art(covers: &Covers, path: PathBuf) -> cover::Art {
    let mut last = covers.1.lock().unwrap();
    match &*last {
        Some((p, a)) if *p == path => a.clone(),
        _ => {
            let art = cover::own(&path).or_else(|| online::kept(&covers.0, &path)).unwrap_or_else(|| cover::drawn_for(&path));
            last.insert((path, art)).1.clone()
        }
    }
}
enum Action {
    /// Windows has opened a video.
    Film,
    Transport(String),
    Add(Vec<PathBuf>),
    /// What AcoustID says about a song, or why it could not be asked.
    Heard(PathBuf, Result<Option<(String, String)>, String>),
    /// AcoustID may be asked now, or why not.
    Joined(Result<(), String>),
    /// This song has another cover now.
    Cover(PathBuf),
    /// Folders looked through and songs found until now.
    Searching(usize, usize),
    Searched(Arc<search::Search>, Vec<PathBuf>, Duration),
    /// The songs in the history of one of these people, or why it cannot be read.
    Recalled(Vec<(String, String)>, String, Result<history::Findings, String>),
    /// What YouTube says about one of them: whether it is a song.
    Checked(usize, Option<bool>),
    CheckedAll,
    /// The song behind a link.
    Linked(Option<PathBuf>),
    /// The words of a song, if they were found.
    Words(PathBuf, Option<String>),
    /// Somebody opened the program again, perhaps with files.
    Open(Vec<PathBuf>),
    /// What was chosen beside the clock.
    Tray(&'static str),
    /// What Whisper has heard of a song until now.
    Written(PathBuf, String),
    /// It is laid down, and can be used.
    Writes,
    /// This song is here now, without the internet, or why it is not.
    Kept(PathBuf, Option<String>),
    /// Something happens to the search on the desktop.
    Quest(native::quest::Feel),
    /// More of a song that is fetched is here.
    Keeping,
    /// What the sound of the native player does.
    Sound(sound::Heard),
    /// A few words for the user.
    Say(String),
    /// How long songs are, or how many like one.
    Fresh(facts::Fresh),
    /// The songs of a list that a link leads to, with its name.
    Listed(Option<(String, Vec<PathBuf>)>),
    /// What others do who listen together, the way to them, and the number of a song for them.
    Room(room::News),
    Entered(Option<Box<room::Room>>, String, bool),
    Same(String, Option<String>),
    /// It is nearly morning.
    Dawn,
    /// What a whole file looks like, and how much louder it has to be.
    Studied(PathBuf, Box<sound::Study>),
    /// A cover as pixels, so many on each side.
    Picture(PathBuf, u32, Vec<u8>),
    /// Somebody wants this song.
    Play(String),
    /// The newest version, if it is newer than this one, or that nobody could say.
    News(Result<Option<update::Release>, String>),
    /// It is in place, or why it is not.
    Fetched(Result<(), String>),
    /// Whether the taskbar has a button for the player now.
    Pinned(bool),
    /// What was found for the words somebody wrote, and which time that was.
    Tunes(u32, Box<music::Found>),
    /// How the search could go on.
    Guesses(u32, Vec<String>),
    /// Songs for the radio.
    Radio(u32, Vec<music::Known>),
    /// What was found for a name that was spoken.
    Meant(String, Option<Box<music::Known>>),
    /// The picture of one of them.
    TuneArt(u32, usize, Vec<u8>),
    /// The songs of a mix, and the beat of the song that comes next.
    Mixed(u32, Vec<PathBuf>),
    Beat(PathBuf, beats::Beat),
    /// What the lines of a song mean, for the song with this number.
    Meaning(u64, Vec<String>),
    /// Something on the small player.
    Mini(native::mini::Touch),
    /// What is known about an artist who was asked for by this name, and a small picture for the home page.
    Met(String, Option<Box<music::Person>>),
    Face(String, Vec<u8>),
    /// Songs that go well with this one.
    Hints(PathBuf, Vec<PathBuf>),
    /// What is known about an artist, if there is anything, and one of the pictures.
    Singer(u32, Option<Box<music::Person>>),
    SingerArt(u32, usize, Vec<u8>),
    /// Try to pin, with so many tries left.
    Pin(u32),
    /// The screen is ready for another picture.
    Frame,
    /// Another window came to the front.
    Look,
    /// Something else is behind the record.
    Shades,
    /// What the pointer does to the record on the desktop, and how far the wheel was turned.
    Hand(&'static str, i32),
    /// What a phone wants.
    Phone(phone::Order),
    /// What somebody said to it.
    Call(call::Told),
}
/// Nobody sees what a program with a window prints, so it says in a box why it cannot open.
fn main() {
    let why = match std::panic::catch_unwind(start) {
        Ok(Ok(())) => return,
        Ok(Err(e)) => e.to_string(),
        Err(_) => "It stopped while it was opening.".into(),
    };
    eprintln!("{why}");
    if cfg!(not(debug_assertions)) || std::env::var_os("RUSTY_TEN").is_some() {
        report::tell(&why);
    }
    std::process::exit(1);
}
fn start() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args.first() == Some(&PathBuf::from("--version")) {
        // Those that came before it do not know the second word.
        println!("{}{}", env!("CARGO_PKG_VERSION"), if args.get(1) == Some(&PathBuf::from("native")) { " native" } else { "" });
        return Ok(());
    }
    // Makes the edition that brings Whisper: a folder, and what the new file is called.
    if let [what, folder, out] = &args[..] {
        if what.as_os_str() == "--pack" {
            return scribe::pack(&std::env::current_exe()?, folder, out);
        }
    }
    // Those who still ask for the player of before 0.1.16, or for this one, get it.
    if args.first().is_some_and(|a| ["--native", "--page"].iter().any(|p| a.as_os_str() == *p)) {
        args.remove(0);
    }
    // Files called like this had both beside each other, and may be pinned under their own name.
    let named = std::env::current_exe().is_ok_and(|e| e.file_stem().is_some_and(|n| n.to_string_lossy().contains("Native")));
    let own = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?).join("Rusty Player Native");
    native::run(own, args, if named { pin::NATIVE } else { pin::PLAYER })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_import() {
        let root = std::env::temp_dir().join(format!("rusty-scan-{}", std::process::id()));
        let album = root.join("album");
        std::fs::create_dir_all(&album).unwrap();
        let first = root.join("01.wav");
        let second = album.join("02.MP3");
        let skip = album.join("readme.txt");
        for path in [&first, &second, &skip] {
            std::fs::write(path, []).unwrap();
        }
        assert_eq!(scan_folder(root.clone()), vec![first.clone(), second.clone()]);
        for path in [first, second, skip] {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(album).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn extensions() {
        assert!(kind(Path::new("a.Mp3")).is_some());
        assert!(kind(Path::new("a.mp3.exe")).is_none());
    }
}
