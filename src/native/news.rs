//! What goes on around the window: it closes and the music does not, and a new version comes. Versions are fetched
//! and opened by themselves, but never in the middle of a song or of a click. With the switch off they come only
//! when somebody looks for them and says yes.
use super::*;
use crate::{
    pin,
    tray::Tray,
    update::{self, Release},
};
use windows::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::IsWindowEnabled};

const AGAIN: Duration = Duration::from_secs(6 * 3600);
/// So long nobody has touched the player before it changes to a new version.
const STILL: Duration = Duration::from_secs(5);

pub(super) struct News {
    pub fresh: Option<Release>,
    /// What the settings say about it.
    pub state: String,
    pub fetching: bool,
    ready: bool,
    asked: bool,
    /// Why it did not come.
    pub why: Option<String>,
    look_at: Instant,
    /// When somebody touched the player, and when it was busy.
    used: Instant,
    busy: Instant,
}
impl News {
    pub fn new() -> News {
        let now = Instant::now();
        News {
            fresh: None,
            state: format!("Version {}", env!("CARGO_PKG_VERSION")),
            fetching: false,
            ready: false,
            asked: false,
            why: None,
            look_at: now + Duration::from_secs(4),
            used: now,
            busy: now,
        }
    }
    pub fn touch(&mut self) {
        self.used = Instant::now();
    }
    /// When to change to the one that is ready, if nothing happens until then.
    fn opens(&self) -> Instant {
        self.used.max(self.busy) + STILL
    }
}

impl Player {
    // The window goes, and the music goes on.
    /// Close the window, or all of it.
    pub(super) fn shut(&mut self) {
        if !self.prefs.on("stays", true) {
            self.quit = true;
            return;
        }
        self.keep_place();
        self.hide();
        // The first time it says where it has gone.
        if let Some(t) = self.tray.as_ref().filter(|_| !self.prefs.on("told", false)) {
            t.explain();
            self.prefs.set("told", true);
        }
    }
    pub(super) fn hide(&mut self) {
        if self.tray.is_none() {
            self.tray = Tray::new(self.proxy.clone()).inspect_err(|e| eprintln!("No icon beside the clock {e}")).ok();
        }
        // It comes back when the program is opened again, so it may go even without an icon.
        self.close_all();
        self.window.set_visible(false);
        (self.sight, self.look_at) = (false, Instant::now());
    }
    pub(super) fn show(&mut self) {
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
        self.tray = None;
        (self.sight, self.look_at) = (true, Instant::now());
        self.news.touch();
        self.dirty = true;
    }
    /// What was chosen beside the clock.
    pub(super) fn beside_clock(&mut self, what: &str) {
        match what {
            "quit" => self.quit = true,
            "next" => self.next(1, false, None),
            "prev" => self.next(-1, false, None),
            "play" if !self.files.is_empty() => self.act(Spot::Play),
            _ => self.show(),
        }
    }
    /// Files that somebody opens with the player: the first one plays, also if it was in the queue before.
    pub(super) fn open_files(&mut self, files: Vec<PathBuf>) {
        let first = files.first().cloned();
        if files.iter().any(|f| f.is_dir() || !self.files[..self.queued].iter().any(|t| t.path == *f)) {
            self.add(files);
        }
        if let Some(i) = first.and_then(|f| self.files.iter().position(|t| t.path == f || t.path.starts_with(&f))) {
            if self.now != Some(i) || !self.playing {
                self.select(i, true, None);
            }
        }
    }

