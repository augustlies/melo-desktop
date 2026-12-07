use super::library::Response;
use crate::{db::library, sources::local};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{Emitter, Manager};

#[derive(Default)]
struct State {
    active: Option<u64>,
    cancelled_through: u64,
    cancel: Arc<AtomicBool>,
}
#[derive(Default)]
pub struct Jobs(Mutex<State>);
struct Job {
    jobs: Arc<Jobs>,
    id: u64,
    cancelled: Arc<AtomicBool>,
}
impl Jobs {
    fn begin(self: &Arc<Self>, id: u64) -> Result<Job, String> {
        let mut state = self.0.lock().map_err(|_| "本地导入状态不可用")?;
        if id == 0 || id <= state.cancelled_through {
            return Err("操作已取消".into());
        }
        if state.active.is_some() {
            return Err("本地导入正在进行，请稍后重试".into());
        }
        state.cancel = Arc::new(AtomicBool::new(false));
        state.active = Some(id);
        Ok(Job {
            jobs: self.clone(),
            id,
            cancelled: state.cancel.clone(),
        })
    }
    fn cancel(&self, id: u64) {
        if let Ok(mut state) = self.0.lock() {
            state.cancelled_through = state.cancelled_through.max(id);
            if state.active == Some(id) {
                state.cancel.store(true, Ordering::SeqCst);
            }
        }
    }
}
impl Job {
    fn check(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::SeqCst) {
            Err("操作已取消；曲库未改动".into())
        } else {
            Ok(())
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if let Ok(mut state) = self.jobs.0.lock() {
            if state.active == Some(self.id) {
                state.active = None;
            }
        }
    }
}
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    request_id: u64,
    #[serde(flatten)]
    progress: local::Progress,
}

#[tauri::command]
pub async fn library_import_local(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Arc<Jobs>>,
    request_id: u64,
    files: Vec<String>,
) -> Result<Response<local::Summary>, String> {
    let job = jobs.begin(request_id)?;
    let path = app
        .path()
        .app_data_dir()
        .map_err(|_| "无法访问曲库目录")?
        .join("library.sqlite");
    let data = tauri::async_runtime::spawn_blocking(move || {
        let scan = local::scan(files, &|| job.check(), |progress| {
            let _ = app.emit(
                "library:local-import",
                Event {
                    request_id,
                    progress,
                },
            );
        })?;
        let summary = library::persist_checked(&path, scan.batch, &|| job.check())?;
        Ok::<_, String>(local::Summary {
            library: summary,
            skipped: scan.progress.skipped,
            warnings: scan.warnings,
        })
    })
    .await
    .map_err(|_| "本地导入线程失败")??;
    Ok(Response { request_id, data })
}
#[tauri::command]
pub fn library_import_local_cancel(jobs: tauri::State<'_, Arc<Jobs>>, import_id: u64) {
    jobs.cancel(import_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_targets_one_job_and_fences_late_begin() {
        let jobs = Arc::new(Jobs::default());
        jobs.cancel(10);
        assert!(jobs.begin(10).is_err());
        let first = jobs.begin(11).unwrap();
        assert!(jobs.begin(12).is_err());
        jobs.cancel(10);
        assert!(first.check().is_ok());
        jobs.cancel(11);
        assert!(first.check().is_err());
        assert!(jobs.begin(12).is_err()); // Slot remains occupied until the worker actually exits.
        drop(first);
        let next = jobs.begin(12).unwrap();
        jobs.cancel(11);
        assert!(next.check().is_ok());
    }
}
