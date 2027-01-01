//! How things get from one place to another. Whole layers are moved by Windows, which paints nothing again.
//! What changes inside of a layer glides: each time it is painted it has come a little closer, and only the
//! part of the window it belongs to is painted, once for every picture of the screen.
use super::*;

/// The parts of the window; each is a layer of its own.
pub(super) const BACK: usize = 0;
pub(super) const HEAD: usize = 1;
pub(super) const SONG: usize = 2;
pub(super) const SCOPE: usize = 3;
pub(super) const WAVE: usize = 4;
pub(super) const WORDS: usize = 5;
pub(super) const NAME: usize = 6;
pub(super) const STRIP: usize = 7;
pub(super) const LIST: usize = 8;
pub(super) const ROWS: usize = 9;
pub(super) const NEXT: usize = 10;
pub(super) const PARTS: usize = 11;
/// The cards count as one more.
pub(super) const CARDS: usize = 15;
/// Dark and light melt into each other for so long.
const SHADE: Duration = Duration::from_millis(340);

/// What glides.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Go {
    /// The pointer is on it, it is pressed, it is switched on.
    Hot(Spot),
    Press(Spot),
    On(Spot),
    Knob(&'static str),
    Scroll,
    Leaf,
    /// The light behind the song that is on.
    Mark,
    Tab,
    Queue,
    Mode,
    Shelf,
    Sign,
    Seek,
    /// The loud parts of the song on its line.
    Hills,
    Loud,
    /// A slider of the equalizer.
    Band(usize),
    Glass(u8),
    Stage,
    /// While words are learned: something is heard, how often one was said, and that it is known.
    Hears,
    Dot(usize),
    Known(usize),
    /// Where a card is, and how far it is turned.
    Card(usize, u8),
}
pub(super) struct Glide {
    key: Go,
    now: f32,
    at: Instant,
}
/// A row of the queue on its way.
pub(super) struct Row {
    y: f32,
    at: Instant,
    round: u32,
    born: Option<Instant>,
    cover: Option<Instant>,
    bare: bool,
}
/// Fast at first, then slower.
fn soft(part: f32) -> f32 {
    1.0 - (1.0 - part.clamp(0.0, 1.0)).powi(3)
}
/// How much closer something comes within `ms`.
pub(super) fn nearer(ms: f32, pace: f32) -> f32 {
    1.0 - (-ms / pace).exp()
}
/// A pause does not count, or things would jump after it.
fn since(at: Instant) -> f32 {
    (at.elapsed().as_secs_f32() * 1000.0).min(34.0)
}
fn part(since: Instant, ms: f32) -> f32 {
    soft(since.elapsed().as_secs_f32() * 1000.0 / ms)
}

