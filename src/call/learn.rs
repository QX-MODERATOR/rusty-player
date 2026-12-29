//! Somebody shows how they say it, in their own voice and language, and from then on that is looked for. Kept is how
//! it looked to the model; no sound can be made of that.
use super::{
    net::{Eye, Look, Net, PACE, SIZE},
    Say, RATE,
};
use std::{collections::VecDeque, error::Error, fs, path::Path};

/// Each is said so many times.
pub const TIMES: usize = 3;
/// What can be taught: the name, and then what it does.
pub const WORDS: [Option<Say>; 13] = [
    None,
    Some(Say::Next),
    Some(Say::Back),
    Some(Say::Pause),
    Some(Say::Play),
    Some(Say::Louder),
    Some(Say::Quieter),
    Some(Say::Mute),
    Some(Say::Shuffle),
    Some(Say::Repeat),
    Some(Say::Again),
    Some(Say::Love),
    Some(Say::What),
];
/// How far something may be from what was shown: the name, the word, and both together. In half an hour of talk and
/// songs nothing else came so near.
const NAME: f32 = 0.27;
const WORD: f32 = 0.30;
const BOTH: f32 = 0.50;
/// What is so near is taken at once; for anything else it waits whether something better follows.
const SURE: f32 = 0.24;
const SOON: usize = PACE / 5;
const LATE: usize = PACE * 4 / 5;
/// Two times of the same word are not so far from each other.
pub const OTHER: f32 = 0.45;
/// One word has to be nearer than all others by this.
const APART: f32 = 0.02;

/// The Arabic sentences that are known from the start. They were shown by three voices.
pub const ARABIC: [(&str, Option<Say>); 25] = [
    ("رستي", None),
    ("يا رستي", None),
    ("التالي", Some(Say::Next)),
    ("الأغنية التالية", Some(Say::Next)),
    ("اللي بعدها", Some(Say::Next)),
    ("السابق", Some(Say::Back)),
    ("الأغنية السابقة", Some(Say::Back)),
    ("ارجع", Some(Say::Back)),
    ("توقف", Some(Say::Pause)),
    ("وقف", Some(Say::Pause)),
    ("إيقاف", Some(Say::Pause)),
    ("تشغيل", Some(Say::Play)),
    ("شغل", Some(Say::Play)),
    ("كمل", Some(Say::Play)),
    ("ارفع الصوت", Some(Say::Louder)),
    ("علي الصوت", Some(Say::Louder)),
    ("اخفض الصوت", Some(Say::Quieter)),
    ("وطي الصوت", Some(Say::Quieter)),
    ("كتم الصوت", Some(Say::Mute)),
    ("عشوائي", Some(Say::Shuffle)),
    ("كرر الأغنية", Some(Say::Repeat)),
    ("من البداية", Some(Say::Again)),
    ("أحب هذه الأغنية", Some(Say::Love)),
    ("بحب هالأغنية", Some(Say::Love)),
    ("شو هالأغنية", Some(Say::What)),
];

