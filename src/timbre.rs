//! The equalizer: ten bands, an octave from each to the next, and what keeps a song from being cut off when some of
//! them are louder.
use std::f64::consts::TAU;

pub const BANDS: usize = 10;
pub const PITCHES: [f32; BANDS] = [31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// How far each goes up and down, in decibels.
pub const MOST: f32 = 12.0;
pub type Gains = [f32; BANDS];

const RATE: f64 = 48_000.0;
/// So wide is a band that two beside each other join.
const WIDE: f64 = 1.1;
/// Samples until the bands are moved a little further.
const STEP: usize = 240;
/// How much earlier the guard sees what comes, in samples.
const AHEAD: usize = 96;
/// Louder it does not get.
const TOP: f32 = 0.97;
/// So long it takes to come and go, in samples.
const COME: f32 = 2400.0;

/// A filter that makes the pitches around one louder or quieter.
#[derive(Clone, Copy)]
struct Bell {
    b: [f64; 3],
    a: [f64; 2],
}
impl Bell {
    fn new(pitch: f32, gain: f32) -> Bell {
        let (much, turn) = (10f64.powf(gain as f64 / 40.0), TAU * pitch as f64 / RATE);
        let (side, middle) = (turn.sin() / (2.0 * WIDE), -2.0 * turn.cos());
        let all = 1.0 + side / much;
        Bell { b: [(1.0 + side * much) / all, middle / all, (1.0 - side * much) / all], a: [middle / all, (1.0 - side / much) / all] }
    }
    /// How loud it lets a pitch through, in decibels.
    fn at(&self, pitch: f32) -> f32 {
        let (s, c) = (TAU * pitch as f64 / RATE).sin_cos();
        // The angle of the second sample.
        let (s2, c2) = (2.0 * s * c, 2.0 * c * c - 1.0);
        let power = |x: f64, y: f64, z: f64| (x + y * c + z * c2).powi(2) + (y * s + z * s2).powi(2);
        (10.0 * (power(self.b[0], self.b[1], self.b[2]) / power(1.0, self.a[0], self.a[1])).log10()) as f32
    }
}
/// All bands together.
#[derive(Clone, Copy)]
pub struct Shape([Bell; BANDS]);
impl Shape {
    /// Each band also lifts those beside it. That is taken off again, so that every pitch gets what its slider says.
    pub fn new(gains: &Gains) -> Shape {
        let mut own = *gains;
        let made = |own: &Gains| Shape(std::array::from_fn(|i| Bell::new(PITCHES[i], own[i])));
        let mut all = made(&own);
        if *gains != [0.0; BANDS] {
            for _ in 0..8 {
                let off: Gains = std::array::from_fn(|i| gains[i] - all.at(PITCHES[i]));
                own.iter_mut().zip(off).for_each(|(g, o)| *g = (*g + o * 0.8).clamp(-1.6 * MOST, 1.6 * MOST));
                all = made(&own);
            }
        }
        all
    }
    /// How much louder a pitch gets, in decibels.
    pub fn at(&self, pitch: f32) -> f32 {
        self.0.iter().map(|b| b.at(pitch)).sum()
    }
}
/// What makes a song as loud as it was before, so that only its colour changes.
fn level(shape: &Shape) -> f32 {
    // Of the deepest and the highest less is heard.
    const EAR: Gains = [0.3, 0.6, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.8, 0.4];
    let sum: f32 = PITCHES.iter().zip(EAR).map(|(p, e)| e * 10f32.powf(shape.at(*p) / 10.0)).sum();
    (EAR.iter().sum::<f32>() / sum).sqrt()
}

/// Turns the sound down just before it would get too loud, and slowly up again.
struct Guard {
    late: [[f32; 2]; AHEAD],
    at: usize,
    now: f32,
    goal: f32,
    fall: f32,
    hold: usize,
}
impl Guard {
    fn new() -> Guard {
        Guard { late: [[0.0; 2]; AHEAD], at: 0, now: 1.0, goal: 1.0, fall: 0.0, hold: 0 }
    }
    fn run(&mut self, s: [f32; 2]) -> [f32; 2] {
        let may = TOP / s[0].abs().max(s[1].abs()).max(TOP);
        if may < 1.0 && may <= self.goal {
            self.goal = may;
            self.fall = self.fall.max((self.now - may) / AHEAD as f32);
            self.hold = AHEAD;
        } else if may < self.now {
            // Not as loud as the one before, but it has to be waited for as well.
            self.hold = AHEAD;
        }
        if self.now > self.goal {
            self.now = (self.now - self.fall).max(self.goal);
        } else if self.hold == 0 {
            (self.goal, self.fall) = (1.0, 0.0);
            self.now += (1.0 - self.now) / 9600.0;
        }
        self.hold = self.hold.saturating_sub(1);
        if self.hold == 0 && self.now <= self.goal {
            self.goal = 1.0;
        }
        let out = std::mem::replace(&mut self.late[self.at], s);
        self.at = (self.at + 1) % AHEAD;
        out.map(|v| v * self.now)
    }
}

pub struct Timbre {
    goal: Gains,
    now: Gains,
    shape: Shape,
    level: f32,
    /// What each filter remembers, of both sides.
    kept: [[[f64; 2]; 2]; BANDS],
    guard: Guard,
    /// How much of it is heard, 0 to 1.
    part: f32,
    left: usize,
}
impl Timbre {
    pub fn new() -> Timbre {
        let flat = [0.0; BANDS];
        Timbre { goal: flat, now: flat, shape: Shape::new(&flat), level: 1.0, kept: [[[0.0; 2]; 2]; BANDS], guard: Guard::new(), part: 0.0, left: 0 }
    }
    pub fn set(&mut self, gains: Gains) {
        self.goal = gains.map(|g| if g.is_finite() { g.clamp(-MOST, MOST) } else { 0.0 });
    }
    /// Nothing is changed, not even by a bit.
    fn rests(&self) -> bool {
        self.goal == [0.0; BANDS] && self.now == self.goal
    }
    pub fn run(&mut self, all: &mut [[f32; 2]]) {
        if self.rests() && self.part == 0.0 {
            return;
        }
        for s in all {
            if self.left == 0 {
                self.left = STEP;
                self.turn();
            }
            self.left -= 1;
            let mut out = *s;
            for (bell, kept) in self.shape.0.iter().zip(&mut self.kept) {
                for (v, k) in out.iter_mut().zip(kept) {
                    let x = *v as f64;
                    let y = bell.b[0] * x + k[0];
                    *k = [bell.b[1] * x - bell.a[0] * y + k[1], bell.b[2] * x - bell.a[1] * y];
                    *v = y as f32;
                }
            }
            let out = self.guard.run(out.map(|v| v * self.level));
            self.part = (self.part + if self.rests() { -1.0 / COME } else { 1.0 / COME }).clamp(0.0, 1.0);
            *s = [s[0] + (out[0] - s[0]) * self.part, s[1] + (out[1] - s[1]) * self.part];
        }
        if self.rests() && self.part == 0.0 {
            // It begins anew the next time.
            (self.kept, self.guard, self.left) = ([[[0.0; 2]; 2]; BANDS], Guard::new(), 0);
        }
    }
    /// The bands a little nearer to where they are to be; at once, it would click.
    fn turn(&mut self) {
        for k in self.kept.iter_mut().flatten().flatten() {
            // Numbers this small are slow to count with.
            if k.abs() < 1e-18 {
                *k = 0.0;
            }
        }
        if self.now == self.goal {
            return;
        }
        for (now, goal) in self.now.iter_mut().zip(self.goal) {
            let far = goal - *now;
            *now = if far.abs() < 0.02 { goal } else { *now + far * 0.12 };
        }
        self.shape = Shape::new(&self.now);
        self.level = level(&self.shape);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(pitch: f32, much: f32, long: usize) -> Vec<[f32; 2]> {
        (0..long).map(|i| [(std::f32::consts::TAU * pitch * i as f32 / 48_000.0).sin() * much; 2]).collect()
    }
    fn heard(gains: Gains, mut all: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
        let mut t = Timbre::new();
        t.set(gains);
        all.chunks_mut(480).for_each(|c| t.run(c));
        all
    }
    fn loud(all: &[[f32; 2]]) -> f32 {
        let last = &all[all.len() - 24_000..];
        (last.iter().map(|s| s[0] * s[0]).sum::<f32>() / last.len() as f32 * 2.0).sqrt()
    }
    #[test]
    fn flat_changes_nothing() {
        let all = tone(440.0, 0.9, 9600);
        assert_eq!(heard([0.0; BANDS], all.clone()), all);
    }
    #[test]
    fn it_sounds_as_the_curve_says() {
        let gains = [6.0, 5.0, 3.0, 0.0, -2.0, -4.0, 0.0, 3.0, 5.0, 2.0];
        for pitch in [62.5, 200.0, 1000.0, 3000.0, 8000.0] {
            let by = 20.0 * (loud(&heard(gains, tone(pitch, 0.1, 96_000))) / 0.1).log10();
            let told = Shape::new(&gains).at(pitch) + 20.0 * level(&Shape::new(&gains)).log10();
            assert!((by - told).abs() < 0.15, "{pitch}: {by} and not {told}");
        }
    }
    #[test]
    fn every_pitch_gets_what_its_slider_says() {
        for gains in [[6.0, 6.0, 4.5, 2.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0], [-12.0, -8.0, 2.0, 4.0, 2.0, 0.0, 1.0, 2.5, 3.0, 1.0], [12.0; BANDS]] {
            let shape = Shape::new(&gains);
            for (p, g) in PITCHES.iter().zip(gains) {
                assert!((shape.at(*p) - g).abs() < 0.3, "{p}: {} and not {g}", shape.at(*p));
            }
        }
    }
    #[test]
    fn nothing_is_cut_off() {
        // As loud as can be, with all of the bass.
        let mut song = tone(50.0, 1.0, 96_000);
        song.iter_mut().zip(tone(3000.0, 0.4, 96_000)).enumerate().for_each(|(i, (a, b))| *a = if i / 9600 % 2 == 0 { a.map(|v| (v + b[0]).clamp(-1.0, 1.0)) } else { a.map(|v| v * 0.1) });
        let all = heard([12.0, 12.0, 8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], song);
        let top = all.iter().flatten().fold(0f32, |t, v| t.max(v.abs()));
        assert!(top <= 1.0, "{top}");
        // And no step is larger than sound makes it.
        let step = all.windows(2).fold(0f32, |t, w| t.max((w[1][0] - w[0][0]).abs()));
        assert!(step < 0.6, "{step}");
    }
    #[test]
    fn it_goes_again_without_a_click() {
        let mut t = Timbre::new();
        let mut all = tone(200.0, 0.3, 192_000);
        for (i, c) in all.chunks_mut(480).enumerate() {
            match i {
                50 => t.set([8.0; BANDS]),
                100 => t.set([-8.0, 8.0, -8.0, 8.0, -8.0, 8.0, -8.0, 8.0, -8.0, f32::NAN]),
                200 => t.set([0.0; BANDS]),
                _ => (),
            }
            t.run(c);
        }
        let step = all.windows(2).fold(0f32, |t, w| t.max((w[1][0] - w[0][0]).abs()));
        assert!(step < 0.03, "{step}");
        assert_eq!(all[191_000..], tone(200.0, 0.3, 192_000)[191_000..]);
    }
}