impl Player {
    /// Whether movement is wanted, and seen by anybody.
    pub(super) fn wake(&mut self) {
        self.live = self.sight && !self.prefs.on("calm", false) && self.window.is_visible() && !self.window.is_minimized();
    }
    fn stir(&self) {
        self.alive.set(self.alive.get() | 1 << self.part.get());
    }
    /// On the way to `goal`, in about three times `pace` thousandths of a second. It begins at `first`.
    pub(super) fn glide(&self, key: Go, goal: f32, first: f32, pace: f32) -> f32 {
        let mut all = self.glides.borrow_mut();
        let i = match all.iter().position(|g| g.key == key) {
            Some(i) => i,
            None if first == goal && matches!(key, Go::Hot(_) | Go::Press(_)) => return goal,
            None => {
                all.push(Glide { key, now: first, at: Instant::now() });
                all.len() - 1
            }
        };
        let g = &mut all[i];
        if key == Go::Seek && (goal - g.now).abs() < 3.0 {
            // The song itself moves it.
            g.now = goal;
        }
        g.now += (goal - g.now) * nearer(since(g.at), pace);
        g.at = Instant::now();
        let near = if matches!(key, Go::Scroll | Go::Leaf | Go::Mark | Go::Card(..) | Go::Seek) { 0.25 } else { 0.005 };
        if !self.live || (goal - g.now).abs() < near {
            g.now = goal;
            if goal == 0.0 && matches!(key, Go::Hot(_) | Go::Press(_)) {
                all.swap_remove(i);
            }
            return goal;
        }
        self.stir();
        g.now
    }
    /// Put it somewhere at once.
    pub(super) fn snap(&self, key: Go, to: f32) {
        let mut all = self.glides.borrow_mut();
        match all.iter_mut().find(|g| g.key == key) {
            Some(g) => g.now = to,
            None => all.push(Glide { key, now: to, at: Instant::now() }),
        }
    }
    pub(super) fn forget(&self, which: impl Fn(Go) -> bool) {
        self.glides.borrow_mut().retain(|g| !which(g.key));
    }
    /// How much of the light of the pointer lies on it.
    pub(super) fn warm(&self, s: Spot) -> f32 {
        self.glide(Go::Hot(s), (self.over == Some(s)) as u8 as f32, 0.0, 48.0)
    }
    /// How large it is: a little smaller while it is pressed.
    pub(super) fn size_of(&self, s: Spot) -> f32 {
        1.0 - 0.12 * self.glide(Go::Press(s), (self.down == Some(s)) as u8 as f32, 0.0, 60.0)
    }
    pub(super) fn lit(&self, s: Spot, on: bool) -> f32 {
        let goal = on as u8 as f32;
        self.glide(Go::On(s), goal, goal, 65.0)
    }
    /// Paint the parts again that have this on them.
    pub(super) fn touch(&self, s: Option<Spot>) {
        let Some(s) = s else { return };
        for (i, all) in self.spots.iter().enumerate() {
            if all.iter().any(|a| a.1 == s) {
                self.again(1 << i);
            }
        }
    }
    pub(super) fn again(&self, parts: u16) {
        self.parts.set(self.parts.get() | parts);
    }
    /// Whether something is still moving that has to be painted.
    pub(super) fn restless(&self) -> bool {
        self.dirty || self.moving.get() || self.parts.get() | self.alive.get() != 0 || self.shade.is_some()
    }

