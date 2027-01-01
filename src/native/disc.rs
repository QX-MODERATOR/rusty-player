//! The record on the desktop. It is told what is on, and says what somebody did with it. Windows itself turns it,
//! moves its arm and fades its light, so all that costs next to nothing. With a graphics card it is drawn in three
//! dimensions instead (`stage`), and what is flat is hidden.
mod inside;
mod stage;
use super::*;
use crate::{
    desk::{self, Desk, Page},
    suggest,
};
pub(super) use inside::Inside;
pub(super) use stage::{lose, ready, release};
use stage::{Look, Stage};
use std::{collections::BTreeMap, f32::consts::TAU};
use tao::event_loop::EventLoopWindowTarget;
use windows::{
    Win32::{Foundation::HWND, System::WinRT::Composition::ICompositorDesktopInterop},
    UI::Composition::{AnimationDelayBehavior, CompositionBorderMode, CompositionEasingFunction, Desktop::DesktopWindowTarget, Visual},
};

const RADIUS: f32 = 56.0;
const RING: f32 = 63.0;
const LABEL: f32 = RADIUS * 0.62;
/// The middle of the record in its window, and on the other side of the screen.
const MID: (f32, f32) = (374.0, 86.0);
const WIDE: f32 = 460.0;
const TURNS: f32 = 14.0;
const OUTER: f32 = RADIUS - 2.6;
const PITCH: f32 = (OUTER - LABEL - 2.4) / TURNS;
/// The picture of the record reaches a little beyond its edge.
const REACH: f32 = 1.06;
const DISC: f32 = RADIUS * REACH * 2.0;
/// All of it, with the ring and the arm.
const BOX: f32 = 156.0;
const LIGHT: f32 = 300.0;
/// So many pixels make up the light, which has nothing sharp in it.
const CELLS: usize = 100;
/// The lamps behind the record.
const LAMPS: usize = 48;
/// Degrees in a second.
const ROUND: f64 = 110.0;
const PIVOT: (f32, f32) = (62.0, -62.0);
const LENGTH: f32 = 78.0;
const REST: f32 = 84.0;
const KEY: f32 = 36.0;
const KEYS_AT: f32 = 171.0;
/// The room for the line that is sung.
const VERSE: Rect = Rect { x: 0.0, y: 0.0, w: 254.0, h: 126.0 };
/// So many of the queue that come next are no news.
const COMING: usize = 10;
const HEART: char = '♥';
/// The room for the title.
const TALK: f32 = 278.0;
/// How long something takes to become dark or bright.
const TURNS_IN: f32 = 0.6;
const FAN: [f32; 3] = [78.0, 108.0, 138.0];
/// The bands of the window that make up each of the five parts of the light.
const PARTS: [usize; 6] = [0, 14, 25, 38, 50, 60];
const SHAPES: [&str; 4] = [
    "M12 11.5a1 1 0 0 1 2 0v13a1 1 0 0 1-2 0ZM25 12.3v11.4c0 .9-1 1.400-1.700.9l-7.600-5.7a1.1 1.1 0 0 1 0-1.8l7.600-5.7c.7-.5 1.7 0 1.700.9Z",
    "M12.500 9.300v17.400c0 1 1.100 1.600 1.900 1.100l13.700-8.700c.8-.5.8-1.700 0-2.200L14.400 8.200c-.8-.5-1.900.1-1.900 1.100Z",
    "M22 11.5a1 1 0 0 1 2 0v13a1 1 0 0 1-2 0ZM11 12.3v11.4c0 .9 1 1.4 1.700.9l7.600-5.7a1.1 1.1 0 0 0 0-1.8l-7.600-5.7c-.7-.5-1.7 0-1.700.9Z",
    "M13 9.500h1.500c.8 0 1.500.7 1.500 1.500v14c0 .8-.7 1.500-1.500 1.500H13c-.8 0-1.500-.7-1.500-1.500V11c0-.8.7-1.500 1.500-1.500ZM21.500 9.500H23c.8 0 1.500.7 1.500 1.500v14c0 .8-.7 1.500-1.500 1.500h-1.500c-.8 0-1.500-.7-1.500-1.500V11c0-.8.7-1.500 1.500-1.500Z",
];

fn smooth(d: f32, a: f32, b: f32) -> f32 {
    let d = ((d - a) / (b - a)).clamp(0.0, 1.0);
    d * d * (3.0 - 2.0 * d)
}
fn clock(s: f64) -> String {
    format!("{}:{:02}", s as u64 / 60, s as u64 % 60)
}

// The needle. Angles are in degrees: 0 is to the right, 90 is down.
fn needle(angle: f32) -> (f32, f32) {
    let (s, c) = angle.to_radians().sin_cos();
    (PIVOT.0 + LENGTH * c, PIVOT.1 + LENGTH * s)
}
fn angle_at(part: f32) -> f32 {
    let (q, far) = (OUTER - PITCH * TURNS * part.clamp(0.0, 1.0), PIVOT.0.hypot(PIVOT.1));
    135.0 - ((far * far + LENGTH * LENGTH - q * q) / (2.0 * far * LENGTH)).clamp(-1.0, 1.0).acos().to_degrees()
}
/// Whether the needle is on the record there.
fn on_record(angle: f32) -> bool {
    let n = needle(angle);
    n.0.hypot(n.1) <= RADIUS + 1.0
}
fn lead(x: f32, y: f32) -> f32 {
    (y - PIVOT.1).atan2(x - PIVOT.0).to_degrees().clamp(REST, angle_at(1.0))
}
fn holds(angle: f32, x: f32, y: f32) -> bool {
    let (n, (s, c)) = (needle(angle), angle.to_radians().sin_cos());
    let (along, beside) = ((n.0 - x) * c + (n.1 - y) * s, (n.0 - x) * s - (n.1 - y) * c);
    (-7.0..26.0).contains(&along) && beside.abs() <= 8.0
}

