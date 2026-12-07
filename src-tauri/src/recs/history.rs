//! Independent low-frequency history worker. Neither SQLite nor clocks run on the audio thread.
use crate::{
    audio::engine::PlayerEvent,
    db::recs::{self, Feedback},
};
use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Context {
    pub track_id: String,
    pub origin: String,
}
pub enum Message {
    Begin(u64, Context),
    Event(u64, PlayerEvent),
    Seek,
    End(&'static str),
    Ban(String),
    Shutdown(mpsc::Sender<()>),
    Flush(mpsc::Sender<()>),
}
pub struct HistoryHandle {
    sender: mpsc::Sender<(Message, u64)>,
    epoch: Instant,
}
impl HistoryHandle {
    pub fn spawn(path: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel();
        let epoch = Instant::now();
        thread::Builder::new()
            .name("melo-playback-history".into())
            .spawn(move || {
                let mut recorder = Recorder::default();
                while let Ok((message, at)) = receiver.recv() {
                    let exiting = matches!(message, Message::Shutdown(_));
                    let ack = if let Message::Shutdown(ref ack) | Message::Flush(ref ack) = message
                    {
                        Some(ack.clone())
                    } else {
                        None
                    };
                    let now = crate::auth::spotify::unix_time() as i64;
                    for feedback in recorder.handle(message, at, now) {
                        if recs::record(&path, &feedback, now).is_err() {
                            // Never leak metadata or credentials through a raw database error.
                            eprintln!("Melo: playback history could not be saved");
                        }
                    }
                    if let Some(progress) = recorder.progress(at) {
                        if recs::checkpoint(&path, &progress).is_err() {
                            eprintln!("Melo: playback checkpoint could not be saved");
                        }
                    }
                    if let Some(ack) = ack {
                        let _ = ack.send(());
                    }
                    if exiting {
                        break;
                    }
                }
            })
            .expect("spawn playback history");
        Self { sender, epoch }
    }
    pub fn send(&self, message: Message) {
        let _ = self
            .sender
            .send((message, self.epoch.elapsed().as_millis() as u64));
    }
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        self.send(Message::Flush(tx));
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }
    pub fn shutdown(&self) {
        let (tx, rx) = mpsc::channel();
        self.send(Message::Shutdown(tx));
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }
}
#[derive(Default)]
struct Recorder {
    active: Option<Active>,
    previous: Option<String>,
}
struct Active {
    load_id: u64,
    feedback: Feedback,
    playing_since: Option<u64>,
    seeked: bool,
    ready: bool,
}
impl Recorder {
    fn progress(&self, at: u64) -> Option<Feedback> {
        let active = self.active.as_ref().filter(|a| a.ready)?;
        let mut feedback = active.feedback.clone();
        if let Some(start) = active.playing_since {
            feedback.played_ms += at.saturating_sub(start);
        }
        if feedback.played_ms == 0 {
            return None;
        }
        feedback.end_reason = "playing".into();
        Some(feedback)
    }
    fn end(&mut self, reason: &str, at: u64) -> Option<Feedback> {
        let mut active = self.active.take()?;
        if let Some(start) = active.playing_since.take() {
            active.feedback.played_ms += at.saturating_sub(start);
        }
        if !active.ready || (active.feedback.played_ms == 0 && reason != "manual_ban") {
            return None;
        }
        active.feedback.end_reason =
            if active.seeked && ["manual_skip", "completed"].contains(&reason) {
                "seek_skip"
            } else {
                reason
            }
            .into();
        // A seek-to-end is not a completion or a repeat reward.
        active.feedback.is_looped = reason == "completed"
            && !active.seeked
            && self.previous.as_ref() == Some(&active.feedback.track_id);
        self.previous = if reason == "completed"
            && !active.seeked
            && active.feedback.played_ms * 5 >= active.feedback.duration_ms * 4
        {
            Some(active.feedback.track_id.clone())
        } else {
            None
        };
        Some(active.feedback)
    }
    fn handle(&mut self, message: Message, at: u64, unix: i64) -> Vec<Feedback> {
        let mut out = Vec::new();
        match message {
            Message::Begin(id, context) => {
                out.extend(self.end("manual_skip", at));
                if context.track_id.len() > 128
                    || !["manual", "playlist", "rec_safe", "rec_explore", "llm_dj"]
                        .contains(&context.origin.as_str())
                {
                    return out;
                }
                self.active = Some(Active {
                    load_id: id,
                    feedback: Feedback {
                        session_id: uuid::Uuid::now_v7().to_string(),
                        track_id: context.track_id,
                        started_at: unix,
                        played_ms: 0,
                        duration_ms: 0,
                        end_reason: String::new(),
                        origin: context.origin,
                        is_looped: false,
                    },
                    playing_since: None,
                    seeked: false,
                    ready: false,
                });
            }
            Message::Event(id, event) => {
                let Some(active) = self.active.as_mut().filter(|s| s.load_id == id) else {
                    return out;
                };
                match event {
                    PlayerEvent::Ready { duration_ms } => {
                        active.ready = true;
                        active.feedback.duration_ms = duration_ms;
                    }
                    PlayerEvent::Playing(playing) => {
                        if let Some(start) = active.playing_since.take() {
                            active.feedback.played_ms += at.saturating_sub(start);
                        }
                        if playing && active.ready {
                            active.playing_since = Some(at);
                        }
                    }
                    PlayerEvent::Finished => out.extend(self.end("completed", at)),
                    PlayerEvent::Error(_) => out.extend(self.end("error", at)),
                    _ => {}
                }
            }
            Message::Seek => {
                if let Some(active) = &mut self.active {
                    active.seeked = true;
                }
            }
            Message::End(reason) => out.extend(self.end(reason, at)),
            Message::Ban(id) => {
                if self
                    .active
                    .as_ref()
                    .is_some_and(|active| active.feedback.track_id == id)
                {
                    out.extend(self.end("manual_ban", at));
                }
            }
            Message::Shutdown(_) => out.extend(self.end("stopped", at)),
            Message::Flush(_) => {}
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn begin(r: &mut Recorder, id: u64, at: u64) {
        r.handle(
            Message::Begin(
                id,
                Context {
                    track_id: "one".into(),
                    origin: "rec_safe".into(),
                },
            ),
            at,
            123,
        );
        r.handle(
            Message::Event(
                id,
                PlayerEvent::Ready {
                    duration_ms: 180000,
                },
            ),
            at,
            123,
        );
    }
    #[test]
    fn update_flush_checkpoints_without_ending_history_if_installer_launch_fails() {
        use crate::{
            db::library,
            sources::import::{ImportBatch, ImportTrack},
        };
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("library.sqlite");
        library::persist(
            &path,
            ImportBatch {
                name: "Update fixture".into(),
                platform: "csv".into(),
                origin_id: None,
                tracks: vec![ImportTrack {
                    loved: false,
                    title: "Original update song".into(),
                    artist: "Melo Test".into(),
                    album: None,
                    duration_ms: 180000,
                    isrc: None,
                    source: None,
                }],
            },
        )
        .unwrap();
        let id = library::read(&path, None).unwrap().tracks[0].id.clone();
        let history = HistoryHandle::spawn(path.clone());
        history
            .sender
            .send((
                Message::Begin(
                    10,
                    Context {
                        track_id: id,
                        origin: "manual".into(),
                    },
                ),
                0,
            ))
            .unwrap();
        history
            .sender
            .send((
                Message::Event(
                    10,
                    PlayerEvent::Ready {
                        duration_ms: 180000,
                    },
                ),
                0,
            ))
            .unwrap();
        history
            .sender
            .send((Message::Event(10, PlayerEvent::Playing(true)), 0))
            .unwrap();
        let barrier = |at| {
            let (tx, rx) = mpsc::channel();
            history.sender.send((Message::Flush(tx), at)).unwrap();
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
        };
        barrier(2000);
        let db = crate::db::open(&path).unwrap();
        let row = || {
            db.query_row(
                "SELECT count(*), played_ms, end_reason FROM play_events",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .unwrap()
        };
        assert_eq!(row(), (1, 2000, "playing".into()));
        // ShellExecute may fail after the updater's before-exit hook. The same
        // history worker/session must still accept playback and final feedback.
        history
            .sender
            .send((Message::End("stopped"), 5000))
            .unwrap();
        barrier(5001);
        assert_eq!(row(), (1, 5000, "stopped".into()));
        history.shutdown();
    }
    #[test]
    fn counts_only_actual_playing_time_ignores_stale_events_and_deduplicates_finish() {
        let mut r = Recorder::default();
        begin(&mut r, 10, 0);
        r.handle(Message::Event(9, PlayerEvent::Playing(true)), 0, 123);
        r.handle(Message::Event(10, PlayerEvent::Playing(true)), 5000, 123);
        r.handle(
            Message::Event(10, PlayerEvent::PositionMs(170000)),
            7000,
            123,
        );
        r.handle(Message::Event(10, PlayerEvent::Playing(false)), 8000, 123);
        r.handle(Message::Event(10, PlayerEvent::Playing(true)), 50000, 123);
        let out = r.handle(Message::End("manual_skip"), 52000, 123);
        assert_eq!(out[0].played_ms, 5000);
        assert_eq!(out[0].end_reason, "manual_skip");
        assert!(r
            .handle(Message::Event(10, PlayerEvent::Finished), 53000, 123)
            .is_empty());
    }
    #[test]
    fn failed_loads_are_not_skips_and_seeking_cannot_fake_completion_or_early_skip() {
        let mut r = Recorder::default();
        r.handle(
            Message::Begin(
                1,
                Context {
                    track_id: "one".into(),
                    origin: "manual".into(),
                },
            ),
            0,
            0,
        );
        assert!(r
            .handle(
                Message::Event(1, PlayerEvent::Error("decode".into())),
                10000,
                0
            )
            .is_empty());
        begin(&mut r, 2, 0);
        r.handle(Message::Event(2, PlayerEvent::Playing(true)), 0, 0);
        r.handle(Message::Seek, 5000, 0);
        let out = r.handle(Message::Event(2, PlayerEvent::Finished), 6000, 0);
        assert_eq!(out[0].played_ms, 6000);
        assert_eq!(out[0].end_reason, "seek_skip");
        assert!(!out[0].is_looped);
    }
}

#[cfg(test)]
mod ban_tests {
    use super::*;
    #[test]
    fn explicit_ban_only_finishes_the_targeted_session_and_preserves_the_reason() {
        let mut recorder = Recorder::default();
        recorder.handle(
            Message::Begin(
                1,
                Context {
                    track_id: "one".into(),
                    origin: "rec_explore".into(),
                },
            ),
            0,
            1,
        );
        recorder.handle(
            Message::Event(
                1,
                PlayerEvent::Ready {
                    duration_ms: 180000,
                },
            ),
            0,
            1,
        );
        recorder.handle(Message::Event(1, PlayerEvent::Playing(true)), 0, 1);
        assert!(recorder
            .handle(Message::Ban("old".into()), 5000, 1)
            .is_empty());
        let out = recorder.handle(Message::Ban("one".into()), 6000, 1);
        assert_eq!(out[0].end_reason, "manual_ban");
        assert_eq!(out[0].played_ms, 6000);
        assert!(recorder
            .handle(Message::End("manual_skip"), 6001, 1)
            .is_empty());
    }
}
