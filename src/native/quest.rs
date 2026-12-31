//! The search on the desktop: a bar of glass that lies in the wallpaper, behind every window. A click on it, and it
//! grows into a card with all that is found; a hand can carry it anywhere. Its window is always as large as it may
//! ever become, so that nothing has to jump while it grows: only the part that can be seen takes clicks.
use super::{cards::TOP, tune::ROW, *};
use crate::desk;
use std::sync::{
    atomic::{AtomicIsize, AtomicU32, AtomicU8},
    Mutex,
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_EXCLUDED_FROM_PEEK, DWMWA_USE_HOSTBACKDROPBRUSH},
            Gdi::{CreateRoundRectRgn, SetWindowRgn},
        },
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::{
            Controls::WM_MOUSELEAVE,
            Input::KeyboardAndMouse::{
                ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT,
                VK_TAB, VK_UP,
            },
            WindowsAndMessaging::*,
        },
    },
    UI::Composition::{Desktop::DesktopWindowTarget, *},
};

const CLASS: PCWSTR = w!("RustyMusicSearch");
/// Its window, in units; the bar is in the middle of it.
const SIZE: (f32, f32) = (1440.0, 1340.0);
const MID: (f32, f32) = (SIZE.0 / 2.0, SIZE.1 / 2.0);
const CARD: f32 = 700.0;
const HIGH: f32 = 620.0;
const ROUND: f32 = 26.0;
/// Its key among what is turned.
const CARDS_KEY: usize = 99;
/// How long it takes to become large or small, in thousandths of a second, and when it has.
const GROWS: i64 = 460;
const SHUTS: Duration = Duration::from_millis(GROWS as u64 + 40);

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static AT: AtomicIsize = AtomicIsize::new(0);
static MOVED: AtomicBool = AtomicBool::new(false);
static INSIDE: AtomicBool = AtomicBool::new(false);
/// What the pointer looks like: writing, or a hand.
static HAND: AtomicBool = AtomicBool::new(false);
static PLAYER: Mutex<Option<EventLoopProxy<Action>>> = Mutex::new(None);

/// What happens to its window.
#[derive(Debug)]
pub enum Feel {
    Move,
    Leave,
    Down,
    Up,
    /// Something else has the mouse, or the keys.
    Lost,
    Blur,
    Wheel(i32),
    Key(u16),
    Char(u16),
}
fn tell(what: Feel) {
    if let Some(p) = PLAYER.lock().ok().as_deref().and_then(Option::as_ref) {
        let _ = p.send_event(Action::Quest(what));
    }
}
/// Whether this is its window, whose letters are not for the other one.
pub(super) fn is(h: HWND) -> bool {
    !h.is_invalid() && h.0 as isize == WINDOW.load(Relaxed)
}
extern "system" fn felt(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            // It gets the keys once it is open, and not when it is carried.
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_SETCURSOR => {
                let _ = SetCursor(LoadCursorW(None, if HAND.load(Relaxed) { IDC_HAND } else { IDC_IBEAM }).ok());
                return LRESULT(1);
            }
            WM_MOUSEMOVE => {
                if !INSIDE.swap(true, Relaxed) {
                    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                }
                AT.store(l.0, Relaxed);
                if !MOVED.swap(true, Relaxed) {
                    tell(Feel::Move);
                }
            }
            WM_MOUSELEAVE => {
                INSIDE.store(false, Relaxed);
                tell(Feel::Leave);
            }
            WM_LBUTTONDOWN => {
                SetCapture(h);
                AT.store(l.0, Relaxed);
                tell(Feel::Down);
            }
            WM_LBUTTONUP => {
                AT.store(l.0, Relaxed);
                tell(Feel::Up);
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => tell(Feel::Lost),
            WM_ACTIVATE if w.0 & 0xffff == 0 => tell(Feel::Blur),
            WM_MOUSEWHEEL => tell(Feel::Wheel((w.0 >> 16) as i16 as i32)),
            WM_KEYDOWN => tell(Feel::Key(w.0 as u16)),
            WM_CHAR => tell(Feel::Char(w.0 as u16)),
            _ => return DefWindowProcW(h, m, w, l),
        }
    }
    LRESULT(0)
}