/// Light and shade, asked for at every point of a record with a radius of 1.
fn plot(scale: f32, at: impl Fn(f32, f32) -> (f32, f32)) -> Rc<Bitmap> {
    let n = (DISC * scale).ceil() as usize;
    let to = |v: usize| ((v as f32 + 0.5) * 2.0 / n as f32 - 1.0) * REACH;
    let mut px = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (white, black) = at(to(x), to(y));
            let (w, a) = ((white * 255.0) as u8, ((white + black * (1.0 - white)) * 255.0) as u8);
            px.extend([w, w, w, a.max(w)]);
        }
    }
    Bitmap::new(n as u32, n as u32, px)
}
/// Light on the grooves, and the edge of something pressed into the wallpaper, lit from above.
fn sheen(dx: f32, dy: f32) -> (f32, f32) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let (d, inner) = (dx.hypot(dy).max(1e-4), LABEL / RADIUS);
    let band = smooth(d, inner, inner + 0.03) * (1.0 - smooth(d, 0.96, 0.99));
    let angle = dy.atan2(dx);
    let ray = |at: f32, wide: f32| (-(((angle - at + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2) / wide).powi(2)).exp();
    let light = band * (0.24 * ray(-0.9, 0.24) + 0.1 * ray(-0.42, 0.1) + 0.07 * ray(0.75, 0.3));
    let up = 0.5 - ((dx * 0.5 + dy * 0.866) / d) * 0.5;
    let deep = (-(1.0 - d) * RADIUS / 4.5).exp().min(1.0) * (1.0 - smooth(d, 0.985, 1.0));
    let lip = smooth(d, 0.985, 1.0) * (1.0 - smooth(d, 1.012, 1.035));
    (light * 0.62 + lip * 0.34 * (1.0 - up).powi(2), deep * (0.1 + 0.42 * up))
}
/// Noise without steps, always the same at the same place.
fn drift(x: f64) -> f32 {
    let at = |k: f64| ((k * 12.9898).sin() * 43758.547).rem_euclid(1.0) as f32;
    let k = x.floor();
    at(k) + (at(k + 1.0) - at(k)) * smooth((x - k) as f32, 0.0, 1.0)
}
/// How loud the song is, for the eye: its quiet parts are 0 and its loud ones 1.
fn shape_of(levels: &[f32]) -> Vec<f32> {
    let mut sorted = levels.to_vec();
    sorted.sort_by(f32::total_cmp);
    let of = |p: f32| sorted[(sorted.len() as f32 * p) as usize];
    let (hi, room) = (of(0.96), (of(0.96) - of(0.05)).max(0.16));
    levels.iter().map(|v| ((v - (hi - room)) / room).clamp(0.0, 1.0)).collect()
}
/// The song itself as one spiral: smooth where it is quiet, rough and bright where it is loud.
fn cut(scale: f32, shape: Option<&[f32]>) -> Rc<Bitmap> {
    plot(scale, |dx, dy| {
        let (dx, dy) = (dx * RADIUS, dy * RADIUS);
        let round = (-dx.atan2(-dy) / TAU).rem_euclid(1.0);
        let s = (OUTER - dx.hypot(dy)) / PITCH - round;
        let turn = s.round();
        let (at, off) = ((turn + round) / TURNS, (s - turn).abs());
        if !(0.0..1.0).contains(&at) {
            return (0.0, 0.0);
        }
        let i = at as f64 * shape.map_or(1008, <[f32]>::len) as f64 - 0.5;
        let v = shape.map_or(0.3, |s| {
            let k = i.max(0.0) as usize;
            let (a, b) = (s[k.min(s.len() - 1)], s[(k + 1).min(s.len() - 1)]);
            a + (b - a) * smooth((i - i.floor()) as f32, 0.0, 1.0)
        });
        let grain = 0.6 * drift(i * 1.7) + 0.4 * drift(i * 5.3 + 400.0);
        let (wide, bright) = (0.15 + 0.22 * v * (0.4 + 0.6 * grain), 0.05 + 0.23 * v * (0.35 + 0.65 * grain));
        ((1.0 - smooth(off, wide - 0.14, wide + 0.16)) * bright, smooth(off, 0.28, 0.5) * 0.15)
    })
}
fn spot_at(part: f32) -> (f32, f32) {
    let s = part.clamp(0.0, 1.0) * TURNS;
    let (q, (sin, cos)) = (OUTER - s * PITCH, (s.fract() * TAU).sin_cos());
    (-sin * q, -cos * q)
}
/// The colours of the lamps: those the cover has in the same direction, but never dull.
pub(super) fn colours(cover: Option<&Bitmap>, accent: Color) -> Vec<[f32; 3]> {
    let own = [accent.r, accent.g, accent.b];
    let Some(b) = cover else { return vec![own; LAMPS] };
    // The mean of each of 5 by 5 fields, red first.
    let mut fields = [[0f32; 4]; 25];
    for (i, p) in b.bgra.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i % b.w as usize * 5 / b.w as usize, i / b.w as usize * 5 / b.h as usize);
        let f = &mut fields[y * 5 + x];
        (f[0], f[1], f[2], f[3]) = (f[0] + p[2] as f32, f[1] + p[1] as f32, f[2] + p[0] as f32, f[3] + 255.0);
    }
    let field = |i: usize| (i as f32 + 0.5) / 2.5 - 1.0;
    let one = |n: usize| {
        let (y, x) = (n as f32 * TAU / LAMPS as f32).sin_cos();
        let (mut sum, mut all) = ([0f32; 3], 1e-6);
        for (i, f) in fields.iter().enumerate() {
            let w = (-((field(i % 5) - x * 0.7).powi(2) + (field(i / 5) - y * 0.7).powi(2)) / 0.2).exp();
            (0..3).for_each(|k| sum[k] += f[k] / f[3].max(1.0) * w);
            all += w;
        }
        let c = sum.map(|v| v / all);
        let (top, grey) = (c[0].max(c[1]).max(c[2]), (c[0] + c[1] + c[2]) / 3.0);
        let (up, much) = (top.max(0.85) / top.max(0.05), smooth(top, 0.02, 0.16));
        std::array::from_fn(|k| own[k] + (((grey + (c[k] - grey) * 1.6) * up).clamp(0.0, 1.0) - own[k]) * much)
    };
    (0..LAMPS).map(one).collect()
}
/// The colour that a cover is remembered by, bright enough for buttons. A grey one has none.
pub(super) fn main_hue(b: &Bitmap) -> Option<Color> {
    // Around the circle in steps of 15 degrees: how much there is of it, and what it is on average.
    let mut all = [[0f32; 4]; 24];
    let pixels = b.bgra.as_chunks::<4>().0;
    for p in pixels.iter().step_by(7) {
        let c = Color { r: p[2] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[0] as f32 / 255.0, a: 1.0 };
        let (top, low) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
        // Strong colours count, not those that are nearly grey, black or white.
        let much = (top - low) * smooth(top - low, 0.1, 0.3);
        let bin = &mut all[(c.hsl().0 / 15.0) as usize % 24];
        (bin[0], bin[1], bin[2], bin[3]) = (bin[0] + c.r * much, bin[1] + c.g * much, bin[2] + c.b * much, bin[3] + much);
    }
    // Neighbours belong together.
    let near = |i: usize| [i + 23, i, i + 1].map(|k| all[k % 24]);
    let much = |i: usize| near(i).iter().map(|b| b[3]).sum::<f32>();
    let best = (0..24).max_by(|a, b| much(*a).total_cmp(&much(*b)))?;
    let sum = much(best);
    if sum < pixels.len() as f32 / 7.0 * 0.012 {
        return None;
    }
    let [r, g, b] = [0, 1, 2].map(|k| near(best).iter().map(|b| b[k]).sum::<f32>() / sum);
    let (h, s, _) = Color { r, g, b, a: 1.0 }.hsl();
    Some(Color::from_hsl(h, s.clamp(0.5, 0.9), 0.7))
}
/// How much of a lamp belongs to a part of the spectrum: the deep notes are below, the high ones above, and those
/// that are felt more than heard are everywhere.
fn share(band: usize, x: f32, y: f32) -> f32 {
    if band == 0 {
        return 1.0;
    }
    let (angle, middle) = (x.abs().atan2(y).to_degrees(), (band as f32 - 0.5) * 45.0);
    let near = |at: f32| (-((angle - at) / 23.0).powi(2) / 2.0).exp();
    (near(middle) + near(-middle) + near(360.0 - middle)).min(1.0)
}
/// What a ring of lamps under the edge of the record makes of the wall. How bright it is follows from how far away
/// they are, as for real lamps, and where it is very bright the colour turns white, as it does for the eye. Without
/// a part of the spectrum: what is always there.
fn wall(band: Option<usize>, lamps: &[[f32; 3]]) -> Vec<[f32; 4]> {
    let (high, strong): (f32, f32) = match band {
        None => (24.0, 0.3),
        Some(0) => (40.0, 0.5),
        _ => (13.0, 0.75),
    };
    let on: Vec<(f32, f32, [f32; 3])> = lamps
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let (y, x) = (i as f32 * TAU / LAMPS as f32).sin_cos();
            let much = share(band.unwrap_or(0), x, y);
            (x * RADIUS * 0.93, y * RADIUS * 0.93, c.map(|v| v * v * much))
        })
        .collect();
    let near = |x: f32, y: f32| 1.0 / (x * x + y * y + high * high).powi(2);
    // As bright as all of them make the wall right beside the record.
    let full: f32 = on.iter().map(|l| near(RADIUS * 1.12 - l.0, l.1)).sum();
    let half = LIGHT / 2.0;
    let at = |v: usize| (v as f32 + 0.5) / CELLS as f32 * LIGHT - half;
    let one = |i: usize| {
        let (x, y) = (at(i % CELLS), at(i / CELLS));
        let (d, mut sum) = (x.hypot(y), [0f32; 3]);
        for l in &on {
            let n = near(x - l.0, y - l.1);
            (0..3).for_each(|k| sum[k] += l.2[k] * n);
        }
        // Little comes through the record, and nothing reaches the edge of the window.
        let k = strong / full * (0.42 + 0.58 * smooth(d, RADIUS * 0.93, RADIUS * 1.01)) * (1.0 - smooth(d, half * 0.42, half * 0.98));
        let white = sum.iter().sum::<f32>() * 0.07;
        let seen = sum.map(|v| (1.0 - (-(v + white) * k * 1.8).exp()).powf(0.72));
        let a = seen[0].max(seen[1]).max(seen[2]);
        let much = a * a * 0.35 + a * 0.65;
        // A little noise, or there would be steps in what is nearly dark.
        let noise = if much > 0.002 { (drift(i as f64 * 7.3) - 0.5) * 0.6 / 255.0 } else { 0.0 };
        let [r, g, b] = seen.map(|v| v / a.max(1e-6));
        [r, g, b, (much + noise).clamp(0.0, 1.0)]
    };
    (0..CELLS * CELLS).map(one).collect()
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Song {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
}
impl Song {
    pub fn of(t: &Track) -> Song {
        Song { path: t.path.clone(), title: t.title.clone(), artist: t.artist.clone() }
    }
    fn key(&self) -> String {
        format!("{}\n{}", self.artist, self.title)
    }
}
/// What the player does at this moment.
pub(super) struct Now {
    pub song: Option<Song>,
    pub playing: bool,
    /// It still comes from YouTube.
    pub fetches: bool,
    /// How many like it.
    pub counts: String,
    pub at: f64,
    pub length: f64,
    pub accent: Color,
    pub calm: bool,
    pub lyrics: Option<Rc<Vec<Verse>>>,
    pub grooves: Option<Rc<Vec<f32>>>,
}
/// What the player shall do.
#[derive(Debug, PartialEq)]
pub(super) enum Tell {
    Play(bool),
    Seek(f64),
    Prev,
    Next,
    Song(PathBuf),
    /// A hand takes the whole record, moves, lets it go, or sends it back into its corner.
    Grab,
    Carry,
    PutDown,
    Home,
    Reach(Vec<[f64; 5]>),
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Thing {
    Idea(usize),
    Moment(usize),
    Needle,
    Record,
    /// The ring around it and the sign beside the keys: there it can be carried away.
    Handle,
    Key(usize),
}
/// What the hand holds.
enum Grip {
    /// The record: where the song was, how far it was turned, the last angle of the hand, and that of the record.
    Turns {
        from: f64,
        turned: f64,
        angle: Option<f64>,
        record: f64,
        to: f64,
    },
    /// The arm: whether it lay beside the record, where it is, and how far from the hand.
    Leads {
        resting: bool,
        angle: f32,
        off: f32,
    },
    /// All of it.
    Moves,
    None,
}
struct Hand {
    what: Option<Thing>,
    at: (f32, f32),
    moved: bool,
    grip: Grip,
}
/// How loud each part of the light is: beats stand out, also when the song is quiet.
struct Beat {
    heat: [f32; 5],
    loudest: f32,
    since: Instant,
}
impl Beat {
    fn new() -> Beat {
        Beat { heat: [0.0; 5], loudest: 0.35, since: Instant::now() }
    }
    fn hear(&mut self, bands: &[f32; BANDS]) {
        let of: [f32; 5] = std::array::from_fn(|i| bands[PARTS[i]..PARTS[i + 1]].iter().sum::<f32>() / (PARTS[i + 1] - PARTS[i]) as f32);
        self.loudest = of.iter().fold((self.loudest * 0.997).max(0.35), |m, v| m.max(*v));
        // A lamp is bright at once and takes a moment to go dark.
        let time = std::mem::replace(&mut self.since, Instant::now()).elapsed().as_secs_f32().min(0.1);
        for (i, v) in of.into_iter().enumerate() {
            let v = (v / self.loudest).clamp(0.0, 1.0).powf(2.2);
            let pace = if v > self.heat[i] { 0.022 } else { 0.19 + if i == 0 { 0.07 } else { 0.0 } };
            self.heat[i] += (v - self.heat[i]) * (1.0 - (-time / pace).exp());
        }
    }
}
/// How the record turns: the angle and the speed at a moment, and which speed it is going to have.
#[derive(Clone, Copy, Debug)]
struct Spin {
    since: Instant,
    from: f64,
    speed: f64,
    to: f64,
}
impl Spin {
    fn over(&self) -> f64 {
        if self.to > 0.0 {
            1.3
        } else {
            1.7
        }
    }
    fn at(&self, now: Instant) -> (f64, f64) {
        let (t, over) = (now.saturating_duration_since(self.since).as_secs_f64(), self.over());
        let part = t.min(over);
        let speed = self.speed + (self.to - self.speed) * part / over;
        (self.from + ROUND * ((self.speed + speed) / 2.0 * part + self.to * (t - part)), speed)
    }
}

/// The disc in its place, and the box that carries it there and away.
struct Tray {
    carrier: ContainerVisual,
    disc: Layer,
}
struct Lit {
    all: ContainerVisual,
    beams: Vec<Layer>,
}
/// The line that is sung. What is pale and what is dark have layers of their own, for each has its own shade.
struct Sung {
    line: usize,
    all: ContainerVisual,
    words: [Layer; 2],
    bright: [Layer; 2],
    parts: Vec<u8>,
    /// Where each word is, and last the line that comes next.
    boxes: Vec<Rect>,
    tones: Vec<Tone>,
}
/// Whether something is dark, because what is behind it is bright, and how far it has come to that.
#[derive(Clone, Copy, Default, Debug)]
struct Tone {
    light: bool,
    now: f32,
    turns: i32,
    since: Option<Instant>,
}
impl Tone {
    fn look(&mut self, shades: &desk::Shades, r: Rect, fresh: bool) {
        // What has turned back and forth has to be sure, if two things behind it are at odds.
        if self.since.is_none_or(|s| s.elapsed().as_secs() > 20) {
            self.turns = 0;
        }
        let light = shades.light([r.x, r.y, r.w, r.h], self.light, self.turns > 2);
        if light == self.light {
            return;
        }
        if fresh {
            self.now = light as u8 as f32;
        }
        *self = Tone { light, now: self.now, turns: self.turns + 1, since: Some(Instant::now()) };
    }
    fn moves(&self) -> bool {
        self.now != self.light as u8 as f32
    }
    /// Says whether it looks different now.
    fn go(&mut self, by: f32) -> bool {
        let was = self.now;
        self.now = if self.light { (was + by).min(1.0) } else { (was - by).max(0.0) };
        was != self.now
    }
    fn say(&self) -> Color {
        Color::WHITE.mix(rgb(0x121216), self.now)
    }
    fn cast(&self) -> Color {
        Color::BLACK.mix(Color::WHITE, self.now)
    }
}
/// From where, or none for where it is; to where; for how long, and after how long.
type Soft = CompositionEasingFunction;

pub(super) struct Disc {
    window: isize,
    gfx: Rc<Gfx>,
    scale: f32,
    /// In the left corner of the screen, and the middle of the record there.
    left: bool,
    mid: f32,
    shades: desk::Shades,
    /// Those of the title, of the keys, and of the arm with the ring.
    tones: [Tone; 5],
    toned: Instant,
    away: (bool, bool),
    /// When the handle was clicked.
    tapped: Option<Instant>,
    calm: bool,
    seen: bool,
    file: PathBuf,
    root: ContainerVisual,
    glow: ContainerVisual,
    fan_box: ContainerVisual,
    base: Layer,
    ring: Layer,
    plate: ContainerVisual,
    shine: Layer,
    marks: Layer,
    arm: ContainerVisual,
    shade: Layer,
    stick: Layer,
    keys: [Layer; 3],
    /// The sign that it can be carried.
    grip: Layer,
    talk: ContainerVisual,
    lines: ContainerVisual,
    light: Option<Lit>,
    tray: Option<Tray>,
    fan: Vec<Layer>,
    words: Option<(String, String, Layer, Rect)>,
    sung: Option<Sung>,
    leaving: Vec<(ContainerVisual, Visual, Instant)>,

