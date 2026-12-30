//! How much a name that was heard is like one that is written, in Arabic or Latin letters.
use crate::online::words;

/// The letters without what people write in different ways.
fn plain(s: &str) -> Vec<char> {
    let one = |c| match c {
        'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
        'ة' => 'ه',
        'ى' => 'ي',
        c => c,
    };
    words(s).concat().chars().map(one).collect()
}
/// Only how it sounds, without vowels, so that فيروز and Fairouz are the same.
fn sound(s: &str) -> Vec<char> {
    let mut all = vec![];
    for w in words(s) {
        let w: Vec<char> = w.strip_prefix("ال").filter(|r| r.chars().count() > 3).unwrap_or(&w).chars().collect();
        if ["the", "al", "el", "by"].iter().any(|s| s.chars().eq(w.iter().copied())) {
            continue;
        }
        let mut skip = false;
        for (i, c) in w.iter().enumerate() {
            if std::mem::take(&mut skip) {
                continue;
            }
            let next = w.get(i + 1).copied().unwrap_or(' ');
            // "sh", "kh", "gh", "th", "dh", "ph" are one sound.
            skip = next == 'h' && "skgtdp".contains(*c);
            let out = match c {
                'p' if skip => 'f',
                'ب' | 'b' | 'p' => 'b',
                'ت' | 'ث' | 'ط' | 't' => 't',
                'ج' | 'غ' | 'g' | 'j' => 'g',
                'c' if "eiy".contains(next) => 's',
                'خ' | 'ق' | 'ك' | 'k' | 'q' | 'c' | 'x' => 'k',
                'د' | 'ذ' | 'ض' | 'd' => 'd',
                'ر' | 'r' => 'r',
                'ز' | 'ظ' | 'z' => 'z',
                'س' | 'ش' | 'ص' | 's' => 's',
                'ف' | 'f' | 'v' => 'f',
                'ل' | 'l' => 'l',
                'م' | 'm' => 'm',
                'ن' | 'n' => 'n',
                'ح' | 'ه' | 'h' if i > 0 && i + 1 < w.len() => 'h',
                'ح' | 'h' if i == 0 => 'h',
                // Letters that are not known here stay as they are.
                c if c.is_alphanumeric() && !"aeiouwyءأإآاوؤئىيةعه".contains(*c) => *c,
                _ => continue,
            };
            if all.last() != Some(&out) {
                all.push(out);
            }
        }
    }
    all
}
/// 1 for the same, 0 for nothing in common.
fn near(a: &[char], b: &[char]) -> f32 {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut was = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let now = (was + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            was = std::mem::replace(&mut row[j + 1], now);
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()).max(1) as f32
}
/// How much this was meant. From 0.75 on it is likely.
pub fn alike(said: &str, name: &str) -> f32 {
    let written = near(&plain(said), &plain(name));
    let (a, b) = (sound(said), sound(name));
    // Two sounds are in many names, and only count if all is the same.
    let heard = match a.len().min(b.len()) {
        0 | 1 => 0.0,
        2 | 3 => f32::from(a == b) * 0.8,
        _ => near(&a, &b) * 0.95,
    };
    written.max(heard)
}
/// How well one word that is written fits to one of a name: written the same, begun, somewhere in it, with a mistake,
/// or only sounding like it.
fn hits(a: &(Vec<char>, Vec<char>), b: &(Vec<char>, Vec<char>)) -> f32 {
    let (x, y) = (&a.0, &b.0);
    if x == y {
        return 1.0;
    }
    if y.starts_with(x) {
        return 0.9;
    }
    if y.windows(x.len()).any(|w| w == x) {
        return if x.len() > 2 { 0.7 } else { 0.45 };
    }
    let mut most = 0.0;
    if x.len() > 3 {
        // The word may not be whole yet.
        let begun = &y[..y.len().min(x.len())];
        let slip = near(x, y).max(near(x, begun) - 0.06);
        // Two letters that changed places are one mistake, and not two.
        let mixed = || {
            let sorted = |s: &[char]| {
                let mut s = s.to_vec();
                s.sort_unstable();
                s
            };
            x.len() == y.len() && x[0] == y[0] && sorted(x) == sorted(y)
        };
        if slip >= 0.72 {
            most = slip * 0.65;
        } else if mixed() {
            most = 0.55;
        }
    }
    // Hello and Halo sound alike to it, so few sounds only count from one script to the other.
    let other = x[0].is_ascii() != y[0].is_ascii();
    let (x, y) = (&a.1, &b.1);
    let same = match x.len() {
        0 | 1 => false,
        2 => other && x == y,
        _ => y.starts_with(x) || near(x, y) >= 0.75,
    };
    if same {
        most = f32::max(most, 0.55);
    }
    most
}
fn parts(s: &str) -> Vec<(Vec<char>, Vec<char>)> {
    words(s).iter().map(|w| (plain(w), sound(w))).filter(|w| !w.0.is_empty()).collect()
}
/// How well a song fits to what somebody writes, in any order of the words, with mistakes, in Arabic or Latin letters:
/// 0 if a word of it is nowhere, else the more the better.
pub fn rank(written: &str, title: &str, artist: &str) -> f32 {
    Ranker::new(written).rank(title, artist)
}
/// The same for many songs.
pub struct Ranker(Vec<(Vec<char>, Vec<char>)>);
impl Ranker {
    pub fn new(written: &str) -> Ranker {
        Ranker(parts(written))
    }
    pub fn rank(&self, title: &str, artist: &str) -> f32 {
        let (title, artist) = (parts(title), parts(artist));
        if self.0.is_empty() {
            return 0.0;
        }
        let (mut sum, mut in_title) = (0.0, 0);
        for a in &self.0 {
            let best = |all: &[(Vec<char>, Vec<char>)]| all.iter().map(|b| hits(a, b)).fold(0.0, f32::max);
            let (t, w) = (best(&title), best(&artist));
            if t.max(w) == 0.0 {
                return 0.0;
            }
            sum += t.max(w);
            in_title += usize::from(t >= w);
        }
        let n = self.0.len();
        // A title that begins like this, or is nothing else, was meant more likely.
        let begins = title.first().is_some_and(|b| hits(&self.0[0], b) >= 0.9);
        let whole = in_title == n && title.len() == n;
        sum / n as f32 + if begins { 0.1 } else { 0.0 } + if whole { 0.15 } else { 0.0 }
    }
}
/// The best of these songs: each has a title and an artist. An artist who was asked for has many, and any may come.
pub fn best<'a>(said: &str, all: impl Iterator<Item = (&'a str, &'a str)>, pick: impl FnOnce(usize) -> usize) -> Option<usize> {
    let said = said.replace(" by ", " ");
    let rate = |(title, artist): (&str, &str)| {
        let core = title.split(['(', '[']).next().filter(|t| !t.trim().is_empty()).unwrap_or(title);
        let mut most = alike(&said, core);
        if !artist.is_empty() {
            let first = artist.split([',', '&']).next().unwrap_or(artist);
            for n in [first.to_owned(), format!("{core} {first}"), format!("{first} {core}")] {
                most = most.max(alike(&said, &n));
            }
        }
        most
    };
    let rates: Vec<f32> = all.map(rate).collect();
    let top = rates.iter().copied().fold(0.0, f32::max);
    let good: Vec<usize> = (0..rates.len()).filter(|i| rates[*i] > top - 0.001).collect();
    (top >= 0.75).then(|| good[pick(good.len()) % good.len()])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_known_however_they_are_written() {
        for (a, b) in [
            ("فيروز", "Fairouz"),
            ("نانسي عجرم", "Nancy Ajram"),
            ("محمد عبده", "Mohammed Abdo"),
            ("كاضم الساهر", "كاظم الساهر"),
            ("eminum", "Eminem"),
            ("billy gian", "Billie Jean"),
            ("إليسا", "Elissa"),
        ] {
            assert!(alike(a, b) >= 0.75, "{a} {b} {} {:?} {:?}", alike(a, b), sound(a), sound(b));
        }
        for (a, b) in [("فيروز", "Eminem"), ("adele", "Coldplay"), ("believer", "Hello"), ("شيرين", "حسين الجسمي")] {
            assert!(alike(a, b) < 0.6, "{a} {b}");
        }
    }
    #[test]
    fn what_is_written_finds_its_song() {
        let r = |q, t, a| rank(q, t, a);
        for (q, t, a) in [
            ("shape ED", "Shape of You", "Ed Sheeran"),
            ("shpae of you", "Shape of You", "Ed Sheeran"),
            ("sheran", "Perfect", "Ed Sheeran"),
            ("fairouz", "نسم علينا الهوى", "فيروز"),
            ("فيروز", "Nassam Alayna", "Fairuz"),
            ("معاك", "تملي معاك", "عمرو دياب"),
            ("amr diab", "تملي معاك", "عمرو دياب"),
            ("bohem", "Bohemian Rhapsody", "Queen"),
            ("beyonce", "Halo", "Beyoncé"),
            ("الاماكن", "الأماكن", "محمد عبده"),
        ] {
            assert!(r(q, t, a) > 0.3, "{q} {t} {}", r(q, t, a));
        }
        for (q, t, a) in [("shape of water", "Shape of You", "Ed Sheeran"), ("adele", "Yellow", "Coldplay"), ("hello", "Halo", "Beyoncé"), ("شيرين", "البسيط", "حسين الجسمي")] {
            assert_eq!(r(q, t, a), 0.0, "{q} {t}");
        }
        assert!(r("hello", "Hello", "Adele") > r("hello", "Hello Again", "Neil Diamond") && r("hello", "Hello Again", "Neil Diamond") > r("hello", "Say Hello", "Someone"));
        assert!(r("halo", "Halo", "Beyoncé") > r("halo", "Perfect", "Halo Kids"));
    }
    #[test]
    fn the_right_song_is_found() {
        let all = [("Shape of You (Official Video)", "Ed Sheeran"), ("Perfect", "Ed Sheeran"), ("Nassam Alayna", "Fairuz"), ("01 track", "")];
        let find = |s| best(s, all.iter().copied(), |n| n - 1);
        assert_eq!(find("perfect by ed sheeran"), Some(1));
        assert_eq!(find("shape of you"), Some(0));
        assert_eq!(find("ed sheeran"), Some(1));
        assert_eq!(find("فيروز"), Some(2));
        assert_eq!(find("hotel california"), None);
    }
}
