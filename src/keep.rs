//! Songs of the web that somebody wants to hear without the internet. They lie in the folder of the player under
//! the number they have there. One after the other is fetched, in the background.
use crate::{online, sound::Tried, tube, web, Action};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        mpsc::{channel, Sender},
        Arc, Mutex,
    },
};
use tao::event_loop::EventLoopProxy;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

fn folder(dir: &Path) -> PathBuf {
    dir.join("offline")
}
/// What the file of a song is called.
fn name(song: &Path) -> Option<String> {
    web::of(song).map(|(service, id)| format!("{service}-{id}.m4a"))
}
/// The file with this song, if it is here.
pub fn file(dir: &Path, song: &Path) -> Option<PathBuf> {
    name(song).map(|n| folder(dir).join(n)).filter(|f| f.is_file())
}
/// The number of the video that has a song.
pub fn video(song: &Path) -> Tried<String> {
    match web::of(song) {
        Some((web::YOUTUBE, id)) => Ok(id.into()),
        // Spotify gives its songs only to its own player, so the same song is played from YouTube.
        Some(_) => tube::same(&song.file_stem().unwrap_or_default().to_string_lossy()),
        None => Err("it is a file".into()),
    }
}

pub struct Keeper {
    dir: PathBuf,
    /// Those that are here, by the names of their files, and those that are on their way.
    here: HashSet<String>,
    coming: Arc<Mutex<HashSet<String>>>,
    ask: Sender<PathBuf>,
}
impl Keeper {
    pub fn new(dir: &Path, tell: EventLoopProxy<Action>) -> Keeper {
        let all = fs::read_dir(folder(dir)).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
        // What was cut off is of no use.
        let (here, rest): (HashSet<String>, Vec<String>) = {
            let (a, b): (Vec<String>, Vec<String>) = all.partition(|n| n.ends_with(".m4a"));
            (a.into_iter().collect(), b)
        };
        for n in rest.iter().filter(|n| n.ends_with(".part")) {
            let _ = fs::remove_file(folder(dir).join(n));
        }
        let (ask, asked) = channel::<PathBuf>();
        let (dir, coming) = (dir.to_owned(), Arc::<Mutex<HashSet<String>>>::default());
        let (d, c) = (dir.clone(), coming.clone());
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            for song in asked {
                let Some(n) = name(&song) else { continue };
                // Somebody may have thought better of it.
                let still = || c.lock().unwrap().contains(&n);
                if !still() {
                    continue;
                }
                let done = fetch(&d, &song, &n, &still);
                let wanted = c.lock().unwrap().remove(&n);
                let gone = match done {
                    Ok(()) if wanted => None,
                    Ok(()) => {
                        let _ = fs::remove_file(folder(&d).join(&n));
                        continue;
                    }
                    Err(_) if !wanted => continue,
                    Err(e) => Some(e.to_string()),
                };
                let _ = tell.send_event(Action::Kept(song, gone));
            }
        });
        Keeper { dir, here, coming, ask }
    }
    pub fn has(&self, song: &Path) -> bool {
        name(song).is_some_and(|n| self.here.contains(&n))
    }
    pub fn comes(&self, song: &Path) -> bool {
        name(song).is_some_and(|n| self.coming.lock().unwrap().contains(&n))
    }
    pub fn keep(&self, song: &Path) {
        if let Some(n) = name(song).filter(|n| !self.here.contains(n)) {
            if self.coming.lock().unwrap().insert(n) {
                let _ = self.ask.send(song.into());
            }
        }
    }
    /// It is here now.
    pub fn came(&mut self, song: &Path) {
        self.here.extend(name(song));
    }
    pub fn forget(&mut self, song: &Path) -> std::io::Result<()> {
        let Some(n) = name(song) else { return Ok(()) };
        self.coming.lock().unwrap().remove(&n);
        if self.here.contains(&n) {
            fs::remove_file(folder(&self.dir).join(&n))?;
            self.here.remove(&n);
        }
        Ok(())
    }
}
fn fetch(dir: &Path, song: &Path, name: &str, still: &dyn Fn() -> bool) -> Tried<()> {
    let id = video(song)?;
    let to = folder(dir);
    fs::create_dir_all(&to)?;
    let half = to.join(format!("{name}.part"));
    let done = tube::whole(dir, &id, &mut fs::File::create(&half)?, still).and_then(|()| Ok(fs::rename(&half, to.join(name))?));
    if done.is_err() {
        let _ = fs::remove_file(&half);
    }
    done
}
/// The same song may be there once more, as another video.
pub fn another(song: &Path) -> Option<String> {
    let (_, id) = web::of(song)?;
    online::other(&song.file_stem()?.to_string_lossy(), id).ok().flatten()
}
