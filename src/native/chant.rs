//! The words move with the one who sings. The line that is sung is painted once, in one colour, and cut into its words;
//! from then on Windows moves, grows and colours each of them. A word jumps as high as the voice is loud, a very loud
//! one shines, and the letters of one that is held go up and down like a wave. Behind all of it is a light in the
//! colours of the cover.
use super::*;
use crate::draw::leftwards;
use windows::UI::Composition::{CompositionColorBrush, CompositionColorGradientStop, ContainerVisual, DropShadow, InsetClip, SpriteVisual};

/// Room above and below a line, for what is higher than its letters.
const ROOM: f32 = 8.0;
/// How far a word may jump, and by how much it grows.
const JUMP: f32 = 9.0;
const GROWS: f32 = 0.13;
/// A word that takes longer is held, in seconds.
const HELD: f64 = 0.85;
/// So much earlier than it is heard a word begins to be coloured.
const EARLY: f64 = 0.1;
/// How long a wave of light goes, and how soon another one may follow, in seconds.
const WAVE: f32 = 1.15;
const AGAIN: f32 = 0.38;
/// The lamps behind the words; the others are the waves.
const LAMPS: usize = 3;
/// How many colours are taken from the cover.
const TINTS: usize = 12;

fn flat(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}
fn paint(c: Color) -> windows::UI::Color {
    let v = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: v(c.a), R: v(c.r), G: v(c.g), B: v(c.b) }
}
fn ramp(d: f32, a: f32, b: f32) -> f32 {
    let d = ((d - a) / (b - a)).clamp(0.0, 1.0);
    d * d * (3.0 - 2.0 * d)
}
/// Livelier than the cover has it, and a little further around the circle of colours, so that not all of them are alike.
fn lively(c: Color, turn: f32) -> Color {
    // As the filters of pictures turn colours: around grey.
    let ((s, k), third) = (turn.sin_cos(), 1.0 / 3.0);
    let (own, up, down) = (k + (1.0 - k) * third, (1.0 - k) * third + s * third.sqrt(), (1.0 - k) * third - s * third.sqrt());
    let (r, g, b) = (c.r * own + c.g * down + c.b * up, c.r * up + c.g * own + c.b * down, c.r * down + c.g * up + c.b * own);
    let (grey, top) = ((r + g + b) * third, r.max(g).max(b).max(0.05));
    // Pale ones get more of it than those that are strong already; what is grey stays so.
    let pale = (top - r.min(g).min(b)) / top;
    let much = if pale < 0.05 { 1.0 } else { (0.75 / pale).clamp(1.2, 4.5) };
    let more = |v: f32| ((grey + (v - grey) * much) * (0.95 / top).max(1.0)).clamp(0.0, 1.0);
    Color { r: more(r), g: more(g), b: more(b), a: 1.0 }
}
/// The same colour, but bright enough on dark, or dark enough on light, to be read.
fn legible(c: Color, dark: f32) -> Color {
    let light = |c: Color| 0.3 * c.r + 0.59 * c.g + 0.11 * c.b;
    let l = light(c);
    let up = c.mix(Color::WHITE, ((0.66 - l) / (1.0 - l).max(0.01)).clamp(0.0, 1.0));
    let down = c.mix(Color::BLACK, ((l - 0.33) / l.max(0.01)).clamp(0.0, 1.0));
    down.mix(up, dark)
}

