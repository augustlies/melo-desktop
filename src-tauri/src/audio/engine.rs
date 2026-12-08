use super::{
    decoder::{self, DecodedAudio},
    dsp::{self, GainRamp, Normalization, PcmStream, Volume},
    loading::LoadingWorker,
    output::{AudioOutput, OutputError},
};
use std::{
    cell::Cell,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Debug)]
pub enum PlayerCommand {
    Load(PathBuf),
    LoadUrl(String, std::collections::BTreeMap<String, String>),
    LoadPrivate { app_data: PathBuf, identity: String },
    QueueNext(NextTrack),
    ClearNext { after_id: u64 },
    Normalize(Normalization),
    Volume(Volume),
    SleepTimer(Option<Duration>),
    SleepTimerStatus,
    PlayAtRevision(u64),
    Play,
    Pause,
    SeekMs(u64),
    Stop,
    Shutdown,
}

#[derive(Debug, Clone)]
pub struct NextTrack {
    pub request_id: u64,
    pub after_id: u64,
    pub path: PathBuf,
    pub track_id: Option<String>,
    pub origin: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum PlayerEvent {
    Ready {
        #[serde(rename = "durationMs")]
        duration_ms: u64,
    },
    PositionMs(u64),
    Playing(bool),
    Finished,
    SleepTimer {
        revision: u64,
        #[serde(rename = "remainingMs")]
        remaining_ms: Option<u64>,
        expired: bool,
    },
    NextReady {
        #[serde(rename = "nextId")]
        next_id: u64,
    },
    Transition {
        #[serde(rename = "fromRequestId")]
        from_request_id: u64,
        #[serde(rename = "trackId")]
        track_id: Option<String>,
        origin: String,
        path: PathBuf,
    },
    Error(String),
}

/// Playback events retain their load request after later transport commands.
/// SleepTimer is process-wide state and must be handled before load-ID filtering;
/// its own revision rejects stale timer status without changing playback identity.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerNotification {
    pub request_id: u64,
    #[serde(flatten)]
    pub event: PlayerEvent,
}

struct Message {
    request_id: u64,
    generation: u64,
    command: Work,
    preload_token: u64,
}
enum Work {
    Command(PlayerCommand),
    Loaded(Result<DecodedAudio, String>),
    Preloaded {
        next: NextTrack,
        token: u64,
        result: Result<DecodedAudio, String>,
    },
}

pub struct PlayerHandle {
    commands: Sender<Message>,
    events: Receiver<PlayerNotification>,
    worker: Option<JoinHandle<()>>,
    generation: Arc<AtomicU64>,
    preload_generation: Arc<AtomicU64>,
    queue_sequence: AtomicU64,
}
impl PlayerHandle {
    pub fn spawn() -> Self {
        Self::with_output(AudioOutput::open)
    }

