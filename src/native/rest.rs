//! While nobody sees anything of the player, above all behind a game, it is as good as not there: its pictures give the
//! graphics card back, Windows may run it on the slow cores, and only the sound comes first.
use super::*;
use windows::Win32::System::{
    Memory::{SetProcessWorkingSetSizeEx, SETPROCESSWORKINGSETSIZEEX_FLAGS},
    Threading::{GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE},
};

/// So long it waits before it gives things back: behind a game, and otherwise.
const SOON: Duration = Duration::from_secs(5);
const LATER: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Rest {
    /// Since when nobody sees it, and whether all was given back since then.
    unseen: Option<Instant>,
    rests: bool,
    game: bool,
}
/// Whether Windows may save power with it.
fn slow(on: bool) {
    let how = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
    };
    let _ = unsafe { SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &how as *const _ as _, size_of_val(&how) as u32) };
}

impl Player {
    fn rest_time(&self) -> Duration {
        if self.rest.game {
            SOON
        } else {
            LATER
        }
    }
    pub(super) fn rest_due(&self) -> Option<Instant> {
        self.rest.unseen.filter(|_| !self.rest.rests).map(|t| t + self.rest_time())
    }
    pub(super) fn run_rest(&mut self) {
        let seen = self.window.is_visible() && self.sight && !self.window.is_minimized() || self.desk_seen();
        if seen {
            if self.rest.unseen.take().is_some() {
                slow(false);
            }
            (self.rest.rests, self.rest.game) = (false, false);
            return;
        }
        if self.rest.unseen.is_none() {
            self.rest.unseen = Some(Instant::now());
            slow(true);
        }
        if self.rest.rests {
            return;
        }
        self.rest.game = crate::desk::film();
        if self.rest_due().is_some_and(|t| t <= Instant::now()) {
            self.rest.rests = true;
            self.lose_vinyl();
            if let Some(d) = &mut self.desk {
                d.view.sleep();
            }
            disc::release();
            self.gfx.trim();
            // What it does not need for playing may go to others.
            let _ = unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, SETPROCESSWORKINGSETSIZEEX_FLAGS(0)) };
        }
    }
}
