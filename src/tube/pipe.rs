//! A shared client and runtime for the blocking playback and download threads.
use super::{blocked, media_url, note_refusal, refusal_text, refused, Place, Tried};
use rustypipe::{
    client::RustyPipe,
    error::{Error, ExtractionError, UnavailabilityReason},
    model::{AudioCodec, AudioFormat, AudioStream, AudioTrackType},
};
use std::{
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::runtime::{Builder, Runtime};

const LOOKUP: Duration = Duration::from_secs(8);

pub(super) fn find(id: &str) -> Tried<Place> {
    static RUNTIME: LazyLock<std::io::Result<Runtime>> = LazyLock::new(|| Builder::new_multi_thread().worker_threads(1).enable_all().build());
    static CLIENT: Mutex<Option<Arc<RustyPipe>>> = Mutex::new(None);
    let runtime = RUNTIME.as_ref().map_err(ToString::to_string)?;
    let shared = || CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    let client = {
        let mut slot = shared();
        if let Some(client) = slot.as_ref() {
            client.clone()
        } else {
            let _enter = runtime.enter();
            let client = Arc::new(RustyPipe::builder().no_storage().no_reporter().no_botguard().unauthenticated().n_http_retries(1).build()?);
            *slot = Some(client.clone());
            client
        }
    };
    let result = runtime.block_on(async { tokio::time::timeout(LOOKUP, client.query().player(id)).await });
    if matches!(result, Err(_) | Ok(Err(Error::Http(_) | Error::HttpStatus(408 | 500..=599, _)))) {
        // Don't evict a replacement already opened by a concurrent request.
        shared().take_if(|active| Arc::ptr_eq(active, &client));
    }
    let player = result?.map_err(|e| -> Box<dyn std::error::Error> {
        if !refusal(&e) {
            return e.into();
        }
        note_refusal();
        refusal_text(refused().unwrap_or_default()).into()
    })?;
    select(&player.audio_streams, player.details.duration).ok_or_else(|| "RustyPipe found no playable audio".into())
}

fn refusal(error: &Error) -> bool {
    match error {
        Error::HttpStatus(429, _) => true,
        Error::Extraction(ExtractionError::Unavailable { reason, msg }) => {
            matches!(reason, UnavailabilityReason::IpBan | UnavailabilityReason::Captcha | UnavailabilityReason::TryAgain) || blocked(msg)
        }
        Error::HttpStatus(_, message) => blocked(message),
        _ => false,
    }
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

    #[test]
    fn challenges_are_distinct_from_restrictions_on_one_video() {
        let unavailable = |reason, msg: &str| Error::Extraction(ExtractionError::Unavailable { reason, msg: msg.into() });
        assert!(refusal(&Error::HttpStatus(429, "".into())));
        assert!(refusal(&unavailable(UnavailabilityReason::Captcha, "")));
        assert!(refusal(&unavailable(UnavailabilityReason::Unplayable, "Sign in to confirm you’re not a bot")));
        assert!(!refusal(&unavailable(UnavailabilityReason::AgeRestricted, "Sign in to confirm your age")));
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
