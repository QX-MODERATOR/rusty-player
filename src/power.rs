//! Where the power comes from.
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Power {
    pub battery: bool,
    /// Windows was told to save it.
    pub scarce: bool,
}
pub fn now() -> Power {
    let mut s = SYSTEM_POWER_STATUS::default();
    if cfg!(debug_assertions) && std::env::var_os("RUSTY_BATTERY").is_some() {
        return Power { battery: true, scarce: false };
    }
    match unsafe { GetSystemPowerStatus(&mut s) } {
        // 255 is what it says when it does not know.
        Ok(()) => Power { battery: s.ACLineStatus == 0, scarce: s.SystemStatusFlag == 1 },
        Err(_) => Power::default(),
    }
}
