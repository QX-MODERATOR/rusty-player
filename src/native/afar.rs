//! What a phone in the same network sees of the player, and what it may do.
use super::{
    cards::{Card, Do, What},
    *,
};
use crate::{
    alike::Ranker,
    lists::Shelf,
    phone::{self, Order, Phone, State},
};
use qrcodegen::{QrCode, QrCodeEcc};

/// The side of the code on the screen.
const CODE: f32 = 208.0;

/// The song, its words with times, how many lines without, how they move, whether there is light and the theme is dark, and the covers so far.
type Told = (u64, Option<Rc<Vec<Verse>>>, usize, usize, (bool, bool), u32);

#[derive(Default)]
pub(super) struct Afar {
    phone: Option<Phone>,
    code: Option<QrCode>,
    /// Why it is not open.
    why: Option<String>,
    told: Value,
    /// Counts what changes without a name: covers and lists.
    pub(super) arts: u32,
    pub(super) lists: u32,
    /// What the words were that the phone knows of, and how often there were others.
    sheet: Option<Told>,
    words: u32,
}

impl Player {
    pub(super) fn phone_changed(&mut self) {
        let a = &mut self.afar;
        (a.phone, a.code, a.why, a.told) = (None, None, None, Value::Null);
        if !self.prefs.on("phone", false) {
            self.sound.alone();
            return;
        }
        if self.prefs.all["phoneKey"].as_str().is_none_or(|k| k.len() != 32) {
            let Some(k) = phone::key() else { return };
            self.prefs.set("phoneKey", k);
        }
        let key = self.prefs.all["phoneKey"].as_str().unwrap_or_default().to_owned();
        match Phone::open(key, self.prefs.number("phonePort", 0.0) as u16, self.proxy.clone(), self.covers.clone(), self.sound.tap()) {
            Ok(p) => {
                // The same the next time, so that the page on the phone finds it again.
                self.prefs.set("phonePort", p.address.port());
                self.afar.code = QrCode::encode_text(&p.link(), QrCodeEcc::Medium).ok();
                self.afar.phone = Some(p);
            }
            Err(e) => {
                eprintln!("No phone can be answered {e}");
                self.afar.why = Some("This PC is in no Wi-Fi or network. Connect it, and open this again.".into());
            }
        }
        self.tell_phone();
    }
    pub(super) fn open_phone(&mut self) {
        // The PC may be somewhere else by now.
        let moved = self.afar.phone.as_ref().is_none_or(|p| phone::here().is_some_and(|ip| p.address.ip() != ip && !p.address.ip().is_loopback()));
        if moved {
            self.phone_changed();
        }
        self.open(What::Phone);
    }
    pub(super) fn new_code(&mut self) {
        self.prefs.set("phoneKey", Value::Null);
        self.phone_changed();
        self.say("Phones need the new code now");
    }
    /// Only if something is not as it was.
    pub(super) fn tell_phone(&mut self) {
        if self.afar.phone.is_none() {
            return;
        }
        self.count_words();
        let Some(p) = &self.afar.phone else { return };
        let (at, length) = self.sound.at();
        let on = self.track();
        let hue = self.palette.accent;
        let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
        let fame = self.counts();
        let what = json!({
            "song": on.map(|t| remote::id(&t.path)), "title": on.map(|t| &t.title), "artist": on.map(|t| &t.artist),
            "likes": fame.likes.map(facts::short), "plays": fame.plays.map(facts::short),
            "length": length, "playing": self.playing && self.ready, "speed": self.speed, "volume": if self.muted { 0.0 } else { self.volume },
            "shuffled": self.shuffled, "repeat": self.repeat, "loved": self.now.is_some_and(|i| self.loves(i)), "from": self.shelf_name(self.from),
            "set": self.phone_settings(), "next": self.comes_next(),
            "dark": self.dark, "art": self.afar.arts, "lists": self.afar.lists, "words": if matches!(self.sheet, Sheet::None) { 0 } else { self.afar.words }, "accent": format!("#{:02x}{:02x}{:02x}", part(hue.r), part(hue.g), part(hue.b))
        });
        if what != self.afar.told || (p.believes() - at).abs() > 1.2 {
            p.tell(State { what: what.clone(), playing: self.playing && self.ready, at, speed: self.speed });
            self.afar.told = what;
        }
    }
    fn phone_settings(&self) -> Value {
        let on = |name, usual| self.prefs.on(name, usual);
        json!({
            "tones": self.tones_told(), "speed": self.speed, "sleep": self.sleep_kind, "left": self.sleep_left(), "hush": self.chorus.hush,
            "blend": on("blend", true), "level": on("level", true), "calm": on("calm", false), "wordLight": on("wordLight", true), "vinyl": on("vinyl", true), "desk": on("desk", true), "words": on("words", true),
            "sway": self.sways(), "mode": self.mode(), "hue": self.prefs.number("hue", 0.0) as usize % HUES.len(), "timed": matches!(self.sheet, Sheet::Timed(_))
        })
    }
    /// The song after this one, as far as that is certain.
    fn comes_next(&self) -> Value {
        let own = self.up_next.iter().find_map(|p| self.files.iter().position(|t| t.path == *p));
        let next = own.or_else(|| {
            let all = self.around();
            let at = all.iter().position(|i| Some(*i) == self.now)?;
            all.get(at + 1).or(all.first().filter(|_| self.repeat == 1)).copied().filter(|_| !self.shuffled && self.repeat < 2)
        });
        next.map_or(Value::Null, |i| self.song_told(i))
    }
    fn song_told(&self, i: usize) -> Value {
        let t = &self.files[i];
        json!({"id": remote::id(&t.path), "title": t.title, "artist": t.artist, "loved": self.loves(i), "queued": i < self.queued})
    }
    /// Others get another number, and so do those that are to move in another way.
    fn count_words(&mut self) {
        let (timed, plain) = match &self.sheet {
            Sheet::Timed(v) => (Some(v.clone()), 0),
            Sheet::Plain(v) => (None, v.len()),
            Sheet::None => (None, 0),
        };
        let new = (self.turn, timed, plain, self.phone_sway(), (self.wants_light(), self.dark), self.afar.arts);
        let same = self.afar.sheet.as_ref().is_some_and(|o| {
            let alike = match (&o.1, &new.1) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
            alike && (o.0, o.2, o.3, o.4, o.5) == (new.0, new.2, new.3, new.4, new.5)
        });
        if !same {
            self.afar.sheet = Some(new);
            self.afar.words += 1;
        }
    }
    fn phone_sway(&self) -> usize {
        if self.prefs.on("calm", false) {
            0
        } else {
            self.sways()
        }
    }
    /// The words, when each of them is sung, and the colours they have here.
    fn words_for_phone(&mut self) -> Value {
        let path = self.track().map(|t| t.path.clone());
        let cover = path.as_ref().and_then(|p| self.picture(p, 72));
        let [light, tints] = chant::all_tints(cover.as_deref(), self.palette.accent, self.dark);
        let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let names = |all: [Color; 12]| all.map(|c| [part(c.r), part(c.g), part(c.b)]);
        let round = |t: f64| (t * 1000.0).round() / 1000.0;
        let (lines, plain) = match &self.sheet {
            Sheet::Timed(all) => (all.iter().map(|v| json!([round(v.at), v.words.iter().map(|w| json!([w.0, round(w.1), round(w.2)])).collect::<Vec<_>>()])).collect(), json!(null)),
            Sheet::Plain(all) => (vec![], json!(all)),
            Sheet::None => (vec![], json!(null)),
        };
        json!({"song": path.map(|p| remote::id(&p)), "lines": lines, "plain": plain, "tints": names(tints), "light": self.wants_light().then(|| names(light)), "sway": self.phone_sway()})
    }
    pub(super) fn has_phone(&self) -> bool {
        self.afar.phone.is_some()
    }
    pub(super) fn obey(&mut self, o: Order) {
        if self.afar.phone.is_none() {
            return;
        }
        let find = |me: &Player, id: &str| me.files.iter().position(|t| remote::id(&t.path) == id);
        match o {
            Order::Hello => {
                if self.phone_card() {
                    self.close_all();
                }
                self.say("Your phone is connected");
            }
            Order::Sound(true) => {
                self.say("You hear it on your phone");
                self.fresh = true;
            }
            Order::Sound(false) => {
                // The phone is gone. The PC does not become loud by itself.
                if self.sound.far() == (false, 0) {
                    self.sound.here(true);
                    if self.playing {
                        self.play(false);
                        self.say("The phone is gone, so the music waits");
                    }
                }
                (self.fresh, self.dirty) = (true, true);
            }
            Order::Lists(to) => {
                let one = |s: Shelf| {
                    let all = self.on_shelf(s);
                    json!({"key": self.key_of(s), "name": self.shelf_name(s), "own": matches!(s, Shelf::Own(_)), "count": all.len(), "first": all.first().map(|i| remote::id(&self.files[*i].path))})
                };
                let all: Vec<Value> = self.shelves().into_iter().map(one).collect();
                let _ = to.send(all.into());
            }
            Order::Songs(key, to) => {
                let some = self.shelf_of(&key).map_or(vec![], |s| self.on_shelf(s));
                let _ = to.send(some.into_iter().map(|i| self.song_told(i)).collect::<Vec<_>>().into());
            }
            Order::Find(words, to) => {
                let r = Ranker::new(&words);
                let mut some: Vec<(f32, usize)> = self.files.iter().enumerate().map(|(i, t)| (r.rank(&t.title, &t.artist), i)).filter(|r| r.0 > 0.0).collect();
                some.sort_by(|a, b| b.0.total_cmp(&a.0));
                let _ = to.send(some.into_iter().take(12).map(|(_, i)| self.song_told(i)).collect::<Vec<_>>().into());
            }
            Order::Setup(to) => {
                let mut all = self.tones_there();
                (all["sleeps"], all["speeds"], all["version"]) = (json!(Self::sleeps()), json!(SPEEDS), env!("CARGO_PKG_VERSION").into());
                all["hues"] = json!(HUES.map(|h| format!("#{h:06x}")));
                let _ = to.send(all);
            }
            Order::Words(to) => {
                let _ = to.send(self.words_for_phone());
            }
            Order::Where(id, to) => {
                if let Some(i) = find(self, &id) {
                    let path = self.files[i].path.clone();
                    // A song of YouTube has its picture soon, and then the phone asks again.
                    if web::of(&path).is_some() && !online::seen(&self.covers.0, &path) {
                        self.picture(&path, 72);
                    }
                    let _ = to.send(path);
                }
            }
            Order::Do(v) => {
                // Not in the middle of something.
                self.news.touch();
                let (to, song) = (v["to"].as_f64().filter(|t| t.is_finite()), v["song"].as_str().unwrap_or_default());
                match v["do"].as_str().unwrap_or_default() {
                    "play" if self.now.is_none() => self.act(Spot::Play),
                    "play" => self.play(true),
                    "pause" => self.play(false),
                    "prev" => self.act(Spot::Prev),
                    "next" => self.act(Spot::Next),
                    "shuffle" => self.act(Spot::Shuffle),
                    "repeat" => self.act(Spot::Repeat),
                    "seek" => {
                        let length = self.sound.at().1;
                        if let Some(to) = to.filter(|_| length > 0.0) {
                            self.seek(to.clamp(0.0, length));
                        }
                    }
                    "volume" => {
                        if let Some(v) = to {
                            self.set_volume(v as f32);
                            self.prefs.set("volume", self.volume);
                        }
                    }
                    "heart" => {
                        if let Some(i) = find(self, song) {
                            self.love(i);
                        }
                    }
                    "song" => {
                        let list = self.shelf_of(v["list"].as_str().unwrap_or_default()).unwrap_or(Shelf::Queue);
                        let all = self.on_shelf(list);
                        // The one of that list, if there are two with the same name.
                        if let Some(i) = all.iter().copied().find(|i| remote::id(&self.files[*i].path) == song) {
                            self.play_from(list, &all, i);
                        }
                    }
                    "all" => {
                        if let Some(s) = self.shelf_of(v["list"].as_str().unwrap_or_default()) {
                            self.play_all(s, &self.on_shelf(s), v["shuffled"] == true);
                        }
                    }
                    "found" => {
                        if let Some(p) = phone::found(&v) {
                            self.take_found(p, v["how"].as_str().unwrap_or_default());
                        }
                    }
                    "radio" => {
                        let artist = v["artist"].as_str().unwrap_or_default().split([',', '&']).next().unwrap_or_default().trim();
                        match (find(self, song), phone::found(&v)) {
                            (Some(i), _) => self.radio_from(i),
                            (_, Some(p)) => {
                                self.take_found(p.clone(), "");
                                if let Some(i) = self.files.iter().position(|t| t.path == p) {
                                    self.radio_from(i);
                                }
                            }
                            _ if !artist.is_empty() => self.tune_in(crate::music::Seed::Artist(artist.chars().take(80).collect())),
                            _ => (),
                        }
                    }
                    what => self.obey_more(what, &v, find(self, song)),
                }
                self.dirty = true;
            }
        }
    }

