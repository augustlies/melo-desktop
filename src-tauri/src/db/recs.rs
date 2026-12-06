use super::library::err;
use crate::{
    recs::{reranker::Identity, Bucket, Candidate},
    sources::matcher::normalize,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub const DAY: i64 = 86400;
pub const FOREVER: i64 = 9_999_999_999;
pub struct Snapshot {
    pub candidates: Vec<Candidate>,
    pub blocked: HashSet<Identity>,
}

fn candidates(db: &Connection, now: i64) -> Result<Vec<Candidate>, String> {
    let affinity: HashMap<(String, String), f64> = db
        .prepare("SELECT entity_type,entity_key,score,penalty,penalty_updated FROM entity_affinity")
        .map_err(err)?
        .query_map([], |r| {
            let score: f64 = r.get(2)?;
            let penalty: f64 = r.get(3)?;
            let updated: i64 = r.get(4)?;
            Ok((
                (r.get(0)?, r.get(1)?),
                score - penalty + decay(penalty, now - updated),
            ))
        })
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    let mut tags = HashMap::<String, Vec<String>>::new();
    for row in db
        .prepare("SELECT track_id,tag FROM track_tags ORDER BY tag")
        .map_err(err)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(err)?
    {
        let (id, tag) = row.map_err(err)?;
        tags.entry(id).or_default().push(tag);
    }
    let mut statement=db.prepare("SELECT t.id,t.title,t.artist,t.album,t.duration_ms,t.isrc,t.recording_mbid,t.artist_mbid,t.loved,t.dislike_level,COALESCE(e.completions,0),COALESCE(e.loops,0),COALESCE(e.skips,0),COALESCE(e.plays,0) FROM tracks t LEFT JOIN (SELECT track_id, SUM(end_reason='completed' AND played_ms>=duration_ms*0.8 AND duration_ms>0) completions,SUM(is_looped) loops,SUM(end_reason='manual_skip' AND played_ms>=2000 AND played_ms<30000) skips,COUNT(*) plays FROM play_events GROUP BY track_id) e ON e.track_id=t.id ORDER BY t.loved DESC,t.created_at,t.id LIMIT 5000").map_err(err)?;
    let rows = statement
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let artist: String = r.get(2)?;
            let loved: bool = r.get(8)?;
            let completed: u32 = r.get(10)?;
            let c = Candidate {
                id: id.clone(),
                title: r.get(1)?,
                artist: artist.clone(),
                album: r.get(3)?,
                duration_ms: r.get::<_, i64>(4)?.max(0) as u64,
                isrc: r.get(5)?,
                recording_mbid: r.get(6)?,
                artist_mbid: r.get(7)?,
                tags: tags.get(&id).cloned().unwrap_or_default(),
                bucket: if loved || completed > 0 || r.get::<_, i64>(13)? > 0 {
                    Bucket::Safe
                } else {
                    Bucket::Explore
                },
                relevance: 0.5,
                loved,
                completed,
                loops: r.get(11)?,
                skips: r.get(12)?,
                affinity: affinity
                    .get(&("artist".into(), crate::recs::primary_artist(&artist)))
                    .copied()
                    .unwrap_or(0.0)
                    + tags
                        .get(&id)
                        .map(|tags| {
                            tags.iter()
                                .map(|tag| {
                                    affinity
                                        .get(&("tag".into(), tag.clone()))
                                        .copied()
                                        .unwrap_or(0.0)
                                })
                                .sum::<f64>()
                                / tags.len().max(1) as f64
                        })
                        .unwrap_or(0.0),
                disliked: r.get::<_, i64>(9)? >= 2,
            };
            Ok(c)
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}

pub fn decay(score: f64, elapsed_seconds: i64) -> f64 {
    if score < 0.0 {
        score * 2_f64.powf(-(elapsed_seconds.max(0) as f64) / (30 * DAY) as f64)
    } else {
        score
    }
}
pub fn snapshot(path: &Path, now: i64) -> Result<Snapshot, String> {
    let db = super::open(path)?;
    snapshot_db(&db, now)
}
fn snapshot_db(db: &Connection, now: i64) -> Result<Snapshot, String> {
    let candidates = candidates(db, now)?;
    let mut blocked: HashSet<Identity> = db
        .prepare("SELECT entity_type,entity_key FROM rec_cooldowns WHERE cooldown_until>?1")
        .map_err(err)?
        .query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    // Recompute identities from current metadata too: a later MBID lookup cannot bypass history.
    let mut stmt=db.prepare("SELECT DISTINCT t.id,t.title,t.artist,t.isrc,t.recording_mbid FROM tracks t LEFT JOIN play_events e ON e.track_id=t.id WHERE t.dislike_level>=2 OR (e.played_ms>=30000 AND e.started_at>?1)").map_err(err)?;
    for row in stmt
        .query_map([now - 14 * DAY], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(err)?
    {
        let (id, title, artist, isrc, mbid) = row.map_err(err)?;
        blocked.extend(identity_keys(
            &id,
            &title,
            &artist,
            isrc.as_deref(),
            mbid.as_deref(),
        ));
    }
    Ok(Snapshot {
        candidates,
        blocked,
    })
}
fn identity_keys(
    id: &str,
    title: &str,
    artist: &str,
    isrc: Option<&str>,
    mbid: Option<&str>,
) -> Vec<Identity> {
    let mut keys = vec![
        ("track".into(), id.into()),
        (
            "norm_key".into(),
            format!("{}::{}", normalize(artist), normalize(title)),
        ),
    ];
    keys.push((
        "fingerprint".into(),
        crate::recs::cooling_fingerprint(artist, title),
    ));
    if let Some(s) = isrc {
        keys.push(("isrc".into(), s.to_uppercase()));
    }
    if let Some(s) = mbid {
        keys.push(("recording_mbid".into(), s.to_lowercase()));
    }
    keys
}
fn cooldown(db: &Connection, keys: &[Identity], reason: &str, until: i64) -> Result<(), String> {
    for (kind, key) in keys {
        db.execute("INSERT INTO rec_cooldowns(entity_type,entity_key,reason,cooldown_until) VALUES (?1,?2,?3,?4) ON CONFLICT(entity_type,entity_key) DO UPDATE SET reason=CASE WHEN excluded.cooldown_until>=rec_cooldowns.cooldown_until THEN excluded.reason ELSE rec_cooldowns.reason END,cooldown_until=MAX(rec_cooldowns.cooldown_until,excluded.cooldown_until)",params![kind,key,reason,until]).map_err(err)?;
    }
    Ok(())
}
#[derive(Clone, Debug)]
pub struct Feedback {
    pub session_id: String,
    pub track_id: String,
    pub started_at: i64,
    pub played_ms: u64,
    pub duration_ms: u64,
    pub end_reason: String,
    pub origin: String,
    pub is_looped: bool,
}
pub fn record(path: &Path, feedback: &Feedback, now: i64) -> Result<(), String> {
    if ![
        "completed",
        "manual_skip",
        "seek_skip",
        "manual_ban",
        "error",
        "stopped",
    ]
    .contains(&feedback.end_reason.as_str())
        || !["manual", "playlist", "rec_safe", "rec_explore", "llm_dj"]
            .contains(&feedback.origin.as_str())
        || feedback.session_id.len() > 128
    {
        return Err("播放记录无效".into());
    }
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    let (title, artist, isrc, mbid) = tx
        .query_row(
            "SELECT title,artist,isrc,recording_mbid FROM tracks WHERE id=?",
            [&feedback.track_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .map_err(err)?;
    let inserted=tx.execute("INSERT INTO play_events(track_id,started_at,played_ms,duration_ms,end_reason,is_looped,source_origin,session_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(session_id) WHERE session_id IS NOT NULL DO UPDATE SET played_ms=excluded.played_ms,duration_ms=excluded.duration_ms,end_reason=excluded.end_reason,is_looped=excluded.is_looped WHERE play_events.end_reason='playing'",params![feedback.track_id,feedback.started_at,feedback.played_ms.min(86_400_000) as i64,feedback.duration_ms.min(86_400_000) as i64,feedback.end_reason,feedback.is_looped,feedback.origin,feedback.session_id]).map_err(err)?;
    if inserted == 0 {
        return Ok(());
    }
    let keys = identity_keys(
        &feedback.track_id,
        &title,
        &artist,
        isrc.as_deref(),
        mbid.as_deref(),
    );
    if feedback.played_ms >= 30000 {
        cooldown(&tx, &keys, "played", now + 14 * DAY)?;
    }
    if feedback.end_reason == "manual_ban" {
        ban_tx(&tx, &feedback.track_id, &keys, now)?;
    } else if feedback.end_reason == "manual_skip" && (2000..30000).contains(&feedback.played_ms) {
        let skips:i64=tx.query_row("SELECT COUNT(*) FROM play_events WHERE track_id=? AND end_reason='manual_skip' AND played_ms>=2000 AND played_ms<30000",[&feedback.track_id],|r|r.get(0)).map_err(err)?;
        tx.execute(
            "UPDATE tracks SET dislike_level=MAX(dislike_level,?1),updated_at=?2 WHERE id=?3",
            params![if skips >= 2 { 2 } else { 1 }, now, feedback.track_id],
        )
        .map_err(err)?;
        cooldown(
            &tx,
            &keys,
            if skips >= 2 { "manual_ban" } else { "skipped" },
            if skips >= 2 { FOREVER } else { now + 60 * DAY },
        )?;
        penalize(
            &tx,
            "artist",
            &crate::recs::primary_artist(&artist),
            -0.35,
            now,
        )?;
        let tags = tx
            .prepare("SELECT tag FROM track_tags WHERE track_id=?")
            .map_err(err)?
            .query_map([&feedback.track_id], |r| r.get::<_, String>(0))
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        for tag in tags {
            penalize(&tx, "tag", &tag, -0.15, now)?;
        }
    }
    tx.commit().map_err(err)
}
/// Durable checkpoints make 30-second plays visible to recommendations before track end.
pub fn checkpoint(path: &Path, feedback: &Feedback) -> Result<(), String> {
    let db = super::open(path)?;
    db.execute("INSERT INTO play_events(track_id,started_at,played_ms,duration_ms,end_reason,is_looped,source_origin,session_id) VALUES (?1,?2,?3,?4,'playing',0,?5,?6) ON CONFLICT(session_id) WHERE session_id IS NOT NULL DO UPDATE SET played_ms=excluded.played_ms,duration_ms=excluded.duration_ms WHERE play_events.end_reason='playing'",params![feedback.track_id,feedback.started_at,feedback.played_ms.min(86_400_000) as i64,feedback.duration_ms.min(86_400_000) as i64,feedback.origin,feedback.session_id]).map_err(err)?;
    Ok(())
}
fn penalize(db: &Connection, kind: &str, key: &str, delta: f64, now: i64) -> Result<(), String> {
    let previous=db.query_row("SELECT score,penalty,penalty_updated FROM entity_affinity WHERE entity_type=? AND entity_key=?",params![kind,key],|r|Ok((r.get::<_,f64>(0)?,r.get::<_,f64>(1)?,r.get::<_,i64>(2)?))).optional().map_err(err)?;
    let (base, penalty) = previous
        .map(|(score, p, t)| (score - p, decay(p, now - t)))
        .unwrap_or((0.0, 0.0));
    let penalty = (penalty + delta).max(-5.0);
    db.execute("INSERT INTO entity_affinity(entity_type,entity_key,score,skip_count,updated_at,penalty,penalty_updated) VALUES (?1,?2,?3,1,?4,?5,?4) ON CONFLICT(entity_type,entity_key) DO UPDATE SET score=excluded.score,skip_count=entity_affinity.skip_count+1,updated_at=excluded.updated_at,penalty=excluded.penalty,penalty_updated=excluded.penalty_updated",params![kind,key,base+penalty,now,penalty]).map_err(err)?;
    Ok(())
}
fn ban_tx(db: &Connection, id: &str, keys: &[Identity], now: i64) -> Result<(), String> {
    db.execute(
        "UPDATE tracks SET dislike_level=2,updated_at=? WHERE id=?",
        params![now, id],
    )
    .map_err(err)?;
    cooldown(db, keys, "manual_ban", FOREVER)
}
pub fn ban(path: &Path, id: &str, now: i64) -> Result<(), String> {
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    let (title, artist, isrc, mbid) = tx
        .query_row(
            "SELECT title,artist,isrc,recording_mbid FROM tracks WHERE id=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .map_err(err)?;
    ban_tx(
        &tx,
        id,
        &identity_keys(id, &title, &artist, isrc.as_deref(), mbid.as_deref()),
        now,
    )?;
    tx.commit().map_err(err)
}
pub fn finalize(
    path: &Path,
    overrides: &[(String, Bucket, f64)],
    dj: Option<&HashSet<String>>,
    now: i64,
    check: impl Fn() -> Result<(), String>,
) -> Result<Vec<Candidate>, String> {
    let mut db = super::open(path)?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let mut state = snapshot_db(&tx, now)?;
    let mut weights = HashMap::new();
    for (id, bucket, score) in overrides {
        weights
            .entry(id)
            .and_modify(|value: &mut (Bucket, f64)| {
                if value.0 == Bucket::Explore && *bucket == Bucket::Safe {
                    *value = (*bucket, *score);
                } else if value.0 == *bucket {
                    value.1 = value.1.max(*score);
                }
            })
            .or_insert((*bucket, *score));
    }
    for c in &mut state.candidates {
        if let Some((bucket, score)) = weights.get(&c.id) {
            c.bucket = *bucket;
            c.relevance = *score;
        }
    }
    if let Some(ids) = dj {
        state
            .candidates
            .retain(|c| c.bucket == Bucket::Safe || ids.contains(&c.id));
    }
    let out = crate::recs::reranker::weave(state.candidates, &state.blocked);
    check()?;
    for c in &out {
        cooldown(&tx, &c.keys(), "exposed", now + 7 * DAY)?;
    }
    tx.commit().map_err(err)?;
    Ok(out)
}
/// Recall metadata contains no playable URLs. Preserve all existing user feedback.
pub fn cache_candidates(
    path: &Path,
    rows: &[Candidate],
    now: i64,
) -> Result<Vec<(String, Bucket, f64)>, String> {
    if rows.len() > 1000 {
        return Err("候选曲目过多".into());
    }
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    let mut ids = Vec::new();
    for c in rows {
        if c.title.trim().is_empty()
            || c.artist.trim().is_empty()
            || c.title.len() > 2048
            || c.artist.len() > 2048
            || c.duration_ms > 86_400_000
        {
            continue;
        }
        let norm = c.norm();
        let existing=tx.query_row("SELECT id FROM tracks WHERE (?1 IS NOT NULL AND recording_mbid=?1) OR (?2 IS NOT NULL AND isrc=?2) OR (norm_key=?3 AND (?2 IS NULL OR isrc IS NULL OR isrc=?2) AND (?1 IS NULL OR recording_mbid IS NULL OR recording_mbid=?1) AND (duration_ms=0 OR ?4=0 OR ABS(duration_ms-?4)<=3000)) ORDER BY created_at,id LIMIT 1",params![c.recording_mbid,c.isrc,norm,c.duration_ms as i64],|r|r.get::<_,String>(0)).optional().map_err(err)?;
        let id = existing.unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
        tx.execute("INSERT INTO tracks(id,title,artist,album,duration_ms,isrc,recording_mbid,artist_mbid,norm_key,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10) ON CONFLICT(id) DO UPDATE SET recording_mbid=COALESCE(tracks.recording_mbid,excluded.recording_mbid),artist_mbid=COALESCE(tracks.artist_mbid,excluded.artist_mbid),duration_ms=CASE WHEN tracks.duration_ms=0 THEN excluded.duration_ms ELSE tracks.duration_ms END,updated_at=excluded.updated_at",params![id,c.title,c.artist,c.album,c.duration_ms as i64,c.isrc,c.recording_mbid,c.artist_mbid,norm,now]).map_err(err)?;
        for tag in c.tags.iter().take(20) {
            if tag.len() <= 128 {
                tx.execute(
                    "INSERT OR IGNORE INTO track_tags VALUES (?1,?2)",
                    params![id, normalize(tag)],
                )
                .map_err(err)?;
            }
        }
        ids.push((id, c.bucket, c.relevance));
    }
    tx.commit().map_err(err)?;
    Ok(ids)
}
pub fn set_mapping(path: &Path, id: &str, recording: &str, artist: &str) -> Result<(), String> {
    if !crate::recs::valid_mbid(recording) || !crate::recs::valid_mbid(artist) {
        return Err("MusicBrainz ID 无效".into());
    }
    super::open(path)?.execute("UPDATE tracks SET recording_mbid=COALESCE(recording_mbid,?1),artist_mbid=COALESCE(artist_mbid,?2) WHERE id=?3",params![recording,artist,id]).map_err(err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recs::reranker::eligible;
    const NOW: i64 = 2_000_000_000;
    fn seed(path: &Path) -> Candidate {
        let db = super::super::open(path).unwrap();
        db.execute("INSERT INTO tracks(id,title,artist,duration_ms,isrc,recording_mbid,norm_key,created_at,updated_at) VALUES ('one','Song','Artist',180000,'USAAA1234567','db92a151-1ac2-438b-bc43-b82e149ddd50','artist::song',0,0)",[]).unwrap();
        db.execute("INSERT INTO track_tags VALUES ('one','dream pop')", [])
            .unwrap();
        snapshot(path, NOW).unwrap().candidates.remove(0)
    }
    fn event(session: &str, played_ms: u64, reason: &str) -> Feedback {
        Feedback {
            session_id: session.into(),
            track_id: "one".into(),
            started_at: NOW,
            played_ms,
            duration_ms: 180000,
            end_reason: reason.into(),
            origin: "rec_safe".into(),
            is_looped: false,
        }
    }
    #[test]
    fn played_14_days_exposed_7_days_and_all_three_identity_aliases_are_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let c = seed(&path);
        finalize(&path, &[], None, NOW, || Ok(())).unwrap(); // shortage causes no exposure
        assert!(snapshot(&path, NOW).unwrap().blocked.is_empty());
        let db = super::super::open(&path).unwrap();
        cooldown(&db, &c.keys(), "exposed", NOW + 7 * DAY).unwrap();
        assert!(!eligible(
            &c,
            &snapshot(&path, NOW + 7 * DAY - 1).unwrap().blocked
        ));
        assert!(eligible(
            &c,
            &snapshot(&path, NOW + 7 * DAY).unwrap().blocked
        ));
        record(&path, &event("played", 30000, "manual_skip"), NOW).unwrap();
        let s = snapshot(&path, NOW + 14 * DAY - 1).unwrap();
        for (kind, key) in c.keys() {
            let mut alias = c.clone();
            alias.id = "different".into();
            alias.title = "other".into();
            alias.isrc = None;
            alias.recording_mbid = None;
            match kind.as_str() {
                "track" => alias.id = key,
                "norm_key" | "fingerprint" => {
                    alias.title = c.title.clone();
                    alias.artist = c.artist.clone();
                }
                "isrc" => alias.isrc = Some(key),
                "recording_mbid" => alias.recording_mbid = Some(key),
                _ => unreachable!(),
            }
            assert!(!eligible(&alias, &s.blocked), "alias {kind}");
        }
        assert!(eligible(
            &c,
            &snapshot(&path, NOW + 14 * DAY).unwrap().blocked
        ));
    }
    #[test]
    fn two_early_manual_skips_permanently_ban_and_duplicate_feedback_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        seed(&path);
        let feedback = event("first", 2000, "manual_skip");
        record(&path, &feedback, NOW).unwrap();
        record(&path, &feedback, NOW).unwrap();
        let db = super::super::open(&path).unwrap();
        assert_eq!(
            db.query_row("SELECT dislike_level FROM tracks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM play_events", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            db.query_row(
                "SELECT cooldown_until FROM rec_cooldowns WHERE entity_type='track'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            NOW + 60 * DAY
        );
        assert_eq!(
            db.query_row(
                "SELECT score FROM entity_affinity WHERE entity_type='artist'",
                [],
                |r| r.get::<_, f64>(0)
            )
            .unwrap(),
            -0.35
        );
        assert_eq!(
            db.query_row(
                "SELECT score FROM entity_affinity WHERE entity_type='tag'",
                [],
                |r| r.get::<_, f64>(0)
            )
            .unwrap(),
            -0.15
        );
        assert!((decay(-0.35, 30 * DAY) + 0.175).abs() < 1e-9);
        assert!(snapshot(&path, NOW + 60 * DAY).unwrap().candidates[0].score() < 0.0);
        record(
            &path,
            &event("second", 29999, "manual_skip"),
            NOW + 61 * DAY,
        )
        .unwrap();
        assert_eq!(
            db.query_row("SELECT dislike_level FROM tracks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(
            db.query_row(
                "SELECT cooldown_until FROM rec_cooldowns WHERE entity_type='isrc'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            FOREVER
        );
        assert!(snapshot(&path, NOW + 100 * DAY)
            .unwrap()
            .blocked
            .contains(&("isrc".into(), "USAAA1234567".into())));
    }
    #[test]
    fn accidental_click_seek_error_and_30_second_boundary_do_not_earn_skip_penalty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        seed(&path);
        for (i, ms, reason) in [
            (0, 1999, "manual_skip"),
            (1, 5000, "seek_skip"),
            (2, 5000, "error"),
            (3, 30000, "manual_skip"),
        ] {
            record(&path, &event(&format!("s{i}"), ms, reason), NOW).unwrap();
        }
        let db = super::super::open(&path).unwrap();
        assert_eq!(
            db.query_row("SELECT dislike_level FROM tracks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM entity_affinity", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn queue_commit_persists_exposure_and_cancel_rolls_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        seed(&path);
        let template = snapshot(&path, NOW).unwrap().candidates[0].clone();
        let rows: Vec<_> = (0..60)
            .map(|i| {
                let mut c = template.clone();
                c.id = format!("new{i}");
                c.isrc = None;
                c.recording_mbid = None;
                c.title = format!("Song {i}");
                c.artist = format!("Artist {i}");
                c.bucket = if i < 42 {
                    Bucket::Safe
                } else {
                    Bucket::Explore
                };
                c
            })
            .collect();
        let weights = cache_candidates(&path, &rows, NOW).unwrap();
        assert!(finalize(&path, &weights, None, NOW, || Err("cancelled".into())).is_err());
        assert!(snapshot(&path, NOW).unwrap().blocked.is_empty());
        let out = finalize(&path, &weights, None, NOW, || Ok(())).unwrap();
        assert_eq!(out.len(), 30);
        let reopened = snapshot(&path, NOW + 1).unwrap();
        for c in &out {
            assert!(!eligible(c, &reopened.blocked));
        }
        let second = finalize(&path, &weights, None, NOW + 1, || Ok(())).unwrap();
        assert_eq!(second.len(), 30);
        assert!(second
            .iter()
            .all(|c| !out.iter().any(|first| c.id == first.id)));
    }
    #[test]
    fn recall_cannot_overwrite_preferences_or_turn_metadata_ids_into_audio_sources() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let mut c = seed(&path);
        ban(&path, &c.id, NOW).unwrap();
        c.title = "Song".into();
        c.loved = false;
        cache_candidates(&path, &[c.clone()], NOW + 1).unwrap();
        assert!(crate::db::library::sources(&path, &c.id)
            .unwrap()
            .is_empty());
        assert!(!eligible(&c, &snapshot(&path, NOW + 1).unwrap().blocked));
        assert_eq!(
            super::super::open(&path)
                .unwrap()
                .query_row("SELECT dislike_level FROM tracks", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            2
        );
        let mut different = c.clone();
        different.isrc = None;
        different.recording_mbid = None;
        different.duration_ms = 300000;
        let rows = cache_candidates(&path, &[different.clone()], NOW + 2).unwrap();
        assert_ne!(rows[0].0, c.id);
        different.duration_ms = 180000;
        different.recording_mbid = Some("8f3471b5-7e6a-48da-86a9-c1c07a0f47ae".into());
        let recordings = cache_candidates(&path, &[different], NOW + 3).unwrap();
        assert_ne!(recordings[0].0, c.id);
        assert_ne!(recordings[0].0, rows[0].0);
    }
}

#[cfg(test)]
mod checkpoint_tests {
    use super::*;
    #[test]
    fn unfinished_playback_is_cooling_durable_and_final_feedback_penalizes_exactly_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let db = super::super::open(&path).unwrap();
        db.execute("INSERT INTO tracks(id,title,artist,norm_key,created_at,updated_at) VALUES ('one','Song','Artist','artist::song',0,0)",[]).unwrap();
        let mut feedback = Feedback {
            session_id: "session".into(),
            track_id: "one".into(),
            started_at: 1000,
            played_ms: 30000,
            duration_ms: 180000,
            end_reason: "manual_skip".into(),
            origin: "manual".into(),
            is_looped: false,
        };
        checkpoint(&path, &feedback).unwrap();
        assert!(snapshot(&path, 1031)
            .unwrap()
            .blocked
            .contains(&("track".into(), "one".into())));
        super::super::initialize(&path).unwrap(); // reopen keeps heard time, without inventing a manual skip
        assert_eq!(
            db.query_row("SELECT end_reason FROM play_events", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "playing"
        );
        feedback.session_id = "second".into();
        feedback.played_ms = 4000;
        checkpoint(&path, &feedback).unwrap();
        record(&path, &feedback, 2000).unwrap();
        record(&path, &feedback, 2000).unwrap();
        checkpoint(&path, &feedback).unwrap();
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM play_events", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(
            db.query_row("SELECT dislike_level FROM tracks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            db.query_row(
                "SELECT end_reason FROM play_events WHERE session_id='second'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "manual_skip"
        );
    }
}

#[cfg(test)]
mod affinity_tests {
    use super::*;
    #[test]
    fn negative_feedback_decays_independently_of_positive_cold_start_affinity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let db = crate::db::open(&path).unwrap();
        db.execute("INSERT INTO tracks(id,title,artist,norm_key,created_at,updated_at) VALUES ('one','Song','Artist','artist::song',0,0)",[]).unwrap();
        db.execute("INSERT INTO entity_affinity(entity_type,entity_key,score,updated_at) VALUES ('artist','artist',2.0,1000)",[]).unwrap();
        penalize(&db, "artist", "artist", -0.35, 1000).unwrap();
        assert!((snapshot(&path, 1000).unwrap().candidates[0].affinity - 1.65).abs() < 1e-9);
        assert!(
            (snapshot(&path, 1000 + 30 * DAY).unwrap().candidates[0].affinity - 1.825).abs() < 1e-9
        );
        // Import updates the positive component only, without resetting penalty age.
        db.execute(
            "UPDATE entity_affinity SET score=score+0.2,updated_at=?1",
            [1000 + 15 * DAY],
        )
        .unwrap();
        assert!(
            (snapshot(&path, 1000 + 30 * DAY).unwrap().candidates[0].affinity - 2.025).abs() < 1e-9
        );
    }
}
