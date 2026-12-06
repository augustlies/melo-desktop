use crate::auth::vault::{SecretId, Vault};
use tauri::Manager;
use zeroize::Zeroizing;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialStatus {
    request_id: u64,
    configured: Vec<SecretId>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialAck {
    request_id: u64,
}

fn vault(app: &tauri::AppHandle) -> Result<Vault, String> {
    app.path()
        .app_data_dir()
        .map(|path| Vault::system(&path))
        .map_err(|_| "无法定位应用数据目录".into())
}

#[tauri::command]
pub async fn credential_status(
    app: tauri::AppHandle,
    request_id: u64,
) -> Result<CredentialStatus, String> {
    let vault = vault(&app)?;
    let configured = tauri::async_runtime::spawn_blocking(move || vault.configured())
        .await
        .map_err(|_| "凭据操作未完成，请重试".to_string())?
        .map_err(|error| error.to_string())?;
    Ok(CredentialStatus {
        request_id,
        configured,
    })
}

#[tauri::command]
pub async fn credential_store(
    app: tauri::AppHandle,
    request_id: u64,
    id: SecretId,
    value: String,
) -> Result<CredentialAck, String> {
    let value = Zeroizing::new(value);
    let vault = vault(&app)?;
    tauri::async_runtime::spawn_blocking(move || vault.set(id, value))
        .await
        .map_err(|_| "凭据操作未完成，请重试".to_string())?
        .map_err(|error| error.to_string())?;
    Ok(CredentialAck { request_id })
}

#[tauri::command]
pub async fn credential_remove(
    app: tauri::AppHandle,
    request_id: u64,
    id: SecretId,
) -> Result<CredentialAck, String> {
    let vault = vault(&app)?;
    tauri::async_runtime::spawn_blocking(move || vault.remove(id))
        .await
        .map_err(|_| "凭据操作未完成，请重试".to_string())?
        .map_err(|error| error.to_string())?;
    Ok(CredentialAck { request_id })
}
