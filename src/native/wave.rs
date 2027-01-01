//! What moves with the sound: the waveform, the spectrum, how loud each side is, the bars beside the song that is on,
//! and the knob of the song. All of them are painted once, and after that Windows moves them.
use super::*;
use windows::UI::Composition::{CompositionColorBrush, Compositor, ContainerVisual, InsetClip, SpriteVisual};

fn flat(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}
/// Something painted once of which only the left part is seen.
struct Bar {
    layer: Layer,
    clip: InsetClip,
    painted: Cell<Option<(f32, f32, Color, u64)>>,
}
impl Bar {
    fn new(gfx: &Rc<Gfx>, below: &ContainerVisual) -> Win<Bar> {
        let (layer, clip) = (gfx.layer()?, gfx.compositor.CreateInsetClip()?);
        layer.visual.SetClip(&clip)?;
        below.Children()?.InsertAtTop(&layer.visual)?;
        Ok(Bar { layer, clip, painted: Cell::new(None) })
    }
    /// `kind` is another one when it looks another way.
    fn paint(&self, (wide, high, scale): (f32, f32, f32), col: Color, kind: u64, draw: impl FnOnce(&mut Painter)) {
        let new = Some((wide, scale, col, kind));
        if self.painted.replace(new) != new || !self.layer.lasts() {
            let _ = self.layer.paint(wide, high, scale, draw);
        }
    }
    fn show(&self, part: f32, wide: f32) {
        let _ = self.layer.visual.SetIsVisible(part > 0.0);
        let _ = self.clip.SetRightInset((wide * (1.0 - part)).max(0.0));
    }
}

/// How the bars lie, in pixels: which picture, how many, from one to the next, and how high they can be.
#[derive(Clone, Copy, PartialEq)]
struct Lie {
    kind: u8,
    many: usize,
    pitch: f32,
    wide: f32,
    high: f32,
}
pub(super) struct Wave {
    all: ContainerVisual,
    /// It is cut at its sides, where the bars come and go.
    pane: ContainerVisual,
    roll: ContainerVisual,
    brush: CompositionColorBrush,
    bars: Vec<SpriteVisual>,
    lie: Option<Lie>,
    /// How high each is and how strong its colour.
    set: Vec<(f32, f32)>,
    /// The moment at the left end of `roll`, and the newest one there is a bar for.
    base: i64,
    last: i64,
    sides: [Bar; 2],
    beat: [Layer; 3],
    beaten: Cell<Option<(f32, Color)>>,
    line: Bar,
    knob: Bar,
}
impl Wave {
    pub fn new(gfx: &Rc<Gfx>, on: &SpriteVisual, bars: &SpriteVisual, strip: &SpriteVisual) -> Win<Wave> {
        let c: &Compositor = &gfx.compositor;
        let (all, pane, roll) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        on.Children()?.InsertAtTop(&all)?;
        all.Children()?.InsertAtTop(&pane)?;
        pane.Children()?.InsertAtTop(&roll)?;
        pane.SetClip(&c.CreateInsetClip()?)?;
        let strip: ContainerVisual = strip.cast()?;
        let beat = [gfx.layer()?, gfx.layer()?, gfx.layer()?];
        for b in &beat {
            bars.Children()?.InsertAtTop(&b.visual)?;
        }
        Ok(Wave {
            sides: [Bar::new(gfx, &all)?, Bar::new(gfx, &all)?],
            brush: c.CreateColorBrush()?,
            line: Bar::new(gfx, &strip)?,
            knob: Bar::new(gfx, &strip)?,
            all,
            pane,
            roll,
            bars: vec![],
            lie: None,
            set: vec![],
            base: 0,
            last: 0,
            beat,
            beaten: Cell::new(None),
        })
    }
    fn lay(&mut self, c: &Compositor, to: Lie) -> Win<()> {
        while self.bars.len() < to.many {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&self.brush)?;
            self.roll.Children()?.InsertAtTop(&v)?;
            self.bars.push(v);
        }
        for (i, v) in self.bars.iter().enumerate() {
            v.SetIsVisible(i < to.many)?;
            v.SetSize(Vector2 { X: to.wide, Y: to.high })?;
            // The spectrum stands on the ground; the others grow from the middle.
            v.SetCenterPoint(flat(0.0, if to.kind == 1 { to.high } else { to.high / 2.0 }))?;
            v.SetOffset(flat(i as f32 * to.pitch, 0.0))?;
        }
        self.roll.SetOffset(flat(0.0, 0.0))?;
        self.set = vec![(-1.0, -1.0); self.bars.len()];
        self.lie = Some(to);
        Ok(())
    }
    fn bar(&mut self, i: usize, high: f32, strong: f32) {
        let (v, set) = (&self.bars[i], &mut self.set[i]);
        if high != set.0 {
            let _ = v.SetScale(Vector3 { X: 1.0, Y: high, Z: 1.0 });
        }
        if strong != set.1 {
            let _ = v.SetOpacity(strong);
        }
        *set = (high, strong);
    }
}

