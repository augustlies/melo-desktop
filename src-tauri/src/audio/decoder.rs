use symphonia::{
    core::{
        codecs::{audio::AudioDecoderOptions, CodecParameters},
        errors::Error as SymphoniaError,
        formats::{probe::Hint, FormatOptions, TrackType},
        io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions},
        meta::MetadataOptions,
    },
    default::{get_probe, register_enabled_codecs},
};

#[derive(Debug, Clone, PartialEq)]
pub struct DecodedAudio {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved, normalized floating-point PCM samples.
    pub samples: Vec<f32>,
    pub loudness: super::dsp::Loudness,
}

const MAX_DECODED_PCM_BYTES: usize = 512 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("audio contains no decodable track")]
    NoTrack,
    #[error("audio decoding was superseded")]
    Cancelled,
    #[error("audio decoder panicked; playback was stopped safely")]
    DecoderPanicked,
    #[error("audio track has no sample rate or channel layout")]
    InvalidFormat,
    #[error("decoded audio exceeds the {limit_bytes}-byte PCM memory limit")]
    PcmLimitExceeded { limit_bytes: usize },
    #[error("unable to reserve memory for decoded PCM")]
    PcmAllocation,
    #[error("audio decode failed: {0}")]
    Symphonia(#[from] SymphoniaError),
}

/// Decode one supported media stream into interleaved f32 PCM.
/// Callers should run this on the player worker, never an IPC async task.
pub fn decode<R: MediaSource + 'static>(reader: R) -> Result<DecodedAudio, DecodeError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        decode_with_limit(reader, MAX_DECODED_PCM_BYTES)
    }))
    .unwrap_or(Err(DecodeError::DecoderPanicked))
}

pub fn decode_cancellable<R: MediaSource + 'static>(
    reader: R,
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    expected: u64,
) -> Result<DecodedAudio, DecodeError> {
    decode_cancellable_bounded(reader, generation, expected, MAX_DECODED_PCM_BYTES)
}

pub(super) fn decode_cancellable_bounded<R: MediaSource + 'static>(
    reader: R,
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    expected: u64,
    max_pcm_bytes: usize,
) -> Result<DecodedAudio, DecodeError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        decode_with_cancel(reader, max_pcm_bytes, &|| {
            generation.load(std::sync::atomic::Ordering::Acquire) != expected
        })
    }))
    .unwrap_or(Err(DecodeError::DecoderPanicked))
}

fn decode_with_limit<R: MediaSource + 'static>(
    reader: R,
    max_pcm_bytes: usize,
) -> Result<DecodedAudio, DecodeError> {
    decode_with_cancel(reader, max_pcm_bytes, &|| false)
}

