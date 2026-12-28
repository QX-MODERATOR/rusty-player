//! The button in the taskbar. Windows asks the user itself, and says no to programs that are not in the start menu.
use crate::Action;
use tao::event_loop::EventLoopProxy;
use windows::{
    core::{factory, w, Interface, Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::E_ACCESSDENIED,
        System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER},
        UI::Shell::{FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT},
    },
    UI::Shell::{ITaskbarManagerDesktopAppSupportStatics, TaskbarManager},
};

fn manager() -> Result<TaskbarManager> {
    // Older versions of Windows do this for apps of the store only.
    factory::<TaskbarManager, ITaskbarManagerDesktopAppSupportStatics>()?;
    TaskbarManager::GetDefault()
}
/// An entry in the start menu that leads to where this program is now.
fn enter() -> Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let exe = HSTRING::from(std::env::current_exe().unwrap_or_default().as_path());
        link.SetPath(&exe)?;
        link.SetIconLocation(&exe, 0)?;
        link.SetDescription(w!("Rusty Music"))?;
        let programs = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)?;
        let file = HSTRING::from(format!("{}\\Rusty Music.lnk", programs.to_string().unwrap_or_default()));
        windows::Win32::System::Com::CoTaskMemFree(Some(programs.0 as _));
        link.cast::<IPersistFile>()?.Save(PCWSTR(file.as_ptr()), true)
    }
}
/// Ask for it, from the window in front. The answer comes later: whether it is there now.
pub fn ask(player: EventLoopProxy<Action>) -> Result<()> {
    enter()?;
    let manager = manager()?;
    if !manager.IsPinningAllowed()? {
        return Err(E_ACCESSDENIED.into());
    }
    manager.RequestPinCurrentAppAsync()?.when(move |pinned| drop(player.send_event(Action::Pinned(pinned.unwrap_or(false)))))
}
