//! If the program ends by itself, it leaves a note of where that was. The next time it opens it offers to save that,
//! with what it said last. Nothing of it is sent anywhere.
use std::{
    fs,
    io::Write,
    os::windows::io::IntoRawHandle,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{HANDLE, HMODULE},
        System::{
            Console::{GetStdHandle, SetStdHandle, STD_ERROR_HANDLE},
            Diagnostics::Debug::{RtlCaptureStackBackTrace, SetUnhandledExceptionFilter, EXCEPTION_POINTERS},
            LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT},
            Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
        },
        UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR},
    },
};

static DIR: OnceLock<PathBuf> = OnceLock::new();
/// So much of what it said is worth reading.
const LINES: usize = 60;
const LARGE: u64 = 1 << 20;

/// Watch over it from now on. What is left of the last time, if that ended badly.
pub fn start(dir: &Path) -> Option<String> {
    let (crash, log) = (dir.join("crash.txt"), dir.join("log.txt"));
    let left = fs::read(&crash).ok().map(|what| whole(&String::from_utf8_lossy(&what), &log));
    let _ = fs::remove_file(crash);
    let _ = DIR.set(dir.into());
    let _ = fs::rename(&log, dir.join("log.old.txt"));
    // A program with a window has nobody to talk to, unless it was started by one that listens.
    if unsafe { GetStdHandle(STD_ERROR_HANDLE) }.map_or(true, |h| h.is_invalid()) {
        if let Ok(f) = fs::OpenOptions::new().create(true).append(true).open(log) {
            let _ = unsafe { SetStdHandle(STD_ERROR_HANDLE, HANDLE(f.into_raw_handle())) };
        }
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        // Other threads may fail and the program goes on, unless Windows was waiting for them.
        let text = info.to_string();
        if std::thread::current().name() == Some("main") || text.contains("cannot unwind") {
            note(&text);
        }
    }));
    unsafe { SetUnhandledExceptionFilter(Some(fell)) };
    left
}
/// Say why it cannot open.
pub fn tell(why: &str) {
    let text = format!("Rusty Music cannot open on this PC.\n\n{why}\n\nIt needs Windows 11, or Windows 10 version 1903 or newer. This one has build {}.", build());
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Rusty Music"), MB_ICONERROR) };
}
/// Something went wrong outside of Rust. Windows does the rest.
unsafe extern "system" fn fell(why: *const EXCEPTION_POINTERS) -> i32 {
    if let Some(r) = why.as_ref().and_then(|w| w.ExceptionRecord.as_ref()) {
        note(&format!("Windows ended it: {:#010x} at {}", r.ExceptionCode.0, place(r.ExceptionAddress as usize)));
    }
    0
}
/// In which file that is, and how far into it, which is the same on every PC.
fn place(at: usize) -> String {
    let (mut module, mut name) = (HMODULE::default(), [0u16; 260]);
    let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    if unsafe { GetModuleHandleExW(how, PCWSTR(at as *const u16), &mut module) }.is_err() {
        return format!("{at:#x}");
    }
    let long = unsafe { GetModuleFileNameW(Some(module), &mut name) } as usize;
    let name = String::from_utf16_lossy(&name[..long]);
    format!("{}+{:x}", name.rsplit('\\').next().unwrap_or_default(), at - module.0 as usize)
}
fn note(what: &str) {
    let Some(dir) = DIR.get() else { return };
    let mut frames = [std::ptr::null_mut(); 48];
    let n = unsafe { RtlCaptureStackBackTrace(0, &mut frames, None) } as usize;
    let way: Vec<String> = frames[..n].iter().map(|f| place(*f as usize)).collect();
    // One thing may lead to another, and the first is what matters.
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.txt")) {
        let _ = writeln!(f, "{what}\nThe way there:\n  {}\n", way.join("\n  "));
    }
}
/// What somebody can give to those who help.
fn whole(what: &str, log: &Path) -> String {
    let said = fs::read(log).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    let lines: Vec<&str> = said.lines().collect();
    let last = lines[lines.len().saturating_sub(LINES)..].join("\n");
    let last = if last.trim().is_empty() { "nothing" } else { &last };
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    hide(&format!("Rusty Music {} · Windows {}\n\n{}\n\nWhat it said last:\n{last}\n", env!("CARGO_PKG_VERSION"), build(), what.trim()), &home)
}
/// The same without anything having gone wrong.
pub fn now(dir: &Path) -> String {
    whole("Asked for in the settings.", &dir.join("log.txt"))
}
/// The log does not grow for ever.
pub fn trim(dir: &Path) {
    let log = dir.join("log.txt");
    if fs::metadata(&log).is_ok_and(|m| m.len() > LARGE) {
        let _ = fs::OpenOptions::new().write(true).open(log).and_then(|f| f.set_len(0));
    }
}
/// Nobody has to know what the user is called, nor what stands behind an address.
fn hide(text: &str, home: &str) -> String {
    let low = text.to_ascii_lowercase();
    let homes: Vec<String> = [home.to_owned(), home.replace('\\', "\\\\"), home.replace('\\', "/")].iter().filter(|h| h.len() > 3).map(|h| h.to_ascii_lowercase()).collect();
    let (mut out, mut i) = (String::with_capacity(text.len()), 0);
    // Whether this is within an address, and within what it asks for.
    let (mut link, mut asks) = (false, false);
    while let Some(c) = text[i..].chars().next() {
        if let Some(h) = homes.iter().find(|h| low[i..].starts_with(h.as_str())) {
            out.push('~');
            i += h.len();
            continue;
        }
        link = !c.is_whitespace() && !matches!(c, '"' | ')' | '\'') && (link || low[i..].starts_with("http"));
        asks &= link;
        if link && c == '?' {
            asks = true;
            out.push_str("?…");
        }
        if !asks {
            out.push(c);
        }
        i += c.len_utf8();
    }
    out
}
fn build() -> String {
    let (mut text, mut long) = ([0u16; 32], 64u32);
    let key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut long)) };
    if read.is_err() {
        return "?".into();
    }
    String::from_utf16_lossy(&text[..(long as usize / 2).saturating_sub(1)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    #[test]
    fn a_report_says_nothing_about_the_user() {
        let home = r"C:\Users\Someone";
        let text = "Cannot read c:\\users\\someone\\Music\\ا.mp3 \"C:\\\\Users\\\\Someone\\\\x\"\nno https://a.b/c?key=1&d=2 more? yes";
        assert_eq!(hide(text, home), "Cannot read ~\\Music\\ا.mp3 \"~\\\\x\"\nno https://a.b/c?… more? yes");
        assert_eq!(hide("a", ""), "a");
    }
    #[test]
    fn a_place_has_a_name() {
        let kernel = unsafe { GetModuleHandleW(w!("kernel32.dll")) }.unwrap().0 as usize;
        assert_eq!(place(kernel + 0x1234).to_lowercase(), "kernel32.dll+1234");
        assert_eq!(place(0x10), "0x10");
        assert!(place(place as *const () as usize).starts_with("rusty_music-"));
    }
    #[test]
    fn it_has_what_was_said_last() {
        let log = std::env::temp_dir().join(format!("rusty-log-{}.txt", std::process::id()));
        fs::write(&log, (0..100).map(|i| format!("line {i}\n")).collect::<String>()).unwrap();
        let r = whole("It fell.", &log);
        assert!(r.contains("It fell.") && r.contains("line 99") && r.contains("line 40") && !r.contains("line 39"));
        assert!(build().parse::<u32>().is_ok_and(|b| b > 20000));
        fs::remove_file(log).unwrap();
    }
}
