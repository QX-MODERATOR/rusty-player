//! The picture of a video. Windows plays it without its sound and puts it into the window itself; it follows
//! the sound, which the player makes as for any song.
use super::*;
use windows::{
    core::HSTRING,
    Foundation::TypedEventHandler,
    Media::{
        Core::MediaSource,
        Playback::{MediaPlaybackSession, MediaPlayer, MediaPlayerSurface},
    },
    Storage::StorageFile,
    UI::Composition::{CompositionRoundedRectangleGeometry, SpriteVisual},
};

/// In full screen the controls go when the pointer rests for so long.
const REST: Duration = Duration::from_millis(2500);

pub(super) struct Film {
    player: MediaPlayer,
    session: MediaPlaybackSession,
    _surface: MediaPlayerSurface,
    /// What is dark around it, and the picture.
    ground: SpriteVisual,
    picture: SpriteVisual,
    shape: CompositionRoundedRectangleGeometry,
    /// How wide it is for its height, once that is known.
    ratio: Option<f32>,
    on: bool,
    /// When it was put in step with the sound, and how fast it goes.
    set: Instant,
    rate: f64,
    size: (i32, i32),
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = self.player.Close();
        let _ = self.ground.Parent().and_then(|p| p.Children()?.Remove(&self.ground));
    }
}
pub(super) fn is_film(path: &Path) -> bool {
    web::of(path).is_none() && kind(path).is_some_and(|k| k.1.starts_with("video"))
}
impl Film {
    fn open(gfx: &Gfx, below: &ContainerVisual, path: &Path, proxy: EventLoopProxy<Action>) -> Win<Film> {
        let player = MediaPlayer::new()?;
        player.SetIsMuted(true)?;
        player.SetAutoPlay(false)?;
        // The player speaks to the media keys itself.
        player.CommandManager()?.SetIsEnabled(false)?;
        player.MediaOpened(&TypedEventHandler::new(move |_, _| {
            let _ = proxy.send_event(Action::Film);
            Ok(())
        }))?;
        let c = &gfx.compositor;
        let surface = player.GetSurface(c)?;
        let (ground, picture, shape) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateRoundedRectangleGeometry()?);
        ground.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 0, G: 0, B: 0 })?)?;
        ground.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        picture.SetBrush(&c.CreateSurfaceBrushWithSurface(&surface.CompositionSurface()?)?)?;
        ground.Children()?.InsertAtTop(&picture)?;
        ground.SetOpacity(0.0)?;
        below.Children()?.InsertAtTop(&ground)?;
        let (theirs, name) = (player.clone(), HSTRING::from(path.as_os_str()));
        thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let open = || theirs.SetSource(&MediaSource::CreateFromStorageFile(&StorageFile::GetFileFromPathAsync(&name)?.join()?)?);
            if let Err(e) = open() {
                eprintln!("No picture for a video {e}");
            }
        });
        let session = player.PlaybackSession()?;
        Ok(Film { player, session, _surface: surface, ground, picture, shape, ratio: None, on: false, set: Instant::now(), rate: 1.0, size: (0, 0) })
    }
    /// In the middle of `a`, as large as it can be. In pixels.
    fn place(&mut self, a: Rect, round: f32) -> Win<()> {
        // In full screen it is dark until the picture comes.
        let ratio = self.ratio.unwrap_or(1.0);
        let (w, h) = if a.w / a.h > ratio { (a.h * ratio, a.h) } else { (a.w, a.w / ratio) };
        self.ground.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        self.ground.SetSize(Vector2 { X: a.w, Y: a.h })?;
        self.shape.SetSize(Vector2 { X: a.w, Y: a.h })?;
        self.shape.SetCornerRadius(Vector2 { X: round, Y: round })?;
        self.picture.SetOffset(Vector3 { X: ((a.w - w) / 2.0).round(), Y: ((a.h - h) / 2.0).round(), Z: 0.0 })?;
        self.picture.SetSize(Vector2 { X: w, Y: h })?;
        let size = (w.round().max(1.0) as i32, h.round().max(1.0) as i32);
        if self.size != size {
            self.size = size;
            self.player.SetSurfaceSize(windows::Foundation::Size { Width: size.0 as f32, Height: size.1 as f32 })?;
        }
        Ok(())
    }
    /// Go on, stop, or catch up. `at` is where the sound is.
    fn follow(&mut self, at: f64, on: bool, speed: f64) -> Win<()> {
        if self.on != on {
            self.on = on;
            if on {
                self.player.Play()?;
            } else {
                self.player.Pause()?;
            }
        }
        // It needs a moment to get there.
        if self.set.elapsed() < Duration::from_millis(400) {
            return Ok(());
        }
        let late = at - self.session.Position()?.Duration as f64 / 1e7;
        if late.abs() > if on { 0.18 } else { 0.03 } {
            self.set = Instant::now();
            return self.session.SetPosition(TimeSpan { Duration: (at.max(0.0) * 1e7) as i64 });
        }
        let rate = speed * (1.0 + if late.abs() > 0.02 { late.clamp(-0.08, 0.08) } else { 0.0 });
        if on && (rate - self.rate).abs() > 0.01 {
            self.rate = rate;
            self.session.SetPlaybackRate(rate)?;
        }
        Ok(())
    }
}

