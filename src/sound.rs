//! What is heard. Every song is a `Voice`: a thread decodes it, brings it to the rate of the output and to
//! the speed that was asked for, and keeps half a second ready. One more thread mixes the voices for Windows.
use crate::{
    beats::{self, Beats, Meet},
    far::{self, Far},
    hush::Hush,
    opus,
    timbre::{Gains, Timbre},
};
use std::{
    collections::VecDeque,
    f32::consts::{FRAC_PI_2, PI},
    fs::File,
    io::{Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Condvar, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{Decoder, DecoderOptions},
    errors::Error as Bad,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo},
    io::{MediaSource, MediaSourceStream},
    meta::MetadataOptions,
    probe::Hint,
    units::Time,
};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, PROPERTYKEY, WAIT_OBJECT_0},
    Media::Audio::*,
    System::{
        Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ},
        Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject},
    },
};

pub type Tried<T> = Result<T, Box<dyn std::error::Error>>;
type Pair = [f32; 2];
pub const RATE: u32 = 48000;
const READY: usize = RATE as usize / 2;
/// How many samples the pictures of the sound are made of.
pub const SEEN: usize = 2048;

/// Where a song comes from; opened on the thread that decodes it, for it may take a while.
pub type Open = Box<dyn FnOnce() -> Tried<Source> + Send>;
pub struct Source {
    pub media: Box<dyn MediaSource>,
    /// In seconds, if it is known from somewhere else.
    pub length: Option<f64>,
}
pub fn file(path: PathBuf) -> Open {
    Box::new(move || Ok(Source { media: Box::new(File::open(path)?), length: None }))
}
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// Its length in seconds is known.
    Ready(u64, f64),
    Ended(u64),
    Failed(u64, String),
    /// What it is heard with.
    With(Out),
}
/// Headphones, speakers, or whatever else makes the sound.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Out {
    /// How Windows knows it, and what people call it.
    pub id: String,
    pub name: String,
    pub kind: Kind,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum Kind {
    #[default]
    Speakers,
    Headphones,
    Screen,
}

