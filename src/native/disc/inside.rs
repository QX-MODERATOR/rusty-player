//! The same record in the window of the player, large, where the cover is otherwise. It is drawn only while somebody
//! sees it.
use super::*;
use windows::UI::Composition::CompositionRoundedRectangleGeometry;

/// So many units have to fit into the height: the record, the foot of its arm, and some air.
const TALL: f32 = 152.0;
/// The arm stands higher than the record.
const DOWN: f32 = 6.0;
/// The largest picture in pixels. Beyond, Windows makes it larger, which nobody sees in what is so soft.
const MOST: f32 = 1100.0;

type Wears = (Option<Rc<Vec<f32>>>, Option<Rc<Bitmap>>);
pub(in crate::native) struct Inside {
    stage: Stage,
    /// Cut to its place, and in it what is as large as the place wants it.
    all: ContainerVisual,
    hub: ContainerVisual,
    shape: CompositionRoundedRectangleGeometry,
    place: (Rect, f32),
    /// The place is still changing; the picture gets its size when that is over.
    sizes: Option<Instant>,
    song: Option<PathBuf>,
    /// The grooves and the cover it wears.
    wears: Wears,
    accent: Color,
    colours: Vec<[f32; 3]>,
    beat: Beat,
    warm: [f32; 5],
    spin: Spin,
    playing: bool,
    calm: bool,
    seen: bool,
    frame: Instant,
}
impl Inside {
    fn new(gfx: &Gfx, above: &Visual, deck: &ContainerVisual) -> Win<Inside> {
        let c = &gfx.compositor;
        let (all, hub, shape) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateRoundedRectangleGeometry()?);
        let stage = Stage::new(gfx, 1.0, REST)?;
        all.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        hub.Children()?.InsertAtTop(&stage.light)?;
        hub.Children()?.InsertAtTop(&stage.solid)?;
        all.Children()?.InsertAtTop(&hub)?;
        all.SetOpacity(0.0)?;
        deck.Children()?.InsertAbove(&all, above)?;
        let now = Instant::now();
        Ok(Inside {
            stage,
            all,
            hub,
            shape,
            place: (rect(0.0, 0.0, 0.0, 0.0), 0.0),
            sizes: None,
            song: None,
            wears: (None, None),
            accent: Color::WHITE,
            colours: vec![],
            beat: Beat::new(),
            warm: [0.0; 5],
            spin: Spin { since: now, from: 0.0, speed: 0.0, to: 0.0 },
            playing: false,
            calm: false,
            seen: false,
            frame: now,
        })
    }
    /// Pixels in a unit.
    fn unit(&self) -> f32 {
        (self.place.0.h / TALL * self.place.1).max(0.1)
    }
    fn put(&mut self, a: Rect, k: f32) -> Win<()> {
        if self.place != (a, k) {
            let first = self.place.1 == 0.0;
            let high = self.unit();
            self.place = (a, k);
            if first {
                self.stage.resize(self.unit().min(MOST / LIGHT))?;
            } else if high != self.unit() {
                self.sizes = Some(Instant::now() + Duration::from_millis(180));
            }
            let size = Vector2 { X: (a.w * k).round(), Y: (a.h * k).round() };
            self.all.SetSize(size)?;
            self.shape.SetSize(size)?;
            self.shape.SetCornerRadius(Vector2 { X: 14.0 * k, Y: 14.0 * k })?;
            self.all.SetOffset(Vector3 { X: (a.x * k).round(), Y: (a.y * k).round(), Z: 0.0 })?;
        } else if self.sizes.is_some_and(|t| t <= Instant::now()) {
            self.sizes = None;
            self.stage.resize(self.unit().min(MOST / LIGHT))?;
        } else {
            return Ok(());
        }
        let (unit, more) = (self.unit(), self.unit() / self.stage.scale());
        self.hub.SetScale(Vector3 { X: more, Y: more, Z: 1.0 })?;
        let at = |middle: f32| (middle * k - LIGHT / 2.0 * unit).round();
        self.hub.SetOffset(Vector3 { X: at(a.w / 2.0), Y: at(a.h / 2.0) + (DOWN * unit).round(), Z: 0.0 })
    }
    /// Where a point of the window is, in units from the middle of the record.
    fn middle_to(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (a, by) = (self.place.0, TALL / self.place.0.h.max(1.0));
        ((x - a.cx()) * by, (y - a.cy()) * by - DOWN)
    }
    /// What can be touched: the record with its arm.
    pub(in crate::native) fn touched(&self) -> Rect {
        let (a, u) = (self.place.0, self.place.0.h / TALL);
        rect(a.cx() - 62.0 * u, a.cy() + (DOWN - 72.0) * u, 136.0 * u, 132.0 * u)
    }
    pub(in crate::native) fn lives(&self) -> bool {
        let still = self.calm || !self.playing && self.spin.at(Instant::now()).1.abs() < 1e-6 && self.warm.iter().all(|h| *h < 0.004);
        self.seen && self.song.is_some() && (self.stage.moves || !still)
    }
    pub(in crate::native) fn due(&self) -> Option<Instant> {
        self.sizes
    }
    fn draw(&mut self, arm: f32) -> Win<()> {
        let now = Instant::now();
        if !self.lives() {
            return Ok(());
        }
        let time = std::mem::replace(&mut self.frame, now).elapsed().as_secs_f32().min(0.1);
        for (w, h) in self.warm.iter_mut().zip(self.beat.heat) {
            let to = if self.playing && !self.calm { h } else { 0.0 };
            *w += (to - *w) * (1.0 - (-time / if self.playing { 0.03 } else { 0.25 }).exp());
        }
        self.stage.draw(&Look {
            spin: self.spin.at(now).0.rem_euclid(360.0) as f32,
            arm,
            led: false,
            lifted: false,
            playing: self.playing,
            calm: self.calm,
            away: [false; 3],
            accent: self.accent,
            heat: &self.warm,
            colours: &self.colours,
        })
    }
}

