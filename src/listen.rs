//! What a recording is, from its sound. A short code is made of the first two minutes and AcoustID is asked
//! who knows it; the sound itself stays here. That needs two keys: one for the program, which whoever wants this
//! puts into `acoustid.key` themselves, and one of their own, which they allow once in the browser. Without the
//! file there is nothing of this to be seen.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};
use serde_json::Value;
use std::{fs, fs::File, path::Path, thread, time::Duration};
use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};

type Tried<T> = Result<T, Box<dyn std::error::Error>>;
const SECONDS: u64 = 120;
/// Of 1. Less may be another recording.
const SURE: f64 = 0.8;

/// The key of the program, if somebody has put one there.
pub fn key(dir: &Path) -> Option<String> {
    fs::read_to_string(dir.join("acoustid.key")).ok().and_then(|k| valid(&k))
}
fn valid(k: &str) -> Option<String> {
    let k = k.trim_start_matches('\u{feff}').trim().to_owned();
    (!k.is_empty() && k.len() <= 64 && k.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(k)
}
/// The one of the person, once they have allowed it.
pub fn person(dir: &Path) -> Option<String> {
    fs::read_to_string(dir.join("acoustid.user")).ok().and_then(|k| valid(&k))
}
pub fn leave(dir: &Path) {
    let _ = fs::remove_file(dir.join("acoustid.user"));
}
/// Ask for one. `show` gets the page where they allow it, and then it is waited until they do, or do not.
pub fn join(dir: &Path, key: &str, show: impl FnOnce(&str)) -> Tried<String> {
    let ask = |what: &str, form: String| -> Tried<Value> {
        let v: Value = serde_json::from_slice(&crate::online::post(&format!("https://api.acoustid.org/v2/user/{what}"), &form)?)?;
        refused(&v).map_or(Ok(v), Err)
    };
    let v = ask("request_link", format!("client={key}&format=json&device=Rusty+Music"))?;
    let (new, page) = invited(&v).ok_or("AcoustID sent no link")?;
    show(&page);
    // The code is good for a quarter of an hour.
    for _ in 0..225 {
        thread::sleep(Duration::from_secs(4));
        // The internet may be gone for a moment.
        let Ok(v) = ask("link_status", format!("client={key}&format=json&user={new}")) else { continue };
        match v["key"]["state"].as_str() {
            Some("approved") => {
                fs::write(dir.join("acoustid.user"), &new)?;
                return Ok(new);
            }
            Some("pending") | None => (),
            Some("declined") => return Err("AcoustID was not allowed".into()),
            Some(_) => break,
        }
    }
    Err("AcoustID was not connected in time".into())
}
/// The new key and the page where it is allowed, which has to be one of theirs.
fn invited(v: &Value) -> Option<(String, String)> {
    let u = &v["user"];
    let page = u["link"]["url"].as_str().filter(|p| p.starts_with("https://acoustid.org/"))?;
    Some((valid(u["apikey"].as_str()?)?, page.to_owned()))
}
fn refused(v: &Value) -> Option<Box<dyn std::error::Error>> {
    (v["status"] != "ok").then(|| format!("AcoustID refused: {}", v["error"]["message"].as_str().unwrap_or("no reason")).into())
}
/// Title and artist of a recording that somebody knows. An error means that nobody could be asked.
pub fn who(key: &str, user: &str, song: &Path) -> Tried<Option<(String, String)>> {
    let (code, seconds) = match code(song) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Cannot listen to a song {e}");
            return Ok(None);
        }
    };
    let body = format!("client={key}&user={user}&format=json&meta=recordings+compress&duration={seconds}&fingerprint={code}");
    answer(&serde_json::from_slice(&crate::online::post("https://api.acoustid.org/v2/lookup", &body)?)?)
}
fn answer(v: &Value) -> Tried<Option<(String, String)>> {
    if let Some(e) = refused(v) {
        return Err(e);
    }
    let results = v["results"].as_array().into_iter().flatten().filter(|r| r["score"].as_f64().is_some_and(|s| s >= SURE));
    let known = results.flat_map(|r| r["recordings"].as_array().into_iter().flatten()).find_map(|r| {
        let title = r["title"].as_str().filter(|t| !t.trim().is_empty())?;
        let artists: Vec<_> = r["artists"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).collect();
        Some((title.to_owned(), artists.join(", ")))
    });
    Ok(known)
}
/// The code, and how many seconds all of the song has.
fn code(song: &Path) -> Tried<(String, u64)> {
    let source = MediaSourceStream::new(Box::new(File::open(song)?), Default::default());
    let mut file = symphonia::default::get_probe().format(&Hint::new(), source, &FormatOptions::default(), &MetadataOptions::default())?.format;
    // The one with sound, if there is a picture as well.
    let track = file.tracks().iter().find(|t| t.codec_params.sample_rate.is_some()).ok_or("no sound")?.clone();
    let mut decoder = crate::opus::CODECS.make(&track.codec_params, &DecoderOptions::default())?;
    let config = Configuration::preset_test2();
    let mut print = Fingerprinter::new(&config);
    let (mut heard, mut rate) = (0u64, 0u64);
    // The rest is only counted.
    let total = track.codec_params.n_frames;
    while let Ok(packet) = file.next_packet() {
        if packet.track_id() != track.id {
            continue;
        }
        if rate > 0 && heard >= SECONDS * rate {
            if total.is_some() {
                break;
            }
            heard += packet.dur();
            continue;
        }
        let Ok(sound) = decoder.decode(&packet) else { continue };
        let (spec, channels) = (*sound.spec(), sound.spec().channels.count());
        if rate == 0 {
            rate = spec.rate as u64;
            print.start(spec.rate, channels as u32).map_err(|_| "an unusual sound")?;
        }
        let mut samples = SampleBuffer::<i16>::new(sound.capacity() as u64, spec);
        samples.copy_interleaved_ref(sound);
        let left = (SECONDS * rate).saturating_sub(heard) as usize * channels;
        print.consume(&samples.samples()[..samples.len().min(left)]);
        heard += (samples.len() / channels) as u64;
    }
    if rate == 0 {
        return Err("nothing to hear".into());
    }
    print.finish();
    if print.fingerprint().is_empty() {
        return Err("too short".into());
    }
    let whole = total.zip(track.codec_params.time_base).map_or(0, |(n, t)| t.calc_time(n).seconds);
    Ok((URL_SAFE_NO_PAD.encode(FingerprintCompressor::from(&config).compress(print.fingerprint())), whole.max(heard / rate)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_a_sure_answer_with_a_name_counts() {
        let of = |v: Value| answer(&v).unwrap();
        let two = json!([{"name":"A"},{"name":"B"}]);
        assert_eq!(of(json!({"status":"ok","results":[{"score":0.9,"recordings":[{"id":"1"},{"title":"T","artists":two}]}]})), Some(("T".into(), "A, B".into())));
        assert_eq!(of(json!({"status":"ok","results":[{"score":0.5,"recordings":[{"title":"T"}]}]})), None);
        assert_eq!(of(json!({"status":"ok","results":[{"score":0.9}]})), None);
        assert!(answer(&json!({"status":"error","error":{"message":"invalid API key"}})).is_err());
    }
    #[test]
    fn only_acoustid_itself_is_opened() {
        let of = |url: &str| invited(&json!({"status":"ok","user":{"apikey":"abc","link":{"code":"W-1","url":url}}}));
        assert_eq!(of("https://acoustid.org/link?code=W-1"), Some(("abc".into(), "https://acoustid.org/link?code=W-1".into())));
        assert!(of("https://acoustid.org.example/link").is_none() && of("file:///C:/x.exe").is_none());
    }
    #[test]
    fn a_key_is_one_word() {
        let dir = std::env::temp_dir().join(format!("rusty-key-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(valid("").is_none() && valid("a&b=c").is_none());
        fs::write(dir.join("acoustid.key"), "\u{feff}abc123\r\n").unwrap();
        assert_eq!(key(&dir).as_deref(), Some("abc123"));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_sound_has_a_code_and_a_length() {
        let to = std::env::temp_dir().join(format!("rusty-sound-{}.wav", std::process::id()));
        let (rate, secs) = (11025u32, 130u32);
        let sound: Vec<u8> = (0..rate * secs).flat_map(|i| (((i as f32 * 0.05 * (1.0 + (i / rate % 7) as f32)).sin() * 9000.0) as i16).to_le_bytes()).collect();
        let n = sound.len() as u32;
        let head = [&b"RIFF"[..], &(36 + n).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 1, 0], &rate.to_le_bytes(), &(rate * 2).to_le_bytes(), &[2, 0, 16, 0], b"data", &n.to_le_bytes()]
            .concat();
        fs::write(&to, [head, sound].concat()).unwrap();
        let (c, s) = code(&to).unwrap();
        assert!(c.starts_with("AQ") && c.len() > 200 && s == 130, "{} {s}", c.len());
        fs::write(&to, "no sound").unwrap();
        assert!(code(&to).is_err());
        fs::remove_file(to).unwrap();
    }
}
