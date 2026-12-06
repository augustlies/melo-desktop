pub mod audio;
mod db;

use tauri::Manager;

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
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_status])
        .run(tauri::generate_context!())
        .expect("error while running Melo");
}
