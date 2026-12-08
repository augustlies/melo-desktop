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
    let session = jobs.selfhost.begin_request(request_id)?;
    let started = std::time::Instant::now();
    let path = app.path().app_data_dir().map_err(|_| "应用目录不可用")?;
    tauri::async_runtime::spawn_blocking(move || {
        session.check()?;
        let config = selfhost::load(&path, kind)?;
        let (generation, expected) = session.generation();
        let load = selfhost::requests(
            &config,
            generation,
            expected,
            started,
            std::time::Duration::from_secs(30),
        )?;
        selfhost::health(&config, &load)?;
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
    let session = jobs.selfhost.begin_request(request_id)?;
    let started = std::time::Instant::now();
    let path = app.path().app_data_dir().map_err(|_| "应用目录不可用")?;
    let data = tauri::async_runtime::spawn_blocking(move || {
        session.check()?;
        let config = selfhost::load(&path, kind)?;
        let (generation, expected) = session.generation();
        let load = selfhost::requests(
            &config,
            generation,
            expected,
            started,
            std::time::Duration::from_secs(30),
        )?;
        import_config(&path.join("library.sqlite"), &config, &query, &load)
    })
    .await
    .map_err(|_| "音源导入线程失败")??;
    Ok(Response { request_id, data })
}

// The last check is inside the transaction immediately before commit. A late
// cancellation after commit must still return success, never claim rollback.
pub(crate) fn import_config(
    path: &std::path::Path,
    config: &Config,
    query: &str,
    load: &crate::audio::stream::PrivateLoad,
) -> Result<library::ImportSummary, String> {
    let tracks = selfhost::search_with_requests(config, query, load)?;
    if tracks.is_empty() {
        return Err("没有找到曲目；原曲库未改动".into());
    }
    library::persist_checked(
        path,
        ImportBatch {
            name: format!("{} · {}", config.kind.id(), query.trim()),
            platform: config.kind.id().into(),
            origin_id: Some(format!("{}:{}", config.fingerprint(), query.trim())),
            tracks,
        },
        &|| load.check(),
    )
}

#[tauri::command]
pub fn selfhost_cancel(jobs: tauri::State<'_, AccountJobs>, request_id: u64) {
    jobs.selfhost.cancel_request(request_id);
}
