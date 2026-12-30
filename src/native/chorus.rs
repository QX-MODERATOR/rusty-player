//! To sing along: the words on the whole screen, over the colours of the cover, and if wanted without who sings.
//! And lines that somebody likes, as a picture for others.
use super::cards::{menu_high, Card, Item};
use super::*;
use crate::song;

/// The picture that is given away.
pub(super) const PICTURE: (u32, u32) = (1080, 1350);
const LINES: usize = 6;

#[derive(Default)]
pub(super) struct Chorus {
    pub(super) on: bool,
    /// Who sings is quiet.
    pub(super) hush: bool,
    /// Then it is looked whether that worked.
    look: Option<Instant>,
    /// The cover without anything that could be read, and whose it is.
    soft: Option<(PathBuf, Rc<Bitmap>)>,
    /// What the ground was painted for.
    pub(super) ground: Option<(u64, u32, u32, bool, bool)>,
}

/// So little of a picture that only its colours are left.
pub(super) fn soften(b: &Bitmap) -> Rc<Bitmap> {
    const N: usize = 40;
    let (w, h) = (b.w as usize, b.h as usize);
    let mut all = vec![[0f32; 3]; N * N];
    for (i, to) in all.iter_mut().enumerate() {
        let (x, y) = (i % N, i / N);
        let (left, right) = (x * w / N, ((x + 1) * w / N).max(x * w / N + 1));
        let (top, end) = (y * h / N, ((y + 1) * h / N).max(y * h / N + 1));
        let mut n = 0.0;
        for row in top..end {
            for col in left..right {
                let p = &b.bgra[(row * w + col) * 4..];
                (0..3).for_each(|c| to[c] += p[c] as f32);
                n += 1.0;
            }
        }
        *to = to.map(|v| v / n);
    }
    for _ in 0..3 {
        for step in [1, N] {
            let old = all.clone();
            for (i, to) in all.iter_mut().enumerate() {
                let at = if step == 1 { i % N } else { i / N };
                let mut sum = [0.0; 3];
                for by in -4i32..=4 {
                    let j = (at as i32 + by).clamp(0, N as i32 - 1) as usize;
                    let p = old[i - at * step + j * step];
                    (0..3).for_each(|c| sum[c] += p[c] / 9.0);
                }
                *to = sum;
            }
        }
    }
    Bitmap::new(N as u32, N as u32, all.iter().flat_map(|p| [p[0] as u8, p[1] as u8, p[2] as u8, 255]).collect())
}

