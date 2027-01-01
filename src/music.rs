//! YouTube Music, asked as its own programs do: songs by their name, and what is written about them. No key and no
//! account is needed. It is not made for others, so everything here may fail one day.
use crate::{
    alike::{alike, best, rank},
    online::{self, get, post_json, Tried},
    web,
};
use serde_json::{json, Value};
use std::path::PathBuf;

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
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub long: f64,
    pub art: Option<String>,
    /// Where it is from, or what else is known about it.
    pub from: String,
}
/// An album or a playlist there, or somebody who sings.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Whole {
    pub id: String,
    pub name: String,
    pub by: String,
    pub album: bool,
    pub art: Option<String>,
}
/// All that a search has found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    /// What was looked for instead, because it was written in a wrong way.
    pub meant: Option<String>,
    pub songs: Vec<Known>,
    pub people: Vec<Whole>,
    pub lists: Vec<Whole>,
}
impl Found {
    /// The addresses of all small pictures: of the songs, then the people, then the lists.
    pub fn pictures(&self) -> Vec<Option<String>> {
        let whole = self.people.iter().chain(&self.lists).map(|w| w.art.clone());
        self.songs.iter().map(|k| k.art.clone()).chain(whole).collect()
    }
}
fn seconds(s: &str) -> Option<f64> {
    s.contains(':').then(|| s.split(':').try_fold(0.0, |all, p| Some(all * 60.0 + p.trim().parse::<f64>().ok()?)))?
}
/// The address of its small picture.
fn small(v: &Value) -> Option<String> {
    let all = all(v, "url");
    let mut all = all.iter().filter_map(|u| u.as_str());
    let first = all.clone().find(|u| u.contains("=w")).and_then(|u| Some(format!("{}=w120-h120-l90-rj", u.rsplit_once('=')?.0)));
    first.or_else(|| all.find(|u| u.contains(".ytimg.com/")).map(str::to_owned))
}
/// All that is on a page with everything: what was meant, songs and videos, people, albums and playlists. The best
/// of all comes first.
fn everything(page: &Value) -> Found {
    let mut f = Found { meant: all(page, "correctedQuery").first().map(|q| runs(q)).filter(|q| !q.is_empty()), ..Default::default() };
    let card = all(page, "musicCardShelfRenderer").first().copied().unwrap_or(&Value::Null);
    let (name, about) = (runs(&card["title"]), runs(&card["subtitle"]));
    let mut one = |title: String, about: &str, v: &Value, whose: &str| {
        let parts: Vec<&str> = about.split(" • ").collect();
        let part = |i: usize| parts.get(i).copied().unwrap_or_default().to_owned();
        let id = |start: &str| {
            all(v, "playlistId").iter().chain(&all(v, "browseId")).filter_map(|p| p.as_str()).map(|p| p.strip_prefix("VL").unwrap_or(p)).find(|p| p.starts_with(start)).map(str::to_owned)
        };
        match parts[0] {
            "Song" | "Video" => {
                let Some(id) = all(v, "videoId").first().and_then(|i| i.as_str()) else { return };
                let long = parts.last().and_then(|p| seconds(p)).unwrap_or(0.0);
                // Below the name of an artist nobody says again who sings.
                let artist = if parts.len() < 2 || seconds(parts[1]).is_some() || parts[1].ends_with(" views") { whose.to_owned() } else { part(1) };
                let from = if parts[0] == "Video" { "Video".into() } else { String::new() };
                f.songs.push(Known { id: id.into(), title, artist, long, art: small(v), from });
            }
            "Artist" => f.people.push(Whole { name: title, by: part(1), art: small(v), ..Default::default() }),
            "Album" | "Single" | "EP" => {
                if let Some(id) = id("OLAK5uy_") {
                    f.lists.push(Whole { id, name: title, by: part(1), album: true, art: small(v) });
                }
            }
            "Playlist" => {
                if let Some(id) = id("PL").or_else(|| id("RDCLAK")) {
                    f.lists.push(Whole { id, name: title, by: part(1), album: false, art: small(v) });
                }
            }
            _ => (),
        }
    };
    let inner = |v: &Value| -> Vec<Value> { all(v, "musicResponsiveListItemRenderer").into_iter().cloned().collect() };
    let whose = if about.starts_with("Artist") { name.clone() } else { String::new() };
    if !name.is_empty() {
        // Without the songs below it.
        let mut bare = card.clone();
        bare["contents"] = Value::Null;
        one(name, &about, &bare, "");
    }
    let below = inner(card);
    for (v, whose) in below.iter().map(|v| (v, &whose[..])).chain(inner(page).iter().filter(|v| !below.contains(v)).map(|v| (v, ""))) {
        let mut rows = v["flexColumns"].as_array().into_iter().flatten().map(|c| runs(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]));
        if let (Some(title), Some(mut about)) = (rows.next(), rows.next()) {
            // Below the best result nobody says that they are videos.
            if !whose.is_empty() || !["Song", "Video", "Artist", "Album", "Single", "EP", "Playlist", "Profile", "Episode", "Podcast", "Chart"].contains(&about.split(" • ").next().unwrap_or_default())
            {
                about = if about.starts_with("Song") || about.starts_with("Video") { about } else { format!("Video • {about}") };
            }
            one(title, &about, v, whose);
        }
    }
    f
}
/// The songs on a page of results.
fn known(page: &Value, many: usize) -> Vec<Known> {
    let one = |song: &&Value| {
        let mut rows = song["flexColumns"].as_array()?.iter().map(|c| runs(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]));
        let (title, about) = (rows.next()?, rows.next()?);
        let parts: Vec<&str> = about.split(" • ").collect();
        let from = if parts.len() > 2 { parts[1].to_owned() } else { String::new() };
        Some(Known { id: all(song, "videoId").first()?.as_str()?.to_owned(), title, artist: parts[0].to_owned(), long: seconds(parts.last()?)?, art: small(song), from })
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
        (long < 900.0).then(|| Some(Known { id: v["videoId"].as_str()?.to_owned(), title: runs(&v["title"]), artist, long, ..Default::default() }))?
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
/// Whether somebody is one of those who sing.
pub fn among(artist: &str, name: &str) -> bool {
    sings(artist, name) || artist.split([',', '&']).any(|a| sings(a.trim(), name))
}
/// The songs of a radio, a part at a time. `dice` makes it another one each time.
pub fn station(seed: &Seed, dice: usize, tell: &mut dyn FnMut(Vec<Known>)) -> Tried<()> {
    let found = match seed {
        Seed::Song(Some(id), _) => like(id)?,
        Seed::Song(None, name) => {
            let first = songs(name)?.into_iter().next().ok_or("nobody knows this song")?;
            like(&first.id)?
        }
        Seed::Artist(name) => {
            // Only this one, and all there is.
            if !all_of(name, dice, tell).inspect_err(|e| eprintln!("No page of this artist {e}")).unwrap_or(false) {
                let mut own = songs(name)?;
                own.retain(|k| sings(&k.artist, name));
                tell(once(mix(own, dice)));
            }
            return Ok(());
        }
    };
    tell(once(found));
    Ok(())
}
/// Only artists.
const PEOPLE: &str = "EgWKAQIgAWoMEA4QChADEAQQCRAF";
/// So many songs of one are enough, a hundred at a time.
const MANY: usize = 6;
/// How somebody is called there, and the page about them.
fn page_of(name: &str) -> Tried<Option<(String, Value)>> {
    let page = ask("search", false, json!({"query": name, "params": PEOPLE}))?;
    let one = |r: &Value| {
        let who = runs(&r["flexColumns"][0]["musicResponsiveListItemFlexColumnRenderer"]["text"]);
        let id = all(&r["navigationEndpoint"], "browseId").first()?.as_str().filter(|i| i.starts_with("UC"))?.to_owned();
        Some((who, id))
    };
    // The name may be written in other letters there, but then it is the first one.
    let people: Vec<_> = all(&page, "musicResponsiveListItemRenderer").into_iter().filter_map(one).collect();
    let other = |w: &str| w.is_ascii() != name.is_ascii();
    let Some((who, id)) = people.iter().find(|p| sings(&p.0, name)).or(people.first().filter(|p| other(&p.0))) else { return Ok(None) };
    Ok(Some((who.clone(), ask("browse", false, json!({"browseId": id}))?)))
}
/// Songs for a mood: out of so many of the lists with these names, or if they are gone, out of others of that page.
pub fn mood(place: &str, names: &[&str], many: usize, dice: usize) -> Tried<Vec<Known>> {
    let moods = ask("browse", false, json!({"browseId": "FEmusic_moods_and_genres"}))?;
    let button = all(&moods, "musicNavigationButtonRenderer").into_iter().find(|b| runs(&b["buttonText"]) == place).ok_or("there is no such mood")?;
    let to = &button["clickCommand"]["browseEndpoint"];
    let page = ask("browse", false, json!({"browseId": to["browseId"], "params": to["params"]}))?;
    let one = |v: &Value| {
        let id = all(v, "playlistId").into_iter().filter_map(|i| i.as_str()).find(|i| i.starts_with("RDCLAK5uy_"))?;
        Some((runs(&v["title"]).trim().to_owned(), id.to_owned()))
    };
    let mut lists: Vec<(String, String)> = all(&page, "musicTwoRowItemRenderer").into_iter().filter_map(one).collect();
    lists.sort();
    lists.dedup();
    if lists.iter().any(|l| names.contains(&&l.0[..])) {
        lists.retain(|l| names.contains(&&l.0[..]));
    }
    scatter(&mut lists, dice);
    let mut songs = vec![];
    for (_, id) in lists.iter().take(many) {
        let page = ask("browse", false, json!({"browseId": format!("VL{id}")}))?;
        songs.extend(all(&page, "musicResponsiveListItemRenderer").into_iter().filter_map(|r| theirs(r, "")));
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Ok(once(songs))
}
/// What is known about somebody who sings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Person {
    pub name: String,
    /// How many listen.
    pub heard: String,
    /// The wide picture, without its size.
    pub art: Option<String>,
    pub songs: Vec<Known>,
    pub albums: Vec<Whole>,
    pub singles: Vec<Whole>,
    /// Others whom the same people like.
    pub others: Vec<Whole>,
}
pub fn person(name: &str) -> Tried<Option<Person>> {
    Ok(page_of(name)?.map(|(who, page)| about(&who, &page)))
}
fn about(who: &str, page: &Value) -> Person {
    let head = page["header"].as_object().and_then(|h| h.values().next()).unwrap_or(&Value::Null);
    let wide = all(&head["thumbnail"], "url").into_iter().filter_map(|u| u.as_str()).find_map(|u| u.rsplit_once("=w"));
    let mut p = Person { name: who.to_owned(), heard: runs(&head["monthlyListenerCount"]), art: wide.map(|u| u.0.to_owned()), ..Default::default() };
    if let Some(shelf) = all(page, "musicShelfRenderer").first() {
        p.songs = once(all(shelf, "musicResponsiveListItemRenderer").into_iter().filter_map(|r| theirs(r, who)).collect());
    }
    for shelf in all(page, "musicCarouselShelfRenderer") {
        let title = runs(&shelf["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"]);
        let one = |v: &Value| {
            let (name, by) = (runs(&v["title"]), runs(&v["subtitle"]));
            let id = all(v, "playlistId").into_iter().filter_map(|i| i.as_str()).find(|i| i.starts_with("OLAK5uy_"));
            Whole { id: id.unwrap_or_default().to_owned(), name, by, album: true, art: small(v) }
        };
        let mut some: Vec<Whole> = all(shelf, "musicTwoRowItemRenderer").into_iter().map(one).collect();
        match &title[..] {
            "Albums" | "Singles & EPs" => {
                some.retain(|w| !w.id.is_empty());
                *if title == "Albums" { &mut p.albums } else { &mut p.singles } = some;
            }
            "Fans might also like" => p.others = some.into_iter().map(|w| Whole { album: false, ..w }).collect(),
            _ => (),
        }
    }
    p
}
/// The same picture in another size, if it is one that can be had in any.
pub fn sized(url: &str, w: u32, h: u32) -> String {
    match url.rsplit_once("=w") {
        Some((bare, _)) => format!("{bare}=w{w}-h{h}-p-l90-rj"),
        None if url.contains(".googleusercontent.com/") => format!("{url}=w{w}-h{h}-p-l90-rj"),
        None => url.to_owned(),
    }
}
/// All songs of an artist, those that are heard most first. Says whether there were any.
fn all_of(name: &str, dice: usize, tell: &mut dyn FnMut(Vec<Known>)) -> Tried<bool> {
    let Some((who, page)) = page_of(name)? else { return Ok(false) };
    let shelf = all(&page, "musicShelfRenderer").into_iter().flat_map(|s| all(s, "browseId")).filter_map(|v| v.as_str()).find(|l| l.starts_with("VL"));
    let Some(shelf) = shelf else { return Ok(false) };
    let mut page = ask("browse", false, json!({"browseId": shelf}))?;
    let mut any = false;
    for n in 1.. {
        let found: Vec<Known> = all(&page, "musicResponsiveListItemRenderer").into_iter().filter_map(|r| theirs(r, &who)).collect();
        any |= !found.is_empty();
        tell(once(mix(found, dice)));
        let next = all(&page, "continuationCommand").first().and_then(|c| c["token"].as_str()).map(str::to_owned);
        let Some(next) = next.filter(|_| n < MANY) else { break };
        std::thread::sleep(std::time::Duration::from_millis(400));
        let Ok(more) = ask("browse", false, json!({"continuation": next})) else { break };
        page = more;
    }
    Ok(any)
}
/// A row in the list of an artist.
fn theirs(r: &Value, who: &str) -> Option<Known> {
    let mut rows = r["flexColumns"].as_array()?.iter().map(|c| runs(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]));
    let (title, artist) = (rows.next()?, rows.next().unwrap_or_default());
    let id = r["playlistItemData"]["videoId"].as_str()?.to_owned();
    let from = rows.find(|r| r.ends_with(" plays")).unwrap_or_default();
    Some(Known { id, title, artist: if artist.is_empty() { who.to_owned() } else { artist }, art: small(r), from, ..Default::default() })
}
/// In another order each time, but what most people like still comes sooner.
fn mix<T>(mut all: Vec<T>, dice: usize) -> Vec<T> {
    for part in all.chunks_mut(20) {
        scatter(part, dice);
    }
    all
}
/// In any order.
pub fn scatter<T>(all: &mut [T], dice: usize) {
    let mut dice = dice | 1;
    for i in (1..all.len()).rev() {
        dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        all.swap(i, (dice >> 8) % (i + 1));
    }
}
/// What a song is called, without what stands in brackets: other recordings of it are the same song.
pub fn core(title: &str) -> String {
    let bare = online::words(title.split(['(', '[']).next().unwrap_or_default()).concat();
    // Some begin with one.
    if bare.is_empty() {
        online::words(title).concat()
    } else {
        bare
    }
}
/// Who is meant by "like Adele" or "songs by Adele". A song may be called like that too, so it has to be compared with
/// who sings.
pub fn whose(words: &str) -> &str {
    const BEFORE: [&str; 14] =
        ["something like ", "songs like ", "music like ", "like ", "some songs by ", "all songs by ", "songs by ", "songs of ", "music by ", "something by ", "أغاني ", "اغاني ", "مثل ", "زي "];
    let words = words.trim();
    let start = |w: &&str| words.get(..w.len()).is_some_and(|s| s.eq_ignore_ascii_case(w));
    BEFORE.iter().find(|w| start(w)).map_or(words, |w| words[w.len()..].trim())
}
/// No song twice.
fn once(mut found: Vec<Known>) -> Vec<Known> {
    let mut there = std::collections::HashSet::new();
    found.retain(|k| there.insert(k.id.clone()) && there.insert(core(&k.title) + "|" + &online::words(&k.artist).concat()));
    found
}
/// So many songs of a list are taken, a hundred at a time.
const PAGES: usize = 20;
/// One row of a list there. Songs that are gone have no number any more.
fn row(v: &Value) -> Option<(String, String)> {
    let mut rows = v["flexColumns"].as_array()?.iter().map(|c| runs(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]));
    let (title, artist) = (rows.next()?, rows.next().unwrap_or_default());
    let id = v["playlistItemData"]["videoId"].as_str().or_else(|| all(v, "videoId").first()?.as_str())?;
    // Videos often say it all in their title.
    Some((id.to_owned(), if artist.is_empty() || title.contains(" - ") { title } else { format!("{artist} - {title}") }))
}
/// The page that Spotify makes for other sites has the songs in it, a hundred at the most.
fn spotify(page: &str) -> Option<(String, Vec<PathBuf>)> {
    let (_, rest) = page.split_once("id=\"__NEXT_DATA__\"")?;
    let data: Value = serde_json::from_str(rest.split_once('>')?.1.split_once("</script>")?.0).ok()?;
    let of = &data["props"]["pageProps"]["state"]["data"]["entity"];
    let one = |t: &Value| {
        let id = t["uri"].as_str()?.strip_prefix("spotify:track:")?;
        let (title, who) = (t["title"].as_str()?, t["subtitle"].as_str().unwrap_or_default().replace('\u{a0}', " "));
        Some(web::path(web::SPOTIFY, id, &if who.is_empty() { title.to_owned() } else { format!("{who} - {title}") })).filter(|p| web::of(p).is_some())
    };
    Some((of["name"].as_str().unwrap_or_default().to_owned(), of["trackList"].as_array()?.iter().filter_map(one).collect()))
}
/// The name of a list there, and its songs.
pub fn list((service, kind, id): (&str, &str, &str)) -> Tried<(String, Vec<PathBuf>)> {
    if service == web::SPOTIFY {
        let page = get(&format!("https://open.spotify.com/embed/{kind}/{id}"))?;
        return spotify(&String::from_utf8_lossy(&page)).ok_or_else(|| "Spotify does not show this list".into());
    }
    let mut page = ask("browse", false, json!({"browseId": format!("VL{id}")}))?;
    let name = all(&page, "musicResponsiveHeaderRenderer").first().map(|h| runs(&h["title"])).unwrap_or_default();
    let mut songs = vec![];
    for n in 1.. {
        songs.extend(all(&page, "musicResponsiveListItemRenderer").into_iter().filter_map(row).map(|(id, name)| web::path(web::YOUTUBE, &id, &name)).filter(|p| web::of(p).is_some()));
        let next = all(&page, "continuationCommand").first().and_then(|c| c["token"].as_str()).map(str::to_owned);
        let Some(next) = next.filter(|_| n < PAGES) else { break };
        // It is not to be hurried.
        std::thread::sleep(std::time::Duration::from_millis(400));
        // What there is so far is better than nothing.
        let Ok(more) = ask("browse", false, json!({"continuation": next})) else { break };
        page = more;
    }
    Ok((name, songs))
}
/// All songs of one that was found. In albums nobody says again who sings.
pub fn whole(w: &Whole) -> Tried<(String, Vec<PathBuf>)> {
    let (_, songs) = list((web::YOUTUBE, if w.album { "album" } else { "playlist" }, &w.id))?;
    // All of an album have its cover.
    if let Some(art) = w.art.as_deref().filter(|_| w.album) {
        songs.iter().filter_map(|p| web::of(p)).for_each(|(_, id)| online::shown(id, art));
    }
    let named = |p: PathBuf| match (web::of(&p), p.file_stem().map(|s| s.to_string_lossy().into_owned())) {
        (Some((_, id)), Some(name)) if w.album && !w.by.is_empty() && !name.contains(" - ") => web::path(web::YOUTUBE, id, &format!("{} - {name}", w.by)),
        _ => p,
    };
    Ok((w.name.clone(), songs.into_iter().map(named).collect()))
}
pub fn songs(q: &str) -> Tried<Vec<Known>> {
    Ok(known(&ask("search", false, json!({"query": q, "params": SONGS}))?, 20))
}
/// How many seconds these videos have, by their numbers.
pub fn lengths(ids: &[String]) -> Tried<std::collections::HashMap<String, f64>> {
    let page = ask("music/get_queue", false, json!({"videoIds": ids}))?;
    let one = |r: &Value| Some((r["videoId"].as_str()?.to_owned(), seconds(&runs(&r["lengthText"]))?));
    Ok(all(&page, "playlistPanelVideoRenderer").into_iter().filter_map(one).collect())
}
/// What somebody may mean who writes this. Songs that only exist as a video come after the others.
pub fn find(q: &str) -> Tried<Vec<Known>> {
    let found = songs(q);
    if found.as_ref().map_or(0, Vec::len) >= 5 {
        return found;
    }
    match clips(q) {
        Ok(videos) => Ok(found.unwrap_or_default().into_iter().chain(videos).take(8).collect()),
        Err(_) => found,
    }
}
/// Videos of YouTube, for what its music does not know.
fn clips(q: &str) -> Tried<Vec<Known>> {
    let one = |(id, title): (String, String)| {
        let art = Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        Known { id, title, art, from: "YouTube".into(), ..Default::default() }
    };
    Ok(online::videos(q)?.into_iter().take(8).map(one).collect())
}
/// Everything with this name: songs, who sings, albums and playlists. The two questions are asked at the same time.
pub fn search(q: &str) -> Tried<Found> {
    let (songs, page) = std::thread::scope(|s| {
        let page = s.spawn(|| ask("search", false, json!({"query": q})).map_err(|e| e.to_string()));
        (songs(q), page.join())
    });
    let page = page.unwrap_or_else(|_| Err("it fell".into()));
    if let (Err(e), Err(_)) = (&songs, &page) {
        return Err(e.to_string().into());
    }
    let mut f = join(q, songs.unwrap_or_default(), page.map(|p| everything(&p)).unwrap_or_default());
    if f.songs.len() < 5 {
        let more = clips(q).unwrap_or_default();
        f.songs.extend(more);
        tidy(&mut f.songs);
    }
    Ok(f)
}
/// None twice: neither the same number, nor the same name by the same people.
fn tidy(all: &mut Vec<Known>) {
    let mut there = std::collections::HashSet::new();
    all.retain(|k| {
        let name = format!("{}|{}", online::words(&k.title).concat(), online::words(k.artist.split([',', '&']).next().unwrap_or_default()).concat());
        there.insert(k.id.clone()) && there.insert(name)
    });
}
/// Songs first, in the order in which they were found, but before all of them the one that is the best of
/// everything, if it is what was written. A few videos come last.
fn join(q: &str, songs: Vec<Known>, mut rest: Found) -> Found {
    let q = rest.meant.as_deref().unwrap_or(q);
    let (mut first, mut last) = (vec![], vec![]);
    for (i, k) in std::mem::take(&mut rest.songs).into_iter().enumerate() {
        if i == 0 && k.from != "Video" && rank(q, &k.title, &k.artist) > 0.0 {
            // The other list knows more about it.
            first.push(songs.iter().find(|s| s.id == k.id).cloned().unwrap_or(k));
        } else {
            last.push(k);
        }
    }
    // Songs of the mixed list that the other one does not have, then what are only videos.
    let (videos, others): (Vec<_>, Vec<_>) = last.into_iter().partition(|k| k.from == "Video");
    rest.songs = first.into_iter().chain(songs).chain(others.into_iter().filter(|k| rank(q, &k.title, &k.artist) > 0.0)).collect();
    tidy(&mut rest.songs);
    rest.songs.truncate(24);
    rest.songs.extend(videos.into_iter().take(6));
    tidy(&mut rest.songs);
    // Whoever has that name comes first.
    rest.people.sort_by(|a, b| alike(q, &b.name).total_cmp(&alike(q, &a.name)));
    rest.people.dedup_by(|a, b| a.name == b.name);
    rest.people.truncate(3);
    rest.lists.sort_by_key(|l| rank(q, &l.name, &l.by) == 0.0);
    rest.lists.truncate(6);
    rest
}
/// What others write who begin like this.
pub fn guess(start: &str) -> Tried<Vec<String>> {
    let page = ask("music/get_search_suggestions", false, json!({"input": start}))?;
    Ok(all(&page, "searchSuggestionRenderer").into_iter().map(|r| runs(&r["suggestion"])).filter(|s| !s.is_empty()).collect())
}
/// The same for a name that was heard, and may be written in a wrong way: what others look for shows the right one.
/// Nothing is better than some other song.
pub fn heard(name: &str) -> Tried<Option<Known>> {
    let mut meant = (0.75, name.to_owned());
    for s in guess(name).unwrap_or_default() {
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
    picture(k.art.as_deref()?)
}
pub fn picture(url: &str) -> Option<Vec<u8>> {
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
        assert_eq!((&k.id[..], &k.title[..], &k.artist[..], &k.from[..], k.long), ("abc", "Demons", "Imagine Dragons", "Night Visions", 178.0));
        assert!(art(&Known { art: Some("https://evil.example/a.ggpht.com".into()), ..k.clone() }).is_none());
    }
    #[test]
    fn everything_is_read() {
        let one = |title: &str, about: &str, more: Value| {
            let col = |t: &str| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": t}]}}});
            json!({"musicResponsiveListItemRenderer": {"flexColumns": [col(title), col(about)], "x": more}})
        };
        let page = json!([
            {"showingResultsForRenderer": {"correctedQuery": {"runs": [{"text": "adele"}, {"text": " hello"}]}}},
            {"musicCardShelfRenderer": {"title": {"runs": [{"text": "Adele"}]}, "subtitle": {"runs": [{"text": "Artist • 9M monthly audience"}]}, "contents": [one("Hello", "Song • 4:56", json!({"videoId": "a"}))]}},
            one("Hello (Live)", "Video • Adele • 110M views", json!({"videoId": "b"})),
            one("25", "Album • Adele • 2015", json!({"playlistId": "OLAK5uy_x"})),
            one("Hits", "Playlist • YouTube Music • 50 songs", json!({"browseId": "VLRDCLAK5uy_y"})),
            one("Talk", "Episode • May 2", json!({"videoId": "c"})),
        ]);
        let f = everything(&page);
        assert_eq!(f.meant.as_deref(), Some("adele hello"));
        assert_eq!(f.songs.iter().map(|k| (&k.id[..], &k.artist[..], k.long)).collect::<Vec<_>>(), [("a", "Adele", 296.0), ("b", "Adele", 0.0)]);
        assert_eq!((f.people.len(), &f.people[0].name[..]), (1, "Adele"));
        assert_eq!(f.lists.iter().map(|l| (&l.id[..], l.album)).collect::<Vec<_>>(), [("OLAK5uy_x", true), ("RDCLAK5uy_y", false)]);
        // The same song of the other list is not there twice, and videos come last.
        let song = |id: &str, title: &str| Known { id: id.into(), title: title.into(), artist: "Adele".into(), long: 296.0, ..Default::default() };
        let all = join("adel helo", vec![song("d", "Skyfall"), song("a", "Hello"), song("e", "Hello")], f);
        assert_eq!(all.songs.iter().map(|k| &k.id[..]).collect::<Vec<_>>(), ["a", "d", "b"]);
    }
    #[test]
    #[ignore = "asks YouTube Music"]
    fn a_search_finds_everything() {
        for q in ["adel helo", "فيروز", "gims est-ce que"] {
            let at = std::time::Instant::now();
            let f = search(q).unwrap();
            println!(
                "{q} {:?} meant {:?}\n{:#?}\n{:?}\n{:?}",
                at.elapsed(),
                f.meant,
                f.songs.iter().map(|k| format!("{} | {} | {} | {}", k.artist, k.title, k.long, k.from)).collect::<Vec<_>>(),
                f.people.iter().map(|p| &p.name).collect::<Vec<_>>(),
                f.lists.iter().map(|l| (&l.name, &l.id)).collect::<Vec<_>>()
            );
            assert!(f.songs.len() > 8 && !f.lists.is_empty() && f.pictures().iter().flatten().count() > 8);
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        println!("{:?}", guess("adel hel"));
        let list = list(("youtube", "album", "OLAK5uy_kvNxlpRlN4xe2SgxAFqj9ON0kePNJLZ1U")).unwrap();
        println!("{list:?}");
    }
    #[test]
    fn lists_are_read() {
        let col = |t: &str| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": t}]}}});
        let of = |title: &str, who: &str| row(&json!({"flexColumns": [col(title), col(who)], "playlistItemData": {"videoId": "dQw4w9WgXcQ"}})).unwrap().1;
        assert_eq!((of("Hello", "Adele"), of("Adele - Hello (Video)", "AdeleVEVO")), ("Adele - Hello".into(), "Adele - Hello (Video)".into()));
        assert!(row(&json!({"flexColumns": [col("Deleted video")]})).is_none());
        let page = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Mine","trackList":[{"uri":"spotify:track:7qiZfU4dY1lWllzX7mPBI3","title":"Hi","subtitle":"A,\u00a0B"},{"uri":"spotify:episode:7qiZfU4dY1lWllzX7mPBI3","title":"Talk"}]}}}}}}</script>"#;
        assert_eq!(spotify(page), Some(("Mine".into(), vec![web::path(web::SPOTIFY, "7qiZfU4dY1lWllzX7mPBI3", "A, B - Hi")])));
        assert_eq!(spotify("<html>"), None);
    }
    #[test]
    fn the_songs_of_somebody() {
        assert_eq!(["like Billie Eilish", "Songs by Adele", "أغاني فيروز", "Adele", "li"].map(whose), ["Billie Eilish", "Adele", "فيروز", "Adele", "li"]);
        assert!(!sings("Madonna", whose("Like a Prayer")));
        assert!(among("Zedd, Alessia Cara", "Alessia Cara") && !among("Billie Eilish", "Taylor Swift"));
        assert!(core("Style (Taylor's Version)") == core("Style") && core("(I Can't) Go") != core("(You) Go"));
        let mut all: Vec<_> = (0..50).collect();
        all = mix(all, 7);
        assert!(all != (0..50).collect::<Vec<_>>() && all[..20].iter().all(|n| *n < 20));
        all.sort();
        assert_eq!(all, (0..50).collect::<Vec<_>>());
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
        for seed in [Seed::Artist("فيروز".into()), Seed::Artist("Taylor Swift".into()), Seed::Artist("Billie Eilish".into()), Seed::Song(None, "Ed Sheeran - Shape of You".into())] {
            let mut all = vec![];
            station(&seed, 1, &mut |more| all.extend(more)).unwrap();
            if let Seed::Artist(name) = &seed {
                let others: Vec<_> = all.iter().filter(|k| !among(&k.artist, name)).map(|k| &k.artist).collect();
                println!("Others: {others:?}");
            }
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
