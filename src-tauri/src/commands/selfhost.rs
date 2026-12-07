//! Thin IPC. Credential, HTTP and SQLite operations run on blocking workers.
use super::{auth::CredentialAck, library::Response};
use crate::{
    auth::session::AccountJobs,
    db::library,
    sources::{
        import::ImportBatch,
        selfhost::{self, Config, Kind},
    },
};
use tauri::Manager;
#[tauri::command]
pub async fn selfhost_configure(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, AccountJobs>,
    request_id: u64,
    config: Config,
) -> Result<CredentialAck, String> {
    let session = jobs.selfhost.begin()?;
    let path = app.path().app_data_dir().map_err(|_| "应用目录不可用")?;
    tauri::async_runtime::spawn_blocking(move || {
        session.check()?;
        selfhost::save(&path, config)
    })
    .await
    .map_err(|_| "音源配置线程失败")??;
    Ok(CredentialAck { request_id })
}
#[tauri::command]
pub async fn selfhost_check(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, AccountJobs>,
    request_id: u64,
    kind: Kind,
) -> Result<CredentialAck, String> {
    let session = jobs.selfhost.begin()?;
    let path = app.path().app_data_dir().map_err(|_| "应用目录不可用")?;
    tauri::async_runtime::spawn_blocking(move || {
        let config = selfhost::load(&path, kind)?;
        selfhost::health(&config)?;
        session.check()
    })
    .await
    .map_err(|_| "音源检查线程失败")??;
    Ok(CredentialAck { request_id })
}
#[tauri::command]
pub async fn selfhost_import(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, AccountJobs>,
    request_id: u64,
    kind: Kind,
    query: String,
) -> Result<Response<library::ImportSummary>, String> {
    let session = jobs.selfhost.begin()?;
    let path = app.path().app_data_dir().map_err(|_| "应用目录不可用")?;
    let data = tauri::async_runtime::spawn_blocking(move || {
        let config = selfhost::load(&path, kind)?;
        let tracks = selfhost::search(&config, &query)?;
        if tracks.is_empty() {
            return Err("没有找到曲目；原曲库未改动".into());
        }
        session.check()?;
        library::persist(
            &path.join("library.sqlite"),
            ImportBatch {
                name: format!("{} · {}", kind.id(), query.trim()),
                platform: kind.id().into(),
                origin_id: Some(format!("{}:{}", config.fingerprint(), query.trim())),
                tracks,
            },
        )
    })
    .await
    .map_err(|_| "音源导入线程失败")??;
    Ok(Response { request_id, data })
}
