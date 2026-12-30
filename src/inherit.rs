//! What the player of before 0.1.16, a page in a window, has kept: covers, lyrics, what was played, the moments that
//! were kept, and Whisper. It is copied once, and only what is not there yet; the old player keeps its own.
use crate::suggest::Plays;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// It says when that was done.
const DONE: &str = "inherited";

/// `from`: the folder of the player with a page, `to`: that of this one. Before anything there is read.
pub fn all(from: &Path, to: &Path) -> io::Result<()> {
    if to.join(DONE).exists() || !from.is_dir() {
        return Ok(());
    }
    // It can go on without any of these, and trying again would not help.
    let say = |what: &str, r: io::Result<()>| r.unwrap_or_else(|e| eprintln!("Cannot bring {what} over {e}"));
    for part in ["covers", "lyrics"] {
        say(part, folder(&from.join(part), &to.join(part)));
    }
    say("Whisper", whisper(from, to));
    say("the queue", queue(from, to));
    for name in ["place.json", "acoustid.key"] {
        let (theirs, mine) = (from.join(name), to.join(name));
        if theirs.exists() && !mine.exists() {
            say(name, fs::copy(theirs, mine).map(drop));
        }
    }
    let (theirs, mine) = (from.join("plays.json"), to.join("plays.json"));
    if theirs.exists() {
        let mut p = Plays::load(&mine);
        p.join(Plays::load(&theirs));
        say("what was played", p.save(&mine));
    }
    let store = from.join("WebView").join("EBWebView").join("Default").join("Local Storage").join("leveldb");
    if let Some(theirs) = stored(&store, "loved").and_then(|t| serde_json::from_str(&t).ok()) {
        say("the moments", moments(theirs, &to.join("loved.json")));
    }
    fs::write(to.join(DONE), env!("CARGO_PKG_VERSION"))
}
fn folder(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)?.flatten() {
        let new = to.join(e.file_name());
        // That nobody knew a song is worth nothing.
        let useless = e.path().extension().is_some_and(|x| x == "none" || x == "part");
        if e.file_type()?.is_file() && !useless && !new.exists() {
            fs::copy(e.path(), new)?;
        }
    }
    Ok(())
}
/// It is large, so both get the same files on the disk.
fn whisper(from: &Path, to: &Path) -> io::Result<()> {
    let (from, new) = (from.join("whisper"), to.join("whisper"));
    if !from.join("parts.json").is_file() || new.exists() {
        return Ok(());
    }
    let half = to.join("whisper.half");
    let _ = fs::remove_dir_all(&half);
    fs::create_dir_all(&half)?;
    for e in fs::read_dir(from)?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
        let to = half.join(e.file_name());
        fs::hard_link(e.path(), &to).or_else(|_| fs::copy(e.path(), &to).map(drop))?;
    }
    fs::rename(half, new)
}
/// Its songs come after those that are here already.
fn queue(from: &Path, to: &Path) -> io::Result<()> {
    let read = |d: &Path| fs::read(d.join("queue.json")).ok().and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok()).unwrap_or_default();
    let (mut mine, theirs) = (read(to), read(from));
    let had = mine.len();
    for s in theirs {
        if !mine.contains(&s) {
            mine.push(s);
        }
    }
    if mine.len() == had {
        return Ok(());
    }
    let part = to.join("queue.part");
    fs::write(&part, serde_json::to_vec(&mine)?)?;
    fs::rename(part, to.join("queue.json"))
}
fn moments(theirs: BTreeMap<String, Vec<f64>>, file: &Path) -> io::Result<()> {
    let mut mine: BTreeMap<String, Vec<f64>> = fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for (song, times) in theirs {
        let own = mine.entry(song).or_default();
        for t in times {
            if own.len() < 24 && !own.iter().any(|o| (o - t).abs() < 1.0) {
                own.push(t);
            }
        }
    }
    fs::write(file, json!(mine).to_string())
}

