use symphonia::{
    core::{
        codecs::{audio::AudioDecoderOptions, CodecParameters},
        errors::Error as SymphoniaError,
        formats::{probe::Hint, FormatOptions, TrackType},
        io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions},
        meta::MetadataOptions,
    },
    default::{get_codecs, get_probe},
};

#[derive(Debug, Clone, PartialEq)]
pub struct DecodedAudio {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved, normalized floating-point PCM samples.
    pub samples: Vec<f32>,
}

const MAX_DECODED_PCM_BYTES: usize = 512 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("audio contains no decodable track")]
    NoTrack,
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
    decode_with_limit(reader, MAX_DECODED_PCM_BYTES)
}

fn decode_with_limit<R: MediaSource + 'static>(
    reader: R,
    max_pcm_bytes: usize,
) -> Result<DecodedAudio, DecodeError> {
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
    let mut decoder = get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default())?;
    let mut output = DecodedAudio {
        sample_rate: params.sample_rate.ok_or(DecodeError::InvalidFormat)?,
        channels: params
            .channels
            .as_ref()
            .ok_or(DecodeError::InvalidFormat)?
            .count() as u16,
        samples: Vec::new(),
    };

    while let Some(packet) = format.next_packet()? {
        if packet.track_id != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet)?;
        let new_sample_count = output
            .samples
            .len()
            .checked_add(decoded.frames().saturating_mul(output.channels as usize))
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
        decoded.copy_to_vec_interleaved::<f32>(&mut output.samples);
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
    fn rejects_invalid_input_without_panicking() {
        assert!(decode(Cursor::new(b"not audio".to_vec())).is_err());
    }
}
