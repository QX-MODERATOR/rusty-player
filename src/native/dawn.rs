//! Waking up with music, once or every day. A timer of Windows does it, which can also wake a PC that sleeps.
use super::*;
use windows::Win32::{
    Foundation::{FILETIME, HANDLE, SYSTEMTIME},
    System::{
        Power::{SetThreadExecutionState, ES_SYSTEM_REQUIRED},
        SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime},
        Threading::{CancelWaitableTimer, CreateWaitableTimerW, SetWaitableTimer, WaitForSingleObject, INFINITE},
        Time::{FileTimeToSystemTime, SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime},
    },
};

/// From four in the morning, in steps of a quarter of an hour.
const FIRST: usize = 4 * 60;
const TIMES: usize = 32;
/// On which days, from Sunday on.
const DAYS: [(&str, u8); 4] = [("Once", 0x7f), ("Every day", 0x7f), ("Sunday to Thursday", 0b001_1111), ("Monday to Friday", 0b011_1110)];
/// The PC is woken so much sooner, as it needs a moment to find the internet again.
const SOONER: i64 = 45;
/// Whoever opens a laptop at noon does not want to be woken any more.
const LATE: i64 = 600;
/// It gets loud slowly.
const RISES: f32 = 60.0;
/// By then it has to be heard, or another song is tried.
const HEARD_BY: Duration = Duration::from_secs(25);
/// A test is never heard.
const TESTED: bool = cfg!(debug_assertions);
const SECOND: i64 = 10_000_000;
const DAY: i64 = 86400 * SECOND;

#[derive(Default)]
pub(super) struct Dawn {
    timer: Option<HANDLE>,
    /// When it shall play, by the clock of Windows, and by that of this program once it is near.
    due: i64,
    near: Option<Instant>,
    /// It gets louder since then, and whether it is certain that something is heard.
    rises: Option<Instant>,
    check: Option<Instant>,
}

