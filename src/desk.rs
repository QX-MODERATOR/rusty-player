//! The record on the desktop: right above the wallpaper and behind every other window. One window shows it and lets
//! every click through; another one is invisible and takes the clicks, but only where there is something to click.
//! What it looks like, and what a click means, is up to what is drawn there. Parts are (c) 2026 Smooth contributors, under the
//! MIT licence in LICENSE-MIT.
use crate::Action;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tao::{
    dpi::PhysicalSize,
    event_loop::{EventLoopProxy, EventLoopWindowTarget},
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Window, WindowBuilder},
};
use windows::{
    core::{w, BOOL, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DwmFlush, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_CLOAKED, DWMWA_EXCLUDED_FROM_PEEK, DWMWA_EXTENDED_FRAME_BOUNDS},
            Gdi::{
                CombineRgn, CreateCompatibleBitmap, CreateCompatibleDC, CreateRectRgn, CreateRoundRectRgn, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, MonitorFromPoint,
                MonitorFromRect, MonitorFromWindow, ReleaseDC, ScreenToClient, SelectObject, SetStretchBltMode, SetWindowRgn, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, COLORONCOLOR, DIB_RGB_COLORS,
                MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, RGN_OR, SRCCOPY,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Accessibility::{SetWinEventHook, HWINEVENTHOOK},
            Controls::WM_MOUSELEAVE,
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            WindowsAndMessaging::*,
        },
    },
};

/// As large as the page is, in units of the interface.
const SIZE: (f64, f64) = (460., 270.);
/// Points on the record and on the buttons, to see whether other windows cover them.
const SPOTS: [(f64, f64); 7] = [(374., 86.), (330., 86.), (418., 86.), (374., 42.), (374., 130.), (206., 113.), (278., 113.)];
/// The buttons of a window are in this much of its corner, if Windows does not know better.
const BUTTONS: (f64, f64) = (160., 44.);
const CLASS: PCWSTR = w!("RustyMusicRecord");

static PLAYER: Mutex<Option<EventLoopProxy<Action>>> = Mutex::new(None);
/// Where the pointer is, and whether the page was told to look there.
static AT: AtomicIsize = AtomicIsize::new(0);
static MOVED: AtomicBool = AtomicBool::new(false);
static INSIDE: AtomicBool = AtomicBool::new(false);

/// What is drawn in the window.
pub trait Page {
    /// Whether it is away from the upper edge of the screen, and from the one beside it.
    fn away(&mut self, away: (bool, bool));
    /// It is on the left half of the screen, with its words to the right of it, or the other way round.
    fn sided(&mut self, left: bool);
    /// How bright it is behind it.
    fn behind(&mut self, shades: &Shades);
    /// So many pixels are one unit now.
    fn scaled(&mut self, _scale: f64) {}
}

pub struct Desk<P: Page> {
    pub view: P,
    window: Window,
    input: HWND,
    scale: f64,
    boxes: Vec<[f64; 5]>,
    seen: bool,
    /// Above the other windows, and not behind them.
    over: bool,
    /// Whether it takes clicks there.
    hands: bool,
    out: bool,
    /// Behind a window, and not in front of all.
    under: bool,
    /// The player itself fills the screen.
    pub aside: bool,
    /// It fades away to come back in front of others, or behind them.
    turns: bool,
    /// Not at the upper edge of the screen or at the one beside it, if the page was told.
    away: Option<(bool, bool)>,
    /// On the left half, as in Arabic, where the icons do not begin there.
    left: bool,
    /// Where the middle of the record was put, in pixels of the screen, if not in the corner.
    home: Option<(i32, i32)>,
    /// How far the middle is from the hand that carries it.
    held: Option<(i32, i32)>,
    behind: Arc<Behind>,
    glide: Glide,
}
/// What is known of the things behind it.
#[derive(Default)]
struct Behind {
    shades: Mutex<Shades>,
    /// Nobody looks at it now.
    covered: AtomicBool,
    over: AtomicBool,
    end: AtomicBool,
    /// How large things are on the screen, in thousandths, and the windows with buttons, as they were last.
    scale: AtomicU32,
    windows: Mutex<Option<Found>>,
    /// It is out of the way of something that fills the screen.
    out: AtomicBool,
}

