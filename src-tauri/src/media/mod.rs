//! OS controls own a channel/thread; no D-Bus, image or network work holds the player lock.
mod artwork;
use crate::audio::engine::PlayerEvent;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::{path::PathBuf, sync::mpsc, thread, time::Duration};
use tauri::{Emitter, Manager};

pub enum Message {
    Begin {
        id: u64,
        track: Option<String>,
        audio: Option<PathBuf>,
    },
    Event(u64, PlayerEvent),
    Clear,
    Metadata(u64, Metadata),
    Control(MediaControlEvent),
    Shutdown,
}
#[derive(Clone, Default)]
pub struct Metadata {
    title: String,
    artist: String,
    album: String,
    cover: Option<String>,
}
#[derive(Clone)]
pub struct Handle(mpsc::Sender<Message>);
impl Handle {
    pub fn send(&self, message: Message) {
        let _ = self.0.send(message);
    }
    pub fn spawn(app: tauri::AppHandle, database: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let handle = Self(tx);
        let sender = handle.clone();
        #[cfg(windows)]
        let hwnd = app
            .get_webview_window("main")
            .and_then(|w| w.hwnd().ok())
            .map(|h| h.0 as usize);
        #[cfg(not(windows))]
        let hwnd: Option<usize> = None;
        thread::Builder::new()
            .name("melo-media-session".into())
            .spawn(move || {
                // SMTC WinRT objects are created and used in this worker's COM apartment.
                #[cfg(windows)]
                let com = unsafe {
                    windows_sys::Win32::System::Com::CoInitializeEx(
                        std::ptr::null(),
                        windows_sys::Win32::System::Com::COINIT_MULTITHREADED as u32,
                    )
                };
                #[cfg(windows)]
                if com < 0 {
                    eprintln!("Melo: system media COM initialization unavailable");
                    return;
                }
                let mut controls = controls(&app, hwnd, sender.clone());
                let fallback = artwork::png(
                    &database
                        .parent()
                        .expect("database parent")
                        .join("artwork/media"),
                    include_bytes!("../../icons/icon.png"),
                )
                .and_then(|p| artwork::file_uri(&p));
                let artwork_jobs = artwork_worker(database, sender.clone(), fallback.clone());
                let mut state = Session::default();
                while let Ok(message) = rx.recv() {
                    match message {
                        Message::Shutdown => break,
                        Message::Begin { id, track, audio } => {
                            state = Session {
                                id,
                                accepting: true,
                                metadata: Metadata {
                                    cover: fallback.clone(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            };
                            publish(&mut controls, &state, true);
                            let _ = artwork_jobs.send((id, track, audio));
                        }
                        Message::Clear => {
                            // Keep the selected identity so OS Play can restart after Stop,
                            // but ignore a delayed Ready from the cancelled decoder.
                            state.playing = false;
                            state.ready = false;
                            state.accepting = false;
                            state.position = 0;
                            publish(&mut controls, &state, false);
                        }
                        Message::Metadata(id, metadata) if id == state.id && id != 0 => {
                            state.metadata = metadata;
                            publish(&mut controls, &state, true);
                        }
                        Message::Event(id, event) if state.apply(id, &event) => publish(
                            &mut controls,
                            &state,
                            matches!(event, PlayerEvent::Ready { .. }),
                        ),
                        Message::Control(event) => match event {
                            MediaControlEvent::Raise => {
                                if let Some(window) = app.get_webview_window("main") {
                                    let _ = window.unminimize();
                                    let _ = window.show();
                                    let _ = window.set_focus();
                                }
                            }
                            MediaControlEvent::Quit => app.exit(0),
                            event => {
                                if state.id != 0 {
                                    if let Some(control) = state.control(event) {
                                        let _ = app.emit_to("main", "media:control", control);
                                    }
                                }
                            }
                        },
                        _ => {}
                    }
                }
                drop(controls.take());
                #[cfg(windows)]
                unsafe {
                    windows_sys::Win32::System::Com::CoUninitialize();
                }
            })
            .expect("spawn media session");
        handle
    }
}
type ArtworkJob = (u64, Option<String>, Option<PathBuf>);
fn artwork_worker(
    database: PathBuf,
    sender: Handle,
    fallback: Option<String>,
) -> mpsc::Sender<ArtworkJob> {
    let (tx, rx) = mpsc::channel::<ArtworkJob>();
    thread::Builder::new()
        .name("melo-media-artwork".into())
        .spawn(move || {
            while let Ok(mut job) = rx.recv() {
                // Only one decode/download at a time. Collapse queued rapid selections.
                while let Ok(newer) = rx.try_recv() {
                    job = newer;
                }
                let (id, track, audio) = job;
                let mut metadata = track
                    .as_deref()
                    .and_then(|id| crate::db::library::get(&database, id).ok())
                    .map(|t| Metadata {
                        title: t.title,
                        artist: t.artist,
                        album: t.album.unwrap_or_default(),
                        cover: fallback.clone(),
                    })
                    .unwrap_or_else(|| Metadata {
                        title: audio
                            .as_ref()
                            .and_then(|p| p.file_stem())
                            .map(|s| s.to_string_lossy().into())
                            .unwrap_or_default(),
                        cover: fallback.clone(),
                        ..Default::default()
                    });
                sender.send(Message::Metadata(id, metadata.clone()));
                metadata.cover = artwork::prepare(&database, track.as_deref(), audio.as_deref())
                    .and_then(|p| artwork::file_uri(&p))
                    .or_else(|| fallback.clone());
                sender.send(Message::Metadata(id, metadata));
            }
        })
        .expect("spawn media artwork");
    tx
}
fn controls(_app: &tauri::AppHandle, hwnd: Option<usize>, sender: Handle) -> Option<MediaControls> {
    #[cfg(target_os = "linux")]
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS")?;
    #[cfg(windows)]
    if hwnd.is_none() {
        eprintln!("Melo: system media window unavailable");
        return None;
    }
    let result = MediaControls::new(PlatformConfig {
        dbus_name: "Melo",
        display_name: "Melo",
        hwnd: hwnd.map(|h| h as *mut std::ffi::c_void),
    })
    .and_then(|mut c| {
        c.attach(move |event| sender.send(Message::Control(event)))?;
        Ok(c)
    });
    match result {
        Ok(c) => Some(c),
        Err(_) => {
            eprintln!("Melo: system media controls unavailable");
            None
        }
    }
}
#[derive(Default)]
struct Session {
    id: u64,
    metadata: Metadata,
    duration: u64,
    position: u64,
    playing: bool,
    ready: bool,
    accepting: bool,
}
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Control {
    load_id: u64,
    action: &'static str,
    position_ms: Option<u64>,
}
impl Session {
    fn apply(&mut self, id: u64, event: &PlayerEvent) -> bool {
        if id != self.id || id == 0 || !self.accepting {
            return false;
        }
        match event {
            PlayerEvent::Transition { .. }
            | PlayerEvent::NextReady { .. }
            | PlayerEvent::SleepTimer { .. } => {}
            PlayerEvent::Ready { duration_ms } => {
                self.duration = *duration_ms;
                self.ready = true;
                self.position = 0;
                self.playing = false;
            }
            PlayerEvent::PositionMs(position) => self.position = (*position).min(self.duration),
            PlayerEvent::Playing(playing) => self.playing = *playing && self.ready,
            PlayerEvent::Finished => {
                self.position = self.duration;
                self.playing = false;
            }
            PlayerEvent::Error(_) => {
                self.playing = false;
                self.ready = false;
            }
        }
        true
    }
    fn control(&self, event: MediaControlEvent) -> Option<Control> {
        let mut position_ms = None;
        let action = match event {
            MediaControlEvent::Play => "play",
            MediaControlEvent::Pause => "pause",
            MediaControlEvent::Toggle => "toggle",
            MediaControlEvent::Next => "next",
            MediaControlEvent::Previous => "previous",
            MediaControlEvent::Stop => "stop",
            MediaControlEvent::SetPosition(MediaPosition(value)) => {
                position_ms =
                    Some((value.as_millis().min(u64::MAX as u128) as u64).min(self.duration));
                "seek"
            }
            MediaControlEvent::Seek(direction) => {
                return self.control(MediaControlEvent::SeekBy(
                    direction,
                    Duration::from_secs(10),
                ))
            }
            MediaControlEvent::SeekBy(direction, duration) => {
                let delta = duration.as_millis().min(u64::MAX as u128) as u64;
                position_ms = Some(match direction {
                    SeekDirection::Forward => {
                        self.position.saturating_add(delta).min(self.duration)
                    }
                    SeekDirection::Backward => self.position.saturating_sub(delta),
                });
                "seek"
            }
            _ => return None,
        };
        Some(Control {
            load_id: self.id,
            action,
            position_ms,
        })
    }
}
fn publish(controls: &mut Option<MediaControls>, state: &Session, metadata: bool) {
    let Some(c) = controls else {
        return;
    };
    let m = &state.metadata;
    let metadata_result = if metadata {
        c.set_metadata(MediaMetadata {
            title: Some(&m.title),
            artist: Some(&m.artist),
            album: Some(&m.album),
            cover_url: m.cover.as_deref(),
            duration: Some(Duration::from_millis(state.duration)),
        })
    } else {
        Ok(())
    };
    let progress = Some(MediaPosition(Duration::from_millis(state.position)));
    let playback = if !state.ready {
        MediaPlayback::Stopped
    } else if state.playing {
        MediaPlayback::Playing { progress }
    } else {
        MediaPlayback::Paused { progress }
    };
    if metadata_result
        .and_then(|_| c.set_playback(playback))
        .is_err()
    {
        eprintln!("Melo: system media update unavailable");
        *controls = None;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_rejects_old_events_and_only_publishes_actual_engine_playback() {
        let mut s = Session {
            id: 20,
            accepting: true,
            ..Default::default()
        };
        assert!(!s.apply(19, &PlayerEvent::Ready { duration_ms: 999 }));
        s.apply(20, &PlayerEvent::Playing(true));
        assert!(!s.playing);
        s.apply(20, &PlayerEvent::Ready { duration_ms: 10000 });
        s.apply(20, &PlayerEvent::Playing(true));
        assert!(s.playing);
        s.apply(20, &PlayerEvent::PositionMs(3000));
        s.apply(20, &PlayerEvent::Playing(false));
        assert!(!s.playing);
        assert_eq!(s.position, 3000);
        assert!(!s.apply(19, &PlayerEvent::PositionMs(9000)));
        assert_eq!(s.position, 3000);
        s.apply(20, &PlayerEvent::Error("output".into()));
        assert!(!s.ready);
    }
    #[test]
    fn media_keys_are_tagged_and_seeks_saturate_without_overflow() {
        let s = Session {
            id: 7,
            duration: 10000,
            position: 3000,
            ..Default::default()
        };
        let back = s
            .control(MediaControlEvent::SeekBy(
                SeekDirection::Backward,
                Duration::MAX,
            ))
            .unwrap();
        assert_eq!(back.position_ms, Some(0));
        assert_eq!(back.load_id, 7);
        assert_eq!(
            s.control(MediaControlEvent::Seek(SeekDirection::Forward))
                .unwrap()
                .position_ms,
            Some(10000)
        );
        assert_eq!(
            s.control(MediaControlEvent::SetPosition(MediaPosition(Duration::MAX)))
                .unwrap()
                .position_ms,
            Some(10000)
        );
        assert_eq!(s.control(MediaControlEvent::Next).unwrap().action, "next");
        assert!(s
            .control(MediaControlEvent::OpenUri("https://untrusted".into()))
            .is_none());
    }
}
