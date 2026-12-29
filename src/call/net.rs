//! How speech looks to the model: 320 numbers for each 40 milliseconds, alike for alike sounds in any language. The
//! engine keeps these for itself, so the same model is asked directly, through the ONNX Runtime beside it.
use crate::heed::fft;
use std::{
    collections::VecDeque,
    error::Error,
    ffi::{c_char, c_void, CStr, CString},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows::{
    core::{s, HSTRING},
    Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH},
};

pub const SIZE: usize = 320;
pub type Look = [f32; SIZE];
/// So many of them make a second.
pub const PACE: usize = 25;

/// Bands of a hundredth of a second, how many of those are looked at together, and how many of them are new.
const BANDS: usize = 80;
const WINDOW: usize = 45;
const HOP: usize = 32;
type Band = [f32; BANDS];

type Any = *mut c_void;
type Status = *mut c_void;
/// What the model keeps from one time to the next: names and shapes, as they are in its file.
fn kept() -> Vec<(String, Vec<i64>)> {
    let mut all = vec![];
    for (i, (time, key, value)) in [(64, 128, 48), (32, 128, 48), (16, 128, 48), (8, 256, 96), (16, 128, 48), (32, 128, 48)].into_iter().enumerate() {
        all.push((format!("cached_key_{i}"), vec![time, 1, key]));
        all.push((format!("cached_nonlin_attn_{i}"), vec![1, 1, time, 96]));
        all.push((format!("cached_val1_{i}"), vec![time, 1, value]));
        all.push((format!("cached_val2_{i}"), vec![time, 1, value]));
        all.push((format!("cached_conv1_{i}"), vec![1, 128, 7]));
        all.push((format!("cached_conv2_{i}"), vec![1, 128, 7]));
    }
    all.push(("embed_states".into(), vec![1, 128, 3, 19]));
    all
}

/// `OrtApi` is a table of functions whose places never change.
struct Table(*const *const c_void);
impl Table {
    unsafe fn at<T: Copy>(&self, i: usize) -> T {
        std::mem::transmute_copy(&*self.0.add(i))
    }
    fn check(&self, s: Status) -> Result<(), Box<dyn Error>> {
        if s.is_null() {
            return Ok(());
        }
        unsafe {
            let text: unsafe extern "C" fn(Status) -> *const c_char = self.at(2);
            let e = CStr::from_ptr(text(s)).to_string_lossy().into_owned();
            self.free(93, s);
            Err(e.into())
        }
    }
    unsafe fn free(&self, how: usize, what: Any) {
        let f: unsafe extern "C" fn(Any) = self.at(how);
        f(what)
    }
}
pub struct Net {
    api: Table,
    env: Any,
    session: Any,
    memory: Any,
    kept: Vec<(String, Vec<i64>)>,
    names: [Vec<CString>; 2],
}
type Values = Vec<Vec<f32>>;