    /// What was found is played, or comes after this song, or at the end.
    fn take_found(&mut self, path: PathBuf, how: &str) {
        if !matches!(how, "next" | "queue") {
            return self.open_files(vec![path]);
        }
        if !self.files[..self.queued].iter().any(|t| t.path == path) {
            self.add(vec![path.clone()]);
        }
        if how == "next" {
            self.comes_after(path);
        }
    }
    fn comes_after(&mut self, path: PathBuf) {
        self.up_next.retain(|p| *p != path);
        self.up_next.insert(0, path);
    }
    /// The settings, and what is done with songs.
    fn obey_more(&mut self, what: &str, v: &Value, song: Option<usize>) {
        let path = song.map(|i| self.files[i].path.clone());
        let to = v["to"].as_f64().filter(|t| t.is_finite());
        let (nth, on) = (to.map(|t| t.max(0.0) as usize), v["to"].as_bool());
        match what {
            "after" => path.into_iter().for_each(|p| self.comes_after(p)),
            "queue" => {
                if let (Some(p), true) = (path, song.is_some_and(|i| i >= self.queued)) {
                    self.add_to_queue(p);
                }
            }
            // Into a playlist, or out of the one it is in.
            "put" => {
                if let (Some(p), Some(Shelf::Own(n))) = (path, self.shelf_of(v["list"].as_str().unwrap_or_default())) {
                    if self.lists.has(Shelf::Own(n), &p) == (on == Some(false)) {
                        self.put_into(n, &p);
                    }
                }
            }
            "take" => {
                if let Some(i) = song.filter(|i| *i < self.queued) {
                    self.remove(i);
                }
            }
            "make" => self.make_list(v["name"].as_str().unwrap_or_default(), path.as_deref()),
            "link" => {
                let link = v["to"].as_str().unwrap_or_default().to_owned();
                if !self.follow(&link) {
                    self.say("That is no link to YouTube or Spotify");
                }
            }
            "pc" => {
                // Somebody has to be heard.
                if let Some(on) = on.filter(|on| *on || self.sound.far().1 > 0) {
                    self.sound.here(on);
                    self.fresh = true;
                }
            }
            "out" => self.choose_out_by(v["to"].as_str()),
            "sound" => nth.into_iter().for_each(|i| self.pick_tone(i)),
            "tones" => on.into_iter().for_each(|on| self.set_tones(on)),
            "band" => {
                if let (Some(gain), Some(i)) = (to, v["band"].as_u64()) {
                    self.set_band(i as usize, (gain * 2.0).round() as f32 / 2.0);
                    // Only once the finger is off.
                    if v["done"] == true {
                        self.drop_band();
                    }
                }
            }
            "sleep" => nth.into_iter().for_each(|i| self.fall_asleep(i)),
            "speed" => {
                if let Some(s) = to.filter(|t| SPEEDS.contains(t)) {
                    self.speed = s;
                    self.sound.speed(s);
                    self.publish();
                }
            }
            "hush" => on.into_iter().for_each(|on| self.quiet_voice(on)),
            "nudge" => self.act(if to.is_some_and(|t| t > 0.0) { Spot::Later } else { Spot::Sooner }),
            "sway" => nth.filter(|n| *n < 3).into_iter().for_each(|n| self.prefs.set("sway", n)),
            "mode" => nth.filter(|n| *n < 3).into_iter().for_each(|n| self.set_mode(n)),
            "hue" => {
                if let Some(n) = nth.filter(|n| *n < HUES.len()) {
                    self.prefs.set("hue", n);
                    self.set_follows(false);
                }
            }
            "set" => {
                // Nothing else can be switched from afar.
                let known = [("blend", true), ("level", true), ("calm", false), ("wordLight", true), ("vinyl", true), ("desk", true), ("words", true)];
                if let Some((name, usual)) = known.into_iter().find(|k| Some(k.0) == v["name"].as_str()) {
                    if on.is_some_and(|on| on != self.prefs.on(name, usual)) {
                        self.perform(Do::Toggle(name));
                    }
                }
            }
            _ => (),
        }
    }

