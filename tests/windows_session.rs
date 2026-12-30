#![cfg(all(windows, debug_assertions))]
use std::{process::Command, thread::sleep, time::Duration};
use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
#[test]
#[ignore = "requires a Windows desktop and Windows Media alarm sample"]
fn windows_knows_the_song() -> windows::core::Result<()> {
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let manager = Manager::RequestAsync()?.join()?;
    let title = format!("Track{}", std::process::id());
    let sample = std::env::temp_dir().join(format!("RustyProbe - {title}.wav"));
    std::fs::copy(r"C:\Windows\Media\Alarm01.wav", &sample).unwrap();

    // Silent, and in a folder of its own.
    let home = std::env::temp_dir().join(format!("rusty-session-{}", std::process::id()));
    std::fs::create_dir_all(home.join("Rusty Player Native")).unwrap();
    std::fs::write(home.join("Rusty Player Native").join("settings.json"), r#"{"volume":0.0,"updates":false,"online":false,"desk":false,"told":true}"#).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_rusty-music")).arg(&sample).env("LOCALAPPDATA", &home).spawn().unwrap();
    let result = (|| -> windows::core::Result<bool> {
        let mut found = false;
        for _ in 0..30 {
            sleep(Duration::from_millis(100));
            for session in manager.GetSessions()? {
                let Ok(meta) = session.TryGetMediaPropertiesAsync()?.join() else { continue };
                if meta.Title()? != title.as_str() || meta.Artist()? != "RustyProbe" {
                    continue;
                }
                if session.GetPlaybackInfo()?.PlaybackStatus()? != Status::Playing {
                    continue;
                }
                println!("{} {} {}", session.SourceAppUserModelId()?, meta.Artist()?, meta.Title()?);
                let controls = session.GetPlaybackInfo()?.Controls()?;
                assert!(controls.IsPreviousEnabled()? && controls.IsNextEnabled()? && controls.IsPauseEnabled()?);
                sleep(Duration::from_millis(250));
                found = session.TryPauseAsync()?.join()?;
                sleep(Duration::from_millis(500));
                found &= session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Paused;
                break;
            }
            if found {
                break;
            }
        }
        Ok(found)
    })();
    let _ = (child.kill(), child.wait());
    let _ = (std::fs::remove_file(sample), std::fs::remove_dir_all(home));
    assert!(result?);
    Ok(())
}
