//! Songs of the web that somebody wants to hear without the internet. They lie in the folder of the player under
//! the number they have there. One after the other is fetched, in the background.
use crate::{online, sound::Tried, tube, web, Action};
use std::{
    collections::{HashMap, HashSet},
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

type Coming = Arc<Mutex<HashMap<String, f32>>>;

pub struct Keeper {
    dir: PathBuf,
    /// Those that are here, by the names of their files, and how much there is of those that are on their way.
    here: HashSet<String>,
    /// How much room they take, until that changes.
    size: std::cell::Cell<Option<u64>>,
    coming: Coming,
    ask: Sender<PathBuf>,
}
const PAUSE: std::time::Duration = std::time::Duration::from_secs(6);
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
        let (dir, coming) = (dir.to_owned(), Coming::default());
        let (d, c) = (dir.clone(), coming.clone());
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            for song in asked {
                let Some(n) = name(&song) else { continue };
                // Somebody may have thought better of it.
                let still = |part: f32| {
                    let there = c.lock().unwrap().get_mut(&n).map(|p| *p = part).is_some();
                    let _ = tell.send_event(Action::Keeping);
                    there
                };
                if !still(0.0) {
                    continue;
                }
                let done = fetch(&d, &song, &n, &still);
                let wanted = c.lock().unwrap().remove(&n).is_some();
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
                // A whole list at once is what YouTube refuses people for.
                std::thread::sleep(PAUSE);
            }
        });
        Keeper { dir, here, size: Default::default(), coming, ask }
    }
    pub fn has(&self, song: &Path) -> bool {
        name(song).is_some_and(|n| self.here.contains(&n))
    }
    /// How much of it is here, if it is on its way.
    pub fn comes(&self, song: &Path) -> Option<f32> {
        name(song).and_then(|n| self.coming.lock().unwrap().get(&n).copied())
    }
    pub fn keep(&self, song: &Path) {
        if let Some(n) = name(song).filter(|n| !self.here.contains(n)) {
            if self.coming.lock().unwrap().insert(n, 0.0).is_none() {
                let _ = self.ask.send(song.into());
            }
        }
    }
    pub fn busy(&self) -> bool {
        !self.coming.lock().unwrap().is_empty()
    }
    /// In bytes, all of them together.
    pub fn size(&self) -> u64 {
        let all = self.size.get().unwrap_or_else(|| self.here.iter().filter_map(|n| fs::metadata(folder(&self.dir).join(n)).ok()).map(|m| m.len()).sum());
        self.size.set(Some(all));
        all
    }
    /// It is here now.
    pub fn came(&mut self, song: &Path) {
        self.size.set(None);
        self.here.extend(name(song));
    }
    pub fn forget(&mut self, song: &Path) -> std::io::Result<()> {
        let Some(n) = name(song) else { return Ok(()) };
        self.coming.lock().unwrap().remove(&n);
        if self.here.contains(&n) {
            fs::remove_file(folder(&self.dir).join(&n))?;
            self.here.remove(&n);
            self.size.set(None);
        }
        Ok(())
    }
}
fn fetch(dir: &Path, song: &Path, name: &str, still: &dyn Fn(f32) -> bool) -> Tried<()> {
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

#[cfg(test)]
mod tests {
    use super::*;
    /// `RUSTY_TOOLS` is a folder with `tools`.
    #[test]
    #[ignore = "asks YouTube"]
    fn songs_are_kept() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let dir = PathBuf::from(std::env::var("RUSTY_TOOLS").unwrap());
        for (service, id, name) in
            [(web::YOUTUBE, "YQHsXMglC9A", "Adele - Hello"), (web::YOUTUBE, "JGwWNGJdvx8", "Ed Sheeran - Shape of You"), (web::SPOTIFY, "7qiZfU4dY1lWllzX7mPBI3", "Ed Sheeran - Perfect")]
        {
            let song = web::path(service, id, name);
            let (t, n) = (std::time::Instant::now(), self::name(&song).unwrap());
            println!("{name} {:?} {:.1} s", fetch(&dir, &song, &n, &|_| true).map(|()| file(&dir, &song).unwrap().metadata().unwrap().len()).map_err(|e| e.to_string()), t.elapsed().as_secs_f32());
        }
    }
}
