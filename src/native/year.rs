//! A look back at a year of music, as a picture to keep.
use super::cards::Card;
use super::chorus::{soften, PICTURE};
use super::*;
use crate::diary::{Diary, Year};

/// What is shown of a year, and the songs that are still here.
pub(super) struct Look {
    year: u16,
    all: Year,
    songs: Vec<Option<PathBuf>>,
    soft: Option<Rc<Bitmap>>,
}
const SONGS: usize = 5;

/// 1234 is easier to read as 1,234.
fn count(n: usize) -> String {
    let s = n.to_string();
    let mut all = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            all.push(',');
        }
        all.push(c);
    }
    all
}
/// The largest number that says how long it was.
fn long(seconds: u64) -> (String, &'static str) {
    let one = |n: u64, a, b| (count(n as usize), if n == 1 { a } else { b });
    match seconds {
        0..7200 => one(seconds.div_ceil(60), "minute of music", "minutes of music"),
        _ => one(seconds / 3600, "hour of music", "hours of music"),
    }
}

impl Player {
    /// Those something was heard in, the last one first.
    fn years(&self) -> Vec<u16> {
        let name = |f: fs::DirEntry| f.file_name().to_str()?.strip_prefix("diary-")?.strip_suffix(".json")?.parse().ok();
        let mut all: Vec<u16> = fs::read_dir(&self.dir).into_iter().flatten().flatten().filter_map(name).collect();
        all.sort_unstable_by(|a, b| b.cmp(a));
        all
    }
    pub(super) fn open_year(&mut self) {
        self.note_time();
        let today = crate::diary::today();
        let all = self.years();
        // In January people look back at the year that ended.
        let past = today[5..7] == *"01" && all.len() > 1;
        match all.get(past as usize) {
            Some(y) => {
                self.look_at_year(*y);
                self.open(What::Year);
            }
            None => self.say("Nothing was heard yet"),
        }
    }
    pub(super) fn other_year(&mut self, later: bool) {
        let (all, now) = (self.years(), self.look.as_ref().map_or(0, |l| l.year));
        let to = if later { all.iter().rev().find(|y| **y > now) } else { all.iter().find(|y| **y < now) };
        if let Some(y) = to.copied() {
            self.look_at_year(y);
        }
    }
    fn look_at_year(&mut self, year: u16) {
        let all = Diary::load(&self.dir.join(format!("diary-{year}.json"))).year(SONGS);
        let songs = all.songs.iter().map(|s| self.files.iter().find(|t| t.name() == s.0).map(|t| t.path.clone())).collect();
        self.look = Some(Look { year, all, songs, soft: None });
    }
    /// The covers of its songs. The first is also behind all of it.
    pub(super) fn year_covers(&mut self) -> Vec<Option<Rc<Bitmap>>> {
        let songs = self.look.as_ref().map_or(vec![], |l| l.songs.clone());
        let covers = songs.iter().map(|p| self.picture(p.as_ref()?, 160)).collect();
        if self.look.as_ref().is_some_and(|l| l.soft.is_none()) {
            let first = songs.into_iter().flatten().next().and_then(|p| self.picture(&p, 160));
            if let (Some(b), Some(l)) = (first, &mut self.look) {
                l.soft = Some(soften(&b));
            }
        }
        covers
    }
    pub(super) fn year_high(&self) -> f32 {
        54.0 + (self.size().1 - 32.0 - 54.0 - 64.0).clamp(150.0, 600.0) + 64.0
    }
    pub(super) fn draw_year(&self, g: &mut Painter, a: Rect, covers: &[Option<Rc<Bitmap>>], spots: &mut Vec<(Rect, Spot)>) {
        let Some(look) = &self.look else { return };
        self.headline(g, a, "Your year in music", spots);
        let all = self.years();
        let mut x = a.w - 56.0;
        for (later, sign) in [(true, "tile-go"), (false, "tile-back")] {
            if all.iter().any(|y| if later { *y > look.year } else { *y < look.year }) {
                x -= 36.0;
                let (r, act) = (rect(x, 14.0, 32.0, 32.0), Spot::Do(Do::Year(later)));
                g.fill(r, 8.0, self.palette.track.alpha(self.palette.track.a * self.warm(act)));
                g.icon(sign, r.center(16.0, 16.0), self.palette.text, false);
                spots.push((r, act));
            }
        }
        let high = a.h - 54.0 - 64.0;
        self.draw_look(g, rect((a.w - high * 0.8) / 2.0, 54.0, high * 0.8, high), 14.0, look, covers);
        let each = (a.w - 42.0) / 2.0;
        self.button(g, rect(16.0, a.h - 52.0, each, 36.0), "Save…", false, Do::KeepQuote, spots);
        self.button(g, rect(26.0 + each, a.h - 52.0, each, 36.0), "Copy picture", true, Do::CopyQuote, spots);
    }
    /// The picture itself, as large as `a`.
    fn draw_look(&self, g: &mut Painter, a: Rect, radius: f32, look: &Look, covers: &[Option<Rc<Bitmap>>]) {
        let k = a.w / 1080.0;
        let (all, faint) = (&look.all, Color::WHITE.alpha(0.7));
        g.fill(a, radius, rgb(0x15110f));
        match &look.soft {
            Some(b) => g.image(b, a, radius, 0.95),
            None => g.fill(a, radius, self.palette.accent.mix(Color::BLACK, 0.35)),
        }
        g.fill(a, radius, Color::BLACK.alpha(0.34));
        g.fill_gradient(a, radius, &[(0.0, Color::BLACK.alpha(0.05)), (0.5, Color::BLACK.alpha(0.1)), (1.0, Color::BLACK.alpha(0.4))], false);
        let (x, wide) = (a.x + 84.0 * k, a.w - 168.0 * k);
        let at = |y: f32, high: f32| rect(x, a.y + y * k, wide, high * k);
        g.text(&format!("My {} in music", look.year), at(72.0, 50.0), style(38.0 * k, 600, faint));
        let (n, what) = long(all.seconds);
        g.text(&n, at(122.0, 190.0), style(176.0 * k, 700, Color::WHITE));
        g.text(what, at(308.0, 52.0), style(42.0 * k, 600, Color::WHITE));
        // Three numbers beside each other.
        let some = |n: usize, one: &'static str, many: &'static str| (count(n), if n == 1 { one } else { many });
        for (i, (n, what)) in [some(all.heard, "song", "songs"), some(all.sang, "artist", "artists"), some(all.days, "day with music", "days with music")].into_iter().enumerate() {
            let b = rect(x + i as f32 * (wide + 16.0 * k) / 3.0, a.y + 400.0 * k, (wide - 32.0 * k) / 3.0, 122.0 * k);
            g.fill(b, 24.0 * k, Color::WHITE.alpha(0.12));
            g.text(&n, rect(b.x + 24.0 * k, b.y + 14.0 * k, b.w - 40.0 * k, 56.0 * k), style(46.0 * k, 700, Color::WHITE));
            g.text(what, rect(b.x + 24.0 * k, b.y + 70.0 * k, b.w - 40.0 * k, 36.0 * k), style(26.0 * k, 400, faint));
        }
        g.text("Songs", at(562.0, 40.0), style(30.0 * k, 600, faint));
        for (i, (name, _)) in all.songs.iter().enumerate() {
            let y = a.y + (614.0 + i as f32 * 92.0) * k;
            let pic = rect(x, y, 76.0 * k, 76.0 * k);
            match covers.get(i).and_then(|c| c.as_ref()) {
                Some(b) => g.image(b, pic, 14.0 * k, 1.0),
                None => {
                    g.fill(pic, 14.0 * k, Color::WHITE.alpha(0.14));
                    g.icon("music", pic.center(34.0 * k, 34.0 * k), faint, false);
                }
            }
            let (artist, title) = name.split_once(" - ").unwrap_or(("", name));
            // Arabic also begins beside its cover.
            let room = a.right() - pic.right() - 110.0 * k;
            let line = |s: &str, y: f32, high: f32, t: TextStyle| {
                let wide = if crate::draw::leftwards(s) { (g.measure(s, t.size, t.weight) + 4.0 * k).min(room) } else { room };
                g.text(s, rect(pic.right() + 26.0 * k, y, wide, high * k), t);
            };
            line(title, y + if artist.is_empty() { 16.0 * k } else { -2.0 * k }, 46.0, style(34.0 * k, 600, Color::WHITE));
            line(artist, y + 40.0 * k, 40.0, style(26.0 * k, 400, faint));
        }
        if !all.artists.is_empty() {
            g.text("Artists", at(1086.0, 40.0), style(30.0 * k, 600, faint));
            g.text(&all.artists.iter().take(3).map(|s| &s.0[..]).collect::<Vec<_>>().join("  ·  "), at(1126.0, 50.0), style(34.0 * k, 600, Color::WHITE));
        }
        let foot = rect(x, a.bottom() - 116.0 * k, 44.0 * k, 44.0 * k);
        if let Some(b) = &self.logo() {
            g.image(b, foot, 0.0, 1.0);
        }
        g.text("Rusty Music", rect(foot.right() + 14.0 * k, foot.y, wide / 2.0, foot.h), style(27.0 * k, 600, faint));
    }
    /// The picture of a year if that is what is open, with a name for it.
    pub(super) fn year_picture(&mut self) -> Option<(Vec<u8>, String)> {
        if !matches!(self.cards.last(), Some(Card { what: What::Year, .. })) {
            return None;
        }
        let covers = self.year_covers();
        let (look, (w, h)) = (self.look.as_ref()?, PICTURE);
        let made = self.gfx.picture(w, h, |g| self.draw_look(g, rect(0.0, 0.0, w as f32, h as f32), 0.0, look, &covers));
        Some((made.map_err(|e| eprintln!("No picture of the year {e}")).ok()?, format!("My {} in music", look.year)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_are_easy_to_read() {
        assert_eq!((count(7), count(1234), count(1234567)), ("7".into(), "1,234".into(), "1,234,567".into()));
        assert_eq!(long(60), ("1".into(), "minute of music"));
        assert_eq!(long(3 * 3600 + 5), ("3".into(), "hours of music"));
    }
}
