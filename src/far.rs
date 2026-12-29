//! The same music for a phone. It gets the sound a moment before it is to be heard, with the time for it, so that
//! both are heard together. The PC waits that long as well: what waits is kept in a line.
use std::{
    collections::VecDeque,
    sync::{
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc, OnceLock, Weak,
    },
    time::Instant,
};

type Pair = [f32; 2];
const RATE: f64 = 48_000.0;
/// So many samples the phone knows before they are heard: 0.4 seconds, for a Wi-Fi that stumbles.
pub const LATE: usize = 19_200;
/// Somebody who does not take what comes for two seconds is not there any more.
const HELD: usize = 200;
/// Milliseconds, by the clock that all times for the phone are in.
pub fn clock(at: Instant) -> f64 {
    static FIRST: OnceLock<Instant> = OnceLock::new();
    let first = *FIRST.get_or_init(Instant::now);
    at.saturating_duration_since(first).as_secs_f64() * 1000.0
}
pub type Bytes = Arc<Vec<u8>>;
/// How many samples, when the first of them is heard, and they themselves.
pub fn pack(all: impl ExactSizeIterator<Item = Pair>, at: f64) -> Bytes {
    let mut b = Vec::with_capacity(12 + all.len() * 4);
    b.extend((all.len() as u32).to_le_bytes());
    b.extend(at.to_le_bytes());
    all.for_each(|p| p.iter().for_each(|s| b.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())));
    b.into()
}
/// What was sent and not yet heard is not to be heard.
fn stop() -> Bytes {
    pack(std::iter::empty(), -1.0)
}

/// What a phone gets. It counts as there until this is dropped.
pub struct Guest {
    pub from: Receiver<Bytes>,
    _there: Arc<()>,
}
pub struct Far {
    guests: Vec<(SyncSender<Bytes>, Weak<()>)>,
    /// Whether the PC is heard as well, and how much just now.
    pub here: bool,
    part: f32,
    /// What waits. The phone may have a part of it already.
    pub line: VecDeque<Pair>,
    /// The phone has to be told all of the line again.
    again: bool,
    /// When the next sample is heard here.
    pub when: Instant,
}
impl Far {
    pub fn new() -> Far {
        Far { guests: vec![], here: true, part: 1.0, line: VecDeque::new(), again: false, when: Instant::now() }
    }
    pub fn join(&mut self) -> Guest {
        let ((to, from), there) = (sync_channel(HELD), Arc::new(()));
        self.guests.push((to, Arc::downgrade(&there)));
        self.again = true;
        Guest { from, _there: there }
    }
    pub fn part(&mut self) {
        self.guests.clear();
        self.here = true;
    }
    pub fn guests(&self) -> usize {
        self.guests.iter().filter(|g| g.1.strong_count() > 0).count()
    }
    fn tell(&mut self, b: Bytes) {
        self.guests.retain(|g| g.0.try_send(b.clone()).is_ok());
    }
    /// Another song, or another place in it.
    pub fn cut(&mut self) {
        self.line.clear();
        self.rest();
    }
    /// It is paused. What waits goes on later, and is told again then.
    pub fn rest(&mut self) {
        self.tell(stop());
        self.again = true;
    }
    /// How many new samples are needed so that `n` can be heard, or none if it is only as many as that.
    pub fn wants(&self, n: usize) -> Option<usize> {
        let late = if self.guests.is_empty() { 0 } else { LATE };
        (late > 0 || !self.line.is_empty()).then(|| (n + late).saturating_sub(self.line.len()))
    }
    pub fn push(&mut self, new: &[Pair]) {
        let at = |i: usize| clock(self.when) + i as f64 / RATE * 1000.0;
        let from = at(self.line.len());
        if std::mem::take(&mut self.again) && !self.line.is_empty() {
            let old = pack(self.line.iter().copied(), at(0));
            self.tell(old);
        }
        self.line.extend(new);
        if !new.is_empty() && !self.guests.is_empty() {
            self.tell(pack(new.iter().copied(), from));
        }
    }
    /// What is heard here now.
    pub fn pull(&mut self, out: &mut [Pair]) {
        let n = out.len().min(self.line.len());
        for (o, s) in out.iter_mut().zip(self.line.drain(..n)) {
            *o = s;
        }
        out[n..].fill([0.0; 2]);
    }
    /// The PC comes and goes without a click.
    pub fn mute(&mut self, out: &mut [Pair]) {
        let goal = self.here as u8 as f32;
        if self.part == 1.0 && goal == 1.0 {
            return;
        }
        for o in out {
            self.part += (goal - self.part).clamp(-0.001, 0.001);
            *o = o.map(|s| s * self.part);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(b: &Bytes) -> (usize, f64, Vec<i16>) {
        let (n, at) = (u32::from_le_bytes(b[..4].try_into().unwrap()), f64::from_le_bytes(b[4..12].try_into().unwrap()));
        (n as usize, at, b[12..].as_chunks::<4>().0.iter().map(|s| i16::from_le_bytes([s[0], s[1]])).collect())
    }
    #[test]
    fn both_hear_the_same_at_the_same_time() {
        clock(Instant::now());
        let mut f = Far::new();
        assert_eq!(f.wants(480), None);
        let to = f.join();
        let mut next = 0;
        let mut heard = vec![];
        for _ in 0..25 {
            let n = f.wants(480).unwrap();
            let new: Vec<Pair> = (next..next + n).map(|i| [i as f32 / 32767.0; 2]).collect();
            next += n;
            f.push(&new);
            let mut out = [[0.0; 2]; 480];
            f.pull(&mut out);
            heard.push((clock(f.when), (out[0][0] * 32767.0).round() as f64));
            f.when += std::time::Duration::from_millis(10);
        }
        assert_eq!(f.line.len(), LATE);
        // The time of a sample is the same for both.
        let start = heard[0].0;
        assert!(heard.iter().all(|(t, s)| (t - start - s / 48.0).abs() < 0.01));
        for b in to.from.try_iter() {
            let (n, at, all) = read(&b);
            assert!(n == all.len() && (at - start - all[0] as f64 / 48.0).abs() < 0.05, "{at} {}", all[0]);
        }
        // Paused, and on again: what waits comes once more.
        f.rest();
        f.push(&[]);
        let all: Vec<_> = to.from.try_iter().map(|b| read(&b)).collect();
        assert!(all[0].0 == 0 && all[0].1 < 0.0 && all[1].0 == LATE);
        // Nobody is there: the line runs out.
        drop(to);
        f.cut();
        assert!(f.guests() == 0 && f.wants(480).is_none());
    }
}
