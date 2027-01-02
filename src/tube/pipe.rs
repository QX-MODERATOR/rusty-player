//! A shared client and runtime for the blocking playback and download threads.
use super::{media_url, note_refusal, refusal_text, refused, Place, Tried};
use rustypipe::{
    client::RustyPipe,
    error::{Error, ExtractionError, UnavailabilityReason},
    model::{AudioCodec, AudioFormat, AudioStream, AudioTrackType},
};
use std::{sync::LazyLock, time::Duration};
use tokio::runtime::{Builder, Runtime};

const LOOKUP: Duration = Duration::from_secs(8);

fn engine() -> Tried<(Runtime, RustyPipe)> {
    let runtime = Builder::new_multi_thread().worker_threads(1).enable_all().build()?;
    // Keep client state in memory. Never look for helpers or credentials in the working directory.
    let client = runtime.block_on(async { RustyPipe::builder().no_storage().no_reporter().no_botguard().unauthenticated().build() })?;
    Ok((runtime, client))
}

pub(super) fn find(id: &str) -> Tried<Place> {
    static ENGINE: LazyLock<Result<(Runtime, RustyPipe), String>> = LazyLock::new(|| engine().map_err(|e| e.to_string()));
    let (runtime, client) = ENGINE.as_ref().map_err(String::as_str)?;
    let result = runtime.block_on(async { tokio::time::timeout(LOOKUP, client.query().player(id)).await })?;
    let player = match result {
        Err(
            Error::HttpStatus(429, _) | Error::Extraction(ExtractionError::Unavailable { reason: UnavailabilityReason::IpBan | UnavailabilityReason::Captcha | UnavailabilityReason::TryAgain, .. }),
        ) => {
            note_refusal();
            return Err(refusal_text(refused().unwrap_or_default()).into());
        }
        other => other?,
    };
    select(&player.audio_streams, player.details.duration).ok_or_else(|| "RustyPipe found no playable audio".into())
}

fn select(streams: &[AudioStream], duration: u32) -> Option<Place> {
    let stream = streams
        .iter()
        .filter(|s| s.drm_track_type.is_none() && s.drm_systems.is_empty() && media_url(&s.url))
        .filter(|s| matches!((s.format, s.codec), (AudioFormat::Webm, AudioCodec::Opus) | (AudioFormat::M4a, AudioCodec::Mp4a)))
        .max_by_key(|s| {
            let original = s.track.as_ref().is_none_or(|t| t.track_type == Some(AudioTrackType::Original));
            let default = s.track.as_ref().is_some_and(|t| t.is_default);
            // Match the player's preferred high quality streams before comparing bitrates.
            let quality = match s.itag {
                774 => 5,
                141 => 4,
                251 => 3,
                _ if s.codec == AudioCodec::Opus => 2,
                140 => 1,
                _ => 0,
            };
            (original, default, quality, s.bitrate)
        })?;
    let length = stream.duration_ms.filter(|ms| *ms > 0).map_or(f64::from(duration), |ms| f64::from(ms) / 1000.0);
    Some(Place { url: stream.url.clone(), size: stream.size, length })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Exercise the primary engine alone so a working fallback cannot hide a regression.
    #[test]
    #[ignore = "asks YouTube for the video named by RUSTY_TEST_VIDEO_ID"]
    fn rustypipe_returns_a_stream() {
        let id = std::env::var("RUSTY_TEST_VIDEO_ID").unwrap();
        let audio = find(&id).unwrap();
        assert!(media_url(&audio.url));
    }

    fn stream(itag: u32, format: &str, codec: &str) -> AudioStream {
        serde_json::from_value(json!({
            "url": format!("https://rr1.googlevideo.com/audio?itag={itag}"),
            "itag": itag, "format": format, "codec": codec, "mime": format!("audio/{format}"),
            "bitrate": 128000, "average_bitrate": 126000, "size": 123456, "duration_ms": 62500,
            "drm_systems": []
        }))
        .unwrap()
    }

    #[test]
    fn prefers_opus_and_keeps_precise_duration() {
        let opus = stream(251, "webm", "opus");
        let mut aac = stream(140, "m4a", "mp4a");
        aac.duration_ms = None;
        let best = select(&[opus.clone(), aac.clone()], 63).unwrap();
        assert_eq!(best, Place { url: opus.url, size: 123456, length: 62.5 });
        assert_eq!(select(&[aac], 63).unwrap().length, 63.0);
    }

    #[test]
    fn skips_unsupported_protected_and_untrusted_streams() {
        let mut protected = stream(251, "webm", "opus");
        protected.drm_systems.push(rustypipe::model::DrmSystem::Widevine);
        let mut other = stream(140, "m4a", "mp4a");
        other.url = "https://example.com/audio".into();
        assert!(select(&[other, protected, stream(1, "webm", "mp4a"), stream(2, "m4a", "ac-3")], 63).is_none());
    }
}
