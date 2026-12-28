use crate::{cover::Art, Action};
use tao::event_loop::EventLoopProxy;
use windows::{
    core::{factory, Result, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus as Status, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs as Seek, SystemMediaTransportControls as Controls, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Press, SystemMediaTransportControlsTimelineProperties as Timeline,
    },
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
};

#[derive(serde::Deserialize)]
pub struct State {
    pub id: usize,
    title: String,
    artist: String,
    playing: bool,
    duration: f64,
    position: f64,
    speed: f64,
    video: bool,
}

// Windows shows this beside the volume, and to every program that asks.
fn artwork(art: &Art) -> Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(&art.bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

pub struct Session {
    art: Option<Art>,
    pub id: usize,
    controls: Controls,
    buttons: i64,
    seek: i64,
    track: Option<(String, String, bool)>,
}

fn ticks(seconds: f64) -> TimeSpan {
    TimeSpan { Duration: (seconds * 10_000_000.) as i64 }
}

impl Session {
    pub fn attach(hwnd: isize, proxy: EventLoopProxy<Action>) -> Result<Self> {
        let interop: ISystemMediaTransportControlsInterop = factory::<Controls, _>()?;
        // The Tao window owns this handle and outlives our transport controls.
        let controls: Controls = unsafe { interop.GetForWindow(HWND(hwnd as _))? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        let keys = proxy.clone();
        let buttons = controls.ButtonPressed(&TypedEventHandler::<Controls, Press>::new(move |_, args| {
            let cmd = match args.ok()?.Button()? {
                Button::Play => "play",
                Button::Pause => "pause",
                Button::Previous => "prev",
                Button::Next => "next",
                Button::Stop => "stop",
                _ => return Ok(()),
            };
            let _ = keys.send_event(Action::Transport(cmd.to_owned()));
            Ok(())
        }))?;
        let seek = controls.PlaybackPositionChangeRequested(&TypedEventHandler::<Controls, Seek>::new(move |_, args| {
            let secs = args.ok()?.RequestedPlaybackPosition()?.Duration as f64 / 10_000_000.;
            let _ = proxy.send_event(Action::Transport(format!("seek:{secs}")));
            Ok(())
        }))?;
        Ok(Self { controls, buttons, seek, track: None, art: None, id: 0 })
    }
    pub fn verify(&self) -> Result<()> {
        let c = &self.controls;
        if let Some((title, _, video)) = &self.track {
            if !video {
                assert_eq!(c.DisplayUpdater()?.MusicProperties()?.Title()?.to_string(), *title);
            }
            assert!(c.IsEnabled()? && c.IsNextEnabled()? && c.IsPreviousEnabled()? && c.IsPauseEnabled()?);
            let image = c.DisplayUpdater()?.Thumbnail()?.OpenReadAsync()?.join()?;
            let art = &self.art.as_ref().unwrap().bytes;
            assert_eq!(image.Size()? as usize, art.len());
            let reader = DataReader::CreateDataReader(&image.GetInputStreamAt(0)?)?;
            reader.LoadAsync(art.len() as u32)?.join()?;
            let mut bytes = vec![0; art.len()];
            reader.ReadBytes(&mut bytes)?;
            assert!(bytes == **art);
            println!("Windows session and cover verified {title} {:?}", c.PlaybackStatus()?);
        }
        Ok(())
    }
    /// Another cover was found for a song; it matters if that one is on.
    pub fn recover(&mut self, id: usize, art: Art) -> Result<()> {
        if self.track.is_none() || self.id != id {
            return Ok(());
        }
        let d = self.controls.DisplayUpdater()?;
        d.SetThumbnail(&artwork(&art)?)?;
        self.art = Some(art);
        d.Update()
    }
    pub fn update(&mut self, state: Option<State>, cover: impl FnOnce(usize) -> Option<Art>) -> Result<()> {
        let c = &self.controls;
        let Some(s) = state else {
            self.track = None;
            c.SetPlaybackStatus(Status::Closed)?;
            return c.SetIsEnabled(false);
        };
        let key = (s.title, s.artist, s.video);
        if self.track.as_ref() != Some(&key) {
            let d = c.DisplayUpdater()?;
            d.ClearAll()?;
            if s.video {
                d.SetType(MediaPlaybackType::Video)?;
                d.VideoProperties()?.SetTitle(&HSTRING::from(&key.0))?;
            } else {
                d.SetType(MediaPlaybackType::Music)?;
                let music = d.MusicProperties()?;
                music.SetTitle(&HSTRING::from(&key.0))?;
                music.SetArtist(&HSTRING::from(&key.1))?;
            }
            self.art = cover(s.id);
            self.id = s.id;
            if let Some(art) = &self.art {
                // A song without its cover is better than none.
                let _ = artwork(art).and_then(|a| d.SetThumbnail(&a)).map_err(|e| eprintln!("Cover unavailable {e}"));
            }
            d.Update()?;
            c.SetIsEnabled(true)?;
            self.track = Some(key);
        }
        c.SetPlaybackStatus(if s.playing { Status::Playing } else { Status::Paused })?;
        c.SetPlaybackRate(s.speed)?;
        let t = Timeline::new()?;
        t.SetStartTime(ticks(0.))?;
        t.SetMinSeekTime(ticks(0.))?;
        t.SetEndTime(ticks(s.duration))?;
        t.SetMaxSeekTime(ticks(s.duration))?;
        t.SetPosition(ticks(s.position))?;
        c.UpdateTimelineProperties(&t)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.buttons);
        let _ = self.controls.RemovePlaybackPositionChangeRequested(self.seek);
        let _ = self.controls.SetIsEnabled(false);
    }
}