impl Player {
    /// The picture of the song that is on now, if it is a video.
    pub(super) fn new_film(&mut self) {
        let sings = self.karaoke();
        self.film = self.track().filter(|t| is_film(&t.path)).and_then(|t| Film::open(&self.gfx, &self.stage, &t.path, self.proxy.clone()).map_err(|e| eprintln!("No picture for a video {e}")).ok());
        match &self.film {
            None if !sings => self.fill(false),
            // It is dark until the picture comes.
            Some(f) if self.full && !sings => drop(f.ground.SetOpacity(1.0)),
            _ => (),
        }
    }
    /// A video whose picture is known.
    pub(super) fn filmed(&self) -> bool {
        self.film.as_ref().is_some_and(|f| f.ratio.is_some())
    }
    /// Windows has opened it.
    pub(super) fn film_ready(&mut self) {
        let Some(f) = &mut self.film else { return };
        let size = f.session.NaturalVideoWidth().and_then(|w| Ok((w, f.session.NaturalVideoHeight()?)));
        // A file for videos may have nothing but sound.
        if let (None, Ok((w @ 1.., h @ 1..))) = (f.ratio, size) {
            f.ratio = Some(w as f32 / h as f32);
            let v = f.ground.cast::<Visual>();
            self.dirty = true;
            // The video takes the place of the words.
            let sang = std::mem::take(&mut self.chorus.on);
            if let Some(v) = v.ok().filter(|_| !self.full || sang) {
                self.fade(&v, Some(0.0), 1.0, 420);
            }
        }
    }
    pub(super) fn place_film(&mut self, a: Rect) {
        let (k, full) = (self.scale(), self.full);
        if let Some(f) = &mut self.film {
            if let Err(e) = f.place(rect((a.x * k).round(), (a.y * k).round(), (a.w * k).round(), (a.h * k).round()), if full { 0.0 } else { 14.0 * k }) {
                eprintln!("The video has no place {e}");
            }
        }
    }
    pub(super) fn run_film(&mut self) {
        if self.film.is_none() {
            if self.full {
                self.rest();
            }
            return;
        }
        let seen = self.sight && self.window.is_visible() && !self.window.is_minimized() && !(self.covered());
        let (at, on, speed) = (self.sound.at().0, self.playing && self.ready && seen, self.speed);
        if let Some(f) = self.film.as_mut().filter(|f| f.ratio.is_some()) {
            if let Err(e) = f.follow(at, on, speed) {
                eprintln!("The video does not follow {e}");
            }
        }
        if self.full {
            self.rest();
        }
    }
    /// All of the screen, or the window again.
    pub(super) fn fill(&mut self, full: bool) {
        if self.full == full || full && self.now.is_none() {
            return;
        }
        self.full = full;
        self.chorus.on = full && !self.filmed();
        (self.ground, self.chorus.ground) = (None, None);
        self.clear_sky();
        if !full {
            self.quiet_voice(false);
        } else if let Some(v) = self.layers[BACK].visual.cast::<Visual>().ok().filter(|_| self.chorus.on) {
            self.fade(&v, Some(0.0), 1.0, 420);
        }
        self.close_all();
        // A test does not take the whole screen.
        if !cfg!(debug_assertions) || std::env::var_os("RUSTY_SMALL").is_none() {
            self.window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
        }
        (self.moved, self.look_at) = (Instant::now(), Instant::now());
        self.dirty = true;
        self.draw_record();
        self.rest();
    }
    /// The controls go when nobody needs them.
    fn rest(&mut self) {
        let on = !self.full || !self.playing || self.down.is_some() || !self.cards.is_empty() || self.moved.elapsed() < REST;
        if on != self.controls {
            self.controls = on;
            self.window.set_cursor_visible(on);
            if let Ok(v) = self.layers[STRIP].visual.cast::<Visual>() {
                self.fade(&v, None, on as u8 as f32, if on { 140 } else { 420 });
            }
        }
    }
    /// The pointer moved, or something was pressed.
    pub(super) fn stirred(&mut self) {
        self.moved = Instant::now();
        self.rest();
    }
}
