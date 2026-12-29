//! The music out of the loudspeakers reaches the microphone too, often louder than who speaks. What Windows plays is
//! known, so it is learned how the room changes it, and that is taken away.
use crate::heed::fft;

/// Samples done at once.
pub const STEP: usize = 512;
const N: usize = STEP * 2;
/// So many steps the room, and headphones without a wire, may take: 0.38 seconds.
const PARTS: usize = 12;
type Bins = [[f32; N]; 2];

/// One learns quickly and may be wrong. The other one is used, and takes over what proves to be better.
type Room = Vec<Bins>;
pub struct Echo {
    quick: Room,
    sure: Room,
    /// What was played: the middle and the sides, by step, the newest at `at`.
    played: Vec<Bins>,
    last: [[f32; STEP]; 2],
    at: usize,
    turn: usize,
    /// How much was left by each of the two, and how much there was.
    left: [f32; 2],
    all: f32,
    better: u32,
    silent: usize,
}
const NONE: Bins = [[0.0; N]; 2];

impl Echo {
    pub fn new() -> Echo {
        let none = || vec![NONE; PARTS * 2];
        Echo { quick: none(), sure: none(), played: none(), last: [[0.0; STEP]; 2], at: 0, turn: 0, left: [0.0; 2], all: 0.0, better: 0, silent: PARTS }
    }
    /// What the microphone would hear of the music.
    fn guess(&self, room: &Room) -> [f32; STEP] {
        let [mut re, mut im] = NONE;
        for p in 0..PARTS {
            for c in 0..2 {
                let ([a, b], [x, y]) = (&room[p * 2 + c], &self.played[(self.at + p) % PARTS * 2 + c]);
                for k in 0..=STEP {
                    re[k] += a[k] * x[k] - b[k] * y[k];
                    im[k] += a[k] * y[k] + b[k] * x[k];
                }
            }
        }
        back(&mut re, &mut im);
        std::array::from_fn(|i| re[STEP + i])
    }
    /// `sound` from the microphone, and what was played at that time.
    pub fn run(&mut self, sound: &mut [f32; STEP], played: &[[f32; 2]; STEP]) {
        self.silent = if played.iter().any(|p| p[0].abs() + p[1].abs() > 1e-5) { 0 } else { self.silent + 1 };
        self.at = (self.at + PARTS - 1) % PARTS;
        for c in 0..2 {
            let new: [f32; STEP] = std::array::from_fn(|i| if c == 0 { (played[i][0] + played[i][1]) * 0.5 } else { (played[i][0] - played[i][1]) * 0.5 });
            let to = &mut self.played[self.at * 2 + c];
            to[0][..STEP].copy_from_slice(&self.last[c]);
            to[0][STEP..].copy_from_slice(&new);
            to[1].fill(0.0);
            self.last[c] = new;
            if self.silent <= PARTS {
                let [re, im] = to;
                fft(re, im);
            }
        }
        if self.silent > PARTS {
            return;
        }
        let (a, b) = (self.guess(&self.quick), self.guess(&self.sure));
        let quick: [f32; STEP] = std::array::from_fn(|i| sound[i] - a[i]);
        let mut sure: [f32; STEP] = std::array::from_fn(|i| sound[i] - b[i]);
        let power = |s: &[f32]| s.iter().map(|s| s * s).sum::<f32>();
        let was = power(sound);
        for (to, new) in self.left.iter_mut().chain([&mut self.all]).zip([power(&quick), power(&sure), was]) {
            *to += (new - *to) * 0.2;
        }
        self.better = if self.left[0] < 0.9 * self.left[1] && self.left[0] < self.all { self.better + 1 } else { 0 };
        if self.better >= 2 {
            self.sure.clone_from(&self.quick);
            (sure, self.left[1], self.better) = (quick, self.left[0], 0);
        } else if self.left[0] > 4.0 * self.left[1].max(1e-9) || self.left[0] > 2.0 * self.all {
            self.quick.clone_from(&self.sure);
            self.left[0] = self.left[1];
        }
        self.learn(&quick);
        // Rather all of it than something that was made up.
        if power(&sure) < was {
            *sound = sure;
        }
    }
    fn learn(&mut self, wrong: &[f32; STEP]) {
        let [mut re, mut im] = NONE;
        re[STEP..].copy_from_slice(wrong);
        fft(&mut re, &mut im);
        // Where much of the music arrives, more is learned.
        let mut share: [f32; PARTS * 2] = std::array::from_fn(|i| self.quick[i].iter().map(|v| v[..=STEP].iter().map(|v| v * v).sum::<f32>()).sum::<f32>().sqrt());
        let most = share.iter().sum::<f32>();
        for s in &mut share {
            *s = if most > 0.0 { 0.3 / (PARTS * 2) as f32 + 0.7 * *s / most } else { 1.0 / (PARTS * 2) as f32 };
        }
        let mut power = [0.0f32; STEP + 1];
        for p in 0..PARTS {
            for c in 0..2 {
                let ([x, y], by) = (&self.played[(self.at + p) % PARTS * 2 + c], share[p * 2 + c]);
                for (k, p) in power.iter_mut().enumerate() {
                    *p += (x[k] * x[k] + y[k] * y[k]) * by;
                }
            }
        }
        let floor = power.iter().sum::<f32>() / power.len() as f32 * 0.01 + 1e-7;
        for p in 0..PARTS {
            for c in 0..2 {
                let ([a, b], [x, y]) = (&mut self.quick[p * 2 + c], &self.played[(self.at + p) % PARTS * 2 + c]);
                let mu = 0.9 * share[p * 2 + c];
                for k in 0..=STEP {
                    let by = mu / (power[k] + floor);
                    a[k] += (re[k] * x[k] + im[k] * y[k]) * by;
                    b[k] += (im[k] * x[k] - re[k] * y[k]) * by;
                }
            }
        }
        // Each part is only as long as a step. One after the other is put right, as that takes the most time.
        for _ in 0..4 {
            let [a, b] = &mut self.quick[self.turn];
            back(a, b);
            a[STEP..].fill(0.0);
            b.fill(0.0);
            fft(a, b);
            self.turn = (self.turn + 1) % (PARTS * 2);
        }
    }
}
/// From the lower half of the bins to a sound; the upper half mirrors it.
fn back(re: &mut [f32; N], im: &mut [f32; N]) {
    for k in 1..STEP {
        (re[N - k], im[N - k]) = (re[k], -im[k]);
    }
    fft(im, re);
    re.iter_mut().for_each(|s| *s /= N as f32);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_music_is_taken_away_and_the_voice_stays() {
        let mut seed = 7u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
        };
        let played: Vec<[f32; 2]> = (0..STEP * 200).map(|_| [noise(), noise()]).collect();
        let room: Vec<[f32; 2]> = (0..900).map(|i| [noise(), noise()].map(|n| if i < 200 { 0.0 } else { n * (-(i as f32) / 300.0).exp() })).collect();
        let voice = |i: usize| if i > STEP * 180 { (i as f32 * 0.17).sin() * 0.2 } else { 0.0 };
        let mut e = Echo::new();
        let (mut before, mut after, mut wrong) = (0.0, 0.0, 0.0);
        for (n, p) in played.as_chunks::<STEP>().0.iter().enumerate() {
            let mut s: [f32; STEP] = std::array::from_fn(|i| {
                let t = n * STEP + i;
                room.iter().enumerate().take(t + 1).map(|(d, r)| r[0] * played[t - d][0] + r[1] * played[t - d][1]).sum::<f32>() + voice(t)
            });
            let was: f32 = s.iter().map(|s| s * s).sum();
            e.run(&mut s, p);
            if (120..180).contains(&n) {
                before += was;
                after += s.iter().map(|s| s * s).sum::<f32>();
            } else if n > 181 {
                wrong += s.iter().enumerate().map(|(i, s)| (s - voice(n * STEP + i)).powi(2)).sum::<f32>() / STEP as f32 / 18.0;
            }
        }
        assert!(before > after * 100.0, "{}", before / after);
        assert!(wrong < 0.004, "{wrong}");
        // Nothing is played: nothing is changed.
        let mut s = [0.1; STEP];
        (0..PARTS + 2).for_each(|_| e.run(&mut s.clone(), &[[0.0; 2]; STEP]));
        e.run(&mut s, &[[0.0; 2]; STEP]);
        assert!(s.iter().all(|s| *s == 0.1));
    }
}
