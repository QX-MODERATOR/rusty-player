//! Songs of Opus, which symphonia finds in `.opus` and `.webm` but cannot decode by itself.
use opus_pure::{OpusMSDecoder, MAX_PACKET_SAMPLES};
use std::sync::LazyLock;
use symphonia::core::{
    audio::{AsAudioBufferRef, AudioBuffer, AudioBufferRef, Channels, Signal, SignalSpec},
    codecs::{CodecDescriptor, CodecParameters, CodecRegistry, Decoder, DecoderOptions, FinalizeResult, CODEC_TYPE_OPUS},
    errors::{decode_error, unsupported_error, Result},
    formats::Packet,
    support_codec,
};

/// It always comes out like this, whatever it was made of.
const RATE: u32 = 48000;
/// Every codec there is, this one as well.
pub static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut all = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut all);
    all.register_all::<Opus>();
    all
});

/// What stands before the sound.
#[derive(Debug, PartialEq)]
struct Head {
    channels: usize,
    /// So many samples at the beginning are only there for the decoder.
    early: usize,
    gain: f32,
    family: u8,
}
fn head(b: &[u8]) -> Option<Head> {
    if b.len() < 19 || !b.starts_with(b"OpusHead") {
        return None;
    }
    let (gain, channels) = (i16::from_le_bytes([b[16], b[17]]), b[9] as usize);
    Some(Head { channels, early: u16::from_le_bytes([b[10], b[11]]) as usize, gain: 10f32.powf(gain as f32 / (20.0 * 256.0)), family: b[18] })
}
/// How many seconds the time in the file is ahead of what is heard, if it is one of these.
pub fn ahead(params: &CodecParameters) -> Option<f64> {
    (params.codec == CODEC_TYPE_OPUS).then(|| params.extra_data.as_deref().and_then(head).map_or(0.0, |h| h.early as f64 / RATE as f64))
}
/// The channels as symphonia has them, and which of Opus each one is.
fn layout(channels: usize) -> Option<(Channels, &'static [usize])> {
    let front = Channels::FRONT_LEFT | Channels::FRONT_RIGHT;
    let (rear, side) = (Channels::REAR_LEFT | Channels::REAR_RIGHT, Channels::SIDE_LEFT | Channels::SIDE_RIGHT);
    let (centre, low) = (Channels::FRONT_CENTRE, Channels::LFE1);
    Some(match channels {
        1 => (Channels::FRONT_LEFT, &[0]),
        2 => (front, &[0, 1]),
        3 => (front | centre, &[0, 2, 1]),
        4 => (front | rear, &[0, 1, 2, 3]),
        5 => (front | centre | rear, &[0, 2, 1, 3, 4]),
        6 => (front | centre | low | rear, &[0, 2, 1, 5, 3, 4]),
        7 => (front | centre | low | Channels::REAR_CENTRE | side, &[0, 2, 1, 6, 5, 3, 4]),
        8 => (front | centre | low | rear | side, &[0, 2, 1, 7, 5, 6, 3, 4]),
        _ => return None,
    })
}

struct Opus {
    params: CodecParameters,
    head: Head,
    order: &'static [usize],
    decoder: OpusMSDecoder,
    /// As it comes, one channel after the other in every sample.
    raw: Vec<f32>,
    out: AudioBuffer<f32>,
    /// Nothing was decoded yet, and what is still to be left out.
    fresh: bool,
    early: usize,
}
impl Opus {
    fn fill(&mut self, packet: &Packet) -> Result<()> {
        self.out.clear();
        let Ok(n) = self.decoder.decode(packet.buf(), MAX_PACKET_SAMPLES, &mut self.raw) else {
            return decode_error("opus: damaged");
        };
        self.out.render_reserved(Some(n));
        let channels = self.head.channels;
        for (to, from) in self.order.iter().enumerate() {
            for (o, s) in self.out.chan_mut(to).iter_mut().zip(self.raw[*from..].iter().step_by(channels)) {
                *o = s * self.head.gain;
            }
        }
        let start = packet.trim_start() as usize;
        // Some files leave it to the decoder to begin at the right sample.
        if std::mem::take(&mut self.fresh) && start == 0 && packet.ts() == 0 {
            self.early = self.head.early;
        }
        let early = self.early.min(n);
        self.early -= early;
        self.out.trim((start + early).min(n), packet.trim_end() as usize);
        Ok(())
    }
}
impl Decoder for Opus {
    fn try_new(params: &CodecParameters, _: &DecoderOptions) -> Result<Opus> {
        let Some(head) = params.extra_data.as_deref().and_then(head) else { return unsupported_error("opus: no head") };
        let Some((channels, order)) = layout(head.channels) else { return unsupported_error("opus: unusual channels") };
        let Ok(decoder) = OpusMSDecoder::new(RATE as i32, head.channels, head.family) else { return unsupported_error("opus: unusual channels") };
        let mut params = params.clone();
        params.with_sample_rate(RATE).with_channels(channels);
        Ok(Opus {
            raw: vec![0.0; MAX_PACKET_SAMPLES * head.channels],
            out: AudioBuffer::new(MAX_PACKET_SAMPLES as u64, SignalSpec::new(RATE, channels)),
            fresh: true,
            early: 0,
            params,
            head,
            order,
            decoder,
        })
    }
    fn supported_codecs() -> &'static [CodecDescriptor] {
        &[support_codec!(CODEC_TYPE_OPUS, "opus", "Opus")]
    }
    fn reset(&mut self) {
        let _ = self.decoder.reset_state();
        // Whoever goes to another place counts from there.
        (self.fresh, self.early) = (false, 0);
    }
    fn codec_params(&self) -> &CodecParameters {
        &self.params
    }
    fn decode(&mut self, packet: &Packet) -> Result<AudioBufferRef<'_>> {
        if let Err(e) = self.fill(packet) {
            self.out.clear();
            return Err(e);
        }
        Ok(self.out.as_audio_buffer_ref())
    }
    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }
    fn last_decoded(&self) -> AudioBufferRef<'_> {
        self.out.as_audio_buffer_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_head_is_read() {
        let mut b = b"OpusHead\x01\x02\x38\x01\x80\xbb\0\0\0\0\0".to_vec();
        assert_eq!(head(&b), Some(Head { channels: 2, early: 312, gain: 1.0, family: 0 }));
        // Six decibels less.
        b[16..18].copy_from_slice(&(-6 * 256i16).to_le_bytes());
        assert!((head(&b).unwrap().gain - 0.501).abs() < 0.001);
        assert!(head(&b[..18]).is_none() && head(b"OpusTags\x01\x02\x38\x01\x80\xbb\0\0\0\0\0").is_none());
    }
    #[test]
    fn every_channel_has_its_place() {
        for n in 1..=8 {
            let (channels, order) = layout(n).unwrap();
            let mut all = order.to_vec();
            all.sort();
            assert!(channels.count() == n && all == (0..n).collect::<Vec<_>>(), "{n}");
        }
        assert!(layout(0).is_none() && layout(9).is_none());
    }
}
