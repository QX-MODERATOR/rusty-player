//! What the menu of a song can do with its file.
use lofty::{
    file::{AudioFile, TaggedFileExt},
    tag::{Accessor, ItemKey},
};
use serde_json::{json, Value};
use std::{
    fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows::{
    core::{w, Error, Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::{GlobalFree, E_FAIL, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData},
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
        },
        UI::{
            Shell::{
                ILCreateFromPathW, ILFree, SHFileOperationW, SHOpenFolderAndSelectItems, ShellExecuteW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
};

const TEXT: u32 = 13;
const FILES: u32 = 15;
const PIXELS: u32 = 8;

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().collect()
}
pub fn reveal(p: &Path) -> Result<()> {
    unsafe {
        let item = ILCreateFromPathW(&HSTRING::from(p.as_os_str()));
        if item.is_null() {
            return Err(Error::from(E_FAIL));
        }
        let done = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        done
    }
}
fn execute(verb: PCWSTR, what: &HSTRING) -> Result<()> {
    let r = unsafe { ShellExecuteW(None, verb, what, None, None, SW_SHOWNORMAL) };
    // An old promise: anything above 32 is success.
    if r.0 as usize > 32 {
        Ok(())
    } else {
        Err(Error::from(E_FAIL))
    }
}
/// Windows asks with which program.
pub fn open_with(p: &Path) -> Result<()> {
    execute(w!("openas"), &HSTRING::from(p.as_os_str()))
}
pub fn browse(url: &str) -> Result<()> {
    execute(w!("open"), &HSTRING::from(url))
}
pub fn find_online(p: &Path) -> Result<()> {
    if let Some(link) = crate::web::link(p) {
        return browse(&link);
    }
    let (title, artist) = crate::remote::names(p);
    execute(w!("open"), &HSTRING::from(format!("https://www.youtube.com/results?search_query={}", escape(format!("{artist} {title}").trim()))))
}
pub fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn to_clipboard(h: isize, format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        OpenClipboard(Some(HWND(h as _)))?;
        let put = || -> Result<()> {
            EmptyClipboard()?;
            let m = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let to = GlobalLock(m) as *mut u8;
            if to.is_null() {
                let _ = GlobalFree(Some(m));
                return Err(Error::from(E_FAIL));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
            let _ = GlobalUnlock(m);
            // From here on it belongs to Windows, unless that fails.
            SetClipboardData(format, Some(HANDLE(m.0))).map(|_| ()).inspect_err(|_| {
                let _ = GlobalFree(Some(m));
            })
        };
        let done = put();
        let _ = CloseClipboard();
        done
    }
}
fn bytes(words: impl IntoIterator<Item = u16>) -> Vec<u8> {
    words.into_iter().flat_map(u16::to_le_bytes).collect()
}
pub fn copy_text(h: isize, s: &str) -> Result<()> {
    to_clipboard(h, TEXT, &bytes(s.encode_utf16().chain([0])))
}
/// The words in the clipboard.
pub fn paste_text(h: isize) -> Option<String> {
    unsafe {
        OpenClipboard(Some(HWND(h as _))).ok()?;
        let read = || {
            let m = HGLOBAL(GetClipboardData(TEXT).ok()?.0);
            let from = GlobalLock(m) as *const u16;
            if from.is_null() {
                return None;
            }
            let most = GlobalSize(m) / 2;
            let words = std::slice::from_raw_parts(from, most);
            let text = String::from_utf16_lossy(&words[..words.iter().position(|c| *c == 0).unwrap_or(most)]);
            let _ = GlobalUnlock(m);
            Some(text)
        };
        let text = read();
        let _ = CloseClipboard();
        text
    }
}
/// The file itself, to paste it in a folder or a message.
pub fn copy_file(h: isize, p: &Path) -> Result<()> {
    to_clipboard(h, FILES, &dropped(p))
}
/// A picture, given as BGRA.
pub fn copy_picture(h: isize, size: (u32, u32), bgra: &[u8]) -> Result<()> {
    to_clipboard(h, PIXELS, &pixels(size, bgra))
}
/// As programs exchange pictures: a head, then the rows from the last to the first, three bytes for each point.
fn pixels((w, h): (u32, u32), bgra: &[u8]) -> Vec<u8> {
    let long = (w as usize * 3).next_multiple_of(4);
    let head = [40, w, h, 1 | 24 << 16, 0, (long * h as usize) as u32, 0, 0, 0, 0];
    let mut b: Vec<u8> = head.iter().flat_map(|n| n.to_le_bytes()).collect();
    for row in bgra.chunks_exact(w as usize * 4).rev() {
        b.extend(row.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]));
        b.resize(b.len() + long - w as usize * 3, 0);
    }
    b
}
fn dropped(p: &Path) -> Vec<u8> {
    // DROPFILES: where the names begin, a point, whether it counts, and that they are UTF-16.
    let mut b: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    b.extend(bytes(wide(p).into_iter().chain([0, 0])));
    b
}

/// Into the recycle bin. Windows asks first if the drive has none.
pub fn recycle(h: isize, p: &Path) -> bool {
    let from: Vec<u16> = wide(p).into_iter().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND(h as _),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_WANTNUKEWARNING).0 as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() && !p.exists() }
}

