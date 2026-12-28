//! The button in the taskbar. Windows asks the user itself, and says no to programs that are not in the
//! start menu, that have no name of their own there, or whose window is not in front.
use crate::Action;
use tao::event_loop::EventLoopProxy;
use windows::{
    core::{factory, w, Interface, Result, GUID, HSTRING, PCWSTR},
    Win32::{
        Foundation::{E_ACCESSDENIED, PROPERTYKEY},
        System::Com::{CoCreateInstance, IPersistFile, StructuredStorage::PROPVARIANT, CLSCTX_INPROC_SERVER},
        UI::Shell::{FOLDERID_Programs, IShellLinkW, PropertiesSystem::IPropertyStore, SHGetKnownFolderPath, SetCurrentProcessExplicitAppUserModelID, ShellLink, KF_FLAG_DEFAULT},
    },
    UI::Shell::{ITaskbarManagerDesktopAppSupportStatics, TaskbarManager},
};

/// The name Windows knows this program by, wherever its file is and whatever that is called. It never changes, or
/// what is pinned would be another program.
const ID: &str = "RustyMusic.Player";
/// `System.AppUserModel.ID` of a link.
const LINK_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
/// How often Windows is asked, until it has seen a new entry in the start menu.
pub const TRIES: u32 = 20;
pub const PAUSE: std::time::Duration = std::time::Duration::from_millis(400);

/// Before there is any window.
pub fn name() {
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(ID)) } {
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
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let exe = HSTRING::from(std::env::current_exe().unwrap_or_default().as_path());
        link.SetPath(&exe)?;
        link.SetIconLocation(&exe, 0)?;
        link.SetDescription(w!("Rusty Music"))?;
        let about: IPropertyStore = link.cast()?;
        about.SetValue(&LINK_ID, &PROPVARIANT::from(ID))?;
        about.Commit()?;
        let programs = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)?;
        let file = HSTRING::from(format!("{}\\Rusty Music.lnk", programs.to_string().unwrap_or_default()));
        windows::Win32::System::Com::CoTaskMemFree(Some(programs.0 as _));
        link.cast::<IPersistFile>()?.Save(PCWSTR(file.as_ptr()), true)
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
