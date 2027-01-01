//! The beat of a song: how fast it is at its beginning and at its end, and where its bars begin there. With that two
//! songs can be laid on each other like a disc jockey does it, and it says how lively a song is.
use std::f64::consts::TAU;

/// So many samples are one moment.
const MOMENT: usize = 512;
/// The parts that are looked at, in seconds: as much from the beginning, and as much before the end without the very
/// last of it, which often fades away.
const PART: f64 = 42.0;
const FADES: f64 = 7.0;
const BPM: (f64, f64) = (62.0, 186.0);

/// A steady beat: how many there are in a minute, a second where a bar begins, and how sure that is, from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beat {
    pub bpm: f64,
    pub bar: f64,
    pub sure: f32,
}
impl Beat {
    /// Seconds from one bar to the next.
    pub fn long(&self) -> f64 {
        240.0 / self.bpm.max(1.0)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beats {
    pub head: Beat,
    pub tail: Beat,
    /// How lively all of it is: much that begins, loudly.
    pub lively: f32,
}
pub const SIZE: usize = 32;
impl Beats {
    pub fn pack(&self) -> [u8; SIZE] {
        let all = [self.head.bpm, self.head.bar, self.head.sure as f64, self.tail.bpm, self.tail.bar, self.tail.sure as f64, self.lively as f64, 0.0];
        let mut out = [0; SIZE];
        out.chunks_mut(4).zip(all).for_each(|(o, v)| o.copy_from_slice(&(v as f32).to_le_bytes()));
        out
    }
    pub fn unpack(all: &[u8]) -> Option<Beats> {
        if all.len() != SIZE {
            return None;
        }
        let of = |i: usize| f32::from_le_bytes([0, 1, 2, 3].map(|k| all[i * 4 + k]));
        let beat = |i: usize| Beat { bpm: of(i) as f64, bar: of(i + 1) as f64, sure: of(i + 2) };
        Some(Beats { head: beat(0), tail: beat(3), lively: of(6) })
    }
}

/// Listens to a song and notes how much begins in each moment, and how much of it is low.
pub struct Listener {
    rate: f64,
    low: f32,
    mid: f32,
    sums: [f32; 3],
    many: usize,
    last: [f32; 3],
    /// What began, and what of it is drums and basses; and how loud it was.
    begins: Vec<(f32, f32)>,
    loud: f64,
}
impl Listener {
    pub fn new(rate: u32) -> Listener {
        Listener { rate: rate as f64, low: 0.0, mid: 0.0, sums: [0.0; 3], many: 0, last: [0.0; 3], begins: vec![], loud: 0.0 }
    }
    pub fn hear(&mut self, sound: &[[f32; 2]]) {
        let near = |hertz: f64| (1.0 - (-TAU * hertz / self.rate).exp()) as f32;
        let (slow, fast) = (near(150.0), near(2200.0));
        for s in sound {
            let s = (s[0] + s[1]) / 2.0;
            self.low += (s - self.low) * slow;
            self.mid += (s - self.mid) * fast;
            for (sum, v) in self.sums.iter_mut().zip([self.low, self.mid - self.low, s - self.mid]) {
                *sum += v * v;
            }
            self.many += 1;
            if self.many == MOMENT {
                self.loud += self.sums.iter().sum::<f32>() as f64;
                let now = self.sums.map(|v| (1.0 + 2e3 * v / MOMENT as f32).ln());
                let up: Vec<f32> = now.iter().zip(self.last).map(|(a, b)| (a - b).max(0.0)).collect();
                self.begins.push((up[0] * 1.2 + up[1] + up[2] * 0.9, up[0]));
                (self.last, self.sums, self.many) = (now, [0.0; 3], 0);
            }
        }
    }
    pub fn seconds(&self) -> f64 {
        self.begins.len() as f64 * self.step()
    }
    fn step(&self) -> f64 {
        MOMENT as f64 / self.rate
    }
    pub fn done(&self) -> Beats {
        let (n, step) = (self.begins.len(), self.step());
        if n < (12.0 / step) as usize {
            return Beats::default();
        }
        let part = (PART / step) as usize;
        // Silence before the song has no beat.
        let first = self.begins.iter().position(|b| b.0 > 0.5).unwrap_or(0).min(n / 2);
        let end = n - ((FADES / step) as usize).min(n / 6);
        let head = self.find(first, (first + part).min(n));
        let tail = self.find(end.saturating_sub(part), end);
        let many = self.begins.iter().map(|b| b.0 as f64).sum::<f64>() / self.seconds();
        let loud = (self.loud / (n * MOMENT) as f64).powf(0.25);
        Beats { head, tail, lively: (loud * (1.0 + many / 12.0)) as f32 }
    }
    /// The beat from one moment to another.
    fn find(&self, from: usize, to: usize) -> Beat {
        let (step, all) = (self.step(), &self.begins[from..to]);
        // What stands out from what is around it.
        let wide = (0.4 / step) as usize;
        let clean = |of: fn(&(f32, f32)) -> f32| -> Vec<f32> {
            let mut sums = vec![0.0f64];
            all.iter().for_each(|b| sums.push(sums[sums.len() - 1] + of(b) as f64));
            (0..all.len())
                .map(|i| {
                    let (a, b) = (i.saturating_sub(wide), (i + wide).min(all.len()));
                    (of(&all[i]) - ((sums[b] - sums[a]) / (b - a) as f64) as f32).max(0.0)
                })
                .collect()
        };
        let (most, low) = (clean(|b| b.0), clean(|b| b.1));
        let n = most.len();
        if n < (10.0 / step) as usize {
            return Beat::default();
        }
        let whole = most.iter().map(|v| (v * v) as f64).sum::<f64>().max(1e-9);
        // How alike it is to itself so many moments later, also between two of them.
        let later = |lag: f64| -> f64 {
            let (i, k) = (lag as usize, lag.fract() as f32);
            if i + 1 >= n {
                return 0.0;
            }
            (0..n - i - 1).map(|t| (most[t] * (most[t + i] * (1.0 - k) + most[t + i + 1] * k)) as f64).sum::<f64>() / whole * n as f64 / (n - i) as f64
        };
        // A beat comes again after one, two and four of them; most songs are neither very slow nor very fast.
        let like = |bpm: f64| {
            let lag = 60.0 / bpm / step;
            let usual = (-0.5 * ((bpm / 112.0).log2() / 0.75).powi(2)).exp();
            (later(lag) + 0.7 * later(lag * 2.0) + 0.6 * later(lag * 4.0)) * usual
        };
        let best = |all: &mut dyn Iterator<Item = f64>| all.map(|b| (b, like(b))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0.0, 0.0)).0;
        let rough = best(&mut (0..).map(|i| BPM.0 * 1.006f64.powi(i)).take_while(|b| *b < BPM.1));
        // Then exactly, by laying a grid on all of it: after forty seconds a small mistake is a large one.
        let grid = |bpm: f64, at: f64, of: &[f32], each: usize| -> f64 {
            let lag = 60.0 / bpm / step * each as f64;
            let many = ((n as f64 - at) / lag).floor().max(1.0);
            let near = |t: f64| {
                let i = t.round() as usize;
                let v = |i: usize| of.get(i).copied().unwrap_or(0.0);
                v(i) + 0.5 * (v(i.saturating_sub(1)) + v(i + 1))
            };
            (0..many as usize).map(|i| near(at + i as f64 * lag) as f64).sum::<f64>() / many
        };
        let mut found = ((rough, 0.0), 0.0, 0.0);
        // What sounds alike may also be two beats out of three, or something like that.
        for part in [1.0, 1.5, 2.0 / 3.0, 4.0 / 3.0, 0.75, 2.0, 0.5] {
            let near = rough * part;
            if near < BPM.0 || near > BPM.1 {
                continue;
            }
            let (mut exact, mut top) = ((near, 0.0), 0.0);
            for i in -50..=50 {
                let bpm = near * (1.0 + i as f64 * 0.0003);
                let lag = 60.0 / bpm / step;
                for p in 0..(lag as usize) {
                    let v = grid(bpm, p as f64, &most, 1);
                    if v > top {
                        (exact, top) = ((bpm, p as f64), v);
                    }
                }
            }
            let worth = top * (-0.5 * ((near / 112.0).log2() / 1.3).powi(2)).exp() * if part == 1.0 { 1.08 } else { 1.0 };
            if worth > found.2 {
                found = (exact, top, worth);
            }
        }
        let ((bpm, at), top, _) = found;
        let lag = 60.0 / bpm / step;
        // The first beat of a bar has the most bass, and there the chords change.
        let bar = (0..4).map(|k| (k, grid(bpm, at + k as f64 * lag, &low, 4))).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |b| b.0);
        let mean = most.iter().map(|v| *v as f64).sum::<f64>() / n as f64 * 2.0;
        // What is heard begins in the middle of its moment.
        let first = (from as f64 + at + bar as f64 * lag + 0.5) * step;
        let long = 240.0 / bpm;
        Beat { bpm, bar: if from == 0 || first < long * 2.0 { first % long } else { first }, sure: ((top / mean.max(1e-9) - 1.0) / 4.0).clamp(0.0, 1.0) as f32 }
    }
}

