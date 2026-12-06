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

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("audio contains no decodable track")]
    NoTrack,
    #[error("audio track has no sample rate or channel layout")]
    InvalidFormat,
    #[error("audio decode failed: {0}")]
    Symphonia(#[from] SymphoniaError),
}

/// Decode one supported media stream into interleaved f32 PCM.
/// Callers should run this on the player worker, never an IPC async task.
pub fn decode<R: MediaSource + 'static>(reader: R) -> Result<DecodedAudio, DecodeError> {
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
    fn rejects_invalid_input_without_panicking() {
        assert!(decode(Cursor::new(b"not audio".to_vec())).is_err());
    }
}
