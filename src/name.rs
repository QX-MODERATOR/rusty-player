//! What a song is called, without what a downloader or a video site wrote around it. The file keeps its name.
use crate::online::said;

/// Remarks about the video, the longest first.
const REMARKS: &[&str] = &[
    "exclusive video clip",
    "official lyric video",
    "official lyrics video",
    "official music video",
    "official video clip",
    "official hd video",
    "official video",
    "official audio",
    "official clip",
    "clipe oficial",
    "video oficial",
    "lyric video",
    "lyrics video",
    "music video",
    "video clip",
    "with lyrics",
    "فيديو كليب",
    "official",
    "lyrics",
    "lyric",
    "حصريا",
    "حصرياً",
    "حصري",
    "حصرى",
    "hd",
    "hq",
    "4k",
];
/// Kinds of songs. They stand where the artist would, and are none.
const KINDS: &[&str] = &["مهرجان", "شيلة", "شيله", "اغنية", "أغنية", "اغنيه", "أغنيه", "كليب", "قصيدة", "نشيد", "انشودة", "أنشودة", "سورة", "song", "music", "video"];

/// Title and artist; the artist is empty if the name does not tell.
pub fn clean(stem: &str) -> (String, String) {
    let whole = said(stem).0;
    // What cannot be in the name of a file was written as a line below.
    let mut s = whole.replace(" _ ", " - ").replace("__", " - ");
    if s.trim_end().ends_with('_') {
        s = s.trim_end().trim_end_matches('_').to_owned() + "?";
    }
    let s = s.replace('_', " ");
    let s = s.trim().trim_matches('-').trim();
    // Video sites take the dash out and leave the spaces around it.
    let two = s.split_once(" - ").or_else(|| s.split_once("  ").filter(|(a, t)| !kind(a) && !t.trim().eq_ignore_ascii_case("reverb")));
    let (artist, title) = two.map_or((String::new(), tidy(s)), |(a, t)| (tidy(a), tidy(t)));
    match (title.is_empty(), artist.is_empty()) {
        (false, _) => (title, artist),
        // Only remarks after the artist: then that was the title.
        (true, false) => (artist, String::new()),
        _ => (stem.trim().to_owned(), String::new()),
    }
}
/// Not the name of somebody.
fn kind(s: &str) -> bool {
    let words: Vec<_> = s.split_whitespace().collect();
    words.iter().any(|w| w.chars().all(|c| c.is_ascii_digit())) || words.iter().all(|w| KINDS.contains(w)) || words.len() > 5
}
fn plain(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric() && !('\u{64b}'..='\u{65f}').contains(&c)).to_lowercase()
}
fn remark(words: &[String]) -> Option<usize> {
    REMARKS.iter().find_map(|r| {
        let n = r.split(' ').count();
        (words.len() >= n && r.split(' ').zip(words).all(|(a, b)| a == b)).then_some(n)
    })
}
fn year(w: &str) -> bool {
    w.len() == 4 && w.starts_with("20") && w.bytes().all(|b| b.is_ascii_digit())
}
fn tidy(s: &str) -> String {
    // Brackets with a remark in them go as a whole.
    let mut kept = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(['(', '[']) {
        let shut = if rest[i..].starts_with('(') { ')' } else { ']' };
        let Some(len) = rest[i..].find(shut) else { break };
        let inner: Vec<_> = rest[i + 1..i + len].split_whitespace().map(plain).collect();
        let gone = inner.iter().any(|w| ["audio", "video", "kbps", "mp3", "visualizer", "letra"].contains(&w.as_str())) || (0..inner.len()).any(|k| remark(&inner[k..]).is_some());
        kept.push_str(&rest[..i]);
        kept.push_str(if gone { " " } else { &rest[i..=i + len] });
        rest = &rest[i + len + 1..];
    }
    kept.push_str(rest);
    let words: Vec<_> = kept.split_whitespace().collect();
    let bare: Vec<_> = words.iter().map(|w| plain(w)).collect();
    let (mut out, mut i, mut said) = (Vec::<&str>::new(), 0, kept.len() < s.len());
    while i < words.len() {
        if let Some(n) = remark(&bare[i..]) {
            (i, said) = (i + n, true);
        } else {
            out.push(words[i]);
            i += 1;
        }
    }
    // A year at the end is that of the video if there were remarks.
    while out.len() > 1
        && (["audio", "video"].contains(&plain(out[out.len() - 1]).as_str())
            || said && year(&plain(out[out.len() - 1]))
            || !out[out.len() - 1].contains(['(', ')', '[', ']']) && plain(out[out.len() - 1]).is_empty())
    {
        out.pop();
    }
    out.join(" ").trim_matches([' ', '-', '|', ',', '.', '،', '·', '–']).to_owned()
}

/// A short name for a song or a folder that says nothing about it. Covers, lyrics and counts are kept under
/// it, so it must never change.
pub fn key(title: &str, artist: &str) -> String {
    // FNV-1a.
    let bytes = title.bytes().chain([0]).chain(artist.bytes());
    format!("{:016x}", bytes.fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_never_change() {
        assert_eq!(key("", ""), "af63bd4c8601b7df");
        assert_ne!(key("ab", "c"), key("a", "bc"));
    }
    fn is(stem: &str, title: &str, artist: &str) {
        assert_eq!(clean(stem), (title.to_owned(), artist.to_owned()), "{stem}");
    }
    #[test]
    fn remarks_go_and_the_song_stays() {
        is("Alan Walker  The Drum Official Music Video", "The Drum", "Alan Walker");
        is("y2mate.com - Justin Bieber  Love Yourself Lyrics", "Love Yourself", "Justin Bieber");
        is("Justin Bieber - What Do You Mean_", "What Do You Mean?", "Justin Bieber");
        is("Clean Bandit - Rockabye (feat. Sean Paul & Anne-Marie) [Official Video]", "Rockabye (feat. Sean Paul & Anne-Marie)", "Clean Bandit");
        is("حسين الجسمي -  بالبنط العريض (حصرياً) - 2020_M3sxUE4eIac", "بالبنط العريض", "حسين الجسمي");
        is("مهرجان  دخلنا البحر", "مهرجان دخلنا البحر", "");
        is("One - Two - Three", "Two - Three", "One");
        is("Taylor Swift - 1989 (Remix)", "1989 (Remix)", "Taylor Swift");
        is("Someone - Lyrics", "Someone", "");
        is("Video", "Video", "");
        is("Beat Slowed  Reverb", "Beat Slowed Reverb", "");
        is("A - B ( C D ) (320 kbps)", "B ( C D )", "A");
        is("Prince - Summer 2020", "Summer 2020", "Prince");
        is("( [", "( [", "");
    }
    /// `RUSTY_NAMES` is a file with a name on every line.
    #[test]
    #[ignore = "to look at"]
    fn all_of_them() {
        for n in std::fs::read_to_string(std::env::var("RUSTY_NAMES").unwrap()).unwrap().lines() {
            let (t, a) = clean(n);
            println!("{a} ▸ {t}      « {n}");
        }
    }
}
