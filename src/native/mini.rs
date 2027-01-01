//! The small player: a strip of glass above all windows with the cover, the line that is sung and three buttons.
//! Windows itself moves it, as if all of it but the buttons was a title bar.
use super::*;
use crate::desk;
use std::sync::{
    atomic::{AtomicBool as Flag, AtomicI32},
    Mutex,
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_EXCLUDED_FROM_PEEK, DWMWA_USE_HOSTBACKDROPBRUSH},
            Gdi::{CreateRoundRectRgn, ScreenToClient, SetWindowRgn},
        },
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::{
            Controls::WM_MOUSELEAVE,
            Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            WindowsAndMessaging::*,
        },
    },
    UI::Composition::{Desktop::DesktopWindowTarget, *},
};

const CLASS: PCWSTR = w!("RustyMusicMini");
const SIZE: (f32, f32) = (376.0, 76.0);
const ROUND: f32 = 20.0;
/// What can be pressed: the window of the player, the three buttons, and away with it.
const SPOTS: [Rect; 5] = [
    Rect { x: 10.0, y: 10.0, w: 56.0, h: 56.0 },
    Rect { x: 238.0, y: 21.0, w: 34.0, h: 34.0 },
    Rect { x: 275.0, y: 18.0, w: 40.0, h: 40.0 },
    Rect { x: 318.0, y: 21.0, w: 34.0, h: 34.0 },
    Rect { x: 352.0, y: 4.0, w: 20.0, h: 20.0 },
];
const PLAY: usize = 2;
const SHUT: usize = 4;

static PLAYER: Mutex<Option<EventLoopProxy<Action>>> = Mutex::new(None);
/// A hundred times how many pixels a unit has.
static SCALE: AtomicI32 = AtomicI32::new(100);
static INSIDE: Flag = Flag::new(false);
static OVER: AtomicI32 = AtomicI32::new(-1);
static DOWN: AtomicI32 = AtomicI32::new(-1);