// A page keeps its things in a LevelDB: files with everything in order, and logs of what came last. This reads as
// much of it as is needed to find one name. https://github.com/google/leveldb/tree/main/doc
/// What a page of this player has kept under a name.
fn stored(folder: &Path, name: &str) -> Option<String> {
    let mut best: Option<(u64, Option<Vec<u8>>)> = None;
    let mut found = |key: &[u8], at: u64, value: Option<&[u8]>| {
        // `_`, where the page is from, a zero, how the name is written, and the name.
        let ours = key.first() == Some(&b'_') && key.windows(5).any(|w| w == b"rusty") && key.ends_with(&[&[0, 1], name.as_bytes()].concat());
        if ours && best.as_ref().is_none_or(|b| b.0 <= at) {
            best = Some((at, value.map(<[u8]>::to_vec)));
        }
    };
    for e in fs::read_dir(folder).ok()?.flatten() {
        let Ok(b) = fs::read(e.path()) else { continue };
        match e.path().extension().and_then(|x| x.to_str()) {
            Some("ldb") => drop(table(&b, &mut found)),
            Some("log") => log(&b, &mut found),
            _ => (),
        }
    }
    // Whether each letter has two bytes, and the text.
    let value = best?.1?;
    let (kind, text) = value.split_first()?;
    Some(match kind {
        0 => String::from_utf16_lossy(&text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()),
        _ => text.iter().map(|b| *b as char).collect(),
    })
}
type Found<'a> = &'a mut dyn FnMut(&[u8], u64, Option<&[u8]>);
fn number(b: &mut &[u8]) -> Option<usize> {
    let mut n = 0usize;
    for i in 0..5 {
        let (first, rest) = b.split_first()?;
        *b = rest;
        n |= ((first & 127) as usize) << (7 * i);
        if first & 128 == 0 {
            return Some(n);
        }
    }
    None
}
fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, rest) = b.split_at_checked(n)?;
    *b = rest;
    Some(a)
}
fn log(all: &[u8], found: Found) {
    let mut whole = vec![];
    for block in all.chunks(32768) {
        let mut b = block;
        while b.len() >= 7 {
            let (long, kind) = (u16::from_le_bytes([b[4], b[5]]) as usize, b[6]);
            b = &b[7..];
            let Some(part) = take(&mut b, long).filter(|_| (1..=4).contains(&kind)) else { break };
            // Whole, or its beginning, middle or end.
            if kind <= 2 {
                whole.clear();
            }
            whole.extend_from_slice(part);
            if kind == 1 || kind == 4 {
                batch(&whole, found);
            }
        }
    }
}
fn batch(mut b: &[u8], found: Found) -> Option<()> {
    let first = u64::from_le_bytes(take(&mut b, 8)?.try_into().ok()?);
    let many = u32::from_le_bytes(take(&mut b, 4)?.try_into().ok()?);
    for i in 0..many as u64 {
        let put = take(&mut b, 1)?[0] == 1;
        let n = number(&mut b)?;
        let key = take(&mut b, n)?;
        let mut value = None;
        if put {
            let n = number(&mut b)?;
            value = Some(take(&mut b, n)?);
        }
        found(key, first + i, value);
    }
    Some(())
}
fn table(all: &[u8], found: Found) -> Option<()> {
    let mut foot = all.get(all.len().checked_sub(48)?..)?;
    let place = |b: &mut &[u8]| Some((number(b)?, number(b)?));
    place(&mut foot)?;
    let index = block(all, place(&mut foot)?)?;
    let mut parts = vec![];
    entries(&index, |_, v| parts.extend(place(&mut { v })));
    for p in parts {
        entries(&block(all, p)?, |key, value| {
            // Its last eight bytes are when that was, and whether it was put there or taken away.
            if let Some((name, end)) = key.split_last_chunk::<8>() {
                let end = u64::from_le_bytes(*end);
                found(name, end >> 8, (end & 255 == 1).then_some(value));
            }
        });
    }
    Some(())
}
fn block(all: &[u8], (at, long): (usize, usize)) -> Option<Vec<u8>> {
    let b = all.get(at..at.checked_add(long)?)?;
    match all.get(at + long)? {
        0 => Some(b.to_vec()),
        1 => unpack(b),
        _ => None,
    }
}
/// Each name says only what is different from the one before.
fn entries(b: &[u8], mut each: impl FnMut(&[u8], &[u8])) -> Option<()> {
    let (_, end) = b.split_last_chunk::<4>()?;
    let mut b = b.get(..b.len().checked_sub(4 + 4 * u32::from_le_bytes(*end) as usize)?)?;
    let mut key = vec![];
    while !b.is_empty() {
        let (same, more, long) = (number(&mut b)?, number(&mut b)?, number(&mut b)?);
        key.truncate(same);
        key.extend_from_slice(take(&mut b, more)?);
        each(&key, take(&mut b, long)?);
    }
    Some(())
}
/// Snappy. https://github.com/google/snappy/blob/main/format_description.txt
fn unpack(mut b: &[u8]) -> Option<Vec<u8>> {
    let size = number(&mut b).filter(|n| *n < 1 << 26)?;
    let mut out = Vec::with_capacity(size);
    let little = |b: &[u8]| b.iter().rev().fold(0usize, |n, v| n << 8 | *v as usize);
    while let Some((tag, rest)) = b.split_first() {
        b = rest;
        let high = (tag >> 2) as usize;
        let (long, back) = match tag & 3 {
            0 => {
                let long = if high < 60 { high } else { little(take(&mut b, high - 59)?) };
                out.extend_from_slice(take(&mut b, long + 1)?);
                continue;
            }
            1 => ((high & 7) + 4, (high >> 3) << 8 | take(&mut b, 1)?[0] as usize),
            2 => (high + 1, little(take(&mut b, 2)?)),
            _ => (high + 1, little(take(&mut b, 4)?)),
        };
        let from = out.len().checked_sub(back).filter(|_| back > 0)?;
        // What is copied may only just have been written.
        (0..long).for_each(|i| out.push(out[from + i]));
    }
    (out.len() == size).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_missing_comes_over_once() {
        let dir = std::env::temp_dir().join(format!("rusty-inherit-{}", std::process::id()));
        let (from, to) = (dir.join("page"), dir.join("own"));
        for d in ["covers", "whisper", "WebView/EBWebView/Default/Local Storage/leveldb"] {
            fs::create_dir_all(from.join(d)).unwrap();
        }
        fs::create_dir_all(to.join("covers")).unwrap();
        for (f, t) in [("covers/a.jpg", "theirs"), ("covers/b.jpg", "theirs"), ("covers/c.none", ""), ("queue.json", r#"["x","y"]"#), ("whisper/parts.json", "[]"), ("whisper/model", "large")] {
            fs::write(from.join(f), t).unwrap();
        }
        fs::write(to.join("covers/a.jpg"), "mine").unwrap();
        fs::write(to.join("queue.json"), r#"["y","z"]"#).unwrap();
        // One thing was kept twice, and the later counts.
        let mut log = vec![];
        for (at, text) in [(5u64, "{\"a\\nb\":[1]}"), (9, "{\"a\\nb\":[2.5]}")] {
            let key = b"_http://rusty.localhost\0\x01loved";
            let mut b = [&at.to_le_bytes()[..], &1u32.to_le_bytes(), &[1, key.len() as u8], key, &[text.len() as u8 + 1, 1], text.as_bytes()].concat();
            log.extend([&[0; 4][..], &(b.len() as u16).to_le_bytes(), &[1]].concat());
            log.append(&mut b);
        }
        fs::write(from.join("WebView/EBWebView/Default/Local Storage/leveldb/000003.log"), log).unwrap();
        all(&from, &to).unwrap();
        let read = |f: &str| fs::read_to_string(to.join(f)).unwrap();
        assert_eq!((read("covers/a.jpg"), read("covers/b.jpg")), ("mine".into(), "theirs".into()));
        assert!(!to.join("covers/c.none").exists());
        assert_eq!((read("queue.json"), read("loved.json"), read("whisper/model")), (r#"["y","z","x"]"#.into(), r#"{"a\nb":[2.5]}"#.into(), "large".into()));
        // What is thrown away later does not come back.
        fs::write(to.join("queue.json"), "[]").unwrap();
        all(&from, &to).unwrap();
        assert_eq!(read("queue.json"), "[]");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn snappy_is_read() {
        assert_eq!(unpack(&[11, 8, b'a', b'b', b'c', 0b10101, 3]).as_deref(), None);
        assert_eq!(unpack(&[12, 8, b'a', b'b', b'c', 0b10101, 3]).as_deref(), Some(&b"abcabcabcabc"[..]));
        assert_eq!(unpack(&[200, 1]), None);
        assert_eq!(unpack(&[4, 1, 9]), None);
    }
    /// `RUSTY_STORE` is such a folder, `RUSTY_NAME` what to look for. It says only how long it is.
    #[test]
    #[ignore = "needs a page that has kept something"]
    fn a_real_store_is_read() {
        let of = |k: &str| std::env::var(k).unwrap();
        println!("{:?}", stored(Path::new(&of("RUSTY_STORE")), &of("RUSTY_NAME")).map(|t| (t.len(), serde_json::from_str::<serde_json::Value>(&t).is_ok())));
    }
}
