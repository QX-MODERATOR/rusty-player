//! Listens for who sings: how loud the voice is, and with it the deep and the high notes.
use crate::heed;

pub fn ramp(d: f32, a: f32, b: f32) -> f32 {
    let d = ((d - a) / (b - a)).clamp(0.0, 1.0);
    d * d * (3.0 - 2.0 * d)
}

/// How loud something is, measured by itself: one half is as loud as usual in this song.
#[derive(Default)]
struct Gauge {
    usual: Option<f32>,
    /// By how much it usually goes up and down, in decibels.
    sway: f32,
    now: f32,
}
impl Gauge {
    fn hear(&mut self, power: f32, time: f32) -> f32 {
        let db = 10.0 * (power + 1e-9).log10();
        let mut loud = 0.0;
        if db > -55.0 {
            let usual = self.usual.get_or_insert_with(|| {
                self.sway = 5.0;
                db
            });
            let k = 1.0 - (-time / 6.0).exp();
            self.sway += ((db - *usual).abs() - self.sway) * k;
            *usual += (db - *usual) * k;
            loud = ramp((db - *usual) / self.sway.clamp(2.5, 9.0), -2.2, 2.2);
        }
        // It comes at once and goes slowly.
        let pace = if loud > self.now { 0.022 } else { 0.15 };
        self.now += (loud - self.now) * (1.0 - (-time / pace).exp());
        self.now
    }
}
/// What is heard of the voice, of the deep notes and of the high ones, 0 to 1.
#[derive(Default)]
pub struct Ear {
    all: [Gauge; 3],
}
impl Ear {
    pub fn hear(&mut self, seen: &[[f32; 2]], time: f32) -> [f32; 3] {
        const N: usize = 1024;
        let Some(last) = seen.len().checked_sub(N) else { return [0.0; 3] };
        // Who sings is in the middle, the same on both sides. The middle and the difference go through it together.
        let (mut re, mut im) = (vec![0.0; N], vec![0.0; N]);
        for (i, s) in seen[last..].iter().enumerate() {
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos();
            (re[i], im[i]) = ((s[0] + s[1]) * 0.5 * w, (s[0] - s[1]) * 0.5 * w);
        }
        heed::fft(&mut re, &mut im);
        let part = |from: usize, to: usize, voice: bool| -> f32 {
            (from..to)
                .map(|k| {
                    let (a, b, c, d) = (re[k], im[k], re[N - k], im[N - k]);
                    let mid = ((a + c).powi(2) + (b - d).powi(2)).sqrt() / 2.0;
                    let side = ((b + d).powi(2) + (c - a).powi(2)).sqrt() / 2.0;
                    if voice {
                        (mid - side).max(0.0).powi(2)
                    } else {
                        mid * mid + side * side
                    }
                })
                .sum::<f32>()
                / (N * N / 16) as f32
        };
        // A voice is between some 230 and 4000 vibrations a second.
        let powers = [part(5, 86, true), part(1, 4, false), part(86, 260, false)];
        std::array::from_fn(|i| self.all[i].hear(powers[i], time))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(hertz: f32, much: f32, sides: [f32; 2]) -> Vec<[f32; 2]> {
        (0..2048).map(|i| (i as f32 * hertz * std::f32::consts::TAU / 48000.0).sin() * much).map(|s| [s * sides[0], s * sides[1]]).collect()
    }
    fn last(ear: &mut Ear, s: &[[f32; 2]], times: usize) -> [f32; 3] {
        (0..times).map(|_| ear.hear(s, 0.012)).last().unwrap()
    }
    #[test]
    fn a_voice_is_heard_in_the_middle() {
        let mut ear = Ear::default();
        let usual = last(&mut ear, &tone(700.0, 0.1, [1.0; 2]), 400)[0];
        assert!((0.3..0.7).contains(&usual), "{usual}");
        // Louder, it is more; a deep note or something at one side is no voice.
        let loud = last(&mut ear, &tone(700.0, 0.5, [1.0; 2]), 12)[0];
        assert!(loud > 0.9, "{loud}");
        assert!(last(&mut ear, &tone(60.0, 0.5, [1.0; 2]), 60)[0] < 0.1);
        assert!(last(&mut ear, &tone(700.0, 0.5, [1.0, -1.0]), 60)[0] < 0.1);
        assert!(last(&mut ear, &[[0.0; 2]; 2048], 60)[0] < 0.01);
        assert_eq!(ear.hear(&[[0.0; 2]; 9], 0.01), [0.0; 3]);
    }
}
