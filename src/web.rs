//! Songs that are not on this computer but at YouTube or Spotify. They stand in the queue like files, with a
//! path that no file can have: `web:/youtube/dQw4w9WgXcQ/Artist - Title.youtube`. So all that goes by the name
//! of a song works for them too. The page plays them in the players that those sites offer for other pages.
use std::path::{Path, PathBuf};

pub const YOUTUBE: &str = "youtube";
pub const SPOTIFY: &str = "spotify";

fn valid(service: &str, id: &str) -> Option<&'static str> {
    let plain = |b: u8| b.is_ascii_alphanumeric();
    match service {
        YOUTUBE if id.len() == 11 && id.bytes().all(|b| plain(b) || b == b'-' || b == b'_') => Some(YOUTUBE),
        SPOTIFY if id.len() == 22 && id.bytes().all(plain) => Some(SPOTIFY),
        _ => None,
    }
}
pub fn path(service: &str, id: &str, name: &str) -> PathBuf {
    // A stroke would end the name.
    let name: String = name.chars().filter(|c| !c.is_control()).map(|c| if matches!(c, '/' | '\\') { '\u{2044}' } else { c }).collect();
    let name = name.trim();
    PathBuf::from(format!("web:/{service}/{id}/{}.{service}", if name.is_empty() { id } else { name }))
}
/// Where it is, and its number there. `None` for a file.
pub fn of(p: &Path) -> Option<(&'static str, &str)> {
    let (service, rest) = p.to_str()?.strip_prefix("web:/")?.split_once('/')?;
    let (id, name) = rest.split_once('/')?;
    let service = valid(service, id)?;
    name.strip_suffix(service)?.strip_suffix('.').filter(|n| !n.is_empty() && !n.contains(['/', '\\'])).map(|_| (service, id))
}
pub fn link(p: &Path) -> Option<String> {
    of(p).map(|(service, id)| if service == SPOTIFY { format!("https://open.spotify.com/track/{id}") } else { format!("https://www.youtube.com/watch?v={id}") })
}

/// What an address leads to.
#[derive(Debug, PartialEq)]
pub enum Place<'a> {
    /// `music`: the site for music. `radio`: in an endless list of songs that YouTube made.
    Video {
        id: &'a str,
        music: bool,
        radio: bool,
    },
    Track(&'a str),
    /// A short video, made to be flicked past.
    Reel,
    Podcast,
}
pub fn place(url: &str) -> Option<Place<'_>> {
    let (host, rest) = url.trim().strip_prefix("https://")?.split_once('/')?;
    let (path, query) = rest.split('#').next()?.split_once('?').unwrap_or((rest, ""));
    let value = |k: &str| query.split('&').find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
    match host {
        "www.youtube.com" | "m.youtube.com" | "youtube.com" | "music.youtube.com" | "youtu.be" => {
            if path.starts_with("shorts/") {
                return Some(Place::Reel);
            }
            let id = if host == "youtu.be" { path } else { value("v").filter(|_| path == "watch")? };
            valid(YOUTUBE, id)?;
            Some(Place::Video { id, music: host == "music.youtube.com", radio: value("list").is_some_and(|l| l.starts_with("RD")) })
        }
        "open.spotify.com" => {
            let mut parts = path.split('/').skip_while(|p| p.starts_with("intl-"));
            match (parts.next()?, parts.next()?) {
                ("track", id) => valid(SPOTIFY, id).map(|_| Place::Track(id)),
                ("episode" | "show", _) => Some(Place::Podcast),
                _ => None,
            }
        }
        _ => None,
    }
}
/// A list of songs that an address leads to: its service, what it is, and its number there.
pub fn list(url: &str) -> Option<(&'static str, &'static str, String)> {
    let (host, rest) = url.trim().strip_prefix("https://")?.split_once('/')?;
    let (path, query) = rest.split('#').next()?.split_once('?').unwrap_or((rest, ""));
    let plain = |id: &&str| id.len() >= 10 && id.len() < 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    match host {
        "www.youtube.com" | "m.youtube.com" | "youtube.com" | "music.youtube.com" if path == "playlist" => {
            let id = query.split('&').find_map(|p| p.strip_prefix("list=")).filter(plain)?;
            Some((YOUTUBE, "playlist", id.to_owned()))
        }
        "open.spotify.com" => {
            let mut parts = path.split('/').skip_while(|p| p.starts_with("intl-"));
            let kind = ["playlist", "album"].into_iter().find(|k| parts.clone().next() == Some(k))?;
            valid(SPOTIFY, parts.nth(1)?).map(|_| (SPOTIFY, kind, path.rsplit('/').next().unwrap_or_default().to_owned())).filter(|l| valid(SPOTIFY, &l.2).is_some())
        }
        _ => None,
    }
}
/// The name in the title of a page, without what the site and the browser add to it: `(3) A song - YouTube`.
pub fn title(page: &str) -> String {
    let t = page.trim();
    // The number of messages that wait.
    let t = t.strip_prefix('(').and_then(|r| r.split_once(") ")).filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'+')).map_or(t, |(_, r)| r);
    if let Some(t) = t.strip_suffix("| Spotify").map(str::trim) {
        for by in [" - song and lyrics by ", " - song by "] {
            if let Some((song, who)) = t.split_once(by) {
                return format!("{who} - {song}");
            }
        }
        return t.to_owned();
    }
    let ends = [" - YouTube Music", " | YouTube Music", " - YouTube"];
    let t = ends.iter().find_map(|e| t.strip_suffix(e)).unwrap_or(t).trim();
    if ["YouTube", "YouTube Music", "- YouTube", "Spotify"].contains(&t) || t.contains("://") {
        String::new()
    } else {
        t.to_owned()
    }
}

