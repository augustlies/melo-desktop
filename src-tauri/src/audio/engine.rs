use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use super::{
    decoder,
    output::{AudioOutput, OutputError},
};

const CHUNK_FRAMES: usize = 1024;

#[derive(Debug)]
pub enum PlayerCommand {
    Load(PathBuf),
    LoadUrl(String),
    LoadUrlGeneration(String, u64),
    StreamLoaded(u64, Result<decoder::DecodedAudio, String>),
    Play,
    Pause,
    SeekMs(u64),
    Stop,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum PlayerEvent {
    Ready { duration_ms: u64 },
    PositionMs(u64),
    Finished,
    Error(String),
}

pub struct PlayerHandle {
    commands: Sender<PlayerCommand>,
    events: Receiver<PlayerEvent>,
    worker: Option<JoinHandle<()>>,
    generation: Arc<AtomicU64>,
}

impl PlayerHandle {
    /// Start the dedicated engine thread. Device creation and all decoding are
    /// kept off Tauri's async command executor.
    pub fn spawn() -> Self {
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let generation = Arc::new(AtomicU64::new(0));
        let worker_generation = Arc::clone(&generation);
        let worker_commands = command_tx.clone();
        let worker = thread::Builder::new()
            .name("melo-audio-engine".into())
            .spawn(move || run_engine(command_rx, worker_commands, event_tx, worker_generation))
            .expect("spawn audio engine thread");
        Self {
            commands: command_tx,
            events: event_rx,
            worker: Some(worker),
            generation,
        }
    }

    pub fn send(&self, command: PlayerCommand) -> Result<(), mpsc::SendError<PlayerCommand>> {
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let command = match command {
            PlayerCommand::LoadUrl(url) => PlayerCommand::LoadUrlGeneration(url, generation),
            command => command,
        };
        self.commands.send(command)
    }

