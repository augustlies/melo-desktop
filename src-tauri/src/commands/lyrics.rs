use crate::lyrics::{Jobs, ResultData};
use tauri::Manager;
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    request_id: u64,
    data: ResultData,
}
#[tauri::command]
pub async fn lyrics_lookup(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Jobs>,
    request_id: u64,
    id: String,
    online: bool,
) -> Result<Response, String> {
    if id.is_empty() || id.len() > 512 {
        return Err("Invalid lyrics track identity".into());
    }
    let path = app
        .path()
        .app_data_dir()
        .map_err(|_| "Lyrics data directory unavailable")?
        .join("library.sqlite");
    let jobs = jobs.inner().clone();
    let data = tauri::async_runtime::spawn_blocking(move || {
        jobs.lookup(&path, &id, online, || super::auth::vault(&app))
    })
    .await
    .map_err(|_| "Lyrics worker failed")??;
    Ok(Response { request_id, data })
}
