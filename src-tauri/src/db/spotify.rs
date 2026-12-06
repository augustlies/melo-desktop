use crate::auth::spotify::{unix_time, MetadataTrack, Snapshot};
use rusqlite::{params, OptionalExtension};
use std::{collections::HashSet, path::Path};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    pub playlists: usize,
    pub tracks: usize,
}

/// Download first, then commit one consistent metadata snapshot. Never erase
/// user likes/bans/history or create Spotify entries as playable audio sources.
pub fn persist(path: &Path, snapshot: Snapshot) -> Result<SyncSummary, String> {
    let mut connection = super::open(path)?;
    let transaction = connection
        .transaction()
        .map_err(|_| "无法开始 Spotify 同步事务")?;
    let now = unix_time() as i64;
    let mut count = 0;
    for list in &snapshot.playlists {
        let playlist_id = format!("spotify:{}", list.external_id);
        transaction.execute("INSERT INTO playlists(id,name,origin_platform,origin_id,created_at,updated_at) VALUES (?1,?2,'spotify',?3,?4,?4) ON CONFLICT(id) DO UPDATE SET name=excluded.name,updated_at=excluded.updated_at", params![playlist_id, list.name, list.external_id, now]).map_err(|_| "无法保存 Spotify 歌单")?;
        transaction
            .execute(
                "DELETE FROM playlist_tracks WHERE playlist_id=?",
                [&playlist_id],
            )
            .map_err(|_| "无法更新 Spotify 歌单")?;
        let mut seen = HashSet::new();
        for track in &list.tracks {
            let id = upsert_track(&transaction, track, list.saved, now)
                .map_err(|_| "无法保存 Spotify 曲目")?;
            if seen.insert(id.clone()) {
                transaction.execute("INSERT INTO playlist_tracks(playlist_id,track_id,position,added_at) VALUES (?1,?2,?3,?4)", params![playlist_id, id, seen.len() as i64 - 1, now]).map_err(|_| "无法保存 Spotify 歌单曲目")?;
                count += 1;
            }
        }
    }
    transaction
        .commit()
        .map_err(|_| "无法提交 Spotify 同步；原曲库已保留")?;
    Ok(SyncSummary {
        playlists: snapshot.playlists.len(),
        tracks: count,
    })
}
fn upsert_track(
    tx: &rusqlite::Transaction<'_>,
    track: &MetadataTrack,
    saved: bool,
    now: i64,
) -> rusqlite::Result<String> {
    let mapped = tx
        .query_row(
            "SELECT track_id FROM external_track_ids WHERE provider='spotify' AND external_id=?",
            [&track.external_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let id = match mapped {
        Some(id) => id,
        None => track
            .isrc
            .as_ref()
            .map(|isrc| {
                tx.query_row(
                    "SELECT id FROM tracks WHERE isrc=? ORDER BY created_at,id LIMIT 1",
                    [isrc],
                    |r| r.get::<_, String>(0),
                )
                .optional()
            })
            .transpose()?
            .flatten()
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string()),
    };
    let existed: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM tracks WHERE id=?)",
        [&id],
        |r| r.get(0),
    )?;
    let norm = format!(
        "{}::{}",
        crate::sources::matcher::normalize(track.artist.trim()),
        crate::sources::matcher::normalize(track.title.trim())
    );
    tx.execute("INSERT INTO tracks(id,title,artist,album,duration_ms,isrc,norm_key,cover_url,loved,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10) ON CONFLICT(id) DO UPDATE SET title=excluded.title,artist=excluded.artist,album=excluded.album,duration_ms=excluded.duration_ms,isrc=COALESCE(excluded.isrc,tracks.isrc),norm_key=excluded.norm_key,cover_url=COALESCE(excluded.cover_url,tracks.cover_url),loved=MAX(tracks.loved,excluded.loved),updated_at=excluded.updated_at", params![id,track.title,track.artist,track.album,track.duration_ms as i64,track.isrc,norm,track.cover_url,saved as i64,now])?;
    tx.execute("INSERT INTO external_track_ids(provider,external_id,track_id) VALUES ('spotify',?1,?2) ON CONFLICT(provider,external_id) DO UPDATE SET track_id=excluded.track_id", params![track.external_id,id])?;
    if !existed && !track.artist.trim().is_empty() {
        tx.execute("INSERT INTO entity_affinity(entity_type,entity_key,score,skip_count,updated_at) VALUES ('artist',?1,0.2,0,?2) ON CONFLICT(entity_type,entity_key) DO UPDATE SET score=MIN(entity_affinity.score-entity_affinity.penalty+0.2,5.0)+entity_affinity.penalty,updated_at=excluded.updated_at", params![crate::sources::matcher::normalize(&track.artist), now])?;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::spotify::MetadataPlaylist;
    fn track(id: &str) -> MetadataTrack {
        MetadataTrack {
            external_id: id.into(),
            title: "歌曲".into(),
            artist: "艺人".into(),
            album: Some("专辑".into()),
            duration_ms: 123456,
            isrc: Some("TEST12345678".into()),
            cover_url: None,
        }
    }
    fn snapshot(tracks: Vec<MetadataTrack>) -> Snapshot {
        Snapshot {
            playlists: vec![MetadataPlaylist {
                external_id: "saved:test".into(),
                name: "喜欢".into(),
                tracks,
                saved: true,
            }],
        }
    }
    #[test]
    fn sync_reopens_idempotently_merges_isrc_and_preserves_user_choices() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        persist(
            &path,
            snapshot(vec![track("one"), track("one"), track("other-edition")]),
        )
        .unwrap();
        let db = super::super::open(&path).unwrap();
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        let id: String = db
            .query_row("SELECT id FROM tracks", [], |r| r.get(0))
            .unwrap();
        db.execute("UPDATE tracks SET dislike_level=2 WHERE id=?", [&id])
            .unwrap();
        drop(db);
        persist(&path, snapshot(vec![track("one")])).unwrap();
        let db = super::super::open(&path).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT isrc,loved,dislike_level,duration_ms FROM tracks",
                [],
                |r| Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?
                ))
            )
            .unwrap(),
            ("TEST12345678".into(), 1, 2, 123456)
        );
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM playlist_tracks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM track_sources", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        drop(db);
        persist(&path, snapshot(vec![])).unwrap();
        let db = super::super::open(&path).unwrap();
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM playlist_tracks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            db.query_row("SELECT loved FROM tracks", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn failure_rolls_back_playlist_and_all_metadata_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        persist(&path, snapshot(vec![track("one")])).unwrap();
        let db = super::super::open(&path).unwrap();
        db.execute_batch("CREATE TRIGGER reject_new_track BEFORE INSERT ON tracks WHEN NEW.title='reject' BEGIN SELECT RAISE(ABORT,'test rollback'); END;").unwrap();
        drop(db);
        let mut other = track("two");
        other.title = "reject".into();
        other.isrc = None;
        assert!(persist(&path, snapshot(vec![other])).is_err());
        let db = super::super::open(&path).unwrap();
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM playlist_tracks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            db.query_row("SELECT title FROM tracks", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "歌曲"
        );
    }
}