impl Player {
    pub(super) fn karaoke(&self) -> bool {
        self.full && self.chorus.on
    }
    /// Where the lyrics are.
    pub(super) fn words_in(&self, l: &Places) -> Rect {
        if !self.karaoke() {
            return l.scope;
        }
        let (w, h) = self.size();
        let wide = (w * 0.86).min(1500.0);
        rect((w - wide) / 2.0, 92.0, wide, (h - 92.0 - 128.0).max(60.0))
    }
    /// How large they are.
    pub(super) fn words_size(&self) -> f32 {
        if self.karaoke() {
            (self.size().1 * 0.062).clamp(28.0, 84.0)
        } else {
            20.0
        }
    }
    pub(super) fn words_look(&self) -> chant::Letters {
        let middle = self.karaoke();
        chant::Letters { size: self.words_size(), weight: if middle { 700 } else { 600 }, middle }
    }
    /// The colours of a song. They come when its cover does.
    fn soft_of(&mut self, path: &Path) -> Option<Rc<Bitmap>> {
        if let Some((_, b)) = self.chorus.soft.as_ref().filter(|s| s.0 == path) {
            return Some(b.clone());
        }
        let b = soften(&*self.picture(path, 480)?);
        self.chorus.soft = Some((path.to_owned(), b.clone()));
        Some(b)
    }
    pub(super) fn draw_karaoke(&mut self) {
        let Some(path) = self.track().map(|t| t.path.clone()) else { return };
        let (soft, small, (w, h)) = (self.soft_of(&path), self.picture(&path, 96), self.size());
        let none = self.ready && matches!(self.sheet, Sheet::None);
        let new = Some((self.turn, w as u32, h as u32, soft.is_some() && small.is_some(), none));
        if self.chorus.ground == new && self.layers[BACK].lasts() {
            return;
        }
        // Another song comes over the one before.
        let other = self.chorus.ground.is_some_and(|g| g.0 != self.turn || !g.3);
        self.chorus.ground = new;
        self.ground = None;
        if other {
            let _ = self.layers[BACK].melt(700);
        }
        self.put(BACK, rect(0.0, 0.0, w, h), |me, g, _| {
            let all = rect(0.0, 0.0, w, h);
            g.fill(all, 0.0, rgb(0x0d0b0a));
            match &soft {
                Some(b) => g.image(b, all, 0.0, 0.8),
                None => g.glow(all, 0.0, (w * 0.3, 0.0), (w, h * 1.3), &[(0.0, me.palette.accent.alpha(0.35)), (1.0, me.palette.accent.alpha(0.0))]),
            }
            // White has to be read on it, whatever the cover is.
            g.fill(all, 0.0, Color::BLACK.alpha(0.46));
            g.fill_gradient(all, 0.0, &[(0.0, Color::BLACK.alpha(0.25)), (0.3, Color::BLACK.alpha(0.0)), (0.7, Color::BLACK.alpha(0.0)), (1.0, Color::BLACK.alpha(0.4))], false);
            let Some(t) = me.track() else { return };
            let pic = rect(32.0, 28.0, 48.0, 48.0);
            if let Some(b) = &small {
                g.image(b, pic, 10.0, 1.0);
            }
            let line = rect(pic.right() + 14.0, pic.y + 2.0, w * 0.5, 24.0);
            g.text(&t.title, line, style(17.0, 600, Color::WHITE.alpha(0.92)));
            g.text(&t.artist, rect(line.x, line.bottom(), line.w, 20.0), style(13.5, 400, Color::WHITE.alpha(0.6)));
            if none {
                g.text("Nobody has written down the words of this song", rect(0.0, h * 0.42, w, 40.0), style(24.0, 600, Color::WHITE.alpha(0.6)).middle());
            }
        });
    }
    /// The words on the whole screen, a video on it, or the window again.
    pub(super) fn sing_along(&mut self) {
        if !self.full && !self.filmed() {
            if matches!(self.sheet, Sheet::None) {
                self.say(if self.now.is_some() { "This song has no lyrics yet" } else { "Play a song first" });
                return;
            }
            self.singing = true;
        }
        self.fill(!self.full);
    }
    pub(super) fn quiet_voice(&mut self, on: bool) {
        if self.chorus.hush == on {
            return;
        }
        self.chorus.hush = on;
        self.sound.hush(on);
        self.chorus.look = on.then(|| Instant::now() + Duration::from_millis(3500));
        self.again(1 << STRIP);
    }
    /// A recording from one microphone cannot be taken apart, and that is said.
    pub(super) fn heed_voice(&mut self) {
        if self.playing && self.ready && self.chorus.look.is_some_and(|t| t <= Instant::now()) {
            self.chorus.look = None;
            if self.sound.flat() {
                self.say("This recording is mono, so the voice cannot be made quieter");
            }
        }
    }

