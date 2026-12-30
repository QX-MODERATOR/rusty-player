//! Commands in many wordings, in Arabic and English. The larger model says how well every letter fits at every moment;
//! here each wording is laid over that as well as it goes, and the one that fits best is what was said.
use super::{
    spell::{ARABIC, LATIN, LETTERS, SPACE},
    Say,
};

#[rustfmt::skip]
const WAYS: [(Say, &[&str]); 22] = [
    (Say::Next, &["التالي", "الأغنية التالية", "الأغنية اللي بعدها", "اللي بعدها", "بعدها", "غير الأغنية", "next", "next song"]),
    (Say::Back, &["السابق", "الأغنية السابقة", "اللي قبلها", "الأغنية اللي قبلها", "ارجع", "رجع", "back", "go back", "previous song"]),
    (Say::Pause, &["توقف", "وقف", "إيقاف", "وقف الأغنية", "وقف الموسيقى", "pause", "stop", "stop the music", "stop the song"]),
    (Say::Play, &["تشغيل", "شغل", "شغل الأغنية", "شغل الموسيقى", "play", "بلاي", "bilay"]),
    (Say::On, &["كمل", "كمل الأغنية", "continue", "resume"]),
    (Say::Louder, &["ارفع الصوت", "علي الصوت", "زيد الصوت", "louder", "turn it up", "volume up"]),
    (Say::Quieter, &["اخفض الصوت", "وطي الصوت", "نزل الصوت", "خفف الصوت", "quieter", "turn it down", "volume down"]),
    (Say::Mute, &["كتم الصوت", "اكتم الصوت", "mute"]),
    (Say::Shuffle, &["عشوائي", "تشغيل عشوائي", "shuffle"]),
    (Say::Repeat, &["كرر الأغنية", "كرر هالأغنية"]),
    (Say::Again, &["من البداية", "من الأول", "عيد الأغنية", "start again"]),
    (Say::Love, &["أحب هذه الأغنية", "بحب هالأغنية", "بحب هاي الأغنية", "i love this song"]),
    (Say::What, &["شو هالأغنية", "شو اسم الأغنية", "ما هذه الأغنية", "ما اسم الأغنية", "what song is this"]),
    (Say::Words(true), &["كلمات الأغنية", "حط كلمات الأغنية", "اعرض كلمات الأغنية", "اعرض الكلمات", "حط الكلمات", "show the lyrics", "show lyrics", "lyrics"]),
    (Say::Words(false), &["شيل الكلمات", "اخفي الكلمات", "hide the lyrics", "hide lyrics"]),
    (Say::Like, &["شغل أغاني متل هاي", "أغاني متل هاي", "أغاني مثل هذه", "more like this", "play more like this"]),
    (Say::Sleep(0), &["وقف بعد هالأغنية", "توقف بعد هذه الأغنية", "stop after this song", "sleep after this song"]),
    (Say::Level(30), &["الصوت ثلاثين"]),
    (Say::Level(50), &["الصوت خمسين"]),
    (Say::Level(70), &["الصوت سبعين"]),
    (Say::Level(100), &["الصوت مية"]),
    (Say::Never, &["ولا شي", "never mind"]),
];
#[rustfmt::skip]
const TIMES: [(u8, &[&str], &[&str]); 9] = [
    (5, &["خمس دقائق", "خمس دقايق"], &["five minutes"]),
    (10, &["عشر دقائق", "عشر دقايق"], &["ten minutes"]),
    (15, &["خمسة عشر دقيقة", "خمسطعش دقيقة", "ربع ساعة"], &["fifteen minutes"]),
    (20, &["عشرين دقيقة"], &["twenty minutes"]),
    (30, &["ثلاثين دقيقة", "نصف ساعة", "نص ساعة"], &["thirty minutes", "half an hour"]),
    (45, &["خمس وأربعين دقيقة"], &["forty five minutes"]),
    (60, &["ساعة"], &["one hour", "an hour", "sixty minutes"]),
    (90, &["ساعة ونص"], &["ninety minutes"]),
    (120, &["ساعتين"], &["two hours"]),
];
/// So many letters may come before it, as the name is said first; each one more costs something.
const FREE: usize = 12;
/// A longer wording that fits as well explains more of what was said.
const LONGER: f32 = 0.25;
/// So badly a letter may fit, on the whole.
const FITS: f32 = 1.2;
/// And if it is only asked whether it may have been this one: when the model is sure what it heard, and when not.
const AGREES: [f32; 2] = [3.0, 5.2];
/// How unlikely its own letters are then.
const UNSURE: f32 = 0.3;
/// A letter that runs into the next word, with no space between them.
const JOINED: f32 = 0.3;

