//! When the next picture is due. The clock of Windows for programs rings every ten thousandths of a second at best, so
//! pictures came after ten and after twenty, and what turns evenly seemed to stumble. The screen itself is the better
//! clock: every picture stays on it for the same number of its turns.
use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering::Relaxed},
    Arc, Condvar, Mutex,
};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO},
};

const END: u32 = u32::MAX;

pub(super) struct Pulse {
    /// Every which turn of the screen is wanted; 0 is none.
    every: Arc<(Mutex<u32>, Condvar)>,
    asked: u32,
    /// The last one was not looked at yet, so another one would be too much.
    waits: Arc<AtomicBool>,
}
impl Pulse {
    pub fn new(player: EventLoopProxy<Action>) -> Pulse {
        let (every, waits) = (Arc::new((Mutex::new(0), Condvar::new())), Arc::new(AtomicBool::new(false)));
        let (theirs, told) = (every.clone(), waits.clone());
        thread::spawn(move || {
            let (mut turns, mut quick) = (0, 0);
            loop {
                let every = {
                    let lock = theirs.0.lock().unwrap_or_else(|e| e.into_inner());
                    *theirs.1.wait_while(lock, |e| *e == 0).unwrap_or_else(|e| e.into_inner())
                };
                if every == END {
                    return;
                }
                let from = Instant::now();
                let fails = unsafe { DwmFlush() }.is_err();
                quick = if from.elapsed() < Duration::from_micros(500) { quick + 1 } else { 0 };
                // Without a screen there are no turns to wait for.
                if fails || quick > 4 {
                    thread::sleep(Duration::from_millis(16));
                }
                turns += 1;
                if turns >= every {
                    turns = 0;
                    if !told.swap(true, Relaxed) && player.send_event(Action::Frame).is_err() {
                        return;
                    }
                }
            }
        });
        Pulse { every, asked: 0, waits }
    }
    pub fn want(&mut self, every: u32) {
        if every != self.asked {
            self.asked = every;
            *self.every.0.lock().unwrap_or_else(|e| e.into_inner()) = every;
            self.every.1.notify_all();
        }
    }
    pub fn came(&self) {
        self.waits.store(false, Relaxed);
    }
}
impl Drop for Pulse {
    fn drop(&mut self) {
        self.want(END);
    }
}

/// How often a second the screen shows a new picture.
pub(super) fn rate() -> f32 {
    let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let r = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut t) }.map(|()| t.rateRefresh);
    r.ok().filter(|r| r.uiDenominator > 0).map(|r| r.uiNumerator as f32 / r.uiDenominator as f32).filter(|r| (20.0..1000.0).contains(r)).unwrap_or(60.0)
}
/// How many turns of the screen a picture stays: some 60 to 90 pictures a second, always evenly. On battery half as
/// many, and a quarter if there is little of it.
pub(super) fn turns(rate: f32, power: Option<power::Power>) -> u32 {
    let usual = (rate / 75.0).round().max(1.0) as u32;
    usual * power.map_or(1, |p| if p.scarce { 4 } else { 1 + p.battery as u32 })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pictures_are_even_on_every_screen() {
        let of = |r| turns(r, None);
        assert_eq!([60.0, 59.94, 75.0, 90.0, 100.0].map(of), [1; 5]);
        assert_eq!([120.0, 144.0, 165.0].map(of), [2; 3]);
        assert_eq!((of(240.0), of(30.0)), (3, 1));
        assert_eq!(turns(60.0, Some(power::Power { battery: true, scarce: false })), 2);
        assert_eq!(turns(165.0, Some(power::Power { battery: true, scarce: true })), 8);
        assert!(rate() >= 20.0);
    }
}
