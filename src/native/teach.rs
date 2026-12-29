//! The page where Rusty gets to know a voice: each word is said three times, in any language.
use super::{
    call::Lesson,
    cards::{Do, TOP},
    *,
};
use crate::call::{TIMES, WORDS};

/// What it is called, and how it could be said in Arabic.
const NAMES: [(&str, &str); WORDS.len()] = [
    ("Rusty", "رستي"),
    ("Next", "التالي"),
    ("Go back", "السابق"),
    ("Pause", "توقف"),
    ("Play", "تشغيل"),
    ("Louder", "ارفع الصوت"),
    ("Quieter", "اخفض الصوت"),
    ("Mute", "كتم الصوت"),
    ("Shuffle", "عشوائي"),
    ("Repeat this song", "كرر الأغنية"),
    ("Start again", "من البداية"),
    ("I love this song", "أحب هذه الأغنية"),
    ("What song is this", "شو هالأغنية"),
];
const NOTE: &str =
    "Say each word three times, just as you will say it later: in English, in Arabic, or with a word of your own. Begin with “Rusty”, and teach only what you like; everything else works as before. No sound is kept, only a pattern of it, and only on this PC.";
const HEAD: f32 = 96.0;
const ROW: f32 = 46.0;

impl Player {
    fn teach_note(&self, wide: f32) -> f32 {
        self.gfx.shared.measure(NOTE, 12.0, 400, Some(wide - 56.0)).1
    }
    pub(super) fn teach_high(&self, wide: f32) -> f32 {
        let forget = if self.calls.knows() > 0 { ROW + 14.0 } else { 0.0 };
        TOP + 12.0 + HEAD + 14.0 + NAMES.len() as f32 * ROW + 8.0 + self.teach_note(wide) + 14.0 + forget + 8.0
    }
    pub(super) fn draw_teach(&self, g: &mut Painter, a: Rect, scroll: f32, spots: &mut Vec<(Rect, Spot)>) {
        let (p, (cell, press, split)) = (self.palette, self.cell_colors());
        let calls = &self.calls;
        g.clip(rect(1.0, TOP, a.w - 2.0, a.h - TOP - 1.0));
        // What is asked for just now, large enough to be read from the sofa.
        let r = rect(14.0, TOP + 12.0 + scroll, a.w - 28.0, HEAD);
        g.fill(r, 14.0, cell);
        let hears = self.glide(Go::Hears, calls.hears as u8 as f32, 0.0, 70.0);
        let tile = rect(r.x + 14.0, r.cy() - 24.0, 48.0, 48.0);
        g.circle(tile.cx(), tile.cy(), 24.0 + 7.0 * hears, rgb(0xff375f).alpha(0.22 * hears));
        g.fill_gradient(tile, 24.0, &[(0.0, rgb(0xff7a99)), (1.0, rgb(0xff375f))], false);
        g.icon("mic", tile.center(24.0, 24.0), Color::WHITE, false);
        let line = rect(tile.right() + 14.0, r.y, r.right() - tile.right() - 28.0, r.h);
        let (big, small) = match &calls.lesson {
            _ if calls.muted => ("Microphone is muted".into(), "Use the button of your headset, or Windows".into()),
            Some(l) => (format!("Say “{}”", NAMES[l.word].0), l.hint.clone()),
            None if !calls.listens() => ("One moment…".into(), self.calls_state()),
            None if calls.knows() == NAMES.len() => ("I know your voice".into(), "Touch a word to say it again".into()),
            None => ("Teach me your voice".into(), "Three times each, at your own pace".into()),
        };
        let asks = calls.lesson.is_some();
        g.text(&big, rect(line.x, r.y + 14.0, line.w, 26.0), style(18.0, 600, p.text));
        g.text(&small, rect(line.x, r.y + 38.0, line.w, 18.0), style(12.5, 400, p.dim));
        let low = r.y + 60.0;
        if let Some(l) = &calls.lesson {
            for i in 0..TIMES {
                let (x, on) = (line.x + 8.0 + i as f32 * 24.0, self.glide(Go::Dot(i), (i < l.shown) as u8 as f32, 0.0, 70.0));
                g.circle(x, low + 12.0, 7.0, p.text.alpha(0.12).mix(rgb(0x30d158), on));
                if on > 0.0 {
                    g.icon("tick", rect(x - 5.0, low + 7.0, 10.0, 10.0), Color::WHITE.alpha(on), false);
                }
            }
        }
        // Begins with the first word that is not known, and stops again.
        if calls.listens() && (asks || calls.knows() < NAMES.len()) {
            let spot = Spot::Do(Do::Teach(None));
            let label = if asks {
                "Stop"
            } else if calls.knows() > 0 {
                "Go on"
            } else {
                "Start"
            };
            let wide = g.measure(label, 13.0, 600) + 30.0;
            let b = rect(if asks { r.right() - wide - 14.0 } else { line.x }, low, wide, 26.0);
            let size = self.size_of(spot);
            let (back, ink) = if asks { (press.mix(p.text, 0.08 * self.warm(spot)), p.text) } else { (p.accent.mix(p.text, 0.12 * self.warm(spot)), p.on_accent) };
            g.fill(b.center(b.w * size, b.h * size), 13.0, back);
            g.text(label, b, style(13.0, 600, ink).middle());
            spots.push((b, spot));
        }
        // All words.
        let mut y = r.bottom() + 14.0;
        let all = rect(r.x, y, r.w, NAMES.len() as f32 * ROW);
        g.fill(all, 14.0, cell);
        for (i, (name, arabic)) in NAMES.into_iter().enumerate() {
            let (row, spot) = (rect(r.x, y, r.w, ROW), Spot::Do(Do::Teach(Some(i))));
            let on = self.glide(Go::On(spot), (calls.lesson.as_ref().is_some_and(|l| l.word == i)) as u8 as f32, 0.0, 70.0);
            let warm = self.warm(spot).max(on);
            if warm > 0.0 {
                g.fill(rect(row.x + 4.0, row.y + 3.0, row.w - 8.0, row.h - 6.0), 10.0, press.mix(p.accent.alpha(0.22), on).alpha(warm * press.mix(p.accent.alpha(0.22), on).a));
            }
            if i > 0 {
                g.fill(rect(row.x + 16.0, row.y - 0.5, row.w - 16.0, 1.0), 0.0, split);
            }
            g.text(name, rect(row.x + 16.0, row.y, row.w / 2.0, row.h), style(14.5, 400, p.text));
            let known = self.glide(Go::Known(i), calls.known.get(i).copied().unwrap_or(false) as u8 as f32, 0.0, 80.0);
            let end = row.right() - 16.0;
            g.text(arabic, rect(row.x + row.w / 2.0, row.y, end - 28.0 - row.x - row.w / 2.0, row.h), style(13.0, 400, p.dim));
            let c = (end - 8.0, row.cy());
            g.stroke(rect(c.0 - 8.0, c.1 - 8.0, 16.0, 16.0), 8.0, 1.5, p.dim.alpha(p.dim.a * 0.45 * (1.0 - known)));
            g.circle(c.0, c.1, 8.5 * known, rgb(0x30d158));
            if known > 0.0 {
                g.icon("tick", rect(c.0 - 5.5, c.1 - 5.5, 11.0, 11.0), Color::WHITE.alpha(known), false);
            }
            spots.push((row, spot));
            y += ROW;
        }
        y += 8.0;
        let high = self.teach_note(a.w);
        g.text(NOTE, rect(28.0, y, a.w - 56.0, high), TextStyle { wrap: true, ..style(12.0, 400, p.dim) });
        y += high + 14.0;
        if calls.knows() > 0 {
            let (row, spot) = (rect(r.x, y, r.w, ROW), Spot::Do(Do::Unlearn));
            g.fill(row, 14.0, cell.mix(press, self.warm(spot)));
            g.text("Forget my voice", row, style(14.5, 400, self.bad()).middle());
            spots.push((row, spot));
        }
        g.unclip();
        self.draw_top(g, a, "Your voice", spots);
    }
    /// One word, or the next one that is not known; while one is said, that is the end of it.
    pub(super) fn teach(&mut self, word: Option<usize>) {
        if !self.calls.listens() {
            return;
        }
        let same = self.calls.lesson.as_ref().is_some_and(|l| word.is_none_or(|w| w == l.word));
        let next = word.or_else(|| self.calls.known.iter().position(|k| !k)).filter(|_| !same);
        self.lesson(next);
    }
    pub(super) fn lesson(&mut self, word: Option<usize>) {
        if word.is_none() && self.calls.lesson.is_none() {
            return;
        }
        self.calls.ask(crate::call::Ask::Teach(word));
        self.forget(|k| matches!(k, Go::Dot(_)));
        self.calls.hears = false;
        self.calls.lesson = word.map(|word| Lesson { word, shown: 0, hint: "Now, as you always say it".into() });
        // Quiet enough that the song is not learned with it.
        self.sound.low(word.is_some());
        (self.dirty, self.fresh) = (true, true);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::Say;
    #[test]
    fn the_names_are_those_of_the_words() {
        let at = |s: Say| NAMES[WORDS.iter().position(|w| *w == Some(s)).unwrap()].0;
        assert_eq!((NAMES[0].0, WORDS[0]), ("Rusty", None));
        assert_eq!([at(Say::Next), at(Say::Back), at(Say::Mute), at(Say::What)], ["Next", "Go back", "Mute", "What song is this"]);
    }
}