fn tell(what: Action) {
    if let Some(p) = PLAYER.lock().ok().as_deref().and_then(Option::as_ref) {
        let _ = p.send_event(what);
    }
}
fn point(l: isize) -> (i32, i32) {
    (l as i16 as i32, (l >> 16) as i16 as i32)
}
/// Where the pointer was seen last, in pixels of the window.
pub fn pointer() -> (i32, i32) {
    MOVED.store(false, Relaxed);
    point(AT.load(Relaxed))
}
/// Where it is now, wherever that is, in pixels of this window.
pub fn mouse(window: isize) -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).ok().filter(|_| ScreenToClient(HWND(window as _), &mut p).as_bool()) };
    (p != POINT::default()).then_some((p.x, p.y))
}
/// Where the pointer is on the screen.
pub fn hand() -> Option<(i32, i32)> {
    // To try it without the mouse of whoever sits there: two numbers in a file.
    if let Some(f) = std::env::var_os("RUSTY_HAND").filter(|_| cfg!(debug_assertions)) {
        let text = std::fs::read_to_string(f).ok()?;
        let (x, y) = text.trim().split_once(' ')?;
        return Some((x.parse().ok()?, y.parse().ok()?));
    }
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|()| (p.x, p.y))
}
extern "system" fn touched(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hand = |what, by| {
        AT.store(l.0, Relaxed);
        tell(Action::Hand(what, by));
    };
    unsafe {
        match m {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                if !INSIDE.swap(true, Relaxed) {
                    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                }
                AT.store(l.0, Relaxed);
                // A mouse may move a thousand times a second; one message on its way is enough.
                if !MOVED.swap(true, Relaxed) {
                    tell(Action::Hand("move", 0));
                }
            }
            WM_MOUSELEAVE => {
                INSIDE.store(false, Relaxed);
                tell(Action::Hand("leave", 0));
            }
            WM_LBUTTONDOWN => {
                SetCapture(h);
                hand("down", 0);
            }
            WM_LBUTTONUP => {
                hand("up", 0);
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => tell(Action::Hand("lost", 0)),
            WM_RBUTTONUP => hand("right", 0),
            WM_MOUSEWHEEL => {
                let (x, y) = point(l.0);
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                AT.store(((p.y as i16 as u16 as isize) << 16) | p.x as i16 as u16 as isize, Relaxed);
                tell(Action::Hand("wheel", (w.0 >> 16) as i16 as i32));
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
    }
    LRESULT(0)
}
extern "system" fn switched(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    tell(Action::Look);
}

/// The window that shows the wallpaper and its icons.
fn wallpaper() -> Option<HWND> {
    unsafe {
        let icons = |h: HWND| FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok();
        let first = FindWindowW(w!("Progman"), None).ok();
        if first.is_some_and(icons) {
            return first;
        }
        // Programs with moving wallpapers have the icons moved to another one.
        let mut after = None;
        while let Ok(h) = FindWindowExW(None, after, w!("WorkerW"), None) {
            if icons(h) {
                return Some(h);
            }
            after = Some(h);
        }
        first
    }
}
/// What is visible of a window. Those that are only laid over others, like a taskbar or this record, are none.
fn frame(h: HWND) -> Option<RECT> {
    unsafe {
        let style = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        let laid = [WS_EX_TRANSPARENT, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE].into_iter().any(|s| style.contains(s));
        if laid || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        // On another desktop, or an app of Windows that is asleep.
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4).is_ok() && cloaked != 0 {
            return None;
        }
        let mut r = RECT::default();
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).ok()?;
        (r.right > r.left && r.bottom > r.top).then_some(r)
    }
}
/// The windows above the wallpaper, from the front to the back.
fn windows() -> Vec<(HWND, RECT)> {
    let (end, mut all) = (wallpaper(), vec![]);
    let mut next = unsafe { GetTopWindow(None) }.ok();
    // Their order may change meanwhile, and lead in circles.
    for _ in 0..2000 {
        let Some(h) = next.filter(|h| Some(*h) != end) else { break };
        all.extend(frame(h).map(|r| (h, r)));
        next = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok();
    }
    all
}
/// Whether Windows begins on the right, as in Arabic. Then the icons are where the record would be.
pub fn left() -> bool {
    if cfg!(debug_assertions) && std::env::var_os("RUSTY_LEFT").is_some() {
        return true;
    }
    unsafe {
        let icons = wallpaper().and_then(|h| FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).ok()).and_then(|v| FindWindowExW(Some(v), None, w!("SysListView32"), None).ok());
        [icons, FindWindowW(w!("Shell_TrayWnd"), None).ok()].into_iter().flatten().any(mirrored)
    }
}
fn mirrored(h: HWND) -> bool {
    WINDOW_EX_STYLE(unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32).contains(WS_EX_LAYOUTRTL)
}
/// How bright the screen is there, as so many points from 0 to 1.
fn points(r: &RECT, wide: usize, high: usize) -> Option<Vec<f32>> {
    let mut px = vec![[0u8; 4]; wide * high];
    let (w, h) = (wide as i32, high as i32);
    let read = unsafe {
        let screen = GetDC(None);
        let (dc, all) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, w, h));
        let old = SelectObject(dc, all.into());
        SetStretchBltMode(dc, COLORONCOLOR);
        let done = StretchBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, r.right - r.left, r.bottom - r.top, SRCCOPY).as_bool();
        SelectObject(dc, old);
        let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut info = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let lines = GetDIBits(dc, all, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        let _ = (DeleteObject(all.into()), DeleteDC(dc), ReleaseDC(None, screen));
        done && lines == h
    };
    read.then(|| px.iter().map(|p| (p[0] as f32 * 0.07 + p[1] as f32 * 0.72 + p[2] as f32 * 0.21) / 255.).collect())
}
/// How bright most of it is there. What is written on it counts little.
pub fn bright(r: &RECT) -> Option<f32> {
    let mut all = points(r, 40, 6)?;
    all.sort_by(f32::total_cmp);
    all.get(all.len() / 2).copied()
}
/// How bright the screen is where the record is: one point for every five units, row by row, from 0 to 1.
#[derive(Clone, Default)]
pub struct Shades(Vec<f32>);
impl Shades {
    pub const EACH: f64 = 5.;
    const W: usize = (SIZE.0 / Self::EACH) as usize;
    const H: usize = (SIZE.1 / Self::EACH) as usize;
    fn take(r: &RECT) -> Option<Shades> {
        // To try it: how many columns are white, in a file; the others are black.
        if let Some(n) = std::env::var_os("RUSTY_BEHIND").filter(|_| cfg!(debug_assertions)).and_then(|f| std::fs::read_to_string(f).ok()?.trim().parse::<usize>().ok()) {
            return Some(Shades((0..Self::W * Self::H).map(|i| (i % Self::W < n) as u8 as f32).collect()));
        }
        points(r, Self::W, Self::H).map(Shades)
    }
    /// Whether enough has changed to look at it anew.
    fn other(&self, old: &Shades) -> bool {
        old.0.is_empty() || self.0.iter().zip(&old.0).filter(|(a, b)| (**a - **b).abs() > 0.16).count() > 24
    }
    /// Whether something at this place is to be dark, because what is behind it is bright. It counts itself and the
    /// shade around it as well, so it changes only if most of what is there says so; `sure`: nearly all of it.
    pub fn light(&self, [x, y, w, h]: [f32; 4], now: bool, sure: bool) -> bool {
        let of = |v: f32, max: usize| ((v / Self::EACH as f32).max(0.) as usize).min(max);
        let (l, r, t, b) = (of(x - 8., Self::W - 1), of(x + w + 8., Self::W - 1), of(y - 6., Self::H - 1), of(y + h + 6., Self::H - 1));
        let mut all: Vec<f32> = (t..=b).flat_map(|y| (l..=r).map(move |x| y * Self::W + x)).filter_map(|i| self.0.get(i).copied()).collect();
        if all.is_empty() {
            return now;
        }
        all.sort_by(f32::total_cmp);
        let at = |part: f32| all[((all.len() - 1) as f32 * part) as usize];
        if sure {
            if now {
                at(0.62) >= 0.45
            } else {
                at(0.38) > 0.55
            }
        } else if now {
            !(at(0.3) < 0.45 && at(0.5) < 0.6)
        } else {
            at(0.7) > 0.55 && at(0.5) > 0.4
        }
    }
}
/// Put these right above the wallpaper, the first one in front.
pub fn sink<const N: usize>(all: [HWND; N]) {
    let Some(desk) = wallpaper() else { return };
    unsafe {
        let above = |h: HWND| GetWindow(h, GW_HWNDPREV).unwrap_or_default();
        // What others laid on the wallpaper may be below it, or both would push each other away for ever.
        let mut next = above(desk);
        while !next.is_invalid() && !all.contains(&next) && frame(next).is_none() {
            next = above(next);
        }
        let right = next == all[N - 1] && (1..N).all(|i| above(all[i]) == all[i - 1]);
        if right {
            return;
        }
        let mut under = above(desk);
        while all.contains(&under) {
            under = above(under);
        }
        if under.is_invalid() {
            under = HWND_TOP;
        }
        for h in all {
            let _ = SetWindowPos(h, Some(under), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE);
            under = h;
        }
    }
}
/// A window, where it is, and where its buttons are.
type Found = Vec<(isize, RECT, RECT)>;
fn find(scale: f64) -> Found {
    buttons(&windows(), scale).into_iter().map(|(h, r, b)| (h.0 as isize, r, b)).collect()
}
/// Look again and again where the windows are, until the record is gone. To ask all of them may take longer than a
/// picture has.
fn watch_windows(all: Arc<Behind>) {
    std::thread::spawn(move || {
        while !all.end.load(Relaxed) {
            if all.over.load(Relaxed) {
                let new = Some(find(all.scale.load(Relaxed) as f64 / 1000.));
                let was = std::mem::replace(&mut *all.windows.lock().unwrap(), new.clone());
                if was != new {
                    tell(Action::Look);
                }
            }
            std::thread::sleep(Duration::from_millis(if all.over.load(Relaxed) && !all.out.load(Relaxed) { 150 } else { 1000 }));
        }
    });
}
/// Look again and again what is behind it, until the record is gone.
fn watch_behind(window: HWND, all: Arc<Behind>) {
    let window = window.0 as isize;
    std::thread::spawn(move || {
        let window = HWND(window as _);
        while !all.end.load(Relaxed) {
            let mut r = RECT::default();
            if !all.covered.load(Relaxed) && unsafe { IsWindowVisible(window).as_bool() && GetWindowRect(window, &mut r).is_ok() } {
                let new = Shades::take(&r).filter(|s| s.other(&all.shades.lock().unwrap()));
                if let Some(new) = new {
                    *all.shades.lock().unwrap() = new;
                    tell(Action::Shades);
                }
            }
            std::thread::sleep(Duration::from_millis(if all.over.load(Relaxed) { 300 } else { 1000 }));
        }
    });
}
fn holds(a: &RECT, b: &RECT) -> bool {
    a.left <= b.left && a.top <= b.top && a.right >= b.right && a.bottom >= b.bottom
}
fn meets(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}
/// Whether a window is as high as the screen: maximized, or put on one half of it.
fn fills(r: &RECT, area: &RECT) -> bool {
    r.top <= area.top && r.bottom >= area.bottom
}
/// Every window whose buttons to close, maximize and minimize can be seen, and where these are.
fn buttons(all: &[(HWND, RECT)], scale: f64) -> Vec<(HWND, RECT, RECT)> {
    let corner = |(i, (h, r)): (usize, &(HWND, RECT))| {
        // Many programs draw their own, so it is at least the usual size.
        let mut size = ((BUTTONS.0 * scale) as i32, (BUTTONS.1 * scale) as i32);
        let (mut told, mut whole) = (RECT::default(), RECT::default());
        unsafe {
            if DwmGetWindowAttribute(*h, DWMWA_CAPTION_BUTTON_BOUNDS, &mut told as *mut _ as _, size_of::<RECT>() as u32).is_ok() && told.right > told.left && GetWindowRect(*h, &mut whole).is_ok() {
                // From the edge they are at to their other end; Windows counts from either side.
                let wide = whole.right - whole.left;
                size.0 = size.0.max(if told.left > wide / 2 { wide - told.left } else { told.right });
                size.1 = size.1.max(whole.top + told.bottom - r.top);
            }
        }
        // An Arabic window has them on the left.
        let b = if mirrored(*h) { RECT { right: r.left + size.0, bottom: r.top + size.1, ..*r } } else { RECT { left: r.right - size.0, bottom: r.top + size.1, ..*r } };
        (!all[..i].iter().any(|(_, f)| holds(f, &b))).then_some((*h, *r, b))
    };
    all.iter().enumerate().filter_map(corner).collect()
}
/// The highest place in the area for something this large that touches none of these.
fn free(corner: RECT, area: &RECT, gap: i32, taken: &[RECT]) -> Option<RECT> {
    let (mut at, h) = (corner, corner.bottom - corner.top);
    while let Some(b) = taken.iter().find(|b| meets(b, &at)) {
        at.top = b.bottom + gap;
        at.bottom = at.top + h;
    }
    (at.bottom <= area.bottom).then_some(at)
}
/// Whether the window in front fills the whole screen, as games and films do.
pub fn film() -> bool {
    // To try it without covering the screen: while this file is there.
    if cfg!(debug_assertions) && std::env::var_os("RUSTY_GAME").is_some_and(|f| std::path::Path::new(&f).exists()) {
        return true;
    }
    unsafe {
        let h = GetForegroundWindow();
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        !IsZoomed(h).as_bool() && Some(h) != wallpaper() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY), &mut i).as_bool() && frame(h).is_some_and(|r| holds(&r, &i.rcMonitor))
    }
}