    song: Option<Song>,
    playing: bool,
    at: f64,
    length: f64,
    accent: Color,
    lyrics: Option<Rc<Vec<Verse>>>,
    grooves: Option<Rc<Vec<f32>>>,
    colours: Vec<[f32; 3]>,
    covers: HashMap<(PathBuf, u32), Rc<Bitmap>>,
    /// The songs that could come next, and why.
    pub ideas: Vec<(Song, String)>,
    /// What was played before, newest first.
    pub crate_: Vec<Song>,
    loved: BTreeMap<String, Vec<f64>>,
    spin: Spin,
    angle: f32,
    /// The arm is on its way until then.
    swings: Instant,
    ringed: f32,
    beat: Beat,
    /// The same for the eye, between two looks at the music.
    warm: [f32; 5],
    stage: Option<Stage>,
    /// Its picture in three dimensions was given back while nobody saw it.
    asleep: bool,
    /// When it was drawn.
    frame: Instant,
    saying: Option<(String, Option<Instant>)>,
    fetches: bool,
    counts: String,
    past: Option<(Vec<Song>, usize, Instant)>,
    hand: Option<Hand>,
    hover: Option<Thing>,
    click: Option<(f64, Instant)>,
    near: Option<Option<Instant>>,
    open: bool,
    wheel: i32,
    reached: Vec<[f64; 5]>,
    out: Vec<Tell>,
    _target: DesktopWindowTarget,
}

impl Page for Disc {
    fn away(&mut self, away: (bool, bool)) {
        self.stir();
        if std::mem::replace(&mut self.away, away) != away && self.song.is_some() {
            // Away from the edge of the screen the light ends softly, not in a line.
            self.shine(600);
        }
    }
    fn sided(&mut self, left: bool) {
        if std::mem::replace(&mut self.left, left) != left {
            self.mid = if left { WIDE - MID.0 } else { MID.0 };
            (self.near, self.hover) = (None, None);
            self.lay();
            self.reach();
        }
    }
    fn behind(&mut self, shades: &desk::Shades) {
        self.shades = shades.clone();
        self.tone_all(false);
    }
    fn scaled(&mut self, scale: f64) {
        self.scale = scale as f32;
        self.lay();
    }
}

impl Disc {
    /// `deep`: in three dimensions, if the computer can.
    pub fn new(window: isize, gfx: Rc<Gfx>, file: PathBuf, deep: bool) -> Win<Disc> {
        let c = gfx.compositor.clone();
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(HWND(window as _), false)? };
        let part = || c.CreateContainerVisual();
        let root = part()?;
        target.SetRoot(&root)?;
        let loved = fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let now = Instant::now();
        let left = desk::left();
        let mut d = Disc {
            window,
            scale: 1.0,
            left,
            mid: if left { WIDE - MID.0 } else { MID.0 },
            shades: Default::default(),
            tones: Default::default(),
            toned: now,
            away: (false, false),
            tapped: None,
            calm: false,
            seen: true,
            file,
            glow: part()?,
            fan_box: part()?,
            base: gfx.layer()?,
            ring: gfx.layer()?,
            plate: part()?,
            shine: gfx.layer()?,
            marks: gfx.layer()?,
            arm: part()?,
            shade: gfx.layer()?,
            stick: gfx.layer()?,
            keys: [gfx.layer()?, gfx.layer()?, gfx.layer()?],
            grip: gfx.layer()?,
            talk: part()?,
            lines: part()?,
            light: None,
            tray: None,
            fan: vec![],
            words: None,
            sung: None,
            leaving: vec![],
            song: None,
            playing: false,
            at: 0.0,
            length: 0.0,
            accent: Color::WHITE,
            lyrics: None,
            grooves: None,
            colours: vec![],
            covers: HashMap::new(),
            ideas: vec![],
            crate_: vec![],
            loved,
            spin: Spin { since: now, from: 0.0, speed: 0.0, to: 0.0 },
            angle: REST,
            swings: now,
            ringed: -1.0,
            beat: Beat::new(),
            warm: [0.0; 5],
            stage: None,
            asleep: false,
            frame: now,
            saying: None,
            fetches: false,
            counts: String::new(),
            past: None,
            hand: None,
            hover: None,
            click: None,
            near: None,
            open: false,
            wheel: 0,
            reached: vec![],
            out: vec![],
            _target: target,
            root,
            gfx,
        };
        let all = d.root.Children()?;
        for v in [&d.glow, &d.fan_box] {
            all.InsertAtTop(v)?;
        }
        for l in [&d.base, &d.ring] {
            all.InsertAtTop(&l.visual)?;
        }
        all.InsertAtTop(&d.plate)?;
        for l in [&d.shine, &d.marks] {
            all.InsertAtTop(&l.visual)?;
        }
        for l in [&d.shade, &d.stick] {
            d.arm.Children()?.InsertAtTop(&l.visual)?;
        }
        all.InsertAtTop(&d.arm)?;
        for k in &d.keys {
            all.InsertAtTop(&k.visual)?;
            k.visual.SetOpacity(0.86)?;
        }
        all.InsertAtTop(&d.grip.visual)?;
        d.grip.visual.SetOpacity(0.0)?;
        all.InsertAtTop(&d.talk)?;
        all.InsertAtTop(&d.lines)?;
        d.root.SetOpacity(0.0)?;
        d.glow.SetOpacity(0.45)?;
        d.arm.SetBorderMode(CompositionBorderMode::Soft)?;
        if deep {
            d.raise();
        }
        Ok(d)
    }
    /// From flat to three dimensions.
    fn raise(&mut self) {
        let made = Stage::new(&self.gfx, self.scale, self.angle).and_then(|s| {
            let all = self.root.Children()?;
            all.InsertAbove(&s.light, &self.glow)?;
            all.InsertAbove(&s.solid, &self.plate)?;
            Ok(s)
        });
        match made {
            Ok(s) => self.stage = Some(s),
            Err(e) => eprintln!("The record on the desktop stays flat {e}"),
        }
        self.flatten(self.stage.is_none());
    }
    fn flatten(&self, flat: bool) {
        for v in [self.glow.cast::<Visual>(), self.plate.cast(), self.shine.visual.cast(), self.arm.cast()].into_iter().flatten() {
            let _ = v.SetIsVisible(flat);
        }
    }
    /// Nobody sees it, so others may have its memory.
    pub fn sleep(&mut self) {
        if let Some(s) = self.stage.take() {
            let _ = self.root.Children().and_then(|c| c.Remove(&s.light).and_then(|()| c.Remove(&s.solid)));
            let _ = self.root.StopAnimation(h!("Opacity")).and_then(|()| self.root.SetOpacity(0.0));
            self.asleep = true;
        }
    }
    /// Somebody sees it again. It comes when it is whole.
    pub fn wake(&mut self, player: &EventLoopProxy<Action>) {
        if self.asleep && self.seen && ready(player) {
            self.asleep = false;
            self.raise();
            self.lay();
            if let Ok(v) = self.root.cast::<Visual>() {
                self.fade(&v, Some(0.0), self.song.is_some() as u8 as f32, 420, 0);
            }
        }
    }
    /// The graphics card is gone, or does not do what it shall. Once more, and else it goes on flat.
    fn fell(&mut self, e: windows::core::Error) {
        eprintln!("The record on the desktop fell {e}");
        if let Some(s) = self.stage.take() {
            let _ = self.root.Children().and_then(|c| c.Remove(&s.light).and_then(|()| c.Remove(&s.solid)));
            lose();
            if s.fresh() {
                self.flatten(true);
            } else {
                self.raise();
            }
        }
        self.lay();
    }
    /// Whether the picture in three dimensions changes by itself.
    pub fn lives(&self) -> bool {
        let still = self.calm || !self.playing && self.spin.at(Instant::now()).1.abs() < 1e-6 && self.warm.iter().all(|h| *h < 0.004);
        self.seen && self.song.is_some() && self.stage.as_ref().is_some_and(|s| s.moves || !still)
    }
    fn film(&mut self) {
        let now = Instant::now();
        if !self.lives() {
            return;
        }
        let time = std::mem::replace(&mut self.frame, now).elapsed().as_secs_f32().min(0.1);
        for (w, h) in self.warm.iter_mut().zip(self.beat.heat) {
            let to = if self.playing && self.past.is_none() && !self.calm { h } else { 0.0 };
            *w += (to - *w) * (1.0 - (-time / if self.playing { 0.03 } else { 0.25 }).exp());
        }
        let led = matches!(&self.hand, Some(Hand { moved: true, grip: Grip::Turns { .. } | Grip::Leads { .. }, .. }));
        let Some(mut s) = self.stage.take() else { return };
        if self.playing && self.hand.is_none() {
            if let Some((x, y)) = desk::mouse(self.window) {
                s.point(x as f32 / self.scale - self.mid, y as f32 / self.scale - MID.1);
            }
        }
        let look = Look {
            spin: self.spin.at(now).0.rem_euclid(360.0) as f32,
            arm: self.angle,
            led,
            lifted: led,
            playing: self.playing,
            calm: self.calm,
            away: [self.away.0, self.away.1 && !self.left, self.away.1 && self.left],
            accent: self.accent,
            heat: &self.warm,
            colours: &self.colours,
        };
        let done = { s.draw(&look) };
        self.stage = Some(s);
        if let Err(e) = done {
            self.fell(e);
        }
    }
    /// It moves in larger steps when power is scarce.
    /// Something about it is different.
    fn stir(&mut self) {
        if let Some(s) = &mut self.stage {
            s.moves = true;
        }
    }

    fn keys_at(&self) -> f32 {
        if self.left {
            WIDE - KEYS_AT - KEY * 3.0
        } else {
            KEYS_AT
        }
    }
    /// Beside the record: the words are on its other side.
    fn beside(&self, s: &str, st: TextStyle) -> TextStyle {
        if crate::draw::leftwards(s) == self.left {
            st.right()
        } else {
            st
        }
    }

    // What is written is pale over dark things and dark over bright ones.
    fn tone_all(&mut self, fresh: bool) {
        let shades = std::mem::take(&mut self.shades);
        if let Some(w) = &self.words {
            self.tones[0].look(&shades, w.3, fresh);
        }
        let (x, top) = (self.keys_at(), self.keys_top());
        for (i, t) in self.tones[1..4].iter_mut().enumerate() {
            t.look(&shades, rect(x + i as f32 * KEY + 6.0, top + 6.0, 24.0, 24.0), fresh);
        }
        self.tones[4].look(&shades, rect(self.mid + 74.0, 4.0, 12.0, 146.0), fresh);
        let at = (self.verse_x(), self.verse_top());
        if let Some(s) = &mut self.sung {
            for (t, b) in s.tones.iter_mut().zip(&s.boxes) {
                t.look(&shades, b.offset(at.0, at.1), fresh);
            }
        }
        self.shades = shades;
        if !self.turning() {
            self.toned = Instant::now();
        }
    }
    fn turning(&self) -> bool {
        self.tones.iter().chain(self.sung.iter().flat_map(|s| &s.tones)).any(Tone::moves)
    }
    /// One step further, for everything that changes its colour.
    fn turn_tones(&mut self) {
        if !self.turning() {
            return;
        }
        let by = if self.still() { 1.0 } else { (std::mem::replace(&mut self.toned, Instant::now()).elapsed().as_secs_f32() / TURNS_IN).min(0.1) };
        let went = self.tones.each_mut().map(|t| t.go(by));
        if went[0] {
            self.draw_words();
        }
        if went[1..4].contains(&true) {
            self.draw_keys();
        }
        if went[4] {
            self.draw_stick();
            self.ringed = -1.0;
            self.draw_ring();
        }
        if let Some(s) = &mut self.sung {
            if s.tones.iter_mut().fold(false, |all, t| t.go(by) | all) {
                self.draw_sung(true);
            }
        }
    }

