//! The words of a song. LRCLIB is asked for them, once, with the
//! artist and the title and nothing else. They are only taken for a recording that is as long as this one, or
//! every line would come at the wrong time.
use crate::{
    online::{extra, get, queries, Tried},
    remote,
    song::escape,
};
use serde_json::Value;
use std::{fs, path::Path, time::Duration};

/// How many seconds longer or shorter the same recording may be.
const NEAR: f64 = 3.0;
/// Ask again after this time for one that was not there.
const AGAIN: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Songs whose words are kept.
const SHELF: usize = 1000;

/// They are kept in this folder.
pub fn bring(dir: &Path, song: &Path, seconds: f64) -> Tried<Option<String>> {
    let file = dir.join(remote::id(song) + ".lrc");
    let none = file.with_extension("none");
    if let Ok(words) = fs::read_to_string(&file) {
        return Ok(Some(words));
    }
    if fs::metadata(&none).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < AGAIN)) {
        return Ok(None);
    }
    let (title, artist) = remote::names(song);
    let found = if artist.is_empty() { None } else { look(&format!("{artist} - {title}"), seconds)? };
    fs::create_dir_all(dir)?;
    let Some(words) = found else {
        fs::write(none, "")?;
        return Ok(None);
    };
    let part = file.with_extension("part");
    fs::write(&part, &words)?;
    fs::rename(part, file)?;
    let _ = fs::remove_file(none);
    let mut all: Vec<_> = fs::read_dir(dir)?.flatten().collect();
    if all.len() > SHELF {
        all.sort_by_cached_key(|e| e.metadata().and_then(|m| m.modified()).ok());
        for e in &all[..all.len() - SHELF] {
            let _ = fs::remove_file(e.path());
        }
    }
    Ok(Some(words))
}
fn look(name: &str, seconds: f64) -> Tried<Option<String>> {
    for q in queries(name) {
        let found: Value = serde_json::from_slice(&get(&format!("https://lrclib.net/api/search?q={}", escape(&q)))?)?;
        if let Some(words) = best(name, seconds, found.as_array().ok_or("no answer")?) {
            return Ok(Some(words));
        }
    }
    Ok(None)
}
/// The words that belong to this song and have times, from the recording that is the most alike.
fn best(name: &str, seconds: f64, found: &[Value]) -> Option<String> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    found
        .iter()
        .filter_map(|s| {
            let off = (s["duration"].as_f64()? - seconds).abs();
            let words = text(&s["syncedLyrics"]);
            let more = extra(name, &text(&s["trackName"]), &text(&s["artistName"]))?;
            (off <= NEAR && words.contains('[')).then_some((more, off, words))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|b| b.2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_the_same_recording_has_the_right_times() {
        let one = |title: &str, by: &str, long: f64, words: &str| json!({"trackName":title,"artistName":by,"duration":long,"syncedLyrics":words});
        let found = [
            one("Song", "Somebody", 230.0, "[00:01.00]longer"),
            one("Song (Live)", "Somebody", 200.0, "[00:01.00]live"),
            one("Song", "Somebody", 202.0, "[00:01.00]right"),
            one("Song", "Another", 200.0, "[00:01.00]cover"),
            json!({"trackName":"Song","artistName":"Somebody","duration":200.0,"syncedLyrics":null}),
        ];
        assert_eq!(best("Somebody - Song", 200.0, &found).as_deref(), Some("[00:01.00]right"));
        assert_eq!(best("Somebody - Song", 215.0, &found), None);
        assert_eq!(best("Somebody - Song", f64::NAN, &found), None);
    }
    #[test]
    #[ignore = "asks LRCLIB"]
    fn lrclib_answers() {
        for (name, seconds) in [("Rick Astley - Never Gonna Give You Up", 213.0), ("Ed Sheeran - Shape of You", 234.0), ("Amr Diab - Tamally Maak", 268.0), ("Nobody Xyz - Nothing Qqq", 100.0)] {
            let words = look(name, seconds).unwrap();
            println!("{name}: {:?}", words.map(|w| (w.lines().count(), w.lines().next().unwrap_or_default().to_owned())));
        }
    }
}