fn reader(stream: MediaSourceStream) -> Tried<Box<dyn FormatReader>> {
    let options = FormatOptions { enable_gapless: true, ..Default::default() };
    Ok(symphonia::default::get_probe().format(&Hint::new(), stream, &options, &MetadataOptions::default())?.format)
}
struct Song {
    /// Only gone while it is opened once more.
    file: Option<Box<dyn FormatReader>>,
    decoder: Box<dyn Decoder>,
    track: u32,
    rate: u32,
    length: f64,
    /// Seconds the decoder needs before a place until it sounds right.
    early: f64,
    /// By how much the time in the file is more than that of the sound.
    ahead: f64,
    /// Samples that lie before the place that was asked for.
    skip: u64,
}
impl Song {
    fn open(source: Source) -> Tried<Song> {
        let stream = MediaSourceStream::new(source.media, Default::default());
        let file = reader(stream)?;
        // The one with sound, if there is a picture as well.
        let track = file.tracks().iter().find(|t| t.codec_params.sample_rate.is_some()).ok_or("no sound")?;
        let (id, params) = (track.id, track.codec_params.clone());
        let decoder = opus::CODECS.make(&params, &DecoderOptions::default())?;
        let ahead = opus::ahead(&params);
        let rate = params.sample_rate.unwrap_or(RATE);
        let told = params.n_frames.zip(params.time_base).map(|(n, t)| t.calc_time(n)).map(|t| t.seconds as f64 + t.frac);
        Ok(Song { early: if ahead.is_some() { 0.08 } else { 0.0 }, ahead: ahead.unwrap_or(0.0), file: Some(file), decoder, track: id, rate, length: source.length.or(told).unwrap_or(0.0), skip: 0 })
    }
    fn seek(&mut self, to: f64) -> Tried<()> {
        let to = to + self.ahead;
        let from = (to - self.early).max(0.0);
        let mut at = self.reach(from);
        // A piece of the old place may have been left over.
        if at.as_ref().is_ok_and(|at| *at > from + 0.5) {
            let _ = self.file.as_mut().ok_or("no file")?.next_packet();
            at = self.reach(from);
        }
        // Some files have no list of places, and are only read forwards.
        if at.is_err() {
            let mut stream = self.file.take().ok_or("no file")?.into_inner();
            stream.seek(SeekFrom::Start(0))?;
            self.file = Some(reader(stream)?);
            at = self.reach(from);
        }
        self.decoder.reset();
        let gap = to - at?;
        self.skip = (gap.max(0.0) * self.rate as f64) as u64;
        Ok(())
    }
    /// Goes there, and says which second it really is.
    fn reach(&mut self, to: f64) -> Tried<f64> {
        let file = self.file.as_mut().ok_or("no file")?;
        let at = file.seek(SeekMode::Accurate, SeekTo::Time { time: Time::new(to as u64, to.fract()), track_id: Some(self.track) })?;
        let base = file.tracks().iter().find(|t| t.id == self.track).and_then(|t| t.codec_params.time_base);
        Ok(base.map_or(to, |b| {
            let t = b.calc_time(at.actual_ts);
            t.seconds as f64 + t.frac
        }))
    }
    /// The next samples, or `None` at the end.
    fn next(&mut self) -> Tried<Option<Vec<Pair>>> {
        loop {
            let packet = match self.file.as_mut().ok_or("no file")?.next_packet() {
                Ok(p) => p,
                Err(Bad::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(Bad::ResetRequired) => return Ok(None),
                Err(e) => return Err(e.into()),
            };
            if packet.track_id() != self.track {
                continue;
            }
            let sound = match self.decoder.decode(&packet) {
                Ok(s) => s,
                // A damaged piece is left out.
                Err(Bad::DecodeError(_)) => continue,
                Err(e) => return Err(e.into()),
            };
            let (spec, n) = (*sound.spec(), sound.spec().channels.count());
            self.rate = spec.rate;
            let mut all = SampleBuffer::<f32>::new(sound.capacity() as u64, spec);
            all.copy_interleaved_ref(sound);
            let mut out: Vec<Pair> = all.samples().chunks_exact(n).map(mix).collect();
            let gone = (self.skip as usize).min(out.len());
            out.drain(..gone);
            self.skip -= gone as u64;
            if !out.is_empty() {
                return Ok(Some(out));
            }
        }
    }
}
/// Any number of channels as two.
fn mix(s: &[f32]) -> Pair {
    match *s {
        [one] => [one, one],
        [l, r] => [l, r],
        [l, r, c] => [l + c * 0.707, r + c * 0.707],
        [l, r, bl, br] => [l + bl * 0.707, r + br * 0.707],
        [l, r, c, _, bl, br, ..] => [(l + c * 0.707 + bl * 0.707) * 0.6, (r + c * 0.707 + br * 0.707) * 0.6],
        [l, r, c, ..] => [l + c * 0.707, r + c * 0.707],
        [] => [0.0; 2],
    }
}

/// From one number of samples a second to another.
struct Resample {
    from: u32,
    up: usize,
    down: usize,
    half: usize,
    table: Vec<f32>,
    held: Vec<Pair>,
    phase: usize,
}
impl Resample {
    fn new(from: u32) -> Resample {
        let gcd = |mut a: u32, mut b: u32| {
            while b > 0 {
                (a, b) = (b, a % b);
            }
            a
        };
        let g = gcd(from, RATE);
        let (up, down) = ((RATE / g) as usize, (from / g) as usize);
        // What the output cannot have is taken away.
        let cut = (RATE as f32 / from as f32).min(1.0) * 0.95;
        let half = (24.0 / cut).ceil() as usize;
        let mut table = Vec::with_capacity(up * half * 2);
        for p in 0..up {
            let row: Vec<f32> = (0..half * 2)
                .map(|i| {
                    let x = i as f32 - (half - 1) as f32 - p as f32 / up as f32;
                    let w = x / half as f32;
                    let window = if w.abs() < 1.0 { 0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos() } else { 0.0 };
                    let y = PI * x * cut;
                    window * cut * if y.abs() < 1e-5 { 1.0 } else { y.sin() / y }
                })
                .collect();
            let sum: f32 = row.iter().sum();
            table.extend(row.iter().map(|v| v / sum));
        }
        Resample { from, up, down, half, table, held: vec![[0.0; 2]; half - 1], phase: 0 }
    }
    fn run(&mut self, new: Vec<Pair>) -> Vec<Pair> {
        if self.up == self.down {
            return new;
        }
        self.held.extend(new);
        let (mut at, wide) = (0, self.half * 2);
        let mut out = Vec::with_capacity(self.held.len() * self.up / self.down + 1);
        while at + wide <= self.held.len() {
            let row = &self.table[self.phase * wide..][..wide];
            let mut sum = [0.0; 2];
            for (s, k) in self.held[at..at + wide].iter().zip(row) {
                sum[0] += s[0] * k;
                sum[1] += s[1] * k;
            }
            out.push(sum);
            self.phase += self.down;
            at += self.phase / self.up;
            self.phase %= self.up;
        }
        self.held.drain(..at.min(self.held.len()));
        out
    }
}

/// Another speed at the same pitch: pieces are left out or said twice where the waves fit each other.
struct Stretch {
    speed: f64,
    held: Vec<Pair>,
    at: f64,
    /// How the last piece would have gone on.
    on: Vec<Pair>,
}
const PIECE: usize = 1024;
const REACH: usize = 512;
impl Stretch {
    fn new(speed: f64) -> Stretch {
        Stretch { speed, held: vec![], at: 0.0, on: vec![] }
    }
    fn run(&mut self, new: Vec<Pair>) -> Vec<Pair> {
        // Once it has begun it goes on, or what it holds would be lost.
        if self.speed == 1.0 && self.held.is_empty() {
            return new;
        }
        self.held.extend(new);
        let mut out = vec![];
        loop {
            let near = self.at as usize;
            if near + 2 * PIECE + REACH > self.held.len() {
                break;
            }
            let from = near.saturating_sub(REACH);
            let start = if self.on.is_empty() { near } else { (from..near + REACH).step_by(4).max_by(|a, b| self.fits(*a).total_cmp(&self.fits(*b))).unwrap_or(near) };
            let start = if self.on.is_empty() { start } else { (start.saturating_sub(3)..start + 4).max_by(|a, b| self.fits(*a).total_cmp(&self.fits(*b))).unwrap_or(start) };
            for i in 0..PIECE {
                let new = self.held[start + i];
                let w = 0.5 - 0.5 * (PI * i as f32 / PIECE as f32).cos();
                out.push(self.on.get(i).map_or(new, |old| [old[0] * (1.0 - w) + new[0] * w, old[1] * (1.0 - w) + new[1] * w]));
            }
            self.on = self.held[start + PIECE..start + 2 * PIECE].to_vec();
            self.at += PIECE as f64 * self.speed;
        }
        let gone = (self.at as usize).saturating_sub(REACH).min(self.held.len());
        self.held.drain(..gone);
        self.at -= gone as f64;
        out
    }
    fn fits(&self, start: usize) -> f32 {
        let (mut both, mut own) = (0.0, 1e-9);
        for i in (0..PIECE).step_by(8) {
            let (a, b) = (self.on[i], self.held[start + i]);
            let (a, b) = (a[0] + a[1], b[0] + b[1]);
            both += a * b;
            own += b * b;
        }
        both / f32::sqrt(own)
    }
}

/// What the thread that decodes and the one that mixes have in common.
struct Flow {
    ready: VecDeque<Pair>,
    /// The second of the song that is heard, and how fast it goes on, which is the speed and the pace together.
    from: f64,
    rate: f64,
    speed: f64,
    pace: Option<Pace>,
    seek: Option<f64>,
    length: f64,
    done: bool,
    told: bool,
    gone: bool,
}
impl Flow {
    fn at(&self) -> f64 {
        let t = self.seek.unwrap_or(self.from);
        if self.length > 0.0 {
            t.min(self.length)
        } else {
            t
        }
    }
}
/// At first a song may be a little faster or slower, to go with the one before. Then it slowly becomes itself.
struct Pace {
    by: f64,
    /// So many samples it stays like this, and how many there were.
    hold: u64,
    made: u64,
}
/// As many samples it takes to be itself.
const SETTLES: u64 = RATE as u64 * 9;
impl Pace {
    fn now(&self) -> f64 {
        let over = (self.made.saturating_sub(self.hold) as f64 / SETTLES as f64).min(1.0);
        self.by + (1.0 - self.by) * over
    }
}
struct Voice {
    id: u64,
    flow: Arc<(Mutex<Flow>, Condvar)>,
    /// How far it is faded in, and what is added with every sample.
    fade: f32,
    step: f32,
    loud: f32,
    /// How loud it shall be; it gets there within a moment.
    goal: f32,
    /// It waits for a bar of the one before.
    waits: Option<Meet>,
}
impl Drop for Voice {
    fn drop(&mut self) {
        lock(&self.flow.0).gone = true;
        self.flow.1.notify_all();
    }
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn decode(open: Open, id: u64, flow: &(Mutex<Flow>, Condvar), tell: &dyn Fn(Heard)) -> Tried<()> {
    let mut song = Song::open(open()?)?;
    {
        let mut f = lock(&flow.0);
        f.length = song.length;
        if f.gone {
            return Ok(());
        }
    }
    tell(Heard::Ready(id, song.length));
    let mut resample = Resample::new(song.rate);
    let mut stretch = Stretch::new(1.0);
    let mut over = false;
    loop {
        let mut f = lock(&flow.0);
        while !f.gone && f.seek.is_none() && (over || f.ready.len() >= READY) {
            f = flow.1.wait(f).unwrap_or_else(|e| e.into_inner());
        }
        if f.gone {
            return Ok(());
        }
        if let Some(to) = f.seek {
            drop(f);
            let to = if song.length > 0.0 { to.min(song.length - 0.05).max(0.0) } else { to };
            // The very beginning needs no search, which some files refuse.
            let sought = song.seek(to);
            let mut f = lock(&flow.0);
            // Somewhere else was asked for in the meantime.
            if f.seek.is_some_and(|s| (s - to).abs() > 0.06) {
                continue;
            }
            if let Err(e) = sought {
                if to > 0.0 {
                    eprintln!("Cannot go to that place {e}");
                }
            }
            f.ready.clear();
            (f.seek, f.from, f.rate, f.done, f.told) = (None, to, f.speed, false, false);
            stretch = Stretch::new(f.speed);
            resample = Resample::new(song.rate);
            over = false;
            continue;
        }
        drop(f);
        let new = match song.next()? {
            Some(s) => s,
            None => {
                over = true;
                // What is still held comes out.
                vec![[0.0; 2]; if stretch.speed == 1.0 && stretch.held.is_empty() { resample.half } else { 2 * PIECE + REACH }]
            }
        };
        if resample.from != song.rate {
            resample = Resample::new(song.rate);
        }
        {
            let mut f = lock(&flow.0);
            let pace = f.pace.as_ref().map_or(1.0, Pace::now);
            f.rate = f.speed * pace;
            stretch.speed = f.rate;
            if pace == 1.0 {
                f.pace = None;
            }
        }
        let new = stretch.run(resample.run(new));
        let mut f = lock(&flow.0);
        if f.seek.is_none() {
            if let Some(p) = &mut f.pace {
                p.made += new.len() as u64;
            }
            f.ready.extend(new);
            f.done = over;
        }
    }
}

struct Mix {
    voices: Vec<Voice>,
    playing: bool,
    volume: f32,
    /// What the volume is just now; it never jumps.
    now: f32,
    /// Quieter towards sleep.
    sleep: f32,
    /// Quieter while somebody speaks to the player, and how much just now.
    /// How much of it is heard while somebody speaks to the player.
    low: f32,
    lower: f32,
    seen: VecDeque<Pair>,
    /// Who sings can be made quiet.
    hush: Hush,
    timbre: Timbre,
    /// What it is to be heard with, unless that is what Windows says, and how often that was changed.
    out: (Option<String>, u32),
    /// Phones that hear it too.
    far: Far,
}
impl Mix {
    /// More of the songs, and which of them ended.
    fn pull(&mut self, out: &mut [Pair]) -> Vec<u64> {
        let mut ended = vec![];
        let late = self.meets(out.len());
        // What waits is not heard, so the pictures go on with the one before.
        let shown = self.voices.iter().rposition(|v| v.waits.is_none());
        let last = self.voices.len().wrapping_sub(1);
        for (n, v) in self.voices.iter_mut().enumerate() {
            if v.waits.is_some() {
                continue;
            }
            let late = if n == last { late } else { 0 };
            let out = &mut out[late..];
            let mut f = lock(&v.flow.0);
            if f.seek.is_some() {
                continue;
            }
            let take = out.len().min(f.ready.len());
            for (o, s) in out.iter_mut().zip(f.ready.drain(..take)) {
                let by = (v.fade.clamp(0.0, 1.0) * FRAC_PI_2).sin() * v.loud;
                v.fade = (v.fade + v.step).clamp(0.0, 1.0);
                v.loud += (v.goal - v.loud) * 5e-5;
                o[0] += s[0] * by;
                o[1] += s[1] * by;
                if Some(n) == shown {
                    self.seen.push_back(s);
                }
            }
            f.from += take as f64 * f.rate / RATE as f64;
            if f.done && f.ready.is_empty() && !f.told {
                f.told = true;
                ended.push(v.id);
            }
            v.flow.1.notify_all();
        }
        while self.seen.len() > SEEN + self.far.line.len() + out.len() {
            self.seen.pop_front();
        }
        self.hush.run(out);
        ended
    }
    /// A song that waits for the bar of the one before begins when that comes. Says after how many samples.
    fn meets(&mut self, many: usize) -> usize {
        let Some((v, rest)) = self.voices.split_last_mut() else { return 0 };
        let Some(m) = v.waits else { return 0 };
        let before = rest.last().map(|o| lock(&o.flow.0)).filter(|f| !f.told && f.seek.is_none()).map(|f| (f.from, f.rate));
        let Some((at, rate)) = before else {
            // Nobody is there any more.
            (v.waits, v.fade, v.step) = (None, 1.0, 0.0);
            return 0;
        };
        let bar = m.bar + ((at - m.bar) / m.long).ceil() * m.long;
        let after = ((bar - at) / rate * RATE as f64).round() as usize;
        let ready = Some(lock(&v.flow.0)).is_some_and(|f| f.seek.is_none() && f.ready.len() >= many.max(READY / 2));
        if after >= many || !ready {
            return 0;
        }
        let per = 1.0 / (RATE as f32 * m.over as f32);
        rest.iter_mut().for_each(|o| o.step = -per);
        (v.waits, v.step) = (None, per * 2.0);
        after
    }
    /// How much could be had at once.
    fn there(&self) -> usize {
        let of = |v: &Voice| Some(lock(&v.flow.0)).filter(|f| f.seek.is_none()).map_or(0, |f| f.ready.len());
        self.voices.iter().map(of).max().unwrap_or(0)
    }
    /// The last that was heard; what waits was not.
    fn seen(&self) -> impl ExactSizeIterator<Item = &Pair> {
        let end = self.seen.len().saturating_sub(self.far.line.len());
        self.seen.range(end.saturating_sub(SEEN)..end)
    }
    /// The second of the song that is heard, and its length.
    fn at(&self) -> (f64, f64) {
        let Some(v) = self.voices.last() else { return (0.0, 0.0) };
        let f = lock(&v.flow.0);
        (if f.seek.is_some() { f.at() } else { (f.at() - self.far.line.len() as f64 / RATE as f64 * f.rate).max(0.0) }, f.length)
    }
    /// Fills `out`, and says which songs ended.
    fn fill(&mut self, out: &mut [Pair]) -> Vec<u64> {
        let goal = if self.playing { self.volume * (self.sleep * FRAC_PI_2).sin() } else { 0.0 };
        let mut ended = vec![];
        out.fill([0.0; 2]);
        // A hundredth of a second to be silent, so nothing clicks.
        let slope = 1.0 / (RATE as f32 * 0.012);
        if self.playing || self.now > 0.0 {
            match self.far.wants(out.len()) {
                None => ended = self.pull(out),
                Some(n) => {
                    // What is not there yet is not waited for, or a new song would begin late.
                    let mut new = vec![[0.0; 2]; if self.playing { n.min(self.there()) } else { 0 }];
                    ended = self.pull(&mut new);
                    if self.playing {
                        let sleep = (self.sleep * FRAC_PI_2).sin();
                        self.far.push(&new.iter().map(|s| s.map(|s| soft(s * sleep))).collect::<Vec<_>>());
                    }
                    self.far.pull(out);
                }
            }
            self.timbre.run(out);
            self.far.mute(out);
        }
        for o in out.iter_mut() {
            self.now += (goal - self.now).clamp(-slope, slope);
            self.lower += (self.low - self.lower) * 5e-4;
            // Louder than possible is bent, not cut.
            *o = o.map(|s| soft(s * self.now * self.lower));
        }
        // Those that were faded out, or had ended under another.
        let n = self.voices.len();
        let mut i = 0;
        self.voices.retain(|v| {
            i += 1;
            i == n || (v.fade > 0.0 && !lock(&v.flow.0).told)
        });
        ended.retain(|id| self.voices.last().is_some_and(|v| v.id == *id));
        ended
    }
}
fn soft(x: f32) -> f32 {
    if x.abs() <= 0.9 {
        x
    } else {
        x.signum() * (0.9 + 0.1 * ((x.abs() - 0.9) / 0.1).tanh())
    }
}

pub struct Sound {
    mix: Arc<(Mutex<Mix>, Condvar)>,
    tell: Arc<dyn Fn(Heard) + Send + Sync>,
    speed: f64,
    quit: Arc<AtomicBool>,
}
impl Sound {
    pub fn new(tell: impl Fn(Heard) + Send + Sync + 'static) -> Sound {
        let mix = Mix {
            voices: vec![],
            playing: false,
            volume: 0.75,
            now: 0.0,
            sleep: 1.0,
            low: 1.0,
            lower: 1.0,
            seen: VecDeque::new(),
            hush: Hush::new(RATE as f32),
            timbre: Timbre::new(),
            out: (None, 0),
            far: Far::new(),
        };
        let sound = Sound { mix: Arc::new((Mutex::new(mix), Condvar::new())), tell: Arc::new(tell), speed: 1.0, quit: Default::default() };
        let (mix, tell, quit) = (sound.mix.clone(), sound.tell.clone(), sound.quit.clone());
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            while !quit.load(Relaxed) {
                // Without headphones, or with others, it begins again.
                if let Err(e) = play(&mix, &*tell, &quit) {
                    eprintln!("The sound stopped {e}");
                    thread::sleep(Duration::from_millis(400));
                }
            }
        });
        sound
    }
    fn with<T>(&self, f: impl FnOnce(&mut Mix) -> T) -> T {
        let r = f(&mut lock(&self.mix.0));
        self.mix.1.notify_all();
        r
    }
    fn flow<T>(&self, f: impl FnOnce(&mut Flow) -> T) -> Option<T> {
        let flow = self.with(|m| m.voices.last().map(|v| v.flow.clone()))?;
        let r = f(&mut lock(&flow.0));
        flow.1.notify_all();
        Some(r)
    }
    /// Another song. With `blend` it comes in over so many seconds while the one before goes.
    pub fn load(&mut self, id: u64, open: Open, loud: f32, blend: Option<f32>) {
        self.add(id, open, loud, blend, None);
    }
    /// Another song, whose bars lie on those of the one that plays.
    pub fn join(&mut self, id: u64, open: Open, loud: f32, m: Meet) {
        self.add(id, open, loud, Some(m.over as f32), Some(m));
    }
    fn add(&mut self, id: u64, open: Open, loud: f32, blend: Option<f32>, meet: Option<Meet>) {
        let seek = meet.map(|m| m.from).or((self.speed != 1.0).then_some(0.0));
        let pace = meet.map(|m| Pace { by: m.pace, hold: (m.over * RATE as f64) as u64, made: 0 });
        let flow = Flow { ready: VecDeque::new(), from: 0.0, rate: self.speed, speed: self.speed, pace, seek, length: 0.0, done: false, told: false, gone: false };
        let flow = Arc::new((Mutex::new(flow), Condvar::new()));
        let (theirs, tell) = (flow.clone(), self.tell.clone());
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if let Err(e) = decode(open, id, &theirs, &*tell) {
                if !lock(&theirs.0).gone {
                    tell(Heard::Failed(id, e.to_string()));
                }
            }
        });
        let per = |s: f32| 1.0 / (RATE as f32 * s.max(0.01));
        self.with(|m| {
            // Who waited for a bar until now is not wanted any more.
            m.voices.retain(|v| v.waits.is_none());
            match blend {
                // Both change when the bar comes.
                Some(_) if meet.is_some() => (),
                Some(s) => m.voices.iter_mut().for_each(|v| v.step = -per(s)),
                None => {
                    // The end of the one before is still heard, but not of one that was left.
                    if !m.voices.last().is_some_and(|v| lock(&v.flow.0).told) {
                        m.far.cut();
                    }
                    m.voices.clear();
                }
            }
            // Twice as fast in as out, or there would be a hole.
            m.voices.push(Voice { id, flow, fade: if blend.is_some() { 0.0 } else { 1.0 }, step: blend.map_or(0.0, |s| per(s / 2.0)), loud, goal: loud, waits: meet });
            m.seen.clear();
        });
    }
    pub fn stop(&self) {
        self.with(|m| {
            m.playing = false;
            m.voices.clear();
            m.far.cut();
        });
    }
    pub fn play(&self, on: bool) {
        self.with(|m| {
            if m.playing && !on {
                m.far.rest();
            }
            m.playing = on;
        });
    }
    pub fn volume(&self, v: f32) {
        self.with(|m| m.volume = v.clamp(0.0, 1.0));
    }
    pub fn sleep(&self, part: f32) {
        self.with(|m| m.sleep = part.clamp(0.0, 1.0));
    }
    /// Somebody speaks to the player.
    pub fn low(&self, on: bool) {
        self.with(|m| m.low = if on { 0.15 } else { 1.0 });
    }
    /// Nothing is heard, so that nobody takes a singer for whoever answers.
    pub fn silent(&self) {
        self.with(|m| m.low = 0.0);
    }
    /// The music without who sings.
    pub fn hush(&self, on: bool) {
        self.with(|m| m.hush.on = on);
    }
    /// Certain headphones or speakers, or those of Windows.
    pub fn through(&self, id: Option<String>) {
        self.with(|m| {
            if m.out.0 != id {
                m.out = (id, m.out.1 + 1);
            }
        });
    }
    /// Whether the PC is heard as well as a phone, and how many of those there are.
    pub fn here(&self, on: bool) {
        self.with(|m| m.far.here = on);
    }
    pub fn far(&self) -> (bool, usize) {
        let m = lock(&self.mix.0);
        (m.far.here, m.far.guests())
    }
    /// Only the PC again.
    pub fn alone(&self) {
        self.with(|m| m.far.part());
    }
    /// How much louder each band is, in decibels.
    pub fn tint(&self, gains: Gains) {
        self.with(|m| m.timbre.set(gains));
    }
    /// The singing cannot be told from the music.
    pub fn flat(&self) -> bool {
        lock(&self.mix.0).hush.flat()
    }
    pub fn loud(&self, by: f32) {
        self.with(|m| m.voices.last_mut().map(|v| v.goal = by));
    }
    pub fn seek(&self, to: f64) {
        self.flow(|f| (f.seek, f.pace) = (Some(to.max(0.0)), None));
        self.with(|m| m.far.cut());
    }
    pub fn speed(&mut self, by: f64) {
        self.speed = by;
        let at = self.at().0;
        self.flow(|f| {
            (f.seek, f.pace) = (Some(at), None);
            f.speed = by;
        });
        self.with(|m| m.far.cut());
    }
    /// Where the song is, and how long it is, in seconds.
    pub fn at(&self) -> (f64, f64) {
        lock(&self.mix.0).at()
    }
    pub fn tap(&self) -> Tap {
        Tap(self.mix.clone())
    }
    /// What was heard last, for the pictures.
    pub fn seen(&self) -> Vec<Pair> {
        let m = lock(&self.mix.0);
        let mut all = vec![[0.0; 2]; SEEN - m.seen().len()];
        all.extend(m.seen());
        all
    }
}
/// For who listens from another thread.
#[derive(Clone)]
pub struct Tap(Arc<(Mutex<Mix>, Condvar)>);
impl Tap {
    /// The headphones or speakers that are wanted, unless those are what Windows says.
    pub fn through(&self) -> Option<String> {
        lock(&self.0 .0).out.0.clone()
    }
    /// Whether it plays, where it is, and what was heard last.
    pub fn now(&self) -> (bool, f64, Vec<Pair>) {
        let m = lock(&self.0 .0);
        (m.playing, m.at().0, m.seen().copied().collect())
    }
    /// The sound itself, for a phone that makes it be heard.
    pub fn join(&self) -> far::Guest {
        lock(&self.0 .0).far.join()
    }
}
impl Drop for Sound {
    fn drop(&mut self) {
        self.quit.store(true, Relaxed);
        self.stop();
    }
}

