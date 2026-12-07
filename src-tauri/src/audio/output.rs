use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    BufferSize, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, SupportedBufferSize,
};

const BUFFER_MILLISECONDS: usize = 250;

#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("no default audio output device is available")]
    NoDevice,
    #[error("audio output device was invalidated; select the track again to retry")]
    Invalidated,
    #[error("audio DSP failed: {0}")]
    Dsp(String),
    #[error("audio device operation failed: {0}")]
    Device(#[from] cpal::Error),
    #[error("unsupported output sample format: {0}")]
    UnsupportedFormat(SampleFormat),
    #[error("audio output buffer is full; submit smaller PCM chunks")]
    BufferFull,
    #[error("audio output buffer lock is poisoned")]
    Poisoned,
}

/// A bounded PCM queue drained by CPAL's real-time callback. The callback never
/// waits for data: it emits silence on underrun. Keep submitted chunks small.
pub struct AudioOutput {
    stream: Stream,
    samples: Arc<Mutex<VecDeque<f32>>>,
    pending: Arc<Mutex<PendingAudio>>,
    capacity: usize,
    failed: Arc<AtomicBool>,
    sample_rate: u32,
    channels: u16,
}

#[derive(Default)]
struct PendingAudio {
    until: Option<Instant>,
    paused_at: Option<Instant>,
}

