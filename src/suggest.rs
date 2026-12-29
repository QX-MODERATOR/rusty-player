//! What could come next: three songs of the queue. One that fits, one that
//! was forgotten and one that is new. For this it is counted, on this computer, how often a song was heard
//! and what came after it.
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
/// This long unheard a song is forgotten.
const FORGOTTEN: u64 = 14 * DAY;
/// Two songs belong together if there is not more time between them.
const TOGETHER: u64 = HOUR;
/// Songs remembered to come after one.
const FOLLOWERS: usize = 12;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Count {
    times: u32,
    last: u64,
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plays {
    /// Since when it is counted.
    since: u64,
    songs: HashMap<String, Count>,
    after: HashMap<String, HashMap<String, u32>>,
    last: String,
}
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// It often comes after this one.
    After,
    Artist,
    /// Not heard for so many weeks.
    Forgotten(u64),
    /// Never heard.
    New,
    /// Only because it is there.
    Queue,
}
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
fn people(artist: &str) -> HashSet<String> {
    artist.to_lowercase().replace(" feat. ", ",").replace(" ft. ", ",").split([',', '&']).map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()).collect()
}
impl Plays {
    pub fn load(file: &Path) -> Plays {
        fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let part = file.with_extension("part");
        fs::write(&part, serde_json::to_vec(self)?)?;
        fs::rename(part, file)
    }
    pub fn heard(&mut self, id: &str, now: u64) {
        if self.since == 0 {
            self.since = now;
        }
        let before = std::mem::replace(&mut self.last, id.to_owned());
        if before != id && self.songs.get(&before).is_some_and(|c| now.saturating_sub(c.last) < TOGETHER) {
            let next = self.after.entry(before).or_default();
            *next.entry(id.to_owned()).or_default() += 1;
            if next.len() > FOLLOWERS {
                // The rarest goes, but not the one that just came.
                if let Some(rare) = next.iter().filter(|n| n.0 != id).min_by_key(|n| n.1).map(|n| n.0.clone()) {
                    next.remove(&rare);
                }
            }
        }
        let c = self.songs.entry(id.to_owned()).or_default();
        (c.times, c.last) = (c.times + 1, now);
    }
    /// How often it was heard, and when for the last time.
    pub fn count(&self, id: &str) -> (u32, u64) {
        self.songs.get(id).map_or((0, 0), |c| (c.times, c.last))
    }
    /// What another player on this computer has counted.
    pub fn join(&mut self, other: Plays) {
        for (id, c) in other.songs {
            let own = self.songs.entry(id).or_default();
            (own.times, own.last) = (own.times + c.times, own.last.max(c.last));
        }
        for (id, next) in other.after {
            let own = self.after.entry(id).or_default();
            next.into_iter().for_each(|(n, times)| *own.entry(n).or_default() += times);
        }
        self.since = [self.since, other.since].into_iter().filter(|s| *s > 0).min().unwrap_or(0);
    }
    /// Somebody else counted before: Chrome.
    pub fn known(&mut self, id: &str, times: u32, last: u64) {
        let c = self.songs.entry(id.to_owned()).or_default();
        (c.times, c.last) = (c.times.max(times), c.last.max(last));
    }
    /// Up to three songs of the queue, given as id and artist, none of them the one that is on.
    pub fn choose(&self, queue: &[(String, String)], on: usize, now: u64) -> Vec<(usize, Why)> {
        let Some((id, artist)) = queue.get(on) else { return vec![] };
        // Always the same for this song in this hour, so nothing changes under the hand.
        let chance = |i: usize| {
            let mut h = 0xcbf29ce484222325u64 ^ (now / HOUR);
            for b in id.bytes().chain(queue[i].0.bytes()) {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
            h ^ (h >> 29)
        };
        let count = |i: usize| self.songs.get(&queue[i].0).copied().unwrap_or_default();
        let ago = |i: usize| now.saturating_sub(count(i).last);
        let mut taken = HashSet::from([id.clone()]);
        let mut out = vec![];
        let mut take = |i: Option<usize>, why: fn(u64) -> Why| {
            if let Some(i) = i.filter(|i| taken.insert(queue[*i].0.clone())) {
                out.push((i, why(ago(i) / (7 * DAY))));
            }
            taken.clone()
        };
        let all = || 0..queue.len();

        let follows = |i: usize| self.after.get(id).and_then(|a| a.get(&queue[i].0)).copied().unwrap_or(0);
        let mine = people(artist);
        let habit = all().filter(|i| follows(*i) >= 2 && queue[*i].0 != *id).max_by_key(|i| (follows(*i), chance(*i)));
        let same = || all().filter(|i| queue[*i].0 != *id && !people(&queue[*i].1).is_disjoint(&mine)).max_by_key(|i| (ago(*i) > HOUR, chance(*i)));
        let used = match habit {
            Some(_) => take(habit, |_| Why::After),
            None => take(same(), |_| Why::Artist),
        };
        let old = all().filter(|i| !used.contains(&queue[*i].0) && count(*i).times >= 3 && ago(*i) >= FORGOTTEN).max_by_key(|i| (count(*i).times, chance(*i)));
        let used = take(old, Why::Forgotten);
        // Before it was counted for a while nobody can say that a song is new.
        let long = self.since > 0 && now.saturating_sub(self.since) > FORGOTTEN;
        let new = all().filter(|i| !used.contains(&queue[*i].0) && count(*i).times == 0).max_by_key(|i| chance(*i));
        let mut used = take(new, if long { |_| Why::New } else { |_| Why::Queue });
        while used.len() < 4 {
            let other = all().filter(|i| !used.contains(&queue[*i].0)).max_by_key(|i| (ago(*i) > 2 * HOUR, chance(*i)));
            if other.is_none() {
                break;
            }
            used = take(other, |_| Why::Queue);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: u64 = 1_800_000_000;
    fn queue() -> Vec<(String, String)> {
        [("a", "Adele"), ("b", "Someone & Adele"), ("c", "Other"), ("d", ""), ("e", ""), ("f", "Third")].map(|(i, a)| (i.to_owned(), a.to_owned())).to_vec()
    }
    #[test]
    fn one_fits_one_was_forgotten_and_one_is_new() {
        let mut p = Plays { since: T - 100 * DAY, ..Default::default() };
        for id in ["a", "b", "c", "f"] {
            p.known(id, 1, T - DAY);
        }
        p.known("c", 9, T - 30 * DAY);
        p.songs.get_mut("c").unwrap().last = T - 30 * DAY;
        p.known("e", 1, T - DAY);
        assert_eq!(p.choose(&queue(), 0, T), vec![(1, Why::Artist), (2, Why::Forgotten(4)), (3, Why::New)]);
        assert_eq!(p.choose(&queue(), 0, T), p.choose(&queue(), 0, T + 1), "it does not change at once");
        // What often follows is better than the same artist.
        for _ in 0..2 {
            p.heard("a", T);
            p.heard("f", T + 200);
        }
        assert_eq!(p.choose(&queue(), 0, T + 300)[0], (5, Why::After));
    }
    #[test]
    fn nobody_is_called_new_too_early() {
        let p = Plays::default();
        let c = p.choose(&queue(), 2, T);
        assert_eq!(c.len(), 3);
        assert!(c.iter().all(|(i, w)| *i != 2 && *w == Why::Queue), "{c:?}");
        assert_eq!(p.choose(&queue()[..1], 0, T), vec![]);
        assert_eq!(p.choose(&queue()[..2], 0, T), vec![(1, Why::Artist)]);
        assert_eq!(p.choose(&[], 0, T), vec![]);
        let twice = vec![queue()[0].clone(), queue()[0].clone()];
        assert_eq!(p.choose(&twice, 0, T), vec![], "the same song again is no suggestion");
    }
    #[test]
    fn songs_far_apart_do_not_belong_together() {
        let mut p = Plays::default();
        p.heard("a", T);
        p.heard("b", T + 2 * HOUR);
        assert!(p.after.is_empty());
        p.heard("b", T + 2 * HOUR + 9);
        assert!(p.after.is_empty(), "nor does a song with itself");
        for i in 0..30 {
            p.heard("a", T + 3 * HOUR + i);
            p.heard(&format!("x{i}"), T + 3 * HOUR + i);
        }
        assert_eq!(p.after["a"].len(), FOLLOWERS);
        let back: Plays = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!((back.songs["a"].times, back.last), (31, "x29".to_owned()));
    }
}
