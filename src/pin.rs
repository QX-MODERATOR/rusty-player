//! The button in the taskbar. Windows asks the user itself, and says no to programs that are not in the
//! start menu, that have no name of their own there, or whose window is not in front.
use crate::Action;
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};
use tao::event_loop::EventLoopProxy;
use windows::{
    core::{factory, Interface, Result, GUID, HSTRING},
    Win32::{
        Foundation::{E_ACCESSDENIED, PROPERTYKEY},
        System::Com::{CoCreateInstance, IPersistFile, StructuredStorage::PROPVARIANT, CLSCTX_INPROC_SERVER, STGM_READ},
        System::Ole::OleInitialize,
        UI::Shell::{FOLDERID_Programs, IShellLinkW, PropertiesSystem::IPropertyStore, SHGetKnownFolderPath, SetCurrentProcessExplicitAppUserModelID, ShellLink, KF_FLAG_DEFAULT},
    },
    UI::Shell::{ITaskbarManagerDesktopAppSupportStatics, TaskbarManager},
};

/// The name Windows knows this program by, wherever its file is and whatever that is called, and the one in the
/// start menu. They never change, or what is pinned would be another program.
pub type Name = (&'static str, &'static str);
pub const PLAYER: Name = ("RustyMusic.Player", "Rusty Music");
/// The same, as a file of its own beside the player with a page.
pub const NATIVE: Name = ("RustyMusic.Native", "Rusty Music Native");
static NAME: OnceLock<Name> = OnceLock::new();
fn own() -> Name {
    *NAME.get_or_init(|| PLAYER)
}
/// `System.AppUserModel.ID` of a link.
const LINK_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
/// How often Windows is asked, until it has seen a new entry in the start menu.
pub const TRIES: u32 = 20;
pub const PAUSE: std::time::Duration = std::time::Duration::from_millis(400);

/// Before there is any window.
pub fn name(name: Name) {
    let _ = NAME.set(name);
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(name.0)) } {
        eprintln!("No name for the taskbar {e}");
    }
}
fn manager() -> Result<TaskbarManager> {
    // Older versions of Windows do this for apps of the store only.
    factory::<TaskbarManager, ITaskbarManagerDesktopAppSupportStatics>()?;
    TaskbarManager::GetDefault()
}
/// An entry in the start menu that leads to where this program is now.
pub fn enter() -> Result<()> {
    write(&entry()?)
}
/// Have one before there is a window: whatever draws a taskbar takes the logo from there, and some ask only once. One
/// that leads to a program which is still there stays as it is.
pub fn enter_first() {
    if cfg!(debug_assertions) {
        return;
    }
    // Nobody has asked for this yet, so early.
    let _ = unsafe { OleInitialize(None) };
    let done = entry().and_then(|at| if leads(&at) { Ok(()) } else { write(&at) });
    if let Err(e) = done {
        eprintln!("Not in the start menu {e}");
    }
}
fn entry() -> Result<PathBuf> {
    unsafe {
        let programs = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)?;
        let at = PathBuf::from(programs.to_string().unwrap_or_default()).join(format!("{}.lnk", own().1));
        windows::Win32::System::Com::CoTaskMemFree(Some(programs.0 as _));
        Ok(at)
    }
}
/// Whether there is a link that leads to a file.
fn leads(at: &Path) -> bool {
    let to = || unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(at), STGM_READ)?;
        let mut to = [0; 1024];
        link.GetPath(&mut to, std::ptr::null_mut(), 0)?;
        Result::Ok(String::from_utf16_lossy(&to).trim_end_matches('\0').to_owned())
    };
    at.exists() && to().is_ok_and(|to| Path::new(&to).is_file())
}
fn write(at: &Path) -> Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let exe = HSTRING::from(std::env::current_exe().unwrap_or_default().as_path());
        link.SetPath(&exe)?;
        link.SetIconLocation(&exe, 0)?;
        link.SetDescription(&HSTRING::from(own().1))?;
        let about: IPropertyStore = link.cast()?;
        about.SetValue(&LINK_ID, &PROPVARIANT::from(own().0))?;
        about.Commit()?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)
    }
}
/// Whether Windows would let the user decide now.
pub fn ready() -> bool {
    manager().and_then(|m| m.IsPinningAllowed()).unwrap_or(false)
}
/// Ask for it, from the window in front. The answer comes later: whether it is there now.
pub fn ask(player: EventLoopProxy<Action>) -> Result<()> {
    let manager = manager()?;
    if !manager.IsPinningAllowed()? {
        return Err(E_ACCESSDENIED.into());
    }
    manager.RequestPinCurrentAppAsync()?.when(move |pinned| drop(player.send_event(Action::Pinned(pinned.unwrap_or(false)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_link_leads_to_a_program_that_is_there() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let at = std::env::temp_dir().join(format!("rusty-link-{}.lnk", std::process::id()));
        assert!(!leads(&at));
        write(&at).unwrap();
        assert!(leads(&at));
        std::fs::write(&at, b"no link").unwrap();
        assert!(!leads(&at));
        std::fs::remove_file(&at).unwrap();
    }
}
