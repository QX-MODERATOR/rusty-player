//! Lyrics for songs nobody has written them down for: Whisper listens to the file, here on this PC, and says which
//! words it hears and when. It is large, so only one of the two editions brings it. That one carries it behind its
//! own code and lays it down in the folder of the player once; from then on the small edition can use it too.
use crate::remote;
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};
use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
use windows::Win32::{
    Foundation::HANDLE,
    System::Threading::{
        ProcessPowerThrottling, SetProcessInformation, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE,
    },
};

type Tried<T> = Result<T, Box<dyn Error>>;
const MODEL: &str = "ggml-large-v3-turbo-q5_0.bin";
const ENGINE: &str = "whisper-cli.exe";
/// The last bytes of the edition that brings it; before them is how long the list is, and before that the list.
const END: &[u8; 8] = b"RUSTYAI1";
/// What Whisper hears each second.
pub const RATE: u32 = 16_000;
/// Said by Whisper when nobody sings: it has learned from subtitles.
const NOBODY: &[&str] = &["نانسي قنقر", "اشتركوا في القناة", "amara.org", "subtitles by", "thanks for watching", "thank you for watching", "sous-titr", "untertitel"];

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Part {
    name: String,
    size: u64,
}
fn home(dir: &Path) -> PathBuf {
    dir.join("whisper")
}
/// Whether it can be used.
pub fn ready(dir: &Path) -> bool {
    let h = home(dir);
    h.join("parts.json").is_file() && h.join(MODEL).is_file() && h.join(ENGINE).is_file()
}
/// Where a program ends, without the signature behind it.
fn whole(f: &mut File) -> Option<u64> {
    let all = f.metadata().ok()?.len();
    let mut head = vec![];
    f.seek(SeekFrom::Start(0)).ok()?;
    f.take(4096).read_to_end(&mut head).ok()?;
    let word = |at: usize| Some(u32::from_le_bytes(head.get(at..at.checked_add(4)?)?.try_into().ok()?) as u64);
    // The fifth of the tables in a program of 64 bits says where the signature is.
    let signed = (|| {
        let at = word(0x3c)? as usize;
        (word(at)? == 0x4550 && word(at.checked_add(24)?)? & 0xffff == 0x20b).then_some(())?;
        Some((word(at + 168)?, word(at + 172)?))
    })();
    let Some((at, _)) = signed.filter(|(at, size)| *at > 16 && *size > 0 && at + size <= all) else { return Some(all) };
    // It begins at a multiple of eight, and what is before it was filled up with zeros.
    let mut last = [0; 8];
    f.seek(SeekFrom::Start(at - 8)).ok()?;
    f.read_exact(&mut last).ok()?;
    Some(at - last.iter().rev().take_while(|b| **b == 0).count() as u64)
}
/// What a program carries, and where that begins.
fn carried(exe: &Path) -> Option<(Vec<Part>, u64)> {
    let mut f = File::open(exe).ok()?;
    let all = whole(&mut f)?;
    f.seek(SeekFrom::Start(all.checked_sub(16)?)).ok()?;
    let mut tail = [0; 16];
    f.read_exact(&mut tail).ok()?;
    let long = u64::from_le_bytes(tail[..8].try_into().ok()?);
    if &tail[8..] != END || long > 1 << 16 {
        return None;
    }
    let list = all.checked_sub(16 + long)?;
    f.seek(SeekFrom::Start(list)).ok()?;
    let mut text = vec![0; long as usize];
    f.read_exact(&mut text).ok()?;
    let parts: Vec<Part> = serde_json::from_slice(&text).ok()?;
    let plain = |n: &str| !n.is_empty() && !n.contains(['/', '\\', ':']) && n != "..";
    let size = parts.iter().try_fold(0u64, |n, p| n.checked_add(p.size))?;
    parts.iter().all(|p| plain(&p.name)).then_some((parts, list.checked_sub(size)?))
}
/// Whether this program brings something that is not in the folder yet.
pub fn brings(exe: &Path, dir: &Path) -> bool {
    carried(exe).is_some_and(|(parts, _)| fs::read(home(dir).join("parts.json")).ok().and_then(|t| serde_json::from_slice::<Vec<Part>>(&t).ok()) != Some(parts))
}
/// Lay it down. It is there as a whole or not at all.
pub fn unpack(exe: &Path, dir: &Path) -> Tried<()> {
    let (parts, start) = carried(exe).ok_or("nothing to unpack")?;
    let half = dir.join(format!("whisper.{}.part", std::process::id()));
    let laid = (|| -> Tried<()> {
        fs::create_dir_all(&half)?;
        let mut f = File::open(exe)?;
        f.seek(SeekFrom::Start(start))?;
        for p in &parts {
            if io::copy(&mut (&mut f).take(p.size), &mut File::create(half.join(&p.name))?)? != p.size {
                return Err("the file is not whole".into());
            }
        }
        fs::write(half.join("parts.json"), serde_json::to_vec(&parts)?)?;
        if home(dir).exists() {
            fs::remove_dir_all(home(dir))?;
        }
        Ok(fs::rename(&half, home(dir))?)
    })();
    if laid.is_err() {
        let _ = fs::remove_dir_all(&half);
    }
    laid
}
/// Make the large edition: this program with all files of a folder behind it.
pub fn pack(exe: &Path, folder: &Path, out: &Path) -> Tried<()> {
    let mut files: Vec<_> = fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?.into_iter().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    let mut to = File::create(out)?;
    io::copy(&mut File::open(exe)?, &mut to)?;
    let mut parts = vec![];
    for f in files {
        let size = io::copy(&mut File::open(&f)?, &mut to)?;
        parts.push(Part { name: f.file_name().unwrap_or_default().to_string_lossy().into_owned(), size });
    }
    let list = serde_json::to_vec(&parts)?;
    to.write_all(&list)?;
    to.write_all(&(list.len() as u64).to_le_bytes())?;
    Ok(to.write_all(END)?)
}

