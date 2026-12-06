use super::auth::{vault, CredentialAck};
use crate::auth::{
    session::AccountJobs,
    spotify,
    vault::{SecretId, Vault},
    ytm,
};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LoginEvent {
    request_id: u64,
    provider: &'static str,
    error: Option<String>,
}
fn emit(app: &tauri::AppHandle, request_id: u64, error: Option<String>) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit(
            "account:login",
            LoginEvent {
                request_id,
                provider: "ytm",
                error,
            },
        );
    }
}

#[tauri::command]
pub async fn ytm_login(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, AccountJobs>,
    request_id: u64,
) -> Result<CredentialAck, String> {
    let session = jobs.ytm.begin()?;
    let vault = vault(&app)?;
    if app.get_webview_window("ytm-login").is_some() {
        return Err("登录窗口已打开".into());
    }
    tauri::WebviewWindowBuilder::new(
        &app,
        "ytm-login",
        tauri::WebviewUrl::External("https://music.youtube.com/".parse().unwrap()),
    )
    .title("YouTube Music · 登录 Melo")
    .inner_size(960.0, 720.0)
    .incognito(true)
    .on_navigation(ytm::login_navigation)
    .build()
    .map_err(|_| "无法创建登录窗口，请使用手动 Cookie")?;
    tauri::async_runtime::spawn_blocking(move || {
        let deadline = Instant::now() + Duration::from_secs(300);
        let result = (|| {
            loop {
                session.check()?;
                if Instant::now() > deadline {
                    return Err("YouTube Music 登录超时，请重试或粘贴 Cookie".into());
                }
                let window = app
                    .get_webview_window("ytm-login")
                    .ok_or("登录窗口已关闭")?;
                let cookies = window
                    .cookies_for_url("https://music.youtube.com/".parse().unwrap())
                    .map_err(|_| "无法读取登录 Cookie，请使用手动 Cookie")?;
                // A session cookie is necessary before closing the window. Read
                // HttpOnly cookies through the native API, never injected JS.
                if window
                    .url()
                    .ok()
                    .is_some_and(|url| url.host_str() == Some("music.youtube.com"))
                    && cookies.iter().any(|cookie| {
                        matches!(
                            cookie.name(),
                            "SAPISID" | "__Secure-3PAPISID" | "__Secure-1PAPISID"
                        ) && !cookie.value().is_empty()
                    })
                {
                    let normalized = ytm::native_cookie_jar(&cookies)?;
                    session.check()?;
                    vault
                        .set(SecretId::YtmCookie, normalized)
                        .map_err(|e| e.to_string())?;
                    return Ok(());
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        })();
        if let Some(window) = app.get_webview_window("ytm-login") {
            let _ = window.close();
        }
        emit(&app, request_id, result.err());
    });
    Ok(CredentialAck { request_id })
}

#[tauri::command]
pub fn account_cancel(jobs: tauri::State<'_, AccountJobs>, provider: String) -> Result<(), String> {
    match provider.as_str() {
        "ytm" => jobs.ytm.cancel(),
        "spotify" => jobs.spotify.cancel(),
        _ => return Err("未知账号平台".into()),
    }
    Ok(())
}

#[tauri::command]
pub async fn spotify_login(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, AccountJobs>,
    request_id: u64,
    client_id: String,
    port: u16,
) -> Result<CredentialAck, String> {
    let session = jobs.spotify.begin()?;
    let vault = vault(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let login = spotify::Login::bind(client_id.trim(), port)?;
        app.opener()
            .open_url(login.authorization_url.as_str(), None::<&str>)
            .map_err(|_| "无法打开系统浏览器")?;
        let code = login.wait(&session, Duration::from_secs(300))?;
        session.check()?;
        let tokens = spotify::Api::production()?.exchange(&login, &code)?;
        session.check()?;
        spotify::save_tokens(&vault, &tokens)?;
        Ok(CredentialAck { request_id })
    })
    .await
    .map_err(|_| "Spotify 登录任务未完成".to_string())?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResponse {
    request_id: u64,
    summary: crate::db::spotify::SyncSummary,
}
#[tauri::command]
pub async fn spotify_sync(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, AccountJobs>,
    request_id: u64,
) -> Result<SyncResponse, String> {
    let session = jobs.spotify.begin()?;
    let vault = vault(&app)?;
    let path = app
        .path()
        .app_data_dir()
        .map_err(|_| "无法定位应用数据目录")?
        .join("library.sqlite");
    tauri::async_runtime::spawn_blocking(move || {
        let api = spotify::Api::production()?;
        let tokens = api.authorized(&vault, &session)?;
        let snapshot = api.snapshot(&tokens, &session)?;
        session.check()?;
        Ok(SyncResponse {
            request_id,
            summary: crate::db::spotify::persist(&path, snapshot)?,
        })
    })
    .await
    .map_err(|_| "Spotify 同步任务未完成".to_string())?
}

pub fn configured_sidecar(
    paths: crate::sources::ytdlp::SidecarPaths,
    use_ytm_cookie: bool,
) -> Result<crate::sources::ytdlp::YtDlpClient, String> {
    if !use_ytm_cookie {
        return Ok(crate::sources::ytdlp::YtDlpClient::new(paths));
    }
    let vault = Vault::system(&paths.app_data_dir);
    // Reading the vault is lazy and stays in the calling blocking worker.
    let cookie = vault.get(SecretId::YtmCookie).map_err(|e| e.to_string())?;
    let directory = paths.app_data_dir.join("auth/sidecar");
    let file = cookie
        .as_ref()
        .map(|value| ytm::cookie_file(&directory, value))
        .transpose()?;
    Ok(crate::sources::ytdlp::YtDlpClient::new(paths).with_cookie_file(file))
}
