//! Songs, by the names they are kept under. `--play` asks for one of the queue. If a player is open already it is
//! told, so there is never a second one. The same goes for somebody who opens the program again. Only songs in the queue can be asked for.
use crate::{name::key, Action};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tao::event_loop::EventLoopProxy;
use windows::{
    core::{w, Result, HSTRING},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
        UI::WindowsAndMessaging::*,
    },
};

const PLAY: usize = 0x5250_4c59;
/// Show the window, and add these files.
const OPEN: usize = 0x5250_4c5a;
static PLAYER: Mutex<Option<EventLoopProxy<Action>>> = Mutex::new(None);

/// Title and artist.
pub fn names(path: &Path) -> (String, String) {
    crate::name::clean(&path.file_stem().unwrap_or_default().to_string_lossy())
}
/// The same for the name as it is. Covers are kept under it.
pub fn file_id(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let (artist, title) = name.split_once(" - ").unwrap_or(("", &name));
    key(title, artist)
}
pub fn is(path: &Path, id: &str) -> bool {
    self::id(path) == id || file_id(path) == id
}
/// What everything else about a song is kept under.
pub fn id(path: &Path) -> String {
    let (title, artist) = names(path);
    key(&title, &artist)
}
/// Players that keep their queue in different places are strangers to each other.
fn class(dir: &Path) -> HSTRING {
    HSTRING::from(format!("RustyMusic-{}", key(&dir.to_string_lossy().to_lowercase(), "")))
}

/// Ask the player that is open; false if there is none.
pub fn ask(dir: &Path, id: &str) -> bool {
    tell(dir, PLAY, id)
}
/// The same for its window, with files that are to be added.
pub fn open(dir: &Path, files: &[PathBuf]) -> bool {
    let files: Vec<_> = files.iter().map(|f| std::path::absolute(f).unwrap_or_else(|_| f.clone())).collect();
    serde_json::to_string(&files).is_ok_and(|list| tell(dir, OPEN, &list))
}
fn tell(dir: &Path, what: usize, text: &str) -> bool {
    unsafe {
        let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), None, &class(dir), None) else { return false };
        let data = COPYDATASTRUCT { dwData: what, cbData: text.len() as u32, lpData: text.as_ptr() as _ };
        let mut heard = 0;
        // Only who was opened last may put a window in front.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut heard));
        heard == 1
    }
}
/// Hear what others ask for, as long as this thread takes messages.
pub fn listen(dir: &Path, player: EventLoopProxy<Action>) -> Result<()> {
    *PLAYER.lock().unwrap() = Some(player);
    let name = class(dir);
    unsafe {
        let module = GetModuleHandleW(None)?;
        let c = WNDCLASSW { lpfnWndProc: Some(hear), hInstance: module.into(), lpszClassName: windows::core::PCWSTR(name.as_ptr()), ..Default::default() };
        RegisterClassW(&c);
        CreateWindowExW(WINDOW_EX_STYLE(0), &name, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None)?;
    }
    Ok(())
}
extern "system" fn hear(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m != WM_COPYDATA || l.0 == 0 {
        return unsafe { DefWindowProcW(h, m, w, l) };
    }
    // Windows has copied it here and keeps it until this returns.
    let (what, text) = unsafe {
        let d = &*(l.0 as *const COPYDATASTRUCT);
        if d.lpData.is_null() || d.cbData > 1 << 20 {
            return LRESULT(0);
        }
        (d.dwData, String::from_utf8_lossy(std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize)).into_owned())
    };
    let wish = match what {
        PLAY if text.len() == 16 => Action::Play(text),
        OPEN => match serde_json::from_str(&text) {
            Ok(files) => Action::Open(files),
            Err(_) => return LRESULT(0),
        },
        _ => return LRESULT(0),
    };
    let told = PLAYER.lock().ok().and_then(|p| p.as_ref().map(|p| p.send_event(wish).is_ok()));
    LRESULT((told == Some(true)) as isize)
}

/// Whether other windows leave anything of this one to be seen.
pub fn in_sight(h: isize) -> bool {
    use windows::Win32::Foundation::{POINT, RECT};
    let h = HWND(h as _);
    let mut r = RECT::default();
    unsafe {
        if IsIconic(h).as_bool() {
            return false;
        }
        if GetWindowRect(h, &mut r).is_err() {
            return true;
        }
        // Close enough together that no useful part of it falls between two points.
        let at = |a: i32, b: i32, i: i32, n: i32| a + 12 + (b - a - 24) * i / n;
        (0..=8).any(|i| (0..=6).any(|j| GetAncestor(WindowFromPoint(POINT { x: at(r.left, r.right, i, 8), y: at(r.top, r.bottom, j, 6) }), GA_ROOT) == h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_told_apart() {
        assert_eq!(id(Path::new("C:/m/Some One - A Song.mp3")), key("A Song", "Some One"));
        assert_eq!(id(Path::new("One - Two - Three.flac")), key("Two - Three", "One"));
        assert_eq!(id(Path::new("Untitled.wav")), key("Untitled", ""));
    }
}
