//! The icon beside the clock while the player goes on without its window.
use crate::Action;
use std::sync::Mutex;
use tao::event_loop::EventLoopProxy;
use windows::{
    core::{w, Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW},
            WindowsAndMessaging::*,
        },
    },
};

const CLASS: PCWSTR = w!("RustyMusicTray");
const TOUCHED: u32 = WM_APP + 1;
/// What the menu says, and what the page is told then.
const MENU: [(PCWSTR, &str); 5] = [(w!("Open Rusty Music"), "open"), (w!("Play or pause"), "play"), (w!("Next"), "next"), (w!("Previous"), "prev"), (w!("Quit"), "quit")];

static PLAYER: Mutex<Option<EventLoopProxy<Action>>> = Mutex::new(None);
/// What Windows says when the taskbar is new and every icon has to come again.
static AGAIN: Mutex<u32> = Mutex::new(0);

pub struct Tray(HWND);

fn tell(what: &'static str) {
    if let Some(p) = PLAYER.lock().unwrap().as_ref() {
        let _ = p.send_event(Action::Tray(what));
    }
}
fn about(h: HWND) -> NOTIFYICONDATAW {
    let mut d =
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP, uCallbackMessage: TOUCHED, ..Default::default() };
    write(&mut d.szTip, "Rusty Music");
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let module = GetModuleHandleW(None).unwrap_or_default();
        // Shared ones are Windows' to remove.
        d.hIcon = LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, x, y, LR_SHARED).map(|i| HICON(i.0)).unwrap_or_default();
    }
    d
}
fn write(to: &mut [u16], text: &str) {
    let last = to.len() - 1;
    for (a, b) in to[..last].iter_mut().zip(text.encode_utf16()) {
        *a = b;
    }
}
fn menu(h: HWND) -> Result<()> {
    unsafe {
        let m = CreatePopupMenu()?;
        for (i, (text, what)) in MENU.iter().enumerate() {
            if *what == "quit" {
                AppendMenuW(m, MF_SEPARATOR, 0, None)?;
            }
            AppendMenuW(m, MF_STRING, i + 1, *text)?;
        }
        SetMenuDefaultItem(m, 1, 0)?;
        let mut p = POINT::default();
        GetCursorPos(&mut p)?;
        // Or it would stay when somebody clicks elsewhere.
        let _ = SetForegroundWindow(h);
        let chosen = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
        if let Some((_, what)) = (chosen.0 as usize).checked_sub(1).and_then(|i| MENU.get(i)) {
            tell(what);
        }
    }
    Ok(())
}
extern "system" fn hear(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match (m, l.0 as u32) {
        (TOUCHED, WM_LBUTTONUP | NIN_BALLOONUSERCLICK) => tell("open"),
        (TOUCHED, WM_RBUTTONUP) => drop(menu(h)),
        _ if m != 0 && m == *AGAIN.lock().unwrap() => drop(unsafe { Shell_NotifyIconW(NIM_ADD, &about(h)) }),
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    }
    LRESULT(0)
}
/// A click on the message.
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

impl Tray {
    pub fn new(player: EventLoopProxy<Action>) -> Result<Tray> {
        *PLAYER.lock().unwrap() = Some(player);
        unsafe {
            *AGAIN.lock().unwrap() = RegisterWindowMessageW(w!("TaskbarCreated"));
            let module = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
            // Never shown, but not one for messages only: those do not hear of a new taskbar.
            let h = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, &HSTRING::from("Rusty Music"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None)?;
            // Without a taskbar it comes when there is one.
            let _ = Shell_NotifyIconW(NIM_ADD, &about(h));
            Ok(Tray(h))
        }
    }
    /// Say where the player has gone.
    pub fn explain(&self) {
        self.tell("Rusty Music keeps playing", "Click this icon to open it again, or right-click it to quit.");
    }
    pub fn tell(&self, title: &str, text: &str) {
        let mut d = about(self.0);
        d.uFlags |= NIF_INFO;
        d.dwInfoFlags = NIIF_USER;
        write(&mut d.szInfoTitle, title);
        write(&mut d.szInfo, text);
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &about(self.0));
            let _ = DestroyWindow(self.0);
        }
    }
}