    // Movement.
    fn px(&self, x: f32, y: f32) -> Vector3 {
        Vector3 { X: x * self.scale, Y: y * self.scale, Z: 0.0 }
    }
    fn curve(&self, a: (f32, f32), b: (f32, f32)) -> Win<Soft> {
        self.gfx.compositor.CreateCubicBezierEasingFunction(Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 })?.cast()
    }
    fn soft(&self) -> Win<Soft> {
        self.curve((0.22, 1.0), (0.36, 1.0))
    }
    fn still(&self) -> bool {
        self.calm || !self.seen
    }
    fn fade(&self, v: &Visual, from: Option<f32>, to: f32, ms: i64, wait: i64) {
        let begin = || -> Win<()> {
            if self.still() {
                v.StopAnimation(h!("Opacity"))?;
                return v.SetOpacity(to);
            }
            let a = self.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            if let Some(f) = from {
                a.InsertKeyFrame(0.0, f)?;
            }
            a.InsertKeyFrame(1.0, to)?;
            a.SetDuration(span(ms))?;
            a.SetDelayTime(span(wait))?;
            a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            v.StartAnimation(h!("Opacity"), &a)
        };
        let _ = begin();
    }
    fn glide(&self, v: &Visual, what: &windows::core::HSTRING, from: Option<Vector3>, to: Vector3, (ms, wait): (i64, i64), how: Win<Soft>) {
        let begin = || -> Win<()> {
            if self.still() {
                v.StopAnimation(what)?;
                return if what == h!("Scale") { v.SetScale(to) } else { v.SetOffset(to) };
            }
            let a = self.gfx.compositor.CreateVector3KeyFrameAnimation()?;
            if let Some(f) = from {
                a.InsertKeyFrame(0.0, f)?;
            }
            a.InsertKeyFrameWithEasingFunction(1.0, to, &how?)?;
            a.SetDuration(span(ms))?;
            a.SetDelayTime(span(wait))?;
            a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            v.StartAnimation(what, &a)
        };
        let _ = begin();
    }
    /// It goes from there once it has faded.
    fn leave(&mut self, from: &ContainerVisual, v: Visual, ms: i64) {
        let ms = if self.still() { 0 } else { ms as u64 };
        self.leaving.push((from.clone(), v, Instant::now() + Duration::from_millis(ms)));
    }
    /// A record gathers speed and runs down.
    fn spin(&mut self, on: bool) {
        let (now, to) = (Instant::now(), (on && !self.calm) as u8 as f64);
        let (at, speed) = self.spin.at(now);
        if to == self.spin.to && (to == 0.0 || speed != to || now.saturating_duration_since(self.spin.since).as_secs() < 1800) {
            return;
        }
        self.spin = Spin { since: now, from: at.rem_euclid(360.0), speed, to };
        self.turn();
    }
    fn turn(&self) {
        let Some(t) = &self.tray else { return };
        let s = self.spin;
        let begin = || -> Win<()> {
            let v: Visual = t.disc.visual.cast()?;
            v.StopAnimation(h!("RotationAngleInDegrees"))?;
            v.SetRotationAngleInDegrees(s.from as f32)?;
            if s.speed == 0.0 && s.to == 0.0 {
                return Ok(());
            }
            let over = s.over();
            let way = ROUND * (s.speed + s.to) / 2.0 * over;
            // Longer than it is looked after, and then it begins anew.
            let rest = if s.to > 0.0 { 3600.0 } else { 0.0 };
            // The path of something that speeds up evenly is exactly such a curve.
            let slope = |v: f64| (v * ROUND * over / way / 3.0) as f32;
            let ramp = self.curve((1.0 / 3.0, slope(s.speed)), (2.0 / 3.0, 1.0 - slope(s.to)))?;
            let a = self.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, s.from as f32)?;
            a.InsertKeyFrameWithEasingFunction((over / (over + rest)) as f32, (s.from + way) as f32, &ramp)?;
            if rest > 0.0 {
                a.InsertKeyFrameWithEasingFunction(1.0, (s.from + way + ROUND * rest) as f32, &self.gfx.compositor.CreateLinearEasingFunction()?)?;
            }
            a.SetDuration(span(((over + rest) * 1000.0) as i64))?;
            v.StartAnimation(h!("RotationAngleInDegrees"), &a)
        };
        if let Err(e) = begin() {
            eprintln!("The record on the desktop stands still {e}");
        }
    }
    fn hold(&mut self, at: f64) {
        self.spin = Spin { since: Instant::now(), from: at.rem_euclid(360.0), speed: 0.0, to: 0.0 };
        self.stir();
        self.turn();
    }
    fn arm_angle(&self) -> f32 {
        if !self.playing || self.past.is_some() {
            return REST;
        }
        angle_at(if self.length > 1.0 { (self.at / self.length) as f32 } else { 0.3 })
    }
    fn steer(&mut self, to: f32, led: bool) {
        let (far, now) = ((to - self.angle).abs(), Instant::now());
        if !led && far < 1.0 && now < self.swings || far < 0.02 {
            return;
        }
        self.angle = to;
        self.stir();
        let begin = || -> Win<()> {
            let v: Visual = self.arm.cast()?;
            if led || far < 1.0 || self.still() {
                v.StopAnimation(h!("RotationAngleInDegrees"))?;
                return v.SetRotationAngleInDegrees(to - 90.0);
            }
            let a = self.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, to - 90.0, &self.soft()?)?;
            a.SetDuration(span(750))?;
            v.StartAnimation(h!("RotationAngleInDegrees"), &a)
        };
        let _ = begin();
        if !led && far >= 1.0 {
            self.swings = now + Duration::from_millis(750);
        }
    }
    /// Lifted off, its shadow falls further away.
    fn lift(&self, up: bool) {
        let to = if up { self.px(-3.0, 5.0) } else { self.px(-0.8, 1.6) };
        if let Ok(v) = self.shade.visual.cast() {
            self.glide(&v, h!("Offset"), None, to, (300, 0), self.soft());
        }
    }

    // The pictures.
    /// Everything in its place, for this many pixels.
    fn lay(&mut self) {
        let s = self.scale;
        let corner = self.px(self.mid - BOX / 2.0, MID.1 - BOX / 2.0);
        let middle = self.px(BOX / 2.0, BOX / 2.0);
        let inner = self.px(self.mid - DISC / 2.0, MID.1 - DISC / 2.0);
        let s_ = s;
        let mut put = || -> Win<()> {
            self.glow.SetOffset(self.px(self.mid - LIGHT / 2.0, MID.1 - LIGHT / 2.0))?;
            if let Some(s) = &mut self.stage {
                s.resize(self.scale)?;
                for v in [&s.light, &s.solid] {
                    v.SetOffset(Vector3 { X: (self.mid - LIGHT / 2.0) * s_, Y: (MID.1 - LIGHT / 2.0) * s_, Z: 0.0 })?;
                }
            }
            for l in [&self.base, &self.ring, &self.marks] {
                l.visual.SetOffset(corner)?;
            }
            self.plate.SetOffset(inner)?;
            self.shine.visual.SetOffset(inner)?;
            self.arm.SetOffset(corner)?;
            self.arm.SetCenterPoint(self.px(140.0, 16.0))?;
            self.arm.SetRotationAngleInDegrees(self.angle - 90.0)?;
            self.shade.visual.SetOffset(self.px(-0.8, 1.6))?;
            self.fan_box.SetOffset(self.px(self.mid, MID.1))?;
            for k in self.keys.iter().chain([&self.grip]) {
                k.visual.SetCenterPoint(self.px(KEY / 2.0, KEY / 2.0))?;
            }
            Ok(())
        };
        if let Err(e) = put() {
            eprintln!("The record on the desktop is not in place {e}");
        }
        let c = middle.X / s;
        let ring = |g: &Painter, y: f32, q: f32, w: f32, col: Color| g.stroke(rect(c - q - w / 2.0, y - q - w / 2.0, 2.0 * q + w, 2.0 * q + w), q + w / 2.0, w, col);
        let _ = self.base.paint(BOX, BOX, s, |g| {
            ring(g, c + 0.8, RING, 2.5, Color::WHITE.alpha(0.1));
            ring(g, c, RING, 2.5, Color::BLACK.alpha(0.24));
            ring(g, c, RING, 2.5, Color::WHITE.alpha(0.07));
        });
        let light = plot(s, sheen);
        let _ = self.shine.paint(DISC, DISC, s, |g| g.image(&light, rect(0.0, 0.0, DISC, DISC), 0.0, 1.0));
        let _ = self.shade.paint(BOX, BOX, s, |g| {
            let b = |x, y, w, h, q| g.fill(rect(x, y, w, h), q, Color::BLACK.alpha(0.16));
            b(135.9, 1.2, 8.2, 9.6, 2.8);
            b(137.9, 7.2, 4.2, 71.6, 2.0);
            b(135.9, 76.2, 8.2, 16.6, 2.6);
            g.circle(140.0, 16.0, 9.6, Color::BLACK.alpha(0.16));
        });
        self.draw_stick();
        self.ringed = -1.0;
        if self.song.is_some() {
            self.repaint();
            self.shine(0);
            self.draw_ring();
            self.draw_keys();
            self.words = None;
            let _ = self.talk.Children().and_then(|c| c.RemoveAll());
            self.write_words();
            self.hush();
            self.set_fan();
        }
    }
    fn draw_stick(&self) {
        let dark = 0.4 * self.tones[4].now;
        let _ = self.stick.paint(BOX, BOX, self.scale, |g| {
            let b = |x, y, w, h, q, col: u32, a: f32| g.fill(rect(x, y, w, h), q, rgb(col).mix(Color::BLACK, dark).alpha(a));
            b(136.75, 2.0, 6.5, 8.0, 2.0, 0x858689, 0.88);
            b(138.7, 8.0, 2.6, 70.0, 1.3, 0xcccdd2, 0.88);
            b(136.7, 77.0, 6.6, 15.0, 1.8, 0xa8a9ad, 0.88);
            b(136.7, 77.0, 6.6, 3.0, 1.4, 0xdbdce2, 0.88);
            b(143.0, 85.0, 4.4, 1.6, 0.8, 0xcccdd2, 0.88);
            b(139.3, 10.0, 0.7, 66.0, 0.3, 0xffffff, 0.48);
            b(139.2, 91.0, 1.6, 4.0, 0.8, 0xf2f3fa, 0.88);
            g.circle(140.0, 16.0, 8.4, rgb(0x212126).alpha(0.72));
            ring_at(g, 140.0, 16.0, 7.6, 0.8, Color::WHITE.alpha(0.22));
            g.circle(140.0, 16.0, 4.6, rgb(0xbdbec3));
            g.circle(140.0, 16.0, 1.5, Color::BLACK.alpha(0.5));
        });
    }
    /// The song that lies on the plate.
    fn shown(&self) -> Option<&Song> {
        self.past.as_ref().map(|p| &p.0[p.1]).or(self.song.as_ref())
    }
    fn moments(&self) -> Vec<f64> {
        let none = self.past.is_some() || self.length <= 1.0;
        self.song.as_ref().filter(|_| !none).and_then(|s| self.loved.get(&s.key())).cloned().unwrap_or_default()
    }
    fn paint_disc(&self, l: &Layer) {
        let shape = self.grooves.as_ref().filter(|_| self.past.is_none()).map(|g| shape_of(g));
        let grooves = cut(self.scale, shape.as_deref());
        let cover = self.shown().and_then(|s| self.covers.get(&(s.path.clone(), 256)));
        let c = DISC / 2.0;
        let done = l.paint(DISC, DISC, self.scale, |g| {
            ring_at(g, c, c, (RADIUS + LABEL) / 2.0, RADIUS - LABEL, Color::BLACK.alpha(0.27));
            g.image(&grooves, rect(0.0, 0.0, DISC, DISC), 0.0, 1.0);
            for t in self.moments() {
                let (x, y) = spot_at((t / self.length) as f32);
                for (q, a) in [(3.4, 0.1), (2.4, 0.18), (1.5, 0.5), (0.8, 1.0)] {
                    g.circle(c + x, c + y, q, rgb(0xffcc6b).alpha(a));
                }
            }
            match cover {
                Some(b) => g.image(b, rect(c - LABEL, c - LABEL, LABEL * 2.0, LABEL * 2.0), LABEL, 0.8),
                None => g.circle(c, c, LABEL, self.accent.alpha(0.8)),
            }
            ring_at(g, c, c, LABEL, 1.2, Color::BLACK.alpha(0.3));
            g.circle(c, c, 2.8, Color::BLACK.alpha(0.5));
        });
        if let Err(e) = done {
            eprintln!("Cannot draw the record on the desktop {e}");
        }
        let _ = l.visual.SetCenterPoint(self.px(c, c));
    }
    /// The same for the one in three dimensions.
    fn dress(&mut self) {
        let shape = self.grooves.as_ref().filter(|_| self.past.is_none()).map(|g| shape_of(g));
        let cover = self.shown().and_then(|s| self.covers.get(&(s.path.clone(), 256))).cloned();
        let kept = self.moments().iter().map(|t| spot_at((t / self.length) as f32)).collect();
        if let Some(s) = &mut self.stage {
            s.dress(&cut(self.scale * 1.5, shape.as_deref()), cover.as_deref(), kept);
        }
    }
    fn repaint(&mut self) {
        if self.stage.is_some() {
            self.dress();
            return self.draw_marks();
        }
        match &self.tray {
            Some(t) => self.paint_disc(&t.disc),
            None => self.put_disc(None),
        }
        self.draw_marks();
    }
    /// Another record: from above, while the old one slides away; or from the crate, so many units up or down.
    fn put_disc(&mut self, by: Option<f32>) {
        let calm = self.still();
        if let Some(s) = &mut self.stage {
            s.change(by, calm);
            self.dress();
            self.hold(0.0);
            return self.draw_marks();
        }
        let made = || -> Win<Tray> {
            let t = Tray { carrier: self.gfx.compositor.CreateContainerVisual()?, disc: self.gfx.layer()? };
            t.carrier.SetCenterPoint(self.px(DISC / 2.0, DISC / 2.0))?;
            t.carrier.Children()?.InsertAtTop(&t.disc.visual)?;
            self.plate.Children()?.InsertAtTop(&t.carrier)?;
            Ok(t)
        };
        let Ok(new) = made() else { return };
        self.paint_disc(&new.disc);
        let old = self.tray.replace(new);
        self.hold(0.0);
        let (new, zero) = (self.tray.as_ref().and_then(|t| t.carrier.cast::<Visual>().ok()), Vector3::default());
        let (Some(old), Some(new)) = (old, new) else { return };
        let Ok(v) = old.carrier.cast::<Visual>() else { return };
        let one = |k| Vector3 { X: k, Y: k, Z: 1.0 };
        let turn = || self.curve((0.4, 0.0), (0.2, 1.0));
        match by {
            None => {
                self.glide(&v, h!("Offset"), None, self.px(if self.left { -152.0 } else { 152.0 }, 0.0), (400, 140), turn());
                self.fade(&v, None, 0.0, 400, 140);
                self.glide(&new, h!("Offset"), Some(self.px(0.0, -26.0)), zero, (460, 420), self.soft());
                self.glide(&new, h!("Scale"), Some(one(1.12)), one(1.0), (460, 420), self.soft());
                self.fade(&new, Some(0.0), 1.0, 460, 420);
            }
            Some(by) => {
                self.fade(&v, None, 0.0, 170, 0);
                self.glide(&new, h!("Offset"), Some(self.px(0.0, by)), zero, (260, 0), self.soft());
                self.fade(&new, Some(0.0), 1.0, 260, 0);
            }
        }
        let plate = self.plate.clone();
        self.leave(&plate, v, if by.is_none() { 560 } else { 190 });
        self.draw_marks();
    }
    /// The moments that were kept, on the ring.
    fn draw_marks(&self) {
        let all = self.moments();
        let _ = self.marks.paint(BOX, BOX, self.scale, |g| {
            for (i, t) in all.iter().enumerate() {
                let (s, c) = ((t / self.length) as f32 * TAU).sin_cos();
                let (x, y, q) = (BOX / 2.0 + s * RING, BOX / 2.0 - c * RING, if self.hover == Some(Thing::Moment(i)) { 4.6 } else { 3.2 });
                g.circle(x, y, q + 0.7, Color::BLACK.alpha(0.27));
                g.circle(x, y, q - 0.1, rgb(0xffcc6b));
            }
        });
    }
    fn draw_ring(&mut self) {
        let part = match &self.hand {
            Some(Hand { moved: true, grip: Grip::Turns { to, .. }, .. }) => to / self.length,
            _ if self.past.is_some() || self.length <= 1.0 => 0.0,
            _ => self.at / self.length,
        } as f32;
        // Less than half a pixel nobody sees.
        if (part - self.ringed).abs() * TAU * RING * self.scale < 0.5 && (part > 0.0) == (self.ringed > 0.0) {
            return;
        }
        self.ringed = part;
        let col = self.tones[4].say().mix(self.accent, 0.75).alpha(0.8);
        let _ = self.ring.paint(BOX, BOX, self.scale, |g| {
            if part > 0.0 {
                g.arc(BOX / 2.0, BOX / 2.0, RING, part, 2.5, col);
            }
        });
    }
    /// The sign that it can be carried is at the other end of the keys.
    fn grip_at(&self) -> f32 {
        if self.left {
            self.keys_at() + KEY * 3.0
        } else {
            self.keys_at() - KEY
        }
    }
    fn keys_top(&self) -> f32 {
        if self.shown().is_some_and(|s| s.artist.is_empty()) {
            83.0
        } else {
            92.0
        }
    }
    fn draw_keys(&self) {
        let pause = self.playing && self.past.is_none();
        for (i, k) in self.keys.iter().enumerate() {
            let shape = if i == 1 && pause { 3 } else { i };
            let _ = k.paint(KEY, KEY, self.scale, |g| g.shape(SHAPES[shape], self.ink(self.tones[i + 1])));
            let _ = k.shadow(5.0 * self.scale, self.tones[i + 1].cast().alpha(0.6), self.scale);
            let _ = k.visual.SetOffset(self.px(self.keys_at() + i as f32 * KEY, self.keys_top()));
        }
        let tone = self.tones[if self.left { 3 } else { 1 }];
        let _ = self.grip.paint(KEY, KEY, self.scale, |g| g.icon("move", rect(0.0, 0.0, KEY, KEY).center(19.0, 19.0), self.ink(tone), false));
        let _ = self.grip.shadow(5.0 * self.scale, tone.cast().alpha(0.6), self.scale);
        let _ = self.grip.visual.SetOffset(self.px(self.grip_at(), self.keys_top()));
    }
    fn ink(&self, tone: Tone) -> Color {
        tone.say().mix(self.accent, 0.16)
    }
    /// A key gets larger under the pointer, and smaller when it is pressed.
    fn feel_keys(&self) {
        let pressed = self.hand.as_ref().and_then(|h| h.what);
        for (i, k) in self.keys.iter().enumerate() {
            let (over, down) = (self.hover == Some(Thing::Key(i)), pressed == Some(Thing::Key(i)));
            let Ok(v) = k.visual.cast::<Visual>() else { continue };
            let to = if down {
                0.9
            } else if over {
                1.14
            } else {
                1.0
            };
            self.glide(&v, h!("Scale"), None, Vector3 { X: to, Y: to, Z: 1.0 }, (250, 0), self.soft());
            self.fade(&v, None, if over { 1.0 } else { 0.86 }, 200, 0);
        }
        self.feel_grip();
    }

    /// The sign is there while somebody is near.
    fn feel_grip(&self) {
        let Ok(v) = self.grip.visual.cast::<Visual>() else { return };
        let carried = matches!(self.hand, Some(Hand { grip: Grip::Moves, .. }));
        let (over, near) = (self.hover == Some(Thing::Handle), self.near.is_some() || carried);
        let to = if carried {
            0.9
        } else if over {
            1.14
        } else {
            1.0
        };
        self.glide(&v, h!("Scale"), None, Vector3 { X: to, Y: to, Z: 1.0 }, (250, 0), self.soft());
        self.fade(
            &v,
            None,
            if !near {
                0.0
            } else if over || carried {
                1.0
            } else {
                0.7
            },
            240,
            0,
        );
    }

    // The light behind it.
    fn shine(&mut self, ms: i64) {
        if self.colours.is_empty() {
            let cover = self.song.as_ref().and_then(|s| self.covers.get(&(s.path.clone(), 256)));
            self.colours = colours(cover.map(|c| &**c), self.accent);
        }
        if self.stage.is_some() {
            return self.stir();
        }
        let (k, middle) = (LIGHT * self.scale / CELLS as f32, CELLS as f32 / 2.0);
        let make = || -> Win<Lit> {
            let all = self.gfx.compositor.CreateContainerVisual()?;
            let mut beams = vec![];
            for band in [None, Some(0), Some(1), Some(2), Some(3), Some(4)] {
                let mut px = Vec::with_capacity(CELLS * CELLS * 4);
                for (i, c) in wall(band, &self.colours).iter().enumerate() {
                    let x = (i % CELLS) as f32 / CELLS as f32 * LIGHT;
                    let x = if self.left { LIGHT - x } else { x };
                    let side = if self.away.1 { ((236.0 - x) / 70.0).clamp(0.0, 1.0) } else { 1.0 };
                    let soft = side * if self.away.0 { (((i / CELLS) as f32 / CELLS as f32 * LIGHT - 64.0) / 96.0).clamp(0.0, 1.0) } else { 1.0 };
                    let a = c[3] * soft * 255.0;
                    px.extend([(c[2] * a) as u8, (c[1] * a) as u8, (c[0] * a) as u8, a as u8]);
                }
                let (l, b) = (self.gfx.layer()?, Bitmap::new(CELLS as u32, CELLS as u32, px));
                let side = CELLS as f32;
                l.paint(side, side, 1.0, |g| g.image(&b, rect(0.0, 0.0, side, side), 0.0, 1.0))?;
                let v = &l.visual;
                v.SetCenterPoint(Vector3 { X: middle, Y: middle, Z: 0.0 })?;
                v.SetOffset(Vector3 { X: LIGHT * self.scale / 2.0 - middle, Y: LIGHT * self.scale / 2.0 - middle, Z: 0.0 })?;
                v.SetScale(Vector3 { X: k, Y: k, Z: 1.0 })?;
                all.Children()?.InsertAtTop(v)?;
                beams.push(l);
            }
            for b in &beams[1..] {
                b.visual.SetOpacity(0.0)?;
            }
            self.glow.Children()?.InsertAtTop(&all)?;
            Ok(Lit { all, beams })
        };
        let new = match make() {
            Ok(l) => l,
            Err(e) => return eprintln!("No light behind the record {e}"),
        };
        if let Ok(v) = new.all.cast::<Visual>() {
            self.fade(&v, Some(0.0), 1.0, ms.max(1), 0);
        }
        if let Some(v) = self.light.replace(new).and_then(|l| l.all.cast::<Visual>().ok()) {
            self.fade(&v, None, 0.0, ms.max(1), 0);
            let glow = self.glow.clone();
            self.leave(&glow, v, ms);
        }
    }
    /// How loud each band is: beats stand out, also when the song is quiet.
    pub fn dance(&mut self, bands: &[f32; BANDS]) {
        if self.still() {
            return;
        }
        self.beat.hear(bands);
        let k = LIGHT * self.scale / CELLS as f32 * (0.9 + 0.1 * self.beat.heat[0]);
        for (i, l) in self.light.iter().flat_map(|l| &l.beams[1..]).enumerate() {
            let _ = l.visual.SetOpacity(self.beat.heat[i]);
            if i == 0 {
                let _ = l.visual.SetScale(Vector3 { X: k, Y: k, Z: 1.0 });
            }
        }
    }
    fn dim(&self) {
        for v in self.light.iter().flat_map(|l| &l.beams[1..]).filter_map(|l| l.visual.cast::<Visual>().ok()) {
            self.fade(&v, None, 0.0, 700, 0);
        }
    }

    // The words.
    fn write(&mut self, title: String, artist: String) {
        if self.words.as_ref().is_some_and(|w| w.0 == title && w.1 == artist) {
            return;
        }
        let Ok(l) = self.gfx.layer() else { return };
        let top = if artist.is_empty() { 52.0 } else { 43.0 };
        let mut long = 0.0;
        let _ = l.paint(TALK, 46.0, self.scale, |g| long = g.measure(&title, 18.0, 600).max(g.measure(&artist, 13.0, 400)).min(TALK - 16.0));
        let _ = l.visual.SetOffset(self.px(if self.left { WIDE - TALK } else { 0.0 }, top));
        let room = rect(if self.left { WIDE - TALK + 8.0 } else { TALK - 8.0 - long }, top, long, if artist.is_empty() { 25.0 } else { 44.0 });
        let _ = self.talk.Children().and_then(|c| c.InsertAtTop(&l.visual));
        let ms = if self.saying.is_some() { 120 } else { 300 };
        if let Ok(v) = l.visual.cast::<Visual>() {
            self.fade(&v, Some(0.0), 1.0, ms, 0);
        }
        if let Some(v) = self.words.replace((title, artist, l, room)).and_then(|w| w.2.visual.cast::<Visual>().ok()) {
            self.fade(&v, None, 0.0, ms, 0);
            let talk = self.talk.clone();
            self.leave(&talk, v, ms);
        }
        self.tones[0].look(&self.shades, room, true);
        self.draw_words();
    }
    fn draw_words(&self) {
        let Some((title, artist, l, _)) = &self.words else { return };
        let ink = self.ink(self.tones[0]);
        let _ = l.paint(TALK, 46.0, self.scale, |g| {
            g.text(title, rect(8.0, 0.0, TALK - 16.0, 25.0), self.beside(title, style(18.0, 600, ink)));
            let s = style(13.0, 400, ink.alpha(0.88));
            let Some((name, counts)) = artist.split_once(HEART) else { return g.text(artist, rect(8.0, 25.0, TALK - 16.0, 19.0), self.beside(artist, s)) };
            // The heart has a colour of its own, so each part is written for itself.
            let parts = [(name.trim_end(), s), ("♥", TextStyle { color: rgb(shelf::RED), ..s }), (counts.trim_start(), s)];
            let mut wide = parts.map(|(t, _)| if t.is_empty() { 0.0 } else { g.measure(t, 13.0, 400) + 5.0 });
            wide[0] = wide[0].min(TALK - 16.0 - wide[1] - wide[2]).max(0.0);
            let mut x = if self.left { 8.0 } else { TALK - 3.0 - wide.iter().sum::<f32>() };
            for ((t, s), w) in parts.into_iter().zip(wide) {
                g.text(t, rect(x, 25.0, w, 19.0), s);
                x += w;
            }
        });
        let _ = l.shadow(6.0 * self.scale, self.tones[0].cast().alpha(0.75), self.scale);
    }
    fn write_words(&mut self) {
        let idea = match self.hover {
            Some(Thing::Idea(i)) => self.ideas.get(i).map(|(s, why)| (s.title.clone(), why.clone())),
            _ => None,
        };
        let (title, artist) = match (&self.saying, idea, self.shown()) {
            (Some(s), ..) => (s.0.clone(), String::new()),
            (_, Some(i), _) => i,
            (.., Some(s)) if self.fetches && self.past.is_none() => (s.title.clone(), "Fetching from YouTube…".into()),
            (.., Some(s)) if self.near.is_some() && self.past.is_none() && !self.counts.is_empty() => {
                (s.title.clone(), if s.artist.is_empty() { self.counts.clone() } else { format!("{}  ·  {}", s.artist, self.counts) })
            }
            (.., Some(s)) => (s.title.clone(), s.artist.clone()),
            _ => return,
        };
        self.write(title, artist);
    }
    fn say(&mut self, what: String, ms: Option<u64>) {
        self.saying = Some((what, ms.map(|ms| Instant::now() + Duration::from_millis(ms))));
        self.write_words();
    }
    /// Something was said to the player.
    pub(super) fn answer(&mut self, what: &str) {
        self.say(what.into(), Some(2600));
    }
    fn unsay(&mut self) {
        self.saying = None;
        self.write_words();
    }
    fn hush(&mut self) {
        let Some(v) = self.sung.take().and_then(|s| s.all.cast::<Visual>().ok()) else { return };
        self.fade(&v, None, 0.0, 280, 0);
        self.glide(&v, h!("Offset"), None, self.px(self.verse_x(), self.verse_top() - 14.0), (280, 0), self.soft());
        let lines = self.lines.clone();
        self.leave(&lines, v, 280);
    }
    fn verse_x(&self) -> f32 {
        if self.left {
            WIDE - 16.0 - VERSE.w
        } else {
            16.0
        }
    }
    fn verse_top(&self) -> f32 {
        self.keys_top() + 50.0
    }
    /// The line that is sung, each word when it comes.
    fn sing(&mut self) {
        let Some(all) = self.lyrics.clone().filter(|_| self.past.is_none() && self.song.is_some()) else { return self.hush() };
        let now = self.at + 0.25;
        let Some(i) = all.iter().rposition(|v| v.at <= now).filter(|i| !all[*i].words.is_empty()) else { return self.hush() };
        // How far each word has come.
        let parts: Vec<u8> = all[i].words.iter().map(|w| (((now - w.1) / 0.25).clamp(0.0, 1.0) * 8.0) as u8).collect();
        let fresh = self.sung.as_ref().is_none_or(|s| s.line != i);
        if fresh {
            self.hush();
            let (n, c) = (all[i].words.len() + 1, &self.gfx.compositor);
            let make = || -> Win<Sung> {
                let two = || -> Win<[Layer; 2]> { Ok([self.gfx.layer()?, self.gfx.layer()?]) };
                let s = Sung { line: i, all: c.CreateContainerVisual()?, words: two()?, bright: two()?, parts: vec![], boxes: vec![], tones: vec![Tone::default(); n] };
                for (k, cast) in [Color::BLACK, Color::WHITE].into_iter().enumerate() {
                    s.words[k].shadow(6.0 * self.scale, cast.alpha(0.8), self.scale)?;
                    s.bright[k].shadow(14.0 * self.scale, self.accent.alpha(0.8), 0.0)?;
                }
                for l in s.words.iter().chain(&s.bright) {
                    s.all.Children()?.InsertAtTop(&l.visual)?;
                }
                self.lines.Children()?.InsertAtTop(&s.all)?;
                Ok(s)
            };
            self.sung = make().ok();
        }
        if self.sung.as_ref().is_none_or(|s| s.parts == parts) {
            return;
        }
        if let Some(s) = &mut self.sung {
            s.parts = parts;
        }
        if fresh {
            self.place_sung();
        }
        self.draw_sung(fresh);
        if let (true, Some(v)) = (fresh, self.sung.as_ref().and_then(|s| s.all.cast::<Visual>().ok())) {
            let (x, y) = (self.verse_x(), self.verse_top());
            self.fade(&v, Some(0.0), 1.0, 340, 0);
            self.glide(&v, h!("Offset"), Some(self.px(x, y + 14.0)), self.px(x, y), (340, 0), self.soft());
        }
    }
    /// The words of the line, and those of the next one.
    fn lines_of(&self, i: usize) -> (Vec<String>, String) {
        let of = |i: usize| self.lyrics.as_ref().and_then(|l| l.get(i)).map(|v| v.words.iter().map(|w| w.0.clone()).collect::<Vec<_>>()).unwrap_or_default();
        (of(i), of(i + 1).join(" "))
    }
    /// Where its words are, and which colour each begins with.
    fn place_sung(&mut self) {
        let Some(mut s) = self.sung.take() else { return };
        let (words, next) = self.lines_of(s.line);
        let _ = s.words[0].paint(VERSE.w, VERSE.h, self.scale, |g| {
            let all: Vec<&str> = words.iter().map(String::as_str).collect();
            s.boxes = g.verse_boxes(&all, VERSE, 17.0, 600, Some(self.left));
            let y = s.boxes.last().map_or(0.0, |b| b.bottom()) + 3.0;
            let long = g.measure(&next, 13.0, 400).min(VERSE.w);
            s.boxes.push(rect(if self.left { 0.0 } else { VERSE.w - long }, y, long, if next.is_empty() { 0.0 } else { 19.0 }));
        });
        let (x, y) = (self.verse_x(), self.verse_top());
        for (t, b) in s.tones.iter_mut().zip(&s.boxes) {
            t.look(&self.shades, b.offset(x, y), true);
        }
        self.sung = Some(s);
    }
    /// `both`: also what does not change while it is sung.
    fn draw_sung(&self, both: bool) {
        let Some(s) = &self.sung else { return };
        let (words, next) = self.lines_of(s.line);
        // Each word is on both layers, as strong as it is dark or pale.
        for k in 0..2 {
            let much = |t: &Tone| if k == 1 { t.now } else { 1.0 - t.now };
            let col = Color::WHITE.mix(rgb(0x121216), k as f32);
            let row = |of: &dyn Fn(usize) -> Color| -> Vec<(&str, Color)> { words.iter().enumerate().map(|(i, w)| (w.as_str(), of(i))).collect() };
            if both {
                let _ = s.words[k].paint(VERSE.w, VERSE.h, self.scale, |g| {
                    let y = g.verse_at(&row(&|i| col.alpha(0.55 * much(&s.tones[i]))), VERSE, 17.0, 600, self.left) + 3.0;
                    let st = style(13.0, 400, col.alpha(0.65 * s.tones.last().map_or(0.0, much)));
                    g.text(&next, rect(0.0, y, VERSE.w, 19.0), self.beside(&next, st));
                });
            }
            let sung = col.mix(self.accent, 0.26);
            let _ = s.bright[k].paint(VERSE.w, VERSE.h, self.scale, |g| {
                g.verse_at(&row(&|i| sung.alpha(s.parts.get(i).map_or(0.0, |p| *p as f32 / 8.0) * much(&s.tones[i]))), VERSE, 17.0, 600, self.left);
            });
        }
    }

    // The songs that could come next, around the lower left of the record.
    fn place(&self, i: usize) -> (f32, f32) {
        let (s, c) = FAN[i].to_radians().sin_cos();
        (if self.left { -c } else { c } * 113.0, s * 113.0)
    }
    pub fn offer(&mut self, ideas: Vec<(Song, String)>) {
        self.ideas = ideas;
        self.ideas.truncate(FAN.len());
        let _ = self.fan_box.Children().and_then(|c| c.RemoveAll());
        (self.fan, self.open) = (vec![], false);
        for _ in &self.ideas {
            let Ok(l) = self.gfx.layer() else { continue };
            let _ = l.visual.SetOpacity(0.0);
            let _ = self.fan_box.Children().and_then(|c| c.InsertAtTop(&l.visual));
            self.fan.push(l);
        }
        self.draw_fan();
        self.set_fan();
    }
    fn draw_fan(&self) {
        for (l, (song, _)) in self.fan.iter().zip(&self.ideas) {
            let cover = self.covers.get(&(song.path.clone(), 72));
            let _ = l.paint(49.0, 49.0, self.scale, |g| {
                g.circle(24.5, 24.5, 24.5, Color::WHITE.alpha(0.13));
                g.circle(24.5, 24.5, 23.5, rgb(0x111111));
                match cover {
                    Some(b) => g.image(b, rect(10.0, 10.0, 29.0, 29.0), 14.5, 1.0),
                    None => g.circle(24.5, 24.5, 14.5, self.accent),
                }
            });
            let _ = l.visual.SetCenterPoint(self.px(24.5, 24.5));
            let _ = l.shadow(9.0 * self.scale, Color::BLACK.alpha(0.5), 3.0 * self.scale);
        }
    }
    fn set_fan(&mut self) {
        let moved = self.hand.as_ref().is_some_and(|h| h.moved);
        let open = self.near.is_some() && self.past.is_none() && !moved && !self.fan.is_empty();
        let turned = std::mem::replace(&mut self.open, open) != open;
        for (i, v) in self.fan.iter().enumerate().filter_map(|(i, l)| Some((i, l.visual.cast::<Visual>().ok()?))) {
            let (x, y) = if open { self.place(i) } else { (0.0, 0.0) };
            let k = if !open {
                0.5
            } else if self.hover == Some(Thing::Idea(i)) {
                1.12
            } else {
                1.0
            };
            let wait = if turned { i as i64 * 40 } else { 0 };
            self.glide(&v, h!("Offset"), None, self.px(x - 24.5, y - 24.5), (450, wait), self.soft());
            self.glide(&v, h!("Scale"), None, Vector3 { X: k, Y: k, Z: 1.0 }, (450, wait), self.soft());
            self.fade(&v, None, open as u8 as f32, 300, wait);
        }
        if let (true, Ok(v)) = (turned, self.lines.cast::<Visual>()) {
            // The words make room for them.
            let by = if self.left { 14.0 } else { -14.0 };
            self.glide(&v, h!("Offset"), None, self.px(if open { by } else { 0.0 }, 0.0), (450, 0), self.soft());
        }
        self.reach();
    }
    /// The window takes clicks only here.
    fn reach(&mut self) {
        let mut all = vec![];
        if self.song.is_some() {
            if self.open {
                all.extend((0..self.fan.len()).map(|i| self.place(i)).map(|(x, y)| [self.mid + x - 25.5, MID.1 + y - 25.5, 51.0, 51.0, 25.5]));
            }
            // The arm at rest, the ring, and the buttons.
            all.extend([
                [self.mid + 42.0, 8.0, 36.0, 102.0, 6.0],
                [self.mid - 70.0, MID.1 - 70.0, 140.0, 140.0, 70.0],
                [self.keys_at().min(self.grip_at()), self.keys_top(), KEY * 4.0, KEY, KEY / 2.0],
            ]);
        }
        let all: Vec<[f64; 5]> = all.into_iter().map(|b| b.map(|v| v as f64)).collect();
        if all != self.reached {
            self.reached = all.clone();
            self.out.push(Tell::Reach(all));
        }
    }

    // The crate: what was played before.
    fn flick(&mut self, by: i32) {
        let Some(song) = self.song.clone().filter(|_| self.hand.is_none()) else { return };
        let until = Instant::now() + Duration::from_secs(6);
        if let Some(p) = &mut self.past {
            match p.1 as i32 + by {
                to if to < 0 => return self.put_back(-16.0),
                to if to as usize >= p.0.len() => return,
                to => (p.1, p.2) = (to as usize, until),
            }
        } else {
            let all: Vec<Song> = self.crate_.iter().filter(|s| **s != song).cloned().collect();
            if by < 0 {
                return;
            }
            if all.is_empty() {
                return self.say("No other records yet".into(), Some(1400));
            }
            self.past = Some((all, 0, until));
            self.dim();
        }
        self.saying = None;
        self.put_disc(Some(if by > 0 { 16.0 } else { -16.0 }));
        self.settle();
    }
    fn put_back(&mut self, by: f32) {
        if self.past.take().is_some() {
            self.put_disc(Some(by));
            self.spin(self.playing);
            self.settle();
        }
    }
    /// All that depends on which record lies there.
    fn settle(&mut self) {
        self.write_words();
        self.draw_keys();
        self.set_fan();
        self.draw_ring();
        self.steer(self.arm_angle(), false);
        self.sing();
    }

    // What the player says.
    pub fn hear(&mut self, now: Now) {
        let (other, first) = (self.song != now.song, self.song.is_none());
        let looks = self.accent != now.accent;
        let went = self.playing != now.playing;
        let long = self.length != now.length;
        let same = |a: &Option<Rc<Vec<f32>>>, b: &Option<Rc<Vec<f32>>>| a.as_ref().map(Rc::as_ptr) == b.as_ref().map(Rc::as_ptr);
        let cuts = !same(&self.grooves, &now.grooves);
        let stills = std::mem::replace(&mut self.calm, now.calm) != now.calm;
        let fetches = std::mem::replace(&mut self.fetches, now.fetches) != now.fetches;
        let counts = std::mem::replace(&mut self.counts, now.counts.clone()) != now.counts;
        (self.playing, self.at, self.length) = (now.playing, now.at, now.length);
        (self.accent, self.grooves, self.lyrics) = (now.accent, now.grooves, now.lyrics);
        if looks || went || stills {
            self.stir();
        }
        if other {
            (self.song, self.past, self.click) = (now.song, None, None);
            self.colours.clear();
            let keep = self.crate_.iter().chain(&self.song).chain(self.ideas.iter().map(|i| &i.0)).map(|s| s.path.clone()).collect::<std::collections::HashSet<_>>();
            self.covers.retain(|k, _| keep.contains(&k.0));
            if let Some(v) = self.root.cast::<Visual>().ok().filter(|_| !self.asleep) {
                self.fade(&v, None, self.song.is_some() as u8 as f32, 600, 0);
            }
            if self.song.is_none() {
                return self.reach();
            }
            self.put_disc(None);
            self.shine(if first { 1 } else { 1400 });
            if self.playing {
                self.spin(true);
            }
            self.settle();
        } else if self.song.is_none() {
            return;
        } else if looks || cuts || long && !self.moments().is_empty() {
            self.repaint();
        }
        if (fetches || counts) && !other {
            self.write_words();
        }
        if looks && !other {
            self.colours.clear();
            self.shine(300);
            self.ringed = -1.0;
            self.draw_fan();
        }
        if stills || went {
            self.draw_keys();
            if !self.playing || self.calm {
                self.dim();
            }
            if let Ok(v) = self.glow.cast::<Visual>() {
                self.fade(&v, None, if self.playing { 1.0 } else { 0.45 }, 1600, 0);
            }
        }
        if !matches!(self.hand, Some(Hand { grip: Grip::Turns { .. } | Grip::Leads { .. }, .. })) {
            if self.past.is_none() {
                self.spin(self.playing);
            }
            self.steer(self.arm_angle(), false);
        }
        if self.seen {
            self.draw_ring();
            self.sing();
        }
    }
    /// The covers it has to show and does not have.
    pub fn wants(&self) -> Vec<(PathBuf, u32)> {
        let all = self.song.iter().chain(self.past.iter().map(|p| &p.0[p.1])).map(|s| (s.path.clone(), 256)).chain(self.ideas.iter().map(|i| (i.0.path.clone(), 72)));
        all.filter(|k| !self.covers.contains_key(k)).collect()
    }
    pub fn give(&mut self, path: PathBuf, side: u32, b: Rc<Bitmap>) {
        let (on, lies) = (self.song.as_ref().is_some_and(|s| s.path == path), self.shown().is_some_and(|s| s.path == path));
        self.covers.insert((path, side), b);
        if side == 72 {
            return self.draw_fan();
        }
        if lies {
            self.repaint();
        }
        if on {
            self.colours.clear();
            self.shine(1400);
        }
    }
    /// It has another cover now.
    pub fn forget(&mut self, path: &Path) {
        self.covers.retain(|k, _| k.0 != path);
    }
    pub fn set_seen(&mut self, seen: bool) {
        if seen != self.seen {
            self.stir();
        }
        self.seen = seen;
    }
    /// Somebody holds the record or its arm.
    pub fn held(&self) -> bool {
        self.hand.is_some()
    }
    pub fn seen(&self) -> bool {
        self.seen
    }
    pub fn told(&mut self) -> Vec<Tell> {
        std::mem::take(&mut self.out)
    }
    /// When it has something to do by itself.
    pub fn due(&self) -> Option<Instant> {
        let times = [self.saying.as_ref().and_then(|s| s.1), self.past.as_ref().map(|p| p.2), self.click.map(|c| c.1), self.near.flatten()];
        let times = times.into_iter().chain([self.turning().then(Instant::now)]);
        times.flatten().chain(self.leaving.iter().map(|l| l.2)).min()
    }
    /// `ripe`: the screen is ready for another picture.
    pub fn run(&mut self, ripe: bool) {
        let now = Instant::now();
        if ripe {
            self.film();
        }
        self.turn_tones();
        let gone = |t: Option<Instant>| t.is_some_and(|t| t <= now);
        self.leaving.retain(|(from, v, until)| {
            let stays = *until > now;
            if !stays {
                let _ = from.Children().and_then(|c| c.Remove(v));
            }
            stays
        });
        if gone(self.saying.as_ref().and_then(|s| s.1)) {
            self.unsay();
        }
        if gone(self.past.as_ref().map(|p| p.2)) {
            self.put_back(-16.0);
        }
        if gone(self.click.map(|c| c.1)) {
            self.click = None;
            self.play(!self.playing);
        }
        if gone(self.near.flatten()) {
            self.near = None;
            self.write_words();
            self.feel_grip();
            self.set_fan();
        }
    }

    // The hand.
    /// What is under a point of the window.
    fn thing(&self, x: f32, y: f32) -> Option<Thing> {
        let (dx, dy) = (x - self.mid, y - MID.1);
        if self.open {
            if let Some(i) = (0..self.fan.len()).find(|i| (dx - self.place(*i).0).hypot(dy - self.place(*i).1) <= 25.5) {
                return Some(Thing::Idea(i));
            }
        }
        let near = |t: &f64| {
            let (s, c) = ((t / self.length) as f32 * TAU).sin_cos();
            (dx - s * RING).hypot(dy + c * RING) <= 7.0
        };
        if let Some(i) = self.moments().iter().position(near) {
            return Some(Thing::Moment(i));
        }
        if self.past.is_none() && holds(self.arm_angle(), dx, dy) {
            return Some(Thing::Needle);
        }
        if dx.hypot(dy) <= RADIUS {
            return Some(Thing::Record);
        }
        if dx.hypot(dy) <= 70.0 || rect(self.grip_at(), self.keys_top(), KEY, KEY).contains(x, y) {
            return Some(Thing::Handle);
        }
        let key = rect(self.keys_at(), self.keys_top(), KEY * 3.0, KEY).contains(x, y);
        key.then(|| Thing::Key((((x - self.keys_at()) / KEY) as usize).min(2)))
    }
    fn point(&mut self, over: Option<Thing>) {
        if over == self.hover {
            return;
        }
        let was = std::mem::replace(&mut self.hover, over);
        let either = |of: fn(&Thing) -> bool| was.iter().chain(&over).any(of);
        if either(|t| matches!(t, Thing::Key(_))) {
            self.feel_keys();
        }
        if either(|t| matches!(t, Thing::Moment(_))) {
            self.draw_marks();
        }
        self.near = if over.is_some() { Some(None) } else { self.near.map(|_| Some(Instant::now() + Duration::from_millis(700))) };
        self.write_words();
        self.feel_grip();
        self.set_fan();
    }
    fn turned_to(&self, x: f32, y: f32) -> Option<f64> {
        let (dx, dy) = (x - self.mid, y - MID.1);
        (dx.hypot(dy) > 6.0).then(|| dy.atan2(dx).to_degrees() as f64)
    }
    fn seek(&mut self, to: f64) {
        self.at = to.clamp(0.0, (self.length - 0.5).max(0.0));
        self.out.push(Tell::Seek(self.at));
    }
    fn play(&mut self, on: bool) {
        self.playing = on;
        self.out.push(Tell::Play(on));
        self.spin(on);
        self.draw_keys();
        self.steer(self.arm_angle(), false);
        if !on {
            self.dim();
        }
    }
    fn down(&mut self, x: f32, y: f32) {
        let mut what = self.thing(x, y);
        let mut grip = Grip::None;
        if what == Some(Thing::Record) && self.past.is_none() {
            if let Some((at, _)) = self.click.take() {
                // The second click: the first one was not meant to pause.
                self.love(at);
                what = None;
            } else if self.length > 1.0 {
                let record = self.spin.at(Instant::now()).0;
                self.hold(record);
                grip = Grip::Turns { from: self.at, turned: 0.0, angle: self.turned_to(x, y), record, to: self.at };
            }
        } else if what == Some(Thing::Needle) && self.length > 1.0 {
            let angle = self.arm_angle();
            grip = Grip::Leads { resting: !self.playing, angle, off: angle - lead(x - self.mid, y - MID.1) };
        }
        if what == Some(Thing::Handle) {
            grip = Grip::Moves;
            self.out.push(Tell::Grab);
        }
        self.hand = Some(Hand { what, at: (x, y), moved: false, grip });
        self.feel_grip();
        if matches!(what, Some(Thing::Key(_))) {
            self.feel_keys();
        }
    }
    fn drag(&mut self, x: f32, y: f32) {
        let Some(mut h) = self.hand.take() else { return self.point(self.thing(x, y)) };
        let begins = !h.moved;
        if matches!(h.grip, Grip::Moves) {
            // The window goes with the hand, so the place in it says nothing once it moves.
            h.moved |= (x - h.at.0).hypot(y - h.at.1) >= 4.0;
            if h.moved {
                self.out.push(Tell::Carry);
            }
            let first = begins && h.moved;
            self.hand = Some(h);
            if first {
                self.set_fan();
            }
            return;
        }
        if begins && (x - h.at.0).hypot(y - h.at.1) < 4.0 {
            self.hand = Some(h);
            return;
        }
        h.moved = true;
        let mut said = None;
        let mut arm = None;
        match &mut h.grip {
            Grip::Leads { resting, angle, off } => {
                *angle = (lead(x - self.mid, y - MID.1) + *off).clamp(REST, angle_at(1.0));
                arm = Some(*angle);
                // It only starts the music and stops it. Turning the record is what leads to another place.
                said = match (on_record(*angle), *resting) {
                    (true, true) => Some("Play".into()),
                    (false, false) => Some("Pause".into()),
                    _ => None,
                };
                if said.is_none() && self.saying.is_some() {
                    self.unsay();
                }
            }
            Grip::Turns { from, turned, angle, record, to } => {
                let a = self.turned_to(x, y);
                if let (Some(a), Some(b)) = (a, *angle) {
                    *turned += (a - b + 180.0).rem_euclid(360.0) - 180.0;
                }
                *angle = a.or(*angle);
                let each = (self.length / 10.0).clamp(8.0, 90.0);
                // A finger that has reached an end does not have to come all the way back.
                *turned = turned.clamp(-*from / each * 360.0, ((self.length - 0.5 - *from) / each * 360.0).max(0.0));
                *to = *from + *turned / 360.0 * each;
                let (at, goal) = (*record + *turned, *to);
                self.hold(at);
                arm = Some(angle_at((goal / self.length) as f32));
                said = Some(format!("{} / {}", clock(goal), clock(self.length)));
            }
            Grip::Moves | Grip::None => (),
        }
        self.hand = Some(h);
        if let Some(a) = arm {
            if begins {
                self.lift(true);
            }
            self.steer(a, true);
            self.draw_ring();
        }
        if begins {
            self.set_fan();
        }
        if let Some(s) = said {
            self.say(s, None);
        }
    }
    fn up(&mut self, x: f32, y: f32, lost: bool) {
        let Some(h) = self.hand.take() else { return };
        if matches!(h.grip, Grip::Moves) {
            // Two clicks send it back.
            let again = !h.moved && !lost && self.tapped.is_some_and(|t| t.elapsed().as_millis() < 450);
            self.tapped = (!h.moved && !again).then(Instant::now);
            self.out.push(if again { Tell::Home } else { Tell::PutDown });
            self.feel_grip();
            return self.set_fan();
        }
        self.lift(false);
        self.feel_keys();
        if h.moved && !matches!(h.grip, Grip::None) {
            self.unsay();
        }
        let same = h.what.filter(|w| !lost && self.thing(x, y) == Some(*w));
        let past = self.past.as_ref().map(|p| p.0[p.1].path.clone());
        match (&h.grip, same) {
            // Taken away in the middle: the song stays where it was.
            _ if lost => (),
            (Grip::Turns { to, .. }, _) if h.moved => self.seek(*to),
            (Grip::Leads { angle, .. }, _) if h.moved => {
                let on = on_record(*angle);
                self.angle = *angle;
                if on != self.playing {
                    self.play(on);
                }
            }
            (_, Some(what)) => match (what, past) {
                (Thing::Key(0), Some(_)) => self.flick(1),
                (Thing::Key(2), Some(_)) => self.flick(-1),
                (Thing::Record | Thing::Key(1), Some(p)) => {
                    self.out.push(Tell::Song(p));
                    // It stays out until the song begins.
                    if let Some(p) = &mut self.past {
                        p.2 = Instant::now() + Duration::from_secs(6);
                    }
                }
                (Thing::Record, None) => self.click = Some((self.at, Instant::now() + Duration::from_millis(280))),
                (Thing::Needle | Thing::Key(1), None) => self.play(!self.playing),
                (Thing::Key(0), None) => self.out.push(Tell::Prev),
                (Thing::Key(_), None) => self.out.push(Tell::Next),
                (Thing::Moment(i), _) => {
                    self.seek(self.moments()[i]);
                    if !self.playing {
                        self.play(true);
                    }
                }
                (Thing::Idea(i), _) => self.out.push(Tell::Song(self.ideas[i].0.path.clone())),
                _ => (),
            },
            _ => (),
        }
        // Another click may come, so it turns on.
        if matches!(h.grip, Grip::Turns { .. }) && self.past.is_none() {
            self.spin(self.playing);
        }
        self.ringed = -1.0;
        self.draw_ring();
        self.steer(self.arm_angle(), false);
        self.set_fan();
        if !lost {
            self.point(self.thing(x, y));
        }
    }
    /// Remember this moment.
    fn love(&mut self, when: f64) {
        let Some(s) = &self.song else { return };
        let all = self.loved.entry(s.key()).or_default();
        if !all.iter().any(|t| (t - when).abs() < 1.0) {
            if all.len() >= 24 {
                all.remove(0);
            }
            all.push(when);
        }
        self.keep_loved();
        self.say(format!("♥ {}", clock(when)), Some(1400));
    }
    fn unlove(&mut self, i: usize) {
        let Some(s) = &self.song else { return };
        if let Some(all) = self.loved.get_mut(&s.key()).filter(|a| i < a.len()) {
            all.remove(i);
        }
        self.loved.retain(|_, a| !a.is_empty());
        self.hover = None;
        self.keep_loved();
    }
    fn keep_loved(&mut self) {
        let done = serde_json::to_vec(&self.loved).map_err(std::io::Error::other).and_then(|b| fs::write(&self.file, b));
        if let Err(e) = done {
            eprintln!("Cannot keep a moment {e}");
        }
        self.repaint();
    }
    /// What the pointer does, in units of the window.
    pub fn touch(&mut self, what: &str, x: f32, y: f32, by: i32) {
        if self.song.is_none() {
            return;
        }
        if let Some(s) = &mut self.stage {
            if what == "move" {
                s.point(x - self.mid, y - MID.1);
                s.moves = true;
            } else if what == "leave" {
                (s.lean_to, s.moves) = ((0.0, 0.0), true);
            }
        }
        match what {
            "move" => self.drag(x, y),
            "down" => self.down(x, y),
            "up" => self.up(x, y, false),
            "lost" => self.up(0.0, 0.0, true),
            "leave" if self.hand.is_none() => self.point(None),
            "right" => {
                if let Some(Thing::Moment(i)) = self.thing(x, y) {
                    self.unlove(i);
                }
            }
            "wheel" => {
                // Fine wheels send many small steps. Towards the hand is further back.
                self.wheel -= by;
                let steps = self.wheel / 120;
                self.wheel -= steps * 120;
                if steps != 0 {
                    self.flick(steps.signum());
                }
            }
            _ => (),
        }
    }
}
fn span(ms: i64) -> TimeSpan {
    TimeSpan { Duration: ms * 10_000 }
}
fn ring_at(g: &Painter, x: f32, y: f32, q: f32, w: f32, col: Color) {
    let r = q + w / 2.0;
    g.stroke(rect(x - r, y - r, 2.0 * r, 2.0 * r), r, w, col);
}

