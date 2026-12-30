//! The page of the equalizer. What is chosen on it is kept for each pair of headphones or speakers.
use super::{
    cards::{Card, Do, Item, What, TOP},
    *,
};
use crate::{
    sound::{Kind, Out},
    timbre::{self, Gains, BANDS, MOST},
};

/// The sounds that are there already: their name, and how much louder each band is.
const SOUNDS: [(&str, &str, Gains); 8] = [
    ("flat", "Flat", [0.0; BANDS]),
    ("bass", "Bass", [6.0, 6.0, 4.5, 2.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0]),
    ("voice", "Voice", [-5.0, -3.5, -1.5, 0.0, 1.5, 3.0, 4.0, 3.0, 1.0, 0.0]),
    ("night", "Night", [-9.0, -7.0, -4.0, -1.0, 1.0, 2.0, 2.0, 1.0, -1.0, -3.0]),
    ("warm", "Warm", [2.5, 3.0, 3.5, 2.5, 1.0, 0.0, -1.0, -2.0, -2.5, -3.0]),
    ("bright", "Bright", [-1.0, -1.0, -0.5, 0.0, 0.0, 1.0, 2.0, 3.5, 4.5, 5.0]),
    ("party", "Party", [5.0, 5.0, 3.0, 0.0, -2.0, -1.5, 0.5, 2.5, 4.0, 4.5]),
    ("laptop", "Laptop", [-12.0, -8.0, 2.0, 4.0, 2.0, 0.0, 1.0, 2.5, 3.0, 1.0]),
];
/// The one of the user comes after them.
const OWN: usize = SOUNDS.len();
const NAMES: [&str; BANDS] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
const NOTE: &str =
    "Move a slider to make your own sound, or turn the wheel over it. Each pair of headphones or speakers keeps its own. Songs do not get louder, only different, and files are not changed.";
/// How high its parts are.
const CHIP: f32 = 34.0;
const GRAPH: f32 = 232.0;

pub(super) struct Tones {
    /// What is heard with, and all that could be.
    device: Out,
    outs: Vec<Out>,
    on: bool,
    pick: usize,
    own: Gains,
}
impl Default for Tones {
    fn default() -> Tones {
        Tones { device: Default::default(), outs: vec![], on: true, pick: 0, own: [0.0; BANDS] }
    }
}
impl Tones {
    fn gains(&self) -> Gains {
        SOUNDS.get(self.pick).map_or(self.own, |s| s.2)
    }
    /// What was kept for a device. Anything that makes no sense is as if there was nothing.
    fn from(device: Out, kept: &Value) -> Tones {
        let mut t = Tones { device, on: kept["on"].as_bool().unwrap_or(true), ..Default::default() };
        if let Some(all) = kept["own"].as_array().filter(|a| a.len() == BANDS) {
            t.own = std::array::from_fn(|i| all[i].as_f64().map_or(0.0, |g| (g as f32).clamp(-MOST, MOST)));
        }
        t.pick = match kept["pick"].as_str() {
            Some("own") => OWN,
            name => SOUNDS.iter().position(|s| Some(s.0) == name).unwrap_or(0),
        };
        t
    }
    fn kept(&self) -> Value {
        json!({"name": self.device.name, "on": self.on, "pick": SOUNDS.get(self.pick).map_or("own", |s| s.0), "own": self.own})
    }
    fn name(&self) -> &'static str {
        match self.pick {
            _ if !self.on => "Off",
            OWN => "My own",
            i => SOUNDS[i].1,
        }
    }
}
/// The gain at a height of the graph, in halves. It is easy to come back to nothing.
fn gain_at(part: f32) -> f32 {
    let g = ((0.5 - part.clamp(0.0, 1.0)) * 2.0 * MOST * 2.0).round() / 2.0;
    if g.abs() <= 0.5 {
        0.0
    } else {
        g
    }
}