fn whole(f: FILETIME) -> i64 {
    (f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64
}
fn parts(t: i64) -> FILETIME {
    FILETIME { dwHighDateTime: (t >> 32) as u32, dwLowDateTime: t as u32 }
}
fn now() -> i64 {
    whole(unsafe { GetSystemTimeAsFileTime() })
}
/// In how many days it is time again. `at` and `now` are seconds of a day.
fn ahead(weekday: u16, now: i64, at: i64, days: u8) -> Option<i64> {
    (0..=7).find(|d| days & 1 << ((weekday as i64 + d) % 7) != 0 && (*d > 0 || at > now))
}
/// The next time that clocks here show that many minutes.
fn next(minutes: usize, days: u8) -> Option<i64> {
    let local = unsafe { GetLocalTime() };
    let (mut t, mut utc, at) = (FILETIME::default(), SYSTEMTIME::default(), minutes as i64 * 60);
    let since = local.wHour as i64 * 3600 + local.wMinute as i64 * 60 + local.wSecond as i64;
    unsafe {
        SystemTimeToFileTime(&local, &mut t).ok()?;
        let then = whole(t) / DAY * DAY + ahead(local.wDayOfWeek, since, at, days)? * DAY + at * SECOND;
        let mut clock = SYSTEMTIME::default();
        FileTimeToSystemTime(&parts(then), &mut clock).ok()?;
        TzSpecificLocalTimeToSystemTime(None, &clock, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut t).ok()?;
    }
    Some(whole(t))
}
fn called(minutes: usize) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

impl Player {
    pub(super) fn dawns(&self) -> (Vec<String>, usize) {
        let all = std::iter::once("Off".into()).chain((0..TIMES).map(|i| called(FIRST + i * 15))).collect();
        (all, (self.prefs.number("dawn", 0.0) as usize).min(TIMES))
    }
    pub(super) fn dawn_days(&self) -> (Vec<String>, usize) {
        (DAYS.iter().map(|d| d.0.into()).collect(), (self.prefs.number("dawnDays", 1.0) as usize).min(DAYS.len() - 1))
    }
    pub(super) fn set_dawn(&mut self, i: usize) {
        self.prefs.set("dawn", i);
        self.dawn_changed();
        self.say(&if i == 0 { "It wakes nobody".into() } else { format!("Music at {}", called(FIRST + (i - 1) * 15)) });
    }
    pub(super) fn set_dawn_days(&mut self, i: usize) {
        self.prefs.set("dawnDays", i);
        self.dawn_changed();
    }
    /// Sets the timer for the next morning.
    pub(super) fn dawn_changed(&mut self) {
        self.dawn.near = None;
        let i = self.dawns().1;
        if i == 0 {
            if let Some(t) = self.dawn.timer {
                let _ = unsafe { CancelWaitableTimer(t) };
            }
            return;
        }
        // A test does not wait for the morning.
        let soon = std::env::var("RUSTY_DAWN").ok().filter(|_| cfg!(debug_assertions)).and_then(|s| s.parse::<i64>().ok());
        let Some(due) = soon.map(|s| now() + s * SECOND).or_else(|| next(FIRST + (i - 1) * 15, DAYS[self.dawn_days().1].1)) else { return };
        self.dawn.due = due;
        if self.dawn.timer.is_none() {
            let Ok(t) = (unsafe { CreateWaitableTimerW(None, false, None) }) else { return };
            self.dawn.timer = Some(t);
            let (handle, proxy) = (t.0 as isize, self.proxy.clone());
            thread::spawn(move || {
                while unsafe { WaitForSingleObject(HANDLE(handle as *mut _), INFINITE) }.0 == 0 {
                    if proxy.send_event(Action::Dawn).is_err() {
                        break;
                    }
                }
            });
        }
        if let Some(t) = self.dawn.timer {
            if let Err(e) = unsafe { SetWaitableTimer(t, &(due - SOONER * SECOND), 0, None, None, true) } {
                eprintln!("Cannot set the timer for the morning {e}");
            }
        }
    }
    /// The timer rang.
    pub(super) fn dawn_near(&mut self) {
        let left = self.dawn.due - now();
        // It may have been set anew just now, or the PC was off for too long.
        if left > (SOONER + 5) * SECOND {
            return;
        }
        if left < -LATE * SECOND {
            return self.dawn_over();
        }
        unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED) };
        self.dawn.near = Some(Instant::now() + Duration::from_millis((left / 10_000).max(0) as u64));
    }
    fn dawn_over(&mut self) {
        if self.dawn_days().1 == 0 {
            self.prefs.set("dawn", 0);
            self.fresh = true;
        }
        self.dawn_changed();
    }
    pub(super) fn dawn_due(&self) -> Option<Instant> {
        [self.dawn.near, self.dawn.check].into_iter().flatten().min()
    }
    pub(super) fn run_dawn(&mut self) {
        if self.dawn.near.is_some_and(|t| t <= Instant::now()) {
            self.dawn.near = None;
            self.dawn_over();
            // Who listens is awake.
            if !self.playing && !self.files.is_empty() {
                unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED) };
                self.stay_awake();
                // Nobody is woken by a player that was turned down for the night.
                if (self.muted || self.volume < 0.2) && !TESTED {
                    self.set_volume(self.volume.max(0.4));
                }
                self.dawn.rises = Some(Instant::now());
                self.dawn.check = Some(Instant::now() + HEARD_BY);
                self.brighten();
                if self.now.is_some() {
                    self.play(true);
                } else {
                    self.select(0, true, None);
                }
                self.say("Good morning");
            }
        }
        if self.dawn.check.is_some_and(|t| t <= Instant::now()) {
            self.dawn.check = None;
            // Without the internet, one of the files here will do.
            if self.dawn.rises.is_some() && (!self.playing || self.sound.at().0 < 1.0) {
                if let Some(i) = self.files.iter().position(|t| web::of(&t.path).is_none() && t.path.exists()) {
                    self.select(i, true, None);
                }
            }
        }
    }
    /// A little louder than before.
    pub(super) fn brighten(&mut self) {
        let Some(since) = self.dawn.rises else { return };
        let part = since.elapsed().as_secs_f32() / RISES;
        // The timer for the evening has its own way.
        if part >= 1.0 || self.sleep.is_some() {
            self.dawn.rises = None;
        }
        if self.sleep.is_none() {
            self.sound.sleep(0.06 + 0.94 * part.min(1.0));
        }
    }
    /// Somebody is up and stopped it.
    pub(super) fn risen(&mut self) {
        if self.dawn.rises.take().is_some() {
            self.dawn.check = None;
            self.sound.sleep(1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_next_morning() {
        let (seven, eight) = (7 * 3600, 8 * 3600);
        assert_eq!(ahead(3, seven, eight, 0x7f), Some(0));
        assert_eq!(ahead(3, eight, seven, 0x7f), Some(1));
        // Just now is not again.
        assert_eq!(ahead(3, eight, eight, 0x7f), Some(1));
        // From Thursday to Sunday, and from Friday to Monday.
        assert_eq!(ahead(4, eight, seven, DAYS[2].1), Some(3));
        assert_eq!(ahead(5, eight, seven, DAYS[3].1), Some(3));
        assert_eq!(ahead(5, seven, eight, DAYS[2].1), Some(2));
        assert_eq!(ahead(1, eight, seven, 0b10), Some(7));
        let left = next(FIRST, 0x7f).unwrap() - now();
        assert!(left > 0 && left <= DAY + 2 * 3600 * SECOND, "{left}");
        assert_eq!((called(FIRST), called(FIRST + 31 * 15)), ("4:00".into(), "11:45".into()));
    }
}
