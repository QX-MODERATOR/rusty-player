//! sherpa-onnx finds words in sound while it comes in. It is a library in C, so it is loaded when it is wanted,
//! and only if it is exactly the one this was written for.
use std::{
    error::Error,
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
    ptr::null,
};
use windows::{
    core::{s, HSTRING, PCSTR},
    Win32::{
        Foundation::HMODULE,
        System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH},
    },
};

type Text = *const c_char;
/// As in `c-api.h` of version 2.0.4. What is not needed is null.
#[repr(C)]
struct Config {
    rate: i32,
    bands: i32,
    encoder: Text,
    decoder: Text,
    joiner: Text,
    _others: [Text; 3],
    tokens: Text,
    threads: i32,
    provider: Text,
    debug: i32,
    _kind: [Text; 3],
    tokens_text: Text,
    tokens_size: i32,
    _more: [Text; 3],
    paths: i32,
    blanks: i32,
    score: f32,
    threshold: f32,
    words_file: Text,
    words: Text,
    words_size: i32,
}
type Any = *const c_void;
struct Calls {
    stream: unsafe extern "C" fn(Any, Text) -> Any,
    accept: unsafe extern "C" fn(Any, i32, *const f32, i32),
    ready: unsafe extern "C" fn(Any, Any) -> i32,
    decode: unsafe extern "C" fn(Any, Any),
    result: unsafe extern "C" fn(Any, Any) -> *const Text,
    free_result: unsafe extern "C" fn(*const Text),
    free_stream: unsafe extern "C" fn(Any),
    free: unsafe extern "C" fn(Any),
}
pub struct Engine {
    calls: Calls,
    own: Any,
}
/// What is heard, by one who waits for certain words.
pub struct Stream<'a> {
    of: &'a Engine,
    own: Any,
}

fn call<T: Copy>(from: HMODULE, name: PCSTR) -> Result<T, Box<dyn Error>> {
    let f = unsafe { GetProcAddress(from, name) }.ok_or("the engine is another one")?;
    assert_eq!(size_of::<T>(), size_of_val(&f));
    // Its type is that of the header.
    Ok(unsafe { std::mem::transmute_copy(&f) })
}
impl Engine {
    /// `dir` holds the engine and the three parts of the voice model.
    pub fn new(dir: &Path, tokens: &str) -> Result<Engine, Box<dyn Error>> {
        let load = |name: &str| unsafe { LoadLibraryExW(&HSTRING::from(dir.join(name).as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH) };
        load("onnxruntime.dll")?;
        let l = load("sherpa-onnx-c-api.dll")?;
        let new: unsafe extern "C" fn(*const Config) -> Any = call(l, s!("SherpaOnnxCreateKeywordSpotter"))?;
        let calls = Calls {
            stream: call(l, s!("SherpaOnnxCreateKeywordStreamWithKeywords"))?,
            accept: call(l, s!("SherpaOnnxOnlineStreamAcceptWaveform"))?,
            ready: call(l, s!("SherpaOnnxIsKeywordStreamReady"))?,
            decode: call(l, s!("SherpaOnnxDecodeKeywordStream"))?,
            result: call(l, s!("SherpaOnnxGetKeywordResult"))?,
            free_result: call(l, s!("SherpaOnnxDestroyKeywordResult"))?,
            free_stream: call(l, s!("SherpaOnnxDestroyOnlineStream"))?,
            free: call(l, s!("SherpaOnnxDestroyKeywordSpotter"))?,
        };
        let part = |name: &str| CString::new(dir.join(name).to_str().ok_or("a strange folder")?).map_err(Box::<dyn Error>::from);
        let (encoder, decoder, joiner) = (part("encoder.onnx")?, part("decoder.onnx")?, part("joiner.onnx")?);
        // Each stream brings its own words, but it wants some for all of them.
        let (tokens, words, cpu) = (CString::new(tokens.replace('\r', ""))?, CString::new(super::spoken("hey rusty never mind", 1.5))?, c"cpu");
        let c = Config {
            rate: super::RATE as i32,
            bands: 80,
            encoder: encoder.as_ptr(),
            decoder: decoder.as_ptr(),
            joiner: joiner.as_ptr(),
            _others: [null(); 3],
            tokens: null(),
            threads: 1,
            provider: cpu.as_ptr(),
            debug: 0,
            _kind: [null(); 3],
            tokens_text: tokens.as_ptr(),
            tokens_size: tokens.as_bytes().len() as i32,
            _more: [null(); 3],
            paths: 8,
            blanks: 1,
            score: 1.0,
            threshold: 0.1,
            words_file: null(),
            words: words.as_ptr(),
            words_size: words.as_bytes().len() as i32,
        };
        let own = unsafe { new(&c) };
        if own.is_null() {
            return Err("the engine does not start".into());
        }
        Ok(Engine { calls, own })
    }
    /// `words`: each as `spoken` writes it, with a line between them.
    pub fn stream(&self, words: &str) -> Stream<'_> {
        let words = CString::new(words.replace('\n', "/")).unwrap_or_default();
        Stream { of: self, own: unsafe { (self.calls.stream)(self.own, words.as_ptr()) } }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { (self.calls.free)(self.own) }
    }
}
impl Stream<'_> {
    /// More sound. What was found in it, if anything.
    pub fn hear(&mut self, sound: &[f32]) -> Option<String> {
        if self.own.is_null() {
            return None;
        }
        let (c, e) = (&self.of.calls, self.of.own);
        let mut found = None;
        unsafe {
            (c.accept)(self.own, super::RATE as i32, sound.as_ptr(), sound.len() as i32);
            while (c.ready)(e, self.own) != 0 {
                (c.decode)(e, self.own);
                let r = (c.result)(e, self.own);
                if let Some(word) = r.as_ref().filter(|w| !w.is_null() && *(**w) != 0) {
                    found.get_or_insert_with(|| CStr::from_ptr(*word).to_string_lossy().replace('_', " "));
                }
                if !r.is_null() {
                    (c.free_result)(r);
                }
            }
        }
        found
    }
}
impl Drop for Stream<'_> {
    fn drop(&mut self) {
        if !self.own.is_null() {
            unsafe { (self.of.calls.free_stream)(self.own) }
        }
    }
}
