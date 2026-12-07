use super::{
    decoder::{self, DecodedAudio},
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

const CHUNK_FRAMES: usize = 1024;

#[derive(Debug)]
pub enum PlayerCommand {
    Load(PathBuf),
    LoadUrl(String, std::collections::BTreeMap<String, String>),
    Play,
    Pause,
    SeekMs(u64),
    Stop,
    Shutdown,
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
    Error(String),
}

/// Every event belongs to a load request, including events emitted after later
/// transport commands. The UI can discard events for superseded tracks.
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
}
enum Work {
    Command(PlayerCommand),
    Loaded(Result<DecodedAudio, String>),
}

pub struct PlayerHandle {
    commands: Sender<Message>,
    events: Receiver<PlayerNotification>,
    worker: Option<JoinHandle<()>>,
    generation: Arc<AtomicU64>,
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
        let completion = commands.clone();
        let worker = thread::Builder::new()
            .name("melo-audio-engine".into())
            .spawn(move || {
                let mut engine = Engine::new(factory, event_tx);
                loop {
                    match command_rx.recv_timeout(Duration::from_millis(10)) {
                        Ok(Message {
                            request_id,
                            generation: expected,
                            command,
                        }) => match command {
                            Work::Command(PlayerCommand::Shutdown) => break,
                            Work::Command(PlayerCommand::Load(path)) => {
                                engine.reset(request_id);
                                let decode_generation = worker_generation.clone();
                                spawn_loader(
                                    request_id,
                                    expected,
                                    worker_generation.clone(),
                                    completion.clone(),
                                    move || {
                                        let file = std::fs::File::open(path)
                                            .map_err(|error| error.to_string())?;
                                        decoder::decode_cancellable(
                                            file,
                                            decode_generation,
                                            expected,
                                        )
                                        .map_err(|error| error.to_string())
                                    },
                                );
                            }
                            Work::Command(PlayerCommand::LoadUrl(url, headers)) => {
                                engine.reset(request_id);
                                let loading_generation = worker_generation.clone();
                                spawn_loader(
                                    request_id,
                                    expected,
                                    worker_generation.clone(),
                                    completion.clone(),
                                    move || {
                                        let bytes = super::stream::download_with_headers(
                                            &url,
                                            headers,
                                            loading_generation.clone(),
                                            expected,
                                        )
                                        .map_err(|error| error.to_string())?;
                                        decoder::decode_cancellable(
                                            std::io::Cursor::new(bytes),
                                            loading_generation,
                                            expected,
                                        )
                                        .map_err(|error| error.to_string())
                                    },
                                );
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
                            Work::Command(command) => engine.control(command),
                        },
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    engine.pump();
                }
            })
            .expect("spawn audio engine");
        Self {
            commands,
            events,
            worker: Some(worker),
            generation,
        }
    }

    pub fn send(&self, request_id: u64, command: PlayerCommand) -> Result<(), String> {
        // Transport commands must not invalidate an in-flight track load.
        let generation = if matches!(
            command,
            PlayerCommand::Load(_)
                | PlayerCommand::LoadUrl(..)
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

fn spawn_loader(
    request_id: u64,
    expected: u64,
    generation: Arc<AtomicU64>,
    completion: Sender<Message>,
    load: impl FnOnce() -> Result<DecodedAudio, String> + Send + 'static,
) {
    thread::spawn(move || {
        if expected != generation.load(Ordering::Acquire) {
            return;
        }
        let result = load();
        if expected == generation.load(Ordering::Acquire) {
            let _ = completion.send(Message {
                request_id,
                generation: expected,
                command: Work::Loaded(result),
            });
        }
    });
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
        }
    }
    fn emit(&self, event: PlayerEvent) {
        let _ = self.events.send(PlayerNotification {
            request_id: self.request_id,
            event,
        });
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
        Ok(())
    }
    fn reset(&mut self, request_id: u64) {
        self.playing = false;
        let result = self.flush();
        self.output = None;
        self.request_id = request_id;
        self.decoded = None;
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
                self.submitted_frames.saturating_sub(queued) * 1000 / output.sample_rate() as u64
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
        let source_frames = audio.samples.len() / audio.channels as usize;
        let remaining = source_frames.saturating_sub(self.start_frame) as u128;
        // Absolute rational frame positions avoid rounding drift and guarantee
        // the final source frame is consumed even when downsampling.
        let total =
            (remaining * output.sample_rate() as u128).div_ceil(audio.sample_rate as u128) as u64;
        if self.submitted_frames < total {
            let count = (total - self.submitted_frames).min(CHUNK_FRAMES as u64) as usize;
            let mut chunk = Vec::with_capacity(count * output.channels() as usize);
            for frame in 0..count {
                let source = self.start_frame
                    + ((self.submitted_frames + frame as u64) as u128 * audio.sample_rate as u128
                        / output.sample_rate() as u128) as usize;
                for channel in 0..output.channels() as usize {
                    // Stereo -> mono averages both channels; mono duplicates.
                    let value = if output.channels() == 1 && audio.channels == 2 {
                        (audio.samples[source * 2] + audio.samples[source * 2 + 1]) * 0.5
                    } else {
                        audio.samples[source * audio.channels as usize
                            + channel.min(audio.channels as usize - 1)]
                    };
                    chunk.push(value);
                }
            }
            match output.enqueue(&chunk) {
                Ok(()) => self.submitted_frames += count as u64,
                Err(OutputError::BufferFull) => {}
                Err(error) => return Err(error),
            }
        } else if output.queued_samples()? == 0 {
            output.pause()?;
            self.playing = false;
            self.report_position()?;
            self.emit(PlayerEvent::Finished);
            return Ok(());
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
            let (mut socket, _) = listener.accept().unwrap();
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
            let body = include_bytes!("../../tests/fixtures/tone.webm");
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: audio/webm\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            socket.write_all(body).unwrap();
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
}