/// All of a song at once.
pub struct Study {
    /// Its peaks in 240 parts.
    pub look: Vec<f32>,
    /// By how much it has to be louder or quieter to be like others.
    pub loud: f32,
    /// How loud each of 1008 parts is, for the grooves of a record.
    pub grooves: Vec<f32>,
    pub beats: Beats,
}
impl Study {
    /// As small as it can be kept.
    pub fn pack(&self) -> Vec<u8> {
        let part = |v: &f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.loud.to_le_bytes().into_iter().chain(self.look.iter().chain(&self.grooves).map(part)).chain(self.beats.pack()).collect()
    }
    pub fn unpack(all: &[u8]) -> Option<Study> {
        let (loud, rest) = all.split_first_chunk::<4>().filter(|a| a.1.len() == PARTS + GROOVES + beats::SIZE)?;
        let (rest, beats) = rest.split_at(PARTS + GROOVES);
        let all: Vec<f32> = rest.iter().map(|v| *v as f32 / 255.0).collect();
        Some(Study { look: all[..PARTS].into(), loud: f32::from_le_bytes(*loud), grooves: all[PARTS..].into(), beats: Beats::unpack(beats)? })
    }
    /// Which parts are loud and which are quiet, in so many points, from 0 to 1. What most of a song has is the middle.
    pub fn hills(grooves: &[f32], many: usize) -> Vec<f32> {
        let mean = |i: usize| {
            let from = i * grooves.len() / many;
            let some = &grooves[from..((i + 1) * grooves.len() / many).clamp(from + 1, grooves.len())];
            some.iter().sum::<f32>() / some.len() as f32
        };
        if grooves.len() < many {
            return vec![];
        }
        let mut all: Vec<f32> = (0..many).map(mean).collect();
        for _ in 0..2 {
            let old = all.clone();
            let at = |i: usize| old[i.min(many - 1)];
            all.iter_mut().enumerate().for_each(|(i, v)| *v = (at(i.saturating_sub(1)) + 2.0 * at(i) + at(i + 1)) / 4.0);
        }
        let mut sorted = all.clone();
        sorted.sort_by(f32::total_cmp);
        let (low, high) = (sorted[many / 12], sorted[many - 1 - many / 40]);
        // One that is as loud from its beginning to its end has no hills.
        all.iter().map(|v| ((v - low) / (high - low).max(0.12)).clamp(0.0, 1.0)).collect()
    }
}
/// How long a file is, without reading all of it.
pub fn length(path: &Path) -> Option<f64> {
    Song::open(file(path.into())().ok()?).ok().map(|s| s.length).filter(|l| *l > 0.0)
}
/// Only the beat at its beginning, for which the rest need not be there.
pub fn begin_of(open: Open) -> Tried<beats::Beat> {
    let mut song = Song::open(open()?)?;
    let mut ear = beats::Listener::new(song.rate);
    while let Some(new) = song.next()? {
        ear.hear(&new);
        if ear.seconds() > 45.0 {
            break;
        }
    }
    Ok(ear.done().head)
}
pub fn study(open: Open) -> Tried<Study> {
    let mut song = Song::open(open()?)?;
    // The power and the peak of every moment.
    let mut all: Vec<(f32, f32)> = vec![];
    let mut held: Vec<Pair> = vec![];
    let mut ear = beats::Listener::new(song.rate);
    while let Some(new) = song.next()? {
        ear.hear(&new);
        held.extend(new);
        let whole = held.len() / MOMENT * MOMENT;
        for m in held.drain(..whole).collect::<Vec<_>>().chunks(MOMENT) {
            let power = m.iter().map(|s| s[0] * s[0] + s[1] * s[1]).sum::<f32>() / (2 * MOMENT) as f32;
            all.push((power, m.iter().fold(0f32, |p, s| p.max(s[0].abs()).max(s[1].abs()))));
        }
    }
    let powers: Vec<f32> = all.iter().map(|a| a.0).collect();
    let peak = all.iter().fold(0f32, |p, a| p.max(a.1));
    if all.is_empty() {
        return Err("there is nothing to hear".into());
    }
    let part = |i: usize, n: usize| {
        let from = i * all.len() / n;
        &all[from..((i + 1) * all.len() / n).max(from + 1)]
    };
    let look = (0..PARTS).map(|i| part(i, PARTS).iter().fold(0f32, |p, a| p.max(a.1))).collect();
    let mean = |p: &[(f32, f32)]| p.iter().map(|a| a.0).sum::<f32>() / p.len() as f32;
    let grooves = (0..GROOVES).map(|i| mean(part(i, GROOVES)).powf(0.25)).collect();
    Ok(Study { look, loud: level(&powers, peak), grooves, beats: ear.done() })
}
const PARTS: usize = 240;
const GROOVES: usize = 1008;
const MOMENT: usize = 1024;
/// Parts of a song that are nearly silent do not make it a quiet song.
fn level(powers: &[f32], peak: f32) -> f32 {
    let mean = |all: &[f32]| all.iter().sum::<f32>() / all.len().max(1) as f32;
    let heard: Vec<f32> = powers.iter().copied().filter(|p| *p > 1e-5).collect();
    let most = mean(&heard);
    let loud: Vec<f32> = heard.into_iter().filter(|p| *p > most / 10.0).collect();
    if loud.is_empty() {
        return 1.0;
    }
    let by = (0.02 / mean(&loud)).sqrt();
    // Louder only as far as nothing is cut off.
    (if by > 1.0 { by.min(4.0).min((0.85 / peak).max(1.0)) } else { by }).max(0.25)
}