impl Player {
    /// Whether the record has the place of the cover, or of the picture of the sound.
    pub(in crate::native) fn vinyl(&self) -> bool {
        let web = self.track().is_some_and(|t| web::of(&t.path).is_some());
        self.prefs.on("vinyl", true) && !self.no_vinyl && !self.filmed() && (web || self.on_vinyl)
    }
    /// Whether the large record is there now.
    pub(in crate::native) fn large_record(&self) -> bool {
        self.vinyl() && self.now.is_some() && !self.lyrics_on() && !self.full && self.places().scope.h >= 90.0
    }
    /// Bring it up to date, and draw its next picture if it is time.
    pub(in crate::native) fn run_vinyl(&mut self, ripe: bool) {
        let (l, k) = (self.places(), self.scale());
        if !self.large_record() {
            // It takes some memory, which others may have once it is out of use.
            if let Some(i) = &mut self.inside {
                if std::mem::take(&mut i.seen) {
                    i.frame = Instant::now();
                    if let Ok(v) = i.all.cast::<Visual>() {
                        self.fade(&v, None, 0.0, 260);
                    }
                } else if i.frame.elapsed().as_secs() >= 20 {
                    if let Some(i) = self.inside.take() {
                        let _ = self.deck.Children().and_then(|c| c.Remove(&i.all));
                    }
                }
            }
            return;
        }
        if self.inside.is_none() {
            if !self.sight || self.window.is_minimized() || self.covered() || !ready(&self.proxy) {
                return;
            }
            let made = self.layers[SCOPE].visual.cast::<Visual>().and_then(|above| Inside::new(&self.gfx, &above, &self.deck));
            match made {
                Ok(i) => self.inside = Some(i),
                Err(e) => return self.vinyl_fell(e),
            }
            self.dirty = true;
        }
        let Some(mut i) = self.inside.take() else { return };
        let done = self.keep_vinyl(&mut i, l.scope, k, ripe);
        self.inside = Some(i);
        if let Err(e) = done {
            self.vinyl_fell(e);
        }
    }
    pub(in crate::native) fn lose_vinyl(&mut self) {
        if let Some(i) = self.inside.take() {
            let _ = self.deck.Children().and_then(|c| c.Remove(&i.all));
        }
    }
    fn vinyl_fell(&mut self, e: windows::core::Error) {
        eprintln!("The record in the window fell {e}");
        lose();
        if let Some(i) = self.inside.take() {
            let _ = self.deck.Children().and_then(|c| c.Remove(&i.all));
            // Once more, unless it only just began.
            self.no_vinyl = i.stage.fresh();
        } else {
            self.no_vinyl = true;
        }
        self.dirty = true;
    }
    fn keep_vinyl(&mut self, i: &mut Inside, a: Rect, k: f32, ripe: bool) -> Win<()> {
        i.put(a, k)?;
        if !std::mem::replace(&mut i.seen, true) {
            i.stage.moves = true;
            i.frame = Instant::now();
            self.fade(&i.all.cast::<Visual>()?, None, 1.0, 420);
        }
        // Nobody looks, so nothing has to be done.
        if !self.sight || self.window.is_minimized() || self.covered() {
            return Ok(());
        }
        let Some(path) = self.track().map(|t| t.path.clone()) else { return Ok(()) };
        let (now, calm, playing) = (Instant::now(), self.prefs.on("calm", false), self.playing && self.ready);
        let cover = self.picture(&path, 480);
        let waits = cover.is_none() && self.asked.contains(&(path.clone(), 480));
        let wears: Wears = (self.grooves.clone(), cover.clone());
        let same = i.wears.0.as_ref().map(Rc::as_ptr) == wears.0.as_ref().map(Rc::as_ptr) && i.wears.1.as_ref().map(Rc::as_ptr) == wears.1.as_ref().map(Rc::as_ptr);
        let other = i.song.as_ref() != Some(&path);
        // It comes with its cover, and not before it.
        if other && !waits || !other && (!same && !waits || i.accent != self.palette.accent) {
            if other {
                i.stage.change(None, calm || i.song.is_none());
                i.spin = Spin { since: now, from: 0.0, speed: 0.0, to: 0.0 };
                i.song = Some(path);
            }
            (i.wears, i.accent) = (wears, self.palette.accent);
            i.colours = colours(cover.as_deref(), i.accent);
            let shape = self.grooves.as_ref().map(|g| shape_of(g));
            i.stage.dress(&cut(i.stage.scale() * 1.3, shape.as_deref()), cover.as_deref(), vec![]);
        }
        if (i.playing, i.calm) != (playing, calm) {
            (i.playing, i.calm, i.stage.moves) = (playing, calm, true);
        }
        let to = (playing && !calm) as u8 as f64;
        if i.spin.to != to {
            let (at, speed) = i.spin.at(now);
            i.spin = Spin { since: now, from: at.rem_euclid(360.0), speed, to };
        }
        if playing && !calm {
            i.beat.hear(&self.levels);
        }
        let (x, y) = i.middle_to(self.pointer);
        if self.pointer.0 >= 0.0 {
            i.stage.point(x, y);
        } else {
            i.stage.point(9e3, 0.0);
        }
        let (at, length) = self.sound.at();
        let arm = if playing { angle_at(if length > 1.0 { (at / length) as f32 } else { 0.0 }) } else { REST };
        if ripe {
            i.draw(arm)?;
        }
        Ok(())
    }
}
