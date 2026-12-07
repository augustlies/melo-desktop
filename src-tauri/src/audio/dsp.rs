//! Bounded DSP on loading/engine workers; never on the CPAL callback or UI thread.
use super::decoder::DecodedAudio;
use ebur128::{EbuR128, Mode};
use lofty::{file::TaggedFileExt, tag::ItemKey};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use std::{collections::VecDeque, path::Path};

const BLOCK: usize = 1024;
const CEILING: f64 = 0.891_250_938; // -1 dBFS headroom
const TARGET_LUFS: f64 = -18.0;

#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Normalization {
    Off,
    #[default]
    Track,
}

/// App volume is independent of per-track loudness and never boosts above unity.
#[derive(Debug, Clone, Copy)]
pub struct Volume {
    level: u8,
    muted: bool,
}
impl Default for Volume {
    fn default() -> Self {
        Self {
            level: 100,
            muted: false,
        }
    }
}
impl Volume {
    pub fn new(level: u8, muted: bool) -> Result<Self, String> {
        if level > 100 {
            return Err("Volume must be between 0 and 100".into());
        }
        Ok(Self { level, muted })
    }
    pub fn linear(self) -> f32 {
        if self.muted {
            0.0
        } else {
            (self.level as f32 / 100.0).powi(2)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudness {
    pub gain_db: f64,
    pub peak: f64,
}
impl Default for Loudness {
    fn default() -> Self {
        Self {
            gain_db: 0.0,
            peak: 0.0,
        }
    }
}
impl Loudness {
    pub fn linear(self, mode: Normalization) -> f32 {
        if matches!(mode, Normalization::Off) {
            return 1.0;
        }
        let requested = 10.0_f64.powf(self.gain_db.clamp(-60.0, 20.0) / 20.0);
        requested.min(if self.peak > 0.0 {
            CEILING / self.peak
        } else {
            1.0
        }) as f32
    }
}

fn gain(value: &str) -> Option<f64> {
    let value = value.trim();
    let value = value
        .strip_suffix("dB")
        .or_else(|| value.strip_suffix("db"))
        .unwrap_or(value)
        .trim();
    value
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && (-60.0..=30.0).contains(v))
}

/// Tags take precedence over measured loudness. R128's Q7.8 tag targets -23 LUFS;
/// +5 dB adapts it to the same -18 LUFS playback reference. OpusHead gain is
/// already applied by the decoder and is not applied again here.
pub fn tag_gain(path: &Path) -> Option<f64> {
    let tagged = lofty::probe::Probe::open(path)
        .ok()?
        .options(
            lofty::config::ParseOptions::new()
                .read_properties(false)
                .read_cover_art(false),
        )
        .read()
        .ok()?;
    for tag in tagged.tags() {
        if let Some(value) = tag.get_string(ItemKey::ReplayGainTrackGain).and_then(gain) {
            return Some(value);
        }
        if let Some(value) = tag
            .get_string(ItemKey::R128TrackGain)
            .and_then(|s| s.trim().parse::<i16>().ok())
        {
            return Some(f64::from(value) / 256.0 + 5.0);
        }
    }
    None
}

/// Integrated BS.1770/EBU R128 gating and oversampled true-peak analysis.
/// Histogram mode bounds the analyzer's memory even for long recordings.
pub fn analyze(
    audio: &DecodedAudio,
    tagged_gain: Option<f64>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Loudness, String> {
    if audio.samples.is_empty()
        || !(1..=2).contains(&audio.channels)
        || !(8_000..=384_000).contains(&audio.sample_rate)
    {
        return Err("only mono/stereo audio at 8–384 kHz is supported".into());
    }
    let mut meter = EbuR128::new(
        audio.channels as u32,
        audio.sample_rate,
        Mode::I | Mode::TRUE_PEAK | Mode::HISTOGRAM,
    )
    .map_err(|e| e.to_string())?;
    for block in audio.samples.chunks(BLOCK * audio.channels as usize) {
        if cancelled() {
            return Err("audio analysis was superseded".into());
        }
        if block.iter().any(|s| !s.is_finite()) {
            return Err("audio contains non-finite PCM".into());
        }
        meter.add_frames_f32(block).map_err(|e| e.to_string())?;
    }
    let measured = meter
        .loudness_global()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| TARGET_LUFS - v);
    let peak = (0..audio.channels as u32)
        .filter_map(|c| meter.true_peak(c).ok())
        .fold(0.0_f64, f64::max);
    Ok(Loudness {
        gain_db: tagged_gain.or(measured).unwrap_or(0.0).clamp(-60.0, 20.0),
        peak,
    })
}

/// Per-track sinc resampler with an exact rational output length. Flush padding
/// is used only internally; its latency and tail never reach the output queue.
/// Source PCM remains the only full-track allocation. Working buffers are O(BLOCK).
pub struct PcmStream {
    resampler: Option<SincFixedIn<f32>>,
    cursor: usize,
    total: usize,
    generated: usize,
    skip: usize,
    output_channels: usize,
    input: Vec<Vec<f32>>,
    pending: VecDeque<f32>,
}
impl PcmStream {
    pub fn new(
        audio: &DecodedAudio,
        start: usize,
        rate: u32,
        channels: u16,
    ) -> Result<Self, String> {
        if audio.sample_rate == 0
            || !(1..=2).contains(&audio.channels)
            || rate == 0
            || !(1..=2).contains(&channels)
        {
            return Err("unsupported audio output layout".into());
        }
        let frames = audio.samples.len() / audio.channels as usize;
        let total = ((frames.saturating_sub(start) as u128 * rate as u128)
            .div_ceil(audio.sample_rate as u128)) as usize;
        let resampler = if audio.sample_rate == rate {
            None
        } else {
            Some(
                SincFixedIn::new(
                    rate as f64 / audio.sample_rate as f64,
                    1.0,
                    SincInterpolationParameters {
                        sinc_len: 128,
                        f_cutoff: 0.92,
                        interpolation: SincInterpolationType::Linear,
                        oversampling_factor: 128,
                        window: WindowFunction::BlackmanHarris2,
                    },
                    BLOCK,
                    audio.channels as usize,
                )
                .map_err(|e| e.to_string())?,
            )
        };
        let skip = resampler.as_ref().map(|r| r.output_delay()).unwrap_or(0);
        Ok(Self {
            resampler,
            cursor: start.min(frames),
            total,
            generated: 0,
            skip,
            output_channels: channels as usize,
            input: vec![vec![0.0; BLOCK]; audio.channels as usize],
            pending: VecDeque::new(),
        })
    }
    pub fn total(&self) -> u64 {
        self.total as u64
    }
    pub fn next(&mut self, audio: &DecodedAudio) -> Result<Vec<f32>, String> {
        while self.pending.len() < BLOCK * self.output_channels && self.generated < self.total {
            let frames = audio.samples.len() / audio.channels as usize;
            let count = frames.saturating_sub(self.cursor).min(BLOCK);
            for (channel, plane) in self.input.iter_mut().enumerate() {
                plane.fill(0.0);
                for (i, slot) in plane.iter_mut().take(count).enumerate() {
                    *slot = audio.samples[(self.cursor + i) * audio.channels as usize + channel];
                }
            }
            self.cursor += count;
            let planes = if let Some(resampler) = &mut self.resampler {
                resampler
                    .process(&self.input, None)
                    .map_err(|e| e.to_string())?
            } else {
                self.input.clone()
            };
            let skip = self.skip.min(planes[0].len());
            self.skip -= skip;
            let available = (planes[0].len() - skip).min(self.total - self.generated);
            for i in skip..skip + available {
                for c in 0..self.output_channels {
                    let value = if self.output_channels == 1 && planes.len() == 2 {
                        (planes[0][i] + planes[1][i]) * 0.5
                    } else {
                        planes[c.min(planes.len() - 1)][i]
                    };
                    self.pending.push_back(value);
                }
            }
            self.generated += available;
        }
        let count = self.pending.len().min(BLOCK * self.output_channels);
        Ok(self.pending.drain(..count).collect())
    }
}

/// Settings changes ramp over 10 ms, shared by channels. Track boundaries set
/// their own gain immediately, preserving gapless album samples without fades.
pub struct GainRamp {
    current: f32,
}
impl GainRamp {
    pub fn new(value: f32) -> Self {
        Self { current: value }
    }
    pub fn apply(&mut self, samples: &mut [f32], target: f32, rate: u32, channels: u16) {
        let step = (target - self.current) / (rate as f32 * 0.01).max(1.0);
        for frame in samples.chunks_mut(channels as usize) {
            if (target - self.current).abs() <= step.abs() {
                self.current = target;
            } else {
                self.current += step;
            }
            for sample in frame {
                *sample = (*sample * self.current).clamp(-1.0, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(rate: u32, hz: f32, amplitude: f32, seconds: usize) -> DecodedAudio {
        DecodedAudio {
            sample_rate: rate,
            channels: 1,
            samples: (0..rate as usize * seconds)
                .map(|i| {
                    amplitude
                        * (std::f64::consts::TAU * hz as f64 * i as f64 / rate as f64).sin() as f32
                })
                .collect(),
            loudness: Loudness::default(),
        }
    }
    fn rendered(audio: &DecodedAudio, rate: u32) -> Vec<f32> {
        let mut stream = PcmStream::new(audio, 0, rate, 1).unwrap();
        let mut result = Vec::new();
        loop {
            let chunk = stream.next(audio).unwrap();
            if chunk.is_empty() {
                break;
            }
            result.extend(chunk);
        }
        assert_eq!(result.len() as u64, stream.total());
        result
    }
    #[test]
    fn r128_equalizes_different_levels_and_limits_true_peak() {
        let quiet = tone(48000, 1000.0, 0.03, 2);
        let loud = tone(48000, 1000.0, 0.3, 2);
        let a = analyze(&quiet, None, &|| false).unwrap();
        let b = analyze(&loud, None, &|| false).unwrap();
        assert!((a.gain_db - b.gain_db - 20.0).abs() < 0.1);
        assert!(
            (0.03 * a.linear(Normalization::Track) - 0.3 * b.linear(Normalization::Track)).abs()
                < 0.001
        );
        let limited = analyze(&loud, Some(20.0), &|| false).unwrap();
        assert!(limited.linear(Normalization::Track) as f64 * limited.peak <= CEILING + 1e-6);
        assert_eq!(limited.linear(Normalization::Off), 1.0);
        assert!(analyze(&loud, None, &|| true).is_err());
    }
    #[test]
    fn silence_invalid_pcm_and_gain_tags_do_not_create_extreme_gain() {
        let mut a = tone(48000, 1000.0, 0.0, 1);
        assert_eq!(
            analyze(&a, None, &|| false)
                .unwrap()
                .linear(Normalization::Track),
            1.0
        );
        a.samples[0] = f32::NAN;
        assert!(analyze(&a, None, &|| false).is_err());
        assert_eq!(gain(" -7.25 dB "), Some(-7.25));
        for v in ["NaN", "inf", "1000 dB", "-99"] {
            assert_eq!(gain(v), None);
        }
    }
    #[test]
    fn sinc_rejects_aliases_preserves_duration_and_mono_mapping() {
        let audible = rendered(&tone(96000, 1000.0, 0.5, 1), 48000);
        let ultrasonic = rendered(&tone(96000, 35000.0, 0.5, 1), 48000);
        let rms = |v: &[f32]| {
            (v[1000..v.len() - 1000].iter().map(|s| s * s).sum::<f32>() / (v.len() - 2000) as f32)
                .sqrt()
        };
        assert!((rms(&audible) - 0.35355).abs() < 0.002);
        assert!(rms(&ultrasonic) < 0.001, "alias RMS {}", rms(&ultrasonic));
        for rate in [8000, 44100, 48000, 96000, 192000] {
            let mut audio = tone(rate, 440.0, 0.1, 1);
            audio.samples.push(0.1);
            let resampled = rendered(&audio, 48000);
            assert_eq!(
                resampled.len(),
                ((rate as usize + 1) * 48000).div_ceil(rate as usize)
            );
        }
    }
    #[test]
    fn gain_change_is_smooth_and_channels_remain_equal() {
        let mut ramp = GainRamp::new(1.0);
        let mut pcm = vec![0.5; 2048];
        ramp.apply(&mut pcm, 0.5, 48000, 2);
        assert!(pcm[0] > 0.49);
        assert!((pcm[1000] - 0.25).abs() < 1e-5);
        assert!(pcm.chunks(2).all(|s| s[0] == s[1]));
    }
    #[test]
    fn volume_is_bounded_perceptual_and_mute_ramps_to_exact_zero() {
        assert!(Volume::new(101, false).is_err());
        assert_eq!(Volume::default().linear(), 1.0);
        assert_eq!(Volume::new(50, false).unwrap().linear(), 0.25);
        assert_eq!(Volume::new(0, false).unwrap().linear(), 0.0);
        let mut ramp = GainRamp::new(0.25);
        let mut pcm = vec![0.4; 2048];
        ramp.apply(&mut pcm, Volume::new(50, true).unwrap().linear(), 48000, 2);
        assert!(pcm[0] > 0.099);
        assert!(pcm[960..].iter().all(|s| *s == 0.0));
        assert!(pcm.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
        assert!(pcm.windows(2).all(|s| (s[1] - s[0]).abs() < 0.001));
    }
    #[test]
    fn real_local_replaygain_and_r128_tags_override_measurement() {
        use lofty::{
            prelude::TagExt,
            tag::{Tag, TagType},
        };
        let dir = tempfile::tempdir().unwrap();
        for (name, tag_type, key, value, expected) in [
            (
                "tagged.mp3",
                TagType::Id3v2,
                ItemKey::ReplayGainTrackGain,
                "-7.25 dB",
                -7.25,
            ),
            (
                "tagged.opus",
                TagType::VorbisComments,
                ItemKey::R128TrackGain,
                "-1280",
                0.0,
            ),
        ] {
            let source = if name.ends_with("mp3") {
                include_bytes!("../../tests/fixtures/tone.mp3").as_slice()
            } else {
                include_bytes!("../../tests/fixtures/tone.opus").as_slice()
            };
            let path = dir.path().join(name);
            std::fs::write(&path, source).unwrap();
            let mut tag = Tag::new(tag_type);
            tag.insert_text(key, value.into());
            tag.save_to_path(&path, lofty::config::WriteOptions::default())
                .unwrap();
            assert_eq!(tag_gain(&path), Some(expected));
            let audio = tone(48000, 1000.0, 0.1, 1);
            assert_eq!(
                analyze(&audio, tag_gain(&path), &|| false).unwrap().gain_db,
                expected
            );
        }
    }
}
