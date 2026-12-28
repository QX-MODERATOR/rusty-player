//! The words of a song. LRCLIB is asked for them, once, with the
//! artist and the title and nothing else. They are only taken for a recording that is as long as this one, or
//! every line would come at the wrong time.
use crate::{
    name::clean,
    online::{extra, get, queries, said, Tried},
    remote,
    song::escape,
};
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path, time::Duration};

/// How many seconds longer or shorter the same recording may be.
const NEAR: f64 = 3.0;
/// Ask again after this time for one that was not there.
const AGAIN: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Between two questions.
const PACE: Duration = Duration::from_millis(350);
/// Songs whose words are kept.
const SHELF: usize = 1000;

/// Written for a song nobody knew; another one when it is looked for in a better way.
const UNKNOWN: &[u8] = b"2";
/// Without times it does not matter much how long a video goes on before and after the song.
const FAR: f64 = 60.0;

/// They are kept in this folder. Those without a time in front of the lines are only to be read.
pub fn bring(dir: &Path, song: &Path, seconds: f64) -> Tried<Option<String>> {
    let file = dir.join(remote::id(song) + ".lrc");
    let none = file.with_extension("none");
    let recent = |f: &Path| fs::metadata(f).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < AGAIN));
    let kept = fs::read_to_string(&file).ok();
    // Somebody may have added the times by now.
    if kept.as_ref().is_some_and(|words| timed(words) || recent(&file)) {
        return Ok(kept);
    }
    if fs::read(&none).is_ok_and(|b| b == UNKNOWN) && recent(&none) {
        return Ok(None);
    }
    let found = look(&song.file_stem().unwrap_or_default().to_string_lossy(), seconds)?.or(kept);
    fs::create_dir_all(dir)?;
    let Some(words) = found else {
        fs::write(none, UNKNOWN)?;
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
/// LRCLIB says 429 to somebody who asks too often. That is over soon.
fn patient(url: &str) -> Tried<Vec<u8>> {
    for wait in [4, 12] {
        match get(url) {
            Err(e) if e.code().0 as u32 == 0x8019_01AD => std::thread::sleep(Duration::from_secs(wait)),
            other => return Ok(other?),
        }
    }
    Ok(get(url)?)
}
fn timed(words: &str) -> bool {
    words.lines().any(|l| l.strip_prefix('[').is_some_and(|l| l.starts_with(|c: char| c.is_ascii_digit())))
}
/// The lines alone.
fn bare(words: &str) -> String {
    let line = |l: &str| l.trim_start_matches(|c: char| c == '[' || c == ']' || c == ':' || c == '.' || c == ' ' || c.is_ascii_digit()).trim_end().to_owned();
    words.lines().map(line).collect::<Vec<_>>().join("\n").trim().to_owned()
}
/// With times if there are any, or else without.
fn look(stem: &str, seconds: f64) -> Tried<Option<String>> {
    let names = versions(stem);
    let (mut asked, mut read) = (HashSet::new(), None);
    let mut ask = |name: &str| -> Tried<Option<String>> {
        for q in queries(name) {
            if !asked.insert(q.clone()) {
                continue;
            }
            // Not all at once.
            if asked.len() > 1 {
                std::thread::sleep(PACE);
            }
            let found: Value = serde_json::from_slice(&patient(&format!("https://lrclib.net/api/search?q={}", escape(&q)))?)?;
            match best(name, seconds, found.as_array().ok_or("no answer")?) {
                Some(words) if timed(&words) => return Ok(Some(words)),
                Some(words) => read = read.take().or(Some(words)),
                None => {}
            }
        }
        Ok(None)
    };
    for name in &names {
        if let Some(words) = ask(name)? {
            return Ok(Some(words));
        }
    }
    // Arabic is written in Latin letters in many ways. Deezer knows the one that is on the album.
    for name in names.iter().filter(|n| n.chars().any(arabic)) {
        let found: Value = serde_json::from_slice(&get(&format!("https://api.deezer.com/search?limit=5&q={}", escape(&queries(name).join(" "))))?)?;
        for s in found["data"].as_array().into_iter().flatten() {
            let (title, artist) = (s["title"].as_str().unwrap_or_default(), s["artist"]["name"].as_str().unwrap_or_default());
            if sounds(name, title, artist) {
                if let Some(words) = ask(&format!("{artist} - {title}"))? {
                    return Ok(Some(words));
                }
                break;
            }
        }
    }
    Ok(read)
}
/// The words that belong to this song, from the recording that is the most alike. With their times if it is as long.
fn best(name: &str, seconds: f64, found: &[Value]) -> Option<String> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    found
        .iter()
        .filter_map(|s| {
            let off = (s["duration"].as_f64()? - seconds).abs();
            let (title, artist) = (text(&s["trackName"]), text(&s["artistName"]));
            let more = extra(name, &title, &artist).or_else(|| sounds(name, &title, &artist).then_some(9))?;
            let sung = text(&s["syncedLyrics"]);
            if off <= NEAR && timed(&sung) {
                return Some((false, more, off, sung));
            }
            let words = Some(text(&s["plainLyrics"])).filter(|w| !w.trim().is_empty()).unwrap_or(sung);
            Some((true, more, off, bare(&words))).filter(|w| off <= FAR && !w.3.is_empty())
        })
        .min_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)))
        .map(|b| b.3)
}
fn arabic(c: char) -> bool {
    ('\u{620}'..='\u{6ff}').contains(&c)
}
/// Every name in the name of a file. Many videos have one in Arabic beside one in Latin letters.
fn versions(stem: &str) -> Vec<String> {
    let join = |(title, artist): (String, String)| if artist.is_empty() { title } else { format!("{artist} - {title}") };
    let mut all = vec![join(clean(stem))];
    for part in said(stem).0.split(['|', '⁄', '/']) {
        // One script after the other; what is neither belongs to the one before.
        for own in [true, false] {
            let mut here = false;
            let one: String = part
                .chars()
                .map(|c| {
                    if c.is_alphabetic() {
                        here = arabic(c) == own;
                    }
                    if here || !c.is_alphanumeric() && !c.is_alphabetic() {
                        c
                    } else {
                        ' '
                    }
                })
                .collect();
            // The dash between both is not one between artist and title.
            let name = join(clean(one.trim_matches(|c: char| !c.is_alphanumeric() && !"()[]".contains(c))));
            if name.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count() > 1 {
                all.push(name);
            }
        }
    }
    let mut seen = HashSet::new();
    // Without an artist there is no way to know whose song it is.
    all.retain(|n| seen.insert(queries(n).into_iter().next().unwrap_or_default()) && !queries(n).is_empty());
    // A name in two languages is nobody's: it comes last.
    if all.len() > 2 {
        all.rotate_left(1);
    }
    all.truncate(5);
    all
}
/// What is left of a word in Arabic or Latin letters when only its firm sounds count: `نور` and `Nour` are the same.
fn sound(word: &str) -> String {
    let w: String = word.to_lowercase().chars().filter(|c| !('\u{64b}'..='\u{65f}').contains(c) && *c != 'ـ').collect();
    let w = if w.chars().count() > 4 { w.strip_prefix("ال").unwrap_or(&w) } else { &w };
    // `ElHalal` is `الحلال`, but `Elissa` has no article.
    let joined = ["el", "al"].iter().find_map(|a| w.strip_prefix(a)).filter(|r| r.len() > 2 && !r.starts_with(['a', 'e', 'i', 'o', 'u', 'y']));
    let w = joined.unwrap_or(w);
    if ["el", "al", "il", "ال", "و", "w"].contains(&w) {
        return String::new();
    }
    let mut w = w.to_owned();
    for (a, b) in [("kh", "5"), ("gh", "ğ"), ("sh", "$"), ("ch", "$"), ("th", "t"), ("dh", "d"), ("ph", "f")] {
        w = w.replace(a, b);
    }
    let mut out = String::new();
    for c in w.trim_end_matches(['h', 'ه', 'ة']).chars() {
        let s = match c {
            'b' | 'p' | 'ب' => 'b',
            't' | 'ت' | 'ط' | 'ث' | '6' => 't',
            'g' | 'j' | 'ج' => 'g',
            'h' | '7' | 'ح' | 'ه' => 'h',
            '5' | 'خ' => 'x',
            'd' | 'د' | 'ض' | 'ذ' | 'ظ' => 'd',
            'r' | 'ر' => 'r',
            'z' | 'ز' => 'z',
            's' | 'c' | 'س' | 'ص' | '9' => 's',
            '$' | 'ش' => 'c',
            'ğ' | 'غ' => 'q',
            'f' | 'v' | 'ف' => 'f',
            'k' | 'q' | 'ق' | 'ك' => 'k',
            'l' | 'ل' => 'l',
            'm' | 'م' => 'm',
            'n' | 'ن' => 'n',
            _ => continue,
        };
        if !out.ends_with(s) {
            out.push(s);
        }
    }
    out
}
/// Whether this is the same song in another spelling. All of its title and its artist has to be there.
fn sounds(name: &str, title: &str, artist: &str) -> bool {
    let (by, what) = name.split_once(" - ").unwrap_or(("", name));
    let of = |s: &str| s.split(['(', '[']).next().unwrap_or(s).split(|c: char| !c.is_alphanumeric() && !('\u{64b}'..='\u{65f}').contains(&c)).map(sound).filter(|w| !w.is_empty()).collect::<Vec<_>>();
    let near = |a: &[String], b: &[String]| {
        let (a, b) = (a.concat(), b.concat());
        let long = a.len().min(b.len());
        a == b && long > 1 || long > 4 && apart(&a, &b) < 2
    };
    let (title, artist) = (of(title), of(artist));
    if title.concat().len() + artist.concat().len() < 5 {
        return false;
    }
    if !by.is_empty() {
        return near(&of(what), &title) && near(&of(by), &artist);
    }
    // Nothing says where the artist ends.
    let all = of(what);
    let both = |a: &[String], b: &[String]| near(&all, &[a, b].concat());
    both(&artist, &title) || both(&title, &artist)
}
/// How many letters have to be changed.
fn apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let next = (corner + usize::from(x != *y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_languages_of_a_name() {
        let v = |s: &str| versions(s)[..2].to_vec();
        assert_eq!(v("Tamer Ashour - Wlad ElHalal | تامر عاشور - ولاد الحلال"), ["Tamer Ashour - Wlad ElHalal", "تامر عاشور - ولاد الحلال"]);
        assert_eq!(v("Cairokee - Tata Tata كايروكي - تاتا تاتا"), ["كايروكي - تاتا تاتا", "Cairokee - Tata Tata"]);
        assert_eq!(v("Nancy Ajram - Stouhi (Official Audio) ⁄ نانسي عجرم - سطوحي"), ["Nancy Ajram - Stouhi", "نانسي عجرم - سطوحي"]);
        assert_eq!(versions("Adele - Hello"), ["Adele - Hello"]);
        assert_eq!(versions("AC/DC - Thunderstruck")[0], "AC/DC - Thunderstruck");
    }
    #[test]
    fn the_same_song_in_another_spelling() {
        assert!(sounds("Fadel Chaker - Dehkat El Donia", "Dehket El Dnya", "Fadel Chaker"));
        assert!(sounds("عمرو دياب - نور العين", "Nour El Ain", "Amr Diab"));
        assert!(sounds("وائل جسار غريبة الناس", "Ghareeba El Nas", "Wael Jassar"));
        assert!(sounds("تامر عاشور - ولاد الحلال", "Wlad ElHalal", "Tamer Ashour"));
        assert!(!sounds("تامر عاشور - عشت معاك حكايات", "Malish Hal", "Tamer Ashour"));
        assert!(!sounds("شيرين عبد الوهاب - طريقي", "Kalam", "Sherine"));
        assert!(!sounds("عمرو دياب - نور العين", "Nour El Ain", "Tamer Ashour"));
        assert!(!sounds("Adele - Hello", "Halo", "Beyonce") && !sounds("Hello", "Hello", ""));
        assert_eq!((apart("dhktdn", "dhktn"), apart("", "ab"), apart("ab", "ab")), (1, 2, 0));
    }
    #[test]
    fn words_without_times_are_better_than_none() {
        let s = |d: f64, sung: &str, plain: &str| serde_json::json!({"trackName":"Hello","artistName":"Adele","duration":d,"syncedLyrics":sung,"plainLyrics":plain});
        let b = |all: &[Value]| best("Adele - Hello", 100., all);
        assert_eq!(b(&[s(100., "", "One\nTwo"), s(101., "[00:01.00] One", "One")]).as_deref(), Some("[00:01.00] One"));
        assert_eq!(b(&[s(130., "[00:01.00] One\n[00:02.00] 2 hearts", "")]).as_deref(), Some("One\nhearts"));
        assert_eq!(b(&[s(100., "", " "), s(300., "", "One")]), None);
        assert!(timed("[ar:Adele]\n[00:01.00] One") && !timed("[Chorus]\nOne"));
    }
    /// `RUSTY_NAMES` is a file with a name and a length in seconds on every line, with a tab between them.
    #[test]
    #[ignore = "asks the internet"]
    fn whose_words_are_found() {
        for line in fs::read_to_string(std::env::var("RUSTY_NAMES").unwrap()).unwrap().lines() {
            let (name, long) = line.split_once('\t').unwrap();
            let found = look(name, long.parse().unwrap());
            println!(
                "{name} -> {:?}",
                found.map(|w| w.map(|w| (timed(&w), w.lines().find(|l| l.chars().filter(|c| c.is_alphabetic()).count() > 5).unwrap_or_default().to_owned()))).map_err(|e| e.to_string())
            );
            std::thread::sleep(PACE);
        }
    }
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
        assert_eq!(best("Somebody - Song", 215.0, &found).as_deref(), Some("right"), "only to be read");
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