/// How long a song was listened to.
#[derive(Default)]
pub(super) struct Listened {
    at: f64,
    time: f64,
    kept: bool,
    done: bool,
    /// Seconds by the clock that nobody wrote down yet.
    pub(super) real: f64,
}

impl Player {
    pub(super) fn wants_desk(&self) -> bool {
        self.prefs.on("desk", true) && !self.desk_failed
    }
    /// How often to look where the other windows are.
    pub(super) fn looks(&self) -> Option<Duration> {
        // Of a window that moves it hears sooner.
        (self.wants_desk() || self.wants_quest() || self.wants_mini() || self.mini.is_some() || self.playing).then_some(if self.desk.as_ref().is_some_and(|d| d.turns()) {
            crate::QUICK
        } else {
            crate::LOOK
        })
    }
    pub(super) fn look(&mut self, target: &EventLoopWindowTarget<Action>) {
        // One that is tried out lies behind the others, and is to be seen in pictures.
        self.sight = quest::quiet() || remote::in_sight(self.window.hwnd());
        (self.power, self.rate) = (crate::power::now(), super::pulse::rate());
        self.look_quest();
        self.look_mini();
        if !self.wants_desk() {
            self.desk = None;
            return;
        }
        if self.desk.is_none() {
            let deep = self.prefs.on("deskDeep", true);
            // It takes a moment to get the graphics card, and nobody shall wait for that.
            if deep && !ready(&self.proxy) {
                return;
            }
            let how = (self.prefs.on("deskOver", false), self.prefs.on("deskHands", true));
            match Desk::new(target, how, self.put_at("deskAt"), |w| Disc::new(w.hwnd(), self.gfx.clone(), self.dir.join("loved.json"), deep)) {
                Ok(d) => self.desk = Some(d),
                Err(e) => {
                    eprintln!("No record on the desktop {e}");
                    self.desk_failed = true;
                    return;
                }
            }
            self.thought = None;
            self.fill_crate();
        }
        // The large window has the song already.
        let aside = self.sight && !self.window.is_minimized() && (self.full || self.window.is_maximized());
        if let Some(d) = &mut self.desk {
            d.aside = aside;
            if let Some(seen) = d.look() {
                d.view.set_seen(seen);
            }
            d.view.wake(&self.proxy);
        }
    }
    /// Where something on the desktop was put.
    pub(super) fn put_at(&self, name: &str) -> Option<(i32, i32)> {
        let v = self.prefs.all[name].as_array()?;
        Some((v.first()?.as_i64()? as i32, v.get(1)?.as_i64()? as i32))
    }
    pub(super) fn keep_at(&mut self, name: &str, at: Option<(i32, i32)>) {
        if self.put_at(name) != at {
            self.prefs.set(name, at.map_or(Value::Null, |(x, y)| json!([x, y])));
            self.fresh = true;
        }
    }
    /// The record goes back into its corner.
    pub(super) fn desk_home(&mut self) {
        if let Some(d) = &mut self.desk {
            d.go_home();
        }
        self.keep_at("deskAt", None);
        self.look_at = Instant::now();
    }
    pub(super) fn desk_changed(&mut self) {
        (self.desk, self.desk_failed) = (None, false);
        self.look_at = Instant::now();
    }
    /// Every which turn of the screen something moves by itself; 0 if nothing does. `live`: what moves with the sound.
    pub(super) fn turns(&self, live: bool) -> u32 {
        let deep = self.desk.as_ref().is_some_and(|d| d.view.lives()) || self.sight && self.inside.as_ref().is_some_and(|i| i.lives()) || self.chant_moves();
        if !live && !deep {
            return 0;
        }
        let usual = super::pulse::turns(self.rate, self.prefs.on("spares", true).then_some(self.power));
        // Without movement only the words go on.
        usual * if self.prefs.on("calm", false) && !deep { 3 } else { 1 }
    }
    /// Whether anybody sees the record there.
    pub(super) fn desk_seen(&self) -> bool {
        self.desk.as_ref().is_some_and(|d| d.view.seen())
    }
    pub(super) fn touch_desk(&mut self, what: &str, by: i32) {
        if let Some(d) = &mut self.desk {
            let ((x, y), k) = (desk::pointer(), d.scale() as f32);
            d.view.touch(what, x as f32 / k, y as f32 / k, by);
        }
    }
    /// Tell it what is on, and do what it says.
    pub(super) fn feed_desk(&mut self, ripe: bool) {
        // What it says may change what is on.
        for again in 0..2 {
            self.think();
            let Some(mut d) = self.desk.take() else { return };
            let (at, length) = self.sound.at();
            let lyrics = match &self.sheet {
                Sheet::Timed(v) => Some(v.clone()),
                _ => None,
            };
            let (song, accent, calm) = (self.track().map(Song::of), self.palette.accent, self.prefs.on("calm", false));
            let c = self.counts();
            let counts = [c.likes.map(|n| format!("{HEART} {}", facts::short(n))), c.plays.map(|n| format!("▶ {}", facts::short(n)))];
            let counts = counts.into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
            d.view.hear(Now { song, counts, playing: self.playing, fetches: self.fetches(), at, length, accent, calm, lyrics, grooves: self.grooves.clone() });
            for (path, side) in d.view.wants() {
                if let Some(b) = self.picture(&path, side) {
                    d.view.give(path, side, b);
                }
            }
            d.view.run(ripe && again == 0);
            let mut told = d.view.told();
            told.retain(|t| match t {
                Tell::Reach(all) => {
                    d.reach(all.clone());
                    false
                }
                _ => true,
            });
            self.desk = Some(d);
            if told.is_empty() {
                return;
            }
            for t in told {
                match t {
                    Tell::Play(on) => self.play(on),
                    Tell::Seek(to) => self.seek(to),
                    Tell::Prev => self.next(-1, false, None),
                    Tell::Next => self.next(1, false, None),
                    Tell::Song(p) => self.play_path(p),
                    Tell::Grab => drop(self.desk.as_mut().map(|d| d.grab())),
                    Tell::Carry => drop(self.desk.as_mut().map(|d| d.carry())),
                    Tell::PutDown => {
                        if let Some(at) = self.desk.as_mut().map(|d| d.put_down()) {
                            self.keep_at("deskAt", at);
                            self.look_at = Instant::now();
                        }
                    }
                    Tell::Home => self.desk_home(),
                    Tell::Reach(_) => (),
                }
            }
        }
    }
    /// What could come next, once for every song and queue.
    fn think(&mut self) {
        let now = (self.track().map(|t| t.path.clone()), self.files.len());
        if self.thought.as_ref() == Some(&now) {
            return;
        }
        self.thought = Some(now);
        let mut ideas: Vec<(Song, String)> = vec![];
        if let Some(on) = self.now.filter(|_| self.prefs.on("suggest", true)) {
            let queue: Vec<_> = self.files.iter().map(|t| (remote::id(&t.path), t.artist.clone())).collect();
            // Those that are about to come anyway, or were just heard, are no news.
            let row = self.on_shelf(self.from);
            let at = row.iter().position(|i| *i == on).unwrap_or(0);
            let near = row.iter().skip(at.saturating_sub(COMING / 2)).take(at.min(COMING / 2) + COMING + 1).copied();
            let wished = self.up_next.iter().filter_map(|p| self.files.iter().position(|t| t.path == *p));
            let soon: std::collections::HashSet<usize> = near.chain(wished).filter(|i| *i != on).collect();
            let some: Vec<usize> = (0..queue.len()).filter(|i| !soon.contains(i)).collect();
            let left: Vec<_> = some.iter().map(|i| queue[*i].clone()).collect();
            let at = some.iter().position(|i| *i == on).unwrap_or(0);
            for (i, why) in self.plays.choose(&left, at, suggest::now()).into_iter().map(|(i, why)| (some[i], why)) {
                let why = match why {
                    suggest::Why::After => "Often next".into(),
                    suggest::Why::Artist => "Same artist".into(),
                    suggest::Why::Forgotten(weeks) => format!("{weeks} weeks ago"),
                    suggest::Why::New => "Never played".into(),
                    suggest::Why::Queue => "One of yours".into(),
                };
                ideas.push((Song::of(&self.files[i]), why));
            }
            // So few songs are soon heard, and YouTube knows more that are like this one.
            if ideas.len() < FAN.len() && self.may_find.load(Relaxed) {
                self.ask_hints();
                let new = self.hints.1.iter().filter(|h| !self.files.iter().any(|t| crate::web::same(&t.path, h)));
                let more: Vec<_> = new.take(FAN.len() - ideas.len()).map(|p| (Song::of(&Track::new(p.clone())), "Goes well with this".to_owned())).collect();
                ideas.extend(more);
            }
        }
        let records = self.records();
        if let Some(d) = &mut self.desk {
            d.view.offer(ideas.clone());
            d.view.crate_ = records;
        }
        let ideas: Vec<_> = ideas.into_iter().map(|(s, why)| (s.path, why)).collect();
        if ideas != self.ideas {
            let first = self.ideas.is_empty();
            self.ideas = ideas;
            self.ideas_came = true;
            self.dirty = true;
            // They took some room from the list.
            if let Some(at) = self.now.filter(|_| first).and_then(|i| self.shown().iter().position(|n| *n == i)) {
                self.reveal(at);
            }
        }
    }
    /// Once for every song that is on.
    fn ask_hints(&mut self) {
        let Some(t) = self.track().filter(|t| self.hints.0.as_ref() != Some(&t.path)) else { return };
        let (path, name, tell) = (t.path.clone(), t.name(), self.proxy.clone());
        self.hints = (Some(path.clone()), vec![]);
        let id = crate::web::of(&path).filter(|w| w.0 == crate::web::YOUTUBE).map(|w| w.1.to_owned());
        thread::spawn(move || {
            // Who only looks for a song goes on sooner.
            thread::sleep(Duration::from_secs(2));
            let mut all = vec![];
            if let Err(e) = crate::music::station(&crate::music::Seed::Song(id, name), 1, &mut |some| all.extend(some)) {
                eprintln!("Nobody knows what goes well with it {e}");
            }
            let _ = tell.send_event(Action::Hints(path, all.iter().map(super::tune::path_of).collect()));
        });
    }
    pub(super) fn hints_came(&mut self, path: PathBuf, all: Vec<PathBuf>) {
        if self.hints.0.as_ref() == Some(&path) {
            self.hints.1 = all;
            self.thought = None;
        }
    }
    fn records(&self) -> Vec<Song> {
        let all = self.prefs.all["crate"].as_array();
        all.into_iter().flatten().filter_map(|p| self.files.iter().find(|t| p.as_str() == t.path.to_str())).map(Song::of).collect()
    }
    fn fill_crate(&mut self) {
        let all = self.records();
        if let Some(d) = &mut self.desk {
            d.view.crate_ = all;
        }
    }
    /// A song counts after half a minute, or half of it. Jumps are not listening.
    pub(super) fn listen(&mut self, at: f64, length: f64) {
        let step = at - std::mem::replace(&mut self.listened.at, at);
        if (0.0..2.0).contains(&step) {
            self.listened.time += step;
            self.heard_for(step / self.speed);
        }
        let Some(path) = self.track().map(|t| t.path.clone()) else { return };
        if self.listened.time > 8.0 && !std::mem::replace(&mut self.listened.kept, true) {
            let name = path.to_string_lossy().into_owned();
            let old = self.prefs.all["crate"].as_array().cloned().unwrap_or_default();
            let all: Vec<Value> = std::iter::once(Value::from(name.clone())).chain(old.into_iter().filter(|p| p.as_str() != Some(&name))).take(40).collect();
            self.prefs.set("crate", all);
            self.fill_crate();
            // It may end without a word.
            self.keep_place();
        }
        if length > 1.0 && self.listened.time >= (length / 2.0).min(30.0) && !std::mem::replace(&mut self.listened.done, true) && self.prefs.on("suggest", true) {
            self.plays.heard(&remote::id(&path), suggest::now());
            if let Err(e) = self.plays.save(&self.dir.join("plays.json")) {
                eprintln!("Cannot keep the counts {e}");
            }
        }
    }
    pub(super) fn forget_plays(&mut self) {
        self.plays = suggest::Plays::default();
        let _ = fs::remove_file(self.dir.join("plays.json"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_cover_lends_its_strongest_colour() {
        // Blue, green and red of each, as the pixels are stored.
        let cover = |all: [([u8; 3], usize); 2]| Bitmap::new(20, 20, all.iter().flat_map(|(c, n)| [c[0], c[1], c[2], 255].repeat(*n)).collect());
        let hue = main_hue(&cover([([200, 200, 200], 300), ([220, 60, 20], 100)])).unwrap();
        assert!((hue.hsl().0 - 228.0).abs() < 3.0 && hue.hsl().2 > 0.65, "{hue:?}");
        assert_eq!(main_hue(&cover([([200, 200, 200], 300), ([20, 22, 21], 100)])), None, "a grey one has none");
    }
    #[test]
    fn the_needle_follows_the_song() {
        // At the beginning it is at the edge, at the end beside the label, and at rest on neither.
        let far = |part| {
            let n = needle(angle_at(part));
            n.0.hypot(n.1)
        };
        assert!((far(0.0) - OUTER).abs() < 0.01 && (far(1.0) - (OUTER - PITCH * TURNS)).abs() < 0.01);
        assert!(on_record(angle_at(0.0)) && !on_record(REST) && angle_at(0.5) > angle_at(0.1));
        let n = needle(angle_at(0.4));
        assert!(holds(angle_at(0.4), n.0, n.1) && !holds(angle_at(0.4), n.0 + 30.0, n.1));
    }
    #[test]
    fn it_gathers_speed_and_runs_down() {
        let s = Spin { since: Instant::now(), from: 10.0, speed: 0.0, to: 1.0 };
        let at = |s: &Spin, t: f64| s.at(s.since + Duration::from_secs_f64(t));
        assert_eq!(at(&s, 0.0), (10.0, 0.0));
        assert!((at(&s, 1.3).0 - (10.0 + ROUND * 0.65)).abs() < 0.01 && (at(&s, 2.3).0 - at(&s, 1.3).0 - ROUND).abs() < 0.01);
        let half = at(&s, 0.65);
        let stop = Spin { since: s.since, from: half.0, speed: half.1, to: 0.0 };
        assert!((half.1 - 0.5).abs() < 1e-9 && at(&stop, 5.0).1 == 0.0 && at(&stop, 5.0).0 == at(&stop, 1.7).0);
    }
    #[test]
    fn its_pictures_are_not_empty() {
        let bright = |b: &Bitmap| b.bgra.chunks(4).map(|p| p[0] as u64).sum::<u64>();
        let of = |v: f32| bright(&cut(1.0, Some(&vec![v; 1008])));
        assert!(of(1.0) > of(0.0) && of(0.0) > 0, "loud grooves shine more");
        let s = plot(1.0, sheen);
        assert!(s.bgra.chunks(4).all(|p| p[0] <= p[3]) && bright(&s) > 0);
        let shape = shape_of(&(0..1008).map(|i| i as f32 / 1008.0).collect::<Vec<_>>());
        assert!(shape[0] == 0.0 && shape[1007] == 1.0);
        // A red cover on the left makes red light on the left.
        let px: Vec<u8> = (0..100 * 100).flat_map(|i| if i % 100 < 50 { [0, 0, 255, 255] } else { [255, 0, 0, 255] }).collect();
        let c = colours(Some(&Bitmap::new(100, 100, px)), Color::WHITE);
        assert!(c[LAMPS / 2][0] > c[LAMPS / 2][2] && c[0][2] > c[0][0]);
        // The deep notes light the wall below, the high ones that above, and it gets darker further away.
        let at = |w: &[[f32; 4]], x: usize, y: usize| w[y * CELLS + x][3];
        let (low, high, all) = (wall(Some(1), &c), wall(Some(4), &c), wall(None, &c));
        assert!(at(&low, 50, 72) > at(&high, 50, 72) && at(&high, 50, 27) > at(&low, 50, 27));
        assert!(at(&all, 72, 50) > at(&all, 80, 50) && at(&all, 80, 50) > at(&all, 90, 50) && at(&all, 99, 50) < 0.01);
    }
}
