use crate::sources::{
    import::{ImportBatch, Source, MAX_TRACKS},
    matcher::normalize,
};
use rusqlite::{params, OptionalExtension};
use std::{collections::HashSet, path::Path};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub isrc: Option<String>,
    pub loved: bool,
    pub match_status: String,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub count: u64,
    pub pinned: bool,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub playlists: Vec<Playlist>,
    pub tracks: Vec<Track>,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub playlist_id: String,
    pub tracks: usize,
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
    Ok(Track {
        id: r.get(0)?,
        title: r.get(1)?,
        artist: r.get(2)?,
        album: r.get(3)?,
        duration_ms: r.get::<_, i64>(4)?.max(0) as u64,
        isrc: r.get(5)?,
        loved: r.get(6)?,
        match_status: r.get(7)?,
    })
}
const FIELDS: &str = "t.id,t.title,t.artist,t.album,t.duration_ms,t.isrc,t.loved,t.match_status";
// Reuse the exact read-only scope for CSV/M3U8 export. A durable playing
// checkpoint is real listening too; zero-listening loads/seeks are excluded.
pub(super) const RECENT_FILTER: &str = "JOIN (SELECT track_id,started_at,id,ROW_NUMBER() OVER (PARTITION BY track_id ORDER BY started_at DESC,id DESC) AS recency FROM play_events WHERE played_ms>0) recent ON recent.track_id=t.id AND recent.recency=1 WHERE t.dislike_level<2 ORDER BY recent.started_at DESC,recent.id DESC,t.id LIMIT 2000";
pub fn playlists(path: &Path) -> Result<Vec<Playlist>, String> {
    let db = super::open(path)?;
    let playlists = db.prepare("SELECT p.id,p.name,p.origin_platform,COUNT(pt.track_id),p.is_pinned FROM playlists p LEFT JOIN playlist_tracks pt ON pt.playlist_id=p.id GROUP BY p.id ORDER BY p.is_pinned DESC,p.pin_order,p.updated_at DESC,p.id").map_err(err)?.query_map([], |r| Ok(Playlist { id:r.get(0)?, name:r.get(1)?, platform:r.get(2)?, count:r.get::<_, i64>(3)? as u64, pinned:r.get(4)? })).map_err(err)?.collect::<Result<Vec<_>,_>>().map_err(err)?;
    Ok(playlists)
}
pub fn read(path: &Path, playlist: Option<&str>) -> Result<Library, String> {
    let db = super::open(path)?;
    let playlists = playlists(path)?;
    let (sql, filter) = match playlist {
        Some("loved") => (format!("SELECT {FIELDS} FROM tracks t WHERE t.loved=1 AND t.dislike_level<2 ORDER BY t.created_at,t.id LIMIT {MAX_TRACKS}"), None),
        Some("recent") => (format!("SELECT {FIELDS} FROM tracks t {RECENT_FILTER}"), None),
        Some(id) => (format!("SELECT {FIELDS} FROM playlist_tracks pt JOIN tracks t ON t.id=pt.track_id WHERE pt.playlist_id=?1 ORDER BY pt.position,t.id LIMIT {MAX_TRACKS}"), Some(id)),
        None => (format!("SELECT {FIELDS} FROM tracks t ORDER BY t.created_at,t.id LIMIT {MAX_TRACKS}"), None),
    };
    let mut statement = db.prepare(&sql).map_err(err)?;
    let tracks = if let Some(id) = filter {
        statement
            .query_map([id], row)
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
    } else {
        statement
            .query_map([], row)
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
    }
    .map_err(err)?;
    Ok(Library { playlists, tracks })
}
pub fn set_pinned(path: &Path, ids: &[String]) -> Result<(), String> {
    if ids.len() > 8 || ids.iter().any(|id| id.is_empty() || id.len() > 256) {
        return Err("Speed Dial 最多固定 8 个歌单".into());
    }
    let unique: HashSet<_> = ids.iter().collect();
    if unique.len() != ids.len() {
        return Err("Speed Dial 歌单不能重复".into());
    }
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    tx.execute("UPDATE playlists SET is_pinned=0", [])
        .map_err(err)?;
    for (position, id) in ids.iter().enumerate() {
        let changed = tx
            .execute(
                "UPDATE playlists SET is_pinned=1,pin_order=?1 WHERE id=?2",
                params![position as i64, id],
            )
            .map_err(err)?;
        if changed != 1 {
            return Err("歌单已不存在，请刷新后重试".into());
        }
    }
    tx.commit().map_err(err)
}
pub fn get(path: &Path, id: &str) -> Result<Track, String> {
    super::open(path)?
        .query_row(
            &format!("SELECT {FIELDS} FROM tracks t WHERE t.id=?"),
            [id],
            row,
        )
        .map_err(|_| "曲目不存在".into())
}
pub fn persist(path: &Path, batch: ImportBatch) -> Result<ImportSummary, String> {
    persist_checked(path, batch, &|| Ok(()))
}
/// The importer may cancel while validating or writing; dropping the transaction rolls back.
pub fn persist_checked(
    path: &Path,
    mut batch: ImportBatch,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<ImportSummary, String> {
    check()?;
    if batch.tracks.is_empty()
        || batch.tracks.len() > MAX_TRACKS
        || batch.name.trim().is_empty()
        || batch.name.len() > 2048
    {
        return Err("歌单名称或曲目数量无效".into());
    }
    for track in &mut batch.tracks {
        check()?;
        crate::sources::import::validate_track(track)?;
    }
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    let now = crate::auth::spotify::unix_time() as i64;
    let playlist_id = batch
        .origin_id
        .as_ref()
        .map(|id| format!("{}:{id}", batch.platform))
        .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
    tx.execute("INSERT INTO playlists(id,name,origin_platform,origin_id,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,updated_at=excluded.updated_at",params![playlist_id,batch.name,batch.platform,batch.origin_id,now]).map_err(err)?;
    tx.execute(
        "DELETE FROM playlist_tracks WHERE playlist_id=?",
        [&playlist_id],
    )
    .map_err(err)?;
    let mut seen = HashSet::new();
    for track in &batch.tracks {
        check()?;
        let norm = format!(
            "{}::{}",
            normalize(track.artist.trim()),
            normalize(track.title.trim())
        );
        let mapped: Option<String> = if let Some(source) = &track.source {
            tx.query_row("SELECT track_id FROM track_sources WHERE provider=? AND source_id=? ORDER BY id LIMIT 1",params![source.provider,source.source_id],|r|r.get(0)).optional().map_err(err)?
        } else {
            None
        };
        if let (Some(mapped_id), Some(incoming_isrc)) = (&mapped, &track.isrc) {
            let existing_isrc: Option<String> = tx
                .query_row("SELECT isrc FROM tracks WHERE id=?", [mapped_id], |r| {
                    r.get(0)
                })
                .map_err(err)?;
            if existing_isrc
                .as_ref()
                .is_some_and(|isrc| isrc != incoming_isrc)
            {
                return Err("同一音源身份返回了冲突 ISRC；未改动曲库".into());
            }
        }
        let existing = mapped.or(tx.query_row("SELECT id FROM tracks WHERE (?1 IS NOT NULL AND isrc=?1) OR (norm_key=?2 AND abs(duration_ms-?3)<=3000 AND (?1 IS NULL OR isrc IS NULL)) ORDER BY created_at,id LIMIT 1",params![track.isrc,norm,track.duration_ms as i64],|r|r.get::<_,String>(0)).optional().map_err(err)?);
        let is_new = existing.is_none();
        let id = existing.unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
        tx.execute("INSERT INTO tracks(id,title,artist,album,duration_ms,isrc,norm_key,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8) ON CONFLICT(id) DO UPDATE SET album=COALESCE(tracks.album,excluded.album),isrc=COALESCE(tracks.isrc,excluded.isrc),updated_at=excluded.updated_at",params![id,track.title,track.artist,track.album,track.duration_ms as i64,track.isrc,norm,now]).map_err(err)?;
        if track.loved {
            tx.execute("UPDATE tracks SET loved=1 WHERE id=?", [&id])
                .map_err(err)?;
        }
        if let Some(source) = &track.source {
            cache_tx(&tx, &id, source, 1.0, now).map_err(err)?;
        }
        if is_new && !track.artist.is_empty() {
            tx.execute("INSERT INTO entity_affinity(entity_type,entity_key,score,skip_count,updated_at) VALUES ('artist',?1,0.2,0,?2) ON CONFLICT(entity_type,entity_key) DO UPDATE SET score=MIN(entity_affinity.score-entity_affinity.penalty+0.2,5.0)+entity_affinity.penalty,updated_at=excluded.updated_at",params![normalize(&track.artist),now]).map_err(err)?;
        }
        if seen.insert(id.clone()) {
            tx.execute("INSERT INTO playlist_tracks(playlist_id,track_id,position,added_at) VALUES (?1,?2,?3,?4)",params![playlist_id,id,seen.len() as i64-1,now]).map_err(err)?;
        }
    }
    check()?;
    tx.commit().map_err(err)?;
    Ok(ImportSummary {
        playlist_id,
        tracks: seen.len(),
    })
}
fn cache_tx(
    db: &rusqlite::Connection,
    id: &str,
    source: &Source,
    score: f64,
    now: i64,
) -> rusqlite::Result<()> {
    let source_id = if source.provider == "local" {
        source.source_id.clone()
    } else {
        crate::sources::import::page_source(&source.source_id)
            .map_err(|_| rusqlite::Error::InvalidQuery)?
            .source_id
    };
    db.execute("INSERT INTO track_sources(track_id,provider,source_id,quality_score,match_score,last_verified) VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(track_id,provider,source_id) DO UPDATE SET match_score=excluded.match_score,last_verified=excluded.last_verified",params![id,source.provider,source_id,if source.provider=="local" {100} else {50},score,now])?;
    db.execute("UPDATE tracks SET match_status='matched' WHERE id=?", [id])?;
    Ok(())
}
pub fn cache_checked(
    path: &Path,
    id: &str,
    source: &Source,
    score: f64,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    check()?;
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    cache_tx(
        &tx,
        id,
        source,
        score,
        crate::auth::spotify::unix_time() as i64,
    )
    .map_err(err)?;
    check()?;
    tx.commit().map_err(err)
}
#[derive(Debug, Clone)]
pub struct CachedSource {
    pub id: i64,
    pub source: Source,
}
pub fn sources(path: &Path, id: &str) -> Result<Vec<CachedSource>, String> {
    let db = super::open(path)?;
    let mut query=db.prepare("SELECT id,provider,source_id FROM track_sources WHERE track_id=? ORDER BY CASE provider WHEN 'local' THEN 0 WHEN 'opensubsonic' THEN 1 WHEN 'http' THEN 2 ELSE 3 END,fail_count,quality_score DESC,match_score DESC,id").map_err(err)?;
    let rows = query
        .query_map([id], |r| {
            Ok(CachedSource {
                id: r.get(0)?,
                source: Source {
                    provider: r.get(1)?,
                    source_id: r.get(2)?,
                },
            })
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}
pub fn failed(path: &Path, track: &str, source: i64) -> Result<(), String> {
    super::open(path)?
        .execute(
            "UPDATE track_sources SET fail_count=MIN(fail_count+1,1000) WHERE id=? AND track_id=?",
            params![source, track],
        )
        .map_err(err)?;
    Ok(())
}
pub fn set_loved(path: &Path, id: &str, loved: bool) -> Result<(), String> {
    super::open(path)?
        .execute(
            "UPDATE tracks SET loved=?,updated_at=? WHERE id=?",
            params![loved, crate::auth::spotify::unix_time() as i64, id],
        )
        .map_err(err)?;
    Ok(())
}
pub fn set_loved_many(path: &Path, ids: &[String], loved: bool) -> Result<usize, String> {
    if ids.is_empty() {
        return Ok(0);
    }
    if ids.len() > 2_000 || ids.iter().any(|id| id.is_empty() || id.len() > 256) {
        return Err("批量操作最多选择 2,000 首曲目".into());
    }
    let mut unique = HashSet::with_capacity(ids.len());
    for id in ids {
        if !unique.insert(id) {
            return Err("批量操作不能包含重复曲目".into());
        }
    }
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    let now = crate::auth::spotify::unix_time() as i64;
    let mut changed = 0;
    for id in ids {
        let count = tx
            .execute(
                "UPDATE tracks SET loved=?,updated_at=? WHERE id=?",
                params![loved, now, id],
            )
            .map_err(err)?;
        if count != 1 {
            return Err("曲目已不存在，请刷新后重试；曲库未改动".into());
        }
        changed += count;
    }
    tx.commit().map_err(err)?;
    Ok(changed)
}
pub fn unmatched(path: &Path) -> Result<Vec<String>, String> {
    let db = super::open(path)?;
    let mut query=db.prepare("SELECT id FROM tracks WHERE match_status='unmatched' AND dislike_level<2 ORDER BY created_at,id LIMIT 2000").map_err(err)?;
    let rows = query
        .query_map([], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}
pub fn mark_failed_checked(
    path: &Path,
    id: &str,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    check()?;
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    tx.execute("UPDATE tracks SET match_status='failed' WHERE id=? AND NOT EXISTS(SELECT 1 FROM track_sources WHERE track_id=?)",[id,id]).map_err(err)?;
    check()?;
    tx.commit().map_err(err)
}
pub fn err(e: rusqlite::Error) -> String {
    format!("曲库操作失败：{e}")
}
/// Manual search results join the logical library before playing so their
/// listening feedback and likes have the same identity as imported tracks.
pub fn adopt_candidate(
    path: &Path,
    candidate: &crate::sources::ytdlp::TrackCandidate,
) -> Result<Track, String> {
    let source = crate::sources::import::page_source(
        candidate
            .webpage_url
            .as_deref()
            .ok_or("点播曲目缺少原始视频页")?,
    )?;
    let mut metadata = crate::sources::import::ImportTrack {
        loved: false,
        title: candidate.title.clone(),
        artist: candidate
            .artist
            .clone()
            .unwrap_or_else(|| "未知艺人".into()),
        album: candidate.album.clone(),
        duration_ms: candidate.duration_ms.unwrap_or(0),
        isrc: None,
        source: Some(source.clone()),
    };
    crate::sources::import::validate_track(&mut metadata)?;
    let db = super::open(path)?;
    let existing=db.query_row("SELECT track_id FROM track_sources WHERE provider=?1 AND source_id=?2 ORDER BY id LIMIT 1",params![source.provider,source.source_id],|r|r.get::<_,String>(0)).optional().map_err(err)?;
    let id = if let Some(id) = existing {
        id
    } else {
        let row = crate::recs::Candidate {
            id: String::new(),
            title: metadata.title,
            artist: metadata.artist,
            album: metadata.album,
            duration_ms: metadata.duration_ms,
            isrc: None,
            recording_mbid: None,
            artist_mbid: None,
            tags: vec![],
            bucket: crate::recs::Bucket::Explore,
            relevance: 0.5,
            loved: false,
            completed: 0,
            loops: 0,
            skips: 0,
            affinity: 0.0,
            disliked: false,
        };
        super::recs::cache_candidates(path, &[row], crate::auth::spotify::unix_time() as i64)?
            .into_iter()
            .next()
            .map(|(id, _, _)| id)
            .ok_or("点播元数据无效")?
    };
    cache_checked(path, &id, &source, 1.0, &|| Ok(()))?;
    get(path, &id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::import::ImportTrack;
    fn batch() -> ImportBatch {
        ImportBatch {
            name: "歌单".into(),
            platform: "csv".into(),
            origin_id: Some("test".into()),
            tracks: vec![ImportTrack {
                loved: false,
                title: "Song".into(),
                artist: "Artist".into(),
                album: None,
                duration_ms: 180000,
                isrc: Some("USAAA1234567".into()),
                source: None,
            }],
        }
    }
    #[test]
    fn recent_list_is_distinct_ordered_read_only_and_exports_the_same_scope() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let mut list = batch();
        list.tracks = ["First", "Second", "Tied", "Unplayed", "Hidden"]
            .into_iter()
            .map(|title| ImportTrack {
                title: title.into(),
                isrc: None,
                ..batch().tracks.remove(0)
            })
            .collect();
        persist(&path, list).unwrap();
        let tracks = read(&path, None).unwrap().tracks;
        let id = |title: &str| {
            tracks
                .iter()
                .find(|track| track.title == title)
                .unwrap()
                .id
                .clone()
        };
        let db = super::super::open(&path).unwrap();
        for (title, started, played, reason) in [
            ("First", 10, 1000, "manual_skip"),
            ("Second", 20, 45000, "completed"),
            ("First", 30, 500, "playing"), // interrupted durable checkpoint
            ("Tied", 30, 900, "seek_skip"), // stable event-ID tiebreaker
            ("First", 5, 700, "playing"),  // restored late, older listening
            ("Unplayed", 50, 0, "error"),
            ("Second", 60, 0, "seek_skip"), // must not move Second to the top
            ("Hidden", 70, 1000, "manual_ban"),
        ] {
            db.execute("INSERT INTO play_events(track_id,started_at,played_ms,duration_ms,end_reason,is_looped,source_origin) VALUES (?1,?2,?3,180000,?4,0,'manual')", params![id(title),started,played,reason]).unwrap();
        }
        db.execute(
            "UPDATE tracks SET dislike_level=2 WHERE id=?",
            [id("Hidden")],
        )
        .unwrap();
        let before: serde_json::Value =
            serde_json::from_slice(&super::super::portability::snapshot(&path).unwrap()).unwrap();
        let recent = read(&path, Some("recent")).unwrap();
        assert_eq!(
            recent
                .tracks
                .iter()
                .map(|track| track.title.as_str())
                .collect::<Vec<_>>(),
            ["Tied", "First", "Second"]
        );
        assert_eq!(recent.playlists.len(), 1);
        for format in ["csv", "m3u8"] {
            let bytes =
                super::super::portability::export_list(&path, Some("recent"), format).unwrap();
            let file = dir.path().join(format!("recent.{format}"));
            std::fs::write(&file, bytes).unwrap();
            let parsed = crate::sources::import::parse_file(&file).unwrap();
            assert_eq!(
                parsed
                    .tracks
                    .iter()
                    .map(|track| track.title.as_str())
                    .collect::<Vec<_>>(),
                ["Tied", "First", "Second"]
            );
        }
        let after: serde_json::Value =
            serde_json::from_slice(&super::super::portability::snapshot(&path).unwrap()).unwrap();
        // Snapshot creation time can cross a second while exporting. Compare
        // every metadata table; that timestamp does not describe a DB write.
        assert_eq!(after["tables"], before["tables"]);
    }
    #[test]
    fn recent_history_bounds_distinct_tracks_after_ordering() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let db = super::super::open(&path).unwrap();
        db.execute_batch("WITH RECURSIVE sequence(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM sequence WHERE n<2001) INSERT INTO tracks(id,title,artist,norm_key,created_at,updated_at) SELECT 'recent-'||n,'Original '||n,'Melo Studio','melo::'||n,1,1 FROM sequence;
            INSERT INTO play_events(track_id,started_at,played_ms,duration_ms,end_reason,source_origin) SELECT id,CAST(substr(id,8) AS INTEGER),500,45000,'playing','manual' FROM tracks;
            INSERT INTO play_events(track_id,started_at,played_ms,duration_ms,end_reason,source_origin) SELECT id,0,100,45000,'playing','manual' FROM tracks;").unwrap();
        let recent = read(&path, Some("recent")).unwrap();
        assert_eq!(recent.tracks.len(), 2000);
        assert_eq!(recent.tracks[0].title, "Original 2001");
        assert_eq!(recent.tracks[1999].title, "Original 2");
    }
    #[test]
    fn speed_dial_order_survives_reopen_and_invalid_updates_roll_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        for id in ["one", "two", "three"] {
            let mut list = batch();
            list.origin_id = Some(id.into());
            persist(&path, list).unwrap();
        }
        let ids = vec!["csv:two".into(), "csv:one".into()];
        set_pinned(&path, &ids).unwrap();
        let pinned = || {
            playlists(&path)
                .unwrap()
                .into_iter()
                .filter(|p| p.pinned)
                .map(|p| p.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(pinned(), ids);
        assert!(set_pinned(&path, &["csv:three".into(), "missing".into()]).is_err());
        assert!(set_pinned(&path, &["csv:one".into(), "csv:one".into()]).is_err());
        assert!(set_pinned(&path, &vec!["csv:one".into(); 9]).is_err());
        assert_eq!(pinned(), ids);
        set_pinned(&path, &["csv:one".into(), "csv:two".into()]).unwrap();
        assert_eq!(pinned(), vec!["csv:one", "csv:two"]);
        let mut resync = batch();
        resync.origin_id = Some("two".into());
        persist(&path, resync).unwrap();
        assert_eq!(pinned(), vec!["csv:one", "csv:two"]);
        set_pinned(&path, &[]).unwrap();
        assert!(pinned().is_empty());
        assert_eq!(read(&path, None).unwrap().tracks.len(), 1);
    }
    #[test]
    fn search_playback_adopts_canonical_identity_without_overwriting_user_choices() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let mut candidate = crate::sources::ytdlp::TrackCandidate {
            id: Some("video".into()),
            title: "Song".into(),
            artist: Some("Artist".into()),
            album: None,
            duration_ms: Some(180000),
            webpage_url: Some("https://www.bilibili.com/video/BVtest?p=2&tracking=discard".into()),
        };
        let track = adopt_candidate(&path, &candidate).unwrap();
        set_loved(&path, &track.id, true).unwrap();
        let again = adopt_candidate(&path, &candidate).unwrap();
        assert_eq!(again.id, track.id);
        assert!(again.loved);
        assert_eq!(
            sources(&path, &track.id).unwrap()[0].source.source_id,
            "https://www.bilibili.com/video/BVtest?p=2"
        );
        candidate.webpage_url = Some("https://cdn.test/audio?signature=do-not-persist".into());
        assert!(adopt_candidate(&path, &candidate).is_err());
        assert_eq!(read(&path, None).unwrap().tracks.len(), 1);
    }
    #[test]
    fn batch_love_is_atomic_and_rejects_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let mut first = batch();
        first.origin_id = Some("first".into());
        persist(&path, first).unwrap();
        let mut second = batch();
        second.origin_id = Some("second".into());
        second.tracks[0].title = "Second song".into();
        second.tracks[0].isrc = None;
        second.tracks[0].duration_ms = 190000;
        persist(&path, second).unwrap();
        let ids = read(&path, None)
            .unwrap()
            .tracks
            .into_iter()
            .map(|t| t.id)
            .collect::<Vec<_>>();
        assert_eq!(set_loved_many(&path, &ids, true).unwrap(), 2);
        assert!(read(&path, None).unwrap().tracks.iter().all(|t| t.loved));
        assert!(set_loved_many(&path, &[ids[0].clone(), ids[0].clone()], false).is_err());
        assert!(read(&path, None).unwrap().tracks.iter().all(|t| t.loved));
        assert!(set_loved_many(&path, &[ids[0].clone(), "missing".into()], false).is_err());
        assert!(read(&path, None).unwrap().tracks.iter().all(|t| t.loved));
        let db = super::super::open(&path).unwrap();
        db.execute_batch("CREATE TRIGGER reject_batch BEFORE UPDATE ON tracks WHEN NEW.title='Second song' BEGIN SELECT RAISE(ABORT,'synthetic write failure'); END;").unwrap();
        assert!(set_loved_many(&path, &ids, false).is_err());
        assert!(read(&path, None).unwrap().tracks.iter().all(|t| t.loved));
        db.execute_batch("DROP TRIGGER reject_batch").unwrap();
        assert_eq!(set_loved_many(&path, &ids, false).unwrap(), 2);
        assert!(read(&path, None).unwrap().tracks.iter().all(|t| !t.loved));
        assert!(set_loved_many(&path, &vec![ids[0].clone(); 2001], true).is_err());
        assert!(set_loved_many(&path, &[String::new()], true).is_err());
    }
    #[test]
    fn thousand_track_metadata_import_commits_under_three_seconds_and_keeps_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let mut csv = "Title,Artist,DurationMs\n".to_string();
        for i in 0..1000 {
            csv.push_str(&format!("Song {i},Artist {},180000\n", i % 20));
        }
        let start = std::time::Instant::now();
        let tracks = crate::sources::import::parse_csv(&csv).unwrap();
        let summary = persist(
            &path,
            ImportBatch {
                name: "1000 tracks".into(),
                platform: "csv".into(),
                origin_id: None,
                tracks,
            },
        )
        .unwrap();
        let elapsed = start.elapsed();
        println!("1000-track CSV metadata parse+commit: {elapsed:?}");
        assert!(elapsed.as_secs_f64() < 3.0);
        let rows = read(&path, Some(&summary.playlist_id)).unwrap().tracks;
        assert_eq!(rows.len(), 1000);
        assert_eq!(rows[999].title, "Song 999");
        assert!(sources(&path, &rows[0].id).unwrap().is_empty());
    }

    #[test]
    fn atomic_import_reopen_dedupe_and_affinity_are_idempotent_and_preserve_choices() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let start = std::time::Instant::now();
        let summary = persist(&path, batch()).unwrap();
        assert!(start.elapsed().as_secs_f64() < 3.0);
        let list = read(&path, Some(&summary.playlist_id)).unwrap();
        let id = &list.tracks[0].id;
        set_loved(&path, id, true).unwrap();
        let db = super::super::open(&path).unwrap();
        db.execute("UPDATE tracks SET dislike_level=2 WHERE id=?", [id])
            .unwrap();
        persist(&path, batch()).unwrap();
        assert_eq!(read(&path, None).unwrap().tracks.len(), 1);
        assert!(get(&path, id).unwrap().loved);
        assert_eq!(
            db.query_row("SELECT score FROM entity_affinity", [], |r| r
                .get::<_, f64>(0))
                .unwrap(),
            0.2
        );
        assert_eq!(
            db.query_row("SELECT dislike_level FROM tracks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        db.execute_batch("CREATE TRIGGER reject_new BEFORE INSERT ON tracks WHEN NEW.title='reject' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
        let mut bad = batch();
        bad.tracks[0].title = "reject".into();
        bad.tracks[0].isrc = None;
        assert!(persist(&path, bad).is_err());
        assert_eq!(
            read(&path, Some(&summary.playlist_id))
                .unwrap()
                .tracks
                .len(),
            1
        );
        let mut invalid = batch();
        invalid.tracks[0].isrc = Some("bad".into());
        assert!(persist(&path, invalid).is_err());
    }
}