/// Writes for one song at a time. Whoever asks for another one ends the one before.
#[derive(Clone, Default)]
pub struct Scribe(Arc<Mutex<(u32, Option<Child>)>>);
impl Scribe {
    pub fn stop(&self) {
        let mut now = self.0.lock().unwrap();
        now.0 += 1;
        if let Some(mut c) = now.1.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    /// `heard` gets everything until now, whenever there is a new line. Lyrics that are complete are kept.
    pub fn write(&self, dir: &Path, song: &Path, heard: impl Fn(String)) -> Tried<()> {
        self.stop();
        let turn = self.0.lock().unwrap().0;
        let file = kept(dir, song);
        if let Ok(words) = fs::read_to_string(&file) {
            if !words.is_empty() {
                heard(words);
            }
            return Ok(());
        }
        let home = home(dir);
        // Names of files in other scripts would not arrive as they are, so it gets one that always does.
        let sound = home.join(format!("song-{turn}.wav"));
        let done = (|| -> Tried<Option<String>> {
            listen(song, &sound)?;
            let arabic = song.file_stem().unwrap_or_default().to_string_lossy().chars().any(|c| ('\u{620}'..='\u{6ff}').contains(&c));
            let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 3).clamp(2, 8)).to_string();
            let out = {
                let mut now = self.0.lock().unwrap();
                if now.0 != turn {
                    return Ok(None);
                }
                // Without what it has heard before (`-mc`), or it may say one line for ever.
                let mut child = Command::new(home.join(ENGINE))
                    .current_dir(&home)
                    .args(["-m", MODEL, "-l", if arabic { "ar" } else { "auto" }, "-t", &threads, "-np", "-mc", "0", "-f"])
                    .arg(sound.file_name().unwrap_or_default())
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0)
                    .spawn()?;
                hurry(&child);
                let out = child.stdout.take().ok_or("it says nothing")?;
                now.1 = Some(child);
                out
            };
            let mut sheet = Sheet::default();
            for line in BufReader::new(out).split(b'\n') {
                if sheet.add(&String::from_utf8_lossy(&line?)) && self.0.lock().unwrap().0 == turn {
                    heard(sheet.text());
                }
            }
            let mut now = self.0.lock().unwrap();
            if now.0 != turn {
                return Ok(None);
            }
            let end = now.1.take().ok_or("it is gone")?.wait()?;
            if !end.success() {
                return Err(format!("Whisper ended with {end}").into());
            }
            Ok(Some(sheet.text()))
        })();
        let _ = fs::remove_file(&sound);
        if let Some(words) = done? {
            fs::create_dir_all(file.parent().unwrap_or(dir))?;
            fs::write(file, words)?;
        }
        Ok(())
    }
}
/// Windows runs what has no window on the slow cores to save power, where a song takes longer than it plays.
fn hurry(child: &Child) {
    let full = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED, StateMask: 0 };
    let done = unsafe { SetProcessInformation(HANDLE(child.as_raw_handle()), ProcessPowerThrottling, &full as *const _ as _, size_of_val(&full) as u32) };
    if let Err(e) = done {
        eprintln!("Whisper may be slow {e}");
    }
}
fn kept(dir: &Path, song: &Path) -> PathBuf {
    dir.join("lyrics").join(remote::id(song) + ".heard")
}

