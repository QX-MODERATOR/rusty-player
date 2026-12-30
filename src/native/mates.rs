//! Listening together: players on different PCs play the same at the same time. Whoever chose the last song leads, and
//! their list goes on; everybody can pause, turn to another part, skip, or choose something else. Each PC gets the
//! songs by itself, so only their names and numbers are sent.
use super::*;
use crate::{
    alike::alike,
    lists::Shelf,
    room::{self, News, Room},
};

/// How often it says that it is still there and where the song is.
const BEAT: Duration = Duration::from_secs(4);
/// Who says nothing for so long has gone.
const GONE: Duration = Duration::from_secs(15);
/// When the song is so far from where it should be, in seconds, it is turned there.
const OFF: f64 = 0.2;
/// It looks after that so often, and waits so long after it was turned.
const LOOKS: Duration = Duration::from_millis(500);
const SETTLES: Duration = Duration::from_secs(4);
const FRIENDS: usize = 8;
/// So many songs that were heard together are remembered.
const KEPT: usize = 200;

/// A song as the others are told of it.
#[derive(Clone, Default, Debug, PartialEq)]
struct Song {
    /// Its number at YouTube, or nothing.
    id: String,
    name: String,
}
/// What is played, as the last one who changed something said it.
#[derive(Clone, Debug)]
struct Now {
    on: bool,
    at: f64,
    speed: f64,
    /// When it was there, by the clock here.
    when: Instant,
}
impl Now {
    fn place(&self) -> f64 {
        self.at + if self.on { self.when.elapsed().as_secs_f64() * self.speed } else { 0.0 }
    }
}
struct Friend {
    seen: Instant,
    /// How long a note takes there and back, and how far their clock is before the one here, in milliseconds.
    clock: Option<(f64, f64)>,
}
struct Here {
    room: Room,
    code: String,
    open: bool,
    friends: HashMap<String, Friend>,
    /// Counts the changes that anybody made. The highest one counts.
    turn: u64,
    /// Who chose the song.
    leader: String,
    now: Option<Now>,
    /// The song of the others, and what plays here for it.
    mine: Option<(Song, PathBuf)>,
    /// What comes after it there.
    next: Option<PathBuf>,
    /// Something was done here that the others have to know, and whether that is another song.
    tell: bool,
    chosen: bool,
    said: Instant,
    pinged: Instant,
    looked: Instant,
    turned: Option<Instant>,
    /// It takes so long until a song goes on after it was turned.
    lead: f64,
    /// Since when a song is over whose next one only the leader knows.
    waits: Option<Instant>,
    /// Where it was played from before.
    from: Shelf,
}
#[derive(Default)]
pub(super) struct Mates {
    here: Option<Here>,
    /// The way there is being made.
    enters: bool,
    /// What happens now is what others did.
    quiet: bool,
    /// Numbers of songs that are files here, as far as they are known, and those that were looked for.
    ids: HashMap<String, String>,
    asks: std::collections::HashSet<String>,
}
/// By the clock that is told to the others.
fn millis(t: Instant) -> f64 {
    crate::far::clock(t)
}
/// The better one of two measurements; but an old one is worth less every time.
fn better(old: Option<(f64, f64)>, new: (f64, f64)) -> (f64, f64) {
    old.map(|o| (o.0 * 1.15 + 1.0, o.1)).filter(|o| o.0 < new.0).unwrap_or(new)
}
/// The code comes early, as the search does not take in very long texts, and nothing may stick to it.
fn invitation(code: &str) -> String {
    format!("Listen with me in Rusty Music: {code} (copy all of this, and paste it into the search there) https://github.com/QX-MODERATOR/rusty-player")
}
fn clip(s: &str, many: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(many).collect()
}

