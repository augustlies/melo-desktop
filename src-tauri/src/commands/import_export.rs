//! Thin offline IPC: filesystem and SQLite work stays in blocking workers.
use crate::db::portability::{self, Summary};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::Manager;
static FILE_JOB: Mutex<()> = Mutex::new(());
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response<T> {
    request_id: u64,
    data: T,
}
fn database(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|_| "无法访问曲库目录")?
        .join("library.sqlite"))
}
fn export_target(database: &Path, file: &Path, format: &str) -> Result<(), String> {
    if !["json", "csv", "m3u8"].contains(&format)
        || file
            .extension()
            .and_then(|s| s.to_str())
            .is_none_or(|s| !s.eq_ignore_ascii_case(format))
    {
        return Err("导出文件扩展名必须与所选格式一致".into());
    }
    let parent = file
        .parent()
        .ok_or("导出目录无效")?
        .canonicalize()
        .map_err(|_| "导出目录不存在")?;
    let private = database
        .parent()
        .ok_or("曲库目录无效")?
        .canonicalize()
        .map_err(|_| "曲库目录不存在")?;
    if parent.starts_with(private) {
        return Err("请保存到应用数据目录之外，避免覆盖内部文件".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn metadata_export(
    app: tauri::AppHandle,
    request_id: u64,
    file: String,
    format: String,
    playlist: Option<String>,
) -> Result<Response<()>, String> {
    let path = database(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _job = FILE_JOB.lock().map_err(|_| "备份任务不可用")?;
        let target = Path::new(&file);
        export_target(&path, target, &format)?;
        let bytes = if format == "json" {
            portability::snapshot(&path)?
        } else {
            portability::export_list(&path, playlist.as_deref(), &format)?
        };
        portability::write_file(target, &bytes)
    })
    .await
    .map_err(|_| "导出线程失败")??;
    Ok(Response {
        request_id,
        data: (),
    })
}
#[tauri::command]
pub async fn metadata_inspect(request_id: u64, file: String) -> Result<Response<Summary>, String> {
    let data = tauri::async_runtime::spawn_blocking(move || {
        let bytes = portability::read_file(Path::new(&file))?;
        Ok::<_, String>(portability::inspect(&bytes)?.summary(&bytes))
    })
    .await
    .map_err(|_| "备份检查线程失败")??;
    Ok(Response { request_id, data })
}
#[tauri::command]
pub async fn metadata_restore_stage(
    app: tauri::AppHandle,
    request_id: u64,
    file: String,
    sha256: String,
) -> Result<Response<Summary>, String> {
    let path = database(&app)?;
    let data = tauri::async_runtime::spawn_blocking(move || {
        let _job = FILE_JOB.lock().map_err(|_| "备份任务不可用")?;
        let bytes = portability::read_file(Path::new(&file))?;
        portability::stage(&path, &bytes, &sha256)
    })
    .await
    .map_err(|_| "恢复准备线程失败")??;
    Ok(Response { request_id, data })
}
#[tauri::command]
pub async fn metadata_restore_pending(
    app: tauri::AppHandle,
    request_id: u64,
    cancel: bool,
) -> Result<Response<Option<Summary>>, String> {
    let path = database(&app)?;
    let data = tauri::async_runtime::spawn_blocking(move || {
        let _job = FILE_JOB.lock().map_err(|_| "备份任务不可用")?;
        if cancel {
            portability::cancel(&path)?;
        }
        portability::pending_summary(&path)
    })
    .await
    .map_err(|_| "恢复状态线程失败")??;
    Ok(Response { request_id, data })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_targets_cannot_replace_internal_files_or_mislabel_formats() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("app");
        std::fs::create_dir_all(private.join("auth")).unwrap();
        let db = private.join("library.sqlite");
        assert!(export_target(&db, &private.join("library.json"), "json").is_err());
        assert!(export_target(&db, &private.join("auth/secret.json"), "json").is_err());
        assert!(export_target(&db, &dir.path().join("export.sqlite"), "json").is_err());
        assert!(export_target(&db, &dir.path().join("export.json"), "exe").is_err());
        assert!(export_target(&db, &dir.path().join("export.json"), "json").is_ok());
    }
}