    fn with_output<O: PlaybackOutput + 'static>(
        factory: impl Fn() -> Result<O, OutputError> + Send + 'static,
    ) -> Self {
        let (commands, command_rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        let generation = Arc::new(AtomicU64::new(0));
        let worker_generation = generation.clone();
        let preload_generation = Arc::new(AtomicU64::new(0));
        let worker_preload = preload_generation.clone();
        let completion = commands.clone();
        let worker = thread::Builder::new()
            .name("melo-audio-engine".into())
            .spawn(move || {
                let mut engine = Engine::new(factory, event_tx);
                let loader = LoadingWorker::new("melo-audio-load");
                let preloader = LoadingWorker::new("melo-audio-next");
                loop {
                    match command_rx.recv_timeout(Duration::from_millis(10)) {
                        Ok(Message {
                            request_id,
                            generation: expected,
                            command,
                            preload_token,
                        }) => match command {
                            Work::Command(PlayerCommand::Shutdown) => break,
                            Work::Command(
                                PlayerCommand::Load(_)
                                | PlayerCommand::LoadUrl(..)
                                | PlayerCommand::LoadPrivate { .. }
                                | PlayerCommand::Stop,
                            ) if expected != worker_generation.load(Ordering::Acquire) => {}
                            Work::Command(PlayerCommand::Load(path)) => {
                                engine.reset(request_id);
                                preloader.clear();
                                let decode_generation = worker_generation.clone();
                                spawn_loader(
                                    &loader,
                                    request_id,
                                    expected,
                                    worker_generation.clone(),
                                    completion.clone(),
                                    move || {
                                        load_local(
                                            &path,
                                            decode_generation,
                                            expected,
                                            512 * 1024 * 1024,
                                        )
                                    },
                                );
                            }
                            Work::Command(
                                command @ (PlayerCommand::LoadUrl(..)
                                | PlayerCommand::LoadPrivate { .. }),
                            ) => {
                                engine.reset(request_id);
                                preloader.clear();
                                let loading_generation = worker_generation.clone();
                                spawn_loader(
                                    &loader,
                                    request_id,
                                    expected,
                                    worker_generation.clone(),
                                    completion.clone(),
                                    move || {
                                        let mut audio = match command {
                                            PlayerCommand::LoadUrl(url, headers) => {
                                                super::stream::decode_with_headers(
                                                    &url,
                                                    headers,
                                                    loading_generation.clone(),
                                                    expected,
                                                )
                                                .map_err(|error| error.to_string())?
                                            }
                                            PlayerCommand::LoadPrivate { app_data, identity } => {
                                                let bytes = crate::sources::selfhost::download(
                                                    &app_data,
                                                    &identity,
                                                    loading_generation.clone(),
                                                    expected,
                                                )?;
                                                decoder::decode_cancellable(
                                                    std::io::Cursor::new(bytes),
                                                    loading_generation.clone(),
                                                    expected,
                                                )
                                                .map_err(|error| error.to_string())?
                                            }
                                            _ => unreachable!(),
                                        };
                                        audio.loudness = dsp::analyze(&audio, None, &|| {
                                            loading_generation.load(Ordering::Acquire) != expected
                                        })?;
                                        Ok(audio)
                                    },
                                );
                            }
                            Work::Command(PlayerCommand::QueueNext(next)) => {
                                if preload_token == worker_preload.load(Ordering::Acquire)
                                    && next.after_id == engine.request_id
                                    && engine.decoded.is_some()
                                {
                                    engine.cancel_next();
                                    let token = preload_token;
                                    let cancellation = worker_preload.clone();
                                    let tx = completion.clone();
                                    preloader.submit(move || {
                                        if cancellation.load(Ordering::Acquire) != token {
                                            return;
                                        }
                                        let result = guarded_load(|| {
                                            load_local(
                                                &next.path,
                                                cancellation.clone(),
                                                token,
                                                128 * 1024 * 1024,
                                            )
                                        });
                                        if cancellation.load(Ordering::Acquire) == token {
                                            let _ = tx.send(Message {
                                                request_id: next.request_id,
                                                generation: expected,
                                                command: Work::Preloaded {
                                                    next,
                                                    token,
                                                    result,
                                                },
                                                preload_token: token,
                                            });
                                        }
                                    });
                                }
                            }
                            Work::Command(PlayerCommand::ClearNext { after_id }) => {
                                if after_id == engine.request_id
                                    && preload_token == worker_preload.load(Ordering::Acquire)
                                {
                                    preloader.clear();
                                    engine.cancel_next();
                                }
                            }
                            Work::Preloaded {
                                next,
                                token,
                                result,
                            } => {
                                if expected == worker_generation.load(Ordering::Acquire)
                                    && token == worker_preload.load(Ordering::Acquire)
                                    && next.after_id == engine.request_id
                                {
                                    // A failed speculative decode leaves normal queue advance intact.
                                    if let Ok(audio) = result {
                                        let next_id = next.request_id;
                                        engine.next = Some(QueuedAudio {
                                            info: next,
                                            audio,
                                            stream: None,
                                            chunk: Vec::new(),
                                            submitted: 0,
                                            gain: GainRamp::new(1.0),
                                        });
                                        engine.emit(PlayerEvent::NextReady { next_id });
                                    }
                                }
                            }
                            Work::Loaded(result)
                                if expected == worker_generation.load(Ordering::Acquire)
                                    && request_id == engine.request_id =>
                            {
                                match result {
                                    Ok(audio)
                                        if audio.sample_rate > 0
                                            && audio.channels > 0
                                            && !audio.samples.is_empty() =>
                                    {
                                        let duration_ms = audio.samples.len() as u64 * 1000
                                            / (audio.sample_rate as u64 * audio.channels as u64);
                                        engine.decoded = Some(audio);
                                        engine.emit(PlayerEvent::Ready { duration_ms });
                                    }
                                    Ok(_) => engine.fail("empty or invalid decoded audio".into()),
                                    Err(error) => engine.fail(error),
                                }
                            }
                            Work::Loaded(_) => {}
                            Work::Command(PlayerCommand::SleepTimer(duration)) => {
                                // Compare on the worker too: concurrent senders may
                                // enqueue an older IPC request after a newer one.
                                if request_id >= engine.sleep_request_id {
                                    engine.sleep_request_id = request_id;
                                    engine.control(PlayerCommand::SleepTimer(duration));
                                }
                            }
                            Work::Command(command) => {
                                if matches!(command, PlayerCommand::Stop) {
                                    loader.clear();
                                }
                                if matches!(command, PlayerCommand::Stop | PlayerCommand::SeekMs(_))
                                {
                                    preloader.clear();
                                }
                                engine.control(command);
                            }
                        },
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    engine.tick_sleep_timer(Instant::now());
                    engine.pump();
                }
            })
            .expect("spawn audio engine");
        Self {
            commands,
            events,
            worker: Some(worker),
            generation,
            preload_generation,
            queue_sequence: AtomicU64::new(0),
        }
    }

    pub fn send(&self, request_id: u64, command: PlayerCommand) -> Result<(), String> {
        if matches!(
            command,
            PlayerCommand::QueueNext(_) | PlayerCommand::ClearNext { .. }
        ) {
            if request_id < self.queue_sequence.fetch_max(request_id, Ordering::AcqRel) {
                return Ok(());
            }
        } else if matches!(
            command,
            PlayerCommand::Load(_)
                | PlayerCommand::LoadUrl(..)
                | PlayerCommand::LoadPrivate { .. }
                | PlayerCommand::Stop
                | PlayerCommand::Shutdown
        ) {
            self.queue_sequence.fetch_max(request_id, Ordering::AcqRel);
        }
        if matches!(
            command,
            PlayerCommand::Load(_)
                | PlayerCommand::LoadUrl(..)
                | PlayerCommand::LoadPrivate { .. }
                | PlayerCommand::Stop
                | PlayerCommand::Shutdown
                | PlayerCommand::QueueNext(_)
                | PlayerCommand::ClearNext { .. }
                | PlayerCommand::SeekMs(_)
        ) {
            self.preload_generation.fetch_add(1, Ordering::AcqRel);
        }
        // Transport commands must not invalidate an in-flight track load.
        let generation = if matches!(
            command,
            PlayerCommand::Load(_)
                | PlayerCommand::LoadUrl(..)
                | PlayerCommand::LoadPrivate { .. }
                | PlayerCommand::Stop
                | PlayerCommand::Shutdown
        ) {
            self.generation.fetch_add(1, Ordering::AcqRel) + 1
        } else {
            self.generation.load(Ordering::Acquire)
        };
        self.commands
            .send(Message {
                request_id,
                generation,
                command: Work::Command(command),
                preload_token: self.preload_generation.load(Ordering::Acquire),
            })
            .map_err(|_| "audio engine stopped".into())
    }
    pub fn try_event(&self) -> Result<PlayerNotification, mpsc::TryRecvError> {
        self.events.try_recv()
    }
}
impl Drop for PlayerHandle {
    fn drop(&mut self) {
        let _ = self.send(0, PlayerCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn load_local(
    path: &std::path::Path,
    generation: Arc<AtomicU64>,
    expected: u64,
    max_pcm_bytes: usize,
) -> Result<DecodedAudio, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut audio =
        decoder::decode_cancellable_bounded(file, generation.clone(), expected, max_pcm_bytes)
            .map_err(|e| e.to_string())?;
    if generation.load(Ordering::Acquire) != expected {
        return Err("audio load was superseded".into());
    }
    let tagged = dsp::tag_gain(path);
    audio.loudness = dsp::analyze(&audio, tagged, &|| {
        generation.load(Ordering::Acquire) != expected
    })?;
    Ok(audio)
}

struct QueuedAudio {
    info: NextTrack,
    audio: DecodedAudio,
    stream: Option<PcmStream>,
    chunk: Vec<f32>,
    submitted: u64,
    gain: GainRamp,
}

fn spawn_loader(
    worker: &LoadingWorker,
    request_id: u64,
    expected: u64,
    generation: Arc<AtomicU64>,
    completion: Sender<Message>,
    load: impl FnOnce() -> Result<DecodedAudio, String> + Send + 'static,
) {
    worker.submit(move || {
        if expected != generation.load(Ordering::Acquire) {
            return;
        }
        let result = guarded_load(load);
        if expected == generation.load(Ordering::Acquire) {
            let _ = completion.send(Message {
                request_id,
                generation: expected,
                command: Work::Loaded(result),
                preload_token: 0,
            });
        }
    });
}

fn guarded_load(
    load: impl FnOnce() -> Result<DecodedAudio, String>,
) -> Result<DecodedAudio, String> {
    // A third-party decoder panic must not permanently kill a reusable lane.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(load))
        .unwrap_or_else(|_| Err("audio loading worker panicked".into()))
}

/// Injectable output contract: tests consume the same queued PCM explicitly,
/// without a physical device or a production "pretend playing" mode.
trait PlaybackOutput {
    fn sample_rate(&self) -> u32;
    fn channels(&self) -> u16;
    fn enqueue(&self, pcm: &[f32]) -> Result<(), OutputError>;
    fn clear(&self) -> Result<(), OutputError>;
    fn pause(&self) -> Result<(), OutputError>;
    fn resume(&self) -> Result<(), OutputError>;
    fn queued_samples(&self) -> Result<usize, OutputError>;
}
impl PlaybackOutput for AudioOutput {
    fn sample_rate(&self) -> u32 {
        self.sample_rate()
    }
    fn channels(&self) -> u16 {
        self.channels()
    }
    fn enqueue(&self, pcm: &[f32]) -> Result<(), OutputError> {
        self.enqueue(pcm)
    }
    fn clear(&self) -> Result<(), OutputError> {
        self.clear()
    }
    fn pause(&self) -> Result<(), OutputError> {
        self.pause()
    }
    fn resume(&self) -> Result<(), OutputError> {
        self.resume()
    }
    fn queued_samples(&self) -> Result<usize, OutputError> {
        self.queued_samples()
    }
}

struct Engine<O, F> {
    factory: F,
    output: Option<O>,
    events: Sender<PlayerNotification>,
    request_id: u64,
    decoded: Option<DecodedAudio>,
    playing: bool,
    start_frame: usize,
    submitted_frames: u64,
    last_position_report: Instant,
    position_floor: Cell<u64>,
    pcm: Option<PcmStream>,
    chunk: Vec<f32>,
    gain: GainRamp,
    normalization: Normalization,
    volume: Volume,
    master_gain: GainRamp,
    next: Option<QueuedAudio>,
    sleep_deadline: Option<Instant>,
    sleep_revision: u64,
    sleep_request_id: u64,
    sleep_expiry_revision: u64,
}
impl<O: PlaybackOutput, F: Fn() -> Result<O, OutputError>> Engine<O, F> {
    fn new(factory: F, events: Sender<PlayerNotification>) -> Self {
        Self {
            factory,
            output: None,
            events,
            request_id: 0,
            decoded: None,
            playing: false,
            start_frame: 0,
            submitted_frames: 0,
            last_position_report: Instant::now(),
            position_floor: Cell::new(0),
            pcm: None,
            chunk: Vec::new(),
            gain: GainRamp::new(1.0),
            normalization: Normalization::default(),
            volume: Volume::default(),
            master_gain: GainRamp::new(1.0),
            next: None,
            sleep_deadline: None,
            sleep_revision: 0,
            sleep_request_id: 0,
            sleep_expiry_revision: 0,
        }
    }
    fn emit(&self, event: PlayerEvent) {
        let _ = self.events.send(PlayerNotification {
            request_id: self.request_id,
            event,
        });
    }
    fn sleep_status(&self, now: Instant, expired: bool) {
        self.emit(PlayerEvent::SleepTimer {
            revision: self.sleep_revision,
            remaining_ms: self
                .sleep_deadline
                .map(|deadline| deadline.saturating_duration_since(now).as_millis() as u64),
            expired,
        });
    }
    fn tick_sleep_timer(&mut self, now: Instant) {
        if self.sleep_deadline.is_some_and(|deadline| now >= deadline) {
            self.sleep_deadline = None;
            self.sleep_revision += 1;
            self.sleep_expiry_revision = self.sleep_revision;
            // Publish the global intent fence before later Ready/Playing events.
            // Pause preserves the track, queue, consumed clock and history session.
            self.sleep_status(now, true);
            self.control(PlayerCommand::Pause);
        }
    }
    fn fail(&mut self, error: String) {
        self.playing = false;
        if let Some(output) = &self.output {
            let _ = output.pause();
            let _ = output.clear();
        }
        self.emit(PlayerEvent::Error(error));
    }
    fn flush(&mut self) -> Result<(), OutputError> {
        if let Some(output) = &self.output {
            output.pause()?;
            output.clear()?;
        }
        self.submitted_frames = 0;
        self.pcm = None;
        self.chunk.clear();
        Ok(())
    }
    fn reset(&mut self, request_id: u64) {
        self.playing = false;
        let result = self.flush();
        self.output = None;
        self.request_id = request_id;
        self.decoded = None;
        self.next = None;
        self.start_frame = 0;
        self.position_floor.set(0);
        if let Err(error) = result {
            self.fail(error.to_string());
        }
    }
    fn control(&mut self, command: PlayerCommand) {
        if let Err(error) = self.try_control(command) {
            self.fail(error.to_string());
        }
    }
    fn try_control(&mut self, command: PlayerCommand) -> Result<(), OutputError> {
        match command {
            PlayerCommand::SleepTimer(duration) => {
                self.sleep_deadline = duration.map(|duration| Instant::now() + duration);
                self.sleep_revision += 1;
                self.sleep_status(Instant::now(), false);
            }
            PlayerCommand::SleepTimerStatus => self.sleep_status(Instant::now(), false),
            PlayerCommand::PlayAtRevision(revision) => {
                // A queued Play from before expiry must never wake the output.
                self.tick_sleep_timer(Instant::now());
                if revision >= self.sleep_expiry_revision {
                    return self.try_control(PlayerCommand::Play);
                }
            }
            PlayerCommand::Normalize(mode) => {
                self.normalization = mode;
            }
            PlayerCommand::Volume(volume) => {
                self.volume = volume;
                // Before the first PCM (or after Stop/Seek), start at the saved
                // volume. Never leak an initial full-volume ramp on startup.
                if self.output.is_none() {
                    self.master_gain = GainRamp::new(volume.linear());
                }
            }
            PlayerCommand::Play if self.decoded.is_some() => {
                if self.output.is_none() {
                    self.output = Some((self.factory)()?);
                }
                self.output.as_ref().unwrap().resume()?;
                self.playing = true;
                self.emit(PlayerEvent::Playing(true));
            }
            PlayerCommand::Pause => {
                if let Some(output) = &self.output {
                    output.pause()?;
                }
                self.playing = false;
                self.report_position()?;
                self.emit(PlayerEvent::Playing(false));
            }
            PlayerCommand::SeekMs(position) => {
                self.next = None;
                if let Some(audio) = &self.decoded {
                    self.start_frame = (position as u128 * audio.sample_rate as u128 / 1000)
                        .min((audio.samples.len() / audio.channels as usize) as u128)
                        as usize;
                    self.position_floor
                        .set(self.start_frame as u64 * 1000 / audio.sample_rate as u64);
                    self.flush()?;
                    // Drop backend buffers too, so pre-seek audio cannot replay.
                    self.output = None;
                    if self.playing {
                        self.output = Some((self.factory)()?);
                        self.output.as_ref().unwrap().resume()?;
                    }
                    self.report_position()?;
                }
            }
            PlayerCommand::Stop => {
                self.next = None;
                self.playing = false;
                self.flush()?;
                self.output = None;
                self.start_frame = 0;
                self.position_floor.set(0);
                self.decoded = None;
                self.emit(PlayerEvent::PositionMs(0));
                self.emit(PlayerEvent::Playing(false));
            }
            _ => {}
        }
        Ok(())
    }
    fn report_position(&self) -> Result<(), OutputError> {
        if let Some(audio) = &self.decoded {
            let base = self.start_frame as u64 * 1000 / audio.sample_rate as u64;
            let played_ms = if let Some(output) = &self.output {
                let queued = output.queued_samples()? as u64 / output.channels() as u64;
                (self.submitted_frames + self.next.as_ref().map(|n| n.submitted).unwrap_or(0))
                    .saturating_sub(queued)
                    * 1000
                    / output.sample_rate() as u64
            } else {
                0
            };
            // Backend latency predictions may increase around Pause/device callbacks.
            // A consumed-frame clock can only move backward on explicit Seek/Load.
            let duration = audio.samples.len() as u64 * 1000
                / (audio.sample_rate as u64 * audio.channels as u64);
            let position = (base + played_ms)
                .max(self.position_floor.get())
                .min(duration);
            self.position_floor.set(position);
            self.emit(PlayerEvent::PositionMs(position));
        }
        Ok(())
    }
    fn cancel_next(&mut self) {
        if self.next.as_ref().is_some_and(|n| n.submitted > 0) {
            // Queue edits may arrive after PCM commitment: discard the backend
            // tail and restart at the consumed current position, never play a banned next track.
            let _ = self.report_position();
            let position = self.position_floor.get();
            self.control(PlayerCommand::SeekMs(position));
        }
        self.next = None;
    }
    fn pump(&mut self) {
        if !self.playing {
            return;
        }
        if let Err(error) = self.try_pump() {
            self.fail(error.to_string());
        }
    }
    fn try_pump(&mut self) -> Result<(), OutputError> {
        let (Some(audio), Some(output)) = (&self.decoded, &self.output) else {
            return Ok(());
        };
        if self.pcm.is_none() {
            self.pcm = Some(
                PcmStream::new(
                    audio,
                    self.start_frame,
                    output.sample_rate(),
                    output.channels(),
                )
                .map_err(OutputError::Dsp)?,
            );
            self.gain = GainRamp::new(audio.loudness.linear(self.normalization));
            self.master_gain = GainRamp::new(self.volume.linear());
        }
        let total = self.pcm.as_ref().unwrap().total();
        // Fill the bounded output queue, including the next track immediately
        // after the current final sample. No clear, pause, stream reopen or UI round-trip.
        for _ in 0..32 {
            let (pcm, chunk, submitted, gain, source) = if self.submitted_frames < total {
                (
                    self.pcm.as_mut().unwrap(),
                    &mut self.chunk,
                    &mut self.submitted_frames,
                    &mut self.gain,
                    audio,
                )
            } else if let Some(next) = &mut self.next {
                if next.stream.is_none() {
                    next.stream = Some(
                        PcmStream::new(&next.audio, 0, output.sample_rate(), output.channels())
                            .map_err(OutputError::Dsp)?,
                    );
                    next.gain = GainRamp::new(next.audio.loudness.linear(self.normalization));
                }
                if next.submitted == next.stream.as_ref().unwrap().total() {
                    break;
                }
                (
                    next.stream.as_mut().unwrap(),
                    &mut next.chunk,
                    &mut next.submitted,
                    &mut next.gain,
                    &next.audio,
                )
            } else {
                break;
            };
            if chunk.is_empty() {
                *chunk = pcm.next(source).map_err(OutputError::Dsp)?;
                gain.apply(
                    chunk,
                    source.loudness.linear(self.normalization),
                    output.sample_rate(),
                    output.channels(),
                );
                // One shared master ramp spans both sides of a gapless boundary.
                // Already queued PCM stays bounded by the existing output queue.
                self.master_gain.apply(
                    chunk,
                    self.volume.linear(),
                    output.sample_rate(),
                    output.channels(),
                );
            }
            if chunk.is_empty() {
                break;
            }
            match output.enqueue(chunk) {
                Ok(()) => {
                    *submitted += (chunk.len() / output.channels() as usize) as u64;
                    chunk.clear();
                }
                Err(OutputError::BufferFull) => break,
                Err(error) => return Err(error),
            }
        }
        let next_submitted = self.next.as_ref().map(|n| n.submitted).unwrap_or(0);
        let queued = output.queued_samples()? as u64 / output.channels() as u64;
        let consumed = (self.submitted_frames + next_submitted).saturating_sub(queued);
        if self.submitted_frames == total && consumed >= total {
            if next_submitted > 0 {
                let next = self.next.take().unwrap();
                let old_id = self.request_id;
                self.request_id = next.info.request_id;
                self.decoded = Some(next.audio);
                self.pcm = next.stream;
                self.chunk = next.chunk;
                self.gain = next.gain;
                self.start_frame = 0;
                self.submitted_frames = next.submitted;
                self.position_floor.set(0);
                self.emit(PlayerEvent::Transition {
                    from_request_id: old_id,
                    track_id: next.info.track_id,
                    origin: next.info.origin,
                    path: next.info.path,
                });
                let audio = self.decoded.as_ref().unwrap();
                self.emit(PlayerEvent::Ready {
                    duration_ms: audio.samples.len() as u64 * 1000
                        / (audio.sample_rate as u64 * audio.channels as u64),
                });
                self.emit(PlayerEvent::Playing(true));
                self.report_position()?;
            } else if queued == 0 {
                output.pause()?;
                self.playing = false;
                self.report_position()?;
                self.emit(PlayerEvent::Finished);
                return Ok(());
            }
        }
        if self.last_position_report.elapsed() >= Duration::from_millis(500) {
            self.report_position()?;
            self.last_position_report = Instant::now();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, sync::Mutex};
    #[derive(Default)]
    struct Sink {
        queue: VecDeque<f32>,
        paused: bool,
        invalidated: bool,
    }
    #[derive(Clone)]
    struct TestOutput(Arc<Mutex<Sink>>);
    impl PlaybackOutput for TestOutput {
        fn sample_rate(&self) -> u32 {
            48_000
        }
        fn channels(&self) -> u16 {
            2
        }
        fn enqueue(&self, pcm: &[f32]) -> Result<(), OutputError> {
            let mut sink = self.0.lock().unwrap();
            if sink.invalidated {
                return Err(OutputError::Invalidated);
            }
            if sink.queue.len() + pcm.len() > 4096 {
                return Err(OutputError::BufferFull);
            }
            sink.queue.extend(pcm);
            Ok(())
        }
        fn clear(&self) -> Result<(), OutputError> {
            self.0.lock().unwrap().queue.clear();
            Ok(())
        }
        fn pause(&self) -> Result<(), OutputError> {
            self.0.lock().unwrap().paused = true;
            Ok(())
        }
        fn resume(&self) -> Result<(), OutputError> {
            self.0.lock().unwrap().paused = false;
            Ok(())
        }
        fn queued_samples(&self) -> Result<usize, OutputError> {
            Ok(self.0.lock().unwrap().queue.len())
        }
    }
    impl TestOutput {
        fn consume(&self) -> usize {
            let mut sink = self.0.lock().unwrap();
            if sink.paused {
                return 0;
            }
            let count = sink.queue.len();
            sink.queue.clear();
            count
        }
    }
    fn audio() -> DecodedAudio {
        decoder::decode(std::io::Cursor::new(
            include_bytes!("../../tests/fixtures/tone.webm").as_slice(),
        ))
        .unwrap()
    }
    #[test]
    fn sleep_expiry_pauses_once_keeps_position_and_rejects_delayed_play() {
        let output = TestOutput(Arc::default());
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.reset(10);
        engine.decoded = Some(audio());
        engine.control(PlayerCommand::Play);
        engine.pump();
        output.consume();
        engine.report_position().unwrap();
        let position = engine.position_floor.get();
        assert!(position > 0);
        engine.next = Some(staged(audio()));
        engine.control(PlayerCommand::SleepTimer(Some(Duration::from_secs(60))));
        let deadline = engine.sleep_deadline.unwrap();
        let old_revision = engine.sleep_revision;
        engine.tick_sleep_timer(deadline - Duration::from_nanos(1));
        assert!(engine.playing);
        engine.tick_sleep_timer(deadline);
        assert!(!engine.playing);
        assert!(output.0.lock().unwrap().paused);
        assert!(engine.decoded.is_some());
        assert!(
            engine.next.is_some(),
            "pause retains the speculative queue slot"
        );
        assert_eq!(engine.position_floor.get(), position);
        engine.tick_sleep_timer(deadline + Duration::from_secs(60));
        let notifications: Vec<_> = receiver.try_iter().collect();
        assert!(notifications.iter().all(|n| n.request_id == 10));
        assert_eq!(
            notifications
                .iter()
                .filter(|n| matches!(n.event, PlayerEvent::SleepTimer { expired: true, .. }))
                .count(),
            1
        );
        assert!(!notifications
            .iter()
            .any(|n| n.event == PlayerEvent::Finished));
        engine.control(PlayerCommand::PlayAtRevision(old_revision));
        assert!(!engine.playing, "late Ready/Play must not wake the output");
        engine.control(PlayerCommand::PlayAtRevision(engine.sleep_revision));
        assert!(
            engine.playing,
            "a fresh explicit Play resumes the same position"
        );
    }

    #[test]
    fn timer_replacement_cancel_load_stop_and_paused_expiry() {
        let output = TestOutput(Arc::default());
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.control(PlayerCommand::SleepTimer(Some(Duration::from_secs(60))));
        let old_deadline = engine.sleep_deadline.unwrap();
        engine.control(PlayerCommand::SleepTimer(Some(Duration::from_secs(120))));
        engine.reset(99); // timer is independent of a source/load identity
        engine.control(PlayerCommand::Stop);
        engine.tick_sleep_timer(old_deadline);
        assert!(engine.sleep_deadline.is_some());
        engine.control(PlayerCommand::SleepTimer(None));
        engine.tick_sleep_timer(old_deadline + Duration::from_secs(600));
        assert!(!receiver
            .try_iter()
            .any(|n| matches!(n.event, PlayerEvent::SleepTimer { expired: true, .. })));
        engine.control(PlayerCommand::SleepTimer(Some(Duration::from_secs(60))));
        engine.tick_sleep_timer(engine.sleep_deadline.unwrap());
        assert!(!engine.playing);
        assert!(receiver.try_iter().any(|n| n.request_id == 99
            && matches!(n.event, PlayerEvent::SleepTimer { expired: true, .. })));
        // A new process does not restore a timer or open an output device.
        let (events, _) = mpsc::channel();
        let fresh = Engine::new(|| Ok(output.clone()), events);
        assert!(fresh.sleep_deadline.is_none());
        assert!(fresh.output.is_none());
    }

    #[test]
    fn timer_commands_do_not_cancel_loading_or_predecode_and_old_requests_lose() {
        let player = PlayerHandle::with_output(|| Ok(TestOutput(Arc::default())));
        player
            .send(10, PlayerCommand::SleepTimer(Some(Duration::from_secs(60))))
            .unwrap();
        player.send(9, PlayerCommand::SleepTimer(None)).unwrap();
        player.send(11, PlayerCommand::SleepTimerStatus).unwrap();
        assert_eq!(player.generation.load(Ordering::Acquire), 0);
        assert_eq!(player.preload_generation.load(Ordering::Acquire), 0);
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut statuses = vec![];
        while statuses.len() < 2 && Instant::now() < deadline {
            if let Ok(event) = player.events.recv_timeout(Duration::from_millis(100)) {
                if let PlayerEvent::SleepTimer {
                    revision,
                    remaining_ms,
                    expired,
                } = event.event
                {
                    statuses.push((revision, remaining_ms, expired));
                }
            }
        }
        assert_eq!(statuses.len(), 2);
        assert!(statuses
            .iter()
            .all(|s| s.0 == 1 && s.1.is_some_and(|ms| ms > 59000) && !s.2));
    }

    #[test]
    fn opus_play_pause_seek_switch_and_tail_drain_use_consumed_pcm_clock() {
        let output = TestOutput(Arc::default());
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.reset(10);
        engine.decoded = Some(audio());
        engine.control(PlayerCommand::Play);
        engine.pump();
        assert!(output.queued_samples().unwrap() > 0);
        engine.report_position().unwrap();
        assert!(receiver
            .try_iter()
            .any(|n| n.event == PlayerEvent::PositionMs(0)));
        engine.control(PlayerCommand::Pause);
        assert_eq!(output.consume(), 0);
        let queued = output.queued_samples().unwrap();
        engine.pump();
        assert_eq!(output.queued_samples().unwrap(), queued);
        // Seek is PCM frame indexing, so no Ogg/Opus container seek can panic.
        engine.control(PlayerCommand::SeekMs(200));
        assert_eq!(output.queued_samples().unwrap(), 0);
        assert!(receiver
            .try_iter()
            .any(|n| n.event == PlayerEvent::PositionMs(200)));
        engine.control(PlayerCommand::Play);
        for _ in 0..10 {
            engine.pump();
        }
        assert!(engine.playing, "must wait for output tail to drain");
        assert!(!receiver
            .try_iter()
            .any(|n| n.event == PlayerEvent::Finished));
        for _ in 0..10 {
            output.consume();
            engine.pump();
        }
        assert!(!engine.playing);
        let notifications: Vec<_> = receiver.try_iter().collect();
        assert!(notifications
            .iter()
            .any(|n| n.event == PlayerEvent::Finished));
        assert!(notifications.iter().all(|n| n.request_id == 10));
        engine.reset(11);
        engine.decoded = Some(audio());
        engine.control(PlayerCommand::SeekMs(u64::MAX));
        engine.control(PlayerCommand::Play);
        engine.pump();
        assert!(!engine.playing);
        engine.reset(12);
        assert_eq!(output.queued_samples().unwrap(), 0);
        assert!(engine.decoded.is_none());
    }
    #[test]
    fn latency_reestimate_cannot_rewind_pause_but_explicit_backward_seek_can() {
        let output = TestOutput(Arc::default());
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.reset(10);
        engine.decoded = Some(audio());
        engine.control(PlayerCommand::Play);
        engine.pump();
        // Under a busy test host the setup pump may already cross the periodic
        // report interval and emit an initial zero. The regression starts when
        // the output has consumed PCM; discard only the setup notifications.
        receiver.try_iter().for_each(drop);
        output.consume();
        engine.report_position().unwrap();
        let first = engine.position_floor.get();
        assert!(first > 0);
        // Model a backend revising its still-pending tail upward at Pause.
        output.0.lock().unwrap().queue.extend(vec![0.0; 4096]);
        engine.control(PlayerCommand::Pause);
        assert_eq!(engine.position_floor.get(), first);
        engine.control(PlayerCommand::SeekMs(0));
        assert_eq!(engine.position_floor.get(), 0);
        let positions: Vec<_> = receiver
            .try_iter()
            .filter_map(|n| match n.event {
                PlayerEvent::PositionMs(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(positions, [first, first, 0]);
        engine.reset(11);
        assert_eq!(engine.position_floor.get(), 0);
    }
    #[test]
    fn rational_resampling_drains_last_frame_without_looping() {
        let output = TestOutput(Arc::default());
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.reset(1);
        engine.decoded = Some(DecodedAudio {
            sample_rate: 96_000,
            channels: 1,
            samples: vec![0.5; 4097],
            loudness: dsp::Loudness::default(),
        });
        engine.control(PlayerCommand::Play);
        let mut consumed = 0;
        for _ in 0..20 {
            engine.pump();
            consumed += output.consume();
        }
        assert_eq!(consumed, 2049 * 2);
        assert_eq!(
            receiver
                .try_iter()
                .filter(|n| n.event == PlayerEvent::Finished)
                .count(),
            1
        );
    }
    #[test]
    fn no_device_error_does_not_kill_engine_and_can_retry() {
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::<TestOutput, _>::new(|| Err(OutputError::NoDevice), events);
        engine.reset(7);
        engine.decoded = Some(audio());
        engine.control(PlayerCommand::Play);
        assert!(matches!(
            receiver.recv().unwrap().event,
            PlayerEvent::Error(_)
        ));
        engine.control(PlayerCommand::SeekMs(100));
        assert_eq!(receiver.recv().unwrap().event, PlayerEvent::PositionMs(100));
    }
    #[test]
    fn loading_lane_recovers_after_decoder_panic() {
        let worker = LoadingWorker::new("melo-loading-panic-test");
        let generation = Arc::new(AtomicU64::new(1));
        let (completion, messages) = mpsc::channel();
        spawn_loader(
            &worker,
            10,
            1,
            generation.clone(),
            completion.clone(),
            || panic!("synthetic decoder panic"),
        );
        assert!(
            matches!(messages.recv_timeout(Duration::from_secs(3)).unwrap().command,
            Work::Loaded(Err(error)) if error == "audio loading worker panicked")
        );
        spawn_loader(&worker, 11, 1, generation, completion, || {
            Ok(dc(0.25, 10, 48_000))
        });
        let recovered = messages.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(recovered.request_id, 11);
        assert!(matches!(recovered.command, Work::Loaded(Ok(_))));
    }
    #[test]
    fn loading_burst_keeps_one_active_decode_and_only_the_latest_pending() {
        let worker = LoadingWorker::new("melo-loading-burst-test");
        let generation = Arc::new(AtomicU64::new(1));
        let (completion, messages) = mpsc::channel();
        let (started, starts) = mpsc::channel();
        let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        for id in 1..=65 {
            let gate = gate.clone();
            let started = started.clone();
            spawn_loader(
                &worker,
                id,
                1,
                generation.clone(),
                completion.clone(),
                move || {
                    started.send(id).unwrap();
                    let (lock, ready) = &*gate;
                    let released = lock.lock().unwrap();
                    let (released, _) = ready
                        .wait_timeout_while(released, Duration::from_secs(3), |open| !*open)
                        .unwrap();
                    assert!(*released, "test did not release loading gate");
                    Ok(dc(0.25, 10, 48_000))
                },
            );
            if id == 1 {
                assert_eq!(starts.recv_timeout(Duration::from_secs(3)).unwrap(), 1);
            }
        }
        let parallel = starts.recv_timeout(Duration::from_millis(100)).ok();
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        assert!(parallel.is_none(), "parallel decode started: {parallel:?}");
        assert_eq!(starts.recv_timeout(Duration::from_secs(3)).unwrap(), 65);
        let ids: Vec<_> = (0..2)
            .map(|_| {
                messages
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap()
                    .request_id
            })
            .collect();
        assert_eq!(ids, [1, 65]);
        assert!(messages.recv_timeout(Duration::from_millis(50)).is_err());
    }
    #[test]
    fn shutdown_releases_stalled_http_loads_and_engine_owners() {
        use std::io::{Read, Write};
        const ROUNDS: u64 = 16;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let (accepted, requests) = mpsc::channel();
        let (closed, closes) = mpsc::channel();
        let server = thread::spawn(move || {
            for round in 0..ROUNDS {
                let deadline = Instant::now() + Duration::from_secs(3);
                let mut socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(
                                Instant::now() < deadline,
                                "shutdown fixture accept timed out"
                            );
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(error) => panic!("shutdown fixture accept: {error}"),
                    }
                };
                // Windows inherits the listener's nonblocking flag.
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    socket.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                    assert!(request.len() < 8192);
                }
                assert!(String::from_utf8_lossy(&request).starts_with(&format!("GET /{round} ")));
                if round % 2 == 1 {
                    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\nRIFF").unwrap();
                }
                accepted.send(round).unwrap();
                match socket.read(&mut [0; 1]) {
                    Ok(0) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::ConnectionReset
                                | std::io::ErrorKind::ConnectionAborted
                        ) => {}
                    other => panic!("shutdown retained HTTP connection: {other:?}"),
                }
                closed.send(round).unwrap();
            }
        });
        for round in 0..ROUNDS {
            let output = TestOutput(Arc::default());
            let weak_output = Arc::downgrade(&output.0);
            let player = PlayerHandle::with_output(move || Ok(output.clone()));
            let weak_load = Arc::downgrade(&player.generation);
            let weak_next = Arc::downgrade(&player.preload_generation);
            player
                .send(
                    round + 1,
                    PlayerCommand::LoadUrl(format!("http://{address}/{round}"), Default::default()),
                )
                .unwrap();
            assert_eq!(
                requests.recv_timeout(Duration::from_secs(3)).unwrap(),
                round
            );
            let (finished, shutdown) = mpsc::channel();
            let dropper = thread::spawn(move || {
                drop(player);
                finished.send(()).unwrap();
            });
            // The request timeout is 30 seconds. Shutdown must not join that I/O.
            shutdown
                .recv_timeout(Duration::from_secs(3))
                .expect("shutdown waited on HTTP I/O");
            dropper.join().unwrap();
            assert_eq!(closes.recv_timeout(Duration::from_secs(3)).unwrap(), round);
            let deadline = Instant::now() + Duration::from_secs(3);
            while weak_load.upgrade().is_some()
                || weak_next.upgrade().is_some()
                || weak_output.upgrade().is_some()
            {
                assert!(
                    Instant::now() < deadline,
                    "shutdown retained engine/load owners"
                );
                thread::sleep(Duration::from_millis(2));
            }
        }
        server.join().unwrap();
        println!("Engine shutdown: {ROUNDS} stalled HTTP loads, 8 headers / 8 partial bodies, all socket EOFs and engine/load owners released");
    }
    #[test]
    fn remote_load_stop_and_same_id_fallback_reject_late_completions() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (accepted, requests) = mpsc::channel();
        let (closed, closes) = mpsc::channel();
        const ROUNDS: u64 = 32;
        let server = thread::spawn(move || {
            // Sequential fixture: the next load cannot reach the server until
            // the previous real TCP connection has closed.
            for round in 0..=ROUNDS {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    // Read one bounded header byte at a time, without consuming
                    // any later client bytes used to observe connection EOF.
                    let mut byte = [0];
                    socket.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                    assert!(request.len() < 8192);
                }
                assert!(String::from_utf8_lossy(&request).starts_with(&format!("GET /{round} ")));
                if round == ROUNDS {
                    socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    return;
                }
                if round % 4 >= 2 {
                    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\nRIFF").unwrap();
                }
                accepted.send(round).unwrap();
                match socket.read(&mut [0; 1]) {
                    Ok(0) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::ConnectionReset
                                | std::io::ErrorKind::ConnectionAborted
                        ) => {}
                    other => panic!("cancelled load retained TCP connection: {other:?}"),
                }
                closed.send(round).unwrap();
            }
        });
        let output = TestOutput(Arc::default());
        let sink = output.clone();
        let player = PlayerHandle::with_output(move || Ok(output.clone()));
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.webm");
        for round in 0..ROUNDS {
            let id = 1000 + round;
            player
                .send(
                    id,
                    PlayerCommand::LoadUrl(format!("http://{address}/{round}"), Default::default()),
                )
                .unwrap();
            assert_eq!(
                requests.recv_timeout(Duration::from_secs(3)).unwrap(),
                round
            );
            player.send(id + 100, PlayerCommand::Pause).unwrap();
            if round % 2 == 0 {
                player.send(id + 101, PlayerCommand::Stop).unwrap();
            } else {
                // Source fallback retains the initiating load ID. A paused
                // fallback must become Ready without opening the output.
                player.send(id, PlayerCommand::Load(path.clone())).unwrap();
            }
            assert_eq!(closes.recv_timeout(Duration::from_secs(3)).unwrap(), round);
            let end = Instant::now() + Duration::from_secs(3);
            let mut stopped_position = false;
            let mut observed = Vec::new();
            loop {
                let n = player
                    .events
                    .recv_timeout(end.saturating_duration_since(Instant::now()))
                    .unwrap_or_else(|error| {
                        panic!("round {round}: {error:?}, events {observed:?}")
                    });
                observed.push(n.clone());
                assert_eq!(n.request_id, id);
                assert!(
                    !matches!(n.event, PlayerEvent::Error(_) | PlayerEvent::Playing(true)),
                    "{n:?}"
                );
                stopped_position |= n.event == PlayerEvent::PositionMs(0);
                if round % 2 == 0 && stopped_position && n.event == PlayerEvent::Playing(false)
                    || round % 2 == 1 && matches!(n.event, PlayerEvent::Ready { duration_ms: 250 })
                {
                    break;
                }
            }
            assert!(sink.0.lock().unwrap().queue.is_empty());
        }
        let id = 9000;
        player
            .send(
                id,
                PlayerCommand::LoadUrl(format!("http://{address}/{ROUNDS}"), Default::default()),
            )
            .unwrap();
        let error = player.events.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(error.request_id, id);
        assert!(matches!(error.event, PlayerEvent::Error(_)), "{error:?}");
        let old_generation = player.generation.load(Ordering::Acquire);
        player.send(id, PlayerCommand::Load(path)).unwrap();
        let ready = player.events.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(ready.request_id, id);
        assert_eq!(ready.event, PlayerEvent::Ready { duration_ms: 250 });
        // Delayed completion and even a delayed Stop from the failed source
        // share the same request ID: only the generation distinguishes them.
        for command in [
            Work::Loaded(Err("late failed source".into())),
            Work::Command(PlayerCommand::Stop),
            Work::Command(PlayerCommand::Load(PathBuf::from("missing-stale-fixture"))),
        ] {
            player
                .commands
                .send(Message {
                    request_id: id,
                    generation: old_generation,
                    command,
                    preload_token: 0,
                })
                .unwrap();
        }
        player.send(id + 1, PlayerCommand::Play).unwrap();
        let playing = player.events.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(playing.request_id, id);
        assert_eq!(playing.event, PlayerEvent::Playing(true));
        player.send(id + 2, PlayerCommand::Pause).unwrap();
        loop {
            let n = player.events.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!(n.request_id, id);
            assert!(!matches!(n.event, PlayerEvent::Error(_)), "{n:?}");
            if n.event == PlayerEvent::Playing(false) {
                break;
            }
        }
        server.join().unwrap();
        println!("Engine cancellation: {ROUNDS} stalled HTTP loads, 16 Stops / 16 paused same-ID fallbacks across headers/body, 32 socket EOFs, 404 recovery, stale completion/Stop/Load rejected");
    }
    #[test]
    fn superseded_load_completion_is_discarded_and_transport_does_not_cancel() {
        let output = TestOutput(Arc::default());
        let player = PlayerHandle::with_output(move || Ok(output.clone()));
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.webm");
        player.send(1, PlayerCommand::Load(path.clone())).unwrap();
        player.send(2, PlayerCommand::Pause).unwrap();
        assert_eq!(player.generation.load(Ordering::Acquire), 1);
        player.send(3, PlayerCommand::Load(path)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut ready = false;
        while Instant::now() < deadline {
            if let Ok(n) = player.events.recv_timeout(Duration::from_millis(100)) {
                if matches!(n.event, PlayerEvent::Ready { .. }) {
                    assert_eq!(n.request_id, 3);
                    ready = true;
                    break;
                }
            }
        }
        assert!(ready);
    }
    #[test]
    fn http_webm_load_preserves_referer_and_is_not_cancelled_by_pause() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            listener.set_nonblocking(true).unwrap();
            let body = include_bytes!("../../tests/fixtures/tone.webm");
            let mut requests = 0;
            let mut last_request = Instant::now();
            while requests == 0 || last_request.elapsed() < Duration::from_millis(300) {
                let (mut socket, _) = match listener.accept() {
                    Ok(connection) => connection,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(error) => panic!("accept stream fixture request: {error}"),
                };
                socket.set_nonblocking(false).unwrap();
                requests += 1;
                last_request = Instant::now();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    socket.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let request = String::from_utf8(request).unwrap().to_ascii_lowercase();
                assert!(request.contains("referer: https://www.bilibili.com/"));
                assert!(!request.contains("authorization:"));
                let range = request.lines().find_map(|line| {
                    let value = line.strip_prefix("range: bytes=")?;
                    let (start, end) = value.split_once('-')?;
                    Some((start.parse::<usize>().ok()?, end.parse::<usize>().ok()))
                });
                let (start, end) = range
                    .map(|(start, end)| (start, end.unwrap_or(body.len() - 1).min(body.len() - 1)))
                    .unwrap_or((0, body.len() - 1));
                assert!(start <= end && end < body.len());
                if range.is_some() {
                    write!(
                        socket,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\n",
                        body.len()
                    )
                    .unwrap();
                } else {
                    socket.write_all(b"HTTP/1.1 200 OK\r\n").unwrap();
                }
                write!(socket, "Content-Length: {}\r\nContent-Type: audio/webm\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", end - start + 1).unwrap();
                socket.write_all(&body[start..=end]).unwrap();
            }
        });
        let output = TestOutput(Arc::default());
        let player = PlayerHandle::with_output(move || Ok(output.clone()));
        let headers = [
            ("Referer".into(), "https://www.bilibili.com/".into()),
            ("Authorization".into(), "must-not-be-forwarded".into()),
        ]
        .into_iter()
        .collect();
        player
            .send(
                100,
                PlayerCommand::LoadUrl(format!("http://{address}/audio.webm"), headers),
            )
            .unwrap();
        player.send(101, PlayerCommand::Pause).unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut ready = false;
        while Instant::now() < deadline {
            if let Ok(notification) = player.events.recv_timeout(Duration::from_millis(100)) {
                assert!(
                    !matches!(notification.event, PlayerEvent::Error(_)),
                    "{notification:?}"
                );
                if matches!(notification.event, PlayerEvent::Ready { .. }) {
                    assert_eq!(notification.request_id, 100);
                    ready = true;
                    break;
                }
            }
        }
        assert!(ready);
        server.join().unwrap();
    }
    fn dc(value: f32, frames: usize, rate: u32) -> DecodedAudio {
        DecodedAudio {
            sample_rate: rate,
            channels: 1,
            samples: vec![value; frames],
            loudness: dsp::Loudness::default(),
        }
    }
    fn staged(audio: DecodedAudio) -> QueuedAudio {
        QueuedAudio {
            info: NextTrack {
                request_id: 11,
                after_id: 10,
                path: "/synthetic/next.wav".into(),
                track_id: Some("two".into()),
                origin: "playlist".into(),
            },
            audio,
            stream: None,
            chunk: vec![],
            submitted: 0,
            gain: GainRamp::new(1.0),
        }
    }
    #[test]
    fn gapless_concatenates_exact_pcm_without_pause_clear_or_early_identity_change() {
        let output = TestOutput(Arc::default());
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.reset(10);
        engine.decoded = Some(dc(0.2, 800, 48000));
        engine.next = Some(staged(dc(-0.3, 1400, 48000)));
        engine.control(PlayerCommand::Play);
        engine.pump();
        assert_eq!(engine.request_id, 10, "prequeued PCM is not yet audible");
        let mut captured = Vec::new();
        for _ in 0..20 {
            {
                let mut sink = output.0.lock().unwrap();
                assert!(!sink.paused);
                captured.extend(sink.queue.drain(..));
            }
            engine.pump();
            if !engine.playing {
                break;
            }
        }
        assert_eq!(captured, [vec![0.2; 1600], vec![-0.3; 2800]].concat());
        let events: Vec<_> = receiver.try_iter().collect();
        assert_eq!(
            events
                .iter()
                .filter(|n| matches!(n.event, PlayerEvent::Transition { .. }))
                .count(),
            1
        );
        assert!(!events
            .iter()
            .any(|n| n.request_id == 10 && n.event == PlayerEvent::Finished));
        assert_eq!(
            events
                .iter()
                .filter(|n| n.event == PlayerEvent::Finished)
                .map(|n| n.request_id)
                .collect::<Vec<_>>(),
            [11]
        );
        assert!(!events
            .iter()
            .any(|n| n.event == PlayerEvent::Playing(false)));
    }
    #[test]
    fn saved_volume_applies_from_first_sample_across_gapless_seek_and_new_load() {
        for muted in [false, true] {
            let output = TestOutput(Arc::default());
            let (events, receiver) = mpsc::channel();
            let mut engine = Engine::new(|| Ok(output.clone()), events);
            engine.control(PlayerCommand::Volume(Volume::new(50, muted).unwrap()));
            engine.reset(10);
            engine.decoded = Some(dc(0.4, 800, 48000));
            engine.next = Some(staged(dc(-0.6, 1400, 48000)));
            engine.control(PlayerCommand::Play);
            let mut captured = vec![];
            for _ in 0..20 {
                engine.pump();
                captured.extend(output.0.lock().unwrap().queue.drain(..));
                if !engine.playing {
                    break;
                }
            }
            let expected = if muted {
                vec![0.0; 4400]
            } else {
                [vec![0.1; 1600], vec![-0.15; 2800]].concat()
            };
            assert_eq!(captured, expected);
            assert!(receiver.try_iter().any(|n| n.request_id == 11
                && matches!(
                    n.event,
                    PlayerEvent::Transition {
                        from_request_id: 10,
                        ..
                    }
                )));
            // Explicit loads and seeks must keep the app preference, including mute.
            engine.reset(12);
            engine.decoded = Some(dc(0.4, 48000, 48000));
            engine.control(PlayerCommand::SeekMs(100));
            engine.control(PlayerCommand::Play);
            engine.pump();
            assert!(output
                .0
                .lock()
                .unwrap()
                .queue
                .iter()
                .all(|s| *s == if muted { 0.0 } else { 0.1 }));
            assert_eq!(engine.request_id, 12);
        }
    }
    #[test]
    fn live_volume_change_ramps_to_silence_without_changing_transport_or_load_id() {
        let output = TestOutput(Arc::default());
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.reset(10);
        engine.decoded = Some(dc(0.4, 48000, 48000));
        engine.control(PlayerCommand::Play);
        engine.pump();
        engine.control(PlayerCommand::Volume(Volume::new(50, true).unwrap()));
        let mut captured: Vec<f32> = vec![];
        for _ in 0..6 {
            captured.extend(output.0.lock().unwrap().queue.drain(..));
            engine.pump();
        }
        assert!(captured[..4096].iter().all(|s| *s == 0.4)); // Existing bounded tail.
        assert!(captured.last().is_some_and(|s| *s == 0.0));
        assert!(captured.windows(2).all(|s| (s[1] - s[0]).abs() < 0.001));
        assert!(captured.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
        assert!(engine.playing);
        assert!(receiver.try_iter().all(|n| n.request_id == 10
            && !matches!(n.event, PlayerEvent::Playing(false) | PlayerEvent::Error(_))));
    }
    #[test]
    fn volume_does_not_invalidate_loading_or_the_speculative_slot() {
        let player = PlayerHandle::with_output(|| Err::<TestOutput, _>(OutputError::NoDevice));
        player
            .send(10, PlayerCommand::Load("synthetic.wav".into()))
            .unwrap();
        let generation = player.generation.load(Ordering::Acquire);
        let preload = player.preload_generation.load(Ordering::Acquire);
        player
            .send(11, PlayerCommand::Volume(Volume::new(25, true).unwrap()))
            .unwrap();
        assert_eq!(player.generation.load(Ordering::Acquire), generation);
        assert_eq!(player.preload_generation.load(Ordering::Acquire), preload);
    }
    #[test]
    fn user_volume_remains_independent_of_loudness_normalization() {
        for (mode, expected) in [(Normalization::Off, 0.1), (Normalization::Track, 0.2)] {
            let output = TestOutput(Arc::default());
            let (events, _) = mpsc::channel();
            let mut engine = Engine::new(|| Ok(output.clone()), events);
            engine.reset(10);
            let mut audio = dc(0.4, 4800, 48000);
            audio.loudness = dsp::Loudness {
                gain_db: 20.0 * 2.0_f64.log10(),
                peak: 0.4,
            };
            engine.decoded = Some(audio);
            engine.control(PlayerCommand::Normalize(mode));
            engine.control(PlayerCommand::Volume(Volume::new(50, false).unwrap()));
            engine.control(PlayerCommand::Play);
            engine.pump();
            assert!(output
                .0
                .lock()
                .unwrap()
                .queue
                .iter()
                .all(|s| (*s - expected).abs() < 1e-6));
        }
    }
    #[test]
    fn pause_and_queue_cancellation_cannot_replay_speculatively_queued_samples() {
        let output = TestOutput(Arc::default());
        let (events, _) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.reset(10);
        engine.decoded = Some(dc(0.2, 800, 48000));
        engine.next = Some(staged(dc(-0.3, 5000, 48000)));
        engine.control(PlayerCommand::Play);
        engine.pump();
        assert!(engine.next.as_ref().unwrap().submitted > 0);
        engine.control(PlayerCommand::Pause);
        assert_eq!(output.consume(), 0);
        engine.cancel_next();
        assert!(engine.next.is_none());
        assert_eq!(output.queued_samples().unwrap(), 0);
        assert!(!engine.playing);
        engine.control(PlayerCommand::Play);
        engine.pump();
        assert!(output.0.lock().unwrap().queue.iter().all(|s| *s >= 0.0));
    }
    #[test]
    fn stale_queue_ipc_cannot_cancel_a_newer_candidate() {
        let output = TestOutput(Arc::default());
        let player = PlayerHandle::with_output(move || Ok(output.clone()));
        player
            .send(100, PlayerCommand::ClearNext { after_id: 10 })
            .unwrap();
        let token = player.preload_generation.load(Ordering::Acquire);
        player
            .send(
                90,
                PlayerCommand::QueueNext(staged(dc(0.2, 10, 48000)).info),
            )
            .unwrap();
        assert_eq!(player.preload_generation.load(Ordering::Acquire), token);
    }
    #[test]
    fn failed_output_stops_once_with_the_active_load_id() {
        let output = TestOutput(Arc::default());
        let (events, receiver) = mpsc::channel();
        let mut engine = Engine::new(|| Ok(output.clone()), events);
        engine.reset(10);
        engine.decoded = Some(dc(0.2, 48000, 48000));
        engine.control(PlayerCommand::Play);
        engine.pump();
        output.0.lock().unwrap().invalidated = true;
        engine.pump();
        engine.pump();
        assert!(!engine.playing);
        let errors: Vec<_> = receiver
            .try_iter()
            .filter(|n| matches!(n.event, PlayerEvent::Error(_)))
            .collect();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].request_id, 10);
        assert_eq!(output.queued_samples().unwrap(), 0);
    }
}