/// How loud something is, measured by itself: one half is as loud as usual in this song.
#[derive(Default)]
struct Gauge {
    usual: Option<f32>,
    /// By how much it usually goes up and down, in decibels.
    sway: f32,
    now: f32,
}
impl Gauge {
    fn hear(&mut self, power: f32, time: f32) -> f32 {
        let db = 10.0 * (power + 1e-9).log10();
        let mut loud = 0.0;
        if db > -55.0 {
            let usual = self.usual.get_or_insert_with(|| {
                self.sway = 5.0;
                db
            });
            let k = 1.0 - (-time / 6.0).exp();
            self.sway += ((db - *usual).abs() - self.sway) * k;
            *usual += (db - *usual) * k;
            loud = ramp((db - *usual) / self.sway.clamp(2.5, 9.0), -2.2, 2.2);
        }
        // It comes at once and goes slowly.
        let pace = if loud > self.now { 0.022 } else { 0.15 };
        self.now += (loud - self.now) * (1.0 - (-time / pace).exp());
        self.now
    }
}
/// What is heard of the voice, of the deep notes and of the high ones, 0 to 1.
#[derive(Default)]
struct Ear {
    all: [Gauge; 3],
}
impl Ear {
    fn hear(&mut self, seen: &[[f32; 2]], time: f32) -> [f32; 3] {
        const N: usize = 1024;
        let Some(last) = seen.len().checked_sub(N) else { return [0.0; 3] };
        // Who sings is in the middle, the same on both sides. The middle and the difference go through it together.
        let (mut re, mut im) = (vec![0.0; N], vec![0.0; N]);
        for (i, s) in seen[last..].iter().enumerate() {
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos();
            (re[i], im[i]) = ((s[0] + s[1]) * 0.5 * w, (s[0] - s[1]) * 0.5 * w);
        }
        heed::fft(&mut re, &mut im);
        let part = |from: usize, to: usize, voice: bool| -> f32 {
            (from..to)
                .map(|k| {
                    let (a, b, c, d) = (re[k], im[k], re[N - k], im[N - k]);
                    let mid = ((a + c).powi(2) + (b - d).powi(2)).sqrt() / 2.0;
                    let side = ((b + d).powi(2) + (c - a).powi(2)).sqrt() / 2.0;
                    if voice {
                        (mid - side).max(0.0).powi(2)
                    } else {
                        mid * mid + side * side
                    }
                })
                .sum::<f32>()
                / (N * N / 16) as f32
        };
        // A voice is between some 230 and 4000 vibrations a second.
        let powers = [part(5, 86, true), part(1, 4, false), part(86, 260, false)];
        std::array::from_fn(|i| self.all[i].hear(powers[i], time))
    }
}

/// Something that jumps and lands softly.
#[derive(Clone, Copy, Default)]
struct Bounce {
    at: f32,
    speed: f32,
}
impl Bounce {
    fn go(&mut self, to: f32, time: f32) {
        // In small steps, or it would get out of hand when pictures are missing.
        let steps = (time * 240.0).ceil().max(1.0);
        let t = time / steps;
        for _ in 0..steps as u32 {
            self.speed += ((to - self.at) * 420.0 - self.speed * 19.0) * t;
            self.at += self.speed * t;
        }
        if to == 0.0 && self.at.abs() < 0.002 && self.speed.abs() < 0.02 {
            *self = Bounce::default();
        }
    }
}