/// How each word looked, each time it was shown.
#[derive(Clone)]
pub struct Taught {
    pub words: Vec<Vec<Vec<Look>>>,
    /// How these voices look as a whole, with the silence around the words. What is said differs from that.
    mean: Look,
}
const HEAD: &[u8] = b"RM1";
const MEAN: usize = u16::MAX as usize;
/// One look in a file: how much its greatest number is, and all as parts of that.
const KEPT: usize = SIZE + 4;
impl Taught {
    pub fn read(bytes: &[u8], words: usize) -> Taught {
        let mut all = Taught { words: vec![vec![]; words], mean: [0.0; SIZE] };
        let mut rest = bytes.strip_prefix(HEAD).unwrap_or_default();
        while let Some((head, more)) = rest.split_first_chunk::<4>() {
            let (word, n) = (u16::from_le_bytes([head[0], head[1]]) as usize, u16::from_le_bytes([head[2], head[3]]) as usize);
            let Some((data, more)) = more.split_at_checked(n * KEPT) else { break };
            let look = |l: &[u8; KEPT]| {
                let most = f32::from_le_bytes([l[0], l[1], l[2], l[3]]);
                std::array::from_fn(|i| l[4 + i] as i8 as f32 / 127.0 * most)
            };
            let looks: Vec<Look> = data.as_chunks::<KEPT>().0.iter().map(look).collect();
            match (looks.first(), all.words.get_mut(word)) {
                (Some(l), None) if word == MEAN => all.mean = *l,
                (Some(_), Some(w)) => w.push(looks),
                _ => (),
            }
            rest = more;
        }
        all
    }
    pub fn load(file: &Path) -> Taught {
        Taught::read(&fs::read(file).unwrap_or_default(), WORDS.len())
    }
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let mut out = HEAD.to_vec();
        let mean = [vec![vec![self.mean]]];
        for (word, all) in self.words.iter().enumerate().chain([(MEAN, &mean[0])]) {
            for looks in all {
                out.extend((word as u16).to_le_bytes());
                out.extend((looks.len() as u16).to_le_bytes());
                for l in looks {
                    let most = l.iter().fold(1e-6f32, |a, v| a.max(v.abs()));
                    out.extend(most.to_le_bytes());
                    out.extend(l.iter().map(|v| (v / most * 127.0).round() as i8 as u8));
                }
            }
        }
        fs::write(file, out)
    }
    pub fn known(&self) -> Vec<bool> {
        self.words.iter().map(|w| w.len() >= TIMES).collect()
    }
    /// A word is known from now on, instead of how it was shown before.
    pub fn learn(&mut self, word: usize, shown: Vec<Shown>) {
        let before = self.words.iter().map(Vec::len).sum::<usize>() as f32;
        let all = before + shown.len() as f32;
        for (i, m) in self.mean.iter_mut().enumerate() {
            *m = (*m * before + shown.iter().map(|s| s.mean[i]).sum::<f32>()) / all.max(1.0);
        }
        self.words[word] = shown.into_iter().map(|s| s.looks).collect();
    }
}

/// One time a word was shown, without the silence around it, and how all of it looked.
pub struct Shown {
    pub looks: Vec<Look>,
    mean: Look,
}
pub fn look(net: &Net, sound: &[f32]) -> Result<Shown, Box<dyn Error>> {
    let loud: Vec<f32> = sound.as_chunks::<320>().0.iter().map(|s| s.iter().map(|s| s * s).sum::<f32>() / 320.0).collect();
    let most = loud.iter().copied().fold(0.0, f32::max);
    let (Some(a), Some(b)) = (loud.iter().position(|l| *l > most * 0.01), loud.iter().rposition(|l| *l > most * 0.01)) else { return Ok(Shown { looks: vec![], mean: [0.0; SIZE] }) };
    let (mut eye, mut all) = (Eye::new(net), vec![]);
    eye.see(sound, &mut all)?;
    // What is still held comes out.
    eye.see(&vec![0.0; RATE / 2], &mut all)?;
    let mean = mean(all.iter());
    all.truncate((b + 1).div_ceil(2) + 1);
    all.drain(..(a / 2).min(all.len()));
    Ok(Shown { looks: all, mean })
}

