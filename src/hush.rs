//! Makes the singing quiet. Who sings is almost always in the middle of a recording, the same on both sides, and most
//! instruments are not. So a sound is taken apart into its pitches, those that are the same on both sides are made
//! quiet where voices are, and the rest is put together again. Nothing is learned or downloaded for it.
use crate::heed::fft;

/// Samples looked at together, and after how many of them again.
const N: usize = 2048;
const HOP: usize = N / 4;
/// What is left of a voice.
const REST: f32 = 0.05;
/// So long it takes to come and go, in samples.
const COME: f32 = 12_000.0;

pub struct Hush {
    pub on: bool,
    /// How much of it is heard, 0 to 1.
    part: f32,
    /// The last sounds, and those being put together, both from the oldest on.
    old: Vec<[f32; 2]>,
    new: Vec<[f32; 2]>,
    at: usize,
    window: Vec<f32>,
    /// By how much each pitch is let through.
    gains: Vec<f32>,
    /// How different the sides are; a recording from one microphone has none.
    apart: f32,
    each: f32,
}
impl Hush {
    pub fn new(rate: f32) -> Hush {
        let window = (0..N).map(|i| (std::f32::consts::PI * (i as f32 + 0.5) / N as f32).sin()).collect();
        Hush { on: false, part: 0.0, old: vec![[0.0; 2]; N], new: vec![[0.0; 2]; N], at: 0, window, gains: vec![1.0; N / 2 + 1], apart: 0.0, each: rate / N as f32 }
    }
    /// Both sides are the same, so nothing can be told apart.
    pub fn flat(&self) -> bool {
        self.apart < 0.002
    }
    pub fn run(&mut self, all: &mut [[f32; 2]]) {
        if !self.on && self.part == 0.0 {
            return;
        }
        for s in all {
            self.old[N - HOP + self.at] = *s;
            let out = self.new[self.at];
            self.part = (self.part + if self.on { 1.0 / COME } else { -1.0 / COME }).clamp(0.0, 1.0);
            // The first ones are not whole yet.
            let k = self.part * self.part * (3.0 - 2.0 * self.part);
            *s = [s[0] + (out[0] - s[0]) * k, s[1] + (out[1] - s[1]) * k];
            self.at += 1;
            if self.at == HOP {
                self.at = 0;
                self.turn();
            }
        }
        if !self.on && self.part == 0.0 {
            // It begins with silence the next time.
            self.old.fill([0.0; 2]);
            self.new.fill([0.0; 2]);
            (self.at, self.apart) = (0, 0.0);
        }
    }
    fn turn(&mut self) {
        // Both sides at once: one is the real part, the other the imaginary.
        let mut re: Vec<f32> = self.old.iter().zip(&self.window).map(|(s, w)| s[0] * w).collect();
        let mut im: Vec<f32> = self.old.iter().zip(&self.window).map(|(s, w)| s[1] * w).collect();
        fft(&mut re, &mut im);
        let (mut all, mut sides) = (1e-9, 0.0);
        for k in 1..N / 2 {
            let m = N - k;
            let left = ((re[k] + re[m]) / 2.0, (im[k] - im[m]) / 2.0);
            let right = ((im[k] + im[m]) / 2.0, (re[m] - re[k]) / 2.0);
            let loud = left.0 * left.0 + left.1 * left.1 + right.0 * right.0 + right.1 * right.1;
            let away = (left.0 - right.0).powi(2) + (left.1 - right.1).powi(2);
            let pitch = k as f32 * self.each;
            // Bass and drums are in the middle too, but below; the air of a recording is above.
            let here = ((pitch - 110.0) / 70.0).clamp(0.0, 1.0) * ((11_000.0 - pitch) / 3000.0).clamp(0.0, 1.0);
            if here > 0.0 {
                all += loud;
                sides += away;
            }
            // 1 where both sides are the same.
            let same = 1.0 - (away / (loud + 1e-12) / 0.7).clamp(0.0, 1.0);
            let to = 1.0 - (1.0 - REST) * here * (same * 1.6).min(1.0);
            // Quickly down, slowly up, or it sounds like water.
            let g = &mut self.gains[k];
            *g += (to - *g) * if to < *g { 0.6 } else { 0.25 };
        }
        // Silence says nothing about a recording. It counts as one from one microphone until the sides differ.
        if all > 1e-2 {
            self.apart += (sides / all - self.apart) * if sides / all < self.apart { 0.06 } else { 0.4 };
        }
        // Rather all of a song than nothing of it.
        let flat = ((self.apart - 0.001) / 0.003).clamp(0.0, 1.0);
        for (k, gain) in self.gains.iter().enumerate().take(N / 2).skip(1) {
            let g = 1.0 + (gain - 1.0) * flat;
            for i in [k, N - k] {
                re[i] *= g;
                im[i] *= g;
            }
        }
        // Back again: the same with the parts exchanged.
        fft(&mut im, &mut re);
        self.new.copy_within(HOP.., 0);
        self.new[N - HOP..].fill([0.0; 2]);
        for (i, s) in self.new.iter_mut().enumerate() {
            let w = self.window[i] / (2 * N) as f32;
            *s = [s[0] + re[i] * w, s[1] + im[i] * w];
        }
        self.old.copy_within(HOP.., 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(pitch: f32, i: usize) -> f32 {
        (std::f32::consts::TAU * pitch * i as f32 / 48_000.0).sin() * 0.2
    }
    /// How loud a pitch is in the last half second.
    fn loud(all: &[[f32; 2]], side: usize, pitch: f32) -> f32 {
        let from = all.len() - 24_000;
        let (mut a, mut b) = (0.0, 0.0);
        for (i, s) in all[from..].iter().enumerate() {
            let x = std::f32::consts::TAU * pitch * i as f32 / 48_000.0;
            (a, b) = (a + s[side] * x.sin(), b + s[side] * x.cos());
        }
        a.hypot(b) / 12_000.0
    }
    fn heard(on: bool, song: impl Fn(usize) -> [f32; 2]) -> (Vec<[f32; 2]>, Hush) {
        let mut h = Hush::new(48_000.0);
        h.on = on;
        let mut all: Vec<[f32; 2]> = (0..96_000).map(song).collect();
        all.chunks_mut(480).for_each(|c| h.run(c));
        (all, h)
    }
    #[test]
    fn the_middle_goes_and_the_sides_stay() {
        // A voice in the middle, a guitar left, a piano right, and a bass in the middle.
        let song = |i| [tone(500.0, i) + tone(1300.0, i) + tone(60.0, i), tone(500.0, i) + tone(2100.0, i) + tone(60.0, i)];
        let (all, h) = heard(true, song);
        assert!(!h.flat());
        for side in 0..2 {
            assert!(loud(&all, side, 500.0) < 0.02, "the voice is still there {}", loud(&all, side, 500.0));
            assert!(loud(&all, side, 60.0) > 0.18, "the bass went {}", loud(&all, side, 60.0));
        }
        assert!(loud(&all, 0, 1300.0) > 0.18 && loud(&all, 1, 2100.0) > 0.18);
        assert!(loud(&all, 1, 1300.0) < 0.01, "left stays left");
    }
    #[test]
    fn one_microphone_is_left_alone() {
        let (all, h) = heard(true, |i| [tone(500.0, i); 2]);
        assert!(h.flat() && loud(&all, 0, 500.0) > 0.17, "{}", loud(&all, 0, 500.0));
    }
    #[test]
    fn switched_off_it_changes_nothing() {
        let (all, _) = heard(false, |i| [tone(500.0, i), 0.0]);
        assert!(all.iter().enumerate().all(|(i, s)| *s == [tone(500.0, i), 0.0]));
    }
}