    // New versions.
    fn updates(&self) -> bool {
        self.prefs.on("updates", true)
    }
    fn busy(&self) -> bool {
        let asks = !unsafe { IsWindowEnabled(HWND(self.window.hwnd() as _)) }.as_bool();
        self.playing || !self.cards.is_empty() || self.typing || self.down.is_some() || asks || self.quest_open() || self.desk.as_ref().is_some_and(|d| d.view.held())
    }
    pub(super) fn welcome(&mut self) {
        let now = env!("CARGO_PKG_VERSION");
        let was = self.prefs.all["version"].as_str().unwrap_or(now) != now;
        if was {
            self.say(&format!("Updated to version {now}"));
        }
        if was || self.prefs.all["version"].is_null() {
            self.prefs.set("version", now);
        }
    }
    pub(super) fn news_due(&self) -> Option<Instant> {
        if !self.updates() {
            return None;
        }
        Some(if !self.news.ready {
            self.news.look_at
        } else if self.busy() {
            // Whatever ends that wakes the player.
            return None;
        } else {
            self.news.opens()
        })
    }
    pub(super) fn run_news(&mut self) {
        let now = Instant::now();
        if self.news.ready && self.busy() {
            self.news.busy = now;
        }
        if self.news_due().is_some_and(|t| t <= now) {
            if self.news.ready {
                self.change();
            } else {
                self.look_for_news();
            }
        }
    }
    fn look_for_news(&mut self) {
        self.news.look_at = Instant::now() + AGAIN;
        if self.news.fetching || self.news.ready {
            return;
        }
        let tell = self.proxy.clone();
        thread::spawn(move || tell.send_event(Action::News(update::look().map_err(|e| e.to_string()))));
    }
    /// The switch was used.
    pub(super) fn updates_changed(&mut self) {
        self.news.look_at = Instant::now();
    }
    pub(super) fn ask_for_news(&mut self) {
        if self.news.ready {
            self.change();
        } else if self.news.fetching {
        } else if self.news.fresh.is_some() && !self.updates() {
            self.announce();
        } else {
            self.news.asked = true;
            self.news.state = "Looking…".into();
            self.look_for_news();
        }
    }
    fn announce(&mut self) {
        self.news.why = None;
        self.close_all();
        self.open(What::News);
    }
    pub(super) fn news_came(&mut self, what: Result<Option<Release>, String>) {
        let asked = std::mem::take(&mut self.news.asked);
        self.fresh = true;
        if self.news.fetching || self.news.ready {
            return;
        }
        match what {
            Ok(Some(r)) => {
                self.news.state = format!("Version {} is here", r.version);
                // One that did not fit is not fetched again and again.
                let fits = self.prefs.all["refused"].as_str() != Some(&r.version);
                self.news.fresh = Some(r);
                if self.updates() && (fits || asked) {
                    self.get_news();
                } else if asked {
                    self.announce();
                }
            }
            Ok(None) if self.news.fresh.is_none() => self.news.state = "Up to date".into(),
            Err(_) if self.news.fresh.is_none() => self.news.state = "GitHub did not answer".into(),
            _ => (),
        }
    }
    pub(super) fn get_news(&mut self) {
        let Some(new) = self.news.fresh.clone().filter(|_| !self.news.fetching) else { return };
        (self.news.fetching, self.news.why) = (true, None);
        self.news.state = format!("Getting {}…", new.version);
        let tell = self.proxy.clone();
        thread::spawn(move || tell.send_event(Action::Fetched(update::fetch(&new, true).map_err(|e| e.to_string()))));
    }
    pub(super) fn news_fetched(&mut self, done: Result<(), String>) {
        self.news.fetching = false;
        self.fresh = true;
        let version = self.news.fresh.as_ref().map(|r| r.version.clone()).unwrap_or_default();
        if let Err(why) = done {
            eprintln!("Not updated {why}");
            if why == update::OTHER {
                self.prefs.set("refused", version);
            }
            self.news.state = "Not updated".into();
            self.news.why = Some(why);
            return;
        }
        // It is in place, and opens the next time in any case.
        self.news.ready = true;
        self.news.busy = Instant::now();
        self.news.state = format!("Open {version} now");
        if self.cards.last().is_some_and(Card::is_news) {
            self.change();
        } else if self.playing {
            self.say(&format!("Version {version} opens when the music pauses"));
        }
    }
    fn change(&mut self) {
        let w = &self.window;
        match update::restart(w.is_minimized(), !w.is_focused(), !w.is_visible()) {
            // Where the song is is written down at the end, and the next one waits for that.
            Ok(()) => self.quit = true,
            Err(e) => {
                eprintln!("The new version does not open {e}");
                self.news.ready = false;
                self.news.state = "Opens next time".into();
            }
        }
    }

    // The button in the taskbar.
    pub(super) fn pin(&mut self) {
        self.close_all();
        if let Err(e) = pin::enter() {
            eprintln!("Not in the start menu {e}");
        }
        self.try_pin(pin::TRIES);
    }
    pub(super) fn try_pin(&mut self, tries: u32) {
        self.window.set_focus();
        if !pin::ready() && tries > 0 {
            let again = self.proxy.clone();
            thread::spawn(move || {
                thread::sleep(pin::PAUSE);
                let _ = again.send_event(Action::Pin(tries - 1));
            });
        } else if let Err(e) = pin::ask(self.proxy.clone()) {
            eprintln!("Not pinned {e}");
            self.say("Windows does not allow it right now. Please try again");
        }
    }
}