type Unit = Vec<f32>;
fn unit(l: &Look, mean: &Look) -> Unit {
    let mut v: Unit = l.iter().zip(mean).map(|(l, m)| l - m).collect();
    let long = v.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    v.iter_mut().for_each(|v| *v /= long);
    v
}
/// Follows one time a word was shown through what is heard, however fast it is said.
struct Trace {
    shown: Vec<Unit>,
    /// The last two moments: how far each part of it is away in all, and where that began.
    old: [Vec<(f32, usize)>; 2],
    /// The best of the last moments: how far, and from where to where.
    best: VecDeque<(f32, usize, usize)>,
}
const FAR: (f32, usize) = (1e9, 0);
impl Trace {
    fn new(shown: Vec<Unit>) -> Trace {
        let old = [vec![FAR; shown.len()], vec![FAR; shown.len()]];
        Trace { shown, old, best: VecDeque::new() }
    }
    fn clear(&mut self) {
        self.old.iter_mut().for_each(|o| o.fill(FAR));
        self.best.clear();
    }
    fn see(&mut self, now: &Unit, at: usize) {
        let mut new = vec![FAR; self.shown.len()];
        for (i, s) in self.shown.iter().enumerate() {
            let away = 1.0 - s.iter().zip(now).map(|(a, b)| a * b).sum::<f32>();
            let before = if i == 0 { (0.0, at) } else { [new[i - 1], self.old[0][i - 1], self.old[1][i - 1]].into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or(FAR) };
            new[i] = (before.0 + away, before.1);
        }
        if let Some(l) = new.last() {
            self.best.push_back((l.0 / new.len() as f32, l.1, at));
        }
        if self.best.len() > PACE * 2 {
            self.best.pop_front();
        }
        self.old.swap(0, 1);
        self.old[0] = new;
    }
    fn least(&self, after: usize) -> (f32, usize, usize) {
        self.best.iter().copied().filter(|b| b.1 >= after).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((1e9, 0, 0))
    }
}
/// The two that fit best together say how near it is, and until when it was said.
fn near(all: &[Trace], after: usize) -> (f32, usize) {
    let mut each: Vec<_> = all.iter().map(|t| t.least(after)).collect();
    each.sort_by(|a, b| a.0.total_cmp(&b.0));
    match each[..] {
        [a, b, ..] => ((a.0 + b.0) / 2.0, a.2),
        _ => (1e9, 0),
    }
}
/// How far one time is from another one; the same word stays well below 0.4.
pub fn differ(a: &Shown, b: &Shown) -> f32 {
    let mean: Look = std::array::from_fn(|i| (a.mean[i] + b.mean[i]) / 2.0);
    let units = |s: &Shown| s.looks.iter().map(|l| unit(l, &mean)).collect::<Vec<_>>();
    let mut t = Trace::new(units(a));
    let mut far = 1e9f32;
    for (i, u) in units(b).iter().enumerate() {
        t.see(u, i);
        far = far.min(t.least(0).0);
    }
    far
}
fn mean<'a>(all: impl Iterator<Item = &'a Look>) -> Look {
    let (mut sum, mut n) = ([0.0; SIZE], 0.0f32);
    for l in all {
        n += 1.0;
        sum.iter_mut().zip(l).for_each(|(s, l)| *s += l);
    }
    sum.map(|s| s / n.max(1.0))
}