struct Way {
    say: Say,
    /// The places of its letters. Some are written in more than one way.
    letters: Vec<Vec<usize>>,
    /// How many there are without the spaces, and with them.
    many: f32,
    long: f32,
}
pub struct Phrases {
    ways: Vec<Way>,
    /// Every letter that can be in one.
    known: Vec<usize>,
}
fn place(c: char) -> Vec<usize> {
    let same = ["اأإآ", "هة", "يى"].into_iter().find(|s| s.contains(c)).map_or(c.to_string(), str::to_owned);
    let find = |c: char| LATIN.iter().chain(&ARABIC).find(|l| l.0 == c).map(|l| l.1);
    if c == ' ' {
        vec![SPACE]
    } else {
        same.chars().filter_map(find).collect()
    }
}
impl Phrases {
    pub fn new() -> Phrases {
        let mut all: Vec<(Say, String)> = WAYS.iter().flat_map(|(s, w)| w.iter().map(|w| (*s, w.to_string()))).collect();
        for (n, arabic, english) in TIMES {
            all.extend(arabic.iter().flat_map(|t| ["وقف", "توقف"].map(|w| (Say::Sleep(n), format!("{w} بعد {t}")))));
            all.extend(english.iter().flat_map(|t| ["stop", "sleep"].map(|w| (Say::Sleep(n), format!("{w} in {t}")))));
        }
        let way = |(say, w): (Say, String)| Way { say, long: w.chars().count() as f32, many: w.chars().filter(|c| *c != ' ').count() as f32, letters: w.chars().map(place).collect() };
        Phrases { ways: all.into_iter().map(way).collect(), known: LATIN.iter().chain(&ARABIC).map(|l| l.1).collect() }
    }
    /// The command that was said, if it was one. `rows` say how well each letter fits, and `guess` is what somebody
    /// else has understood.
    pub fn find(&self, rows: &[f32], guess: Option<Say>) -> Option<Say> {
        let rows = rows.as_chunks::<LETTERS>().0;
        let tops: Vec<f32> = rows.iter().map(|r| r.iter().copied().fold(f32::MIN, f32::max)).collect();
        // What it costs to begin at each moment.
        let (mut starts, mut n, mut last) = (vec![], 0_usize, 0);
        let (mut doubt, mut many) = (0.0, 0.0);
        for (r, top) in rows.iter().zip(&tops) {
            starts.push(n.saturating_sub(FREE) as f32);
            let best = [0, SPACE].iter().chain(&self.known).copied().max_by(|a, b| r[*a].total_cmp(&r[*b])).unwrap_or(0);
            n += usize::from(best != last && best != 0 && best != SPACE);
            last = best;
            if best != 0 {
                doubt += r.iter().map(|v| (v - top).exp()).sum::<f32>().ln();
                many += 1.0;
            }
        }
        let agrees = AGREES[usize::from(doubt > UNSURE * many)];
        let all: Vec<(&Way, f32)> = self.ways.iter().map(|w| (w, lay(w, rows, &tops, &starts))).collect();
        let (way, cost) = all.iter().min_by(|a, b| (a.1 - a.0.long * LONGER).total_cmp(&(b.1 - b.0.long * LONGER)))?;
        if cost / way.many < FITS {
            return Some(way.say);
        }
        guess.filter(|g| all.iter().any(|(w, cost)| w.say == *g && cost / w.many < agrees))
    }
}
/// What it costs to say this until the end, beginning anywhere.
fn lay(way: &Way, rows: &[[f32; LETTERS]], tops: &[f32], starts: &[f32]) -> f32 {
    let n = way.letters.len();
    // The least until now with the last frame on this letter, or in the silence after it.
    let (mut on, mut after) = (vec![f32::INFINITY; n], vec![f32::INFINITY; n]);
    for ((row, top), start) in rows.iter().zip(tops).zip(starts) {
        let mut come = Vec::with_capacity(n);
        for i in 0..n {
            let from = |j: usize| if way.letters[j] == way.letters[i] { after[j] } else { after[j].min(on[j]) };
            come.push(match i {
                0 => *start,
                1 => from(0),
                _ if way.letters[i - 1] == [SPACE] => from(i - 1).min(from(i - 2) + JOINED),
                _ => from(i - 1),
            });
        }
        let blank = top - row[0];
        for (((on, after), come), letters) in on.iter_mut().zip(&mut after).zip(come).zip(&way.letters) {
            *after = after.min(*on) + blank;
            let fits = letters.iter().map(|l| row[*l]).fold(f32::MIN, f32::max);
            *on = on.min(come) + top - fits;
        }
    }
    on[n - 1].min(after[n - 1])
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Rows in which this is spelled out clearly.
    fn spelled(what: &str) -> Vec<f32> {
        let mut rows = vec![];
        for c in what.chars() {
            for l in [place(c)[0], 0] {
                let from = rows.len();
                rows.resize(from + LETTERS, 0.0);
                rows[from + l] = 9.0;
            }
        }
        rows
    }
    #[test]
    fn every_letter_is_known() {
        assert!(Phrases::new().ways.iter().all(|w| w.letters.iter().all(|l| !l.is_empty())));
    }
    #[test]
    fn the_best_wording_counts() {
        let all = Phrases::new();
        let said = |w: &str| all.find(&spelled(w), None);
        assert_eq!(said("هاي رستي توقف"), Some(Say::Pause));
        assert_eq!(said("رستي وقف بعد عشرين دقيقة"), Some(Say::Sleep(20)));
        assert_eq!(said("rusty sleep in forty five minutes"), Some(Say::Sleep(45)));
        assert_eq!(said("rusty stop after this song"), Some(Say::Sleep(0)));
        assert_eq!(said("رستي حط كلمات الأغنية"), Some(Say::Words(true)));
        assert_eq!(said("رستي الاغنيه التاليه"), Some(Say::Next));
        // It has to be the end of what was said, and near the beginning.
        assert_eq!(said("توقف عن الكلام من فضلك"), None);
        assert_eq!(said("he told me yesterday that we could go back"), None);
        assert_eq!(said("السلام عليكم كيف حالك"), None);
        // A guess needs less, but not nothing.
        assert_eq!(all.find(&spelled("رستي توف"), Some(Say::Pause)), Some(Say::Pause));
        assert_eq!(all.find(&spelled("رستي كيف حالك"), Some(Say::Back)), None);
        assert_eq!(all.find(&[], None), None);
    }
}
