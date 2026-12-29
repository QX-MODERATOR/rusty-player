//! What the player does when somebody speaks to it.
use super::*;
use crate::call::{Call, Say, State, Told};

#[derive(Default)]
pub(super) struct Calls {
    own: Option<Call>,
    state: Option<State>,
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
        }
        self.fresh = true;
    }
    /// For the settings: which microphone it is, or why there is none.
    pub(super) fn calls_state(&self) -> String {
        match &self.calls.state {
            None => "Getting ready…".into(),
            Some(State::Fetching) => "Fetching 9 MB…".into(),
            Some(State::Listens(name)) => name.clone(),
            Some(State::Fails(why)) => why.clone(),
        }
    }
    /// Where it can be seen just now: in the window, and beside the record on the desktop.
    fn answer(&mut self, what: &str) {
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
            Told::State(s) => {
                self.calls.state = Some(s);
                self.fresh = true;
                self.dirty = true;
            }
            Told::Name => {
                self.sound.low(true);
                self.answer("I'm listening…");
            }
            Told::Nothing => self.sound.low(false),
            Told::Do(what) => {
                self.sound.low(false);
                self.do_said(what);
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
            Say::Play if self.playing && self.now.is_some() => self.answer("It plays already"),
            Say::Play | Say::Next => {
                // With nothing in the queue it would ask for files, and nobody may be there.
                if self.now.is_some() || !self.around().is_empty() {
                    self.act(Spot::Play);
                    self.answer("Play");
                } else {
                    self.answer("There are no songs yet");
                }
            }
            Say::Pause => {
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
            Say::Never => self.answer("Never mind"),
        }
        self.dirty = true;
    }
}