#[derive(Debug, PartialEq)]
pub enum Found {
    Name,
    Word(Say),
}
/// What was shown by the same voices, compared with what those sound like as a whole.
struct Set {
    mean: Look,
    names: Vec<Vec<Trace>>,
    words: Vec<(Say, Vec<Trace>)>,
    last: VecDeque<Unit>,
}
impl Set {
    fn new(t: &Taught, says: impl Iterator<Item = Option<Say>>) -> Option<Set> {
        let mut s = Set { mean: t.mean, names: vec![], words: vec![], last: VecDeque::new() };
        for (say, shown) in says.zip(&t.words).filter(|w| w.1.len() >= TIMES) {
            let traces = shown.iter().map(|l| Trace::new(l.iter().map(|l| unit(l, &s.mean)).collect())).collect();
            match say {
                None => s.names.push(traces),
                Some(say) => s.words.push((say, traces)),
            }
        }
        (!s.names.is_empty() || !s.words.is_empty()).then_some(s)
    }
    fn clear_words(&mut self) {
        self.words.iter_mut().flat_map(|w| &mut w.1).for_each(Trace::clear);
    }
}
/// Looks for what was shown.
pub struct Pupil<'a> {
    net: &'a Net,
    sets: Vec<Set>,
    eye: Option<Eye<'a>>,
    /// How many looks there were, and how many samples were heard.
    at: usize,
    heard: usize,
    /// What began before this was answered already.
    after: usize,
    /// Until when the name was said, and how far that was from what was shown.
    named: Option<usize>,
    far: f32,
}
impl<'a> Pupil<'a> {
    pub fn new(net: &'a Net, own: &Taught) -> Pupil<'a> {
        let arabic = Taught::read(include_bytes!("../../assets/call/arabic.bin"), ARABIC.len());
        let sets = [Set::new(&arabic, ARABIC.iter().map(|a| a.1)), Set::new(own, WORDS.into_iter())].into_iter().flatten().collect();
        Pupil { net, sets, eye: None, at: 0, heard: 0, after: 0, named: None, far: 0.0 }
    }
    /// It is silent; what comes then has nothing to do with this.
    pub fn rest(&mut self) {
        if self.eye.take().is_some() {
            for s in &mut self.sets {
                s.names.iter_mut().flatten().for_each(Trace::clear);
                s.last.clear();
            }
            (self.at, self.heard, self.after, self.named) = (0, 0, 0, None);
        }
    }
    /// What was said until now is answered.
    pub fn forget(&mut self) {
        (self.after, self.named) = (self.heard / (RATE / PACE), None);
    }
    /// The name was heard by other means.
    pub fn named(&mut self) {
        if self.named.is_none() {
            self.far = BOTH - 0.21;
            self.wait_for_word((self.heard / (RATE / PACE)).saturating_sub(PACE / 3));
        }
    }
    /// What was said since the name belongs to the word.
    fn wait_for_word(&mut self, until: usize) {
        self.named = Some(until);
        for s in &mut self.sets {
            s.clear_words();
            let first = self.at + 1 - s.last.len().min(self.at + 1);
            for (i, u) in s.last.iter().enumerate().filter(|(i, _)| first + i + 3 >= until) {
                s.words.iter_mut().flat_map(|w| &mut w.1).for_each(|t| t.see(u, first + i));
            }
        }
    }
    /// `waits`: whether somebody may still say what is wanted.
    pub fn hear(&mut self, sound: &[f32], waits: bool) -> Option<Found> {
        let mut new = vec![];
        let net = self.net;
        self.heard += sound.len();
        if let Err(e) = self.eye.get_or_insert_with(|| Eye::new(net)).see(sound, &mut new) {
            eprintln!("What was said is not seen {e}");
            return None;
        }
        if !waits && self.named.is_some_and(|n| self.at > n + PACE * 6) {
            self.named = None;
        }
        let mut found = None;
        for l in new {
            self.at += 1;
            let at = self.at;
            for s in &mut self.sets {
                let u = unit(&l, &s.mean);
                s.names.iter_mut().flatten().for_each(|t| t.see(&u, at));
                if self.named.is_some() {
                    s.words.iter_mut().flat_map(|w| &mut w.1).for_each(|t| t.see(&u, at));
                }
                s.last.push_back(u);
                if s.last.len() > PACE * 2 {
                    s.last.pop_front();
                }
            }
            let (far, until) = self.sets.iter().flat_map(|s| &s.names).map(|n| near(n, self.after)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((1e9, 0));
            if far < NAME && self.named.is_none_or(|n| until > n + PACE / 2) && at < until + PACE / 2 {
                found = Some(Found::Name);
                self.far = far;
                self.wait_for_word(until);
            }
            if self.named.is_some_and(|n| until <= n + PACE / 2) {
                self.far = self.far.min(far);
            }
            let Some(named) = self.named else { continue };
            let after = named.saturating_sub(3).max(self.after);
            let mut all: Vec<_> = self.sets.iter().flat_map(|s| &s.words).map(|w| (near(&w.1, after), w.0)).collect();
            all.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
            let Some(&((far, until), say)) = all.first() else { continue };
            let next = all.iter().find(|w| w.1 != say).map_or(1e9, |n| n.0 .0);
            let wait = if far < SURE { SOON } else { LATE };
            if far < WORD && self.far + far < BOTH && next - far > APART && at >= until + wait {
                (self.after, self.named) = (until, None);
                return Some(Found::Word(say));
            }
        }
        found
    }
}

/// Waits until somebody shows a word, and says when it is over.
#[derive(Default)]
pub struct Teacher {
    sound: Vec<f32>,
    /// How loud it is when nobody speaks.
    floor: f32,
    began: bool,
    loud: usize,
    still: usize,
}
impl Teacher {
    pub fn hears(&self) -> bool {
        self.began
    }
    pub fn hear(&mut self, new: &[f32]) -> Option<Vec<f32>> {
        let power = new.iter().map(|s| s * s).sum::<f32>() / new.len() as f32;
        if self.floor == 0.0 || power < self.floor {
            self.floor = power.max(1e-9);
        } else if !self.began {
            self.floor *= 1.01;
        }
        let loud = power > self.floor * 8.0 + 1e-7;
        self.sound.extend(new);
        if loud {
            (self.began, self.still) = (true, 0);
            self.loud += new.len();
        } else {
            self.still += new.len();
        }
        if !self.began {
            self.sound.drain(..self.sound.len().saturating_sub(RATE / 3));
        } else if self.still > RATE * 6 / 10 || self.sound.len() > RATE * 4 {
            let whole = std::mem::take(&mut self.sound);
            // A cough or a click is no word, and neither is a talk.
            let word = self.loud > RATE / 5 && whole.len() <= RATE * 4;
            *self = Teacher { floor: self.floor, ..Default::default() };
            return word.then_some(whole);
        }
        None
    }
}
