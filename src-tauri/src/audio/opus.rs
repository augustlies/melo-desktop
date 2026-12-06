//! Application adapter for the pure Rust Opus decoder (mono/stereo mapping 0).
use opus_decoder::OpusDecoder;
use symphonia::core::{
    audio::{AsGenericAudioBufferRef, AudioBuffer, AudioSpec, GenericAudioBufferRef},
    codecs::{
        audio::{
            well_known::CODEC_ID_OPUS, AudioCodecParameters, AudioDecoder, AudioDecoderOptions,
            FinalizeResult,
        },
        registry::{RegisterableAudioDecoder, SupportedAudioCodec},
        CodecInfo,
    },
    errors::{Error, Result},
    packet::PacketRef,
};

const INFO: CodecInfo = CodecInfo {
    short_name: "opus",
    long_name: "Pure Rust Opus",
    profiles: &[],
};

pub struct OpusAdapter {
    params: AudioCodecParameters,
    decoder: OpusDecoder,
    pcm: Vec<f32>,
    buffer: AudioBuffer<f32>,
    gain: f32,
    gapless: bool,
    skip: usize,
}

impl RegisterableAudioDecoder for OpusAdapter {
    fn try_registry_new(
        params: &AudioCodecParameters,
        opts: &AudioDecoderOptions,
    ) -> Result<Box<dyn AudioDecoder>> {
        let header = params
            .extra_data
            .as_deref()
            .ok_or(Error::DecodeError("missing OpusHead"))?;
        if header.len() < 19 || &header[..8] != b"OpusHead" || header[8] > 15 {
            return Err(Error::DecodeError("invalid OpusHead"));
        }
        let channels = params
            .channels
            .clone()
            .ok_or(Error::DecodeError("missing Opus channels"))?;
        let count = channels.count();
        if header[18] != 0 || !(1..=2).contains(&count) || usize::from(header[9]) != count {
            return Err(Error::Unsupported(
                "only mono/stereo Opus mapping 0 is supported",
            ));
        }
        let mut params = params.clone();
        params.sample_rate = Some(48_000);
        let decoder = OpusDecoder::new(48_000, count)
            .map_err(|_| Error::DecodeError("invalid Opus configuration"))?;
        let capacity = OpusDecoder::MAX_FRAME_SIZE_48K;
        let gain_db = f32::from(i16::from_le_bytes([header[16], header[17]])) / 256.0;
        Ok(Box::new(Self {
            params,
            decoder,
            pcm: vec![0.0; capacity * count],
            buffer: AudioBuffer::new(AudioSpec::new(48_000, channels), capacity),
            gain: 10.0_f32.powf(gain_db / 20.0),
            gapless: opts.gapless,
            skip: u16::from_le_bytes([header[10], header[11]]) as usize,
        }))
    }
    fn supported_codecs() -> &'static [SupportedAudioCodec] {
        &[SupportedAudioCodec {
            id: CODEC_ID_OPUS,
            info: INFO,
        }]
    }
}

impl AudioDecoder for OpusAdapter {
    fn reset(&mut self) {
        self.decoder.reset();
        self.buffer.clear();
    }
    fn codec_info(&self) -> &CodecInfo {
        &INFO
    }
    fn codec_params(&self) -> &AudioCodecParameters {
        &self.params
    }
    fn decode_ref(&mut self, packet: &PacketRef<'_>) -> Result<GenericAudioBufferRef<'_>> {
        self.buffer.clear();
        if packet.data.is_empty() {
            return Err(Error::DecodeError("empty Opus packet"));
        }
        let frames = self
            .decoder
            .decode_float(packet.data, &mut self.pcm, false)
            .map_err(|_| Error::DecodeError("invalid Opus packet"))?;
        let channels = self.params.channels.as_ref().unwrap().count();
        self.buffer.render_with(Some(frames), |frame, planes| {
            for (channel, plane) in planes.iter_mut().enumerate() {
                plane[frame] = self.pcm[frame * channels + channel] * self.gain;
            }
            Ok(())
        })?;
        if self.gapless {
            let start = self.skip.max(packet.trim_start.get() as usize).min(frames);
            self.skip = self.skip.saturating_sub(start);
            self.buffer.trim(start, packet.trim_end.get() as usize);
        }
        Ok(self.buffer.as_generic_audio_buffer_ref())
    }
    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }
    fn last_decoded(&self) -> GenericAudioBufferRef<'_> {
        self.buffer.as_generic_audio_buffer_ref()
    }
}