/// Whether both are the same song of the web, whatever it is called.
pub fn same(a: &Path, b: &Path) -> bool {
    of(a).is_some_and(|a| Some(a) == of(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_is_no_file_but_has_a_name() {
        let p = path(YOUTUBE, "dQw4w9WgXcQ", "AC/DC - What? No: \"1.5\"");
        assert_eq!(of(&p), Some((YOUTUBE, "dQw4w9WgXcQ")));
        assert_eq!(p.file_stem().unwrap().to_str(), Some("AC\u{2044}DC - What? No: \"1.5\""));
        assert_eq!(link(&p).unwrap(), "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(of(&path(SPOTIFY, "7qiZfU4dY1lWllzX7mPBI3", "")), Some((SPOTIFY, "7qiZfU4dY1lWllzX7mPBI3")));
        for no in ["C:/music/a.mp3", "web:/youtube/../a.youtube", "web:/youtube/dQw4w9WgXcQ/a.spotify", "web:/youtube/dQw4w9WgXcQ/x/a.youtube", "web:/youtube/dQw4w9Wg\"cQ/a.youtube"] {
            assert_eq!(of(Path::new(no)), None, "{no}");
        }
    }
    #[test]
    fn addresses() {
        let id = "dQw4w9WgXcQ";
        assert_eq!(place("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=3s"), Some(Place::Video { id, music: false, radio: false }));
        assert_eq!(place("https://www.youtube.com/watch?list=RDdQw4w9WgXcQ&v=dQw4w9WgXcQ"), Some(Place::Video { id, music: false, radio: true }));
        assert_eq!(place("https://music.youtube.com/watch?v=dQw4w9WgXcQ"), Some(Place::Video { id, music: true, radio: false }));
        assert_eq!(place("https://youtu.be/dQw4w9WgXcQ?si=x"), Some(Place::Video { id, music: false, radio: false }));
        assert_eq!(place("https://www.youtube.com/shorts/dQw4w9WgXcQ"), Some(Place::Reel));
        assert_eq!(place("https://open.spotify.com/intl-de/track/7qiZfU4dY1lWllzX7mPBI3?si=1"), Some(Place::Track("7qiZfU4dY1lWllzX7mPBI3")));
        assert_eq!(place("https://open.spotify.com/episode/7qiZfU4dY1lWllzX7mPBI3"), Some(Place::Podcast));
        for no in ["https://www.youtube.com/", "https://www.youtube.com/watch?v=short", "https://evil.example/watch?v=dQw4w9WgXcQ", "https://open.spotify.com/album/x", "", "https://x"] {
            assert_eq!(place(no), None, "{no}");
        }
    }
    #[test]
    fn lists_have_addresses_too() {
        let (y, s) = ("PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI", "37i9dQZF1DXcBWIGoYBM5M");
        for host in ["www.youtube.com", "music.youtube.com"] {
            assert_eq!(list(&format!("https://{host}/playlist?list={y}&si=x")), Some((YOUTUBE, "playlist", y.into())));
        }
        assert_eq!(list(&format!("https://open.spotify.com/playlist/{s}?si=1")), Some((SPOTIFY, "playlist", s.into())));
        assert_eq!(list(&format!("https://open.spotify.com/intl-de/album/{s}")), Some((SPOTIFY, "album", s.into())));
        // A song out of a list is that song.
        for no in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLFgquLnL59alCl_2TQvOiD5",
            "https://www.youtube.com/playlist",
            "https://open.spotify.com/album/x",
            "https://open.spotify.com/playlist",
            "https://evil.example/playlist?list=PLFgquLnL59alC",
        ] {
            assert_eq!(list(no), None, "{no}");
        }
    }
    #[test]
    fn titles_lose_what_the_site_adds() {
        assert_eq!(title("(12) Adele - Hello (Official Video) - YouTube"), "Adele - Hello (Official Video)");
        assert_eq!(title("(Live) Song - YouTube"), "(Live) Song");
        assert_eq!(title("Hello | YouTube Music"), "Hello");
        assert_eq!(title("Señorita - song and lyrics by Shawn Mendes, Camila Cabello | Spotify"), "Shawn Mendes, Camila Cabello - Señorita");
        for none in ["YouTube", "(3) YouTube", "- YouTube", "https://www.youtube.com/watch?v=dQw4w9WgXcQ", ""] {
            assert_eq!(title(none), "", "{none}");
        }
    }
}
