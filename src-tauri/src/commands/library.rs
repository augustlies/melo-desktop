use crate::{
    auth::{
        session::{AccountJobs, Slot},
        spotify,
    },
    db::library,
    sources::{
        import::{ImportBatch, ImportTrack},
        provider::{self, AudioSourceProvider, SidecarProvider},
    },
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tauri::{Emitter, Manager};
#[derive(Default)]
pub struct MatchJobs {
    pub background: Arc<Slot>,
    pub foreground: Arc<AtomicUsize>,
}
struct Foreground(Arc<AtomicUsize>);
impl Drop for Foreground {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
fn path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|p| p.join("library.sqlite"))
        .map_err(|_| "无法访问曲库目录".into())
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response<T> {
    pub(super) request_id: u64,
    pub(super) data: T,
}
#[tauri::command]
pub async fn library_read(
    app: tauri::AppHandle,
    request_id: u64,
    playlist: Option<String>,
) -> Result<Response<library::Library>, String> {
    let path = path(&app)?;
    let data =
        tauri::async_runtime::spawn_blocking(move || library::read(&path, playlist.as_deref()))
            .await
            .map_err(|_| "曲库读取线程失败")??;
    Ok(Response { request_id, data })
}
#[tauri::command]
pub async fn library_playlists(
    app: tauri::AppHandle,
    request_id: u64,
) -> Result<Response<Vec<library::Playlist>>, String> {
    let path = path(&app)?;
    let data = tauri::async_runtime::spawn_blocking(move || library::playlists(&path))
        .await
        .map_err(|_| "歌单读取线程失败")??;
    Ok(Response { request_id, data })
}
#[tauri::command]
pub async fn library_love(
    app: tauri::AppHandle,
    request_id: u64,
    id: String,
    loved: bool,
) -> Result<Response<()>, String> {
    let path = path(&app)?;
    tauri::async_runtime::spawn_blocking(move || library::set_loved(&path, &id, loved))
        .await
        .map_err(|_| "曲库写入线程失败")??;
    Ok(Response {
        request_id,
        data: (),
    })
}
#[tauri::command]
pub async fn library_set_pinned(
    app: tauri::AppHandle,
    request_id: u64,
    ids: Vec<String>,
) -> Result<Response<()>, String> {
    let path = path(&app)?;
    tauri::async_runtime::spawn_blocking(move || library::set_pinned(&path, &ids))
        .await
        .map_err(|_| "Speed Dial 写入线程失败")??;
    Ok(Response {
        request_id,
        data: (),
    })
}
#[tauri::command]
pub async fn playlist_import_file(
    app: tauri::AppHandle,
    request_id: u64,
    file: String,
) -> Result<Response<library::ImportSummary>, String> {
    let path = path(&app)?;
    let data = tauri::async_runtime::spawn_blocking(move || {
        let batch = crate::sources::import::parse_file(std::path::Path::new(&file))?;
        library::persist(&path, batch)
    })
    .await
    .map_err(|_| "导入线程失败")??;
    Ok(Response { request_id, data })
}
#[tauri::command]
pub async fn library_import_local(
    app: tauri::AppHandle,
    request_id: u64,
    files: Vec<String>,
) -> Result<Response<library::ImportSummary>, String> {
    if files.len() > 10_000 {
        return Err("一次最多导入 10,000 个文件".into());
    }
    let path = path(&app)?;
    let data = tauri::async_runtime::spawn_blocking(move || {
        let tracks = files
            .into_iter()
            .map(|file| ImportTrack {
                loved: false,
                title: std::path::Path::new(&file)
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .unwrap_or("本地音乐")
                    .into(),
                artist: "本地音乐".into(),
                album: None,
                duration_ms: 0,
                isrc: None,
                source: Some(crate::sources::import::Source {
                    provider: "local".into(),
                    source_id: file,
                }),
            })
            .collect();
        library::persist(
            &path,
            ImportBatch {
                name: "本地音乐".into(),
                platform: "local".into(),
                origin_id: None,
                tracks,
            },
        )
    })
    .await
    .map_err(|_| "导入线程失败")??;
    Ok(Response { request_id, data })
}
/// Strict playlist URL whitelist, not a general URL downloader. Strip tracking
/// parameters before dispatch and do not let playlists carry credential material.
fn remote_url(value: &str) -> Result<(String, String), String> {
    let url = url::Url::parse(value.trim()).map_err(|_| "歌单链接无效")?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err("请粘贴 HTTPS 平台歌单链接".into());
    }
    let host = url.host_str().unwrap_or("");
    let param = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    };
    let safe = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    };
    if host == "open.spotify.com" {
        let parts: Vec<_> = url.path().trim_matches('/').split('/').collect();
        if parts.len() == 2 && parts[0] == "playlist" && safe(parts[1]) && parts[1].len() == 22 {
            return Ok(("spotify".into(), parts[1].into()));
        }
    }
    if ["music.youtube.com", "youtube.com", "www.youtube.com"].contains(&host) {
        if let Some(id) = param("list").filter(|s| safe(s)) {
            return Ok((
                "ytm".into(),
                format!("https://music.youtube.com/playlist?list={id}"),
            ));
        }
    }
    if ["space.bilibili.com", "www.bilibili.com", "bilibili.com"].contains(&host) {
        if let Some(id) =
            param("fid").filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        {
            return Ok((
                "bilibili".into(),
                format!("https://www.bilibili.com/medialist/play/ml{id}"),
            ));
        }
        if let Some(id) = url
            .path()
            .strip_prefix("/medialist/play/ml")
            .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        {
            return Ok((
                "bilibili".into(),
                format!("https://www.bilibili.com/medialist/play/ml{id}"),
            ));
        }
    }
    Err("支持 Spotify 歌单、YouTube 歌单和 B 站收藏夹（含 fid 的链接）".into())
}
#[tauri::command]
pub async fn playlist_import_url(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, AccountJobs>,
    request_id: u64,
    url: String,
) -> Result<Response<library::ImportSummary>, String> {
    let (platform, target) = remote_url(&url)?;
    let path = path(&app)?;
    let paths = crate::sidecar_paths(&app)?;
    let session = if platform == "spotify" {
        Some(jobs.spotify.begin()?)
    } else {
        None
    };
    let vault = if platform == "spotify" {
        Some(super::auth::vault(&app)?)
    } else {
        None
    };
    let data = tauri::async_runtime::spawn_blocking(move || {
        if platform == "spotify" {
            let session = session.as_ref().unwrap();
            let api = spotify::Api::production()?;
            let tokens = api.authorized(vault.as_ref().unwrap(), session)?;
            let snapshot = api.playlist(&target, &tokens, session)?;
            session.check()?;
            let id = format!("spotify:{target}");
            let summary = crate::db::spotify::persist(&path, snapshot)?;
            return Ok(library::ImportSummary {
                playlist_id: id,
                tracks: summary.tracks,
            });
        }
        let client = super::accounts::configured_sidecar(paths, platform == "ytm")?;
        let (name, candidates) = client
            .playlist(&target)
            .map_err(|_| "歌单提取失败；请检查登录/公开权限，或导入 CSV/M3U8")?;
        let tracks = candidates
            .into_iter()
            .map(|c| {
                let source = c
                    .webpage_url
                    .as_deref()
                    .and_then(|v| crate::sources::import::page_source(v).ok());
                ImportTrack {
                    loved: false,
                    title: c.title,
                    artist: c.artist.unwrap_or_default(),
                    album: c.album,
                    duration_ms: c.duration_ms.unwrap_or(0),
                    isrc: None,
                    source,
                }
            })
            .collect();
        library::persist(
            &path,
            ImportBatch {
                name,
                platform,
                origin_id: Some(target),
                tracks,
            },
        )
    })
    .await
    .map_err(|_| "歌单导入线程失败")??;
    Ok(Response { request_id, data })
}
fn providers(paths: crate::sources::ytdlp::SidecarPaths) -> Vec<Box<dyn AudioSourceProvider>> {
    use crate::sources::selfhost::{Kind, Provider};
    vec![
        Box::new(Provider {
            app_data: paths.app_data_dir.clone(),
            kind: Kind::Opensubsonic,
        }),
        Box::new(Provider {
            app_data: paths.app_data_dir.clone(),
            kind: Kind::Http,
        }),
        Box::new(SidecarProvider {
            bilibili: false,
            paths: paths.clone(),
        }),
        Box::new(SidecarProvider {
            bilibili: true,
            paths,
        }),
    ]
}
#[tauri::command]
pub async fn library_resolve(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, MatchJobs>,
    request_id: u64,
    id: String,
    excluded: Vec<i64>,
) -> Result<Response<provider::PlaybackSource>, String> {
    if excluded.len() > 12 {
        return Err("音源重试已达上限".into());
    }
    let path = path(&app)?;
    let paths = crate::sidecar_paths(&app)?;
    jobs.foreground.fetch_add(1, Ordering::SeqCst);
    let guard = Foreground(jobs.foreground.clone());
    let data = tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        if let Some(last) = excluded.last() {
            library::failed(&path, &id, *last)?;
        }
        let providers = providers(paths);
        let refs: Vec<&dyn AudioSourceProvider> = providers.iter().map(|p| p.as_ref()).collect();
        provider::resolve(&path, &id, &excluded, &refs)
    })
    .await
    .map_err(|_| "匹配线程失败")??;
    Ok(Response { request_id, data })
}
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MatchProgress {
    request_id: u64,
    completed: usize,
    total: usize,
    running: bool,
}
#[tauri::command]
pub fn library_match_cancel(jobs: tauri::State<'_, MatchJobs>) {
    jobs.background.cancel();
}
#[tauri::command]
pub fn library_match_start(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, MatchJobs>,
    request_id: u64,
) -> Result<Response<()>, String> {
    let session = jobs
        .background
        .begin()
        .map_err(|_| "后台补齐正在运行，请先停止或稍后重试")?;
    let foreground = jobs.foreground.clone();
    let path = path(&app)?;
    let paths = crate::sidecar_paths(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let ids = library::unmatched(&path).unwrap_or_default();
        let total = ids.len();
        let mut completed = 0;
        let providers = providers(paths);
        let refs: Vec<&dyn AudioSourceProvider> = providers.iter().map(|p| p.as_ref()).collect();
        let emit = |completed, running| {
            let _ = app.emit(
                "library:match",
                MatchProgress {
                    request_id,
                    completed,
                    total,
                    running,
                },
            );
        };
        emit(0, true);
        for id in ids {
            if session.check().is_err() {
                break;
            }
            while foreground.load(Ordering::SeqCst) > 0 && session.check().is_ok() {
                std::thread::sleep(Duration::from_millis(100));
            }
            if session.check().is_err() {
                break;
            }
            if library::sources(&path, &id).is_ok_and(|s| s.is_empty()) {
                let _ = provider::match_sources(&path, &id, &refs);
            }
            completed += 1;
            emit(completed, true);
            for _ in 0..20 {
                if session.check().is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        emit(completed, false);
    });
    Ok(Response {
        request_id,
        data: (),
    })
}
#[tauri::command]
pub async fn library_register_playback(
    app: tauri::AppHandle,
    request_id: u64,
    candidate: crate::sources::ytdlp::TrackCandidate,
) -> Result<Response<library::Track>, String> {
    let path = path(&app)?;
    let data =
        tauri::async_runtime::spawn_blocking(move || library::adopt_candidate(&path, &candidate))
            .await
            .map_err(|_| "点播曲目保存未完成")??;
    Ok(Response { request_id, data })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_playlist_addresses_are_canonical_and_credential_free() {
        assert_eq!(
            remote_url("https://music.youtube.com/playlist?list=PLtest&secret=removed")
                .unwrap()
                .1,
            "https://music.youtube.com/playlist?list=PLtest"
        );
        assert_eq!(
            remote_url("https://space.bilibili.com/123/favlist?fid=456")
                .unwrap()
                .1,
            "https://www.bilibili.com/medialist/play/ml456"
        );
        assert!(
            remote_url("https://open.spotify.com/playlist/1234567890123456789012?si=removed")
                .is_ok()
        );
        assert!(remote_url("https://secret@youtube.com/playlist?list=PLtest").is_err());
        assert!(remote_url("https://evil.test/playlist?list=PLtest").is_err());
    }
}
