//! The record on the desktop: right above the wallpaper and behind every other window. One window shows it and lets
//! every click through; another one is invisible and takes the clicks, but only where there is something to click.
//! What it looks like, and what a click means, is up to its page. Parts are (c) 2026 Smooth contributors, under the
//! MIT licence in LICENSE-MIT.
use crate::Action;
use std::sync::{
    atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed},
    Mutex,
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
            Dwm::{DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK},
            Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, ScreenToClient, SetWindowRgn, RGN_OR},
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Accessibility::{SetWinEventHook, HWINEVENTHOOK},
            Controls::WM_MOUSELEAVE,
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            WindowsAndMessaging::*,
        },
    },
};
use wry::WebView;

/// As large as the page is, in units of the interface.
const SIZE: (f64, f64) = (460., 270.);
/// Points on the record and on the buttons, to see whether other windows cover them.
const SPOTS: [(f64, f64); 7] = [(374., 86.), (330., 86.), (418., 86.), (374., 42.), (374., 130.), (206., 113.), (278., 113.)];
const CLASS: PCWSTR = w!("RustyMusicRecord");

static PLAYER: Mutex<Option<EventLoopProxy<Action>>> = Mutex::new(None);
/// Where the pointer is, and whether the page was told to look there.
static AT: AtomicIsize = AtomicIsize::new(0);
static MOVED: AtomicBool = AtomicBool::new(false);
static INSIDE: AtomicBool = AtomicBool::new(false);

pub struct Desk {
    pub view: WebView,
    window: Window,
    input: HWND,
    scale: f64,
    boxes: Vec<[f64; 5]>,
    seen: bool,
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
/// Whether the shell called Smooth has its own record there. Two of them would be on top of each other.
pub fn taken() -> bool {
    let mut after = None;
    unsafe {
        while let Ok(h) = FindWindowExW(None, after, w!("SmoothShell"), None) {
            // Everything else it shows is above the windows.
            if WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32) & WS_EX_TOPMOST == WINDOW_EX_STYLE(0) {
                return true;
            }
            after = Some(h);
        }
    }
    false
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

impl Desk {
    pub fn new(target: &EventLoopWindowTarget<Action>, page: impl FnOnce(&Window) -> wry::Result<WebView>) -> Result<Desk, Box<dyn std::error::Error>> {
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
            SetLayeredWindowAttributes(show, COLORREF(0), 255, LWA_ALPHA)?;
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
        let mut desk = Desk { view, window, input, scale: 0., boxes: vec![], seen: true };
        desk.look();
        unsafe {
            let _ = ShowWindow(show, SW_SHOWNOACTIVATE);
            let _ = ShowWindow(input, SW_SHOWNOACTIVATE);
        }
        desk.look();
        Ok(desk)
    }
    pub fn scale(&self) -> f64 {
        self.scale
    }
    /// Take clicks in these rounded boxes only: left, top, width, height and radius.
    pub fn reach(&mut self, boxes: Vec<[f64; 5]>) {
        self.boxes = boxes;
        unsafe {
            let all = CreateRectRgn(0, 0, 0, 0);
            for b in &self.boxes {
                let [l, t, w, h, q] = b.map(|v| (v * self.scale) as i32);
                let one = CreateRoundRectRgn(l, t, l + w + 1, t + h + 1, q * 2, q * 2);
                CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
                let _ = DeleteObject(one.into());
            }
            // The window owns it now.
            SetWindowRgn(self.input, Some(all), false);
        }
    }
    /// Keep it in its corner and right above the wallpaper, wherever that is: at the bottom of everything, or in front
    /// of the windows while Windows shows the desktop. Says whether it can be seen, if that has changed.
    pub fn look(&mut self) -> Option<bool> {
        let show = HWND(self.window.hwnd() as _);
        let scale = self.window.primary_monitor().map_or(1., |m| m.scale_factor());
        unsafe {
            let mut area = RECT::default();
            let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as _), Default::default());
            let (w, h) = ((SIZE.0 * scale).round() as i32, (SIZE.1 * scale).round() as i32);
            let wanted = RECT { left: area.right - w, top: area.top, right: area.right, bottom: area.top + h };
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            for o in [show, self.input] {
                let mut r = RECT::default();
                if GetWindowRect(o, &mut r).is_ok() && r != wanted {
                    let _ = SetWindowPos(o, None, wanted.left, wanted.top, w, h, flags | SWP_NOZORDER);
                }
            }
            if scale != self.scale {
                self.scale = scale;
                let boxes = std::mem::take(&mut self.boxes);
                self.reach(boxes);
            }
            if let Some(desk) = wallpaper() {
                let above = |h: HWND| GetWindow(h, GW_HWNDPREV).unwrap_or_default();
                if above(desk) != show || above(show) != self.input {
                    let mut under = above(desk);
                    while under == show || under == self.input {
                        under = above(under);
                    }
                    let flags = flags | SWP_NOMOVE | SWP_NOSIZE;
                    let _ = SetWindowPos(self.input, Some(if under.is_invalid() { HWND_TOP } else { under }), 0, 0, 0, 0, flags);
                    let _ = SetWindowPos(show, Some(self.input), 0, 0, 0, 0, flags);
                }
            }
            let there = |(x, y): (f64, f64)| WindowFromPoint(POINT { x: wanted.left + (x * scale) as i32, y: wanted.top + (y * scale) as i32 }) == self.input;
            // Before it takes clicks nobody can tell.
            let seen = self.boxes.is_empty() || SPOTS.into_iter().any(there);
            (std::mem::replace(&mut self.seen, seen) != seen).then_some(seen)
        }
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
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
}