impl Player {
    /// Other headphones, or the first ones.
    pub(super) fn heard_with(&mut self, device: Out) {
        if self.tones.device == device {
            return;
        }
        let outs = std::mem::take(&mut self.tones.outs);
        self.tones = Tones::from(device.clone(), &self.prefs.all["sounds"][&device.id]);
        self.tones.outs = outs;
        self.tint();
    }
    fn tint(&mut self) {
        self.sound.tint(if self.tones.on { self.tones.gains() } else { [0.0; BANDS] });
        self.fresh = true;
    }
    fn keep_tones(&mut self) {
        if self.tones.device.id.is_empty() {
            return;
        }
        let mut all = self.prefs.all["sounds"].as_object().cloned().unwrap_or_default();
        all.insert(self.tones.device.id.clone(), self.tones.kept());
        self.prefs.set("sounds", all);
    }
    pub(super) fn tone_name(&self) -> &'static str {
        self.tones.name()
    }
    pub(super) fn open_tones(&mut self) {
        // While nothing plays, nobody has noticed that the headphones were changed.
        self.look_for_outs();
        self.open(What::Tones);
    }
    fn look_for_outs(&mut self) {
        let (now, all) = sound::outs(self.wanted_out().as_deref());
        self.tones.outs = all;
        if let Some(d) = now {
            self.heard_with(d);
        }
    }

    // The button at the top, and its list.
    fn wanted_out(&self) -> Option<String> {
        self.prefs.all["out"]["id"].as_str().map(Into::into)
    }
    /// What a phone is told of it all.
    pub(super) fn tones_told(&self) -> Value {
        let t = &self.tones;
        json!({"on": t.on, "pick": t.pick, "name": t.name(), "gains": t.gains(), "out": self.device_name(), "kind": icon_of(t.device.kind), "here": self.sound.far().0})
    }
    pub(super) fn tones_there(&mut self) -> Value {
        self.look_for_outs();
        let names: Vec<&str> = SOUNDS.iter().map(|s| s.1).chain(["My own"]).collect();
        let outs: Vec<Value> = self.tones.outs.iter().map(|o| json!({"id": o.id, "name": short(&o.name), "kind": icon_of(o.kind)})).collect();
        json!({"sounds": names, "bands": NAMES, "most": MOST, "outs": outs, "out": self.wanted_out()})
    }
    pub(super) fn choose_out_by(&mut self, id: Option<&str>) {
        let i = id.and_then(|id| self.tones.outs.iter().position(|o| o.id == id));
        // One that is gone by now changes nothing.
        if id.is_none() || i.is_some() {
            self.choose_out(i);
        }
    }
    pub(super) fn set_tones(&mut self, on: bool) {
        if self.tones.on != on {
            self.switch_tones();
        }
    }
    pub(super) fn send_out(&self) {
        self.sound.through(self.wanted_out());
    }
    /// How wide the button is with its name; without, it is round.
    pub(super) fn out_wide(&self, g: &Painter) -> f32 {
        (g.measure(&self.out_name(), 13.5, 500) + 50.0).min(190.0)
    }
    /// The button names all that is heard.
    fn out_name(&self) -> String {
        match self.sound.far() {
            (true, 0) => self.device_name(),
            (true, _) => format!("Phone + {}", self.device_name()),
            _ => "Phone".into(),
        }
    }
    fn device_name(&self) -> String {
        match &self.tones.device.name[..] {
            "" => "Sound".into(),
            name => short(name),
        }
    }
    pub(super) fn draw_out(&self, g: &mut Painter, a: Rect, spots: &mut Vec<(Rect, Spot)>) {
        let (p, spot) = (self.tone().0, Spot::Do(Do::Outs));
        let (warm, open) = (self.warm(spot), self.cards.iter().any(|c| matches!(c.what, What::Outs { .. })));
        let lit = self.lit(spot, open);
        g.fill(a, 17.0, p.text.alpha(0.07 + 0.04 * warm).mix(p.accent.alpha(0.2 + 0.1 * warm), lit));
        g.stroke(a, 17.0, 1.0, p.text.alpha(0.05 + 0.05 * warm));
        let (ink, size) = (p.text.alpha(0.82 + 0.18 * warm).mix(p.accent, lit), 17.0 * self.size_of(spot));
        let icon = if self.sound.far().1 > 0 { "phone" } else { icon_of(self.tones.device.kind) };
        g.icon(icon, rect(a.x + 8.5, a.y, 17.0, a.h).center(size, size), ink, false);
        if a.w > 40.0 {
            g.text(&self.out_name(), rect(a.x + 33.0, a.y, a.w - 45.0, a.h), style(13.5, 500, ink));
        }
        spots.push((a, spot));
    }
    pub(super) fn open_outs(&mut self) {
        let from = self.spots.iter().flatten().find(|s| s.1 == Spot::Do(Do::Outs)).map_or((12.0, 50.0), |s| (s.0.x, s.0.bottom() + 8.0));
        self.look_for_outs();
        self.open(What::Outs { at: from });
    }
    pub(super) fn outs_menu(&self) -> Vec<Option<Item>> {
        let wanted = self.wanted_out();
        let mut all = vec![];
        if let (here, 1..) = self.sound.far() {
            all.extend([Some(Item { on: true, ..Item::new("phone", "Phone", Do::Far) }), Some(Item { on: here, ..Item::new("screen", "This PC", Do::Here) }), None]);
        }
        all.extend([Some(Item { on: wanted.is_none(), ..Item::new("tile-loud", "Same as Windows", Do::Out(None)) }), None]);
        let names: Vec<String> = self.tones.outs.iter().map(|o| short(&o.name)).collect();
        for (i, o) in self.tones.outs.iter().enumerate() {
            // Two with the same name are told apart by what they are.
            let twice = names.iter().filter(|n| **n == names[i]).count() > 1;
            all.push(Some(Item { on: wanted.as_ref() == Some(&o.id), ..Item::new(icon_of(o.kind), if twice { &o.name } else { &names[i] }, Do::Out(Some(i))) }));
        }
        if wanted.is_some_and(|w| self.tones.outs.iter().all(|o| o.id != w)) {
            // It is used again as soon as it is there.
            let name = self.prefs.all["out"]["name"].as_str().unwrap_or("The one you chose");
            all.push(Some(Item { on: true, ..Item::new("speaker", format!("{} (not connected)", short(name)), Do::Done) }));
        }
        all.extend([
            None,
            Some(Item { note: self.tone_name().into(), ..Item::new("motion", "Equalizer…", Do::Tones) }),
            Some(Item { note: self.mates_state(), ..Item::new("tile-mates", "Listen together…", Do::Mates) }),
        ]);
        all
    }
    pub(super) fn choose_out(&mut self, i: Option<usize>) {
        if matches!(self.cards.last(), Some(Card { what: What::Outs { .. }, .. })) {
            self.close();
        }
        let out = i.and_then(|i| self.tones.outs.get(i)).cloned();
        self.prefs.set("out", out.as_ref().map_or(Value::Null, |o| json!({"id": o.id, "name": o.name})));
        self.send_out();
        self.look_for_outs();
        self.sound.here(true);
        self.say(&format!("You hear it with {}", self.out_name()));
    }
    /// Phone and PC are switched on and off, but one of them stays.
    pub(super) fn switch_here(&mut self) {
        self.sound.here(!self.sound.far().0);
        self.fresh = true;
    }
    pub(super) fn leave_phone(&mut self) {
        self.close();
        self.sound.alone();
        self.say(&format!("You hear it with {}", self.device_name()));
    }
    pub(super) fn switch_tones(&mut self) {
        self.tones.on = !self.tones.on;
        self.tint();
        self.keep_tones();
    }
    pub(super) fn pick_tone(&mut self, i: usize) {
        (self.tones.pick, self.tones.on) = (i.min(OWN), true);
        self.tint();
        self.keep_tones();
    }
    /// One band is moved; from then on it is a sound of the user.
    pub(super) fn set_band(&mut self, i: usize, gain: f32) {
        let mut all = self.tones.gains();
        if i >= BANDS || all[i] == gain {
            return;
        }
        all[i] = gain.clamp(-MOST, MOST);
        (self.tones.own, self.tones.pick, self.tones.on) = (all, OWN, true);
        self.tint();
    }
    /// The slider follows the pointer.
    pub(super) fn drag_band(&mut self, i: usize) {
        let Some(a) = self.cards.last().and_then(|c| c.spots.iter().find(|s| s.1 == Spot::Do(Do::Band(i)))).map(|s| s.0) else { return };
        let room = room_of(a);
        self.set_band(i, gain_at((self.pointer.1 - room.y) / room.h));
    }
    pub(super) fn drop_band(&mut self) {
        self.keep_tones();
    }
    /// The wheel or a key over a slider. Says whether there was one.
    pub(super) fn nudge_band(&mut self, by: f32) -> bool {
        let Some(Spot::Do(Do::Band(i))) = self.over.filter(|_| self.cards.last().is_some_and(Card::is_tones)) else { return false };
        self.set_band(i, self.tones.gains()[i] + by);
        self.keep_tones();
        true
    }
    fn tones_note(&self, wide: f32) -> f32 {
        self.gfx.shared.measure(NOTE, 12.0, 400, Some(wide - 56.0)).1
    }
    pub(super) fn tones_high(&self, wide: f32) -> f32 {
        TOP + 12.0 + 46.0 + 14.0 + 3.0 * (CHIP + 6.0) + 8.0 + GRAPH + 8.0 + self.tones_note(wide) + 16.0
    }
    pub(super) fn draw_tones(&self, g: &mut Painter, a: Rect, scroll: f32, spots: &mut Vec<(Rect, Spot)>) {
        let (p, (cell, press, split)) = (self.palette, self.cell_colors());
        let t = &self.tones;
        g.clip(rect(1.0, TOP, a.w - 2.0, a.h - TOP - 1.0));
        // What it is for, and whether it is on.
        let r = rect(14.0, TOP + 12.0 + scroll, a.w - 28.0, 46.0);
        g.fill(r, 14.0, cell);
        let tile = rect(r.x + 12.0, r.cy() - 14.0, 28.0, 28.0);
        g.fill_gradient(tile, 7.0, &[(0.0, rgb(0xff7a99)), (1.0, rgb(0xff375f))], false);
        g.icon(icon_of(t.device.kind), tile.center(17.0, 17.0), Color::WHITE, false);
        let (kind, name) = names_of(&t.device.name);
        let line = rect(tile.right() + 12.0, r.y, r.w - 124.0, r.h);
        if name.is_empty() {
            g.text(kind, line, style(14.5, 400, p.text));
        } else {
            g.text(&short(&t.device.name), rect(line.x, r.y + 6.0, line.w, 19.0), style(14.0, 400, p.text));
            g.text(kind, rect(line.x, r.y + 24.0, line.w, 16.0), style(11.5, 400, p.dim));
        }
        self.switch(g, r.right() - 62.0, r.cy(), "tones", t.on);
        spots.push((r, Spot::Do(Do::Tone)));
        let mut y = r.bottom() + 14.0;
        // Three beside each other.
        let each = (r.w - 12.0) / 3.0;
        for i in 0..=OWN {
            let spot = Spot::Do(Do::Sound(i));
            let b = rect(r.x + (i % 3) as f32 * (each + 6.0), y + (i / 3) as f32 * (CHIP + 6.0), each, CHIP);
            let (lit, size) = (self.lit(spot, t.on && t.pick == i), 1.0 - (1.0 - self.size_of(spot)) * 0.4);
            g.fill(b.center(b.w * size, b.h * size), CHIP / 2.0, cell.mix(press, self.warm(spot)).mix(p.accent, lit));
            g.text(SOUNDS.get(i).map_or("My own", |s| s.1), b, style(13.5, if lit > 0.5 { 600 } else { 400 }, p.text.mix(p.on_accent, lit)).middle());
            spots.push((b, spot));
        }
        y += 3.0 * (CHIP + 6.0) + 8.0;
        let all = rect(r.x, y, r.w, GRAPH);
        g.fill(all, 14.0, cell);
        let strong = self.glide(Go::On(Spot::Do(Do::Tone)), t.on as u8 as f32, t.on as u8 as f32, 60.0);
        let gains = t.gains();
        let now: Gains = std::array::from_fn(|i| {
            // Under the finger it does not lag behind.
            let held = self.down == Some(Spot::Do(Do::Band(i)));
            self.glide(Go::Band(i), gains[i], gains[i], if held { 18.0 } else { 70.0 })
        });
        let wide = (all.w - 20.0) / BANDS as f32;
        let column = |i: usize| rect(all.x + 10.0 + i as f32 * wide, all.y + 8.0, wide, all.h - 16.0);
        let lane = room_of(column(0));
        let high = |gain: f32| lane.cy() - gain.clamp(-MOST, MOST) / MOST * lane.h / 2.0;
        for (gain, much) in [(MOST, 0.5), (MOST / 2.0, 0.5), (0.0, 1.0), (-MOST / 2.0, 0.5), (-MOST, 0.5)] {
            g.fill(rect(all.x + 14.0, high(gain) - 0.5, all.w - 28.0, 1.0), 0.0, split.alpha(split.a * much));
        }
        // The curve is what is really heard, from slider to slider.
        let (from, to) = (column(0).cx(), column(BANDS - 1).cx());
        let shape = timbre::Shape::new(&now);
        let line: Vec<(f32, f32)> = (0..=108)
            .map(|k| {
                let part = k as f32 / 108.0;
                (from + (to - from) * part, high(shape.at(timbre::PITCHES[0] * 2f32.powf(part * (BANDS - 1) as f32))))
            })
            .collect();
        let ink = p.dim.mix(p.accent, strong);
        g.curve(&line, Some((lane.cy(), ink.alpha(0.07 + 0.13 * strong))), 2.4, ink);
        for (i, name) in NAMES.into_iter().enumerate() {
            let (c, spot) = (column(i), Spot::Do(Do::Band(i)));
            let held = self.glide(Go::Press(spot), (self.down == Some(spot)) as u8 as f32, 0.0, 60.0);
            let warm = self.warm(spot).max(held);
            g.fill(rect(c.cx() - 1.5, lane.y, 3.0, lane.h), 1.5, p.track.alpha(p.track.a * (0.5 + 0.5 * warm)));
            let (y, size) = (high(now[i]), 7.0 + 2.0 * warm);
            g.circle(c.cx(), y + 1.0, size + 0.6, Color::BLACK.alpha(0.18));
            g.circle(c.cx(), y, size, Color::WHITE);
            g.circle(c.cx(), y, size - 3.2, ink);
            let told = if gains[i] == 0.0 { "0".into() } else { format!("{:+}", gains[i]).replace('-', "−") };
            let ink = p.dim.mix(p.text, warm);
            g.text(&told, rect(c.x - 4.0, c.y, c.w + 8.0, 16.0), style(11.0, 500, ink).middle());
            g.text(name, rect(c.x - 4.0, c.bottom() - 16.0, c.w + 8.0, 16.0), style(11.0, 400, ink).middle());
            spots.push((c, spot));
        }
        g.text(NOTE, rect(28.0, all.bottom() + 8.0, a.w - 56.0, self.tones_note(a.w)), TextStyle { wrap: true, ..style(12.0, 400, p.dim) });
        g.unclip();
        self.draw_top(g, a, "Equalizer", spots);
    }
}
fn icon_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Speakers => "speaker",
        Kind::Headphones => "headphones",
        Kind::Screen => "screen",
    }
}
/// Without what only lawyers read.
fn short(device: &str) -> String {
    match names_of(device) {
        (kind, "") => kind,
        (_, name) => name,
    }
    .replace("(R)", "")
    .replace("(TM)", "")
}
/// Windows writes “Headphones (Their name)”.
fn names_of(device: &str) -> (&str, &str) {
    match device.split_once(" (") {
        _ if device.is_empty() => ("This PC", ""),
        Some((kind, name)) if !kind.is_empty() => (kind, name.strip_suffix(')').unwrap_or(name)),
        _ => (device, ""),
    }
}
/// Where the knob of a slider goes up and down.
fn room_of(column: Rect) -> Rect {
    rect(column.x, column.y + 28.0, column.w, column.h - 56.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_kept_comes_back() {
        let device = || Out { id: "{0}.x".into(), name: "Headphones".into(), kind: Kind::Headphones };
        let mut t = Tones { device: device(), on: false, pick: OWN, ..Default::default() };
        (t.own[0], t.own[9]) = (4.5, -12.0);
        let back = Tones::from(device(), &serde_json::from_str(&t.kept().to_string()).unwrap());
        assert_eq!((back.on, back.pick, back.gains()), (false, OWN, t.own));
        // Nonsense is flat.
        for bad in [json!(null), json!({"pick": 7, "own": [1, 2]}), json!({"pick": "gone", "own": "x", "on": "y"})] {
            let t = Tones::from(device(), &bad);
            assert_eq!((t.on, t.name(), t.gains()), (true, "Flat", [0.0; BANDS]));
        }
        assert_eq!(Tones::from(device(), &json!({"pick": "own", "own": [99, 0, 0, 0, 0, 0, 0, 0, 0, null]})).gains()[0], MOST);
    }
    #[test]
    fn a_device_has_a_kind_and_a_name() {
        assert_eq!(names_of("Speakers (Realtek(R) Audio)"), ("Speakers", "Realtek(R) Audio"));
        assert_eq!((names_of("Kopfhörer"), names_of("")), (("Kopfhörer", ""), ("This PC", "")));
    }
    #[test]
    fn a_slider_has_halves_and_a_middle() {
        assert_eq!([0.0, 0.5, 0.52, 1.0, 7.0].map(gain_at), [12.0, 0.0, 0.0, -12.0, -12.0]);
        assert_eq!(gain_at(0.3), 5.0);
    }
}
