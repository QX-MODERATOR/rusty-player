//! YouTube Music, asked as its own programs do: songs by their name, and what is written about them. No key and no
//! account is needed. It is not made for others, so everything here may fail one day.
use crate::{
    alike::{alike, best},
    online::{self, get, post_json, Tried},
};
use serde_json::{json, Value};

const MUSIC: &str = "https://music.youtube.com/youtubei/v1/";
/// Only songs, not videos or albums.
const SONGS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";
/// One of its programs gets the lines with their times, the other one without.
pub fn ask(what: &str, phone: bool, more: Value) -> Tried<Value> {
    let (name, version) = if phone { ("ANDROID_MUSIC", "7.21.50") } else { ("WEB_REMIX", "1.20250101.01.00") };
    let mut all = json!({"context": {"client": {"clientName": name, "clientVersion": version, "hl": "en"}}});
    for (k, v) in more.as_object().into_iter().flatten() {
        all[k] = v.clone();
    }
    post_json(&format!("{MUSIC}{what}?prettyPrint=false"), &all)
}
/// Everything with this name, wherever it is.
fn every<'a>(v: &'a Value, name: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(all) => all.iter().for_each(|(k, v)| if k == name { out.push(v) } else { every(v, name, out) }),
        Value::Array(all) => all.iter().for_each(|v| every(v, name, out)),
        _ => (),
    }
}
pub fn all<'a>(v: &'a Value, name: &str) -> Vec<&'a Value> {
    let mut out = vec![];
    every(v, name, &mut out);
    out
}
pub fn runs(v: &Value) -> String {
    v["runs"].as_array().into_iter().flatten().filter_map(|r| r["text"].as_str()).collect()
}
/// A song there: its number, and how many seconds it has. Videos do not say that.
#[derive(Debug, Clone)]
pub struct Known {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub long: f64,
    pub art: Option<String>,
}
/// The songs on a page of results.
fn known(page: &Value, many: usize) -> Vec<Known> {
    let one = |song: &&Value| {
        let mut rows = song["flexColumns"].as_array()?.iter().map(|c| runs(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]));
        let (title, about) = (rows.next()?, rows.next()?);
        let parts: Vec<&str> = about.split(" • ").collect();
        let art = all(song, "url").iter().filter_map(|u| u.as_str()).find(|u| u.contains("=w")).and_then(|u| Some(format!("{}=w120-h120-l90-rj", u.rsplit_once('=')?.0)));
        let long = parts.last()?.split(':').try_fold(0.0, |all, p| Some(all * 60.0 + p.trim().parse::<f64>().ok()?))?;
        Some(Known { id: all(song, "videoId").first()?.as_str()?.to_owned(), title, artist: parts[0].to_owned(), long, art })
    };
    all(page, "musicResponsiveListItemRenderer").iter().filter_map(one).take(many).collect()
}
/// Up to fifty songs that go well with this one, as its own programs would play them.
fn like(id: &str) -> Tried<Vec<Known>> {
    let page = ask("next", false, json!({"videoId": id, "playlistId": format!("RDAMVM{id}"), "isAudioOnly": true}))?;
    let one = |v: &&Value| {
        let artist = runs(&v["longBylineText"]).split(" • ").next()?.to_owned();
        let long = runs(&v["lengthText"]).split(':').try_fold(0.0, |all, p| Some(all * 60.0 + p.trim().parse::<f64>().ok()?))?;
        // Whole concerts and hours of rain are no songs.
        (long < 900.0).then(|| Some(Known { id: v["videoId"].as_str()?.to_owned(), title: runs(&v["title"]), artist, long, art: None }))?
    };
    Ok(all(&page, "playlistPanelVideoRenderer").iter().filter_map(one).filter(|k| k.id != id).collect())
}
/// Where a radio begins.
#[derive(Clone, Debug, PartialEq)]
pub enum Seed {
    Artist(String),
    /// A song by its number there, or else by its name.
    Song(Option<String>, String),
}
/// Whether these are the same people; the first one counts.
pub fn sings(artist: &str, name: &str) -> bool {
    let first = |s: &str| s.split([',', '&']).next().unwrap_or(s).to_owned();
    !artist.is_empty() && alike(&first(artist), &first(name)) >= 0.75
}
/// Two of these, then one of those, as long as there are any, and none twice.
pub fn weave<T>(most: Vec<T>, some: Vec<T>) -> Vec<T> {
    let (mut most, mut some, mut all) = (most.into_iter(), some.into_iter(), vec![]);
    loop {
        let n = all.len();
        all.extend(most.by_ref().take(2));
        all.extend(some.next());
        if all.len() == n {
            return all;
        }
    }
}
/// The songs of a radio. `dice` makes it another one each time.
pub fn station(seed: &Seed, dice: usize) -> Tried<Vec<Known>> {
    let mut found = match seed {
        Seed::Song(Some(id), _) => like(id)?,
        Seed::Song(None, name) => {
            let first = songs(name)?.into_iter().next().ok_or("nobody knows this song")?;
            like(&first.id)?
        }
        Seed::Artist(name) => {
            let mut own = known(&ask("search", false, json!({"query": name, "params": SONGS}))?, 20);
            own.retain(|k| sings(&k.artist, name));
            let first = dice % own.len().clamp(1, 5);
            let from = own.get(first).ok_or("nobody has this name")?.id.clone();
            own.rotate_left(first);
            let (more, others) = like(&from).unwrap_or_default().into_iter().partition(|k| sings(&k.artist, name));
            own.extend::<Vec<_>>(more);
            weave(own, others)
        }
    };
    let mut there = std::collections::HashSet::new();
    found.retain(|k| there.insert(k.id.clone()) && there.insert(online::words(k.title.split(['(', '[']).next().unwrap_or_default()).concat() + "|" + &online::words(&k.artist).concat()));
    Ok(found)
}
pub fn songs(q: &str) -> Tried<Vec<Known>> {
    Ok(known(&ask("search", false, json!({"query": q, "params": SONGS}))?, 8))
}
/// What somebody may mean who writes this. Songs that only exist as a video come after the others.
pub fn find(q: &str) -> Tried<Vec<Known>> {
    let mut found = songs(q);
    let few = found.as_ref().map_or(0, Vec::len);
    if few < 5 {
        if let Ok(videos) = online::videos(q) {
            let all = videos.into_iter().take(8 - few).map(|(id, title)| {
                let art = Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
                Known { id, title, artist: String::new(), long: 0.0, art }
            });
            found = Ok(found.unwrap_or_default().into_iter().chain(all).collect());
        }
    }
    found
}
/// The same for a name that was heard, and may be written in a wrong way: what others look for shows the right one.
/// Nothing is better than some other song.
pub fn heard(name: &str) -> Tried<Option<Known>> {
    let all = ask("music/get_search_suggestions", false, json!({"input": name})).map(|p| all(&p, "searchSuggestionRenderer").into_iter().map(|r| runs(&r["suggestion"])).collect::<Vec<_>>());
    let mut meant = (0.75, name.to_owned());
    for s in all.unwrap_or_default() {
        let near = alike(name, &s);
        if near > meant.0 {
            meant = (near, s);
        }
    }
    let mut found = find(&meant.1)?;
    let known = online::words(name);
    let has = |k: &Known| {
        let all = online::words(&format!("{} {}", k.artist, k.title));
        known.iter().all(|w| all.contains(w))
    };
    let at = best(name, found.iter().map(|k| (&k.title[..], &k.artist[..])), |_| 0).or_else(|| found.iter().position(has)).or((meant.0 > 0.75).then_some(0));
    Ok(at.filter(|i| *i < found.len()).map(|i| found.swap_remove(i)))
}
/// The small picture of one that was found, but only from where they are.
pub fn art(k: &Known) -> Option<Vec<u8>> {
    let url = k.art.as_deref()?;
    let host = url.strip_prefix("https://")?.split('/').next()?;
    [".googleusercontent.com", ".ytimg.com", ".ggpht.com"].iter().any(|h| host.ends_with(h)).then(|| get(url).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn results_are_read() {
        let col = |t: &str| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": t}]}}});
        let page = json!([{"musicResponsiveListItemRenderer": {"flexColumns": [col("Demons"), col("Imagine Dragons • Night Visions • 2:58")], "x": {"videoId": "abc"}}}]);
        let k = &known(&page, 8)[0];
        assert_eq!((&k.id[..], &k.title[..], &k.artist[..], k.long), ("abc", "Demons", "Imagine Dragons", 178.0));
        assert!(art(&Known { art: Some("https://evil.example/a.ggpht.com".into()), ..k.clone() }).is_none());
    }
    #[test]
    fn two_and_then_one() {
        assert_eq!(weave(vec![1, 2, 3, 4, 5], vec![10, 20]), [1, 2, 10, 3, 4, 20, 5]);
        assert_eq!(weave(vec![1], vec![10, 20, 30]), [1, 10, 20, 30]);
        assert!(sings("Fairuz", "فيروز") && sings("Zedd, Alessia Cara", "Zedd") && !sings("", "Zedd") && !sings("Eagles", "Adele"));
    }
    #[test]
    #[ignore = "asks YouTube Music"]
    fn a_radio_goes_on() {
        for seed in [Seed::Artist("فيروز".into()), Seed::Artist("Adele".into()), Seed::Song(None, "Ed Sheeran - Shape of You".into())] {
            let all = station(&seed, 1).unwrap();
            println!("{seed:?} {}: {:#?}", all.len(), all.iter().take(14).map(|k| format!("{} | {}", k.artist, k.title)).collect::<Vec<_>>());
            assert!(all.len() > 20);
        }
    }
    #[test]
    #[ignore = "asks YouTube Music"]
    fn songs_are_found() {
        for q in ["shape of you", "تملي معاك", "ber zer ker wateva", "شيلة زلزلة"] {
            let all = find(q).unwrap();
            println!("{q}: {:#?}", all.iter().map(|k| format!("{} | {} | {} | {}", k.id, k.artist, k.title, k.long)).collect::<Vec<_>>());
            assert!(!all.is_empty() && art(&all[0]).is_some_and(|b| b.len() > 500));
        }
    }
}