struct Signal(HANDLE);
impl Drop for Signal {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
/// To the output that Windows uses now, until that is another one.
/// This thread comes before others, as Windows does it for sound, until it is dropped.
struct First(Option<HANDLE>);
impl First {
    fn new() -> First {
        First(unsafe { AvSetMmThreadCharacteristicsW(windows::core::w!("Audio"), &mut 0) }.ok())
    }
}
impl Drop for First {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            let _ = unsafe { AvRevertMmThreadCharacteristics(h) };
        }
    }
}
/// How Windows knows what the sound goes to.
pub(crate) fn id_of(d: &IMMDevice) -> windows::core::Result<windows::core::HSTRING> {
    unsafe {
        let n = d.GetId()?;
        let s = n.to_hstring();
        CoTaskMemFree(Some(n.0 as _));
        Ok(s)
    }
}
pub(crate) fn about(d: &IMMDevice) -> windows::core::Result<Out> {
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    const FORM: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e), pid: 0 };
    let all = unsafe { d.OpenPropertyStore(STGM_READ)? };
    let name = unsafe { all.GetValue(&NAME) }.map(|v| v.to_string()).unwrap_or_default();
    let form = unsafe { all.GetValue(&FORM) }.ok().and_then(|v| u32::try_from(&v).ok()).unwrap_or(1);
    Ok(Out { id: id_of(d)?.to_string(), kind: kind_of(form, &name), name })
}
fn kind_of(form: u32, name: &str) -> Kind {
    let name = name.to_lowercase();
    match form {
        3 | 5 | 6 => Kind::Headphones,
        9 => Kind::Screen,
        // Those that come with their own box for the USB port say that they are speakers.
        _ if ["head", "buds", "airpods", "earphone", "hyperx cloud", "arctis"].iter().any(|w| name.contains(w)) => Kind::Headphones,
        _ => Kind::Speakers,
    }
}
/// The one that is wanted if it is there, and else the one Windows uses.
pub(crate) fn output(all: &IMMDeviceEnumerator, wanted: Option<&str>) -> windows::core::Result<IMMDevice> {
    let own = wanted.and_then(|id| unsafe { all.GetDevice(&windows::core::HSTRING::from(id)) }.ok()).filter(|d| unsafe { d.GetState() }.is_ok_and(|s| s == DEVICE_STATE_ACTIVE));
    own.map_or_else(|| unsafe { all.GetDefaultAudioEndpoint(eRender, eMultimedia) }, Ok)
}
/// What songs are heard with now, and all that they could be heard with.
pub fn outs(wanted: Option<&str>) -> (Option<Out>, Vec<Out>) {
    let find = || -> windows::core::Result<_> {
        let all: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let now = output(&all, wanted).and_then(|d| about(&d)).ok();
        let some = unsafe { all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)? };
        let list = (0..unsafe { some.GetCount()? }).filter_map(|i| unsafe { some.Item(i) }.and_then(|d| about(&d)).ok()).collect();
        Ok((now, list))
    };
    find().unwrap_or_default()
}
fn play(mix: &(Mutex<Mix>, Condvar), tell: &dyn Fn(Heard), quit: &AtomicBool) -> Tried<()> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let (wanted, turn) = {
            let mut m = lock(&mix.0);
            // The new one begins softly.
            m.now = 0.0;
            m.out.clone()
        };
        let device = output(&all, wanted.as_deref())?;
        let own = id_of(&device)?;
        let same = || Ok::<_, windows::core::Error>(id_of(&output(&all, wanted.as_deref())?)? == own);
        tell(Heard::With(about(&device)?));
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 400_000, 0, &format, None)?;
        let signal = Signal(CreateEventW(None, false, false, None)?);
        client.SetEventHandle(signal.0)?;
        let to: IAudioRenderClient = client.GetService()?;
        let room = client.GetBufferSize()?;
        // It takes a little until it can be heard, in units of 100 nanoseconds.
        let way = Duration::from_nanos(client.GetStreamLatency().unwrap_or(0).clamp(0, 5_000_000) as u64 * 100);
        loop {
            // Nothing to do: Windows may sleep.
            loop {
                let mut m = lock(&mix.0);
                let idle = |m: &Mix| !quit.load(Relaxed) && (!m.playing || m.voices.is_empty()) && m.out.1 == turn;
                if idle(&m) {
                    // Now and then it is looked whether others were put on, so that the window says the right name.
                    m = mix.1.wait_timeout_while(m, Duration::from_secs(4), |m| idle(m)).unwrap_or_else(|e| e.into_inner()).0;
                }
                let (still, other) = (idle(&m), m.out.1 != turn);
                drop(m);
                if quit.load(Relaxed) || other || !same()? {
                    return Ok(());
                }
                if !still {
                    break;
                }
            }
            client.Start()?;
            // Also a game that wants all of the processor does not make it stumble.
            let _first = First::new();
            let mut looked = Instant::now();
            loop {
                // The headphones were put on.
                if looked.elapsed().as_secs() >= 1 {
                    looked = Instant::now();
                    if !same()? {
                        return Ok(());
                    }
                }
                if WaitForSingleObject(signal.0, 1000) != WAIT_OBJECT_0 {
                    return Err("Windows does not ask for sound".into());
                }
                let before = client.GetCurrentPadding()?;
                let n = room - before;
                if n == 0 {
                    continue;
                }
                let out = std::slice::from_raw_parts_mut(to.GetBuffer(n)? as *mut Pair, n as usize);
                let (ended, silent, other) = {
                    let mut m = lock(&mix.0);
                    m.far.when = Instant::now() + way + Duration::from_secs_f64(before as f64 / RATE as f64);
                    let ended = m.fill(out);
                    (ended, (!m.playing || m.voices.is_empty()) && m.now == 0.0, m.out.1 != turn)
                };
                to.ReleaseBuffer(n, 0)?;
                ended.into_iter().for_each(|id| tell(Heard::Ended(id)));
                if other {
                    return Ok(());
                }
                if silent || quit.load(Relaxed) {
                    break;
                }
            }
            client.Stop()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_heard_of_a_song_can_be_kept() {
        let s = Study { look: vec![0.2; PARTS], loud: 0.8, grooves: (0..GROOVES).map(|i| if i < GROOVES / 2 { 0.2 } else { 0.8 }).collect(), beats: Beats::default() };
        let same = Study::unpack(&s.pack()).unwrap();
        assert!(same.loud == s.loud && same.look.len() == PARTS && (same.grooves[GROOVES - 1] - 0.8).abs() < 0.01);
        assert!(Study::unpack(b"half").is_none());
        let hills = Study::hills(&s.grooves, 100);
        assert!(hills.len() == 100 && hills[10] < hills[90] && hills.iter().all(|h| (0.0..=1.0).contains(h)), "{hills:?}");
        assert!(Study::hills(&[0.5; 3], 100).is_empty());
    }
    fn wave(rate: u32, hertz: f32, n: usize) -> Vec<Pair> {
        (0..n).map(|i| [(i as f32 * hertz * 2.0 * PI / rate as f32).sin() * 0.5; 2]).collect()
    }
    fn strength(s: &[Pair]) -> f32 {
        (s.iter().map(|p| p[0] * p[0]).sum::<f32>() / s.len() as f32).sqrt()
    }
    /// How often a second it goes up through nothing.
    fn pitch(s: &[Pair]) -> f32 {
        s.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count() as f32 * RATE as f32 / s.len() as f32
    }
    fn wav(name: &str, sound: &[Pair], rate: u32) -> PathBuf {
        let to = std::env::temp_dir().join(format!("rusty-{name}-{}.wav", std::process::id()));
        let data: Vec<u8> = sound.iter().flat_map(|p| p.map(|s| ((s * 32767.0) as i16).to_le_bytes())).flatten().collect();
        let n = data.len() as u32;
        let head = [&b"RIFF"[..], &(36 + n).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 2, 0], &rate.to_le_bytes(), &(rate * 4).to_le_bytes(), &[4, 0, 16, 0], b"data", &n.to_le_bytes()];
        std::fs::write(&to, [head.concat(), data].concat()).unwrap();
        to
    }
    #[test]
    fn other_rates_sound_the_same() {
        for from in [22050, 44100, 48000, 96000] {
            let mut r = Resample::new(from);
            let out: Vec<_> = wave(from, 1000.0, from as usize).chunks(1000).flat_map(|c| r.run(c.to_vec())).collect();
            assert!((out.len() as i32 - RATE as i32).abs() < 100, "{from}: {}", out.len());
            let mid = &out[2000..40000];
            assert!((strength(mid) - 0.3535).abs() < 0.004, "{from}: {}", strength(mid));
            assert!((pitch(mid) - 1000.0).abs() < 3.0, "{from}: {}", pitch(mid));
            assert!(mid.iter().zip(&wave(RATE, 1000.0, 1)).all(|(a, _)| a[0].abs() < 0.51));
        }
        // Too high for the output: silent, not another tone.
        let mut r = Resample::new(96000);
        assert!(strength(&r.run(wave(96000, 30000.0, 96000))[1000..]) < 0.002);
    }
    #[test]
    fn another_speed_has_the_same_pitch() {
        for speed in [0.5, 0.75, 1.25, 1.5, 2.0] {
            let mut s = Stretch::new(speed);
            let out: Vec<_> = wave(RATE, 440.0, RATE as usize * 4).chunks(1152).flat_map(|c| s.run(c.to_vec())).collect();
            let want = RATE as f64 * 4.0 / speed;
            assert!((out.len() as f64 - want).abs() < 6000.0, "{speed}: {} not {want}", out.len());
            let mid = &out[5000..out.len() - 5000];
            assert!((pitch(mid) - 440.0).abs() < 4.0, "{speed}: {}", pitch(mid));
            assert!((strength(mid) - 0.3535).abs() < 0.02, "{speed}: {}", strength(mid));
        }
    }
    fn voice(open: Open, tell: impl Fn(Heard) + Send + 'static) -> Voice {
        let flow = Flow { ready: VecDeque::new(), from: 0.0, rate: 1.0, speed: 1.0, pace: None, seek: None, length: 0.0, done: false, told: false, gone: false };
        let flow = Arc::new((Mutex::new(flow), Condvar::new()));
        let f = flow.clone();
        thread::spawn(move || decode(open, 1, &f, &tell).map_err(|e| e.to_string()));
        Voice { id: 1, flow, fade: 1.0, step: 0.0, loud: 1.0, goal: 1.0, waits: None }
    }
    fn ready(v: &Voice) {
        for _ in 0..400 {
            let f = lock(&v.flow.0);
            if f.seek.is_none() && (f.done || f.ready.len() >= READY) {
                return;
            }
            drop(f);
            thread::sleep(Duration::from_millis(5));
        }
        panic!("nothing came");
    }
    #[test]
    fn a_song_is_heard_from_any_place_to_its_end() {
        // Silent for two seconds, then a tone for one.
        let mut s = vec![[0.0; 2]; 88200];
        s.extend(wave(44100, 500.0, 44100));
        let to = wav("sought", &s, 44100);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut m = Mix {
            voices: vec![voice(file(to.clone()), move |h| drop(tx.send(h)))],
            playing: true,
            volume: 1.0,
            now: 1.0,
            sleep: 1.0,
            low: 1.0,
            lower: 1.0,
            seen: VecDeque::new(),
            hush: Hush::new(RATE as f32),
            timbre: Timbre::new(),
            out: (None, 0),
            far: Far::new(),
        };
        ready(&m.voices[0]);
        assert!(matches!(rx.recv().unwrap(), Heard::Ready(1, l) if (l - 3.0).abs() < 0.01));
        let mut out = vec![[0.0; 2]; 4800];
        m.fill(&mut out);
        assert!(strength(&out) < 0.001 && (lock(&m.voices[0].flow.0).at() - 0.1).abs() < 0.001);
        lock(&m.voices[0].flow.0).seek = Some(1.95);
        m.voices[0].flow.1.notify_all();
        ready(&m.voices[0]);
        m.fill(&mut out);
        assert!(strength(&out[..2200]) < 0.01 && strength(&out[2600..]) > 0.3, "{} {}", strength(&out[..2200]), strength(&out[2600..]));
        let mut ended = vec![];
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(15));
            ended.extend(m.fill(&mut out));
        }
        assert_eq!(ended, [1]);
        std::fs::remove_file(to).unwrap();
    }
    #[test]
    fn a_song_goes_through_the_equalizer() {
        let to = wav("tinted", &wave(44100, 1000.0, 88200), 44100);
        let mut loud = [0.0, -12.0].map(|gain| {
            let mut m = Mix {
                voices: vec![voice(file(to.clone()), |_| ())],
                playing: true,
                volume: 1.0,
                now: 1.0,
                sleep: 1.0,
                low: 1.0,
                lower: 1.0,
                seen: VecDeque::new(),
                hush: Hush::new(RATE as f32),
                timbre: Timbre::new(),
                out: (None, 0),
                far: Far::new(),
            };
            let mut gains = [0.0; crate::timbre::BANDS];
            gains[5] = gain;
            m.timbre.set(gains);
            ready(&m.voices[0]);
            let mut out = vec![[0.0; 2]; 24000];
            m.fill(&mut out);
            strength(&out[19200..])
        });
        std::fs::remove_file(to).unwrap();
        loud[1] /= loud[0];
        assert!(loud[0] > 0.3 && loud[1] < 0.35, "{loud:?}");
    }
    #[test]
    fn a_phone_hears_it_and_the_pc_goes_on() {
        let to = wav("far", &wave(44100, 500.0, 44100 * 3), 44100);
        let mut m = Mix {
            voices: vec![voice(file(to.clone()), |_| ())],
            playing: true,
            volume: 0.0,
            now: 0.0,
            sleep: 1.0,
            low: 1.0,
            lower: 1.0,
            seen: VecDeque::new(),
            hush: Hush::new(RATE as f32),
            timbre: Timbre::new(),
            out: (None, 0),
            far: Far::new(),
        };
        ready(&m.voices[0]);
        let mut out = vec![[0.0; 2]; 4800];
        m.fill(&mut out);
        let phone = m.far.join();
        for _ in 0..5 {
            ready(&m.voices[0]);
            m.fill(&mut out);
        }
        // Where it is, is what is heard here, not what the phone knows already.
        assert!((m.at().0 - 0.6).abs() < 0.001, "{}", m.at().0);
        let all: Vec<_> = phone.from.try_iter().collect();
        let n: u32 = all.iter().map(|b| u32::from_le_bytes(b[..4].try_into().unwrap())).sum();
        assert!(n as usize == 24000 + far::LATE && m.far.line.len() == far::LATE, "{n}");
        // The phone hears it although the PC is silent.
        assert!(strength(&out) == 0.0 && all.iter().any(|b| b[12..].iter().any(|b| *b != 0)));
        // Paused, nothing is lost.
        m.playing = false;
        m.far.rest();
        m.fill(&mut out);
        assert!(m.far.line.len() == far::LATE);
        std::fs::remove_file(to).unwrap();
    }
    #[test]
    #[ignore = "asks YouTube"]
    fn songs_have_their_beat() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let dir: PathBuf = std::env::var("RUSTY_DIR").unwrap().into();
        for (id, name) in [
            ("YQHsXMglC9A", "Hello 79"),
            ("JGwWNGJdvx8", "Shape of You 96"),
            ("OPf0YbXqDm0", "Uptown Funk 115"),
            ("4NRXx6U8ABQ", "Blinding Lights 171"),
            ("kJQP7kiw5Fk", "Despacito 89"),
            ("2Vv-BfVoq4g", "Perfect 63 or 95"),
            ("fJ9rUzIMcZQ", "Bohemian Rhapsody"),
        ] {
            // One of them, so that several can be tried at the same time.
            if std::env::var("RUSTY_SONG").is_ok_and(|s| s != id) {
                continue;
            }
            let to = dir.join(format!("{id}.m4a"));
            if !to.exists() {
                let done = File::create(&to).map_err(Into::into).and_then(|mut f| crate::tube::whole(&dir, id, &mut f, &|_| true));
                if let Err(e) = done {
                    eprintln!("{name}: {e}");
                    let _ = std::fs::remove_file(&to);
                    continue;
                }
            }
            match study(file(to)).map(|s| s.beats) {
                Ok(b) => eprintln!("{name}: {:.1} {:.2} {:.2} | {:.1} {:.2} {:.2} | {:.2}", b.head.bpm, b.head.bar, b.head.sure, b.tail.bpm, b.tail.bar, b.tail.sure, b.lively),
                Err(e) => eprintln!("{name}: {e}"),
            }
        }
    }
    #[test]
    fn the_next_song_comes_with_the_bar() {
        // Clicks, two a second in the first and a little slower in the second.
        let clicks = |gap: usize| -> Vec<Pair> { (0..48000 * 12).map(|i| [if i % gap < 40 { 0.5 } else { 0.0 }; 2]).collect() };
        let (a, b) = (wav("bar-a", &clicks(24000), 48000), wav("bar-b", &clicks(25000), 48000));
        let mut s = Sound::new(|_| ());
        s.volume(0.0);
        s.load(1, file(a.clone()), 1.0, None);
        s.join(2, file(b.clone()), 1.0, Meet { bar: 0.0, long: 2.0, from: 25000.0 / 48000.0, pace: 25000.0 / 24000.0, over: 4.0 });
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && !s.with(|m| m.voices.iter().all(|v| lock(&v.flow.0).ready.len() >= READY)) {
            thread::sleep(Duration::from_millis(5));
        }
        let mut out = vec![];
        for _ in 0..600 {
            let mut some = vec![[0.0; 2]; 480];
            s.with(|m| m.pull(&mut some));
            out.extend(some);
            thread::sleep(Duration::from_millis(1));
        }
        s.with(|m| assert!(m.voices[1].waits.is_none() && m.voices[1].fade == 1.0));
        // Each click of the second lies on one of the first, also where both are heard.
        let peaks: Vec<usize> = (1..out.len()).filter(|i| out[*i][0] > 0.05 && out[i.saturating_sub(2000)..*i].iter().all(|s| s[0] <= 0.05)).collect();
        assert!(peaks.len() >= 11 && peaks.iter().all(|p| (p + 600) % 24000 < 1200), "{peaks:?}");
        drop(s);
        for p in [a, b] {
            let _ = std::fs::remove_file(p);
        }
    }
    #[test]
    fn songs_are_equally_loud() {
        let of = |by: f32| {
            let mut s: Vec<Pair> = wave(44100, 300.0, 88200).iter().map(|p| p.map(|x| x * by)).collect();
            s.extend(vec![[0.0; 2]; 88200]);
            let to = wav(&format!("level{by}"), &s, 44100);
            let r = study(file(to.clone())).unwrap();
            std::fs::remove_file(to).unwrap();
            r
        };
        let Study { look, loud: quiet, grooves, .. } = of(0.2);
        let loud = of(1.4).loud;
        assert!(grooves.len() == GROOVES && (grooves[100] - 0.0707f32.sqrt()).abs() < 0.01 && grooves[900] < 0.001);
        // Half of it is silent, which does not count.
        assert!((0.2 * 0.3535 * quiet - 0.1414).abs() < 0.004, "{quiet}");
        assert!((1.4 * 0.3535 * loud - 0.1414).abs() < 0.004, "{loud}");
        assert!(look.len() == PARTS && (look[60] - 0.1).abs() < 0.01 && look[200] < 0.001);
        assert_eq!(level(&[], 0.0), 1.0);
    }
    #[test]
    fn headphones_are_known() {
        assert_eq!(
            [(1, "Speakers (Realtek(R) Audio)"), (3, "x"), (1, "Speakers (HyperX Cloud III)"), (9, "TV")].map(|(f, n)| kind_of(f, n)),
            [Kind::Speakers, Kind::Headphones, Kind::Headphones, Kind::Screen]
        );
    }
    #[test]
    fn a_song_that_goes_leaves_the_new_one() {
        let to = wav("blend", &wave(48000, 300.0, 96000), 48000);
        let mut m = Mix {
            voices: vec![voice(file(to.clone()), |_| ()), voice(file(to.clone()), |_| ())],
            playing: true,
            volume: 1.0,
            now: 1.0,
            sleep: 1.0,
            low: 1.0,
            lower: 1.0,
            seen: VecDeque::new(),
            hush: Hush::new(RATE as f32),
            timbre: Timbre::new(),
            out: (None, 0),
            far: Far::new(),
        };
        m.voices.iter().for_each(ready);
        m.voices[0].step = -1.0 / 9600.0;
        (m.voices[1].fade, m.voices[1].step, m.voices[1].id) = (0.0, 1.0 / 4800.0, 2);
        let mut out = vec![[0.0; 2]; 9700];
        m.fill(&mut out);
        assert!(m.voices.len() == 1 && m.voices[0].id == 2 && m.voices[0].fade == 1.0);
        assert!(out.iter().all(|p| p[0].abs() <= 1.0));
        m.playing = false;
        m.fill(&mut out);
        assert!(m.now == 0.0 && out[9000][0] == 0.0);
        std::fs::remove_file(to).unwrap();
    }
    /// Whether a video at YouTube begins, several times and each time from nothing.
    #[test]
    #[ignore = "needs the network"]
    fn it_begins() {
        let (dir, id) = (std::env::var("RUSTY_DIR").unwrap(), std::env::var("RUSTY_SONG").unwrap());
        let mut bad = 0;
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            for _ in 0..6 {
                let begun = Instant::now();
                crate::tube::forget();
                let r = crate::tube::song(dir.clone().into(), id.clone())().and_then(Song::open).map(|s| s.length).map_err(|e| e.to_string());
                println!("{r:?} after {:.1} s", begun.elapsed().as_secs_f32());
                bad += r.is_err() as u32;
            }
            assert_eq!(bad, 0);
        })
        .join()
        .unwrap();
    }
    /// `RUSTY_SONG` is a file or the number of a video at YouTube, `RUSTY_DIR` where the tools go. It is silent.
    #[test]
    #[ignore = "needs sound, and for YouTube the network"]
    fn it_plays() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let song = std::env::var("RUSTY_SONG").unwrap();
        let path = PathBuf::from(&song);
        let (tx, rx) = std::sync::mpsc::channel();
        let begun = Instant::now();
        let mut s = Sound::new(move |h| drop(tx.send((h, Instant::now()))));
        s.volume(0.0);
        s.load(7, if path.exists() { file(path) } else { crate::tube::song(std::env::var("RUSTY_DIR").unwrap().into(), song) }, 1.0, None);
        s.play(true);
        let (h, t) = rx.iter().find(|h| !matches!(h.0, Heard::With(_))).unwrap();
        println!("{h:?} after {:.1} s", (t - begun).as_secs_f32());
        let Heard::Ready(7, length) = h else { panic!() };
        thread::sleep(Duration::from_secs(3));
        let level = |s: &Sound| strength(&s.seen());
        println!("at {:.2}, as loud as {:.3}", s.at().0, level(&s));
        assert!(s.at().0 > 1.5 && length > 1.0);
        for to in [length * 0.7, length * 0.3] {
            let asked = Instant::now();
            s.seek(to);
            while s.at().0 < to + 0.05 && asked.elapsed().as_secs() < 20 {
                thread::sleep(Duration::from_millis(10));
            }
            println!("at {to:.1} after {:.2} s", asked.elapsed().as_secs_f32());
            thread::sleep(Duration::from_millis(500));
            println!("as loud as {:.3}", level(&s));
            assert!((s.at().0 - to - 0.55).abs() < 0.3, "{}", s.at().0);
        }
        s.speed(1.5);
        thread::sleep(Duration::from_millis(500));
        let (a, t) = (s.at().0, Instant::now());
        thread::sleep(Duration::from_secs(2));
        println!("speed {:.2}", (s.at().0 - a) / t.elapsed().as_secs_f64());
        s.seek(length - 1.0);
        assert_eq!(rx.recv_timeout(Duration::from_secs(20)).unwrap().0, Heard::Ended(7));
    }
    /// `RUSTY_SONGS` has a folder with the same sound as `.wav` and in other formats.
    /// How much of the middle, of the sides and of the bass is left in real songs when who sings is quiet.
    #[test]
    #[ignore = "needs songs"]
    fn voices_get_quiet() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let songs = std::env::var("RUSTY_SONGS").unwrap();
        for path in songs.split('|') {
            let mut song = Song::open(file(path.into())().unwrap()).unwrap();
            let mut old: Vec<Pair> = vec![];
            while let Some(p) = song.next().unwrap() {
                old.extend(p);
                if old.len() > 60 * RATE as usize {
                    break;
                }
            }
            let mut new = old.clone();
            let mut h = Hush::new(RATE as f32);
            h.on = true;
            let begun = Instant::now();
            new.chunks_mut(480).for_each(|c| h.run(c));
            let cost = begun.elapsed().as_secs_f32() / (old.len() as f32 / RATE as f32) * 100.0;
            // The voice, the sides and the bass, from the 20th second on.
            let powers = |all: &[Pair]| {
                let mut sum = [0f32; 3];
                for c in all[(20 * RATE as usize).min(all.len() / 2)..].as_chunks::<1024>().0 {
                    let mut re: Vec<f32> = c.iter().map(|s| s[0] + s[1]).collect();
                    let mut im: Vec<f32> = c.iter().map(|s| s[0] - s[1]).collect();
                    crate::heed::fft(&mut re, &mut im);
                    for k in 1..86 {
                        let n = 1024 - k;
                        let mid = (re[k] + re[n]).powi(2) + (im[k] - im[n]).powi(2);
                        let side = (im[k] + im[n]).powi(2) + (re[n] - re[k]).powi(2);
                        match k {
                            1..=2 => sum[2] += mid,
                            6.. => (sum[0], sum[1]) = (sum[0] + mid, sum[1] + side),
                            _ => (),
                        }
                    }
                }
                sum
            };
            let (a, b) = (powers(&old), powers(&new));
            let db = |i: usize| 10.0 * ((b[i] + 1e-9) / (a[i] + 1e-9)).log10();
            println!("middle {:.1} dB, sides {:.1}, bass {:.1}, flat {}, {cost:.1} % of a core", db(0), db(1), db(2), h.flat());
        }
    }
    #[test]
    #[ignore = "needs songs"]
    fn formats_sound_the_same() {
        let all = |mut s: Song| {
            let mut out = vec![];
            while let Some(p) = s.next().unwrap() {
                out.extend(p);
            }
            out
        };
        let dir = PathBuf::from(std::env::var("RUSTY_SONGS").unwrap());
        let open = |p: &PathBuf| Song::open(file(p.clone())().unwrap()).unwrap();
        let plain = all(open(&dir.join("plain.wav")));
        // How alike two sounds are, 1 is the same.
        let like = |a: &[Pair], b: &[Pair]| {
            let of = |a: &[Pair], b: &[Pair]| a.iter().zip(b).map(|(a, b)| (a[0] * b[0] + a[1] * b[1]) as f64).sum::<f64>();
            of(a, b) / (of(a, a) * of(b, &b[..a.len().min(b.len())])).sqrt()
        };
        let mut ok = true;
        for f in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e != "wav") && std::env::var("RUSTY_SONG").is_ok_and(|n| f.ends_with(n))) {
            let s = open(&f);
            let (length, begun) = (s.length, Instant::now());
            let whole = all(s);
            let took = begun.elapsed();
            let same = like(&whole, &plain);
            println!("{:?}: {length:.2} s, {} of {} samples, alike {same:.4}, {took:.0?}", f.file_name().unwrap(), whole.len(), plain.len());
            assert!(same > 0.95 && whole.len().abs_diff(plain.len()) < 2000);
            let mut s = open(&f);
            for to in [7.5, 2.25, 2.0, 9.0, 0.5, 0.0, 5.0] {
                s.seek(to).unwrap();
                // Now and then it goes somewhere else at once.
                if to == 2.0 {
                    continue;
                }
                let part: Vec<Pair> = std::iter::from_fn(|| s.next().unwrap()).flatten().take(24000).collect();
                // The time in some files is only good to a thousandth of a second.
                let near = |off: i64| plain.get(((to * 48000.0) as i64 + off) as usize..).map_or(0.0, |p| like(&part, p));
                let off = (-60..=60).max_by(|a, b| near(*a).total_cmp(&near(*b))).unwrap();
                println!("  from {to}: alike {:.4}, {off} samples off", near(off));
                ok &= near(off) > 0.95;
            }
        }
        assert!(ok);
    }
    #[test]
    fn what_is_no_song_says_so() {
        let to = std::env::temp_dir().join(format!("rusty-none-{}.mp3", std::process::id()));
        std::fs::write(&to, "no sound").unwrap();
        assert!(Song::open(file(to.clone())().unwrap()).is_err());
        std::fs::remove_file(to).unwrap();
    }
}
