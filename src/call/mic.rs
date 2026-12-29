//! The microphone, and beside it what Windows plays at the same time.
use super::{echo::STEP, RATE};
use crate::sound::{about, id_of, output};
use std::{collections::VecDeque, error::Error};
use windows::{
    core::{Result, HSTRING},
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::Com::{CoCreateInstance, StructuredStorage::PropVariantClear, CLSCTX_ALL, STGM_READ},
    },
};

/// One end of the sound: samples, and the time of the first of them by the clock of Windows, in samples.
struct End {
    client: IAudioClient,
    from: IAudioCaptureClient,
    sides: usize,
    all: VecDeque<[f32; 2]>,
    /// Where `all` begins, counted from the start, and what has to be added for the time.
    first: f64,
    shift: Option<f64>,
}
impl End {
    /// `played`: what goes to it, and not what comes from it.
    fn open(device: &IMMDevice, played: bool) -> Result<End> {
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let sides = if played { 2 } else { 1 };
            let (rate, block) = (RATE as u32, sides as u16 * 4);
            let format = WAVEFORMATEX { wFormatTag: 3, nChannels: sides as u16, nSamplesPerSec: rate, nAvgBytesPerSec: rate * block as u32, nBlockAlign: block, wBitsPerSample: 32, cbSize: 0 };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | if played { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 5_000_000, 0, &format, None)?;
            let from = client.GetService()?;
            client.Start()?;
            Ok(End { client, from, sides, all: VecDeque::new(), first: 0.0, shift: None })
        }
    }
    /// Take what is there.
    fn read(&mut self) -> Result<()> {
        unsafe {
            while self.from.GetNextPacketSize()? > 0 {
                let (mut data, mut n, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0u64);
                self.from.GetBuffer(&mut data, &mut n, &mut flags, None, Some(&mut time))?;
                if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0 {
                    self.set(time as f64 * RATE as f64 / 1e7);
                }
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    self.all.extend((0..n).map(|_| [0.0; 2]));
                } else {
                    let s = std::slice::from_raw_parts(data as *const f32, n as usize * self.sides);
                    self.all.extend(s.chunks(self.sides).map(|s| [s[0], s[self.sides - 1]]));
                }
                self.from.ReleaseBuffer(n)?;
            }
        }
        // Nobody takes it.
        self.forget(self.all.len().saturating_sub(RATE * 2));
        Ok(())
    }
    /// The next sample is heard at this time. Clocks differ a little, so that is followed slowly.
    fn set(&mut self, time: f64) {
        let shift = time - (self.first + self.all.len() as f64);
        self.shift = Some(match self.shift {
            Some(old) if (shift - old).abs() < 320.0 => old + (shift - old) * 0.02,
            // Nothing was played for a while.
            Some(old) if shift > old && shift - old < RATE as f64 * 2.0 => {
                self.all.extend((0..(shift - old) as usize).map(|_| [0.0; 2]));
                old
            }
            _ => {
                self.first += self.all.len() as f64;
                self.all.clear();
                shift
            }
        });
    }
    fn forget(&mut self, n: usize) {
        self.all.drain(..n.min(self.all.len()));
        self.first += n as f64;
    }
}
impl Drop for End {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

pub struct Pair {
    mic: End,
    played: Option<End>,
    pub name: String,
    level: Option<IAudioEndpointVolume>,
    ids: [Option<HSTRING>; 2],
    all: IMMDeviceEnumerator,
}
/// So much later than needed it is done, so that what was played is there.
const LATE: usize = STEP;
/// What was played is taken from a little later, as the times are not quite right.
const AHEAD: f64 = 200.0;

/// Headphones without a wire make music sound like a telephone as soon as their microphone is used.
fn spoils(d: &IMMDevice) -> bool {
    const BUS: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 24 };
    unsafe {
        let Ok(mut v) = d.OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&BUS)) else { return false };
        let bus = v.to_string();
        let _ = PropVariantClear(&mut v);
        bus.to_uppercase().starts_with("BTH")
    }
}
/// The one Windows uses, unless it spoils the music.
fn best(all: &IMMDeviceEnumerator) -> std::result::Result<IMMDevice, Box<dyn Error>> {
    unsafe {
        let own = all.GetDefaultAudioEndpoint(eCapture, eConsole).map_err(|_| "No microphone")?;
        if !spoils(&own) {
            return Ok(own);
        }
        let some = all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let other = (0..some.GetCount()?).filter_map(|i| some.Item(i).ok()).find(|d| !spoils(d));
        other.ok_or_else(|| "Only a Bluetooth microphone".into())
    }
}
impl Pair {
    /// `out`: what the player uses, unless that is what Windows does.
    pub fn open(out: Option<&str>) -> std::result::Result<Pair, Box<dyn Error>> {
        let all: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let (from, to) = (best(&all)?, output(&all, out).ok());
        let mic = End::open(&from, false).map_err(|e| if e.code() == windows::Win32::Foundation::E_ACCESSDENIED { "Windows does not allow the microphone".into() } else { e.to_string() })?;
        let played = to.as_ref().and_then(|d| End::open(d, true).inspect_err(|e| eprintln!("The music cannot be taken out {e}")).ok());
        Ok(Pair { mic, played, name: about(&from)?.name, level: unsafe { from.Activate(CLSCTX_ALL, None).ok() }, ids: [id_of(&from).ok(), to.and_then(|d| id_of(&d).ok())], all })
    }
    pub fn same(&self, out: Option<&str>) -> bool {
        self.ids == [best(&self.all).ok().and_then(|d| id_of(&d).ok()), output(&self.all, out).ok().and_then(|d| id_of(&d).ok())]
    }
    /// Switched off in Windows, or with the button of a headset.
    pub fn muted(&self) -> bool {
        self.level.as_ref().is_some_and(|l| unsafe { l.GetMute() }.is_ok_and(|m| m.as_bool()))
    }
    /// Until there may be more.
    pub fn wait(&mut self) -> Result<()> {
        std::thread::sleep(std::time::Duration::from_millis(15));
        self.mic.read()?;
        self.played.as_mut().map_or(Ok(()), End::read)
    }
    /// What the microphone heard, and what was played then.
    pub fn step(&mut self) -> Option<([f32; STEP], [[f32; 2]; STEP])> {
        if self.mic.all.len() < STEP + LATE {
            return None;
        }
        let sound = std::array::from_fn(|i| self.mic.all[i][0]);
        let mut played = [[0.0; 2]; STEP];
        if let (Some(p), Some(m)) = (&mut self.played, self.mic.shift) {
            if let Some(shift) = p.shift {
                let at = self.mic.first + m - shift + AHEAD - p.first;
                for (i, o) in played.iter_mut().enumerate() {
                    let t = at + i as f64;
                    let (n, f) = (t.floor(), t.fract() as f32);
                    if n >= 0.0 {
                        let get = |k: usize| p.all.get(n as usize + k).copied().unwrap_or_default();
                        let (a, b) = (get(0), get(1));
                        *o = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                    }
                }
                // The filter looks further back by itself.
                if at > STEP as f64 * 2.0 {
                    p.forget(at as usize - STEP);
                }
            }
        }
        self.mic.forget(STEP);
        Some((sound, played))
    }
}