impl Player {
    fn follows(&self) -> bool {
        self.mates.here.as_ref().is_some_and(|h| h.leader != h.room.me() && h.friends.contains_key(&h.leader))
    }
    /// Somebody else is there.
    fn with_others(&self) -> bool {
        self.mates.here.as_ref().is_some_and(|h| !h.friends.is_empty())
    }
    pub(super) fn mates_state(&self) -> String {
        match &self.mates.here {
            None => String::new(),
            Some(h) if h.friends.is_empty() => "Waiting".into(),
            Some(h) => format!("{} listen", h.friends.len() + 1),
        }
    }
    /// Goes into the room with this code, or into a new one.
    pub(super) fn enter_room(&mut self, code: Option<String>) {
        if self.mates.here.as_ref().is_some_and(|h| Some(&h.code) == code.as_ref()) {
            return self.open(What::Mates);
        }
        self.leave_room();
        self.mates.enters = true;
        let (proxy, new) = (self.proxy.clone(), code.is_none());
        let code = code.unwrap_or_else(room::code);
        thread::spawn(move || {
            let tell = std::sync::Mutex::new(proxy.clone());
            let room = Room::enter(&code, move |n| drop(tell.lock().map(|t| t.send_event(Action::Room(n)))));
            let _ = proxy.send_event(Action::Entered(room.map(Box::new), code, new));
        });
    }
    pub(super) fn entered(&mut self, room: Option<Box<Room>>, code: String, new: bool) {
        // It may have been left again by now.
        if !std::mem::take(&mut self.mates.enters) {
            return;
        }
        let Some(room) = room else { return self.say("Listening together does not work here") };
        let now = Instant::now();
        let long_ago = now.checked_sub(BEAT * 2).unwrap_or(now);
        let leader = if new { room.me().to_owned() } else { String::new() };
        self.mates.here = Some(Here {
            room: *room,
            code,
            open: false,
            friends: HashMap::new(),
            turn: 0,
            leader,
            now: None,
            mine: None,
            next: None,
            tell: false,
            chosen: false,
            said: long_ago,
            pinged: long_ago,
            looked: now,
            turned: None,
            lead: 0.0,
            waits: None,
            from: self.from,
        });
        self.fresh = true;
        self.open(What::Mates);
    }
    pub(super) fn leave_room(&mut self) {
        self.mates.enters = false;
        if let Some(h) = self.mates.here.take() {
            if self.from == Shelf::Mates {
                self.comes_from(h.from);
            }
            self.fresh = true;
        }
    }
    pub(super) fn invite(&mut self) {
        let Some(h) = &self.mates.here else { return };
        let text = invitation(&h.code);
        let done = crate::song::copy_text(self.window.hwnd(), &text).is_ok();
        self.say(if done { "Invitation copied, send it to a friend" } else { "The clipboard is busy" });
    }