/// A word, or a letter of one that is held.
struct Piece {
    all: ContainerVisual,
    base: CompositionColorBrush,
    lit: SpriteVisual,
    hue: CompositionColorBrush,
    clip: InsetClip,
    shine: DropShadow,
    under: SpriteVisual,
    word: usize,
    /// Which part of the word it is, and which letter.
    part: (f32, f32),
    nth: Option<usize>,
    at: (f32, f32),
    wide: f32,
    /// What it was told last.
    told: Cell<[f32; 4]>,
}
struct Word {
    from: f64,
    to: f64,
    left: bool,
    jump: Bounce,
    /// How loud it is, and how much it shines.
    loud: f32,
    shine: f32,
    warm: f32,
}
struct Line {
    nth: usize,
    all: ContainerVisual,
    sheet: Layer,
    pieces: Vec<Piece>,
    words: Vec<Word>,
    boxes: Vec<Rect>,
    /// How much it is the one that is sung, and whether it is over.
    on: f32,
    over: bool,
}
/// What moves the lines, beside the song.
struct Now {
    time: f64,
    gone: f32,
    voice: f32,
    much: f32,
    pointer: Option<(f32, f32)>,
    /// The colour of the words, and that of the loudest.
    text: Color,
    bright: Color,
    scale: f32,
}
pub(super) struct Chant {
    /// The song, the width and the scale they were made for.
    made: (u64, u32, f32),
    lines: Vec<Line>,
    light: ContainerVisual,
    /// It ends where the panel does.
    frame: InsetClip,
    shown: Cell<Option<bool>>,
    blobs: Vec<(SpriteVisual, [CompositionColorGradientStop; 5])>,
    lit: f32,
    levels: [f32; 3],
    /// The lamp of the voice, which swells when it is loud.
    swell: Bounce,
    /// The waves of light: how long they have been going, from where, how strong, and in which colour.
    waves: [(f32, (f32, f32), f32, usize); 3],
    /// Since the last one, and whether the voice has been quieter since.
    rested: f32,
    ready: bool,
    /// Where the word is that is sung.
    mouth: (f32, f32),
    ear: Ear,
    tints: [Color; TINTS],
    tinted: Option<(PathBuf, bool, Color)>,
    goals: [Color; TINTS],
    at: Instant,
    spun: f32,
    /// Something still moves.
    pub busy: bool,
}
impl Chant {
    /// `above`: what the light lies on.
    pub fn new(gfx: &Rc<Gfx>, deck: &ContainerVisual, above: &SpriteVisual) -> Win<Chant> {
        let c = &gfx.compositor;
        let light = c.CreateContainerVisual()?;
        light.SetOpacity(0.0)?;
        let frame = c.CreateInsetClip()?;
        light.SetClip(&frame)?;
        deck.Children()?.InsertAbove(&light, above)?;
        let mut blobs = vec![];
        for _ in 0..LAMPS + 3 {
            let (v, b) = (c.CreateSpriteVisual()?, c.CreateRadialGradientBrush()?);
            let stop = |at: f32| -> Win<CompositionColorGradientStop> {
                let s = c.CreateColorGradientStop()?;
                s.SetOffset(at)?;
                b.ColorStops()?.Append(&s)?;
                Ok(s)
            };
            let stops = [stop(0.0)?, stop(0.25)?, stop(0.5)?, stop(0.75)?, stop(1.0)?];
            v.SetBrush(&b)?;
            v.SetOpacity(0.0)?;
            light.Children()?.InsertAtTop(&v)?;
            blobs.push((v, stops));
        }
        Ok(Chant {
            made: (0, 0, 0.0),
            lines: vec![],
            light,
            frame,
            shown: Cell::new(None),
            blobs,
            lit: 0.0,
            levels: [0.0; 3],
            swell: Bounce::default(),
            waves: [(WAVE, (0.0, 0.0), 0.0, 0); 3],
            rested: AGAIN,
            ready: true,
            mouth: (0.0, 0.0),
            ear: Ear::default(),
            tints: [Color::WHITE; TINTS],
            tinted: None,
            goals: [Color::WHITE; TINTS],
            at: Instant::now(),
            spun: 0.0,
            busy: false,
        })
    }
    /// The colour of a word: it goes on along the line, and from line to line, once around the cover.
    pub fn tint(&self, line: usize, word: usize) -> Color {
        tint_of(&self.tints, line, word)
    }
    /// The lines that move, which are not painted with the others.
    pub fn own(&self) -> Vec<usize> {
        self.lines.iter().map(|l| l.nth).collect()
    }
    /// When the word at this place of the line begins.
    pub fn word_at(&self, nth: usize, x: f32, y: f32) -> Option<f64> {
        let l = self.lines.iter().find(|l| l.nth == nth)?;
        l.near(x, y).map(|w| l.words[w].from)
    }
    fn drop_line(on: &SpriteVisual, l: &Line) {
        let _ = on.Children().and_then(|c| c.Remove(&l.all));
    }
}
impl Line {
    /// The word at a place, or the one beside it.
    fn near(&self, x: f32, y: f32) -> Option<usize> {
        let off = |b: &Rect| (b.x - x).max(x - b.right()).max(0.0) + 4.0 * (b.y - y).max(y - b.bottom()).max(0.0);
        let all = self.boxes.iter().enumerate();
        all.map(|(i, b)| (i, off(b))).filter(|o| o.1 < 14.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|o| o.0)
    }
    fn new(gfx: &Rc<Gfx>, on: &SpriteVisual, nth: usize, v: &Verse, wide: f32, scale: f32) -> Win<Line> {
        let c = &gfx.compositor;
        let (sheet, all) = (gfx.layer()?, c.CreateContainerVisual()?);
        let words: Vec<(&str, Color)> = v.words.iter().map(|w| (w.0.as_str(), Color::WHITE)).collect();
        let bare: Vec<&str> = words.iter().map(|w| w.0).collect();
        let left = !leftwards(&bare.join(" "));
        let area = rect(12.0, 0.0, wide - 24.0, 0.0);
        // How high it is has to be known before there is something to paint on.
        let high = gfx.shared.measure(&bare.join(" "), 20.0, 600, Some(area.w)).1;
        let (mut boxes, mut letters) = (vec![], vec![]);
        sheet.paint_part(rect(0.0, -ROOM, wide, high + 2.0 * ROOM), scale, |g| {
            g.verse(&words, area, 20.0, 600, true);
            boxes = g.verse_boxes(&bare, area, 20.0, 600, left);
            letters = v.words.iter().enumerate().map(|(i, (w, from, to))| if to - from > HELD && alone(w) { g.verse_letters(&bare, i, area, 20.0, 600, left) } else { vec![] }).collect();
        })?;
        let mut pieces = vec![];
        for (word, (b, all_letters)) in boxes.iter().zip(&letters).enumerate() {
            let parts = if all_letters.len() > 1 { &all_letters[..] } else { std::slice::from_ref(b) };
            let many = all_letters.len() > 1;
            for (i, r) in parts.iter().enumerate() {
                // Whole pixels, so that it is as sharp as the others; at its ends with room for what hangs over.
                let (first, last) = (i == 0, i + 1 == parts.len());
                let x0 = ((r.x - if first { 2.0 } else { 0.0 }) * scale).round();
                let x1 = ((r.right() + if last { 2.0 } else { 0.0 }) * scale).round().max(x0 + 1.0);
                let (y0, y1) = (((r.y + ROOM - 3.0) * scale).floor(), ((r.bottom() + ROOM + 3.0) * scale).ceil());
                let (w, h) = (x1 - x0, y1 - y0);
                let size = Vector2 { X: w, Y: h };
                let cut = || sheet.cut(x0, y0);
                let ink = |source: &CompositionColorBrush| -> Win<SpriteVisual> {
                    let (s, m) = (c.CreateSpriteVisual()?, c.CreateMaskBrush()?);
                    m.SetMask(&cut()?)?;
                    m.SetSource(source)?;
                    s.SetBrush(&m)?;
                    s.SetSize(size)?;
                    Ok(s)
                };
                let (own, base, hue, clip) = (c.CreateContainerVisual()?, c.CreateColorBrush()?, c.CreateColorBrush()?, c.CreateInsetClip()?);
                let (dim, lit, under, shine) = (ink(&base)?, ink(&hue)?, c.CreateSpriteVisual()?, c.CreateDropShadow()?);
                under.SetSize(size)?;
                under.SetIsVisible(false)?;
                shine.SetMask(&cut()?)?;
                shine.SetBlurRadius(16.0 * scale)?;
                under.SetShadow(&shine)?;
                lit.SetClip(&clip)?;
                own.SetSize(size)?;
                own.SetCenterPoint(flat(w / 2.0, h * 0.7))?;
                own.SetOffset(flat(x0, y0))?;
                let kids = own.Children()?;
                kids.InsertAtTop(&under)?;
                kids.InsertAtTop(&dim)?;
                kids.InsertAtTop(&lit)?;
                all.Children()?.InsertAtTop(&own)?;
                let rtl = leftwards(bare[word]);
                let along = |x: f32| ((if rtl { b.right() - x } else { x - b.x }) / b.w.max(1.0)).clamp(0.0, 1.0);
                let part = if rtl { (along(r.right()), along(r.x)) } else { (along(r.x), along(r.right())) };
                let told = Cell::new([f32::NAN; 4]);
                pieces.push(Piece { all: own, base, lit, hue, clip, shine, under, word, part, nth: many.then_some(i), at: (x0, y0), wide: w, told });
            }
        }
        on.Children()?.InsertAtTop(&all)?;
        let word = |w: &(String, f64, f64)| Word { from: w.1, to: w.2, left: leftwards(&w.0), jump: Bounce::default(), loud: 0.0, shine: 0.0, warm: 0.0 };
        Ok(Line { nth, all, sheet, pieces, words: v.words.iter().map(word).collect(), boxes, on: 0.0, over: false })
    }
    /// The next picture of it. `quiet`: the colour of a line that is not sung. Says whether something still moves.
    fn go(&mut self, n: &Now, on: bool, quiet: f32, tint: impl Fn(usize) -> Color) -> Win<bool> {
        let (text, bright, scale) = (n.text, n.bright, n.scale);
        let goal = on as u8 as f32;
        self.on += (goal - self.on) * nearer(n.gone * 1000.0, 90.0);
        if (goal - self.on).abs() < 0.004 {
            self.on = goal;
        }
        let mut busy = self.on != goal;
        let over = n.pointer.and_then(|(x, y)| self.near(x, y));
        let time = n.time + EARLY;
        for (i, w) in self.words.iter_mut().enumerate() {
            let sung = on && time >= w.from && time < w.to + 0.04;
            let warm = (over == Some(i)) as u8 as f32;
            w.warm += (warm - w.warm) * nearer(n.gone * 1000.0, 55.0);
            if (warm - w.warm).abs() < 0.01 {
                w.warm = warm;
            }
            w.loud = if sung { n.voice } else { w.loud * (-n.gone / 0.25).exp() };
            // Only what is much louder than usual shines, and it fades slowly.
            let shine = if sung { ramp(n.voice, 0.8, 0.98) } else { 0.0 };
            w.shine = shine.max(w.shine * (-n.gone / 0.6).exp());
            let high = if sung { 0.14 + 0.86 * n.voice } else { 0.0 };
            w.jump.go((high * n.much).max(0.42 * warm), n.gone);
            busy |= w.jump.at != 0.0 || w.jump.speed != 0.0 || w.shine > 0.01 || w.loud > 0.01 || w.warm != warm;
        }
        for p in &self.pieces {
            let w = &self.words[p.word];
            let done = ((time - w.from) / (w.to - w.from).max(0.05)).clamp(0.0, 1.0) as f32;
            let done = if on {
                done
            } else if self.over {
                1.0
            } else {
                0.0
            };
            let mine = ((done - p.part.0) / (p.part.1 - p.part.0).max(0.001)).clamp(0.0, 1.0);
            let (mut up, mut grown) = (w.jump.at * JUMP, 1.0 + w.jump.at * GROWS);
            if let Some(nth) = p.nth.filter(|_| on && time > w.from && time < w.to + 0.3) {
                // The wave begins when the word is held, and is over when it ends.
                let much = ramp((time - w.from) as f32, 0.3, 0.8) * (1.0 - ramp((time - w.to) as f32, -0.15, 0.3)) * n.much.min(1.0);
                let wave = ((time * 7.5) as f32 - nth as f32 * 0.75).sin();
                up = up * (1.0 - 0.45 * much) + wave * much * (1.6 + 2.6 * w.loud);
                grown = 1.0 + (grown - 1.0) * (1.0 - 0.7 * much);
                busy = true;
            }
            let new = [up, grown, mine, w.shine];
            let old = p.told.replace(new);
            if new[..2] != old[..2] {
                // At rest it lies on whole pixels.
                p.all.SetOffset(flat(p.at.0, p.at.1 - up * scale))?;
                p.all.SetScale(Vector3 { X: grown, Y: grown, Z: 1.0 })?;
            }
            if new[2] != old[2] {
                let rest = p.wide * (1.0 - mine);
                p.clip.SetLeftInset(if w.left { rest } else { 0.0 })?;
                p.clip.SetRightInset(if w.left { 0.0 } else { rest })?;
                p.lit.SetIsVisible(mine > 0.0)?;
            }
            let own = tint(p.word);
            // A line that is over keeps its colour, only fainter.
            let (lit, base) = (quiet + (0.94 - quiet) * self.on, quiet + (0.5 - quiet) * self.on);
            let shown = own.mix(bright, 0.6 * w.loud * n.much.min(1.0));
            p.hue.SetColor(paint(shown.alpha(lit)))?;
            let bare = if self.over && !on { base * self.on } else { base };
            p.base.SetColor(paint(text.mix(own, w.warm).alpha(bare + (0.95 - bare) * w.warm)))?;
            if new[3] != old[3] {
                let much = w.shine * n.much.min(1.2) / 1.2;
                p.under.SetIsVisible(much > 0.01)?;
                p.shine.SetColor(paint(own.alpha(much)))?;
            }
        }
        Ok(busy)
    }
}
/// Whether the letters of a word stand beside each other without being joined.
fn alone(w: &str) -> bool {
    w.chars().count() > 1 && w.chars().all(|c| matches!(c as u32, 0x20..=0x24f | 0x370..=0x52f | 0x2010..=0x2027 | 0x3040..=0x30ff | 0x4e00..=0x9fff | 0xac00..=0xd7a3))
}