/// How one song goes over into another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meet {
    /// A second of the one that plays where a bar begins, and how long its bars are.
    pub bar: f64,
    pub long: f64,
    /// Where the next one begins, and how much faster it is played at first.
    pub from: f64,
    pub pace: f64,
    /// For how many seconds both are heard.
    pub over: f64,
}
/// Whether two songs can be laid on each other, and how.
pub fn meet(old: &Beat, new: &Beat) -> Option<Meet> {
    if old.sure < SURE || new.sure < SURE || old.bpm < 1.0 || new.bpm < 1.0 {
        return None;
    }
    // Twice as fast is the same beat.
    let mut pace = old.bpm / new.bpm;
    while pace > 1.42 {
        pace /= 2.0;
    }
    while pace < 0.71 {
        pace *= 2.0;
    }
    if (pace - 1.0).abs() > STRETCH {
        return None;
    }
    let bars = (8.0 / old.long()).round().max(2.0);
    Some(Meet { bar: old.bar, long: old.long(), from: new.bar, pace, over: bars * old.long() })
}
/// Less is no beat, and more than this is heard as another song.
const SURE: f32 = 0.45;
const STRETCH: f64 = 0.075;

#[cfg(test)]
mod tests {
    use super::*;
    /// Drums: a low one at the first beat of each bar, and something short at the others.
    fn drums(bpm: f64, first: f64, seconds: f64) -> Vec<[f32; 2]> {
        let rate = 48000.0;
        (0..(seconds * rate) as usize)
            .map(|i| {
                let t = i as f64 / rate - first;
                let beat = t * bpm / 60.0;
                let since = beat.fract() * 60.0 / bpm;
                let s = match t {
                    _ if t < 0.0 => 0.0,
                    _ if (beat as usize).is_multiple_of(4) => (TAU * 60.0 * since).sin() * (-since * 14.0).exp(),
                    _ => (TAU * 1900.0 * since).sin() * (-since * 60.0).exp() * 0.5,
                };
                [s as f32; 2]
            })
            .collect()
    }
    #[test]
    fn a_beat_is_found() {
        for (bpm, first) in [(96.0, 0.7), (128.0, 0.25), (84.5, 1.9)] {
            let mut l = Listener::new(48000);
            l.hear(&drums(bpm, first, 60.0));
            let b = l.done();
            assert!((b.head.bpm - bpm).abs() < 0.15 && (b.tail.bpm - bpm).abs() < 0.15, "{bpm} {b:?}");
            let off = |beat: &Beat| ((beat.bar - first) / beat.long()).rem_euclid(1.0);
            for o in [off(&b.head), off(&b.tail)] {
                assert!(o.min(1.0 - o) * 240.0 / bpm < 0.03, "{bpm} {o} {b:?}");
            }
            assert!(b.head.sure > SURE);
            assert_eq!(Beats::unpack(&b.pack()).unwrap().pack(), b.pack());
        }
    }
    #[test]
    fn only_songs_that_are_about_as_fast_meet() {
        let of = |bpm| Beat { bpm, bar: 1.0, sure: 0.9 };
        let m = meet(&of(120.0), &of(118.0)).unwrap();
        assert!((m.pace - 120.0 / 118.0).abs() < 1e-9 && m.over == 8.0);
        assert!((meet(&of(172.0), &of(87.0)).unwrap().pace - 172.0 / 174.0).abs() < 1e-9);
        assert!(meet(&of(120.0), &of(100.0)).is_none());
        assert!(meet(&of(120.0), &Beat { sure: 0.05, ..of(120.0) }).is_none());
    }
}