impl Net {
    pub fn new(dir: &Path) -> Result<Net, Box<dyn Error>> {
        #[repr(C)]
        struct Base {
            api: unsafe extern "C" fn(u32) -> *const *const c_void,
            version: *const c_void,
        }
        unsafe {
            let l = LoadLibraryExW(&HSTRING::from(dir.join("onnxruntime.dll").as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH)?;
            let f = GetProcAddress(l, s!("OrtGetApiBase")).ok_or("the engine is another one")?;
            let base: unsafe extern "C" fn() -> *const Base = std::mem::transmute(f);
            let api = Table(((*base()).api)(20));
            if api.0.is_null() {
                return Err("the engine is another one".into());
            }
            let kept = kept();
            let all = |first: &str, new: &str| -> Vec<CString> {
                let more = kept.iter().map(|k| format!("{new}{}", k.0)).chain([format!("{new}processed_lens")]);
                [first.to_string()].into_iter().chain(more).filter_map(|n| CString::new(n).ok()).collect()
            };
            let names = [all("x", ""), all("encoder_out", "new_")];
            let mut n = Net { api, env: null_mut(), session: null_mut(), memory: null_mut(), kept, names };
            let mut options = null_mut();
            let env: unsafe extern "C" fn(i32, *const c_char, *mut Any) -> Status = n.api.at(3);
            n.api.check(env(3, c"rusty".as_ptr(), &mut n.env))?;
            let new: unsafe extern "C" fn(*mut Any) -> Status = n.api.at(10);
            n.api.check(new(&mut options))?;
            let threads: unsafe extern "C" fn(Any, i32) -> Status = n.api.at(24);
            let path: Vec<u16> = dir.join("encoder.onnx").as_os_str().encode_wide().chain([0]).collect();
            let open: unsafe extern "C" fn(Any, *const u16, Any, *mut Any) -> Status = n.api.at(7);
            let done = n.api.check(threads(options, 1)).and_then(|()| n.api.check(open(n.env, path.as_ptr(), options, &mut n.session)));
            n.api.free(100, options);
            done?;
            let memory: unsafe extern "C" fn(i32, i32, *mut Any) -> Status = n.api.at(69);
            n.api.check(memory(1, 0, &mut n.memory))?;
            Ok(n)
        }
    }
    fn value<T>(&self, data: &mut [T], shape: &[i64], kind: i32) -> Result<Any, Box<dyn Error>> {
        let mut v = null_mut();
        unsafe {
            let new: unsafe extern "C" fn(Any, Any, usize, *const i64, usize, i32, *mut Any) -> Status = self.api.at(49);
            self.api.check(new(self.memory, data.as_mut_ptr() as _, size_of_val(data), shape.as_ptr(), shape.len(), kind, &mut v))?;
        }
        Ok(v)
    }
    fn run(&self, seen: &mut [f32], old: &mut Values, count: &mut [i64; 1], to: &mut Vec<Look>) -> Result<(), Box<dyn Error>> {
        let mut given = vec![self.value(seen, &[1, WINDOW as i64, BANDS as i64], 1)?];
        for (v, (_, shape)) in old.iter_mut().zip(&self.kept) {
            given.push(self.value(v, shape, 1)?);
        }
        given.push(self.value(count, &[1], 7)?);
        let [ins, outs] = [0, 1].map(|i| self.names[i].iter().map(|n| n.as_ptr()).collect::<Vec<_>>());
        let mut got: Vec<Any> = vec![null_mut(); outs.len()];
        unsafe {
            type Run = unsafe extern "C" fn(Any, *const c_void, *const *const c_char, *const Any, usize, *const *const c_char, usize, *mut Any) -> Status;
            let run: Run = self.api.at(9);
            let done = self.api.check(run(self.session, null(), ins.as_ptr(), given.as_ptr(), given.len(), outs.as_ptr(), outs.len(), got.as_mut_ptr()));
            given.into_iter().for_each(|v| self.api.free(96, v));
            done?;
            let data = |v: Any| -> Result<*const f32, Box<dyn Error>> {
                let get: unsafe extern "C" fn(Any, *mut *mut c_void) -> Status = self.api.at(51);
                let mut p = null_mut();
                self.api.check(get(v, &mut p))?;
                Ok(p as _)
            };
            let new = std::slice::from_raw_parts(data(got[0])?, HOP / 4 * SIZE);
            to.extend(new.as_chunks::<SIZE>().0);
            for (o, v) in old.iter_mut().zip(&got[1..]) {
                let new = std::slice::from_raw_parts(data(*v)?, o.len());
                o.copy_from_slice(new);
            }
            count[0] = *(data(got[got.len() - 1])? as *const i64);
            got.into_iter().for_each(|v| self.api.free(96, v));
        }
        Ok(())
    }
}
impl Drop for Net {
    fn drop(&mut self) {
        unsafe {
            for (how, what) in [(94, self.memory), (95, self.session), (92, self.env)] {
                if !what.is_null() {
                    self.api.free(how, what);
                }
            }
        }
    }
}

/// Speech, as it comes in, to what it looks like.
pub struct Eye<'a> {
    net: &'a Net,
    old: Values,
    count: [i64; 1],
    /// Samples from `from` on, and how many bands were made of them.
    sound: VecDeque<f32>,
    from: usize,
    made: usize,
    bands: VecDeque<Band>,
    window: Vec<f32>,
    mel: Vec<Vec<(usize, f32)>>,
}
const LONG: usize = 400;
const STEP: usize = 160;
const N: usize = 512;
impl<'a> Eye<'a> {
    pub fn new(net: &'a Net) -> Eye<'a> {
        let old = net.kept.iter().map(|k| vec![0.0; k.1.iter().product::<i64>() as usize]).collect();
        let window = (0..LONG).map(|i| (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (LONG - 1) as f32).cos()).powf(0.85)).collect();
        // Bands as wide as the ear hears them.
        let mel = |hz: f32| 1127.0 * (1.0 + hz / 700.0).ln();
        let (low, high) = (mel(20.0), mel(7600.0));
        let wide = (high - low) / (BANDS + 1) as f32;
        let bands = (0..BANDS).map(|b| {
            let left = low + b as f32 * wide;
            let part = |k: usize| {
                let m = (mel(k as f32 * super::RATE as f32 / N as f32) - left) / wide;
                Some((k, if m <= 1.0 { m } else { 2.0 - m })).filter(|p| p.1 > 0.0)
            };
            (0..N / 2).filter_map(part).collect()
        });
        Eye { net, old, count: [0], sound: VecDeque::new(), from: 0, made: 0, bands: VecDeque::new(), window, mel: bands.collect() }
    }
    fn band(&self, n: usize) -> Band {
        let at = |i: isize| self.sound[(if i < 0 { -i - 1 } else { i }) as usize - self.from];
        let first = (n * STEP + STEP / 2) as isize - (LONG / 2) as isize;
        let mut s: Vec<f32> = (0..LONG as isize).map(|i| at(first + i)).collect();
        let mean = s.iter().sum::<f32>() / LONG as f32;
        s.iter_mut().for_each(|s| *s -= mean);
        for i in (0..LONG).rev() {
            s[i] -= 0.97 * s[i.saturating_sub(1)];
        }
        let (mut re, mut im) = ([0.0f32; N], [0.0f32; N]);
        for (r, (s, w)) in re.iter_mut().zip(s.iter().zip(&self.window)) {
            *r = s * w;
        }
        fft(&mut re, &mut im);
        std::array::from_fn(|b| self.mel[b].iter().map(|(k, w)| (re[*k] * re[*k] + im[*k] * im[*k]) * w).sum::<f32>().max(f32::EPSILON).ln())
    }
    pub fn see(&mut self, sound: &[f32], to: &mut Vec<Look>) -> Result<(), Box<dyn Error>> {
        self.sound.extend(sound);
        while self.made * STEP + STEP / 2 + LONG / 2 <= self.from + self.sound.len() {
            self.bands.push_back(self.band(self.made));
            self.made += 1;
            let done = (self.made * STEP).saturating_sub(LONG);
            if done > self.from {
                self.sound.drain(..done - self.from);
                self.from = done;
            }
        }
        while self.bands.len() >= WINDOW {
            let mut seen: Vec<f32> = self.bands.iter().take(WINDOW).flatten().copied().collect();
            self.net.run(&mut seen, &mut self.old, &mut self.count, to)?;
            self.bands.drain(..HOP);
        }
        Ok(())
    }
}
