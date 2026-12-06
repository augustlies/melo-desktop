use super::auth::vault;
use crate::{
    auth::session::AccountJobs,
    db::recs,
    recs::service::{self, Queue},
};
use std::path::PathBuf;
use tauri::Manager;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response<T> {
    request_id: u64,
    data: T,
}
fn path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|p| p.join("library.sqlite"))
        .map_err(|_| "无法访问曲库目录".into())
}
#[tauri::command]
pub async fn recommendations_generate(
    app: tauri::AppHandle,
    request_id: u64,
    jobs: tauri::State<'_, AccountJobs>,
    online: bool,
    use_lastfm: bool,
) -> Result<Response<Queue>, String> {
    let session = jobs.recommendations.begin()?;
    let path = path(&app)?;
    // Offline generation deliberately does not read the vault or need any account.
    let vault = if online || use_lastfm {
        Some(vault(&app)?)
    } else {
        None
    };
    let data = tauri::async_runtime::spawn_blocking(move || {
        service::generate(&path, vault.as_ref(), &session, online, use_lastfm)
    })
    .await
    .map_err(|_| "推荐线程未完成")??;
    Ok(Response { request_id, data })
}
#[tauri::command]
pub fn recommendations_cancel(jobs: tauri::State<'_, AccountJobs>) {
    jobs.recommendations.cancel();
}
#[tauri::command]
pub async fn recommendations_ban(
    app: tauri::AppHandle,
    state: tauri::State<'_, std::sync::Arc<crate::AppState>>,
    request_id: u64,
    id: String,
) -> Result<Response<()>, String> {
    let path = path(&app)?;
    let banned_id = id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        recs::ban(&path, &id, crate::auth::spotify::unix_time() as i64)
    })
    .await
    .map_err(|_| "屏蔽操作未完成")??;
    state
        .history
        .send(crate::recs::history::Message::Ban(banned_id));
    Ok(Response {
        request_id,
        data: (),
    })
}
#[tauri::command]
pub async fn recommendations_dj(
    app: tauri::AppHandle,
    request_id: u64,
    jobs: tauri::State<'_, AccountJobs>,
    json: String,
) -> Result<Response<Queue>, String> {
    let session = jobs.recommendations.begin()?;
    let path = path(&app)?;
    let data = tauri::async_runtime::spawn_blocking(move || service::dj(&path, &session, &json))
        .await
        .map_err(|_| "DJ 线程未完成")??;
    Ok(Response { request_id, data })
}
#[tauri::command]
pub async fn recommendations_dj_context(
    app: tauri::AppHandle,
    request_id: u64,
) -> Result<Response<serde_json::Value>, String> {
    let path = path(&app)?;
    let data = tauri::async_runtime::spawn_blocking(move || service::context(&path))
        .await
        .map_err(|_| "DJ 画像读取未完成")??;
    Ok(Response { request_id, data })
}