impl Player {
    /// How much the words move: not at all, softly, or strongly.
    pub(super) fn sways(&self) -> usize {
        (self.prefs.number("sway", 1.0) as usize).min(2)
    }
    pub(super) fn chants(&self) -> bool {
        self.sways() > 0 && !self.prefs.on("calm", false) && self.chant.is_some() && matches!(self.sheet, Sheet::Timed(_))
    }
    pub(super) fn chant_moves(&self) -> bool {
        self.sight && self.chant.as_ref().is_some_and(|c| c.busy)
    }
    /// The light comes and goes with the words.
    pub(super) fn show_light(&self, on: bool, scope: Rect, panel: Rect) {
        let Some(c) = &self.chant else { return };
        let k = self.scale();
        let place = || -> Win<()> {
            c.light.SetOffset(flat((scope.x * k).round(), (scope.y * k).round()))?;
            c.light.SetSize(Vector2 { X: scope.w * k, Y: scope.h * k })?;
            c.frame.SetLeftInset((panel.x - scope.x + 1.0) * k)?;
            c.frame.SetTopInset((panel.y - scope.y + 1.0) * k)?;
            c.frame.SetRightInset((scope.right() - panel.right() + 1.0) * k)?;
            c.frame.SetBottomInset((scope.bottom() - panel.bottom() + 1.0) * k)
        };
        let _ = place();
        if c.shown.replace(Some(on)) == Some(on) {
            return;
        }
        if let Ok(v) = c.light.cast::<Visual>() {
            self.fade(&v, None, on as u8 as f32, if on { 700 } else { 300 });
        }
    }
    pub(super) fn wants_light(&self) -> bool {
        self.prefs.on("wordLight", true)
    }
    /// Which lines move now, and all of them a little further. `top`: where the first line begins, `highs`: how high
    /// each is.
    pub(super) fn chant_on(&mut self, now: Option<usize>, time: f64, a: Rect) {
        let Some(mut c) = self.chant.take() else { return };
        if let Err(e) = self.try_chant(&mut c, now, time, a) {
            eprintln!("The words do not move {e}");
            c.lines.drain(..).for_each(|l| Chant::drop_line(&self.layers[WORDS].visual, &l));
        }
        self.chant = Some(c);
    }
    pub(super) fn chant_off(&mut self) {
        if let Some(c) = &mut self.chant {
            c.lines.drain(..).for_each(|l| Chant::drop_line(&self.layers[WORDS].visual, &l));
            c.busy = false;
        }
    }
    fn try_chant(&mut self, c: &mut Chant, now: Option<usize>, time: f64, a: Rect) -> Win<()> {
        let Sheet::Timed(all) = &self.sheet else { return Ok(()) };
        let (all, scale, (p, dark)) = (all.clone(), self.scale(), self.tone());
        let on = &self.layers[WORDS].visual.clone();
        let gone = std::mem::replace(&mut c.at, Instant::now()).elapsed().as_secs_f32().min(0.1);
        let made = (self.turn, a.w as u32, scale);
        if c.made != made || c.lines.iter().any(|l| !l.sheet.lasts()) {
            if c.made.0 != made.0 {
                c.ear = Ear::default();
            }
            c.made = made;
            c.lines.drain(..).for_each(|l| Chant::drop_line(on, &l));
        }
        // What is heard.
        let heard = if self.playing { c.ear.hear(&self.sound.seen(), gone) } else { [0.0; 3] };
        let mut busy = self.recolour(c, dark, gone);
        for (l, new) in c.levels.iter_mut().zip(heard) {
            *l += (new - *l) * nearer(gone * 1000.0, if new > *l { 45.0 } else { 260.0 });
            busy |= *l > 0.01;
        }
        // The one that is sung, the one the pointer is on, and those that still move.
        let over = match self.over {
            Some(Spot::Line(i)) if self.cards.is_empty() => Some(i),
            _ => None,
        };
        for nth in [now, over].into_iter().flatten() {
            if !c.lines.iter().any(|l| l.nth == nth) && all.get(nth).is_some_and(|v| !v.words.is_empty()) {
                c.lines.push(Line::new(&self.gfx, on, nth, &all[nth], a.w, scale)?);
            }
        }
        let much = [0.0, 0.75, 1.3][self.sways()];
        let bright = Color::BLACK.mix(Color::WHITE, dark);
        let highs = self.highs.borrow();
        // Where the first one is; the painter of the others counts in the same way.
        let top = a.h * 0.4 - self.leaf_now.get();
        let (tints, mut rest) = (&c.tints, vec![]);
        for l in &mut c.lines {
            let y = top + highs.2.iter().take(l.nth).map(|h| h + 15.0).sum::<f32>();
            let far = now.map_or(l.nth as f32 + 1.0, |o| (l.nth as f32 - o as f32).abs());
            let edge = edge_of(y, a.h);
            l.all.SetOffset(flat(0.0, ((y - ROOM) * scale).round()))?;
            l.all.SetOpacity(edge)?;
            let mine = now == Some(l.nth);
            l.over = now.is_some_and(|o| l.nth < o);
            let pointer = (over == Some(l.nth)).then_some((self.pointer.0 - a.x, self.pointer.1 - a.y - y));
            let n = Now { time, gone, voice: heard[0], much, pointer, text: p.text, bright, scale };
            let nth = l.nth;
            if let Some(b) = l.words.iter().rposition(|w| w.from <= time + EARLY).filter(|_| mine).and_then(|i| l.boxes.get(i)) {
                c.mouth = (b.cx(), y + b.cy());
            }
            let moves = l.go(&n, mine, quiet_of(far), |w| tint_of(tints, nth, w))?;
            busy |= moves;
            rest.push(moves || mine || over == Some(l.nth));
        }
        drop(highs);
        let mut keep = rest.into_iter();
        c.lines.retain(|l| {
            let stays = keep.next().unwrap_or(false);
            if !stays {
                Chant::drop_line(on, l);
            }
            stays
        });
        busy |= self.pulse(c, if now.is_some() { heard[0] } else { 0.0 }, gone);
        self.shine(c, dark, gone, a, scale)?;
        c.busy = busy || (c.lit - self.wants_light() as u8 as f32).abs() > 0.01;
        Ok(())
    }
    /// The colours of the cover, which come softly when it is another one. Says whether they still change.
    fn recolour(&mut self, c: &mut Chant, dark: f32, gone: f32) -> bool {
        let Some(path) = self.track().map(|t| t.path.clone()) else { return false };
        let cover = self.picture(&path, 72);
        let accent = self.palette.accent;
        let key = (path, cover.is_some(), accent);
        if c.tinted.as_ref() != Some(&key) {
            let all = disc::colours(cover.as_deref(), accent);
            let first = c.tinted.is_none();
            c.goals = std::array::from_fn(|i| {
                let [r, g, b] = all[i * all.len() / TINTS];
                lively(Color { r, g, b, a: 1.0 }, 0.62 * (i as f32 * std::f32::consts::TAU * 2.0 / TINTS as f32).sin())
            });
            c.tinted = Some(key);
            if first {
                c.tints = c.goals.map(|t| legible(t, dark));
            }
        }
        let goals = c.goals.map(|t| legible(t, dark));
        let k = nearer(gone * 1000.0, 180.0);
        let mut moves = false;
        for (t, goal) in c.tints.iter_mut().zip(goals) {
            let far = (t.r - goal.r).abs() + (t.g - goal.g).abs() + (t.b - goal.b).abs();
            *t = if far < 0.012 { goal } else { t.mix(goal, k) };
            moves |= far >= 0.012;
        }
        moves
    }
    /// The light swells with the voice, and each time it gets loud a wave of it goes out from the word that is sung.
    /// Says whether something still moves.
    fn pulse(&self, c: &mut Chant, voice: f32, gone: f32) -> bool {
        c.swell.go(ramp(voice, 0.45, 0.95), gone);
        c.rested += gone;
        c.ready |= voice < 0.62;
        if voice > 0.8 && c.ready && c.rested > AGAIN {
            (c.ready, c.rested) = (false, 0.0);
            let from = c.mouth;
            let next = c.waves.iter().map(|w| w.3).max().unwrap_or(0) + 1;
            if let Some(w) = c.waves.iter_mut().max_by(|a, b| a.0.total_cmp(&b.0)) {
                *w = (0.0, from, 0.6 + 0.4 * ramp(voice, 0.8, 1.0), next);
            }
        }
        c.waves.iter_mut().for_each(|w| w.0 = (w.0 + gone).min(WAVE));
        c.swell.at != 0.0 || c.swell.speed != 0.0 || c.waves.iter().any(|w| w.0 < WAVE)
    }
    /// The light behind the words: one lamp for the voice, at the line that is sung, one for the deep notes and one
    /// for the high ones.
    fn shine(&self, c: &mut Chant, dark: f32, gone: f32, a: Rect, scale: f32) -> Win<()> {
        let on = self.wants_light() as u8 as f32;
        c.lit += (on - c.lit) * nearer(gone * 1000.0, 200.0);
        if self.playing {
            c.spun += gone;
        }
        let (deep, high) = (c.levels[1], c.levels[2]);
        let voice = c.swell.at.clamp(-0.2, 1.4);
        let t = c.spun;
        // Where the middle of each is, how large, how bright, and which colour.
        let lamps = [
            (0.36 + 0.05 * (t * 0.31).sin(), 0.44 + 0.02 * (t * 0.43).cos(), 0.84 + 0.30 * voice, 0.84 + 0.32 * voice, 0.24 + 0.50 * voice, 1),
            (0.22 + 0.06 * (t * 0.23).cos(), 0.70 + 0.03 * (t * 0.37).sin(), 0.76 + 0.16 * deep, 0.74 + 0.12 * deep, 0.16 + 0.50 * deep, 4),
            (0.76 + 0.05 * (t * 0.27).sin(), 0.30 + 0.03 * (t * 0.33).cos(), 0.66 + 0.10 * high, 0.70 + 0.10 * high, 0.16 + 0.40 * high, 8),
        ];
        // On light it has to be paler, or the words were hard to read.
        let strong = (0.62 + 0.28 * dark) * c.lit;
        for ((v, stops), (x, y, w, h, much, tint)) in c.blobs.iter().zip(lamps) {
            let (w, h) = (a.w * w * scale, a.h * h * scale);
            v.SetSize(Vector2 { X: w, Y: h })?;
            v.SetOffset(flat((a.w * x * scale - w / 2.0).max(-20.0 * scale), a.h * y * scale - h / 2.0))?;
            v.SetOpacity((much * strong).clamp(0.0, 1.0))?;
            let col = c.goals[tint];
            for (s, part) in stops.iter().zip([1.0, 0.76, 0.36, 0.09, 0.0]) {
                s.SetColor(paint(col.alpha(part)))?;
            }
        }
        // A wave is a ring: dark in the middle, and fainter the larger it gets.
        let much = strong * [0.0, 0.75, 1.1][self.sways()];
        for ((v, stops), (time, from, loud, tint)) in c.blobs[LAMPS..].iter().zip(c.waves) {
            let part = time / WAVE;
            if part >= 1.0 {
                v.SetOpacity(0.0)?;
                continue;
            }
            let side = (50.0 + a.w * 0.92 * (1.0 - (1.0 - part).powi(3))) * scale;
            v.SetSize(Vector2 { X: side, Y: side * 0.72 })?;
            v.SetOffset(flat(from.0 * scale - side / 2.0, from.1 * scale - side * 0.36))?;
            v.SetOpacity((loud * much * (1.0 - part).powf(1.4) * (part / 0.06).min(1.0) * 0.85).clamp(0.0, 1.0))?;
            let col = c.goals[tint * 5 % TINTS];
            let hole = 1.0 - ramp(part, 0.0, 0.5) * 0.9;
            for (s, k) in stops.iter().zip([hole, (hole + 0.12).min(1.0), 0.6, 0.72 - 0.4 * hole, 0.0]) {
                s.SetColor(paint(col.alpha(k * 0.9)))?;
            }
        }
        Ok(())
    }
}
fn tint_of(tints: &[Color; TINTS], line: usize, word: usize) -> Color {
    let at = (line as f32 * 2.6 + word as f32 * 0.55) % TINTS as f32;
    tints[at as usize % TINTS].mix(tints[(at as usize + 1) % TINTS], at.fract())
}
/// Near the edges the lines fade away.
pub(super) fn edge_of(y: f32, high: f32) -> f32 {
    ((y + 14.0).min(high - y - 14.0) / 46.0).clamp(0.0, 1.0)
}
/// How strong a line is that is so far from the one that is sung.
pub(super) fn quiet_of(far: f32) -> f32 {
    (0.5 - 0.07 * far).max(0.16)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(hertz: f32, much: f32, sides: [f32; 2]) -> Vec<[f32; 2]> {
        (0..2048).map(|i| (i as f32 * hertz * std::f32::consts::TAU / 48000.0).sin() * much).map(|s| [s * sides[0], s * sides[1]]).collect()
    }
    fn last(ear: &mut Ear, s: &[[f32; 2]], times: usize) -> [f32; 3] {
        (0..times).map(|_| ear.hear(s, 0.012)).last().unwrap()
    }
    #[test]
    fn a_voice_is_heard_in_the_middle() {
        let mut ear = Ear::default();
        let usual = last(&mut ear, &tone(700.0, 0.1, [1.0; 2]), 400)[0];
        assert!((0.3..0.7).contains(&usual), "{usual}");
        // Louder, it is more; a deep note or something at one side is no voice.
        let loud = last(&mut ear, &tone(700.0, 0.5, [1.0; 2]), 12)[0];
        assert!(loud > 0.9, "{loud}");
        assert!(last(&mut ear, &tone(60.0, 0.5, [1.0; 2]), 60)[0] < 0.1);
        assert!(last(&mut ear, &tone(700.0, 0.5, [1.0, -1.0]), 60)[0] < 0.1);
        assert!(last(&mut ear, &[[0.0; 2]; 2048], 60)[0] < 0.01);
        assert_eq!(ear.hear(&[[0.0; 2]; 9], 0.01), [0.0; 3]);
    }
    #[test]
    fn a_jump_ends_where_it_began() {
        let mut b = Bounce::default();
        (0..12).for_each(|_| b.go(1.0, 0.012));
        assert!(b.at > 0.7 && b.at < 1.4, "{}", b.at);
        // Also if pictures are missing.
        (0..20).for_each(|_| b.go(0.0, 0.1));
        assert_eq!((b.at, b.speed), (0.0, 0.0));
    }
    #[test]
    fn only_letters_that_are_not_joined_stand_alone() {
        assert!(alone("love") && alone("été") && alone("愛して"));
        assert!(!alone("حبيبي") && !alone("I") && !alone("नमस्ते"));
    }
    #[test]
    fn colours_can_be_read() {
        let l = |c: Color| 0.3 * c.r + 0.59 * c.g + 0.11 * c.b;
        for c in [rgb(0x000000), rgb(0x0000ff), rgb(0xffff00), rgb(0xffffff), rgb(0x803010)] {
            assert!(l(legible(c, 1.0)) > 0.64 && l(legible(c, 0.0)) < 0.35);
        }
    }
}