/// Where the glass lies in its window, in units: left, top, width, height, and how round it is.
type Plate = (Rect, f32);

pub(super) struct Quest {
    window: HWND,
    scale: f32,
    root: ContainerVisual,
    glass: SpriteVisual,
    shape: CompositionRoundedRectangleGeometry,
    /// The edge as if it was cut into the wallpaper, and as something that lies above it.
    cut: ShapeVisual,
    raised: ShapeVisual,
    body: SpriteVisual,
    warm: SpriteVisual,
    list: Layer,
    head: Layer,
    glide: desk::Glide,
    home: Option<(i32, i32)>,
    /// How far the middle is from the hand that carries it, and where that began.
    held: Option<Hold>,
    down: Option<Spot>,
    open: bool,
    /// It takes clicks where it was until then.
    shuts: Option<Instant>,
    plate: Option<Plate>,
    spots: Vec<(Rect, Spot)>,
    scroll: f32,
    high: f32,
    letters: Vec<u16>,
    /// What the small bar looked like when it was painted.
    painted: Option<Painted>,
    behind: Arc<Behind>,
    _target: DesktopWindowTarget,
}
/// How bright it is behind the bar, which another thread looks at again and again.
#[derive(Default)]
struct Behind {
    end: AtomicBool,
    seen: AtomicBool,
    at: Mutex<RECT>,
    /// 0: nobody knows, 1: dark, 2: bright.
    light: AtomicU8,
    looks: AtomicU32,
}
/// How far the hand is from the middle of the bar, where it took it, and whether it has moved.
type Hold = ((i32, i32), (f32, f32), bool);
/// All that the picture of the bar depends on.
type Painted = (bool, u32, u64, (f32, f32), usize, bool);

/// To try it while somebody else writes at this PC: it does not take the keys.
pub(super) fn quiet() -> bool {
    cfg!(debug_assertions) && std::env::var_os("RUSTY_QUIET").is_some()
}
fn watch(all: Arc<Behind>) {
    // To try it without a bright wallpaper.
    if cfg!(debug_assertions) && std::env::var_os("RUSTY_BRIGHT").is_some() {
        return all.light.store(2, Relaxed);
    }
    thread::spawn(move || {
        while !all.end.load(Relaxed) {
            let first = all.looks.load(Relaxed) == 0;
            if all.seen.load(Relaxed) {
                let r = *all.at.lock().unwrap();
                if let Some(v) = desk::bright(&r) {
                    all.looks.fetch_add(1, Relaxed);
                    let was = all.light.load(Relaxed);
                    let new = if v > if was == 2 { 0.5 } else { 0.6 } { 2 } else { 1 };
                    if all.light.swap(new, Relaxed) != new {
                        tell(Feel::Leave);
                    }
                }
            }
            thread::sleep(Duration::from_millis(if first { 120 } else { 1500 }));
        }
    });
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn paint(c: Color) -> windows::UI::Color {
    let of = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: of(c.a), R: of(c.r), G: of(c.g), B: of(c.b) }
}
/// From above to below, for something of any height.
fn shades(c: &Compositor, all: &[(f32, Color)]) -> Win<CompositionLinearGradientBrush> {
    let b = c.CreateLinearGradientBrush()?;
    b.SetStartPoint(v2(0.0, 0.0))?;
    b.SetEndPoint(v2(0.0, 1.0))?;
    for (at, col) in all {
        b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*at, paint(*col))?)?;
    }
    Ok(b)
}