/// What was heard until now, as LRC.
#[derive(Default)]
struct Sheet {
    lines: Vec<(f64, String)>,
    end: f64,
    same: usize,
}
impl Sheet {
    /// `[00:00:30.000 --> 00:00:41.460]   words`. Says whether there is something new.
    fn add(&mut self, line: &str) -> bool {
        let Some((times, words)) = line.trim().strip_prefix('[').and_then(|l| l.split_once(']')) else { return false };
        let Some((from, to)) = times.split_once("-->") else { return false };
        let (Some(from), Some(to)) = (time(from), time(to)) else { return false };
        let words = words.trim().trim_matches(['♪', '-', ' ']);
        let lower = words.to_lowercase();
        // `[موسيقى]` and `(Music)` are no words.
        let sign = |a, b| words.starts_with(a) && words.ends_with(b);
        if words.is_empty() || sign('[', ']') || sign('(', ')') || sign('*', '*') || ["موسيقى", "music"].contains(&lower.as_str()) || NOBODY.iter().any(|n| lower.contains(n)) {
            return false;
        }
        // It may say the same for ever when it has lost the song.
        self.same = if self.lines.last().is_some_and(|l| l.1 == words) { self.same + 1 } else { 0 };
        if self.same > 5 {
            return false;
        }
        if !self.lines.is_empty() && from - self.end > 4. {
            self.lines.push((self.end, String::new()));
        }
        self.lines.push((from, words.to_owned()));
        self.end = to;
        true
    }
    fn text(&self) -> String {
        self.lines.iter().map(|(t, w)| format!("[{:02}:{:05.2}]{w}\n", (t / 60.) as u32, t % 60.)).collect()
    }
}
fn time(s: &str) -> Option<f64> {
    s.trim().split(':').try_fold(0., |n, p| Some(n * 60. + p.parse::<f64>().ok()?))
}

