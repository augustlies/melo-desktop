//! Blocking provider work runs only on dedicated background workers, never the player lock.
use super::{
    import::{page_source, Source},
    matcher::{score, Identity},
    ytdlp::{ResolvedStream, TrackCandidate},
};
use crate::{
    auth::session::{Session, Slot},
    db::library::{self, Track},
};
use std::{collections::HashSet, path::Path};

pub trait AudioSourceProvider {
    fn id(&self) -> &'static str;
    fn search(&self, query: &str) -> Result<Vec<TrackCandidate>, String>;
    /// Providers without interruptible I/O still fence late results. They must
    /// not start another query or write bindings after cancellation.
    fn search_checked(
        &self,
        query: &str,
        session: &Session,
    ) -> Result<Vec<TrackCandidate>, String> {
        session.check()?;
        let result = self.search(query);
        session.check()?;
        result
    }
    fn resolve(&self, source: &Source) -> Result<ResolvedStream, String>;
}
pub struct SidecarProvider {
    pub bilibili: bool,
    pub paths: super::ytdlp::SidecarPaths,
}
impl AudioSourceProvider for SidecarProvider {
    fn id(&self) -> &'static str {
        if self.bilibili {
            "bilibili"
        } else {
            "ytm"
        }
    }
    fn search(&self, query: &str) -> Result<Vec<TrackCandidate>, String> {
        if !self.bilibili {
            return super::youtube::search(self.paths.clone(), query, 8);
        }
        crate::commands::accounts::configured_sidecar(self.paths.clone(), !self.bilibili)?
            .search_provider(query, 8, self.bilibili)
            .map_err(|_| format!("{} 搜索暂不可用", self.id()))
    }
    fn resolve(&self, source: &Source) -> Result<ResolvedStream, String> {
        let canonical = page_source(&source.source_id)?;
        if canonical.provider != self.id() {
            return Err("音源平台不一致".into());
        }
        if !self.bilibili {
            return super::youtube::resolve_audio(self.paths.clone(), &canonical.source_id);
        }
        crate::commands::accounts::configured_sidecar(self.paths.clone(), !self.bilibili)?
            .resolve_audio(&canonical.source_id)
            .map_err(|_| format!("{} 音频解析失败", self.id()))
    }
}
fn identity(track: &Track) -> Identity<'_> {
    Identity {
        title: &track.title,
        artist: &track.artist,
        duration_ms: track.duration_ms,
        isrc: track.isrc.as_deref(),
    }
}
fn rank(track: &Track, candidate: &TrackCandidate) -> Option<f64> {
    let (artist, title) = candidate
        .title
        .split_once(" - ")
        .filter(|(artist, _)| {
            super::matcher::normalize(artist) == super::matcher::normalize(&track.artist)
        })
        .unwrap_or((candidate.artist.as_deref().unwrap_or(""), &candidate.title));
    score(
        &identity(track),
        &Identity {
            title,
            artist,
            duration_ms: candidate.duration_ms.unwrap_or(0),
            isrc: None,
        },
    )
}
/// Metadata-only matching; ISRC is used as the first query but never assumed
/// equal just because a search engine returned a row for that query.
pub fn match_sources(
    path: &Path,
    id: &str,
    providers: &[&dyn AudioSourceProvider],
) -> Result<(), String> {
    let slot = std::sync::Arc::new(Slot::default());
    match_sources_checked(path, id, providers, &slot.begin()?)
}
pub fn match_sources_checked(
    path: &Path,
    id: &str,
    providers: &[&dyn AudioSourceProvider],
    session: &Session,
) -> Result<(), String> {
    let check = || session.check();
    check()?;
    crate::recs::listenbrainz::ensure_duration_checked(path, id, &check)?;
    check()?;
    let track = library::get(path, id)?;
    let mut found = false;
    for provider in providers {
        check()?;
        let mut candidates = Vec::new();
        if let Some(isrc) = &track.isrc {
            if let Ok(rows) = provider.search_checked(isrc, session) {
                candidates.extend(rows);
            }
            check()?;
        }
        if let Ok(rows) =
            provider.search_checked(&format!("{} {}", track.artist, track.title), session)
        {
            candidates.extend(rows);
        }
        check()?;
        let mut ranked: Vec<_> = candidates
            .into_iter()
            .filter_map(|c| rank(&track, &c).map(|s| (s, c)))
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (score, candidate) in ranked.into_iter().take(2) {
            let source = candidate
                .webpage_url
                .as_deref()
                .and_then(|url| page_source(url).ok());
            if let Some(source) = source.filter(|s| s.provider == provider.id()) {
                library::cache_checked(path, id, &source, score, &check)?;
                found = true;
            }
        }
    }
    check()?;
    if found {
        Ok(())
    } else {
        library::mark_failed_checked(path, id, &check)?;
        Err("没有找到符合版本与时长的音源；请导入原版链接或本地文件".into())
    }
}
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSource {
    pub source_id: i64,
    pub path: Option<String>,
    pub stream: Option<ResolvedStream>,
}
fn cached(
    path: &Path,
    id: &str,
    excluded: &mut HashSet<i64>,
    providers: &[&dyn AudioSourceProvider],
) -> Result<Option<PlaybackSource>, String> {
    for cached in library::sources(path, id)? {
        if excluded.contains(&cached.id) {
            continue;
        }
        if cached.source.provider == "local" {
            if Path::new(&cached.source.source_id).is_file() {
                return Ok(Some(PlaybackSource {
                    source_id: cached.id,
                    path: Some(cached.source.source_id),
                    stream: None,
                }));
            }
        } else if let Some(provider) = providers.iter().find(|p| p.id() == cached.source.provider) {
            if let Ok(stream) = provider.resolve(&cached.source) {
                return Ok(Some(PlaybackSource {
                    source_id: cached.id,
                    path: None,
                    stream: Some(stream),
                }));
            }
        }
        library::failed(path, id, cached.id)?;
        excluded.insert(cached.id);
    }
    Ok(None)
}
pub fn resolve(
    path: &Path,
    id: &str,
    excluded: &[i64],
    providers: &[&dyn AudioSourceProvider],
) -> Result<PlaybackSource, String> {
    if excluded.len() > 12 {
        return Err("音源重试已达上限".into());
    }
    let mut excluded: HashSet<_> = excluded.iter().copied().collect();
    if let Some(source) = cached(path, id, &mut excluded, providers)? {
        return Ok(source);
    }
    for provider in providers {
        let _ = match_sources(path, id, &[*provider]);
        if let Some(source) = cached(path, id, &mut excluded, providers)? {
            return Ok(source);
        }
    }
    Err("所有匹配音源均不可用；请检查登录、版本与时长，或导入原版链接/本地文件".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::import::{ImportBatch, ImportTrack};
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Fake {
        provider: &'static str,
        fail: bool,
        calls: AtomicUsize,
    }
    impl AudioSourceProvider for Fake {
        fn id(&self) -> &'static str {
            self.provider
        }
        fn search(&self, _: &str) -> Result<Vec<TrackCandidate>, String> {
            Ok(vec![TrackCandidate {
                id: None,
                title: "Song".into(),
                artist: Some("Artist".into()),
                album: None,
                duration_ms: Some(180000),
                webpage_url: Some(
                    if self.provider == "ytm" {
                        "https://music.youtube.com/watch?v=good"
                    } else {
                        "https://www.bilibili.com/video/BVgood?p=1"
                    }
                    .into(),
                ),
            }])
        }
        fn resolve(&self, _: &Source) -> Result<ResolvedStream, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                Err("forced HTTP 403".into())
            } else {
                Ok(ResolvedStream {
                    url: "https://cdn.test/temporary?signature=not-persisted".into(),
                    headers: Default::default(),
                    format_id: None,
                    extension: None,
                    audio_codec: None,
                    duration_ms: Some(180000),
                })
            }
        }
    }
    fn fixture(path: &Path, isrc: Option<String>) -> String {
        library::persist(
            path,
            ImportBatch {
                name: "original".into(),
                platform: "csv".into(),
                origin_id: None,
                tracks: vec![ImportTrack {
                    loved: false,
                    title: "Song".into(),
                    artist: "Artist".into(),
                    album: None,
                    duration_ms: 180000,
                    isrc,
                    source: None,
                }],
            },
        )
        .unwrap();
        library::read(path, None).unwrap().tracks[0].id.clone()
    }

    #[test]
    fn cancellation_discards_late_success_and_error_without_next_query_provider_or_failure_write() {
        struct Cancels<'a> {
            slot: &'a Slot,
            calls: AtomicUsize,
            fail: bool,
        }
        impl AudioSourceProvider for Cancels<'_> {
            fn id(&self) -> &'static str {
                "ytm"
            }
            fn search(&self, query: &str) -> Result<Vec<TrackCandidate>, String> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.slot.cancel();
                if self.fail {
                    Err("late provider failure".into())
                } else {
                    Fake {
                        provider: "ytm",
                        fail: false,
                        calls: AtomicUsize::new(0),
                    }
                    .search(query)
                }
            }
            fn resolve(&self, _: &Source) -> Result<ResolvedStream, String> {
                panic!("metadata only")
            }
        }
        for isrc in [None, Some("USAAA2600001".into())] {
            for fail in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("db");
                let id = fixture(&path, isrc.clone());
                let before: serde_json::Value =
                    serde_json::from_slice(&crate::db::portability::snapshot(&path).unwrap())
                        .unwrap();
                let slot = std::sync::Arc::new(Slot::default());
                let session = slot.begin().unwrap();
                let provider = Cancels {
                    slot: &slot,
                    calls: AtomicUsize::new(0),
                    fail,
                };
                let error = match_sources_checked(&path, &id, &[&provider, &provider], &session)
                    .unwrap_err();
                assert!(error.contains("取消"), "{error}");
                assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
                assert!(
                    slot.begin().is_err(),
                    "slot released before worker finished"
                );
                // A cancelled session must never even enter a provider again.
                assert!(match_sources_checked(&path, &id, &[&provider], &session).is_err());
                assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
                let after: serde_json::Value =
                    serde_json::from_slice(&crate::db::portability::snapshot(&path).unwrap())
                        .unwrap();
                assert_eq!(before["tables"], after["tables"]);
                drop(session);
                let next = slot.begin().unwrap();
                let good = Fake {
                    provider: "ytm",
                    fail: false,
                    calls: AtomicUsize::new(0),
                };
                match_sources_checked(&path, &id, &[&good], &next).unwrap();
                assert_eq!(library::sources(&path, &id).unwrap().len(), 1);
            }
        }
    }

    #[test]
    fn cancelled_binding_and_failure_transactions_roll_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let id = fixture(&path, None);
        let source = page_source("https://music.youtube.com/watch?v=original").unwrap();
        for binding in [false, true] {
            let checks = AtomicUsize::new(0);
            let check = || {
                if checks.fetch_add(1, Ordering::SeqCst) == 0 {
                    Ok(())
                } else {
                    Err("cancel at precommit".into())
                }
            };
            let result = if binding {
                library::cache_checked(&path, &id, &source, 1.0, &check)
            } else {
                library::mark_failed_checked(&path, &id, &check)
            };
            assert_eq!(result.unwrap_err(), "cancel at precommit");
            assert_eq!(checks.load(Ordering::SeqCst), 2);
            assert_eq!(library::get(&path, &id).unwrap().match_status, "unmatched");
            assert!(library::sources(&path, &id).unwrap().is_empty());
        }
    }

    #[test]
    fn lazy_match_then_forced_primary_failure_falls_back_and_records_health() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        library::persist(
            &path,
            ImportBatch {
                name: "test".into(),
                platform: "csv".into(),
                origin_id: None,
                tracks: vec![ImportTrack {
                    loved: false,
                    title: "Song".into(),
                    artist: "Artist".into(),
                    album: None,
                    duration_ms: 180000,
                    isrc: None,
                    source: None,
                }],
            },
        )
        .unwrap();
        let id = library::read(&path, None).unwrap().tracks[0].id.clone();
        assert!(library::sources(&path, &id).unwrap().is_empty());
        let primary = Fake {
            provider: "ytm",
            fail: true,
            calls: AtomicUsize::new(0),
        };
        let backup = Fake {
            provider: "bilibili",
            fail: false,
            calls: AtomicUsize::new(0),
        };
        let source = resolve(&path, &id, &[], &[&primary, &backup]).unwrap();
        assert!(source.stream.unwrap().url.contains("signature"));
        assert_eq!(primary.calls.load(Ordering::SeqCst), 1);
        assert_eq!(backup.calls.load(Ordering::SeqCst), 1);
        let db = crate::db::open(&path).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT fail_count FROM track_sources WHERE provider='ytm'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        let sources = library::sources(&path, &id).unwrap();
        assert!(sources
            .iter()
            .all(|s| !s.source.source_id.contains("signature")));
        assert!(resolve(&path, &id, &[source.source_id], &[&primary, &backup]).is_err());
    }
}
