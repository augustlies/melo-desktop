//! Signed updates are prepared in the background and installed only on the
//! explicit restart action. No credentials or private-repository token in IPC.
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const MAX_INSTALLER: usize = 256 * 1024 * 1024;
#[derive(Default)]
pub struct Updates {
    enabled: AtomicBool,
    initialized: AtomicBool,
    revision: AtomicU64,
    preference_generation: AtomicU64,
    preference_lock: Mutex<()>,
    busy: AtomicBool,
    pending: Mutex<Option<Prepared>>,
}
struct Prepared {
    update: Update,
    file: tempfile::NamedTempFile,
}
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    request_id: u64,
    enabled: bool,
    ready_version: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preference {
    enabled: bool,
}
fn preference(path: &Path, enabled: Option<bool>) -> Result<bool, String> {
    let file = path.join("updates.json");
    if let Some(enabled) = enabled {
        std::fs::create_dir_all(path).map_err(|_| "Unable to save update preference")?;
        let mut temp = tempfile::NamedTempFile::new_in(path)
            .map_err(|_| "Unable to save update preference")?;
        temp.write_all(&serde_json::to_vec(&Preference { enabled }).unwrap())
            .map_err(|_| "Unable to save update preference")?;
        temp.as_file()
            .sync_all()
            .map_err(|_| "Unable to save update preference")?;
        temp.persist(file)
            .map_err(|_| "Unable to save update preference")?;
        return Ok(enabled);
    }
    match std::fs::read(file) {
        Ok(bytes) if bytes.len() <= 128 => serde_json::from_slice::<Preference>(&bytes)
            .map(|p| p.enabled)
            .map_err(|_| "Invalid update preference".into()),
        Ok(_) => Err("Invalid update preference".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(_) => Err("Unable to read update preference".into()),
    }
}
impl Updates {
    fn apply_preference(
        &self,
        path: &Path,
        enabled: Option<bool>,
        generation: u64,
        request_id: u64,
    ) -> Result<Status, String> {
        let _guard = self
            .preference_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if generation != self.preference_generation.load(Ordering::Acquire) {
            return Ok(self.status(request_id));
        }
        let enabled = preference(path, enabled)?;
        if self.enabled.swap(enabled, Ordering::AcqRel) != enabled {
            self.revision.fetch_add(1, Ordering::AcqRel);
        }
        self.initialized.store(true, Ordering::Release);
        if !enabled {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
        }
        Ok(self.status(request_id))
    }
    fn status(&self, request_id: u64) -> Status {
        Status {
            request_id,
            enabled: self.enabled.load(Ordering::Acquire),
            ready_version: self
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map(|p| p.update.version.clone()),
        }
    }
    fn acquire(&self) -> Result<Busy<'_>, String> {
        self.busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "An update operation is already running")?;
        Ok(Busy(&self.busy))
    }
}
#[tauri::command]
pub async fn updater_preferences(
    app: tauri::AppHandle,
    state: State<'_, Updates>,
    request_id: u64,
    enabled: Option<bool>,
) -> Result<Status, String> {
    let path = app
        .path()
        .app_data_dir()
        .map_err(|_| "Application directory unavailable")?;
    // Serialize filesystem writes, and fence workers by command arrival rather
    // than completion order. Opt-out stays independent of the download slot.
    let generation = state.preference_generation.fetch_add(1, Ordering::AcqRel) + 1;
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Updates>()
            .apply_preference(&path, enabled, generation, request_id)
    })
    .await
    .map_err(|_| "Update preference worker failed")?
}
/// A bounded downloader using the existing rustls client, followed by the actual
/// updater plugin verifier. The installer and signature never enter JS.
async fn download(update: &Update, allow_loopback: bool) -> Result<Vec<u8>, String> {
    let url = &update.download_url;
    if url.scheme() != "https"
        && !(allow_loopback && url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))
    {
        return Err("Update package must use HTTPS".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Invalid update package URL".into());
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("Too many update redirects")
            } else if attempt.url().scheme() != "https" {
                attempt.error("Update redirect must use HTTPS")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|_| "Unable to initialize updater transport")?;
    let mut response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|_| "Unable to download update package")?;
    if !response.status().is_success() {
        return Err(format!(
            "Update download HTTP {}",
            response.status().as_u16()
        ));
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_INSTALLER as u64)
    {
        return Err("Update package exceeds 256 MiB".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Unable to read update package")?
    {
        if bytes.len() + chunk.len() > MAX_INSTALLER {
            return Err("Update package exceeds 256 MiB".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let update = update.clone();
    tauri::async_runtime::spawn_blocking(move || {
        update
            .verify(&bytes)
            .map_err(|_| "Update signature verification failed")?;
        Ok(bytes)
    })
    .await
    .map_err(|_| "Update verification worker failed")?
}
#[tauri::command]
pub async fn updater_check(
    app: tauri::AppHandle,
    state: State<'_, Updates>,
    request_id: u64,
) -> Result<Status, String> {
    let _busy = state.acquire()?;
    if !state.initialized.load(Ordering::Acquire) {
        return Err("Load update preferences before checking".into());
    }
    if !state.enabled.load(Ordering::Acquire)
        || state
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    {
        return Ok(state.status(request_id));
    }
    let revision = state.revision.load(Ordering::Acquire);
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(20))
        .on_before_exit({
            let app = app.clone();
            move || {
                // Windows may exit directly after this hook. Keep an interrupted
                // checkpoint, but leave the worker alive if ShellExecute fails.
                let state = app.state::<std::sync::Arc<crate::AppState>>();
                state.history.flush();
            }
        })
        .build()
        .map_err(|e| format!("Updater unavailable: {e}"))?;
    if let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?
    {
        if revision != state.revision.load(Ordering::Acquire) {
            return Ok(state.status(request_id));
        }
        let bytes = download(&update, false).await?;
        let prepared = tauri::async_runtime::spawn_blocking(move || {
            let mut file = tempfile::NamedTempFile::new().map_err(|_| "Unable to stage update")?;
            file.write_all(&bytes)
                .map_err(|_| "Unable to stage update")?;
            file.as_file()
                .sync_all()
                .map_err(|_| "Unable to stage update")?;
            Ok::<_, String>(Prepared { update, file })
        })
        .await
        .map_err(|_| "Update staging worker failed")??;
        let mut pending = state.pending.lock().unwrap_or_else(|e| e.into_inner());
        if revision == state.revision.load(Ordering::Acquire)
            && state.enabled.load(Ordering::Acquire)
        {
            *pending = Some(prepared);
        }
    }
    Ok(state.status(request_id))
}
#[tauri::command]
pub async fn updater_install(state: State<'_, Updates>, request_id: u64) -> Result<Status, String> {
    let _busy = state.acquire()?;
    let prepared = state
        .pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("No verified update is ready")?;
    if !state.enabled.load(Ordering::Acquire) {
        return Err("Automatic updates are disabled".into());
    }
    let (prepared, result) = tauri::async_runtime::spawn_blocking(move || {
        let result = std::fs::read(prepared.file.path())
            .map_err(|_| "Unable to read staged update".to_string())
            .and_then(|bytes| {
                if bytes.len() > MAX_INSTALLER {
                    return Err("Staged update exceeds size limit".into());
                }
                // install verifies the exact staged bytes again before launching anything.
                prepared
                    .update
                    .install(bytes)
                    .map_err(|e| format!("Update installation failed: {e}"))
            });
        (prepared, result)
    })
    .await
    .map_err(|_| "Update installation worker failed")?;
    if let Err(error) = result {
        *state.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(prepared);
        return Err(error);
    }
    // Windows exits from the plugin; other platforms return to ipc.ts, which
    // invokes process:restart after successful installation.
    Ok(state.status(request_id))
}

#[cfg(test)]
#[path = "updates_tests.rs"]
mod tests;
