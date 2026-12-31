//! What the player does when somebody speaks to it.
use super::*;
use crate::call::{Ask, Call, Ready, Say, State, Told, TIMES};

#[derive(Default)]
pub(super) struct Calls {
    own: Option<Call>,
    state: Option<State>,
    /// Which words are known in the voice of the user, the one that is shown now, and whether something is heard.
    pub(super) known: Vec<bool>,
    pub(super) lesson: Option<Lesson>,
    pub(super) hears: bool,
    pub(super) muted: bool,
    /// Whether songs can be asked for by name already, and the one that is looked for.
    names: Option<Ready>,
    wanted: Option<String>,
    /// How often it asked in a row.
    asked: u8,
    /// "Play" was said, so the song that waits goes on if no name comes.
    goes_on: bool,
    /// When it stopped because somebody said so.
    stopped: Option<Instant>,
}
pub(super) struct Lesson {
    pub(super) word: usize,
    pub(super) shown: usize,
    pub(super) hint: String,
}
impl Calls {
    pub(super) fn listens(&self) -> bool {
        matches!(self.state, Some(State::Listens(_)))
    }
    pub(super) fn knows(&self) -> usize {
        self.known.iter().filter(|k| **k).count()
    }
    pub(super) fn ask(&self, what: Ask) {
        if let Some(c) = &self.own {
            c.ask(what);
        }
    }
}
/// One step louder or quieter; less than that is hardly heard in a room.
const STEP: f32 = 0.15;