fn decode_with_cancel<R: MediaSource + 'static>(
    mut reader: R,
    max_pcm_bytes: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<DecodedAudio, DecodeError> {
    if cancelled() {
        return Err(DecodeError::Cancelled);
    }
    let padding = super::webm::inspect(&mut reader, cancelled).map_err(|error| {
        if cancelled() {
            DecodeError::Cancelled
        } else {
            DecodeError::Symphonia(error.into())
        }
    })?;
    let source = MediaSourceStream::new(Box::new(reader), MediaSourceStreamOptions::default());
    let probed = get_probe().probe(
        &Hint::new(),
        source,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;
    let mut format = probed;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or(DecodeError::NoTrack)?;
    let track_id = track.id;
    let params = match track.codec_params.as_ref() {
        Some(CodecParameters::Audio(params)) => params,
        _ => return Err(DecodeError::InvalidFormat),
    };
    let mut registry = symphonia::core::codecs::registry::CodecRegistry::new();
    register_enabled_codecs(&mut registry);
    registry.register_audio_decoder::<super::opus::OpusAdapter>();
    let mut decoder = registry.make_audio_decoder(params, &AudioDecoderOptions::default())?;
    let params = decoder.codec_params();
    let is_opus = params.codec == symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
    let mut output = DecodedAudio {
        sample_rate: params.sample_rate.ok_or(DecodeError::InvalidFormat)?,
        channels: params
            .channels
            .as_ref()
            .ok_or(DecodeError::InvalidFormat)?
            .count() as u16,
        samples: Vec::new(),
        loudness: super::dsp::Loudness::default(),
    };

    let mut packet_index = 0;
    while let Some(packet) = format.next_packet()? {
        if cancelled() {
            return Err(DecodeError::Cancelled);
        }
        if packet.track_id != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet)?;
        let (trim_start, trim_end) = if is_opus {
            let (start, end) = padding.frames(track_id, packet_index);
            (
                start.saturating_sub(packet.trim_start.get() as usize),
                end.saturating_sub(packet.trim_end.get() as usize),
            )
        } else {
            (0, 0)
        };
        packet_index += 1;
        let frames = decoded.frames();
        if trim_start.saturating_add(trim_end) > frames {
            return Err(DecodeError::Symphonia(SymphoniaError::DecodeError(
                "WebM padding exceeds decoded packet",
            )));
        }
        let new_sample_count = output
            .samples
            .len()
            .checked_add((frames - trim_start - trim_end).saturating_mul(output.channels as usize))
            .ok_or(DecodeError::PcmLimitExceeded {
                limit_bytes: max_pcm_bytes,
            })?;
        if new_sample_count > max_pcm_bytes / std::mem::size_of::<f32>() {
            return Err(DecodeError::PcmLimitExceeded {
                limit_bytes: max_pcm_bytes,
            });
        }
        output
            .samples
            .try_reserve_exact(new_sample_count - output.samples.len())
            .map_err(|_| DecodeError::PcmAllocation)?;
        // Symphonia replaces the destination Vec; append each packet explicitly.
        let mut packet_samples = Vec::new();
        decoded.copy_to_vec_interleaved::<f32>(&mut packet_samples);
        let channels = output.channels as usize;
        output.samples.extend_from_slice(
            &packet_samples[trim_start * channels..(frames - trim_end) * channels],
        );
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn tiny_pcm_wav() -> Vec<u8> {
        let pcm: [i16; 4] = [i16::MIN, -16_384, 16_384, i16::MAX];
        let data_len = (pcm.len() * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1_u16.to_le_bytes()); // mono
        wav.extend_from_slice(&44_100_u32.to_le_bytes());
        wav.extend_from_slice(&(44_100_u32 * 2).to_le_bytes());
        wav.extend_from_slice(&2_u16.to_le_bytes());
        wav.extend_from_slice(&16_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for sample in pcm {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    #[test]
    fn decodes_pcm_wav_to_interleaved_float_samples() {
        let decoded = decode(Cursor::new(tiny_pcm_wav())).expect("decode WAV");
        assert_eq!(decoded.sample_rate, 44_100);
        assert_eq!(decoded.channels, 1);
        assert_eq!(decoded.samples.len(), 4);
        assert!((decoded.samples[0] + 1.0).abs() < 0.0001);
        assert!(decoded.samples[1] < 0.0);
        assert!(decoded.samples[2] > 0.0);
        assert!(decoded.samples[3] > 0.99);
    }

    #[test]
    fn rejects_pcm_growth_past_configured_memory_limit() {
        let error = decode_with_limit(Cursor::new(tiny_pcm_wav()), 8)
            .expect_err("four float samples exceed the eight-byte limit");
        assert!(matches!(
            error,
            DecodeError::PcmLimitExceeded { limit_bytes: 8 }
        ));
    }

    #[test]
    fn accepts_pcm_within_configured_memory_limit() {
        let decoded = decode_with_limit(Cursor::new(tiny_pcm_wav()), 16).expect("decode WAV");
        assert_eq!(decoded.samples.len() * std::mem::size_of::<f32>(), 16);
    }

    #[test]
    fn cancels_between_packets_without_returning_partial_audio() {
        let checks = std::cell::Cell::new(0);
        let result = decode_with_cancel(
            Cursor::new(include_bytes!("../../tests/fixtures/tone.flac").as_slice()),
            MAX_DECODED_PCM_BYTES,
            &|| {
                checks.set(checks.get() + 1);
                checks.get() > 2
            },
        );
        assert!(matches!(result, Err(DecodeError::Cancelled)));
    }

    #[test]
    fn rejects_invalid_input_without_panicking() {
        assert!(decode(Cursor::new(b"not audio".to_vec())).is_err());
    }
}

#[cfg(test)]
mod fixture_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn webm_discard_padding_matches_ogg_exactly_without_removing_real_pcm() {
        let ogg = decode(Cursor::new(
            include_bytes!("../../tests/fixtures/tone.opus").as_slice(),
        ))
        .unwrap();
        let webm = include_bytes!("../../tests/fixtures/tone.webm");
        let trimmed = decode(Cursor::new(webm.as_slice())).unwrap();
        assert_eq!(trimmed.samples.len(), 12_000 * 2);
        assert_eq!(trimmed.samples, ogg.samples);
        // Replacing the metadata element with Void must preserve all PCM.
        let mut unpadded = webm.to_vec();
        let index = unpadded
            .windows(2)
            .position(|pair| pair == [0x75, 0xa2])
            .unwrap();
        unpadded[index + 1] = 0xa3; // same-length unknown element ID
                                    // Container Duration is deliberately wrong; explicit padding alone
                                    // determines PCM length, even for sub-millisecond metadata rounding.
        let duration = unpadded
            .windows(2)
            .position(|pair| pair == [0x44, 0x89])
            .unwrap();
        let width = usize::from(unpadded[duration + 2] & 0x7f);
        unpadded[duration + 3..duration + 3 + width].fill(0);
        let raw = decode(Cursor::new(unpadded)).unwrap();
        assert_eq!(raw.samples.len(), (12_000 + 168) * 2);
        assert_eq!(
            &raw.samples[..trimmed.samples.len()],
            trimmed.samples.as_slice()
        );
        assert!(raw.samples[trimmed.samples.len()..]
            .iter()
            .any(|sample| *sample != 0.0));
    }

    #[test]
    fn decodes_original_flac_mp3_ogg_opus_and_webm_opus() {
        for (name, bytes) in [
            (
                "flac",
                include_bytes!("../../tests/fixtures/tone.flac").as_slice(),
            ),
            (
                "mp3",
                include_bytes!("../../tests/fixtures/tone.mp3").as_slice(),
            ),
            (
                "ogg opus",
                include_bytes!("../../tests/fixtures/tone.opus").as_slice(),
            ),
            (
                "webm opus",
                include_bytes!("../../tests/fixtures/tone.webm").as_slice(),
            ),
        ] {
            let audio =
                decode(Cursor::new(bytes)).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(audio.sample_rate, 48_000, "{name}");
            assert_eq!(audio.channels, 2, "{name}");
            let frames = audio.samples.len() / 2;
            assert!(
                (12_000..=12_050).contains(&frames),
                "{name}: {frames} frames"
            );
            assert!(
                audio.samples.iter().all(|sample| sample.is_finite()),
                "{name}"
            );
            let energy: f32 =
                audio.samples.iter().map(|s| s * s).sum::<f32>() / audio.samples.len() as f32;
            assert!(energy > 0.005 && energy < 0.1, "{name}: energy {energy}");
            let left: f32 = audio
                .samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|f| f[0] * f[0])
                .sum();
            let right: f32 = audio
                .samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|f| f[1] * f[1])
                .sum();
            assert!(left > right * 2.0, "{name}: channels must remain distinct");
        }
    }
}
