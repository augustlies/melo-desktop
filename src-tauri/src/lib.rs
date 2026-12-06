pub mod audio;
mod db;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use audio::engine::{PlayerCommand, PlayerHandle};
use tauri::{Emitter, Manager};

struct AppState {
    player: Mutex<PlayerHandle>,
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

fn dispatch_player_command(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    command: PlayerCommand,
) -> PlayerAck {
    let result = state
        .player
        .lock()
        .map_err(|_| "player command lock is poisoned".to_string())
        .and_then(|player| player.send(command).map_err(|error| error.to_string()));
    PlayerAck {
        request_id,
        accepted: result.is_ok(),
        error: result.err(),
    }
}

#[tauri::command]
fn player_load(state: tauri::State<'_, Arc<AppState>>, request_id: u64, path: String) -> PlayerAck {
    dispatch_player_command(state, request_id, PlayerCommand::Load(PathBuf::from(path)))
}

#[tauri::command]
fn player_play(state: tauri::State<'_, Arc<AppState>>, request_id: u64) -> PlayerAck {
    dispatch_player_command(state, request_id, PlayerCommand::Play)
}

#[tauri::command]
fn player_pause(state: tauri::State<'_, Arc<AppState>>, request_id: u64) -> PlayerAck {
    dispatch_player_command(state, request_id, PlayerCommand::Pause)
}

#[tauri::command]
fn player_seek(
    state: tauri::State<'_, Arc<AppState>>,
    request_id: u64,
    position_ms: u64,
) -> PlayerAck {
    dispatch_player_command(state, request_id, PlayerCommand::SeekMs(position_ms))
}

#[tauri::command]
fn player_stop(state: tauri::State<'_, Arc<AppState>>, request_id: u64) -> PlayerAck {
    dispatch_player_command(state, request_id, PlayerCommand::Stop)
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
                let _ = app.emit("player:event", event);
            }
            thread::sleep(Duration::from_millis(50));
        })
        .expect("spawn player event bridge");
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            let database_path = app
                .path()
                .app_data_dir()
                .map_err(|error| format!("resolve app data directory: {error}"))?
                .join("library.sqlite");
            db::initialize(&database_path).map_err(std::io::Error::other)?;

            let state = Arc::new(AppState {
                player: Mutex::new(PlayerHandle::spawn()),
            });
            app.manage(Arc::clone(&state));
            forward_player_events(app.handle().clone(), state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_status,
            player_load,
            player_play,
            player_pause,
            player_seek,
            player_stop
        ])
        .run(tauri::generate_context!())
        .expect("error while running Melo");
}