impl Player {
    pub(super) fn calls_changed(&mut self) {
        self.calls = Calls::default();
        self.sound.low(false);
        if self.prefs.on("call", false) {
            let proxy = self.proxy.clone();
            self.calls.own = Some(Call::new(self.dir.join("tools").join("call"), self.sound.tap(), move |t| drop(proxy.send_event(Action::Call(t)))));
            self.calls_learn();
            self.calls_names();
        }
        self.fresh = true;
    }
    /// Whether it gets to know the voice better with every command.
    pub(super) fn calls_learn(&self) {
        self.calls.ask(Ask::Learn(self.prefs.on("learns", true)));
    }
    /// Whether songs are played by their names, which needs a model of its own.
    pub(super) fn calls_names(&mut self) {
        (self.calls.names, self.calls.wanted) = (None, None);
        self.calls.ask(Ask::Names(self.prefs.on("named", false)));
    }
    pub(super) fn names_state(&self) -> String {
        match &self.calls.names {
            None => "Getting ready…".into(),
            Some(Ready::Fetching(n)) => format!("Fetching, {n} %"),
            Some(Ready::Yes) => "Ready".into(),
            Some(Ready::Fails(why)) => why.clone(),
        }
    }
    /// Somebody said the name of a song, or of who sings. The own ones come first.
    fn play_named(&mut self, name: String) {
        // "Fairuz radio" says it clearly.
        let clear = ["radio", "راديو"].into_iter().find_map(|w| name.strip_suffix(w).or(name.strip_prefix(w))).map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        let name = clear.unwrap_or(name);
        // "Like Adele" is a wish for her songs.
        let who = crate::music::whose(&name);
        if who != name {
            if let Some(t) = self.files.iter().find(|t| crate::music::sings(&t.artist, who)) {
                let artist = t.artist.split([',', '&']).next().unwrap_or(who).trim().to_owned();
                (self.calls.wanted, self.calls.asked) = (None, 0);
                return self.tune_in(crate::music::Seed::Artist(artist));
            }
        }
        let own = crate::alike::best(&name, self.files.iter().map(|t| (&t.title[..], &t.artist[..])), |n| {
            // Another one each time.
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis() as usize) % n
        });
        if let Some(i) = own {
            (self.calls.wanted, self.calls.asked) = (None, 0);
            // Who asks for an artist wants more than one song.
            let artist = self.files[i].artist.split([',', '&']).next().unwrap_or_default().trim().to_owned();
            if crate::music::sings(&artist, &name) {
                return self.tune_in(crate::music::Seed::Artist(artist));
            }
            self.select(i, true, None);
            return self.answer(&format!("Playing {}", self.files[i].name()));
        }
        self.answer(&format!("Looking for “{name}”…"));
        crate::look_for_heard(self.proxy.clone(), name.clone());
        self.calls.wanted = Some(name);
    }
    /// Asks for a name, and listens for it without being called.
    fn which(&mut self, what: &str) {
        // Perhaps it is only somebody else who speaks.
        self.calls.asked += 1;
        self.answer(what);
        if self.calls.asked <= 2 {
            self.sound.silent();
            self.calls.ask(Ask::Which);
        }
    }
    pub(super) fn song_came(&mut self, name: &str, song: Option<crate::music::Known>) {
        // Something else may have been said since then.
        if self.calls.wanted.as_deref() != Some(name) {
            return;
        }
        self.calls.wanted = None;
        match song {
            Some(k) if crate::music::sings(&k.artist, crate::music::whose(name)) => {
                self.calls.asked = 0;
                let artist = k.artist.split([',', '&']).next().unwrap_or(name).trim().to_owned();
                self.tune_in(crate::music::Seed::Artist(artist));
            }
            Some(k) => {
                let name = if k.artist.is_empty() { k.title.clone() } else { format!("{} - {}", k.artist, k.title) };
                self.calls.asked = 0;
                self.play_known(k);
                self.answer(&format!("Playing {name}"));
            }
            None => self.which(&format!("Nothing was found for “{name}”. Which song?")),
        }
        self.dirty = true;
    }
    /// For the settings: which microphone it is, or why there is none.
    pub(super) fn calls_state(&self) -> String {
        match &self.calls.state {
            None => "Getting ready…".into(),
            Some(State::Fetching) => "Fetching 9 MB…".into(),
            Some(State::Listens(_)) if self.calls.muted => "Microphone is muted".into(),
            Some(State::Listens(name)) => name.clone(),
            Some(State::Fails(why)) => why.clone(),
        }
    }
    /// Where it can be seen just now: in the window, and beside the record on the desktop.
    pub(super) fn answer(&mut self, what: &str) {
        self.say(what);
        if let Some(d) = self.desk.as_mut().filter(|d| d.view.seen()) {
            d.view.answer(what);
        }
    }
    pub(super) fn spoken_to(&mut self, t: Told) {
        if self.calls.own.is_none() {
            return;
        }
        match t {
            Told::Muted(on) => (self.calls.muted, self.calls.hears, self.fresh, self.dirty) = (on, false, true, true),
            Told::State(s) => {
                self.calls.muted = false;
                self.calls.state = Some(s);
                self.fresh = true;
                self.dirty = true;
            }
            Told::Name => {
                // A song may be wanted.
                tube::warm(&self.dir, 30);
                self.sound.low(true);
                self.answer("I'm listening…");
            }
            Told::Nothing => {
                self.sound.low(false);
                if std::mem::take(&mut self.calls.goes_on) && !self.playing {
                    self.do_said(Say::Play);
                }
            }
            Told::Known(all) => {
                self.calls.known = all;
                (self.fresh, self.dirty) = (true, true);
            }
            Told::Hears(on) => (self.calls.hears, self.fresh, self.dirty) = (on, true, true),
            Told::Other => {
                if let Some(l) = &mut self.calls.lesson {
                    l.hint = "That sounded different. Once more?".into();
                    (self.fresh, self.dirty) = (true, true);
                }
            }
            Told::Shown(word, n) => self.was_shown(word, n),
            Told::Names(r) => (self.calls.names, self.fresh, self.dirty) = (Some(r), true, true),
            Told::Which => {
                self.sound.silent();
                self.calls.goes_on = !self.playing;
                self.answer("Which song?");
            }
            Told::Song(name) => {
                self.calls.goes_on = false;
                self.sound.low(false);
                self.play_named(name);
                self.dirty = true;
            }
            Told::Do(_) | Told::Rather(_) => {
                let (what, instead) = match t {
                    Told::Rather(s) => (s, true),
                    Told::Do(s) => (s, false),
                    _ => return,
                };
                self.sound.low(false);
                // It goes on, if that has stopped it.
                if self.calls.stopped.take().is_some_and(|t| instead && t.elapsed() < Duration::from_secs(12)) {
                    self.play(true);
                }
                (self.calls.wanted, self.calls.goes_on) = (None, false);
                if what != Say::Play {
                    self.calls.asked = 0;
                }
                self.do_said(what);
            }
        }
    }
    /// A word was said once more. When it is known, the next one comes.
    fn was_shown(&mut self, word: usize, n: usize) {
        (self.fresh, self.dirty) = (true, true);
        let Some(l) = self.calls.lesson.as_mut().filter(|l| l.word == word) else { return };
        (l.shown, l.hint) = (n, if n + 1 == TIMES { "One last time".into() } else { "Good. Again".into() });
        if n < TIMES {
            return;
        }
        if let Some(k) = self.calls.known.get_mut(word) {
            *k = true;
        }
        match self.calls.known.iter().position(|k| !k) {
            Some(next) => self.lesson(Some(next)),
            None => {
                self.lesson(None);
                self.say("Rusty knows your voice now");
            }
        }
    }
    fn do_said(&mut self, what: Say) {
        let level = |v: f32| format!("Volume {} %", (v.clamp(0.0, 1.0) * 100.0).round());
        match what {
            Say::Next if self.now.is_some() => {
                self.act(Spot::Next);
                self.answer("Next song");
            }
            Say::Back => {
                self.act(Spot::Prev);
                self.answer("The song before");
            }
            Say::Play if self.playing && self.now.is_some() && self.calls.names == Some(Ready::Yes) => self.which("Which song?"),
            Say::Play | Say::On if self.playing && self.now.is_some() => self.answer("It plays already"),
            Say::Play | Say::On | Say::Next => {
                // With nothing in the queue it would ask for files, and nobody may be there.
                if self.now.is_some() || !self.around().is_empty() {
                    self.act(Spot::Play);
                    self.answer("Play");
                } else {
                    self.answer("There are no songs yet");
                }
            }
            Say::Pause => {
                self.calls.stopped = self.playing.then(Instant::now);
                self.play(false);
                self.answer("Paused");
            }
            Say::Louder | Say::Quieter | Say::Level(_) => {
                let to = match what {
                    Say::Louder => self.volume + STEP,
                    Say::Quieter => (self.volume - STEP).max(0.0),
                    Say::Level(n) => n as f32 / 100.0,
                    _ => self.volume,
                };
                self.set_volume(to);
                self.prefs.set("volume", self.volume);
                self.answer(&level(self.volume));
            }
            Say::Mute => {
                self.act(Spot::Mute);
                self.answer(if self.muted { "Muted" } else { "Not muted any more" });
            }
            Say::Shuffle => {
                self.act(Spot::Shuffle);
                self.answer(if self.shuffled { "Shuffle on" } else { "Shuffle off" });
            }
            Say::Repeat => {
                self.repeat = 2;
                self.answer("Repeat track");
            }
            Say::Again => {
                self.seek(0.0);
                self.play(true);
                self.answer("From the beginning");
            }
            Say::Love => {
                if let Some(i) = self.now {
                    if !self.loves(i) {
                        self.love(i);
                    }
                    self.answer("In your favourites");
                }
            }
            Say::What => {
                let what = self.track().map_or("Nothing plays".into(), |t| if t.artist.is_empty() { t.title.clone() } else { format!("{} · {}", t.title, t.artist) });
                self.answer(&what);
            }
            Say::Words(on) => {
                self.singing = on;
                self.prefs.set("lyrics", on);
                self.answer(match (on, &self.sheet) {
                    (false, _) => "Lyrics are off",
                    (true, Sheet::None) => "Looking for the lyrics…",
                    (true, _) => "Lyrics are on",
                });
            }
            Say::Like => match self.now {
                Some(i) => self.radio_from(i),
                None => self.answer("Nothing plays"),
            },
            Say::Sleep(n) => {
                let when = self.sleep_in(n.into());
                self.answer(&if n == 0 { "It stops after this song".into() } else { format!("It stops in {when}") });
            }
            Say::Never => self.answer("Never mind"),
        }
        self.dirty = true;
    }
}