#[derive(Debug, Clone, Copy)]
pub enum Touch {
    /// The pointer is somewhere else on it, or something is pressed.
    Look,
    Click(usize),
    Open,
    Moved,
}
fn tell(what: Touch) {
    if let Some(p) = PLAYER.lock().ok().as_deref().and_then(Option::as_ref) {
        let _ = p.send_event(Action::Mini(what));
    }
}
fn at(x: i32, y: i32) -> i32 {
    let k = SCALE.load(Relaxed) as f32 / 100.0;
    SPOTS.iter().position(|r| r.contains(x as f32 / k, y as f32 / k)).map_or(-1, |i| i as i32)
}
fn of(l: LPARAM) -> (i32, i32) {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}
extern "system" fn felt(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_NCHITTEST => {
                let mut p = POINT { x: of(l).0, y: of(l).1 };
                let _ = ScreenToClient(h, &mut p);
                return LRESULT(if at(p.x, p.y) < 0 { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_MOUSEMOVE => {
                if !INSIDE.swap(true, Relaxed) {
                    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                }
                let over = at(of(l).0, of(l).1);
                if OVER.swap(over, Relaxed) != over {
                    tell(Touch::Look);
                }
            }
            WM_MOUSELEAVE => {
                INSIDE.store(false, Relaxed);
                OVER.store(-1, Relaxed);
                DOWN.store(-1, Relaxed);
                tell(Touch::Look);
            }
            WM_LBUTTONDOWN => {
                DOWN.store(at(of(l).0, of(l).1), Relaxed);
                tell(Touch::Look);
            }
            WM_LBUTTONUP => {
                let (down, up) = (DOWN.swap(-1, Relaxed), at(of(l).0, of(l).1));
                tell(if down >= 0 && down == up { Touch::Click(up as usize) } else { Touch::Look });
            }
            WM_NCLBUTTONDBLCLK => tell(Touch::Open),
            WM_EXITSIZEMOVE => tell(Touch::Moved),
            _ => return DefWindowProcW(h, m, w, l),
        }
    }
    LRESULT(0)
}

/// All that its picture depends on: the song, whether it plays, what is pointed at and pressed, its colours, and
/// whether the cover is here.
type Painted = (u64, bool, i32, i32, Palette, bool);

pub(super) struct Mini {
    window: HWND,
    scale: f32,
    root: ContainerVisual,
    plates: [SpriteVisual; 2],
    shape: CompositionRoundedRectangleGeometry,
    rim: ShapeVisual,
    all: Layer,
    line: Layer,
    way: SpriteVisual,
    painted: Option<Painted>,
    /// The second line, and how far the song is, in pixels.
    says: Option<String>,
    far: f32,
    shown: bool,
    _target: DesktopWindowTarget,
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn paint(c: Color) -> windows::UI::Color {
    let of = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: of(c.a), R: of(c.r), G: of(c.g), B: of(c.b) }
}
impl Mini {
    fn new(gfx: &Rc<Gfx>, player: EventLoopProxy<Action>) -> Win<Mini> {
        *PLAYER.lock().unwrap() = Some(player);
        let window = unsafe {
            let module = GetModuleHandleW(None)?;
            // The second time it is there already.
            RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(felt), hInstance: module.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: CLASS, ..Default::default() });
            let how = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            CreateWindowExW(how, CLASS, w!("Rusty Music mini player"), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None)?
        };
        let set = |what, to: u32| unsafe { DwmSetWindowAttribute(window, what, &to as *const _ as _, 4) };
        let _ = set(DWMWA_EXCLUDED_FROM_PEEK, 1);
        let _ = set(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        let frosted = set(DWMWA_USE_HOSTBACKDROPBRUSH, 1).is_ok();
        let made = Mini::fill(gfx, window, frosted);
        if made.is_err() {
            let _ = unsafe { DestroyWindow(window) };
        }
        made
    }
    fn fill(gfx: &Rc<Gfx>, window: HWND, frosted: bool) -> Win<Mini> {
        let c = gfx.compositor.clone();
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        let plate = || -> Win<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
            Ok(v)
        };
        let plates = [plate()?, plate()?];
        if frosted {
            plates[0].SetBrush(&c.CreateHostBackdropBrush()?)?;
        }
        let rim = c.CreateShapeVisual()?;
        let edge = c.CreateSpriteShapeWithGeometry(&shape)?;
        edge.SetStrokeBrush(&c.CreateColorBrushWithColor(paint(Color::WHITE.alpha(0.24)))?)?;
        edge.SetStrokeThickness(1.2)?;
        rim.Shapes()?.Append(&edge)?;
        let (all, line, way) = (gfx.layer()?, gfx.layer()?, c.CreateSpriteVisual()?);
        // The way the song has gone is cut where the glass is round.
        let inner = c.CreateContainerVisual()?;
        inner.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        inner.Children()?.InsertAtTop(&way)?;
        let on = root.Children()?;
        for v in [plates[0].cast::<Visual>()?, plates[1].cast()?, inner.cast()?, all.visual.cast()?, line.visual.cast()?, rim.cast()?] {
            on.InsertAtTop(&v)?;
        }
        Ok(Mini { window, scale: 0.0, root, plates, shape, rim, all, line, way, painted: None, says: None, far: -1.0, shown: false, _target: target })
    }
    fn resize(&mut self, scale: f32) -> Win<()> {
        self.scale = scale;
        SCALE.store((scale * 100.0) as i32, Relaxed);
        let size = v2(SIZE.0 * scale, SIZE.1 * scale);
        self.root.SetSize(size)?;
        for p in &self.plates {
            p.SetSize(size)?;
        }
        self.rim.SetSize(size)?;
        self.shape.SetOffset(v2(1.0, 1.0))?;
        self.shape.SetSize(v2(size.X - 2.0, size.Y - 2.0))?;
        self.shape.SetCornerRadius(v2(ROUND * scale, ROUND * scale))?;
        let round = (ROUND * 2.0 * scale) as i32;
        unsafe { SetWindowRgn(self.window, Some(CreateRoundRectRgn(0, 0, size.X as i32 + 1, size.Y as i32 + 1, round, round)), true) };
        (self.painted, self.says, self.far) = (None, None, -1.0);
        Ok(())
    }
}
impl Drop for Mini {
    fn drop(&mut self) {
        OVER.store(-1, Relaxed);
        INSIDE.store(false, Relaxed);
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

impl Player {
    pub(super) fn wants_mini(&self) -> bool {
        self.prefs.on("mini", false) && self.track().is_some()
    }
    /// It is there as long as it is switched on, but not over a film or a game.
    pub(super) fn look_mini(&mut self) {
        if !self.wants_mini() {
            self.mini = None;
            return;
        }
        if self.mini.is_none() {
            match Mini::new(&self.gfx, self.proxy.clone()) {
                Ok(m) => self.mini = Some(m),
                Err(e) => {
                    eprintln!("No small player {e}");
                    return self.prefs.set("mini", false);
                }
            }
        }
        let place = self.put_at("miniAt");
        let Some(m) = &mut self.mini else { return };
        let (area, scale) = desk::screen(place);
        let scale = scale as f32;
        if scale != m.scale {
            let _ = m.resize(scale);
        }
        let (w, h) = ((SIZE.0 * scale) as i32, (SIZE.1 * scale) as i32);
        let edge = (16.0 * scale) as i32;
        let (x, y) = place.unwrap_or((area.right - w - edge, area.bottom - h - edge));
        let (x, y) = (x.clamp(area.left, (area.right - w).max(area.left)), y.clamp(area.top, (area.bottom - h).max(area.top)));
        let seen = !desk::film();
        let fresh = seen && !m.shown;
        let mut now = RECT::default();
        let _ = unsafe { GetWindowRect(m.window, &mut now) };
        if fresh || seen && (now.left, now.top, now.right - now.left) != (x, y, w) {
            // One that is tried out covers nothing.
            let above = if quest::quiet() { HWND_BOTTOM } else { HWND_TOPMOST };
            let _ = unsafe { SetWindowPos(m.window, Some(above), x, y, w, h, SWP_NOACTIVATE) };
        }
        if seen != m.shown {
            m.shown = seen;
            let _ = unsafe { ShowWindow(m.window, if seen { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        }
        let root = m.root.clone();
        self.run_mini();
        if fresh {
            if let Ok(v) = root.cast::<Visual>() {
                self.fade(&v, Some(0.0), 1.0, 320);
            }
        }
    }
    pub(super) fn mini_changed(&mut self) {
        self.look_at = Instant::now();
    }
    pub(super) fn touch_mini(&mut self, what: Touch) {
        match what {
            Touch::Look => (),
            Touch::Open | Touch::Click(0) => self.show(),
            Touch::Click(1) => self.next(-1, false, None),
            Touch::Click(PLAY) => self.act(Spot::Play),
            Touch::Click(3) => self.next(1, false, None),
            Touch::Click(_) => {
                self.prefs.set("mini", false);
                self.fresh = true;
                return self.look_mini();
            }
            Touch::Moved => {
                let mut r = RECT::default();
                if self.mini.as_ref().is_some_and(|m| unsafe { GetWindowRect(m.window, &mut r) }.is_ok()) {
                    self.keep_at("miniAt", Some((r.left, r.top)));
                    self.look_at = Instant::now();
                }
            }
        }
        self.run_mini();
    }
    /// The line that is sung, or who sings.
    fn mini_line(&self) -> String {
        let time = self.sound.at().0 - self.late + 0.3;
        if let Sheet::Timed(all) = &self.sheet {
            if let Some(v) = all.iter().rfind(|v| v.at <= time).filter(|v| !v.words.is_empty()) {
                return v.words.iter().map(|w| &w.0[..]).collect::<Vec<_>>().join(" ");
            }
        }
        self.track().map(|t| t.artist.clone()).unwrap_or_default()
    }
    /// Paint what has changed.
    pub(super) fn run_mini(&mut self) {
        if self.mini.as_ref().is_none_or(|m| !m.shown || m.scale == 0.0) {
            return;
        }
        let Some((path, title)) = self.track().map(|t| (t.path.clone(), t.title.clone())) else { return };
        let cover = self.picture(&path, 256);
        let (says, p) = (self.mini_line(), self.palette);
        let (at, length) = self.sound.at();
        let Some(mut m) = self.mini.take() else { return };
        let (over, down) = (OVER.load(Relaxed), DOWN.load(Relaxed));
        let key = (self.turn, self.playing, over, down, p, cover.is_some());
        let k = m.scale;
        if m.painted.as_ref() != Some(&key) {
            let solid = p.solid.alpha(if self.glass.frosted { 0.72 } else { 0.98 });
            let brush = |c: Color| self.gfx.compositor.CreateColorBrushWithColor(paint(c));
            let _ = brush(solid).and_then(|b| m.plates[1].SetBrush(&b)).and_then(|()| brush(p.accent)).and_then(|b| m.way.SetBrush(&b));
            let playing = self.playing;
            let done = m.all.paint(SIZE.0, SIZE.1, k, |g| {
                let pic = SPOTS[0];
                g.fill(pic, 11.0, p.track);
                match &cover {
                    Some(b) => g.image(b, pic, 11.0, 1.0),
                    None => g.icon("music", pic.center(22.0, 22.0), p.dim, false),
                }
                if over == 0 {
                    g.fill(pic, 11.0, Color::BLACK.alpha(0.35));
                    g.icon("openTop", pic.center(22.0, 22.0), Color::WHITE, false);
                }
                g.text(&title, rect(78.0, 16.0, 154.0, 21.0), style(14.5, 600, p.text));
                for (i, icon) in [(1, "prev"), (PLAY, if playing { "pause" } else { "play" }), (3, "next")] {
                    let (r, on) = (SPOTS[i], over == i as i32);
                    let size = if down == i as i32 { 0.9 } else { 1.0 };
                    if i == PLAY {
                        g.circle(r.cx(), r.cy(), 20.0 * size, p.accent.alpha(if on { 0.88 } else { 1.0 }));
                    } else if on {
                        g.circle(r.cx(), r.cy(), 17.0 * size, p.text.alpha(0.1));
                    }
                    g.icon(icon, r.center(17.0 * size, 17.0 * size), if i == PLAY { p.on_accent } else { p.text }, true);
                }
                let r = SPOTS[SHUT];
                g.icon("remove", r.center(11.0, 11.0), p.text.alpha(if over == SHUT as i32 { 1.0 } else { 0.4 }), false);
            });
            if let Err(e) = done {
                eprintln!("Cannot draw the small player {e}");
            }
            m.painted = Some(key);
            m.says = None;
        }
        if m.says.as_ref() != Some(&says) {
            let sung = says != self.track().map_or("", |t| &t.artist[..]);
            let _ = m.line.paint(156.0, 22.0, k, |g| g.text(&says, rect(0.0, 0.0, 154.0, 22.0), if sung { style(13.5, 600, p.accent) } else { style(13.0, 400, p.dim) }));
            let _ = m.line.place(super::at(78.0, 38.0, k));
            if let Ok(v) = m.line.visual.cast::<Visual>() {
                self.fade(&v, Some(0.0), 1.0, 240);
            }
            m.says = Some(says);
        }
        let far = (SIZE.0 * k * if length > 0.0 { (at / length) as f32 } else { 0.0 }).round();
        if far != m.far {
            m.far = far;
            let high = 2.5 * k;
            let _ = m.way.SetSize(v2(far, high)).and_then(|()| m.way.SetOffset(Vector3 { X: 0.0, Y: SIZE.1 * k - high, Z: 0.0 }));
        }
        self.mini = Some(m);
    }
}