    // What can be done with a line.
    /// Those that say something, with the place each has among all.
    fn verses_said(&self) -> Vec<(usize, String)> {
        let all: Vec<String> = match &self.sheet {
            Sheet::Timed(all) => all.iter().map(|v| v.words.iter().map(|w| &w.0[..]).collect::<Vec<_>>().join(" ")).collect(),
            Sheet::Plain(all) => all.clone(),
            Sheet::None => vec![],
        };
        all.into_iter().enumerate().filter(|(_, s)| s.chars().any(char::is_alphanumeric)).collect()
    }
    pub(super) fn words_menu(&self, line: Option<usize>) -> Vec<Option<Item>> {
        let mut all = vec![];
        if let Some(i) = line {
            all.push(Some(Item::new("share", "Share as a picture…", Do::Share(i))));
            all.push(Some(Item::new("copy", "Copy this line", Do::CopyLine(Some(i)))));
        }
        all.push(Some(Item::new("copy", "Copy all lyrics", Do::CopyLine(None))));
        if !self.filmed() {
            all.extend([None, Some(Item { act: Spot::Full, ..Item::new("mic", if self.full { "Leave karaoke" } else { "Karaoke" }, Do::Done) })]);
        }
        all
    }
    pub(super) fn words_menu_high(&self, line: Option<usize>) -> f32 {
        12.0 + menu_high(&self.words_menu(line))
    }
    /// Which line was pressed, or the next one that says something.
    pub(super) fn words_at(&self, i: usize) -> Option<usize> {
        self.verses_said().iter().map(|l| l.0).find(|n| *n >= i)
    }
    pub(super) fn copy_line(&mut self, line: Option<usize>) {
        let all: Vec<String> = self.verses_said().into_iter().filter(|l| line.is_none_or(|i| l.0 == i)).map(|l| l.1).collect();
        let done = song::copy_text(self.window.hwnd(), &all.join("\r\n")).is_ok();
        self.say(if !done { "The clipboard is busy" } else { ["Lyrics copied", "Line copied"][line.is_some() as usize] });
    }
    pub(super) fn share(&mut self, first: usize) {
        if let Some(path) = self.track().map(|t| t.path.clone()) {
            self.soft_of(&path);
            // Two lines say more than one.
            self.open(What::Share { path, first, count: 2 });
        }
    }
    /// Fewer or more of them.
    pub(super) fn more_lines(&mut self, more: bool) {
        let all = self.verses_said();
        if let Some(Card { what: What::Share { first, count, .. }, .. }) = self.cards.last_mut() {
            let most = all.iter().filter(|l| l.0 >= *first).count().clamp(1, LINES);
            *count = if more { (*count + 1).min(most) } else { (*count).min(most).saturating_sub(1).max(1) };
        }
    }
    fn chosen(&self, first: usize, count: usize) -> Vec<String> {
        self.verses_said().into_iter().filter(|l| l.0 >= first).take(count).map(|l| l.1).collect()
    }
    /// The picture itself, as large as `a`.
    fn draw_quote(&self, g: &mut Painter, a: Rect, radius: f32, lines: &[String], covers: (Option<&Bitmap>, Option<&Bitmap>)) {
        let k = a.w / 1080.0;
        g.fill(a, radius, rgb(0x15110f));
        match covers.0 {
            Some(b) => g.image(b, a, radius, 0.95),
            None => g.fill(a, radius, self.palette.accent.mix(Color::BLACK, 0.35)),
        }
        g.fill(a, radius, Color::BLACK.alpha(0.3));
        g.fill_gradient(a, radius, &[(0.0, Color::BLACK.alpha(0.1)), (0.5, Color::BLACK.alpha(0.0)), (1.0, Color::BLACK.alpha(0.35))], false);
        let Some(t) = self.track() else { return };
        let (x, wide) = (a.x + 84.0 * k, a.w - 168.0 * k);
        // As large as they fit.
        let room = a.h - 460.0 * k;
        let bold = |s: f32| s * 0.38;
        let mut size = 92.0 * k;
        let high = |size: f32| lines.iter().map(|s| g.verse(&[(s, Color::WHITE)], rect(0.0, 0.0, wide, 0.0), size, 700, false) + bold(size)).sum::<f32>() - bold(size);
        while size > 30.0 * k && high(size) > room {
            size *= 0.94;
        }
        let mut y = a.y + 250.0 * k + ((room - high(size)) / 2.0).max(0.0);
        for s in lines {
            y += g.verse(&[(s, Color::WHITE)], rect(x, y, wide, 0.0), size, 700, true) + bold(size);
        }
        let pic = rect(x, a.y + 84.0 * k, 116.0 * k, 116.0 * k);
        if let Some(b) = covers.1 {
            g.image(b, pic, 20.0 * k, 1.0);
        }
        let name = rect(pic.right() + 28.0 * k, pic.y + 14.0 * k, a.right() - pic.right() - 112.0 * k, 50.0 * k);
        g.text(&t.title, name, style(38.0 * k, 600, Color::WHITE));
        g.text(&t.artist, name.offset(0.0, 50.0 * k), style(30.0 * k, 400, Color::WHITE.alpha(0.72)));
        let foot = rect(x, a.bottom() - 124.0 * k, 44.0 * k, 44.0 * k);
        if let Some(b) = &self.logo() {
            g.image(b, foot, 0.0, 1.0);
        }
        g.text("Rusty Music", rect(foot.right() + 14.0 * k, foot.y, wide / 2.0, foot.h), style(27.0 * k, 600, Color::WHITE.alpha(0.72)));
    }
    /// How large it is shown before it goes.
    pub(super) fn share_high(&self) -> f32 {
        52.0 + (self.size().1 - 32.0 - 176.0).clamp(150.0, 380.0) + 124.0
    }
    pub(super) fn draw_share(&self, g: &mut Painter, a: Rect, (path, first, count): (&Path, usize, usize), cover: Option<&Bitmap>, spots: &mut Vec<(Rect, Spot)>) {
        let p = self.palette;
        self.headline(g, a, "Share these words", spots);
        let high = a.h - 52.0 - 124.0;
        let b = rect(0.0, 0.0, high * 0.8, high).offset((a.w - high * 0.8) / 2.0, 54.0);
        let soft = self.chorus.soft.as_ref().filter(|s| s.0 == path).map(|s| &*s.1);
        let lines = self.chosen(first, count);
        self.draw_quote(g, b, 14.0, &lines, (soft, cover));
        let y = b.bottom() + 12.0;
        g.text(&if lines.len() == 1 { "1 line".into() } else { format!("{} lines", lines.len()) }, rect(0.0, y, a.w, 32.0), style(14.0, 500, p.text).middle());
        for (more, sign, x) in [(false, "−", a.w / 2.0 - 86.0), (true, "+", a.w / 2.0 + 54.0)] {
            let (r, act) = (rect(x, y, 32.0, 32.0), Do::Lines(more));
            g.fill(r, 16.0, p.card.mix(p.track, self.warm(Spot::Do(act))));
            g.text(sign, r, style(18.0 * self.size_of(Spot::Do(act)), 400, p.text).middle());
            spots.push((r, Spot::Do(act)));
        }
        let each = (a.w - 42.0) / 2.0;
        self.button(g, rect(16.0, a.h - 52.0, each, 36.0), "Save…", false, Do::KeepQuote, spots);
        self.button(g, rect(26.0 + each, a.h - 52.0, each, 36.0), "Copy picture", true, Do::CopyQuote, spots);
    }
    fn quote(&mut self) -> Option<Vec<u8>> {
        if let Some((b, _)) = self.year_picture() {
            return Some(b);
        }
        let Some(Card { what: What::Share { path, first, count }, .. }) = self.cards.last() else { return None };
        let (path, lines) = (path.clone(), self.chosen(*first, *count));
        let (soft, cover) = (self.soft_of(&path), self.picture(&path, 480));
        let (w, h) = PICTURE;
        let made = self.gfx.picture(w, h, |g| self.draw_quote(g, rect(0.0, 0.0, w as f32, h as f32), 0.0, &lines, (soft.as_deref(), cover.as_deref())));
        made.map_err(|e| eprintln!("No picture of the words {e}")).ok()
    }
    pub(super) fn copy_quote(&mut self) {
        // A test leaves the clipboard alone.
        if let Some(to) = std::env::var_os("RUSTY_QUOTE").filter(|_| cfg!(debug_assertions)) {
            let _ = self.quote().and_then(|b| crate::draw::jpeg(&b, PICTURE).ok()).map(|b| fs::write(to, b));
            return self.close();
        }
        let done = self.quote().is_some_and(|b| song::copy_picture(self.window.hwnd(), PICTURE, &b).is_ok());
        self.say(if done { "Picture copied, paste it anywhere" } else { "Could not copy the picture" });
        if done {
            self.close();
        }
    }
    pub(super) fn keep_quote(&mut self) {
        let made = self.year_picture().or_else(|| Some((self.quote()?, self.track()?.title.clone())));
        let Some((pixels, title)) = made else { return self.say("Could not make the picture") };
        let title: String = title.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c) && !c.is_control()).take(80).collect();
        self.close();
        let (dialog, proxy) = (rfd::FileDialog::new().set_parent(&self.window), self.proxy.clone());
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let Some(to) = dialog.add_filter("Picture", &["jpg"]).set_file_name(format!("{}.jpg", title.trim())).save_file() else { return };
            let done = crate::draw::jpeg(&pixels, PICTURE).map_err(|e| e.to_string()).and_then(|b| fs::write(&to, b).map_err(|e| e.to_string()));
            let _ = proxy.send_event(Action::Say(if done.is_ok() { "Picture saved" } else { "Could not save the picture" }.into()));
        });
    }
}
