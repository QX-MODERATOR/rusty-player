//! The words of a song. Those in the file, or beside it, come first. Then LRCLIB is asked for them, once, with
//! the artist and the title and nothing else, and YouTube Music if it has none. Their times are only taken for a
//! recording that is as long as this one, or every line would come at the wrong moment.
use crate::{
    music::{self, all, runs},
    name::clean,
    online::{extra, get, noise, queries, said, words, Tried},
    remote,
    song::escape,
    web,
};
use lofty::{
    file::TaggedFileExt,
    tag::{Accessor, ItemKey},
};
use serde_json::{json, Value};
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
const UNKNOWN: &[u8] = b"3";
/// Without times it does not matter much how long a video goes on before and after the song.
const FAR: f64 = 60.0;

/// Whether they say that all of it is to come sooner, and by how many seconds.
pub fn sooner(words: &str) -> f64 {
    words.lines().filter_map(|l| l.trim().strip_prefix("[offset:")?.strip_suffix(']')?.trim().parse::<f64>().ok()).sum::<f64>() / 1000.0
}
/// How long it takes to sing a line, beside others.
pub fn size(line: &str) -> f64 {
    line.split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric()).count() as f64 + 1.5).sum()
}
/// When each line is sung, from when to when.
pub fn spans(words: &str) -> Vec<(f64, f64)> {
    let time = |t: &str| t.split_once(':').and_then(|(m, s)| Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?));
    let early = sooner(words);
    let mut all: Vec<(f64, f64)> = vec![];
    for line in words.lines() {
        let (mut rest, mut at) = (line.trim(), vec![]);
        while let Some((t, r)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            at.extend(time(t));
            rest = r.trim();
        }
        all.extend(at.into_iter().map(|t| (t - early, size(rest))));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let next = |i: usize| all.get(i + 1).map_or(all[i].0 + 5.0, |l| l.0);
    let mut paces: Vec<f64> = (0..all.len()).filter(|i| all[*i].1 > 0.0).map(|i| (next(i) - all[i].0) * 0.92 / all[i].1).collect();
    paces.sort_by(f64::total_cmp);
    let pace = paces.get(paces.len() / 2).map_or(0.1, |p| (p * 1.1).max(0.1));
    (0..all.len()).filter(|i| all[*i].1 > 0.0).map(|i| (all[i].0, next(i).min(all[i].0 + 0.5 + all[i].1 * pace))).collect()
}
/// By how many thousandths of a second they come later here, and for which words that was found.
fn moved(dir: &Path, song: &Path) -> Option<(i64, usize)> {
    let kept = fs::read_to_string(dir.join(remote::id(song) + ".shift")).ok()?;
    let (by, of) = kept.trim().split_once(' ')?;
    Some((by.parse().ok()?, of.parse().ok()?))
}
fn move_to(dir: &Path, song: &Path, by: i64, of: usize) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join(remote::id(song) + ".shift"), format!("{by} {of}"))
}
/// Somebody hears that they come too early or too late.
pub fn nudge(dir: &Path, song: &Path, by: i64) {
    let (now, of) = moved(dir, song).unwrap_or_default();
    if let Err(e) = move_to(dir, song, (now + by).clamp(-60_000, 60_000), of) {
        eprintln!("Cannot move the lyrics {e}");
    }
}
/// They are kept in this folder. Those without a time in front of the lines are only to be read. If they were timed
/// for a recording that begins at another moment, they are moved to where they belong in this one.
pub fn bring(dir: &Path, song: &Path, seconds: f64) -> Tried<Option<String>> {
    let Some(words) = fetch(dir, song, seconds)? else { return Ok(None) };
    if !timed(&words) {
        return Ok(Some(words));
    }
    let by = match moved(dir, song).filter(|m| m.1 == words.len()) {
        Some(m) => m.0,
        None => {
            let file = web::of(song).is_none() && seconds < 1200.0;
            let late = if file { crate::heed::late(song, &spans(&words)).unwrap_or(0.0) } else { 0.0 };
            let by = (late * 1000.0) as i64;
            move_to(dir, song, by, words.len())?;
            by
        }
    };
    Ok(Some(if by == 0 { words } else { format!("[offset:{}]\n{words}", -by) }))
}
fn fetch(dir: &Path, song: &Path, seconds: f64) -> Tried<Option<String>> {
    let tags = web::of(song).is_none().then(|| lofty::read_from_path(song).ok()).flatten();
    let tag = tags.as_ref().and_then(|t| t.primary_tag().or(t.first_tag()));
    let beside = web::of(song).is_none().then(|| fs::read_to_string(song.with_extension("lrc")).ok()).flatten();
    let inside = tag.and_then(|t| [ItemKey::Lyrics, ItemKey::UnsyncLyrics].into_iter().find_map(|k| t.get_string(k))).map(str::to_owned);
    if let Some(own) = [beside, inside].into_iter().flatten().find(|w| w.lines().filter(|l| !l.trim().is_empty()).count() > 3) {
        return Ok(Some(own));
    }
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
    // The file may know better than its name whose song it is.
    let told = tag.and_then(|t| Some((t.artist()?, t.title()?))).filter(|(a, t)| !a.trim().is_empty() && !t.trim().is_empty()).map(|(a, t)| format!("{} - {}", a.trim(), t.trim()));
    // A song that was found at YouTube Music has its own lyrics there.
    let same = web::of(song).filter(|w| w.0 == "youtube").and_then(|w| own(w.1).ok().flatten());
    let found = match same {
        Some(words) => Some(words),
        None => look(&song.file_stem().unwrap_or_default().to_string_lossy(), told.as_deref(), seconds)?.or(kept),
    };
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
fn look(stem: &str, told: Option<&str>, seconds: f64) -> Tried<Option<String>> {
    let mut names = versions(stem);
    if let Some(told) = told.filter(|t| !names.iter().any(|n| words(n) == words(t))) {
        names.insert(names.len().min(1), told.to_owned());
    }
    let there = libraries(&names, seconds);
    if let Ok(Some(found)) = &there {
        if timed(found) {
            return there;
        }
    }
    let more = tube(stem, told, seconds);
    match (there, more) {
        (_, Ok(Some(found))) if timed(&found) => Ok(Some(found)),
        (Ok(Some(found)), _) | (_, Ok(Some(found))) => Ok(Some(found)),
        (Err(e), _) | (_, Err(e)) => Err(e),
        _ => Ok(None),
    }
}
/// What everybody wrote down together.
fn libraries(names: &[String], seconds: f64) -> Tried<Option<String>> {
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
    for name in names {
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
/// Words around the name of a song that keep it from being found.
const BESIDES: [&str; 22] = [
    "remix",
    "rimix",
    "bass",
    "boosted",
    "slowed",
    "reverb",
    "sped",
    "tiktok",
    "tik",
    "tok",
    "full",
    "song",
    "remastered",
    "حصريا",
    "حصرياً",
    "شيلة",
    "شيله",
    "مهرجان",
    "اغنية",
    "أغنية",
    "كلمات",
    "طرب",
];
/// What a song is called there says little in a messy name, but hardly another one with some of it is just as long.
fn tube(stem: &str, told: Option<&str>, seconds: f64) -> Tried<Option<String>> {
    let (title, artist) = clean(stem);
    let whole = if artist.is_empty() { title } else { format!("{artist} - {title}") };
    let mut asked = HashSet::new();
    let mut read = None;
    // All of it first; then without what comes after guests and brackets.
    for name in told.into_iter().chain([whole.trim()]) {
        let mut all = queries(name);
        // What somebody did with the song, and what kind it is.
        let short: Vec<&str> = all.first().into_iter().flat_map(|q| q.split(' ')).filter(|w| !BESIDES.contains(w)).collect();
        all.insert(all.len().min(1), short.join(" "));
        for q in all.into_iter().take(3) {
            if q.chars().filter(|c| c.is_alphabetic()).count() < 4 || !asked.insert(q.clone()) {
                continue;
            }
            let mut songs: Vec<_> = music::songs(&q)?
                .into_iter()
                .filter_map(|k| {
                    let off = (k.long - seconds).abs();
                    let sure = extra(name, &k.title, &k.artist).or_else(|| sounds(name, &k.title, &k.artist).then_some(9)).filter(|_| off <= FAR);
                    Some((off > NEAR, sure.or_else(|| fits(name, &k.title, &k.artist, off))?, off, k))
                })
                .collect();
            songs.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
            for (other, _, _, k) in songs.iter().take(2) {
                match sheet(&k.id)? {
                    Some(found) if timed(&found) && !other => return Ok(Some(found)),
                    Some(found) => read = read.or(Some(bare(&found)).filter(|f| !f.is_empty())),
                    None => (),
                }
            }
        }
    }
    Ok(read)
}
/// With the times of this very recording. A video may go on longer than the song it shows, so it has to be the song.
fn own(id: &str) -> Tried<Option<String>> {
    let page = music::ask("next", false, json!({"videoId": id, "isAudioOnly": true}))?;
    if !all(&page, "musicVideoType").iter().any(|t| t.as_str() == Some("MUSIC_VIDEO_TYPE_ATV")) {
        return Ok(None);
    }
    Ok(sheet(id)?.filter(|w| timed(w)))
}
/// The words of one song there.
fn sheet(id: &str) -> Tried<Option<String>> {
    let page = music::ask("next", false, json!({"videoId": id, "isAudioOnly": true}))?;
    let Some(place) = all(&page, "browseId").into_iter().filter_map(Value::as_str).find(|b| b.starts_with("MPLY")) else { return Ok(None) };
    let browse = |phone: bool| music::ask("browse", phone, json!({"browseId": place}));
    // If the times are not to be had, the words still are.
    if let Some(found) = browse(true).ok().and_then(|p| lines(&p)) {
        return Ok(Some(found));
    }
    let page = browse(false)?;
    Ok(all(&page, "musicDescriptionShelfRenderer").first().map(|d| runs(&d["description"]).replace('\r', "")).filter(|w| !w.trim().is_empty()))
}
fn lines(page: &Value) -> Option<String> {
    let mut out = String::new();
    for l in all(page, "timedLyricsData").first()?.as_array()? {
        let at = l["cueRange"]["startTimeMilliseconds"].as_str()?.parse::<u64>().ok()? / 10;
        // A note is a pause.
        let words = l["lyricLine"].as_str()?.trim().trim_matches('♪').trim();
        out += &format!("[{:02}:{:02}.{:02}]{words}\n", at / 6000, at / 100 % 60, at % 100);
    }
    (out.lines().filter(|l| !l.ends_with(']')).count() > 3).then_some(out)
}
/// Whether a song that is just as long is this one, though the name says much else, or in other letters.
fn fits(name: &str, title: &str, artist: &str, off: f64) -> Option<usize> {
    let script = |s: &str| s.chars().any(arabic);
    let of = |s: &str| {
        let one = |w: String| Some(sound(&w)).filter(|s| s.len() > 1).unwrap_or(w);
        words(s).into_iter().filter(|w| !noise(w)).map(one).collect::<HashSet<_>>()
    };
    let (mine, song) = (of(name), of(title.split(['(', '[']).next().unwrap_or(title)));
    // One of them is enough, or a guest.
    let guests = title.split_once("feat. ").map_or("", |g| g.1);
    let all: Vec<HashSet<String>> = artist.split([',', '&']).chain(guests.split([',', '&', ')'])).map(of).filter(|b| !b.is_empty()).collect();
    let (here, his) = (song.intersection(&mine).count(), all.iter().find(|b| b.is_subset(&mine)));
    let whole = here == song.len() && here > 0;
    // If the name says whose song it is, the title has to be on the other side, and somebody like that sings it.
    let like = |a: &str, b: &str| a.len() > 2 && b.len() > 2 && (a.starts_with(b) || b.starts_with(a));
    let known = |b: &HashSet<String>| b.iter().any(|b| mine.iter().any(|m| like(m, b)));
    let beside = name.split_once(" - ").is_none_or(|(_, t)| song.is_subset(&of(t)) && (all.iter().any(known) || script(artist) != script(name)));
    match () {
        // Both are there: then it is that song, in whatever version.
        _ if his.is_some() && whole && off <= 300.0 => Some(10),
        // Others sing it as well.
        _ if off > NEAR => (whole && beside && here > 2 && off <= 90.0).then_some(50),
        _ if his.is_some() && here * 2 >= song.len() && here > 0 => Some(20),
        _ if whole && beside && (here > 1 || here * 2 >= mine.len() || off <= 1.0) => Some(30),
        // A title in other letters may be a translation.
        _ if his.is_some_and(|b| b.len() > 1) && off <= 1.5 && script(title) != script(name) => Some(40),
        _ => None,
    }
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
    fn a_song_that_is_as_long_may_have_a_messy_name() {
        let f = |name: &str, title: &str, by: &str, off: f64| fits(name, title, by, off).is_some();
        assert!(f("Imagine Dragons  This is my kingdom come Demons", "Demons", "Imagine Dragons", 1.));
        assert!(f("A5rass - Lessatni Janbi", "Lesatni Janbi", "akhras", 3.));
        assert!(f("who are you calling for", "Who Are You Calling For?", "Rivo & Daytona", 1.));
        assert!(f("مهرجان  سكران مش شايف  حمو بيكا - مودي امين", "Mahragan Sakran Mesh Shayef (feat. Mody Amin)", "Hamo Bika", 0.));
        assert!(f("حسين الجسمي - بالبنط العريض", "Bel Bont El3areedh", "Hussain Aljassmi", 1.));
        assert!(!f("حسين الجسمي - بالبنط العريض", "بشرة خير", "حسين الجسمي", 1.), "another one of the same artist");
        assert!(!f("My girl, My girl - girl in red", "My Girl", "Somebody", 1.) && !f("My girl, My girl - girl in red", "The Girl in Red (Radio Edit)", "Daddy DJ", 1.));
        assert!(f("WessamQ ft Al Rawi - ليش", "ليش", "Wessam Qutob", 0.) && f("don omar danza kuduro", "Danza Kuduro (Version MTO) (feat. Don Omar)", "Lucenzo", 280.));
        assert!(f("Don Omar Danza Kuduro Rimix", "Danza Kuduro (feat. Lucenzo)", "Don Omar", 290.) && !f("Danza Kuduro", "Danza Kuduro", "Tonio", 9.));
        assert!(!f("Every Hour", "Matushka", "Tatiana", 0.));
        assert!(!f("one two three love four", "Love", "Somebody", 2.) && !f("", "", "", 0.));
    }
    #[test]
    fn lines_of_another_shape() {
        let cue = |at: &str, words: &str| json!({"lyricLine": words, "cueRange": {"startTimeMilliseconds": at}});
        let page = json!({"a": [{"timedLyricsData": [cue("0", "♪"), cue("8520", "One"), cue("61230", "Two"), cue("70000", "Three"), cue("80000", "Four")]}]});
        assert_eq!(lines(&page).unwrap(), "[00:00.00]\n[00:08.52]One\n[01:01.23]Two\n[01:10.00]Three\n[01:20.00]Four\n");
        assert_eq!(lines(&json!({})), None);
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
            let found = look(name, None, long.parse().unwrap());
            println!(
                "{name} -> {:?}",
                found.map(|w| w.map(|w| (timed(&w), w.lines().find(|l| l.chars().filter(|c| c.is_alphabetic()).count() > 5).unwrap_or_default().to_owned()))).map_err(|e| e.to_string())
            );
            std::thread::sleep(PACE);
        }
    }
    /// `RUSTY_HOME` is the folder of a player: which songs of its queue have words.
    #[test]
    #[ignore = "reads the queue"]
    fn songs_without_words() {
        use lofty::file::AudioFile;
        let home = std::path::PathBuf::from(std::env::var("RUSTY_HOME").unwrap());
        let all: Vec<std::path::PathBuf> = serde_json::from_slice(&fs::read(home.join("queue.json")).unwrap()).unwrap();
        for p in all {
            let f = home.join("lyrics").join(remote::id(&p) + ".lrc");
            let state = if let Ok(w) = fs::read_to_string(&f) {
                if timed(&w) {
                    "timed"
                } else {
                    "plain"
                }
            } else if f.with_extension("none").exists() {
                "none"
            } else {
                "never"
            };
            let tags = lofty::read_from_path(&p).ok();
            let long = tags.as_ref().map_or(0.0, |t| t.properties().duration().as_secs_f64());
            let tag = tags.as_ref().and_then(|t| t.primary_tag().or(t.first_tag()));
            println!("Q\t{state}\t{}\t{long:.0}\t{}\t{}", p.file_stem().unwrap().to_string_lossy(), tag.and_then(|t| t.title()).unwrap_or_default(), tag.and_then(|t| t.artist()).unwrap_or_default());
        }
    }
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
            let words = look(name, None, seconds).unwrap();
            println!("{name}: {:?}", words.map(|w| (w.lines().count(), w.lines().next().unwrap_or_default().to_owned())));
        }
    }
}