/// Ask to look again whenever another window comes to the front. Once for the whole program.
pub fn watch(player: EventLoopProxy<Action>) {
    *PLAYER.lock().unwrap() = Some(player);
    unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(switched), 0, 0, WINEVENT_OUTOFCONTEXT);
        if let Ok(module) = GetModuleHandleW(None) {
            let cursor = LoadCursorW(None, IDC_HAND).unwrap_or_default();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(touched), hInstance: module.into(), lpszClassName: CLASS, hCursor: cursor, ..Default::default() });
        }
    }
}

/// What moves by itself, like something on a soft spring: it may be sent elsewhere at any time without a jerk.
#[derive(Clone, Copy, Debug)]
struct Spring {
    at: f64,
    speed: f64,
}
impl Spring {
    /// `pull`: how quickly it gets there.
    fn go(&mut self, to: f64, pull: f64, time: f64) {
        let off = self.at - to;
        let push = self.speed + pull * off;
        let left = (-pull * time).exp();
        self.at = to + (off + push * time) * left;
        self.speed = (push - pull * (off + push * time)) * left;
    }
    fn rests(&self, to: f64) -> bool {
        (self.at - to).abs() < 0.5 && self.speed.abs() < 10.
    }
}
/// Where the window is to be on the screen, or that it is to be gone. A thread takes it there, in step
/// with the screen.
pub struct Glide {
    window: isize,
    to: Arc<Mutex<Way>>,
}
#[derive(Default)]
struct Way {
    left: i32,
    top: i32,
    /// It follows a hand, which must not wait.
    held: bool,
    shown: bool,
    /// How much of it can be seen, up to 255.
    alpha: f64,
    /// Counts the threads. Only the last one may move it.
    turn: u32,
    moving: bool,
}
impl Glide {
    pub fn new(window: HWND) -> Glide {
        Glide { window: window.0 as _, to: Arc::default() }
    }
    fn alpha(&self) -> f64 {
        self.to.lock().unwrap().alpha
    }
    pub fn stop(&self) {
        let mut way = self.to.lock().unwrap();
        way.turn += 1;
        way.moving = false;
    }
    pub fn to(&self, at: Option<(i32, i32)>, held: bool) {
        let mut way = self.to.lock().unwrap();
        way.shown = at.is_some();
        way.held = held;
        (way.left, way.top) = at.unwrap_or((way.left, way.top));
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(HWND(self.window as _), &mut r) };
        if way.moving || (r.left, r.top) == (way.left, way.top) && way.alpha == if way.shown { 255. } else { 0. } {
            return;
        }
        way.moving = true;
        way.turn += 1;
        let (window, to, turn) = (self.window, self.to.clone(), way.turn);
        let (mut x, mut y, mut alpha) = (Spring { at: r.left as f64, speed: 0. }, Spring { at: r.top as f64, speed: 0. }, Spring { at: way.alpha, speed: 0. });
        std::thread::spawn(move || {
            let window = HWND(window as _);
            let mut last = Instant::now();
            loop {
                // Until the next picture is on the screen.
                if unsafe { DwmFlush() }.is_err() {
                    std::thread::sleep(Duration::from_millis(15));
                }
                let mut way = to.lock().unwrap();
                if way.turn != turn {
                    return;
                }
                let time = last.elapsed().as_secs_f64().min(0.05);
                last = Instant::now();
                let (left, top, full) = (way.left as f64, way.top as f64, if way.shown { 255. } else { 0. });
                let pull = if way.held { 42. } else { 9. };
                x.go(left, pull, time);
                y.go(top, pull, time);
                alpha.go(full, 14., time);
                let done = x.rests(left) && y.rests(top) && alpha.rests(full);
                if done {
                    (x.at, y.at, alpha.at) = (left, top, full);
                }
                way.alpha = alpha.at.clamp(0., 255.);
                way.moving = !done;
                // The window belongs to another thread, which may wait for this one: it is only told.
                unsafe {
                    let _ = SetWindowPos(window, None, x.at.round() as i32, y.at.round() as i32, 0, 0, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOSIZE | SWP_ASYNCWINDOWPOS);
                    let _ = SetLayeredWindowAttributes(window, COLORREF(0), way.alpha.round() as u8, LWA_ALPHA);
                    if done && !way.shown {
                        let _ = ShowWindowAsync(window, SW_HIDE);
                    }
                }
                if done {
                    return;
                }
            }
        });
    }
}
/// The part of the screen that windows can use, and how large things are there: of the one with this point, or the
/// first.
pub fn screen(at: Option<(i32, i32)>) -> (RECT, f64) {
    unsafe {
        let m = MonitorFromPoint(at.map_or(POINT::default(), |(x, y)| POINT { x, y }), if at.is_some() { MONITOR_DEFAULTTONEAREST } else { MONITOR_DEFAULTTOPRIMARY });
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (i.rcWork, x as f64 / 96.)
    }
}
/// The middle of the record in its window, in pixels.
fn middle(left: bool, scale: f64) -> (i32, i32) {
    let x = if left { SIZE.0 - SPOTS[0].0 } else { SPOTS[0].0 };
    ((x * scale).round() as i32, (SPOTS[0].1 * scale).round() as i32)
}
/// Where the window is if the middle of the record is there: within the area, but the light may end below it.
fn spot(home: Option<(i32, i32)>, left: bool, area: &RECT, scale: f64) -> RECT {
    let (w, h) = ((SIZE.0 * scale).round() as i32, (SIZE.1 * scale).round() as i32);
    let (x, y) = match home {
        None => (if left { area.left } else { area.right - w }, area.top),
        Some(at) => {
            let (mx, my) = middle(left, scale);
            let low = area.bottom - (h - (45. * scale) as i32);
            ((at.0 - mx).clamp(area.left, (area.right - w).max(area.left)), (at.1 - my).clamp(area.top, low.max(area.top)))
        }
    };
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

impl<P: Page> Desk<P> {
    pub fn new<E: Into<Box<dyn std::error::Error>>>(
        target: &EventLoopWindowTarget<Action>,
        (over, hands): (bool, bool),
        home: Option<(i32, i32)>,
        page: impl FnOnce(&Window) -> Result<P, E>,
    ) -> Result<Desk<P>, Box<dyn std::error::Error>> {
        let window = WindowBuilder::new()
            .with_title("Rusty Music")
            .with_decorations(false)
            .with_transparent(true)
            .with_undecorated_shadow(false)
            .with_no_redirection_bitmap(true)
            .with_skip_taskbar(true)
            .with_resizable(false)
            .with_focused(false)
            .with_focusable(false)
            .with_visible(false)
            .with_inner_size(PhysicalSize::new(SIZE.0, SIZE.1))
            .build(target)?;
        window.set_ignore_cursor_events(true)?;
        let show = HWND(window.hwnd() as _);
        let input = unsafe {
            let style = GetWindowLongW(show, GWL_EXSTYLE) | (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as i32;
            SetWindowLongW(show, GWL_EXSTYLE, style);
            SetLayeredWindowAttributes(show, COLORREF(0), 0, LWA_ALPHA)?;
            let module = GetModuleHandleW(None)?;
            let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            CreateWindowExW(style, CLASS, w!("Rusty Music"), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None)?
        };
        // From here on both go away with it.
        let view = match page(&window) {
            Ok(view) => view,
            Err(e) => {
                let _ = unsafe { DestroyWindow(input) };
                return Err(e.into());
            }
        };
        unsafe {
            // "Show desktop" leaves them alone.
            let on = BOOL(1);
            for h in [show, input] {
                let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
            }
        }
        let (left, behind) = (left(), Arc::new(Behind { over: over.into(), ..Default::default() }));
        watch_behind(show, behind.clone());
        let mut desk = Desk {
            left,
            home,
            held: None,
            behind,
            view,
            window,
            input,
            scale: 0.,
            boxes: vec![],
            seen: true,
            over,
            hands: hands || !over,
            out: false,
            under: false,
            aside: false,
            turns: false,
            away: None,
            glide: Glide::new(show),
        };
        desk.view.sided(left);
        desk.look();
        watch_windows(desk.behind.clone());
        Ok(desk)
    }
    pub fn scale(&self) -> f64 {
        self.scale
    }
    /// Take clicks in these rounded boxes only: left, top, width, height and radius.
    pub fn reach(&mut self, boxes: Vec<[f64; 5]>) {
        self.boxes = boxes;
        // The page is there now, if it was not before.
        self.away = None;
        unsafe {
            let all = CreateRectRgn(0, 0, 0, 0);
            for b in self.boxes.iter().filter(|_| self.hands) {
                let [l, t, w, h, q] = b.map(|v| (v * self.scale) as i32);
                let one = CreateRoundRectRgn(l, t, l + w + 1, t + h + 1, q * 2, q * 2);
                CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
                let _ = DeleteObject(one.into());
            }
            // The window owns it now.
            SetWindowRgn(self.input, Some(all), false);
        }
    }
    /// Whether the light has to end before the window does, for the screen goes on there.
    fn edges(&mut self, at: &RECT) {
        let screen = unsafe {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromRect(at, MONITOR_DEFAULTTONEAREST), &mut i);
            i.rcMonitor
        };
        let away = (at.top > screen.top, if self.left { at.left > screen.left } else { at.right < screen.right });
        if self.away != Some(away) {
            self.away = Some(away);
            self.view.away(away);
            self.shades();
        }
    }
    /// A hand takes it.
    pub fn grab(&mut self) {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(HWND(self.window.hwnd() as _), &mut r) };
        let (x, y) = middle(self.left, self.scale);
        self.held = hand().map(|hand| (r.left + x - hand.0, r.top + y - hand.1));
    }
    /// The hand moves.
    pub fn carry(&mut self) {
        let (Some(off), Some(hand)) = (self.held, hand()) else { return };
        let at = (hand.0 + off.0, hand.1 + off.1);
        self.home = Some(at);
        let r = spot(self.home, self.left, &screen(self.home).0, self.scale);
        unsafe {
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOSIZE;
            let _ = SetWindowPos(self.input, None, r.left, r.top, 0, 0, flags);
        }
        self.glide.to(Some((r.left, r.top)), true);
        self.edges(&r);
    }
    /// The hand lets it go. Says where it stays; near its corner it goes back there.
    pub fn put_down(&mut self) -> Option<(i32, i32)> {
        if self.held.take().is_some() {
            if let Some(h) = self.home {
                let (area, scale) = screen(self.home);
                let (x, y) = middle(self.left, scale);
                // Where it really is, and not beyond the edge.
                let r = spot(self.home, self.left, &area, scale);
                let at = (r.left + x, r.top + y);
                let (first, _) = screen(None);
                let corner = spot(None, left(), &first, scale);
                let (cx, cy) = middle(left(), scale);
                let near = (corner.left + cx - h.0) as f64;
                let near = near.hypot((corner.top + cy - h.1) as f64) < 44. * scale;
                self.home = (!near).then_some(at);
            }
        }
        self.home
    }
    /// Back into its corner.
    pub fn go_home(&mut self) {
        (self.home, self.held) = (None, None);
    }
    pub fn turns(&self) -> bool {
        self.turns
    }
    /// Something else is behind it.
    pub fn shades(&mut self) {
        let now = self.behind.shades.lock().unwrap().clone();
        self.view.behind(&now);
    }
    /// Keep it in its corner and right above the wallpaper, wherever that is: at the bottom of everything, or in front
    /// of the windows while Windows shows the desktop. Or above the windows, but never on their buttons.
    /// Says whether it can be seen, if that has changed.
    pub fn look(&mut self) -> Option<bool> {
        let show = HWND(self.window.hwnd() as _);
        if self.held.is_some() {
            return None;
        }
        unsafe {
            let (area, scale) = screen(self.home);
            let left = self.home.map_or_else(left, |h| h.0 < (area.left + area.right) / 2);
            // Turned round only while nobody sees it.
            let round = left != self.left;
            if round && (!IsWindowVisible(show).as_bool() || self.glide.alpha() == 0.) {
                self.left = left;
                self.view.sided(left);
                self.away = None;
            }
            let (w, h) = ((SIZE.0 * scale).round() as i32, (SIZE.1 * scale).round() as i32);
            let corner = spot(self.home, self.left, &area, scale);
            let mut under = None;
            let place = if self.aside {
                None
            } else if self.over {
                let same = self.behind.scale.swap((scale * 1000.) as u32, Relaxed) == (scale * 1000.) as u32;
                let all = self.behind.windows.lock().unwrap().clone().filter(|_| same).unwrap_or_else(|| find(scale));
                let (big, small): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, r, _)| fills(r, &area));
                let taken: Vec<_> = big.into_iter().map(|(.., b)| b).collect();
                let place = free(corner, &area, (4. * scale) as i32, &taken).filter(|_| !film());
                // It makes way for the large ones. It would never rest if it did so for all of them, so it goes behind
                // a small one whose buttons are there.
                under = place.and_then(|at| small.into_iter().rev().find(|(.., b)| meets(b, &at))).map(|(h, ..)| HWND(h as _));
                place
            } else {
                Some(corner)
            };
            // From the front to the back, or the other way, it goes unseen.
            let hidden = !IsWindowVisible(show).as_bool();
            let turns = (left != self.left || self.over && under.is_some() != self.under) && !hidden && place.is_some();
            if turns && self.glide.alpha() > 0. {
                let _ = ShowWindow(self.input, SW_HIDE);
                self.glide.to(None, false);
                self.turns = true;
                return None;
            }
            self.under = under.is_some();
            self.turns = false;
            let Some(wanted) = place else {
                self.behind.out.store(true, Relaxed);
                if !std::mem::replace(&mut self.out, true) {
                    // Clicks belong to what is below at once.
                    let _ = ShowWindow(self.input, SW_HIDE);
                    self.glide.to(None, false);
                }
                return std::mem::replace(&mut self.seen, false).then_some(false);
            };
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            let put = |o: HWND| {
                let mut r = RECT::default();
                if GetWindowRect(o, &mut r).is_ok() && r != wanted {
                    let _ = SetWindowPos(o, None, wanted.left, wanted.top, w, h, flags | SWP_NOZORDER);
                }
            };
            put(self.input);
            let mut now = RECT::default();
            let _ = GetWindowRect(show, &mut now);
            // It glides wherever it is sent. Only on another screen, or the first time, it is there at once.
            let far = now.right - now.left != w || now.bottom - now.top != h || self.glide.alpha() == 0.;
            if far || !IsWindowVisible(show).as_bool() {
                self.glide.stop();
                put(show);
            }
            self.out = false;
            self.behind.out.store(false, Relaxed);
            self.glide.to(Some((wanted.left, wanted.top)), false);
            self.edges(&wanted);
            if scale != self.scale {
                self.scale = scale;
                self.view.scaled(scale);
                let boxes = std::mem::take(&mut self.boxes);
                self.reach(boxes);
            }
            for o in [show, self.input] {
                if !IsWindowVisible(o).as_bool() {
                    let _ = ShowWindow(o, SW_SHOWNOACTIVATE);
                }
            }
            if let Some(front) = under {
                let below = |h: HWND| GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
                if below(front) != self.input || below(self.input) != show {
                    let flags = flags | SWP_NOMOVE | SWP_NOSIZE;
                    let _ = SetWindowPos(self.input, Some(front), 0, 0, 0, 0, flags);
                    let _ = SetWindowPos(show, Some(self.input), 0, 0, 0, 0, flags);
                }
            } else if self.over {
                for o in [show, self.input] {
                    if !WINDOW_EX_STYLE(GetWindowLongW(o, GWL_EXSTYLE) as u32).contains(WS_EX_TOPMOST) {
                        let _ = SetWindowPos(o, Some(HWND_TOPMOST), 0, 0, 0, 0, flags | SWP_NOMOVE | SWP_NOSIZE);
                    }
                }
            } else {
                sink([self.input, show]);
            }
            let side = |x: f64| if self.left { SIZE.0 - x } else { x };
            let there = |(x, y): (f64, f64)| WindowFromPoint(POINT { x: wanted.left + (side(x) * scale) as i32, y: wanted.top + (y * scale) as i32 }) == self.input;
            // Before it takes clicks nobody can tell.
            let seen = self.over || self.boxes.is_empty() || SPOTS.into_iter().any(there);
            self.behind.covered.store(!seen, Relaxed);
            (std::mem::replace(&mut self.seen, seen) != seen).then_some(seen)
        }
    }
}
impl<P: Page> Drop for Desk<P> {
    fn drop(&mut self) {
        self.glide.stop();
        self.behind.end.store(true, Relaxed);
        let _ = unsafe { DestroyWindow(self.input) };
        INSIDE.store(false, Relaxed);
        MOVED.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_place_left_of_the_window_is_not_far_to_the_right() {
        assert_eq!(point(0x0010_0020), (32, 16));
        assert_eq!(point(((-5i16 as u16 as isize) << 16) | -3i16 as u16 as isize), (-3, -5));
    }
    #[test]
    fn it_glides_and_does_not_overshoot() {
        let mut s = Spring { at: 0., speed: 0. };
        let (mut before, mut largest, mut frames) = (0., 0f64, 0);
        while !s.rests(120.) {
            s.go(120., 9., 1. / 60.);
            assert!(s.at >= before && s.at <= 120.01, "{s:?}");
            largest = largest.max(s.at - before);
            (before, frames) = (s.at, frames + 1);
        }
        assert!(largest < 8., "a jump of {largest}");
        assert!((30..75).contains(&frames), "{frames} pictures");
        // Sent back on its way, it does not stop at once.
        let mut s = Spring { at: 0., speed: 0. };
        (0..8).for_each(|_| s.go(120., 9., 1. / 60.));
        let turned = s.at;
        s.go(0., 9., 1. / 60.);
        assert!(s.at > turned);
    }
    #[test]
    fn what_is_written_is_dark_on_bright_things() {
        // Every fourth point belongs to the letters.
        let page = |back: f32, ink: f32| Shades((0..Shades::W * Shades::H).map(|i| if i % 4 == 0 { ink } else { back }).collect());
        let word = [100., 140., 60., 23.];
        for (now, sure) in [(false, false), (true, false), (false, true), (true, true)] {
            assert!(page(1., !now as u8 as f32).light(word, now, sure) && !page(0.05, !now as u8 as f32).light(word, now, sure));
            assert_eq!(page(0.5, 0.5).light(word, now, sure), now, "in between it stays as it is");
            assert_eq!(Shades::default().light(word, now, sure), now, "nobody knows");
        }
        assert!(page(0., 0.).other(&page(1., 1.)) && !page(0.5, 0.).other(&page(0.55, 0.)));
        assert_eq!(page(1., 0.).0.len(), 92 * 54);
    }
    #[test]
    #[ignore = "looks at the screen"]
    fn how_long_a_look_takes() {
        let at = Instant::now();
        (0..20).for_each(|_| assert!(Shades::take(&RECT { left: 1200, top: 50, right: 1660, bottom: 320 }).is_some()));
        println!("{:?} each", at.elapsed() / 20);
    }
    #[test]
    fn only_large_windows_move_it() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let area = r(0, 0, 1000, 800);
        assert!(fills(&r(-8, -8, 1008, 808), &area) && fills(&r(500, 0, 1000, 800), &area));
        assert!(!fills(&r(40, 100, 800, 700), &area) && !fills(&r(500, 0, 1000, 400), &area));
    }
    #[test]
    fn it_stays_where_it_is_put() {
        let area = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let of = |home, left| spot(home, left, &area, 1.);
        assert_eq!(of(None, false), RECT { left: 1460, top: 0, right: 1920, bottom: 270 });
        assert_eq!(of(None, true).left, 0);
        for (home, left) in [((1000, 500), false), ((400, 500), true)] {
            let (r, m) = (of(Some(home), left), middle(left, 1.));
            assert_eq!((r.left + m.0, r.top + m.1), home);
        }
        // Not beyond the edges.
        let r = of(Some((5000, 5000)), false);
        assert_eq!((r.right, r.top), (1920, 1032 - 225));
        assert_eq!((of(Some((-50, -50)), true).left, of(Some((-50, -50)), true).top), (0, 0));
        // On a second screen to the left of the first.
        let r = spot(Some((-900, 300)), true, &RECT { left: -1920, top: 0, right: 0, bottom: 1080 }, 1.);
        assert_eq!(r.left + 86, -900);
    }
    #[test]
    fn it_is_never_on_the_buttons_of_a_window() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let area = r(0, 0, 1000, 800);
        let corner = |h| r(600, 0, 1000, h);
        assert_eq!(free(r(0, 0, 400, 200), &area, 4, &[r(0, 0, 160, 44)]), Some(r(0, 48, 400, 248)), "in Arabic");
        assert_eq!(free(corner(200), &area, 4, &[]), Some(r(600, 0, 1000, 200)));
        // A window that fills the screen, and a smaller one whose buttons are right below that.
        let both = [r(700, 150, 860, 260), r(840, 0, 1000, 44)];
        assert_eq!(free(corner(200), &area, 4, &both), Some(r(600, 264, 1000, 464)));
        assert_eq!(free(corner(200), &area, 4, &[r(100, 0, 260, 44)]), Some(r(600, 0, 1000, 200)), "far away");
        assert_eq!(free(corner(600), &area, 4, &both), None, "no room left");
    }
}