    const HOW: &'static str = "Scan this with the camera of your phone. Both have to be in the same Wi-Fi. If Windows asks about the network, choose Allow.";
    pub(super) fn phone_high(&self, wide: f32) -> (f32, f32) {
        let text = self.afar.why.as_deref().unwrap_or(Self::HOW);
        let words = self.gfx.shared.measure(text, 13.0, 400, Some(wide - 48.0)).1;
        (words, 56.0 + words + if self.has_phone() { CODE + 14.0 + 30.0 } else { 0.0 } + 66.0)
    }
    pub(super) fn draw_phone(&self, g: &mut Painter, a: Rect, scroll: f32, spots: &mut Vec<(Rect, Spot)>) {
        let (p, (words, _)) = (self.palette, self.phone_high(a.w));
        g.clip(rect(1.0, 50.0, a.w - 2.0, a.h - 110.0));
        let mut y = 56.0 + scroll;
        if let (Some(q), Some(f)) = (&self.afar.code, &self.afar.phone) {
            // Dark on light, whatever the theme: many cameras do not read it the other way round.
            let b = rect((a.w - CODE) / 2.0, y, CODE, CODE);
            g.fill(b, 18.0, Color::WHITE);
            let n = q.size();
            let dot = (CODE - 28.0) / n as f32;
            for row in 0..n {
                let mut x = 0;
                while x < n {
                    let long = (x..n).take_while(|x| q.get_module(*x, row)).count() as i32;
                    if long > 0 {
                        // A little over the edge, so that no light comes through.
                        g.fill(rect(b.x + 14.0 + x as f32 * dot, b.y + 14.0 + row as f32 * dot, long as f32 * dot, dot + 0.25), 0.0, rgb(0x1a1210));
                    }
                    x += long.max(1);
                }
            }
            y = b.bottom() + 6.0;
            g.text(&f.address.to_string(), rect(16.0, y, a.w - 32.0, 24.0), style(12.0, MONO, p.dim).middle());
            y += 30.0;
        }
        let text = self.afar.why.as_deref().unwrap_or(Self::HOW);
        g.text(text, rect(24.0, y, a.w - 48.0, words), TextStyle { wrap: true, ..style(13.0, 400, p.dim).middle() });
        g.unclip();
        self.headline(g, a, "Phone remote", spots);
        let b = rect(16.0, a.h - 52.0, 100.0, 36.0);
        if self.has_phone() {
            self.button(g, b, "New code", false, Do::NewCode, spots);
        }
        self.button(g, rect(a.w - 116.0, b.y, 100.0, 36.0), "Done", true, Do::Done, spots);
    }
    pub(super) fn phone_card(&self) -> bool {
        self.cards.last().is_some_and(|c: &Card| matches!(c.what, What::Phone))
    }
}
