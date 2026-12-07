use crate::auth::vault::{SecretId, Vault};
use crate::auth::{session::AccountJobs, ytm};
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
    pub request_id: u64,
}

pub(super) fn vault(app: &tauri::AppHandle) -> Result<Vault, String> {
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
    jobs: tauri::State<'_, AccountJobs>,
    id: SecretId,
    value: String,
) -> Result<CredentialAck, String> {
    if matches!(
        id,
        SecretId::SpotifyTokens | SecretId::SubsonicConfig | SecretId::HttpSourceConfig
    ) {
        return Err("该凭据只能由对应连接流程写入".into());
    }
    let session = match id {
        SecretId::YtmCookie => &jobs.ytm,
        _ => &jobs.recommendations,
    }
    .begin()?;
    let value = Zeroizing::new(value);
    let vault = vault(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let normalized = match id {
            SecretId::YtmCookie => ytm::normalize_cookie(&value)?,
            SecretId::ListenbrainzToken => {
                crate::recs::listenbrainz::validate_token(value.trim())?;
                Zeroizing::new(value.trim().to_string())
            }
            SecretId::LastfmKey => {
                crate::recs::lastfm::validate_key(value.trim())?;
                Zeroizing::new(value.trim().to_string())
            }
            SecretId::SpotifyTokens | SecretId::SubsonicConfig | SecretId::HttpSourceConfig => {
                return Err("请使用对应连接流程".into())
            }
        };
        session.check()?;
        vault.set(id, normalized).map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "凭据操作未完成，请重试".to_string())?
    .map_err(|error| error.to_string())?;
    Ok(CredentialAck { request_id })
}

#[tauri::command]
pub async fn credential_remove(
    app: tauri::AppHandle,
    request_id: u64,
    jobs: tauri::State<'_, AccountJobs>,
    id: SecretId,
) -> Result<CredentialAck, String> {
    let session = match id {
        SecretId::YtmCookie => &jobs.ytm,
        SecretId::SpotifyTokens => &jobs.spotify,
        SecretId::ListenbrainzToken | SecretId::LastfmKey => &jobs.recommendations,
        SecretId::SubsonicConfig | SecretId::HttpSourceConfig => &jobs.selfhost,
    }
    .begin()?;
    let vault = vault(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _session = session;
        vault.remove(id)
    })
    .await
    .map_err(|_| "凭据操作未完成，请重试".to_string())?
    .map_err(|error| error.to_string())?;
    Ok(CredentialAck { request_id })
}
