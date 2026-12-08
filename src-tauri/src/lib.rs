pub mod audio;
pub mod auth;
mod commands;
mod db;
mod lyrics;
mod media;
mod playback_trace;
mod recs;
mod sources;
mod updates;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use audio::engine::{PlayerCommand, PlayerHandle};
use tauri::{Emitter, Manager};

struct DatabaseLease {
    _file: std::fs::File,
}

struct AppState {
    player: Mutex<PlayerHandle>,
    history: recs::history::HistoryHandle,
    media: media::Handle,
    session: Mutex<u64>,
}

#[tauri::command]
fn app_status(request_id: u64) -> StatusResponse {
    StatusResponse {
        request_id,
        ready: true,
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusResponse {
    request_id: u64,
    ready: bool,
    version: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayerAck {
    request_id: u64,
    accepted: bool,
    error: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct YtDlpResponse {
    request_id: u64,
    candidates: Vec<sources::ytdlp::TrackCandidate>,
    error: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct YtDlpStreamResponse {
    request_id: u64,
    stream: Option<sources::ytdlp::ResolvedStream>,
    error: Option<String>,
}

fn sidecar_paths(app: &tauri::AppHandle) -> Result<sources::ytdlp::SidecarPaths, String> {
    let resolver = app.path();
    Ok(sources::ytdlp::SidecarPaths::new(
        resolver
            .app_data_dir()
            .map_err(|error| format!("resolve app data directory: {error}"))?,
        resolver
            .resource_dir()
            .map_err(|error| format!("resolve resource directory: {error}"))?,
    ))
}

#[tauri::command]
async fn ytdlp_search(
    app: tauri::AppHandle,
    request_id: u64,
    query: String,
    limit: Option<u8>,
) -> Result<YtDlpResponse, String> {
    let paths = sidecar_paths(&app)?;
    let limit = limit.unwrap_or(5);
    let result = tauri::async_runtime::spawn_blocking(move || {
        sources::youtube::search(paths, &query, limit)
    })
    .await
    .map_err(|error| format!("yt-dlp worker failed: {error}"))?;
    Ok(match result {
        Ok(candidates) => YtDlpResponse {
            request_id,
            candidates,
            error: None,
        },
        Err(error) => YtDlpResponse {
            request_id,
            candidates: Vec::new(),
            error: Some(error.to_string()),
        },
    })
}

#[tauri::command]
async fn ytdlp_resolve(
    app: tauri::AppHandle,
    request_id: u64,
    url: String,
) -> Result<YtDlpResponse, String> {
    let paths = sidecar_paths(&app)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        if auth::ytm::uses_cookie(&url) {
            return sources::youtube::resolve(paths, &url);
        }
        commands::accounts::configured_sidecar(paths, auth::ytm::uses_cookie(&url))?
            .resolve(&url)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|error| format!("yt-dlp worker failed: {error}"))?;
    Ok(match result {
        Ok(candidate) => YtDlpResponse {
            request_id,
            candidates: vec![candidate],
            error: None,
        },
        Err(error) => YtDlpResponse {
            request_id,
            candidates: Vec::new(),
            error: Some(error.to_string()),
        },
    })
}

fn dispatch_player_command(state: &AppState, request_id: u64, command: PlayerCommand) -> PlayerAck {
    let result = state
        .player
        .lock()
        .map_err(|_| "player command lock is poisoned".to_string())
        .and_then(|player| {
            player
                .send(request_id, command)
                .map_err(|error| error.to_string())
        });
    PlayerAck {
        request_id,
        accepted: result.is_ok(),
        error: result.err(),
    }
}

#[tauri::command]
fn player_load(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    path: String,
    context: Option<recs::history::Context>,
) -> PlayerAck {
    let mut session = state.session.lock().unwrap_or_else(|e| e.into_inner());
    *session = request_id;
    state.media.send(media::Message::Begin {
        id: request_id,
        track: context.as_ref().map(|c| c.track_id.clone()),
        audio: Some(PathBuf::from(&path)),
    });
    if let Some(context) = context {
        state
            .history
            .send(recs::history::Message::Begin(request_id, context));
    }
    dispatch_player_command(&state, request_id, PlayerCommand::Load(PathBuf::from(path)))
}

#[tauri::command]
async fn ytdlp_resolve_audio(
    app: tauri::AppHandle,
    request_id: u64,
    url: String,
) -> Result<YtDlpStreamResponse, String> {
    let paths = sidecar_paths(&app)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        if auth::ytm::uses_cookie(&url) {
            return sources::youtube::resolve_audio(paths, &url);
        }
        commands::accounts::configured_sidecar(paths, auth::ytm::uses_cookie(&url))?
            .resolve_audio(&url)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|error| format!("yt-dlp worker failed: {error}"))?;
    Ok(match result {
        Ok(stream) => YtDlpStreamResponse {
            request_id,
            stream: Some(stream),
            error: None,
        },
        Err(error) => YtDlpStreamResponse {
            request_id,
            stream: None,
            error: Some(error.to_string()),
        },
    })
}

#[tauri::command]
fn player_load_url(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    url: String,
    headers: Option<std::collections::BTreeMap<String, String>>,
    context: Option<recs::history::Context>,
) -> PlayerAck {
    let command = if sources::selfhost::is_identity(&url) {
        let result = sources::selfhost::identity(&url).and_then(|_| {
            app.path()
                .app_data_dir()
                .map_err(|_| "应用目录不可用".to_string())
        });
        match result {
            Ok(app_data) => PlayerCommand::LoadPrivate {
                app_data,
                identity: url,
            },
            Err(error) => {
                return PlayerAck {
                    request_id,
                    accepted: false,
                    error: Some(error),
                }
            }
        }
    } else {
        PlayerCommand::LoadUrl(url, headers.unwrap_or_default())
    };
    let mut session = state.session.lock().unwrap_or_else(|e| e.into_inner());
    *session = request_id;
    state.media.send(media::Message::Begin {
        id: request_id,
        track: context.as_ref().map(|c| c.track_id.clone()),
        audio: None,
    });
    if let Some(context) = context {
        state
            .history
            .send(recs::history::Message::Begin(request_id, context));
    }
    dispatch_player_command(&state, request_id, command)
}

/// Speculation is local-only: never open the vault or perform provider matching.
#[tauri::command]
async fn player_queue_next(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    after_id: u64,
    path: Option<String>,
    context: Option<recs::history::Context>,
) -> Result<PlayerAck, String> {
    let database = app
        .path()
        .app_data_dir()
        .map_err(|_| "曲库目录不可用")?
        .join("library.sqlite");
    let (path, track_id, origin) = tauri::async_runtime::spawn_blocking(move || {
        let track_id = context.as_ref().map(|c| c.track_id.clone());
        let origin = context
            .map(|c| c.origin)
            .unwrap_or_else(|| "playlist".into());
        if !["manual", "playlist", "rec_safe", "rec_explore", "llm_dj"].contains(&origin.as_str()) {
            return Err("Invalid playback origin".to_string());
        }
        let path = if let Some(id) = &track_id {
            if id.len() > 128 {
                return Err("Invalid track ID".into());
            }
            let db = db::open(&database)?;
            let banned: bool = db
                .query_row(
                    "SELECT dislike_level>=2 FROM tracks WHERE id=?",
                    [id],
                    |r| r.get(0),
                )
                .map_err(|_| "曲目不存在")?;
            if banned {
                return Err("曲目已屏蔽".into());
            }
            db::library::sources(&database, id)?
                .into_iter()
                .find(|s| s.source.provider == "local")
                .map(|s| s.source.source_id)
        } else {
            path
        };
        Ok((path, track_id, origin))
    })
    .await
    .map_err(|_| "预解码读取线程失败")??;
    let Some(path) = path else {
        return Ok(PlayerAck {
            request_id,
            accepted: false,
            error: None,
        });
    };
    Ok(dispatch_player_command(
        &state,
        request_id,
        PlayerCommand::QueueNext(audio::engine::NextTrack {
            request_id,
            after_id,
            path: PathBuf::from(path),
            track_id,
            origin,
        }),
    ))
}

#[tauri::command]
fn player_clear_next(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    after_id: u64,
) -> PlayerAck {
    dispatch_player_command(&state, request_id, PlayerCommand::ClearNext { after_id })
}

#[tauri::command]
fn player_normalization(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    mode: audio::dsp::Normalization,
) -> PlayerAck {
    dispatch_player_command(&state, request_id, PlayerCommand::Normalize(mode))
}

#[tauri::command]
fn player_volume(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    level: u8,
    muted: bool,
) -> Result<PlayerAck, String> {
    let volume = audio::dsp::Volume::new(level, muted)?;
    Ok(dispatch_player_command(
        &state,
        request_id,
        PlayerCommand::Volume(volume),
    ))
}

#[tauri::command]
fn player_play(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    sleep_revision: u64,
) -> PlayerAck {
    dispatch_player_command(
        &state,
        request_id,
        PlayerCommand::PlayAtRevision(sleep_revision),
    )
}

#[tauri::command]
fn player_sleep_timer(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    minutes: Option<u64>,
    query: bool,
) -> Result<PlayerAck, String> {
    if minutes.is_some_and(|value| !(1..=180).contains(&value)) {
        return Err("Sleep timer must be between 1 and 180 minutes".into());
    }
    let command = if query {
        PlayerCommand::SleepTimerStatus
    } else {
        PlayerCommand::SleepTimer(minutes.map(|value| Duration::from_secs(value * 60)))
    };
    Ok(dispatch_player_command(&state, request_id, command))
}

#[tauri::command]
fn player_pause(state: tauri::State<'_, Arc<AppState>>, request_id: u64) -> PlayerAck {
    dispatch_player_command(&state, request_id, PlayerCommand::Pause)
}

#[tauri::command]
fn player_seek(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    position_ms: u64,
) -> PlayerAck {
    state.history.send(recs::history::Message::Seek);
    dispatch_player_command(&state, request_id, PlayerCommand::SeekMs(position_ms))
}

#[tauri::command]
fn player_stop(state: tauri::State<'_, Arc<AppState>>, request_id: u64) -> PlayerAck {
    let mut session = state.session.lock().unwrap_or_else(|e| e.into_inner());
    *session = 0;
    state.media.send(media::Message::Clear);
    state
        .history
        .send(recs::history::Message::End("manual_skip"));
    dispatch_player_command(&state, request_id, PlayerCommand::Stop)
}

fn forward_player_events(app: tauri::AppHandle, state: Arc<AppState>) {
    thread::Builder::new()
        .name("melo-player-events".into())
        .spawn(move || loop {
            let event = state
                .player
                .lock()
                .ok()
                .and_then(|player| player.try_event().ok());
            if let Some(event) = event {
                // Serialize transition Begin with explicit Load/Stop side effects.
                // Otherwise a delayed bridge event could resurrect a stopped session.
                let mut session = state.session.lock().unwrap_or_else(|e| e.into_inner());
                if let audio::engine::PlayerEvent::Transition {
                    from_request_id,
                    track_id,
                    origin,
                    path,
                } = &event.event
                {
                    if *session != *from_request_id {
                        continue;
                    }
                    *session = event.request_id;
                    state.history.send(recs::history::Message::Event(
                        *from_request_id,
                        audio::engine::PlayerEvent::Finished,
                    ));
                    state.media.send(media::Message::Begin {
                        id: event.request_id,
                        track: track_id.clone(),
                        audio: Some(path.clone()),
                    });
                    if let Some(track_id) = track_id {
                        state.history.send(recs::history::Message::Begin(
                            event.request_id,
                            recs::history::Context {
                                track_id: track_id.clone(),
                                origin: origin.clone(),
                            },
                        ));
                    }
                }
                state
                    .media
                    .send(media::Message::Event(event.request_id, event.event.clone()));
                state.history.send(recs::history::Message::Event(
                    event.request_id,
                    event.event.clone(),
                ));
                let _ = app.emit("player:event", event);
            }
            thread::sleep(Duration::from_millis(50));
        })
        .expect("spawn player event bridge");
}

pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(updates::Updates::default());
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_decoration::init());
    builder
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(auth::session::AccountJobs::default())
        .manage(commands::library::MatchJobs::default())
        .manage(Arc::new(commands::local_import::Jobs::default()))
        .manage(lyrics::Jobs::default())
        .setup(|app| {
            let database_path = app
                .path()
                .app_data_dir()
                .map_err(|error| format!("resolve app data directory: {error}"))?
                .join("library.sqlite");
            // A second Melo process must not restore underneath an existing engine/history worker.
            std::fs::create_dir_all(database_path.parent().expect("database parent"))?;
            let lease = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(database_path.with_file_name("library.lock"))?;
            fs2::FileExt::try_lock_exclusive(&lease)
                .map_err(|_| std::io::Error::other("Melo 曲库已在另一个进程打开，请先关闭它"))?;
            app.manage(DatabaseLease { _file: lease });
            db::portability::apply_pending(&database_path).map_err(std::io::Error::other)?;
            db::initialize(&database_path).map_err(std::io::Error::other)?;
            let temporary_cookies = database_path
                .parent()
                .expect("database parent")
                .join("auth/sidecar");
            tauri::async_runtime::spawn_blocking(move || {
                let _ = auth::ytm::cleanup_abandoned(temporary_cookies);
            });

            let state = Arc::new(AppState {
                player: Mutex::new(PlayerHandle::spawn()),
                session: Mutex::new(0),
                media: media::Handle::spawn(app.handle().clone(), database_path.clone()),
                history: recs::history::HistoryHandle::spawn(database_path),
            });
            app.manage(Arc::clone(&state));
            forward_player_events(app.handle().clone(), state);
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    if !window.is_visible().unwrap_or(true) {
                        use tauri_plugin_decoration::WebviewWindowExt;
                        let _ = window.restore_decoration().await;
                        let _ = window.show();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::import_export::metadata_export,
            commands::import_export::metadata_inspect,
            commands::import_export::metadata_restore_stage,
            commands::import_export::metadata_restore_pending,
            commands::lyrics::lyrics_lookup,
            commands::library::library_read,
            commands::library::library_register_playback,
            commands::library::library_love,
            commands::library::library_love_many,
            commands::library::library_set_pinned,
            commands::library::library_playlists,
            commands::library::playlist_import_file,
            commands::library::playlist_import_url,
            commands::local_import::library_import_local,
            commands::local_import::library_import_local_cancel,
            commands::library::library_resolve,
            commands::library::library_match_start,
            commands::library::library_match_cancel,
            commands::recs::recommendations_generate,
            commands::recs::recommendations_cancel,
            commands::recs::recommendations_ban,
            commands::recs::recommendations_dj,
            commands::recs::recommendations_dj_context,
            updates::updater_preferences,
            updates::updater_check,
            updates::updater_install,
            app_status,
            window_decoration_ready,
            player_load,
            playback_trace::player_observe,
            player_queue_next,
            player_clear_next,
            player_normalization,
            player_volume,
            player_sleep_timer,
            player_load_url,
            player_play,
            player_pause,
            player_seek,
            player_stop,
            ytdlp_search,
            ytdlp_resolve,
            ytdlp_resolve_audio,
            commands::auth::credential_status,
            commands::auth::credential_store,
            commands::auth::credential_remove,
            commands::accounts::ytm_login,
            commands::accounts::account_cancel,
            commands::accounts::spotify_login,
            commands::accounts::spotify_sync,
            commands::selfhost::selfhost_configure,
            commands::selfhost::selfhost_check,
            commands::selfhost::selfhost_cancel,
            commands::selfhost::selfhost_import
        ])
        .build(tauri::generate_context!())
        .expect("error while building Melo")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<Arc<AppState>>()
                    .media
                    .send(media::Message::Shutdown);
                app.state::<Arc<AppState>>().history.shutdown();
            }
        });
}

/// Main-window-only decoration activation; failed activation restores a usable native frame.
#[tauri::command]
async fn window_decoration_ready(window: tauri::WebviewWindow) -> Result<&'static str, String> {
    if window.label() != "main" {
        return Err("Unsupported decoration window".into());
    }
    #[cfg(windows)]
    {
        use tauri_plugin_decoration::WebviewWindowExt;
        let mode = if window.activate_decoration().await.is_ok() {
            Ok("custom")
        } else {
            window
                .restore_decoration()
                .await
                .map(|_| "native")
                .map_err(|_| "Native window restoration failed".to_string())
        };
        // Even failed restoration must reveal the window; React keeps its own controls on error.
        window.show().map_err(|_| "Window reveal failed")?;
        mode
    }
    #[cfg(not(windows))]
    {
        Ok("existing")
    }
}