/// Another name in the same folder, with the same ending.
pub fn rename(p: &Path, name: &str) -> io::Result<PathBuf> {
    let name: String = name.chars().filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c)).collect();
    let name = name.trim().trim_end_matches('.').trim_end();
    if name.is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let ending = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let to = p.with_file_name(format!("{name}{ending}"));
    // Only its capitals may change; another file is never replaced.
    let same = to.to_string_lossy().to_lowercase() == p.to_string_lossy().to_lowercase();
    if !same && to.exists() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(p, &to)?;
    Ok(to)
}

/// What there is to know about it, as rows of a name and a value.
pub fn details(p: &Path) -> Value {
    let mut rows: Vec<(&str, String)> = vec![];
    let file = lofty::read_from_path(p).ok();
    if let Some(t) = file.as_ref().and_then(|f| f.primary_tag().or(f.first_tag())) {
        let text = |k: ItemKey| t.get_string(k).map(str::to_owned);
        for (name, value) in [
            ("Title", t.title().map(Into::into)),
            ("Artist", t.artist().map(Into::into)),
            ("Album", t.album().map(Into::into)),
            ("Genre", t.genre().map(Into::into)),
            ("Year", text(ItemKey::Year).or_else(|| text(ItemKey::RecordingDate))),
        ] {
            rows.extend(value.filter(|v: &String| !v.trim().is_empty()).map(|v| (name, v)));
        }
    }
    if let Some(f) = &file {
        let a = f.properties();
        let s = a.duration().as_secs();
        if s > 0 {
            rows.push(("Length", format!("{}:{:02}", s / 60, s % 60)));
        }
        let sound = [
            a.audio_bitrate().filter(|b| *b > 0).map(|b| format!("{b} kbps")),
            a.sample_rate().map(|r| format!("{} kHz", r as f32 / 1000.0)),
            a.channels().map(|c| match c {
                1 => "mono".into(),
                2 => "stereo".into(),
                c => format!("{c} channels"),
            }),
        ];
        rows.push(("Sound", sound.into_iter().flatten().collect::<Vec<_>>().join(", ")));
    }
    let size = fs::metadata(p).map(|m| m.len()).ok();
    rows.push(("Size", size.map_or("The file is missing".into(), |b| format!("{:.1} MB", b as f64 / 1048576.0))));
    rows.push(("Folder", p.parent().map(|d| d.display().to_string()).unwrap_or_default()));
    rows.retain(|r| !r.1.is_empty());
    json!(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_goes_upside_down() {
        // Two rows of one point: the lower one comes first, and each is filled up to four bytes.
        let b = pixels((1, 2), &[1, 2, 3, 255, 4, 5, 6, 255]);
        assert_eq!((b.len(), &b[40..]), (48, &[4, 5, 6, 0, 1, 2, 3, 0][..]));
        assert_eq!((b[0], b[14], b[20]), (40, 24, 8));
    }
    #[test]
    fn a_file_gets_a_new_name_and_never_replaces_another() {
        let dir = std::env::temp_dir().join(format!("rusty-name-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.mp3"), dir.join("b.mp3"));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        assert!(rename(&a, "b").is_err() && rename(&a, " ?.. ").is_err());
        assert_eq!(fs::read(&b).unwrap(), b"b");
        let c = rename(&a, r"..\New: Artist - Song. ").unwrap();
        assert_eq!(c, dir.join("..New Artist - Song.mp3"));
        assert_eq!(rename(&c, "..NEW Artist - Song").unwrap(), dir.join("..NEW Artist - Song.mp3"));
        fs::remove_dir_all(dir).unwrap();
    }
    /// On a window station of its own, so the clipboard of whoever runs this is left alone.
    #[test]
    fn the_clipboard_gets_text_and_files() {
        use windows::Win32::{
            System::{DataExchange::GetClipboardData, StationsAndDesktops::*},
            UI::{Shell::*, WindowsAndMessaging::*},
        };
        std::thread::spawn(|| unsafe {
            let all = 0x1000_0000;
            let before = GetProcessWindowStation().unwrap();
            let own = CreateWindowStationW(None, 0, all, None).unwrap();
            SetProcessWindowStation(own).unwrap();
            let desk = CreateDesktopW(w!("rusty"), None, None, DESKTOP_CONTROL_FLAGS(0), all, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None).unwrap();
            let id = h.0 as isize;
            copy_text(id, "Ünü – a").unwrap();
            OpenClipboard(Some(h)).unwrap();
            let m = GetClipboardData(TEXT).unwrap();
            assert_eq!(PCWSTR(GlobalLock(windows::Win32::Foundation::HGLOBAL(m.0)) as _).to_string().unwrap(), "Ünü – a");
            CloseClipboard().unwrap();
            copy_file(id, Path::new(r"C:\Music\Ünü.mp3")).unwrap();
            OpenClipboard(Some(h)).unwrap();
            let m = GetClipboardData(FILES).unwrap();
            let mut name = [0; 64];
            assert_eq!(DragQueryFileW(HDROP(m.0), u32::MAX, None), 1);
            let n = DragQueryFileW(HDROP(m.0), 0, Some(&mut name)) as usize;
            assert_eq!(String::from_utf16_lossy(&name[..n]), r"C:\Music\Ünü.mp3");
            CloseClipboard().unwrap();
            SetProcessWindowStation(before).unwrap();
        })
        .join()
        .unwrap();
    }
    #[test]
    fn what_goes_to_other_programs() {
        assert_eq!(escape("Ünü & co"), "%C3%9Cn%C3%BC%20%26%20co");
        let b = dropped(Path::new("C:\\a"));
        assert_eq!((b[0], b[16], b.len()), (20, 1, 20 + 6 * 2));
    }
}