impl AudioOutput {
    pub fn open() -> Result<Self, OutputError> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(OutputError::NoDevice)?;
        let supported = device.default_output_config()?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels();
        let mut config: StreamConfig = supported.into();
        // PulseAudio's unspecified default may request multiple seconds at once.
        // That exceeds our bounded queue and inserts silence between each refill.
        // Use a supported period comfortably below the queue capacity instead.
        if let SupportedBufferSize::Range { min, max } = supported.buffer_size() {
            config.buffer_size = BufferSize::Fixed(1024_u32.clamp(*min, *max));
        }
        let callback_frames = match config.buffer_size {
            BufferSize::Fixed(frames) => frames as usize,
            BufferSize::Default => 0,
        };
        let capacity = (sample_rate as usize * BUFFER_MILLISECONDS / 1000)
            .max(callback_frames.saturating_mul(2))
            * channels as usize;
        let samples = Arc::new(Mutex::new(VecDeque::with_capacity(capacity)));
        let callback_samples = Arc::clone(&samples);
        let pending = Arc::new(Mutex::new(PendingAudio::default()));
        let failed = Arc::new(AtomicBool::new(false));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build_stream::<f32>(
                &device,
                config,
                callback_samples,
                pending.clone(),
                failed.clone(),
            )?,
            SampleFormat::F64 => build_stream::<f64>(
                &device,
                config,
                callback_samples,
                pending.clone(),
                failed.clone(),
            )?,
            SampleFormat::I16 => build_stream::<i16>(
                &device,
                config,
                callback_samples,
                pending.clone(),
                failed.clone(),
            )?,
            SampleFormat::I32 => build_stream::<i32>(
                &device,
                config,
                callback_samples,
                pending.clone(),
                failed.clone(),
            )?,
            SampleFormat::U16 => build_stream::<u16>(
                &device,
                config,
                callback_samples,
                pending.clone(),
                failed.clone(),
            )?,
            SampleFormat::U32 => build_stream::<u32>(
                &device,
                config,
                callback_samples,
                pending.clone(),
                failed.clone(),
            )?,
            format => return Err(OutputError::UnsupportedFormat(format)),
        };
        stream.play()?;
        Ok(Self {
            stream,
            samples,
            pending,
            capacity,
            failed,
            sample_rate,
            channels,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Append interleaved f32 PCM. Returns an error instead of growing without
    /// bound, so decoding can be paced by the dedicated player worker.
    pub fn enqueue(&self, pcm: &[f32]) -> Result<(), OutputError> {
        if self.failed.load(Ordering::Acquire) {
            return Err(OutputError::Invalidated);
        }
        enqueue_bounded(&self.samples, self.capacity, pcm)
    }

    pub fn clear(&self) -> Result<(), OutputError> {
        self.samples
            .lock()
            .map_err(|_| OutputError::Poisoned)?
            .clear();
        *self.pending.lock().map_err(|_| OutputError::Poisoned)? = PendingAudio::default();
        Ok(())
    }

    pub fn pause(&self) -> Result<(), OutputError> {
        self.stream.pause()?;
        let mut pending = self.pending.lock().map_err(|_| OutputError::Poisoned)?;
        pending.paused_at.get_or_insert(Instant::now());
        Ok(())
    }

    pub fn resume(&self) -> Result<(), OutputError> {
        {
            let mut pending = self.pending.lock().map_err(|_| OutputError::Poisoned)?;
            if let Some(paused) = pending.paused_at.take() {
                if let Some(until) = pending.until {
                    pending.until = Some(until + paused.elapsed());
                }
            }
        }
        self.stream.play()?;
        Ok(())
    }

    pub fn queued_samples(&self) -> Result<usize, OutputError> {
        if self.failed.load(Ordering::Acquire) {
            return Err(OutputError::Invalidated);
        }
        // Keep queue and backend-tail accounting in one consistent snapshot.
        let samples = self.samples.lock().map_err(|_| OutputError::Poisoned)?;
        let queued = samples.len();
        let pending = self.pending.lock().map_err(|_| OutputError::Poisoned)?;
        let now = pending.paused_at.unwrap_or_else(Instant::now);
        let frames = pending
            .until
            .map(|until| {
                (until.saturating_duration_since(now).as_secs_f64() * self.sample_rate as f64)
                    .ceil() as usize
            })
            .unwrap_or(0);
        Ok(queued + frames * self.channels as usize)
    }

    pub fn is_running(&self) -> bool {
        let _keep_stream_alive = &self.stream;
        true
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    samples: Arc<Mutex<VecDeque<f32>>>,
    pending: Arc<Mutex<PendingAudio>>,
    failed: Arc<AtomicBool>,
) -> Result<Stream, OutputError>
where
    T: SizedSample + FromSample<f32>,
{
    Ok(device.build_output_stream(
        config,
        move |output: &mut [T], info| {
            if let (Ok(mut queue), Ok(mut pending)) = (samples.try_lock(), pending.try_lock()) {
                let written = queue.len().min(output.len());
                for slot in output {
                    *slot = T::from_sample(queue.pop_front().unwrap_or(0.0));
                }
                if written > 0 {
                    // The callback has only handed PCM to the backend. Include
                    // its predicted playback time before reporting completion.
                    let timestamp = info.timestamp();
                    let latency = timestamp.playback.duration_since(timestamp.callback);
                    let duration = Duration::from_secs_f64(
                        written as f64 / (config.channels as f64 * config.sample_rate as f64),
                    );
                    pending.until = Some(Instant::now() + latency + duration);
                }
            } else {
                for slot in output {
                    *slot = T::from_sample(0.0);
                }
            }
        },
        move |error| {
            failed.store(true, Ordering::Release);
            eprintln!("audio output stream error: {error}");
        },
        None,
    )?)
}

fn enqueue_bounded(
    queue: &Mutex<VecDeque<f32>>,
    capacity: usize,
    pcm: &[f32],
) -> Result<(), OutputError> {
    let mut samples = queue.lock().map_err(|_| OutputError::Poisoned)?;
    if pcm.len() > capacity.saturating_sub(samples.len()) {
        return Err(OutputError::BufferFull);
    }
    samples.extend(pcm.iter().copied());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_queue_rejects_overflow_and_accepts_after_drain() {
        let queue = Mutex::new(VecDeque::new());
        enqueue_bounded(&queue, 3, &[0.1, 0.2]).unwrap();
        assert!(matches!(
            enqueue_bounded(&queue, 3, &[0.3, 0.4]),
            Err(OutputError::BufferFull)
        ));
        assert_eq!(queue.lock().unwrap().len(), 2);
        queue.lock().unwrap().pop_front();
        enqueue_bounded(&queue, 3, &[0.3, 0.4]).unwrap();
        assert_eq!(queue.lock().unwrap().len(), 3);
    }
}
