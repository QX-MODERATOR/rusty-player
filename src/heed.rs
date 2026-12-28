//! Lyrics are often timed for another recording: a video may begin with a scene, and then every line comes too early.
//! So a file is listened to once, and the lines are moved to where the sound of a voice begins. Nothing is moved
//! unless that place is much better than every other one.
use crate::scribe::{heard, Thin};
use std::{error::Error, path::Path};

/// How often a second, and samples looked at each time.
const PACE: usize = 20;
const HOP: usize = crate::scribe::RATE as usize / PACE;
const N: usize = 1024;
const BANDS: usize = 24;
/// The lines are moved by this much at most, in steps.
const WAY: i32 = 6 * PACE as i32;

/// The parts of a sound, in place. There have to be a power of two of them.
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (s, c) = (-std::f32::consts::PI * k as f32 / half as f32).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let b = a + half;
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        half *= 2;
    }
}
type Look = Vec<[f32; BANDS]>;
/// How loud each band is, in all of the sound and in its middle, where the voice is.
fn look(song: &Path) -> Result<[Look; 2], Box<dyn Error>> {
    let (mut left, mut right) = (vec![], vec![]);
    let mut thin: Option<[Thin; 2]> = None;
    heard(song, |rate, all| {
        let thin = thin.get_or_insert_with(|| [Thin::new(rate), Thin::new(rate)]);
        thin[0].add(all[0], &mut left);
        thin[1].add(all[all.len().min(2) - 1], &mut right);
    })?;
    let edge = |i: usize| 180.0 * (5000f32 / 180.0).powf(i as f32 / BANDS as f32);
    let each = crate::scribe::RATE as f32 / N as f32;
    let bins: Vec<(usize, usize)> = (0..BANDS).map(|i| ((edge(i) / each).ceil() as usize, (edge(i + 1).max(edge(i) + 16.0) / each).ceil() as usize)).collect();
    let (mut whole, mut middle) = (vec![], vec![]);
    let frames = left.len().min(right.len()).saturating_sub(N) / HOP;
    for f in 0..frames {
        let at = f * HOP;
        // What both sides share, and what they do not, looked at together.
        let part = |sign: f32| -> Vec<f32> {
            let one = |i: usize| (left[at + i] as f32 + sign * right[at + i] as f32) / 65536.0 * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (N - 1) as f32).cos());
            (0..N).map(one).collect()
        };
        let (mut re, mut im) = (part(1.0), part(-1.0));
        fft(&mut re, &mut im);
        let both = |k: usize| {
            let (a, b, c, d) = (re[k], im[k], re[N - k], im[N - k]);
            (((a + c) / 2.0).hypot((b - d) / 2.0), ((b + d) / 2.0).hypot((c - a) / 2.0))
        };
        let band = |of: &dyn Fn(usize) -> f32| std::array::from_fn(|i| ((bins[i].0..bins[i].1).map(of).sum::<f32>() / (bins[i].1 - bins[i].0) as f32 + 1e-3).ln());
        whole.push(band(&|k| both(k).0));
        middle.push(band(&|k| (both(k).0 - both(k).1).max(0.0)));
    }
    Ok([whole, middle])
}
/// Each with those around it.
fn smooth(a: &[f32], n: usize) -> Vec<f32> {
    (0..a.len()).map(|i| a[i.saturating_sub(n / 2)..(i + n / 2 + 1).min(a.len())].iter().sum::<f32>() / n as f32).collect()
}
/// Around 0, and as wide as any other.
fn even(mut a: Vec<f32>) -> Vec<f32> {
    let mean = a.iter().sum::<f32>() / a.len() as f32;
    let wide = (a.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / a.len() as f32).sqrt() + 1e-9;
    a.iter_mut().for_each(|v| *v = (*v - mean) / wide);
    a
}
/// The best way to move them in steps, and how much better it is than any other.
fn top(of: &[f32]) -> (i32, f32) {
    let best = (0..of.len()).max_by(|a, b| of[*a].total_cmp(&of[*b])).unwrap_or(0);
    let other = (0..of.len()).filter(|i| i.abs_diff(best) > 12).map(|i| of[i]).fold(f32::MIN, f32::max);
    (best as i32 - WAY, of[best] - other)
}
/// Where the lines belong if only the time they are sung counts, and if the moments they begin count as well.
fn places(f: &Look, lines: &[(f64, f64)]) -> [(i32, f32); 2] {
    let n = f.len();
    // Something new begins.
    let mut rise: Vec<f32> = (0..n).map(|i| if i < 2 || i + 1 >= n { 0.0 } else { (0..BANDS).map(|b| (f[i + 1][b] - f[i - 2.min(i)][b]).max(0.0)).sum::<f32>() / BANDS as f32 }).collect();
    rise = smooth(&rise, 3);
    let mut all = rise.clone();
    all.sort_by(f32::total_cmp);
    let most = all[(n - 1) * 99 / 100];
    let rise = even(rise.into_iter().map(|v| v.min(most)).collect());
    let voice = even(smooth(&f.iter().map(|b| b[6..20].iter().sum::<f32>() / 14.0).collect::<Vec<_>>(), 9));
    let step = |t: f64| (t * PACE as f64) as i32;
    let (mut begin, mut sung) = (vec![], vec![]);
    for way in -WAY..=WAY {
        let on: Vec<f32> = lines.iter().map(|l| step(l.0) + way).filter(|i| (0..n as i32).contains(i)).map(|i| rise[i as usize]).collect();
        begin.push(on.iter().sum::<f32>() / (on.len().max(1) as f32).sqrt());
        let mut mask = vec![0.0; n];
        for l in lines {
            let (from, to) = ((step(l.0) + way).clamp(0, n as i32) as usize, (step(l.1) + way).clamp(0, n as i32) as usize);
            mask[from..to.max(from)].fill(1.0);
        }
        sung.push(even(mask).iter().zip(&voice).map(|(m, v)| m * v).sum::<f32>() / n as f32);
    }
    let both: Vec<f32> = smooth(&begin, 5).iter().zip(&sung).map(|(b, s)| b + 40.0 * s).collect();
    [top(&sung.iter().map(|s| s * 40.0).collect::<Vec<_>>()), top(&both)]
}
/// How many seconds later the lines are sung than they say, if that is certain. They are when each begins and ends.
pub fn late(song: &Path, lines: &[(f64, f64)]) -> Result<f64, Box<dyn Error>> {
    if lines.len() < 9 {
        return Ok(0.0);
    }
    let [whole, middle] = look(song)?;
    if whole.len() < 40 * PACE {
        return Ok(0.0);
    }
    let ([sung, both], [voice, (way, sure)]) = (places(&whole, lines), places(&middle, lines));
    let agree = [sung.0, both.0, voice.0].iter().filter(|w| (**w - way).abs() <= PACE as i32 / 2).count();
    let good = sure >= 1.6 || sure >= 1.0 && agree >= 2;
    let late = way as f64 / PACE as f64;
    // Less than that nobody minds, and at the ends there may be a better place outside.
    Ok(if good && (0.8..=5.5).contains(&late.abs()) { late } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tone_is_found() {
        let mut re: Vec<f32> = (0..64).map(|i| (std::f32::consts::TAU * 5.0 * i as f32 / 64.0).cos()).collect();
        let mut im = vec![0.0; 64];
        fft(&mut re, &mut im);
        assert!((re[5] - 32.0).abs() < 0.01 && re[6].abs() < 0.01);
    }
    #[test]
    fn lines_go_where_the_voice_is() {
        // Sung now and then, 3 seconds later than it is written.
        let mut at = 5.0;
        let lines: Vec<(f64, f64)> = (0..20)
            .map(|i| {
                at += 5.0 + (i * 7 % 5) as f64;
                (at, at + 2.0 + (i * 3 % 4) as f64 * 0.5)
            })
            .collect();
        let loud = |i: usize| lines.iter().any(|l| (l.0 + 3.0..l.1 + 3.0).contains(&(i as f64 / PACE as f64 + 0.01)));
        let f: Look = (0..(at as usize + 20) * PACE).map(|i| [if loud(i) { -1.0 } else { -4.0 }; BANDS]).collect();
        let [sung, both] = places(&f, &lines);
        assert!((sung.0 - 60).abs() < 5 && (both.0 - 60).abs() < 5 && both.1 > 1.6, "{sung:?} {both:?}");
    }
    /// `RUSTY_SONGS` is a list of songs and their lyrics, as JSON.
    #[test]
    #[ignore = "listens to songs of its user"]
    fn songs_are_heard() {
        let all: Vec<(String, String)> = serde_json::from_slice(&std::fs::read(std::env::var("RUSTY_SONGS").unwrap()).unwrap()).unwrap();
        for (song, words) in all {
            let now = std::time::Instant::now();
            println!("{:?} {:?} {}", late(Path::new(&song), &crate::lyrics::spans(&std::fs::read_to_string(words).unwrap())).ok(), now.elapsed(), song);
        }
    }
}