    // What is done here.
    /// Another song, or it is paused, goes on, or is turned.
    pub(super) fn shared(&mut self, chosen: bool) {
        if self.mates.quiet {
            return;
        }
        if let Some(h) = &mut self.mates.here {
            h.tell = true;
            h.chosen |= chosen;
            h.turned = None;
        }
    }
    /// The song that was chosen begins now, or the one of the others can be turned to where they are.
    pub(super) fn mates_ready(&mut self) {
        let follows = self.follows();
        if let Some(h) = &mut self.mates.here {
            if follows {
                h.looked = h.looked.checked_sub(LOOKS).unwrap_or(h.looked);
            } else {
                h.tell = true;
            }
        }
    }
    /// Says whether only the leader can do this; then they were asked.
    pub(super) fn left_to_others(&mut self, by: i64, ended: bool) -> bool {
        if self.mates.quiet || !self.follows() {
            return false;
        }
        if let Some(h) = &mut self.mates.here {
            if ended {
                h.waits.get_or_insert_with(Instant::now);
            } else {
                h.room.say(json!({"k": "skip", "to": h.leader, "by": by.signum()}));
            }
        }
        true
    }
    /// What comes next, if others decide that.
    pub(super) fn their_next(&self) -> Option<Vec<PathBuf>> {
        self.follows().then(|| self.mates.here.iter().filter_map(|h| h.next.clone()).collect())
    }
    /// A song that does not play here is no reason to take it from the others.
    pub(super) fn fails_alone(&self) -> bool {
        self.follows()
    }
    /// The number of a song at YouTube. Nothing, as long as it is only looked for.
    fn number_of(&mut self, path: &Path, name: &str) -> String {
        if let Some((web::YOUTUBE, id)) = web::of(path) {
            return id.to_owned();
        }
        if let Some(id) = self.mates.ids.get(name) {
            return id.clone();
        }
        // Only when somebody else is there, and once.
        if self.with_others() && !self.mates.asks.contains(name) {
            self.mates.asks.insert(name.to_owned());
            let (proxy, name) = (self.proxy.clone(), name.to_owned());
            thread::spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let id = tube::same(&name).map_err(|e| eprintln!("The others cannot get this song {e}")).ok();
                let _ = proxy.send_event(Action::Same(name, id));
            });
        }
        String::new()
    }
    /// The song that is on, as the others can find it.
    fn song_for_all(&mut self) -> Option<Song> {
        let t = self.track()?;
        let (name, path) = (clip(&t.name(), 200), t.path.clone());
        if let Some((s, _)) = self.mates.here.as_ref().and_then(|h| h.mine.as_ref()).filter(|m| m.1 == path) {
            return Some(s.clone());
        }
        let id = self.number_of(&path, &name);
        Some(Song { id, name })
    }
    pub(super) fn same_found(&mut self, name: String, id: Option<String>) {
        let Some(id) = id else { return };
        if self.mates.ids.len() > 500 {
            self.mates.ids.clear();
        }
        self.mates.ids.insert(name, id);
        if let Some(h) = self.mates.here.as_mut().filter(|h| h.leader == h.room.me()) {
            h.said = h.said.checked_sub(BEAT).unwrap_or(h.said);
        }
    }
    fn tell_state(&mut self) {
        let song = self.song_for_all();
        let next = if self.follows() { None } else { self.comes_then() };
        let (at, now, on, speed) = (self.sound.at().0, Instant::now(), self.playing && self.ready, self.speed);
        let Some(h) = &mut self.mates.here else { return };
        h.said = now;
        let mut all = json!({"k": "here", "v": h.turn, "by": h.leader});
        // Only whoever leads or did something knows how it is.
        if h.leader == h.room.me() || std::mem::take(&mut h.tell) {
            if let Some(s) = &song {
                all["song"] = json!({"id": s.id, "name": s.name});
                all["now"] = json!({"on": on, "at": at, "speed": speed, "when": millis(now)});
                all["next"] = json!(next);
                h.now = Some(Now { on, at, speed, when: now });
            }
        }
        h.tell = false;
        h.room.say(all);
    }
    /// What comes after this song here, so that the others can get it ready.
    fn comes_then(&mut self) -> Option<String> {
        let next = self.up_next.first().or(self.drawn.as_ref().filter(|_| self.shuffled)).cloned().or_else(|| {
            let all = self.around();
            let to = self.onwards(&all, 1);
            all.get(usize::try_from(to).ok()?).map(|i| self.files[*i].path.clone())
        })?;
        let name = clip(&self.files.iter().find(|t| t.path == next)?.name(), 200);
        Some(self.number_of(&next, &name)).filter(|i| !i.is_empty())
    }

    // What others do.
    pub(super) fn room_news(&mut self, n: News) {
        match n {
            News::Open(is) => {
                if let Some(h) = &mut self.mates.here {
                    h.open = is;
                    // Who is there is known at once.
                    h.said = h.said.checked_sub(BEAT).unwrap_or(h.said);
                    h.pinged = h.pinged.checked_sub(BEAT).unwrap_or(h.pinged);
                    self.fresh = true;
                }
            }
            News::Said(who, v, came) => self.friend_says(&who, &v, came),
        }
    }
    fn friend_says(&mut self, who: &str, v: &Value, came: Instant) {
        let Some(h) = &mut self.mates.here else { return };
        let me = h.room.me().to_owned();
        let what = v["k"].as_str().unwrap_or_default();
        if what == "bye" {
            if h.friends.remove(who).is_some() {
                self.friend_left(who);
            }
            return;
        }
        if !h.friends.contains_key(who) {
            if h.friends.len() >= FRIENDS {
                return;
            }
            h.friends.insert(who.to_owned(), Friend { seen: came, clock: None });
            // They want to know what plays, and what time it is.
            h.said = h.said.checked_sub(BEAT).unwrap_or(h.said);
            h.pinged = h.pinged.checked_sub(BEAT).unwrap_or(h.pinged);
            self.fresh = true;
            self.say("A friend listens with you");
        }
        let Some(h) = &mut self.mates.here else { return };
        let Some(f) = h.friends.get_mut(who) else { return };
        f.seen = came;
        match what {
            "ping" => {
                let t = v["t"].as_f64().unwrap_or_default();
                h.room.say(json!({"k": "pong", "to": who, "t": t, "came": millis(came), "went": millis(Instant::now())}));
            }
            "pong" if v["to"] == *me => {
                let [t, there, went] = ["t", "came", "went"].map(|k| v[k].as_f64().unwrap_or(f64::NAN));
                let back = millis(came);
                let (trip, ahead) = ((back - t) - (went - there), ((there - t) + (went - back)) / 2.0);
                if trip.is_finite() && ahead.is_finite() && (0.0..10_000.0).contains(&trip) {
                    f.clock = Some(better(f.clock, (trip, ahead)));
                }
            }
            "skip" if v["to"] == *me => {
                let by = v["by"].as_i64().unwrap_or(1).signum();
                if by != 0 {
                    self.next(by, false, None);
                    self.say(if by > 0 { "Your friend went to the next song" } else { "Your friend went back" });
                }
            }
            "here" => self.friend_plays(who, v, came),
            _ => (),
        }
    }
    fn friend_plays(&mut self, who: &str, v: &Value, came: Instant) {
        let Some(h) = &mut self.mates.here else { return };
        let (turn, leader) = (v["v"].as_u64().unwrap_or(0), v["by"].as_str().unwrap_or_default());
        let (Some(name), Some(at), Some(when)) = (v["song"]["name"].as_str(), v["now"]["at"].as_f64(), v["now"]["when"].as_f64()) else { return };
        // The newest counts. If two did something at the same time, everybody has to decide for the same one.
        let mine = h.leader == h.room.me();
        let newer = turn > h.turn || turn == h.turn && (leader == h.leader && who == leader || h.leader.is_empty() || leader < &h.leader[..]);
        if !newer || turn > h.turn + 1_000_000 || !at.is_finite() || !when.is_finite() || leader.len() != 16 {
            return;
        }
        // Nothing was played there yet.
        if turn == 0 && mine && self.now.is_some() {
            return;
        }
        let id = v["song"]["id"].as_str().filter(|i| web::of(&web::path(web::YOUTUBE, i, "x")).is_some()).unwrap_or_default();
        let song = Song { id: id.into(), name: clip(name, 200) };
        // Until their clock is known, it is taken to come from about here.
        let ago = h.friends.get(who).and_then(|f| f.clock).map_or(100.0, |(_, ahead)| millis(came) - (when - ahead)).clamp(0.0, 10_000.0);
        let on = v["now"]["on"].as_bool().unwrap_or(false);
        let speed = SPEEDS.iter().copied().find(|s| Some(*s) == v["now"]["speed"].as_f64()).unwrap_or(1.0);
        let when = came.checked_sub(Duration::from_secs_f64(ago / 1000.0)).unwrap_or(came);
        let other = turn > h.turn;
        (h.turn, h.leader, h.waits) = (turn, leader.to_owned(), None);
        h.now = Some(Now { on, at: at.clamp(0.0, 1e6), speed, when });
        if other {
            // It was turned by somebody, not by the time.
            h.turned = None;
        }
        self.mates.quiet = true;
        self.play_theirs(song);
        let next = v["next"].as_str().map(|id| web::path(web::YOUTUBE, id, "next")).filter(|p| web::of(p).is_some());
        if let Some(h) = self.mates.here.as_mut().filter(|h| h.next != next) {
            h.next = next;
            if self.ready {
                self.prepare();
            }
        }
        self.keep_up();
        self.mates.quiet = false;
    }
    /// Their song: a file here that is the same, or from where they have it.
    fn play_theirs(&mut self, song: Song) {
        let Some(h) = &self.mates.here else { return };
        if let Some((s, p)) = &h.mine {
            let same = if s.id.is_empty() || song.id.is_empty() { s.name == song.name } else { s.id == song.id };
            if same && self.track().is_some_and(|t| t.path == *p) {
                return;
            }
        }
        let of = |t: &Track| web::of(&t.path).filter(|w| w.0 == web::YOUTUBE).map(|w| w.1.to_owned());
        // It plays already, out of a list of this PC that shall go on.
        if let Some(path) = self.track().filter(|t| t.name() == song.name || !song.id.is_empty() && of(t).as_ref() == Some(&song.id)).map(|t| t.path.clone()) {
            if let Some(h) = &mut self.mates.here {
                h.mine = Some((song, path));
            }
            return;
        }
        let here = self.files.iter().find(|t| !song.id.is_empty() && of(t).as_ref() == Some(&song.id)).or_else(|| self.files.iter().find(|t| alike(&t.name(), &song.name) > 0.95));
        let path = match here {
            Some(t) => t.path.clone(),
            None if !song.id.is_empty() => web::path(web::YOUTUBE, &song.id, &song.name),
            // It is a file there, and they still look for it. The song before is over in any case.
            None => {
                if self.mates.here.as_mut().and_then(|h| h.mine.take()).is_some() {
                    self.play(false);
                    self.say(&format!("Looking for {}…", song.name));
                }
                return;
            }
        };
        self.lists.take(Shelf::Mates, &path);
        self.lists.put(Shelf::Mates, &path);
        let old = self.lists.songs(Shelf::Mates).filter(|s| s.len() > KEPT).and_then(|s| s.first().cloned());
        if let Some(p) = old {
            self.lists.take(Shelf::Mates, &p);
        }
        self.keep_lists();
        self.comes_from(Shelf::Mates);
        self.lies.take();
        if let Some(h) = &mut self.mates.here {
            (h.mine, h.turned) = (Some((song, path.clone())), None);
        }
        if let Some(i) = self.files.iter().position(|t| t.path == path) {
            if self.now != Some(i) {
                self.select(i, false, None);
            }
        }
    }
    /// Plays what the others play, where they are in it.
    fn keep_up(&mut self) {
        let (at, long) = self.sound.at();
        let (ready, playing) = (self.ready, self.playing);
        let Some(h) = &mut self.mates.here else { return };
        let Some(n) = h.now.clone() else { return };
        // This is not their song.
        if !h.mine.as_ref().is_some_and(|m| self.now.and_then(|i| self.files.get(i)).is_some_and(|t| t.path == m.1)) {
            return;
        }
        h.looked = Instant::now();
        let over = long > 0.0 && n.place() >= long - 0.1;
        if self.speed != n.speed {
            self.speed = n.speed;
            self.sound.speed(n.speed);
        }
        if ready && !over {
            let to = n.place();
            let off = at - to;
            let settled = h.turned.is_none_or(|t| t.elapsed() > SETTLES);
            if off.abs() > OFF && settled {
                // What it was too late by the last time, it is early now.
                if h.turned.is_some() && n.on && off.abs() < 3.0 {
                    h.lead = (h.lead - off).clamp(0.0, 3.0);
                }
                h.turned = Some(Instant::now());
                let lead = if n.on { h.lead } else { 0.0 };
                self.seek((to + lead).max(0.0));
            }
        }
        // Before it is ready it stands still, and the needle does as well.
        if ready && playing != n.on && !(over && playing) {
            self.play(n.on);
        }
    }

    // Again and again.
    pub(super) fn mates_due(&self) -> Option<Instant> {
        let h = self.mates.here.as_ref()?;
        Some(if h.tell { Instant::now() } else { (h.said + BEAT).min(h.looked + LOOKS) })
    }
    pub(super) fn run_mates(&mut self) {
        // For a test, which compares two players.
        if cfg!(debug_assertions) && self.mates.here.is_some() && std::env::var_os("RUSTY_MATES").is_some() {
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
            let h = self.mates.here.as_ref().map(|h| (h.code.clone(), h.friends.len(), h.leader == h.room.me(), h.lead, h.turn));
            eprintln!("MATES|{at}|{:.3}|{}|{}|{}|{h:?}", self.sound.at().0, self.playing, self.ready, self.track().map_or(String::new(), Track::name));
        }
        let Some(h) = &mut self.mates.here else { return };
        if h.tell {
            h.turn += 1;
            if std::mem::take(&mut h.chosen) || h.leader.is_empty() {
                h.leader = h.room.me().to_owned();
                h.mine = None;
            }
            return self.tell_state();
        }
        let gone: Vec<String> = h.friends.iter().filter(|f| f.1.seen.elapsed() > GONE).map(|f| f.0.clone()).collect();
        for who in gone {
            if let Some(h) = &mut self.mates.here {
                h.friends.remove(&who);
            }
            self.friend_left(&who);
        }
        let Some(h) = &mut self.mates.here else { return };
        if h.said.elapsed() >= BEAT {
            // Often until it is known well, and then now and then: clocks do not go equally fast.
            let known = h.friends.values().all(|f| f.clock.is_some());
            if h.pinged.elapsed() >= if known { BEAT * 4 } else { BEAT } {
                h.pinged = Instant::now();
                h.room.say(json!({"k": "ping", "t": millis(Instant::now())}));
            }
            self.tell_state();
        }
        let Some(h) = &mut self.mates.here else { return };
        // The leader has nothing more, or has gone.
        if h.waits.is_some_and(|t| t.elapsed() > Duration::from_secs(8)) {
            h.waits = None;
            h.leader = h.room.me().to_owned();
            return self.next(1, true, None);
        }
        if h.looked.elapsed() >= LOOKS {
            h.looked = Instant::now();
            if self.follows() {
                self.mates.quiet = true;
                self.keep_up();
                self.mates.quiet = false;
            }
        }
    }
    fn friend_left(&mut self, who: &str) {
        self.fresh = true;
        self.say("A friend has left");
        let Some(h) = &mut self.mates.here else { return };
        if h.leader == who {
            // It goes on with the others, one of whom leads now: everybody finds the same one.
            let me = h.room.me().to_owned();
            h.leader = h.friends.keys().chain([&me]).min().cloned().unwrap_or(me);
        }
    }

    // The card.
    fn mates_text(&self) -> String {
        match &self.mates.here {
            None if self.mates.enters => "One moment…".into(),
            None => "Play the same songs at the same time as a friend, each on your own PC. Both can choose songs, pause and skip.\n\nStart, and send your friend the invitation. If you got one, copy all of it, and press Join.".into(),
            Some(h) if !h.open => "Connecting…".into(),
            Some(h) if h.friends.is_empty() => "Waiting for your friend. Send the invitation; it is pasted into the search of Rusty Music.".into(),
            Some(h) => {
                let who = if h.friends.len() == 1 { "A friend listens with you.".into() } else { format!("{} friends listen with you.", h.friends.len()) };
                format!("{who} Whoever chooses a song goes on with their own list. You can close this.")
            }
        }
    }
    pub(super) fn mates_high(&self, wide: f32) -> (f32, f32) {
        let words = self.gfx.shared.measure(&self.mates_text(), 14.0, 400, Some(wide - 40.0)).1;
        (words, 58.0 + words + if self.mates.here.is_some() { 64.0 } else { 0.0 } + 74.0)
    }
    pub(super) fn draw_mates(&self, g: &mut Painter, a: Rect, spots: &mut Vec<(Rect, Spot)>) {
        let (p, (words, _)) = (self.palette, self.mates_high(a.w));
        self.headline(g, a, "Listen together", spots);
        let mut y = 58.0;
        if let Some(h) = &self.mates.here {
            let b = rect(16.0, y, a.w - 32.0, 48.0);
            g.fill(b, 12.0, p.card);
            g.text(&h.code, b, style(17.0, MONO, p.text).middle());
            y += 64.0;
        }
        g.text(&self.mates_text(), rect(20.0, y, a.w - 40.0, words + 2.0), TextStyle { wrap: true, ..style(14.0, 400, p.dim) });
        let each = (a.w - 42.0) / 2.0;
        let (l, r) = (rect(16.0, a.h - 52.0, each, 36.0), rect(26.0 + each, a.h - 52.0, each, 36.0));
        if self.mates.here.is_some() {
            self.button(g, l, "Leave", false, Do::Leave, spots);
            self.button(g, r, "Copy invitation", true, Do::Invite, spots);
        } else if !self.mates.enters {
            self.button(g, l, "Join…", false, Do::Join, spots);
            self.button(g, r, "Start", true, Do::Meet, spots);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_quick_answer_tells_the_time_better() {
        assert_eq!(better(None, (80.0, 5.0)), (80.0, 5.0));
        assert_eq!(better(Some((80.0, 5.0)), (60.0, 7.0)), (60.0, 7.0));
        let old = better(Some((80.0, 5.0)), (300.0, 90.0));
        assert!(old.1 == 5.0 && old.0 > 80.0);
        // It does not count for ever.
        assert_eq!((0..20).fold(old, |o, _| better(Some(o), (300.0, 90.0))).1, 90.0);
    }
    #[test]
    fn an_invitation_can_be_pasted() {
        let code = room::code();
        let mut f = super::cards::Field::default();
        f.write(&invitation(&code));
        assert_eq!(room::read(&f.string()), Some(code));
    }
    #[test]
    fn shortcuts_work_with_an_arabic_keyboard() {
        assert_eq!((latin('ن', 0x25), latin('ى', 0x31), latin('؟', 0x35)), ('k', 'n', '?'));
        // Where letters are elsewhere, what is written on the key counts.
        assert_eq!((latin('M', 0x27), latin('é', 0x03)), ('m', 'é'));
    }
    #[test]
    fn it_goes_on_while_nobody_says_anything() {
        let when = Instant::now() - Duration::from_secs(2);
        let n = Now { on: true, at: 10.0, speed: 1.5, when };
        assert!((n.place() - 13.0).abs() < 0.1);
        assert_eq!(Now { on: false, ..n }.place(), 10.0);
        assert_eq!(clip("a\nbcd", 3), "abc");
    }
}