impl Player {
    /// The clock of the song, but even: the sound itself goes on in small steps.
    pub(super) fn even_time(&mut self) -> f64 {
        let (at, now) = (self.sound.at().0, Instant::now());
        let (was, when, turn) = self.even;
        let goes = was + if self.playing { now.duration_since(when).as_secs_f64().min(0.3) * self.speed } else { 0.0 };
        let off = at - goes;
        let time = if turn != self.turn || off.abs() > 0.12 || !self.playing { at } else { goes + off * 0.04 };
        self.even = (time, now, self.turn);
        time
    }
    /// The bars, as they are now. `w` is their place on the layer.
    pub(super) fn move_wave(&mut self, w: Rect, time: f64, done: f32) {
        let Some(mut v) = self.wave.take() else { return };
        if let Err(e) = self.try_wave(&mut v, w, time, done) {
            eprintln!("The waveform does not move {e}");
        }
        self.wave = Some(v);
    }
    pub(super) fn hide_wave(&self) {
        let _ = self.wave.as_ref().map(|w| w.all.SetIsVisible(false));
    }
    fn try_wave(&self, v: &mut Wave, w: Rect, time: f64, done: f32) -> Win<()> {
        let (k, (p, _)) = (self.scale(), self.tone());
        let px = rect((w.x * k).round(), (w.y * k).round(), (w.w * k).round(), (w.h * k).round());
        let whole = self.overview.as_ref().filter(|_| !self.playing || self.prefs.on("calm", false));
        let lie = if self.spectrum {
            let pitch = px.w / BANDS as f32;
            Lie { kind: 1, many: BANDS, pitch, wide: (pitch - 2.0 * k).max(1.0), high: px.h - 8.0 * k }
        } else {
            // Whole pixels from one to the next, or some would look wider.
            let pitch = (px.w / HISTORY as f32).ceil().max((3.0 * k).round());
            let many = ((px.w / pitch) as usize).clamp(1, HISTORY - 2);
            Lie { kind: if whole.is_some() { 2 } else { 0 }, many: many + (whole.is_none()) as usize, pitch, wide: (pitch - k.round()).max(1.0), high: px.h * 0.92 }
        };
        let fresh = v.lie != Some(lie);
        if fresh {
            v.lay(&self.gfx.compositor, lie)?;
        }
        let part = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        v.brush.SetColor(windows::UI::Color { A: part(p.accent.a), R: part(p.accent.r), G: part(p.accent.g), B: part(p.accent.b) })?;
        v.all.SetIsVisible(true)?;
        v.pane.SetSize(Vector2 { X: px.w, Y: px.h })?;
        v.pane.SetOffset(flat(px.x, px.y))?;
        v.roll.SetOffset(flat(0.0, if lie.kind == 1 { px.h - lie.high } else { (px.h - lie.high) / 2.0 }))?;
        let least = (if lie.kind == 1 { 2.0 } else { 1.0 }) * k / lie.high.max(1.0);
        match lie.kind {
            1 => {
                for (i, l) in self.levels.iter().enumerate() {
                    v.bar(i, l.max(least), 0.55 + 0.45 * l);
                }
            }
            2 => {
                let whole = whole.map_or(&self.envelope[..], |w| &w[..]);
                for i in 0..lie.many {
                    let (from, to) = (i * HISTORY / lie.many, (i + 1) * HISTORY / lie.many);
                    let l = whole[from..to.max(from + 1)].iter().fold(0f32, |m, v| m.max(*v));
                    v.bar(i, if l > 1e-4 { l.max(least) } else { 0.0 }, if (i as f32 / lie.many as f32) < done { 1.0 } else { 0.52 });
                }
            }
            _ => {
                let (now, many) = (self.tick.max(0), lie.many as i64);
                // From the beginning, after a jump, or before the numbers get too large to be exact.
                let anew = fresh || now < v.last || now - v.last >= many || now - v.base > 6000;
                if anew {
                    v.base = now - many;
                    v.set.fill((-1.0, -1.0));
                }
                let first = if anew { now - many + 1 } else { v.last };
                for t in (now - many + 1)..=now {
                    // Who moves on gets a little paler; not all of them at every moment.
                    if t < first && (t + now) % 6 != 0 {
                        continue;
                    }
                    let i = t.rem_euclid(many) as usize;
                    if t > v.last || anew {
                        v.bars[i].SetOffset(flat((t - v.base) as f32 * lie.pitch, 0.0))?;
                    }
                    let l = self.envelope[(HISTORY as i64 - 1 - (now - t)) as usize];
                    let strong = 0.45 + 0.55 * (t - now + many) as f32 / many as f32;
                    v.bar(i, if l > 1e-4 { l.max(least) } else { 0.0 }, strong);
                }
                v.last = now;
                let part = (time * 48.0 - now as f64).clamp(0.0, 1.0) as f32;
                let off = px.w - ((now - v.base) as f32 + part) * lie.pitch;
                v.roll.SetOffset(flat(off, (px.h - lie.high) / 2.0))?;
            }
        }
        for (i, (bar, peak)) in v.sides.iter().zip(&self.peaks).enumerate() {
            let wide = w.w - 20.0;
            bar.paint((wide, 8.0, k), p.accent, 0, |g| self.meter(g, rect(0.0, 0.0, wide, 8.0), 1.0, p.accent));
            bar.layer.visual.SetOffset(flat(((w.x + 20.0) * k).round(), ((w.bottom() + 9.0 + i as f32 * 15.0) * k).round()))?;
            let part = if self.playing { (1.0 + 20.0 * peak.max(1e-5).log10() / 48.0).clamp(0.0, 1.0) } else { 0.0 };
            bar.show(part, wide * k);
        }
        Ok(())
    }
    /// The bars beside the song that is on, which move with it.
    pub(super) fn draw_bars(&self) {
        let _ = self.bars.visual.SetIsVisible(self.beat.get().is_some());
        let (Some((x, y)), Some(v)) = (self.beat.get(), &self.wave) else { return };
        let (k, (p, _)) = (self.scale(), self.tone());
        let anew = v.beaten.replace(Some((k, p.accent))) != Some((k, p.accent));
        for (i, b) in v.beat.iter().enumerate() {
            if anew || !b.lasts() {
                let _ = b.paint(3.0, 20.0, k, |g| g.fill(rect(0.0, 0.0, 3.0, 20.0), 1.0, p.accent));
                let _ = b.visual.SetOffset(flat((i as f32 * 5.0 * k).round(), k.round()));
                let _ = b.visual.SetCenterPoint(flat(0.0, 10.0 * k));
            }
            let high = if self.playing { 0.16 + 0.84 * self.envelope[HISTORY - 1 - i * 3].min(1.0) } else { [0.4, 0.8, 0.55][i] };
            let _ = b.visual.SetScale(Vector3 { X: 1.0, Y: high, Z: 1.0 });
        }
        let _ = self.bars.place(at(x, y - 11.0, k));
    }
    /// Where the song is, on its line. `held`: how much larger the knob is.
    pub(super) fn put_knob(&self, l: &Places) {
        let Some(v) = &self.wave else { return };
        self.part.set(STRIP);
        let (part, bar) = self.seek_at(l);
        let (k, (p, _)) = (self.scale(), self.tone());
        let (goal, from) = (part * bar.w, strip_in(l, self.full));
        let part = (self.glide(Go::Seek, goal, goal, 60.0) / bar.w.max(1.0)).clamp(0.0, 1.0);
        let held = self.glide(Go::Press(Spot::Seek), (self.down == Some(Spot::Seek)) as u8 as f32, 0.0, 60.0);
        let size = 6.0 + 1.8 * self.warm(Spot::Seek).max(held);
        let (x, y) = (6.0 + (bar.w - 12.0) * part, bar.cy() - from.y);
        let hills = (self.hills_high() * 40.0) as u64;
        v.line.paint((bar.w, 24.0, k), p.accent, if hills > 0 { self.turn * 64 + hills } else { 0 }, |g| {
            self.draw_hills(g, rect(0.0, 0.0, bar.w, 24.0), p.accent.alpha(0.5));
            g.fill(rect(0.0, 10.0, bar.w, 4.0), 2.0, p.accent);
        });
        v.line.show(x / bar.w.max(1.0), bar.w * k);
        let _ = v.line.layer.visual.SetOffset(flat(((bar.x - from.x) * k).round(), ((y - 12.0) * k).round()));
        v.knob.paint((18.0, 18.0, k), p.accent, 0, |g| g.circle(9.0, 9.0, 7.8, p.accent));
        let knob = &v.knob.layer.visual;
        let _ = knob.SetCenterPoint(flat(9.0 * k, 9.0 * k));
        let _ = knob.SetScale(Vector3 { X: size / 7.8, Y: size / 7.8, Z: 1.0 });
        let _ = knob.SetOffset(flat((bar.x - from.x + x - 9.0) * k, (y - 9.0) * k));
    }
}