    /// Where row `n` is now, how much of it is there, and how much of its cover.
    pub(super) fn row_at(&self, path: &Path, n: usize, nth: usize, cover: bool) -> (f32, f32, f32) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        path.hash(&mut h);
        let (goal, now, round) = (n as f32 * ROW, Instant::now(), self.round.get());
        let mut all = self.rows.borrow_mut();
        let known = all.remove(&h.finish()).filter(|r| self.live && r.round + 1 >= round);
        let mut r = known.unwrap_or_else(|| {
            // Those that come with a new list come one after the other.
            let new = self.live && self.rows_at.elapsed().as_millis() < 300;
            Row { y: goal, at: now, round, born: new.then(|| now + Duration::from_millis(nth.min(9) as u64 * 26)), cover: None, bare: !cover }
        });
        r.y += (goal - r.y) * nearer(since(r.at), 62.0);
        if (goal - r.y).abs() < 0.25 {
            r.y = goal;
        }
        if cover && r.bare {
            (r.bare, r.cover) = (false, Some(now));
        }
        (r.at, r.round) = (now, round);
        let there = r.born.map_or(1.0, |b| if b > now { 0.0 } else { part(b, 280.0) });
        let shown = if r.bare { 0.0 } else { r.cover.map_or(1.0, |c| part(c, 320.0)) };
        if self.live && (r.y != goal || there < 1.0 || shown < 1.0 && !r.bare) {
            self.stir();
        }
        let out = (r.y, there, shown);
        all.insert(h.finish(), r);
        out
    }
    /// The rows that were not painted this time are forgotten.
    pub(super) fn next_round(&self) {
        let round = self.round.get();
        self.rows.borrow_mut().retain(|_, r| r.round == round);
        self.round.set(round + 1);
    }

    /// The colours of this moment, and how dark it is.
    pub(super) fn tone(&self) -> (Palette, f32) {
        if self.karaoke() {
            // The whole screen is dark, whatever the window is.
            return (Palette::new(true, self.hue(), 0.62), 1.0);
        }
        let dark = self.dark as u8 as f32;
        let Some((old, was, at)) = &self.shade else { return (self.palette, dark) };
        let k = part(*at, SHADE.as_millis() as f32);
        (old.mix(self.palette, k), was + (dark - was) * k)
    }
    pub(super) fn shaded(&mut self) {
        self.shade = self.shade.take().filter(|s| self.live && s.2.elapsed() < SHADE);
    }

    // What Windows moves.
    fn ease(&self) -> Win<CompositionEasingFunction> {
        self.gfx.compositor.CreateCubicBezierEasingFunction(Vector2 { X: 0.22, Y: 1.0 }, Vector2 { X: 0.36, Y: 1.0 })?.cast()
    }
    pub(super) fn fade(&self, v: &Visual, from: Option<f32>, to: f32, ms: i64) {
        let begin = || -> Win<()> {
            if !self.live {
                v.StopAnimation(h!("Opacity"))?;
                return v.SetOpacity(to);
            }
            let a = self.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            if let Some(f) = from {
                a.InsertKeyFrame(0.0, f)?;
            }
            a.InsertKeyFrame(1.0, to)?;
            a.SetDuration(TimeSpan { Duration: ms * 10_000 })?;
            v.StartAnimation(h!("Opacity"), &a)
        };
        if let Err(e) = begin() {
            eprintln!("Nothing fades {e}");
        }
    }
    fn way(&self, v: &Visual, what: &windows::core::HSTRING, from: Vector3, to: Vector3, ms: i64) -> Win<()> {
        let a = self.gfx.compositor.CreateVector3KeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, from)?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &self.ease()?)?;
        a.SetDuration(TimeSpan { Duration: ms * 10_000 })?;
        v.StartAnimation(what, &a)
    }
    /// From beside its place to its place, or away from it.
    pub(super) fn slide(&self, v: &Visual, place: Vector3, by: (f32, f32), away: bool, ms: i64) {
        if !self.live {
            return;
        }
        let k = self.scale();
        let far = Vector3 { X: place.X + by.0 * k, Y: place.Y + by.1 * k, Z: 0.0 };
        let (from, to) = if away { (place, far) } else { (far, place) };
        if let Err(e) = self.way(v, h!("Offset"), from, to, ms) {
            eprintln!("Nothing slides {e}");
        }
    }
    /// `size` is in pixels; it grows from its middle.
    pub(super) fn grow(&self, v: &Visual, size: (f32, f32), from: f32, to: f32, ms: i64) {
        let begin = || -> Win<()> {
            let all = |s: f32| Vector3 { X: s, Y: s, Z: 1.0 };
            v.SetCenterPoint(Vector3 { X: size.0 / 2.0, Y: size.1 / 2.0, Z: 0.0 })?;
            if !self.live {
                v.StopAnimation(h!("Scale"))?;
                return v.SetScale(all(to));
            }
            self.way(v, h!("Scale"), all(from), all(to), ms)
        };
        if let Err(e) = begin() {
            eprintln!("Nothing grows {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_comes_closer_and_never_too_far() {
        assert!(soft(0.0) == 0.0 && soft(1.0) == 1.0 && soft(2.0) == 1.0 && soft(0.3) > 0.3);
        // The same way in the same time, however often it is painted.
        let run = |ms: f32| (0..(200.0 / ms) as usize).fold(0.0, |v, _| v + (1.0 - v) * nearer(ms, 50.0));
        assert!((run(16.0) - run(8.0)).abs() < 0.02 && run(16.0) > 0.95 && run(4.0) < 1.0);
    }
}