    /// Non-blocking event poll for the low-frequency IPC event bridge.
    pub fn try_event(&self) -> Result<PlayerEvent, mpsc::TryRecvError> {
        self.events.try_recv()
    }
}

impl Drop for PlayerHandle {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        let _ = self.commands.send(PlayerCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run_engine(
    commands: Receiver<PlayerCommand>,
    command_sender: Sender<PlayerCommand>,
    events: Sender<PlayerEvent>,
    generation: Arc<AtomicU64>,
) {
    let mut output = match AudioOutput::open() {
        Ok(output) => output,
        Err(error) => {
            let _ = events.send(PlayerEvent::Error(error.to_string()));
            return;
        }
    };
    let mut decoded: Option<decoder::DecodedAudio> = None;
    let mut cursor = 0usize;
    let mut playing = false;
    let mut last_position_report = Instant::now();

    loop {
        if playing {
            match commands.recv_timeout(Duration::from_millis(10)) {
                Ok(command) => {
                    if handle_command(
                        command,
                        &mut output,
                        &events,
                        &mut decoded,
                        &mut cursor,
                        &mut playing,
                        &generation,
                        &command_sender,
                    ) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => pump(
                    &mut output,
                    &events,
                    &mut decoded,
                    &mut cursor,
                    &mut playing,
                    &mut last_position_report,
                ),
            }
        } else {
            match commands.recv() {
                Ok(command) => {
                    if handle_command(
                        command,
                        &mut output,
                        &events,
                        &mut decoded,
                        &mut cursor,
                        &mut playing,
                        &generation,
                        &command_sender,
                    ) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)] // Engine state is explicit; stream workers enqueue completion commands.
fn handle_command(
    command: PlayerCommand,
    output: &mut AudioOutput,
    events: &Sender<PlayerEvent>,
    decoded: &mut Option<decoder::DecodedAudio>,
    cursor: &mut usize,
    playing: &mut bool,
    generation: &Arc<AtomicU64>,
    commands: &Sender<PlayerCommand>,
) -> bool {
    match command {
        // PlayerHandle::send converts public LoadUrl requests to a generation-tagged variant.
        PlayerCommand::LoadUrl(_) => {}
        PlayerCommand::Load(path) => {
            *playing = false;
            let _ = output.pause();
            let _ = output.clear();
            match std::fs::File::open(&path)
                .map_err(|error| error.to_string())
                .and_then(|file| decoder::decode(file).map_err(|error| error.to_string()))
            {
                Ok(audio) => {
                    let duration_ms = audio.samples.len() as u64 * 1000
                        / (audio.sample_rate as u64 * audio.channels as u64).max(1);
                    *decoded = Some(audio);
                    *cursor = 0;
                    let _ = events.send(PlayerEvent::Ready { duration_ms });
                }
                Err(error) => {
                    *decoded = None;
                    let _ = events.send(PlayerEvent::Error(error));
                }
            }
        }
        PlayerCommand::LoadUrlGeneration(url, request_generation) => {
            *playing = false;
            *decoded = None;
            let _ = output.pause();
            let _ = output.clear();
            let generation = Arc::clone(generation);
            let completion = commands.clone();
            thread::spawn(move || {
                let result = super::stream::download_bounded(
                    &url,
                    Arc::clone(&generation),
                    request_generation,
                )
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    decoder::decode(std::io::Cursor::new(bytes)).map_err(|error| error.to_string())
                });
                let _ = completion.send(PlayerCommand::StreamLoaded(request_generation, result));
            });
        }
        PlayerCommand::StreamLoaded(request_generation, result) => {
            if generation.load(Ordering::Acquire) != request_generation {
                return false;
            }
            match result {
                Ok(audio) if audio.channels > 0 && audio.sample_rate > 0 => {
                    let duration_ms = audio.samples.len() as u64 * 1000
                        / (audio.sample_rate as u64 * audio.channels as u64);
                    *decoded = Some(audio);
                    *cursor = 0;
                    let _ = events.send(PlayerEvent::Ready { duration_ms });
                }
                Ok(_) => {
                    *decoded = None;
                    let _ = events.send(PlayerEvent::Error("invalid decoded audio format".into()));
                }
                Err(error) => {
                    *decoded = None;
                    let _ = events.send(PlayerEvent::Error(error));
                }
            }
        }
        PlayerCommand::Play => {
            if decoded.is_some() {
                *playing = true;
                if let Err(error) = output.resume() {
                    report_output_error(events, error);
                    *playing = false;
                }
            }
        }
        PlayerCommand::Pause => {
            *playing = false;
            if let Err(error) = output.pause() {
                report_output_error(events, error);
            }
        }
        PlayerCommand::SeekMs(position) => {
            if let Some(audio) = decoded.as_ref() {
                *cursor = seek_sample_offset(audio, position);
                if let Err(error) = output.clear() {
                    report_output_error(events, error);
                }
                let actual_position = sample_offset_ms(audio, *cursor);
                let _ = events.send(PlayerEvent::PositionMs(actual_position));
            }
        }
        PlayerCommand::Stop => {
            *playing = false;
            *cursor = 0;
            if let Err(error) = output.pause().and_then(|()| output.clear()) {
                report_output_error(events, error);
            }
        }
        PlayerCommand::Shutdown => return true,
    }
    false
}

fn pump(
    output: &mut AudioOutput,
    events: &Sender<PlayerEvent>,
    decoded: &mut Option<decoder::DecodedAudio>,
    cursor: &mut usize,
    playing: &mut bool,
    last_position_report: &mut Instant,
) {
    let Some(audio) = decoded.as_ref() else {
        *playing = false;
        return;
    };
    if *cursor >= audio.samples.len() {
        *playing = false;
        let _ = output.pause();
        let _ = events.send(PlayerEvent::Finished);
        return;
    }
    let output_channels = output.channels() as usize;
    let output_rate = output.sample_rate();
    let chunk = convert_chunk(audio, *cursor, output_rate, output_channels, CHUNK_FRAMES);
    match output.enqueue(&chunk) {
        Ok(()) => {
            // Advance by source frames represented by this output chunk.
            let out_frames = chunk.len() / output_channels;
            let source_frames = (out_frames as u128 * audio.sample_rate as u128
                / output_rate as u128)
                .max(1) as usize;
            *cursor = (*cursor + source_frames * audio.channels as usize).min(audio.samples.len());
            if last_position_report.elapsed() >= Duration::from_secs(1) {
                let position = *cursor as u64 * 1000
                    / (audio.sample_rate as u64 * audio.channels as u64).max(1);
                let _ = events.send(PlayerEvent::PositionMs(position));
                *last_position_report = Instant::now();
            }
        }
        Err(OutputError::BufferFull) => {}
        Err(error) => {
            *playing = false;
            let _ = events.send(PlayerEvent::Error(error.to_string()));
        }
    }
}

fn seek_sample_offset(audio: &decoder::DecodedAudio, position_ms: u64) -> usize {
    let channels = audio.channels as usize;
    if channels == 0 || audio.sample_rate == 0 {
        return 0;
    }
    let requested_frame = position_ms as u128 * audio.sample_rate as u128 / 1000;
    let requested_offset = requested_frame.saturating_mul(channels as u128);
    let sample_count = audio.samples.len() - audio.samples.len() % channels;
    requested_offset.min(sample_count as u128) as usize
}

fn sample_offset_ms(audio: &decoder::DecodedAudio, sample_offset: usize) -> u64 {
    let divisor = audio.sample_rate as u128 * audio.channels as u128;
    (sample_offset as u128 * 1000)
        .checked_div(divisor)
        .unwrap_or(0) as u64
}

fn convert_chunk(
    audio: &decoder::DecodedAudio,
    source_offset: usize,
    target_rate: u32,
    target_channels: usize,
    frames: usize,
) -> Vec<f32> {
    let source_channels = audio.channels as usize;
    let source_frames = audio.samples.len() / source_channels;
    let start_frame = source_offset / source_channels;
    let count = ((source_frames.saturating_sub(start_frame)) as u128 * target_rate as u128
        / audio.sample_rate as u128)
        .min(frames as u128) as usize;
    let mut converted = Vec::with_capacity(count * target_channels);
    for out_frame in 0..count {
        let source_frame = start_frame
            + (out_frame as u128 * audio.sample_rate as u128 / target_rate as u128) as usize;
        for channel in 0..target_channels {
            let sample = if source_channels == 1 {
                audio.samples[source_frame * source_channels]
            } else {
                audio.samples[source_frame * source_channels + channel.min(source_channels - 1)]
            };
            converted.push(sample);
        }
    }
    converted
}

fn report_output_error(events: &Sender<PlayerEvent>, error: OutputError) {
    let _ = events.send(PlayerEvent::Error(error.to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converts_mono_44100_to_stereo_48000_frames() {
        let input = decoder::DecodedAudio {
            sample_rate: 44_100,
            channels: 1,
            samples: vec![0.25; 441],
        };
        let output = convert_chunk(&input, 0, 48_000, 2, 480);
        assert_eq!(output.len(), 960);
        assert!(output
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| frame[0] == frame[1]));
        assert_eq!(output[0], 0.25);
    }

    #[test]
    fn seek_clamps_to_last_complete_frame_and_reports_actual_position() {
        let audio = decoder::DecodedAudio {
            sample_rate: 1_000,
            channels: 2,
            // Deliberately include a trailing incomplete frame to verify it is ignored.
            samples: vec![0.0; 2_005],
        };

        assert_eq!(seek_sample_offset(&audio, 0), 0);
        assert_eq!(seek_sample_offset(&audio, 750), 1_500);
        assert_eq!(seek_sample_offset(&audio, u64::MAX), 2_004);
        assert_eq!(
            sample_offset_ms(&audio, seek_sample_offset(&audio, u64::MAX)),
            1_002
        );
    }

    #[test]
    fn seek_on_invalid_audio_is_safe() {
        let mut audio = decoder::DecodedAudio {
            sample_rate: 44_100,
            channels: 0,
            samples: vec![0.0; 8],
        };
        assert_eq!(seek_sample_offset(&audio, u64::MAX), 0);
        audio.channels = 2;
        audio.sample_rate = 0;
        assert_eq!(seek_sample_offset(&audio, u64::MAX), 0);
        assert_eq!(sample_offset_ms(&audio, 4), 0);
    }
}