impl Quest {
    fn new(gfx: &Rc<Gfx>, player: EventLoopProxy<Action>, home: Option<(i32, i32)>) -> Win<Quest> {
        *PLAYER.lock().unwrap() = Some(player);
        let window = unsafe {
            let module = GetModuleHandleW(None)?;
            // The second time it is there already.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(felt), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
            CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, CLASS, w!("Rusty Music search"), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None)?
        };
        WINDOW.store(window.0 as isize, Relaxed);
        let set = |what, to: u32| unsafe { DwmSetWindowAttribute(window, what, &to as *const _ as _, 4) };
        let _ = set(DWMWA_EXCLUDED_FROM_PEEK, 1);
        let _ = set(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        let frosted = set(DWMWA_USE_HOSTBACKDROPBRUSH, 1).is_ok();
        let made = Quest::fill(gfx, window, frosted, home);
        if made.is_err() {
            let _ = unsafe { DestroyWindow(window) };
        }
        made
    }
    fn fill(gfx: &Rc<Gfx>, window: HWND, frosted: bool, home: Option<(i32, i32)>) -> Win<Quest> {
        let c = gfx.compositor.clone();
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        let plate = |brush: Option<CompositionBrush>| -> Win<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            if let Some(b) = brush {
                v.SetBrush(&b)?;
            }
            v.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
            Ok(v)
        };
        let glass = plate(if frosted { Some(c.CreateHostBackdropBrush()?.cast()?) } else { None })?;
        let (body, warm) = (plate(None)?, plate(Some(c.CreateColorBrushWithColor(paint(Color::WHITE.alpha(0.1)))?.cast()?))?);
        warm.SetOpacity(0.0)?;
        // An edge: what fills it, then the line around it.
        let edge = |fill: &[(f32, Color)], line: &[(f32, Color)], wide: f32| -> Win<ShapeVisual> {
            let v = c.CreateShapeVisual()?;
            let one = c.CreateSpriteShapeWithGeometry(&shape)?;
            one.SetFillBrush(&shades(&c, fill)?)?;
            one.SetStrokeBrush(&shades(&c, line)?)?;
            one.SetStrokeThickness(wide)?;
            v.Shapes()?.Append(&one)?;
            Ok(v)
        };
        // Cut into the wallpaper, its upper edge throws a shadow into it and the lower one catches the light.
        let (dark, bright) = (Color::BLACK, Color::WHITE);
        let cut = edge(
            &[(0.0, dark.alpha(0.26)), (0.22, dark.alpha(0.1)), (0.6, dark.alpha(0.02)), (1.0, bright.alpha(0.07))],
            &[(0.0, dark.alpha(0.42)), (0.4, dark.alpha(0.12)), (0.65, bright.alpha(0.16)), (1.0, bright.alpha(0.55))],
            1.4,
        )?;
        let raised = edge(&[(0.0, bright.alpha(0.06)), (0.3, bright.alpha(0.0))], &[(0.0, bright.alpha(0.42)), (0.5, bright.alpha(0.14)), (1.0, bright.alpha(0.2))], 1.2)?;
        raised.SetOpacity(0.0)?;
        let (list, head) = (gfx.layer()?, gfx.layer()?);
        // What is written is cut where the glass ends.
        let inner = c.CreateContainerVisual()?;
        inner.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        for l in [&list, &head] {
            inner.Children()?.InsertAtTop(&l.visual)?;
        }
        list.visual.SetOpacity(0.0)?;
        let all = root.Children()?;
        for v in [glass.cast::<Visual>()?, body.cast()?, warm.cast()?, cut.cast()?, inner.cast()?, raised.cast()?] {
            all.InsertAtTop(&v)?;
        }
        root.SetOpacity(0.0)?;
        let behind = Arc::new(Behind::default());
        watch(behind.clone());
        Ok(Quest {
            window,
            scale: 0.0,
            root,
            glass,
            shape,
            cut,
            raised,
            body,
            warm,
            list,
            head,
            glide: desk::Glide::new(window),
            home,
            held: None,
            down: None,
            open: false,
            shuts: None,
            plate: None,
            spots: vec![],
            scroll: 0.0,
            high: 0.0,
            letters: vec![],
            painted: None,
            behind,
            _target: target,
        })
    }
    /// Where the pointer is, in units of the window.
    fn pointer(&self) -> (f32, f32) {
        MOVED.store(false, Relaxed);
        let l = AT.load(Relaxed);
        (l as i16 as f32 / self.scale, (l >> 16) as i16 as f32 / self.scale)
    }
    fn spot(&self, (x, y): (f32, f32)) -> Option<Spot> {
        self.spots.iter().rev().find(|s| s.0.contains(x, y)).map(|s| s.1)
    }
    /// Only this takes clicks, and is shown.
    fn reach(&self, r: Rect, round: f32) {
        // A little more, for the edge is soft.
        let of = |v: f32| (v * self.scale).round() as i32;
        let q = of(round * 2.0);
        unsafe {
            let part = CreateRoundRectRgn(of(r.x) - 1, of(r.y) - 1, of(r.right()) + 2, of(r.bottom()) + 2, q, q);
            SetWindowRgn(self.window, Some(part), true);
        }
    }
    /// Let the glass become this, like something soft.
    fn become_(&mut self, to: Plate, still: bool) -> Win<()> {
        if self.plate == Some(to) {
            return Ok(());
        }
        let first = self.plate.replace(to).is_none() || still;
        let (r, s) = (to.0, self.scale);
        let (at, size, round) = (v2(r.x * s, r.y * s), v2(r.w * s, r.h * s), v2(to.1 * s, to.1 * s));
        let c = self.shape.Compositor()?;
        // Quick at first, and then it settles. All of it moves alike, or the words would slip on the glass.
        let (soft, time) = (c.CreateCubicBezierEasingFunction(v2(0.2, 0.9), v2(0.2, 1.0))?, TimeSpan { Duration: GROWS * 10_000 });
        for (name, v) in [(h!("Offset"), at), (h!("Size"), size), (h!("CornerRadius"), round)] {
            if first {
                self.shape.StopAnimation(name)?;
            } else {
                let a = c.CreateVector2KeyFrameAnimation()?;
                a.InsertKeyFrameWithEasingFunction(1.0, v, &soft)?;
                a.SetDuration(time)?;
                self.shape.StartAnimation(name, &a)?;
            }
        }
        if first {
            self.shape.SetOffset(at)?;
            self.shape.SetSize(size)?;
            self.shape.SetCornerRadius(round)?;
        }
        // What is written on it goes with it.
        for (l, y) in [(&self.head, 0.0), (&self.list, TOP)] {
            let to = Vector3 { X: r.x * s, Y: (r.y + y) * s, Z: 0.0 };
            if first {
                l.visual.StopAnimation(h!("Offset"))?;
                l.visual.SetOffset(to)?;
            } else {
                let a = c.CreateVector3KeyFrameAnimation()?;
                a.InsertKeyFrameWithEasingFunction(1.0, to, &soft)?;
                a.SetDuration(time)?;
                l.visual.StartAnimation(h!("Offset"), &a)?;
            }
        }
        Ok(())
    }
    fn fade(&self, v: &Visual, to: f32, ms: i64, wait: i64) {
        let go = || -> Win<()> {
            let c = v.Compositor()?;
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(1.0, to)?;
            a.SetDuration(TimeSpan { Duration: ms * 10_000 })?;
            if wait > 0 {
                a.SetDelayTime(TimeSpan { Duration: wait * 10_000 })?;
            }
            v.StartAnimation(h!("Opacity"), &a)
        };
        let _ = go();
    }
}
impl Drop for Quest {
    fn drop(&mut self) {
        self.glide.stop();
        self.behind.end.store(true, Relaxed);
        WINDOW.store(0, Relaxed);
        INSIDE.store(false, Relaxed);
        MOVED.store(false, Relaxed);
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

impl Player {
    pub(super) fn wants_quest(&self) -> bool {
        self.prefs.on("bar", true) && !self.quest_failed
    }
    /// How large the bar is.
    fn bar_size(&self) -> (f32, f32) {
        [(300.0, 44.0), (420.0, 52.0), (600.0, 58.0)][self.bar_choice("barSize", 1)]
    }
    pub(super) fn bar_choice(&self, name: &str, usual: usize) -> usize {
        (self.prefs.number(name, usual as f64) as usize).min(2)
    }
    /// Where the middle of the bar is on the screen, in pixels.
    fn bar_home(&self, area: &RECT, scale: f32) -> (i32, i32) {
        let part = [0.1, 0.42, 0.84][self.bar_choice("barPlace", 0)];
        let high = (area.bottom - area.top) as f32;
        ((area.left + area.right) / 2, area.top + ((high * part).max(44.0 * scale)) as i32)
    }
    /// Keep it in its place and behind the windows. It comes and goes with its switch.
    pub(super) fn look_quest(&mut self) {
        if !self.wants_quest() {
            self.quest = None;
            return;
        }
        if self.quest.is_none() {
            match Quest::new(&self.gfx, self.proxy.clone(), self.put_at("barAt")) {
                Ok(q) => {
                    self.quest = Some(q);
                    self.fresh = true;
                }
                Err(e) => {
                    eprintln!("No search on the desktop {e}");
                    self.quest_failed = true;
                    return;
                }
            }
        }
        let Some(mut q) = self.quest.take() else { return };
        let (area, scale) = desk::screen(q.home);
        let scale = scale as f32;
        let (wide, high) = self.bar_size();
        let at = q.home.unwrap_or_else(|| self.bar_home(&area, scale));
        // All of the bar stays on the screen.
        let (hw, hh) = ((wide / 2.0 * scale) as i32 + 6, (high / 2.0 * scale) as i32 + 6);
        let at = (at.0.clamp(area.left + hw, (area.right - hw).max(area.left + hw)), at.1.clamp(area.top + hh, (area.bottom - hh).max(area.top + hh)));
        if scale != q.scale {
            q.scale = scale;
            (q.painted, q.plate) = (None, None);
            let (w, h) = (SIZE.0 * scale, SIZE.1 * scale);
            for v in [&q.glass, &q.body, &q.warm] {
                let _ = v.SetSize(v2(w, h));
            }
            for v in [&q.cut, &q.raised] {
                let _ = v.SetSize(v2(w, h));
            }
            let size = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER;
            let _ = unsafe { SetWindowPos(q.window, None, at.0 - (MID.0 * scale) as i32, at.1 - (MID.1 * scale) as i32, w as i32, h as i32, size) };
            self.fresh = true;
        }
        let left_top = (at.0 - (MID.0 * scale) as i32, at.1 - (MID.1 * scale) as i32);
        let shown = unsafe { IsWindowVisible(q.window).as_bool() };
        if q.held.is_none() && !q.open {
            if shown {
                q.glide.to(Some(left_top), false);
            }
            if q.shuts.is_none() {
                desk::sink([q.window]);
            }
        }
        let seen = unsafe { WindowFromPoint(POINT { x: at.0 - hw + 20, y: at.1 }) == q.window || WindowFromPoint(POINT { x: at.0 + hw - 20, y: at.1 }) == q.window };
        q.behind.seen.store(seen && !q.open && q.shuts.is_none(), Relaxed);
        *q.behind.at.lock().unwrap() = RECT { left: at.0 - hw, top: at.1 - hh, right: at.0 + hw, bottom: at.1 + hh };
        self.quest = Some(q);
        if !shown {
            self.draw_quest();
            if let Some(q) = &self.quest {
                let _ = unsafe { ShowWindow(q.window, SW_SHOWNOACTIVATE) };
                desk::sink([q.window]);
                if let Ok(v) = q.root.cast::<Visual>() {
                    q.fade(&v, 1.0, 700, 0);
                }
            }
        }
    }
    /// Its settings are others now.
    pub(super) fn quest_changed(&mut self) {
        self.quest_failed = false;
        if let Some(q) = &mut self.quest {
            q.painted = None;
        }
        (self.fresh, self.look_at) = (true, Instant::now());
    }
    pub(super) fn quest_home(&mut self) {
        if let Some(q) = &mut self.quest {
            q.home = None;
        }
        self.keep_at("barAt", None);
        self.look_at = Instant::now();
    }
    pub(super) fn quest_open(&self) -> bool {
        self.quest.as_ref().is_some_and(|q| q.open)
    }
    fn open_quest(&mut self) {
        self.close_all();
        self.begin_tunes();
        self.forget(|k| matches!(k, Go::Card(CARDS_KEY, _)));
        let Some(q) = &mut self.quest else { return };
        (q.open, q.shuts, q.scroll) = (true, None, 0.0);
        unsafe {
            // Whoever clicked here wants to write here.
            if !quiet() {
                let _ = SetForegroundWindow(q.window);
                let _ = SetFocus(Some(q.window));
            }
            let _ = SetWindowPos(q.window, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        self.fresh = true;
    }
    pub(super) fn shut_quest(&mut self) {
        let Some(q) = self.quest.as_mut().filter(|q| q.open) else { return };
        (q.open, q.shuts, q.painted) = (false, Some(Instant::now() + SHUTS), None);
        q.spots.clear();
        unsafe {
            // The keys go back to the desktop.
            if GetForegroundWindow() == q.window {
                let _ = SetForegroundWindow(GetShellWindow());
            }
        }
        (self.over, self.fresh) = (None, true);
    }
    /// When it is small again and only that much of it takes clicks.
    pub(super) fn quest_due(&self) -> Option<Instant> {
        self.quest.as_ref().and_then(|q| q.shuts)
    }
    pub(super) fn run_quest(&mut self) {
        if self.quest_due().is_some_and(|t| t <= Instant::now()) {
            if let Some(q) = &mut self.quest {
                q.shuts = None;
                if let Some((r, round)) = q.plate {
                    q.reach(r, round);
                }
                desk::sink([q.window]);
            }
        }
    }
    pub(super) fn quest_top(&mut self) {
        if let Some(q) = &mut self.quest {
            q.scroll = 0.0;
        }
    }
    /// Turned so that this line can be seen.
    pub(super) fn reveal_quest(&mut self, y: f32) {
        if let Some(q) = &mut self.quest {
            let view = q.plate.map_or(0.0, |p| p.0.h - TOP);
            q.scroll = q.scroll.clamp((y + ROW + 8.0 - view).max(0.0), (y - 30.0).max(0.0).max(y + ROW + 8.0 - view));
        }
    }
    pub(super) fn feel_quest(&mut self, what: Feel) {
        let Some(q) = &mut self.quest else { return };
        if q.scale == 0.0 {
            return;
        }
        match what {
            Feel::Move => {
                let at = q.pointer();
                if let Some((off, from, moves)) = &mut q.held {
                    *moves |= (at.0 - from.0).hypot(at.1 - from.1) >= 4.0;
                    let (off, moves) = (*off, *moves);
                    if let Some(hand) = desk::hand().filter(|_| moves) {
                        let to = (hand.0 + off.0, hand.1 + off.1);
                        q.home = Some(to);
                        q.glide.to(Some((to.0 - (MID.0 * q.scale) as i32, to.1 - (MID.1 * q.scale) as i32)), true);
                    }
                    return;
                }
                let over = if q.open { q.spot(at) } else { None };
                HAND.store(over.is_some(), Relaxed);
                if !q.open {
                    if let Ok(v) = q.warm.cast::<Visual>() {
                        q.fade(&v, 1.0, 180, 0);
                    }
                }
                let led = self.tunes.led && over.is_none();
                if over != self.over && !led {
                    (self.over, self.tunes.led, self.fresh) = (over, false, true);
                }
            }
            Feel::Leave => {
                if let Ok(v) = q.warm.cast::<Visual>() {
                    q.fade(&v, 0.0, 260, 0);
                }
                if q.open && !self.tunes.led {
                    self.over = None;
                }
                self.fresh = true;
            }
            Feel::Down => {
                let at = q.pointer();
                if q.open {
                    q.down = q.spot(at);
                    self.down = q.down;
                } else {
                    let mut r = RECT::default();
                    if let Some(hand) = desk::hand().filter(|_| unsafe { GetWindowRect(q.window, &mut r) }.is_ok()) {
                        let mid = (r.left + (MID.0 * q.scale) as i32, r.top + (MID.1 * q.scale) as i32);
                        q.held = Some(((mid.0 - hand.0, mid.1 - hand.1), at, false));
                    }
                }
                self.fresh = true;
            }
            Feel::Up => {
                let at = q.pointer();
                let (held, down) = (q.held.take(), q.down.take());
                let act = down.filter(|d| q.open && q.spot(at) == Some(*d));
                self.down = None;
                match held {
                    Some((.., true)) => {
                        let home = q.home;
                        self.look_quest();
                        self.keep_at("barAt", home);
                    }
                    Some(_) => self.open_quest(),
                    None => (),
                }
                if let Some(s) = act {
                    self.act(s);
                }
                self.fresh = true;
            }
            Feel::Lost => {
                q.down = None;
                if let Some((.., true)) = q.held.take() {
                    let home = q.home;
                    self.keep_at("barAt", home);
                }
                self.look_at = Instant::now();
            }
            Feel::Blur if !quiet() => self.shut_quest(),
            Feel::Wheel(by) if q.open => {
                q.scroll = (q.scroll - by as f32 / 120.0 * ROW * 1.5).clamp(0.0, (q.high - q.plate.map_or(0.0, |p| p.0.h - TOP)).max(0.0));
                self.fresh = true;
            }
            Feel::Key(k) if q.open => {
                let key = match VIRTUAL_KEY(k) {
                    VK_ESCAPE => Key::Escape,
                    VK_RETURN => Key::Enter,
                    VK_BACK => Key::Backspace,
                    VK_DELETE => Key::Delete,
                    VK_LEFT => Key::ArrowLeft,
                    VK_RIGHT => Key::ArrowRight,
                    VK_UP => Key::ArrowUp,
                    VK_DOWN => Key::ArrowDown,
                    VK_TAB => Key::Tab,
                    VK_HOME => Key::Home,
                    VK_END => Key::End,
                    _ => return,
                };
                self.tune_key(&key);
                self.fresh = true;
            }
            Feel::Char(c) if q.open => {
                // Letters of two halves come one after the other.
                q.letters.push(c);
                let all: Vec<_> = char::decode_utf16(q.letters.iter().copied()).collect();
                if matches!(all.last(), Some(Err(_))) && q.letters.len() < 2 {
                    return;
                }
                q.letters.clear();
                let own = q.window.0 as isize;
                for c in all.into_iter().flatten() {
                    if cards::write_into(&mut self.tunes.field, own, c) {
                        self.tune_written();
                    }
                }
                self.fresh = true;
            }
            _ => (),
        }
    }
    /// The bar, or the card it has become.
    pub(super) fn draw_quest(&mut self) {
        let Some(mut q) = self.quest.take().filter(|q| q.scale > 0.0) else { return };
        let (wide, high) = self.bar_size();
        let look = self.bar_choice("barLook", 0);
        let light = q.behind.light.load(Relaxed) == 2;
        let still = self.prefs.on("calm", false);
        let bar = rect(MID.0 - wide / 2.0, MID.1 - high / 2.0, wide, high);
        let done = if q.open { self.draw_open(&mut q, bar, still) } else { self.draw_shut(&mut q, bar, look, light, still) };
        if let Err(e) = done {
            eprintln!("Cannot draw the search on the desktop {e}");
        }
        self.quest = Some(q);
    }
    fn draw_shut(&mut self, q: &mut Quest, bar: Rect, look: usize, light: bool, still: bool) -> Win<()> {
        let col = self.palette.accent;
        let key = (light, (col.r * 255.0) as u32 * 65536 + (col.g * 255.0) as u32 * 256 + (col.b * 255.0) as u32, self.gfx.generation(), (bar.w, bar.h), look, still);
        if q.painted.replace(key) == Some(key) {
            return Ok(());
        }
        let first = q.plate.is_none();
        let ink = if light { rgb(0x101014) } else { Color::WHITE };
        let p = Palette { text: ink, dim: ink.alpha(0.78), accent: self.palette.accent, ..Palette::new(!light, col, 0.6) };
        q.head.paint(bar.w, bar.h, q.scale, |g| self.draw_words_in(g, rect(0.0, 0.0, bar.w, bar.h), p, false, &mut vec![]))?;
        q.head.shadow(4.0 * q.scale, if light { Color::WHITE } else { Color::BLACK }.alpha(0.35), 0.0)?;
        // Clear, frosted, or in the colour of the program.
        let (blur, body) = match look {
            1 => (0.0, ink.alpha(0.03)),
            2 => (1.0, col.alpha(0.34)),
            _ => (1.0, if light { Color::WHITE.alpha(0.16) } else { Color::BLACK.alpha(0.1) }),
        };
        let c = &self.gfx.compositor;
        q.body.SetBrush(&c.CreateColorBrushWithColor(paint(body))?)?;
        for (v, to) in [(q.glass.cast::<Visual>()?, blur), (q.cut.cast()?, 1.0), (q.raised.cast()?, 0.0)] {
            q.fade(&v, to, if first { 1 } else { 320 }, 0);
        }
        q.fade(&q.list.visual.cast()?, 0.0, 140, 0);
        q.become_((bar, bar.h / 2.0), still)?;
        if first {
            q.reach(bar, bar.h / 2.0);
        }
        Ok(())
    }
    fn draw_open(&mut self, q: &mut Quest, bar: Rect, still: bool) -> Win<()> {
        let k = q.scale;
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(q.window, &mut r) };
        // The part of the screen that windows can use, as this window sees it.
        let (area, _) = desk::screen(Some((r.left + (MID.0 * k) as i32, r.top + (MID.1 * k) as i32)));
        let area = rect((area.left - r.left) as f32 / k, (area.top - r.top) as f32 / k, (area.right - area.left) as f32 / k, (area.bottom - area.top) as f32 / k);
        let lines: f32 = self.lines().iter().map(|l| l.high()).sum();
        q.high = lines + if lines > 0.0 { 10.0 } else { 0.0 };
        let (wide, most) = (CARD.max(bar.w).min(area.w - 24.0), HIGH.min(area.h - 24.0));
        let view = (TOP + q.high).min(most);
        let x = (bar.cx() - wide / 2.0).clamp(area.x + 12.0, (area.right() - 12.0 - wide).max(area.x + 12.0));
        // As if all of it was there, or it would go up and down while somebody writes.
        let y = (bar.cy() - TOP / 2.0).clamp(area.y + 8.0, (area.bottom() - 12.0 - most).max(area.y + 8.0));
        let card = rect(x, y, wide, view);
        q.scroll = q.scroll.clamp(0.0, (q.high - (view - TOP)).max(0.0));
        let covers = self.tune_covers();
        self.part.set(CARDS);
        let live = std::mem::replace(&mut self.live, !still);
        let scroll = self.glide(Go::Card(CARDS_KEY, 0), q.scroll, q.scroll, 62.0);
        let p = self.palette;
        let (mut on_head, mut on_list) = (vec![], vec![]);
        // The card is as high as it may become, so that nothing is missing while it grows.
        let done = q.head.paint(wide, TOP, k, |g| {
            self.draw_words_in(g, rect(6.0, 0.0, wide - 12.0, TOP), p, true, &mut on_head);
            if lines > 0.0 {
                g.fill(rect(0.0, TOP - 1.0, wide, 1.0), 0.0, p.line);
            }
        });
        let done = done.and_then(|()| q.list.paint(wide, most - TOP, k, |g| self.draw_lines(g, rect(0.0, 0.0, wide, view - TOP), -scroll, p, &covers, &mut on_list)));
        self.live = live;
        done?;
        q.head.shadow(0.0, Color::BLACK.alpha(0.0), 0.0)?;
        let at = |(r, s): (Rect, Spot), y: f32| (r.offset(card.x, card.y + y), s);
        q.spots = on_head.into_iter().map(|s| at(s, 0.0)).chain(on_list.into_iter().map(|s| at(s, TOP))).collect();
        if q.painted.take().is_some() || q.plate.is_none_or(|(r, _)| r == bar) {
            // All of the window that the card may come to.
            q.reach(rect(x, y, wide, most).around(bar), ROUND);
            let c = &self.gfx.compositor;
            let solid = if self.dark { p.solid.mix(p.text, 0.035) } else { rgb(0xf0f0f5) };
            q.body.SetBrush(&c.CreateColorBrushWithColor(paint(solid.alpha(if self.glass.frosted { 0.82 } else { 0.98 })))?)?;
            for (v, to) in [(q.glass.cast::<Visual>()?, 1.0), (q.cut.cast()?, 0.0), (q.raised.cast()?, if self.dark { 1.0 } else { 0.6 }), (q.warm.cast()?, 0.0)] {
                q.fade(&v, to, 220, 0);
            }
            q.fade(&q.list.visual.cast()?, 1.0, 220, 60);
        }
        q.become_((card, if q.high > 0.0 { ROUND } else { TOP / 2.0 }), still)
    }
}
