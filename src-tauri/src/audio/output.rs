use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
};

const BUFFER_SECONDS: usize = 8;

#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("no default audio output device is available")]
    NoDevice,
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
    capacity: usize,
    sample_rate: u32,
    channels: u16,
}

impl AudioOutput {
    pub fn open() -> Result<Self, OutputError> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(OutputError::NoDevice)?;
        let supported = device.default_output_config()?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels();
        let config: StreamConfig = supported.into();
        let capacity = sample_rate as usize * channels as usize * BUFFER_SECONDS;
        let samples = Arc::new(Mutex::new(VecDeque::with_capacity(capacity)));
        let callback_samples = Arc::clone(&samples);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build_stream::<f32>(&device, config, callback_samples)?,
            SampleFormat::F64 => build_stream::<f64>(&device, config, callback_samples)?,
            SampleFormat::I16 => build_stream::<i16>(&device, config, callback_samples)?,
            SampleFormat::I32 => build_stream::<i32>(&device, config, callback_samples)?,
            SampleFormat::U16 => build_stream::<u16>(&device, config, callback_samples)?,
            SampleFormat::U32 => build_stream::<u32>(&device, config, callback_samples)?,
            format => return Err(OutputError::UnsupportedFormat(format)),
        };
        stream.play()?;
        Ok(Self {
            stream,
            samples,
            capacity,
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
        enqueue_bounded(&self.samples, self.capacity, pcm)
    }

    pub fn clear(&self) -> Result<(), OutputError> {
        self.samples
            .lock()
            .map_err(|_| OutputError::Poisoned)?
            .clear();
        Ok(())
    }

    pub fn pause(&self) -> Result<(), OutputError> {
        self.stream.pause()?;
        Ok(())
    }

    pub fn resume(&self) -> Result<(), OutputError> {
        self.stream.play()?;
        Ok(())
    }

    pub fn queued_samples(&self) -> Result<usize, OutputError> {
        self.samples
            .lock()
            .map(|samples| samples.len())
            .map_err(|_| OutputError::Poisoned)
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
) -> Result<Stream, OutputError>
where
    T: SizedSample + FromSample<f32>,
{
    Ok(device.build_output_stream(
        config,
        move |output: &mut [T], _| {
            if let Ok(mut queue) = samples.try_lock() {
                for slot in output {
                    *slot = T::from_sample(queue.pop_front().unwrap_or(0.0));
                }
            } else {
                for slot in output {
                    *slot = T::from_sample(0.0);
                }
            }
        },
        |error| eprintln!("audio output stream error: {error}"),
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