/// Every moment of a song, one after the other: how many there are each second, and what each channel has.
pub fn heard(song: &Path, mut each: impl FnMut(u32, &[f32])) -> Tried<()> {
    let source = MediaSourceStream::new(Box::new(File::open(song)?), Default::default());
    let mut file = symphonia::default::get_probe().format(&Hint::new(), source, &FormatOptions::default(), &MetadataOptions::default())?.format;
    let track = file.tracks().iter().find(|t| t.codec_params.sample_rate.is_some()).ok_or("no sound")?.clone();
    let mut decoder = crate::opus::CODECS.make(&track.codec_params, &DecoderOptions::default())?;
    while let Ok(packet) = file.next_packet() {
        if packet.track_id() != track.id {
            continue;
        }
        let Ok(sound) = decoder.decode(&packet) else { continue };
        let spec = *sound.spec();
        let mut samples = SampleBuffer::<f32>::new(sound.capacity() as u64, spec);
        samples.copy_interleaved_ref(sound);
        samples.samples().chunks_exact(spec.channels.count().max(1)).for_each(|all| each(spec.rate, all));
    }
    Ok(())
}
/// The sound as Whisper wants it: one channel, 16000 times a second.
fn listen(song: &Path, to: &Path) -> Tried<()> {
    let mut thin: Option<Thin> = None;
    let mut out: Vec<i16> = vec![];
    heard(song, |rate, all| thin.get_or_insert_with(|| Thin::new(rate)).add(all.iter().sum::<f32>() / all.len() as f32, &mut out))?;
    if out.len() < RATE as usize {
        return Err("no sound".into());
    }
    let size = out.len() as u32 * 2;
    let mut f = io::BufWriter::new(File::create(to)?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + size).to_le_bytes())?;
    f.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
    f.write_all(&RATE.to_le_bytes())?;
    f.write_all(&(RATE * 2).to_le_bytes())?;
    f.write_all(b"\x02\0\x10\0data")?;
    f.write_all(&size.to_le_bytes())?;
    for s in out {
        f.write_all(&s.to_le_bytes())?;
    }
    Ok(f.flush()?)
}
/// Fewer samples each second. Each is the middle of those it stands for, so high sounds do not turn into others.
pub struct Thin {
    step: f64,
    left: f64,
    sum: f64,
}
impl Thin {
    pub fn new(rate: u32) -> Thin {
        let step = rate as f64 / RATE as f64;
        Thin { step, left: step, sum: 0. }
    }
    pub fn add(&mut self, s: f32, out: &mut Vec<i16>) {
        let mut has = 1.;
        while has >= self.left {
            self.sum += s as f64 * self.left;
            out.push((self.sum / self.step * 32767.).clamp(-32768., 32767.) as i16);
            has -= self.left;
            (self.left, self.sum) = (self.step, 0.);
        }
        self.sum += s as f64 * has;
        self.left -= has;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_whisper_says_becomes_lyrics() {
        let mut s = Sheet::default();
        assert!(!s.add("[00:00:00.000 --> 00:00:29.980]   ترجمة نانسي قنقر"));
        assert!(!s.add("[00:00:01.000 --> 00:00:02.000]  [موسيقى]") && !s.add("whisper: loading") && !s.add(""));
        assert!(s.add("[00:00:30.000 --> 00:00:41.460]   مالك مش باين"));
        assert!(s.add("[00:00:41.460 --> 00:00:50.000]  ♪ Hello ♪\r"));
        assert!(s.add("[00:01:03.420 --> 00:01:08.640]  Again"));
        assert_eq!(s.text(), "[00:30.00]مالك مش باين\n[00:41.46]Hello\n[00:50.00]\n[01:03.42]Again\n");
        assert_eq!((0..20).filter(|_| s.add("[00:01:10.000 --> 00:01:11.000] la")).count(), 6);
    }
    /// `RUSTY_DIR` is a folder of the player with Whisper in it, `RUSTY_SONG` a song.
    #[test]
    #[ignore = "needs the large edition"]
    fn whisper_writes() {
        let of = |k: &str| PathBuf::from(std::env::var(k).unwrap());
        let start = std::time::Instant::now();
        let tell = |w: String| println!("{:.0} s: {} lines, {:?}", start.elapsed().as_secs_f32(), w.lines().count(), w.lines().last());
        println!("{:?} {:?}", Scribe::default().write(&of("RUSTY_DIR"), &of("RUSTY_SONG"), tell), start.elapsed());
    }
    #[test]
    fn fewer_samples_of_the_same_sound() {
        for rate in [48_000, 44_100, 16_000, 8_000] {
            let (mut t, mut out) = (Thin::new(rate), vec![]);
            (0..rate).for_each(|_| t.add(0.5, &mut out));
            assert!((out.len() as i64 - RATE as i64).abs() < 3, "{rate}: {}", out.len());
            assert!(out.iter().all(|s| (s - 16383).abs() < 3));
        }
    }
    #[test]
    fn it_is_carried_and_laid_down() {
        let dir = std::env::temp_dir().join(format!("rusty-scribe-{}", std::process::id()));
        let from = dir.join("from");
        fs::create_dir_all(&from).unwrap();
        let (exe, big) = (dir.join("a.exe"), dir.join("b.exe"));
        fs::write(&exe, b"MZ the program itself, which is longer than the end").unwrap();
        fs::write(from.join(MODEL), vec![7; 100_000]).unwrap();
        fs::write(from.join(ENGINE), b"engine").unwrap();
        assert!(!brings(&exe, &dir));
        pack(&exe, &from, &big).unwrap();
        assert!(brings(&big, &dir) && !ready(&dir));
        // It is still found when the program is signed.
        let mut code = vec![0; 300];
        (code[0x3c], code[88], code[89]) = (64, 0x0b, 2);
        code[64..66].copy_from_slice(b"PE");
        let signed = dir.join("c.exe");
        fs::write(&signed, &code).unwrap();
        pack(&signed, &from, &big).unwrap();
        let mut all = fs::read(&big).unwrap();
        all.resize(all.len().next_multiple_of(8), 0);
        let at = all.len() as u32;
        all[64 + 168..64 + 172].copy_from_slice(&at.to_le_bytes());
        all[64 + 172..64 + 176].copy_from_slice(&64u32.to_le_bytes());
        all.extend([9; 64]);
        fs::write(&big, all).unwrap();
        assert!(brings(&big, &dir));
        unpack(&big, &dir).unwrap();
        assert!(ready(&dir) && !brings(&big, &dir));
        assert_eq!(fs::read(home(&dir).join(MODEL)).unwrap(), vec![7; 100_000]);
        assert_eq!(fs::read(home(&dir).join(ENGINE)).unwrap(), b"engine");
        assert!(unpack(&exe, &dir).is_err() && ready(&dir));
        fs::remove_dir_all(dir).unwrap();
    }
}
