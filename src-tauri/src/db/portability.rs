//! Versioned, offline metadata portability. No vault, filesystem crawling or audio bytes.
use super::library::err;
use rusqlite::{
    params_from_iter,
    types::{Value as SqlValue, ValueRef},
    Connection,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
};

const FORMAT: &str = "melo-library";
const VERSION: u32 = 1;
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_ROWS: usize = 1_000_000;
// Ordered parents before children. Identifiers/columns always come from this list, never JSON.
const TABLES: &[(&str, &str)] = &[
    ("tracks", "id,title,artist,album,duration_ms,isrc,recording_mbid,artist_mbid,norm_key,cover_url,cover_local_png,replaygain_db,loved,dislike_level,match_status,created_at,updated_at"),
    ("playlists", "id,name,description,cover_url,origin_platform,origin_id,is_pinned,pin_order,created_at,updated_at"),
    ("track_sources", "id,track_id,provider,source_id,quality_score,match_score,codec,fail_count,last_verified"),
    ("playlist_tracks", "playlist_id,track_id,position,added_at"),
    ("external_track_ids", "provider,external_id,track_id"),
    ("play_events", "id,track_id,started_at,played_ms,duration_ms,end_reason,is_looped,source_origin,session_id"),
    ("rec_cooldowns", "entity_type,entity_key,reason,cooldown_until"),
    ("entity_affinity", "entity_type,entity_key,score,skip_count,updated_at,penalty,penalty_updated"),
    ("track_tags", "track_id,tag"),
    ("lyrics_cache", "track_id,provider,format,content,translated,fetched_at"),
    ("artwork_palette_cache", "cover_hash,seed_argb,tokens_json,updated_at"),
];
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Backup {
    format: String,
    version: u32,
    schema_version: i64,
    created_at: u64,
    tables: BTreeMap<String, Table>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub tracks: usize,
    pub playlists: usize,
    pub loved: usize,
    pub banned: usize,
    pub history: usize,
    pub sha256: String,
}
impl Backup {
    pub fn summary(&self, bytes: &[u8]) -> Summary {
        use sha2::{Digest, Sha256};
        let tracks = &self.tables["tracks"].rows;
        Summary {
            tracks: tracks.len(),
            playlists: self.tables["playlists"].rows.len(),
            loved: tracks.iter().filter(|r| r[12] == 1).count(),
            banned: tracks.iter().filter(|r| r[13] == 2).count(),
            history: self.tables["play_events"].rows.len(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
        }
    }
}
pub fn snapshot(path: &Path) -> Result<Vec<u8>, String> {
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    validate_data(&tx)?;
    let mut tables = BTreeMap::new();
    for &(name, columns) in TABLES {
        let mut statement = tx
            .prepare(&format!("SELECT {columns} FROM {name} ORDER BY {columns}"))
            .map_err(err)?;
        let count = statement.column_count();
        let rows = statement
            .query_map([], |r| {
                (0..count)
                    .map(|i| {
                        Ok(match r.get_ref(i)? {
                            ValueRef::Null => Value::Null,
                            ValueRef::Integer(v) => Value::from(v),
                            ValueRef::Real(v) => Value::from(v),
                            ValueRef::Text(v) => Value::String(
                                std::str::from_utf8(v)
                                    .map_err(|_| rusqlite::Error::InvalidQuery)?
                                    .into(),
                            ),
                            ValueRef::Blob(_) => return Err(rusqlite::Error::InvalidQuery),
                        })
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        tables.insert(
            name.into(),
            Table {
                columns: columns.split(',').map(str::to_owned).collect(),
                rows,
            },
        );
    }
    let backup = Backup {
        format: FORMAT.into(),
        version: VERSION,
        schema_version: super::SCHEMA_VERSION,
        created_at: crate::auth::spotify::unix_time(),
        tables,
    };
    check_shape(&backup)?;
    let bytes = serde_json::to_vec_pretty(&backup).map_err(|_| "无法序列化曲库备份")?;
    if bytes.len() > MAX_BYTES {
        return Err("完整备份超过 64 MiB；未写出截断文件".into());
    }
    Ok(bytes)
}
fn check_shape(backup: &Backup) -> Result<(), String> {
    if backup.format != FORMAT
        || backup.version != VERSION
        || backup.schema_version != super::SCHEMA_VERSION
    {
        return Err("不支持此备份格式/版本；原曲库未改动".into());
    }
    if backup.tables.len() != TABLES.len() {
        return Err("备份缺少数据表或包含不支持的数据".into());
    }
    let mut total = 0usize;
    for &(name, columns) in TABLES {
        let table = backup.tables.get(name).ok_or("备份缺少数据表")?;
        let expected: Vec<_> = columns.split(',').collect();
        if table.columns != expected {
            return Err("备份列结构不兼容".into());
        }
        total = total.saturating_add(table.rows.len());
        if total > MAX_ROWS {
            return Err("备份超过 1,000,000 条记录".into());
        }
        for row in &table.rows {
            if row.len() != expected.len()
                || row
                    .iter()
                    .any(|v| matches!(v, Value::Array(_) | Value::Object(_) | Value::Bool(_)))
            {
                return Err("备份行结构无效".into());
            }
        }
    }
    Ok(())
}
fn sql_value(value: &Value) -> Result<SqlValue, String> {
    match value {
        Value::Null => Ok(SqlValue::Null),
        Value::String(v) if !v.contains('\0') => Ok(SqlValue::Text(v.clone())),
        Value::Number(v) => {
            if let Some(v) = v.as_i64() {
                Ok(SqlValue::Integer(v))
            } else if v.is_f64() {
                Ok(SqlValue::Real(v.as_f64().ok_or("数值无效")?))
            } else {
                Err("备份整数超出 SQLite 范围".into())
            }
        }
        _ => Err("备份字段无效".into()),
    }
}
fn insert(db: &Connection, backup: &Backup) -> Result<(), String> {
    for &(name, columns) in TABLES {
        let marks = vec!["?"; columns.split(',').count()].join(",");
        let mut statement = db
            .prepare(&format!("INSERT INTO {name} ({columns}) VALUES ({marks})"))
            .map_err(err)?;
        // Check declared types before SQLite's affinity conversions could silently change values.
        let mut info = db
            .prepare(&format!("PRAGMA table_info({name})"))
            .map_err(err)?;
        let types = info
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(1)?,
                    (r.get::<_, String>(2)?, r.get::<_, bool>(3)?),
                ))
            })
            .map_err(err)?
            .collect::<Result<BTreeMap<_, _>, _>>()
            .map_err(err)?;
        for row in &backup.tables[name].rows {
            let values = row.iter().map(sql_value).collect::<Result<Vec<_>, _>>()?;
            for (column, value) in columns.split(',').zip(&values) {
                let (kind, required) = &types[column];
                let valid = match value {
                    SqlValue::Null => !required && column != "id",
                    SqlValue::Text(v) => kind == "TEXT" && v.len() <= 2 * 1024 * 1024,
                    SqlValue::Integer(_) => kind == "INTEGER" || kind == "REAL",
                    SqlValue::Real(v) => kind == "REAL" && v.is_finite(),
                    _ => false,
                };
                if !valid {
                    return Err("备份字段类型不匹配".into());
                }
            }
            statement
                .execute(params_from_iter(values))
                .map_err(|_| "备份含重复身份、缺失关联或无效字段；原曲库未改动")?;
        }
    }
    validate_data(db)
}
fn validate_data(db: &Connection) -> Result<(), String> {
    // Only canonical, durable page identities may enter a restored library.
    let mut query = db
        .prepare("SELECT provider,source_id FROM track_sources")
        .map_err(err)?;
    let rows = query
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(err)?;
    for row in rows {
        let (provider, id) = row.map_err(err)?;
        if provider == "local" {
            let windows = id.as_bytes().get(1) == Some(&b':')
                && id.as_bytes().get(2).is_some_and(|c| b"\\/".contains(c));
            if (!Path::new(&id).is_absolute() && !windows && !id.starts_with("\\\\"))
                || id.contains('\0')
            {
                return Err("备份本地音源路径无效".into());
            }
        } else {
            let source = crate::sources::import::page_source(&id)?;
            if source.provider != provider || source.source_id != id {
                return Err("备份只接受规范平台页，不接受临时/带凭据 URL".into());
            }
        }
    }
    for sql in [
        "SELECT EXISTS(SELECT 1 FROM tracks WHERE duration_ms<0 OR duration_ms>86400000 OR loved NOT IN (0,1) OR dislike_level NOT IN (0,1,2) OR length(title)=0 OR match_status NOT IN ('unmatched','matched','failed'))",
        "SELECT EXISTS(SELECT 1 FROM track_sources WHERE id<=0 OR fail_count<0 OR match_score<0 OR match_score>1)",
        "SELECT EXISTS(SELECT 1 FROM playlists WHERE is_pinned NOT IN (0,1) OR pin_order<0 OR length(name)=0)",
        "SELECT EXISTS(SELECT 1 FROM playlist_tracks WHERE position<0)",
        "SELECT EXISTS(SELECT 1 FROM play_events WHERE id<=0 OR played_ms<0 OR duration_ms<0 OR is_looped NOT IN (0,1))",
        "SELECT EXISTS(SELECT 1 FROM entity_affinity WHERE skip_count<0)",
    ] {
        if db.query_row(sql, [], |r| r.get::<_, bool>(0)).map_err(err)? { return Err("备份数值范围无效".into()); }
    }
    Ok(())
}
pub fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|_| "无法读取备份文件")?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取备份文件")?;
    if bytes.len() > MAX_BYTES {
        return Err("备份文件超过 64 MiB".into());
    }
    Ok(bytes)
}
pub fn inspect(bytes: &[u8]) -> Result<Backup, String> {
    if bytes.len() > MAX_BYTES {
        return Err("备份文件超过 64 MiB".into());
    }
    let backup: Backup =
        serde_json::from_slice(bytes).map_err(|_| "JSON 备份损坏或含不支持字段；原曲库未改动")?;
    check_shape(&backup)?;
    let dir = tempfile::tempdir().map_err(|_| "无法创建备份校验目录")?;
    let mut db = super::open(&dir.path().join("validate.sqlite"))?;
    let tx = db.transaction().map_err(err)?;
    insert(&tx, &backup)?;
    Ok(backup)
}
/// Same-directory atomic replacement; errors never truncate an existing export.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or("请选择绝对文件路径")?;
    if !path.is_absolute() {
        return Err("请选择绝对文件路径".into());
    }
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| "无法创建导出文件")?;
    file.write_all(bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "无法写入导出文件")?;
    file.persist(path).map_err(|_| "无法原子保存文件")?;
    Ok(())
}
const PENDING: &str = "metadata-restore.pending.json";
fn pending(path: &Path) -> Result<std::path::PathBuf, String> {
    Ok(path.parent().ok_or("曲库目录无效")?.join(PENDING))
}
pub fn pending_summary(path: &Path) -> Result<Option<Summary>, String> {
    let file = pending(path)?;
    if !file.exists() {
        return Ok(None);
    }
    let bytes = read_file(&file)?;
    let backup = inspect(&bytes)?;
    Ok(Some(backup.summary(&bytes)))
}
pub fn stage(path: &Path, bytes: &[u8], digest: &str) -> Result<Summary, String> {
    let backup = inspect(bytes)?;
    let summary = backup.summary(bytes);
    if summary.sha256 != digest {
        return Err("备份在检查后发生变化，请重新选择".into());
    }
    write_file(&pending(path)?, bytes)?;
    Ok(summary)
}
pub fn cancel(path: &Path) -> Result<(), String> {
    match fs::remove_file(pending(path)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("无法取消待恢复备份".into()),
    }
}
/// Called only at startup, before engine/history/jobs exist, with the app's exclusive lease.
pub fn apply_pending(path: &Path) -> Result<(), String> {
    let file = pending(path)?;
    if !file.exists() {
        return Ok(());
    }
    let bytes = read_file(&file)?;
    let backup = inspect(&bytes)?;
    if path.exists() {
        let safety = path.with_file_name(format!(
            "metadata-before-restore-{}.json",
            uuid::Uuid::now_v7()
        ));
        write_file(&safety, &snapshot(path)?)?;
    }
    restore(path, &backup)?;
    cancel(path)
}
fn restore(path: &Path, backup: &Backup) -> Result<(), String> {
    check_shape(backup)?;
    let mut db = super::open(path)?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    for &(name, _) in TABLES.iter().rev() {
        tx.execute(&format!("DELETE FROM {name}"), [])
            .map_err(err)?;
    }
    insert(&tx, backup)?;
    tx.commit().map_err(err)
}

type PortableTrack = crate::sources::import::ImportTrack;
/// Generic formats preserve portable metadata; JSON owns full library identities/history.
pub fn export_list(path: &Path, playlist: Option<&str>, format: &str) -> Result<Vec<u8>, String> {
    let mut db = super::open(path)?;
    let tx = db.transaction().map_err(err)?;
    validate_data(&tx)?;
    let (filter, param) = match playlist { Some("loved") => ("WHERE t.loved=1 AND t.dislike_level<2 ORDER BY t.created_at,t.id", None), Some("recent") => (super::library::RECENT_FILTER, None), Some(id) => ("JOIN playlist_tracks pt ON pt.track_id=t.id WHERE pt.playlist_id=? ORDER BY pt.position,t.id", Some(id)), None => ("ORDER BY t.created_at,t.id", None) };
    let mut query = tx.prepare(&format!("SELECT t.id,t.title,t.artist,t.album,t.isrc,t.duration_ms,t.loved FROM tracks t {filter}")).map_err(err)?;
    let read = |r: &rusqlite::Row<'_>| -> rusqlite::Result<(String, PortableTrack)> {
        Ok((
            r.get(0)?,
            PortableTrack {
                title: r.get(1)?,
                artist: r.get(2)?,
                album: r.get(3)?,
                isrc: r.get(4)?,
                duration_ms: r.get::<_, i64>(5)?.max(0) as u64,
                loved: r.get(6)?,
                source: None,
            },
        ))
    };
    let rows = if let Some(id) = param {
        query
            .query_map([id], read)
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
    } else {
        query
            .query_map([], read)
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
    }
    .map_err(err)?;
    let mut tracks = Vec::new();
    for (id, mut track) in rows {
        use rusqlite::OptionalExtension;
        track.source = tx.query_row("SELECT provider,source_id FROM track_sources WHERE track_id=? ORDER BY CASE provider WHEN 'local' THEN 0 ELSE 1 END,fail_count,quality_score DESC,id LIMIT 1", [&id], |r| Ok(crate::sources::import::Source {provider:r.get(0)?,source_id:r.get(1)?})).optional().map_err(err)?;
        tracks.push(track);
    }
    let bytes = match format {
        "csv" => {
            let mut writer = csv::Writer::from_writer(Vec::new());
            writer
                .write_record([
                    "Title",
                    "Artist",
                    "Album",
                    "ISRC",
                    "DurationMs",
                    "Loved",
                    "Source",
                ])
                .map_err(|_| "CSV 导出失败")?;
            for t in tracks {
                writer
                    .write_record([
                        t.title,
                        t.artist,
                        t.album.unwrap_or_default(),
                        t.isrc.unwrap_or_default(),
                        t.duration_ms.to_string(),
                        if t.loved { "1" } else { "0" }.into(),
                        t.source.map(|s| s.source_id).unwrap_or_default(),
                    ])
                    .map_err(|_| "CSV 导出失败")?;
            }
            writer.into_inner().map_err(|_| "CSV 导出失败")?
        }
        "m3u8" => {
            let mut text = String::from("#EXTM3U\n");
            for t in tracks {
                let line = |s: &str| s.replace(['\r', '\n'], " ");
                text.push_str(&format!(
                    "#EXTINF:{:.3},{} - {}\n#MELO-METADATA:{}\n",
                    t.duration_ms as f64 / 1000.,
                    line(&t.artist),
                    line(&t.title),
                    serde_json::to_string(&t).map_err(|_| "M3U8 导出失败")?
                ));
                if let Some(source) = t.source {
                    if source.source_id.contains(['\r', '\n']) || source.source_id.starts_with('#')
                    {
                        return Err("音源路径无法安全表示为 M3U8".into());
                    }
                    text.push_str(&source.source_id);
                    text.push('\n');
                } else {
                    text.push_str("#MELO-NO-SOURCE\n");
                }
            }
            text.into_bytes()
        }
        _ => return Err("导出格式无效".into()),
    };
    if bytes.len() > crate::sources::import::MAX_BYTES {
        return Err("歌单超过 16 MiB；未写出截断文件".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(path: &Path) {
        let db = super::super::open(path).unwrap();
        let local = std::env::temp_dir()
            .join("not-audio-metadata-only.flac")
            .to_string_lossy()
            .into_owned();
        db.execute_batch("INSERT INTO tracks(id,title,artist,album,duration_ms,isrc,recording_mbid,artist_mbid,norm_key,replaygain_db,loved,dislike_level,match_status,created_at,updated_at) VALUES ('a','Song, \"one\"','Artist - One','Album',180123,'USAAA1234567','mbid-recording','mbid-artist','artist::song',-4.5,1,0,'matched',1,2),('b','第二首','艺人',NULL,0,NULL,NULL,NULL,'艺人::第二首',NULL,0,2,'unmatched',3,4),('c','Online','Artist Two','Album',200000,NULL,NULL,NULL,'artist two::online',NULL,1,1,'matched',5,6);
            INSERT INTO playlists VALUES ('list','My playlist','Description',NULL,'local',NULL,1,3,1,2);
            INSERT INTO playlist_tracks VALUES ('list','b',0,10),('list','a',1,11),('list','c',2,12);
            INSERT INTO external_track_ids VALUES ('spotify','metadata-only-id','a');
            INSERT INTO play_events VALUES (7,'a',100,32123,180123,'playing',0,'rec_safe','checkpoint'),(8,'b',50,4321,120000,'manual_skip',0,'manual','ended');
            INSERT INTO rec_cooldowns VALUES ('track','a','played',999999),('track','b','manual_ban',9999999999),('norm_key','artist::song','exposed',777777);
            INSERT INTO entity_affinity VALUES ('artist','artist',-2.8,2,100,-3.0,90),('tag','ambient',0.5,1,70,-0.15,60);
            INSERT INTO track_tags VALUES ('a','ambient'),('b','electronic');
            INSERT INTO lyrics_cache VALUES ('a','local','lrc','[00:00]Lyrics','翻译',50);
            INSERT INTO artwork_palette_cache VALUES ('hash',4278255360,'{\"dark\":\"#00ff00\"}',60);").unwrap();
        db.execute(
            "INSERT INTO track_sources VALUES (42,'a','local',?,100,1,'flac',2,99)",
            [&local],
        )
        .unwrap();
        db.execute_batch("INSERT INTO track_sources VALUES (43,'c','bilibili','https://www.bilibili.com/video/BVfixture?p=2',50,0.9,'aac',1,80)").unwrap();
    }
    fn state(path: &Path) -> BTreeMap<String, Table> {
        serde_json::from_slice::<Backup>(&snapshot(path).unwrap())
            .unwrap()
            .tables
    }
    fn equal(left: BTreeMap<String, Table>, right: BTreeMap<String, Table>) {
        assert_eq!(
            serde_json::to_value(left).unwrap(),
            serde_json::to_value(right).unwrap()
        );
    }
    #[test]
    fn deletes_sqlite_and_restores_every_metadata_table_and_checkpoint_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        fixture(&path);
        // Deliberate neighboring sentinel files are never enumerated/read into the backup.
        fs::create_dir(dir.path().join("auth")).unwrap();
        fs::write(
            dir.path().join("auth/secrets.enc"),
            b"SYNTHETIC_SECRET_NOT_FOR_BACKUP",
        )
        .unwrap();
        fs::write(
            dir.path().join("audio.flac"),
            b"SYNTHETIC_AUDIO_NOT_FOR_BACKUP",
        )
        .unwrap();
        let bytes = snapshot(&path).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(!text.contains("SYNTHETIC_SECRET") && !text.contains("SYNTHETIC_AUDIO"));
        let original = state(&path);
        let backup = inspect(&bytes).unwrap();
        assert_eq!(
            (
                backup.summary(&bytes).tracks,
                backup.summary(&bytes).loved,
                backup.summary(&bytes).banned,
                backup.summary(&bytes).history
            ),
            (3, 2, 1, 2)
        );
        fs::remove_file(&path).unwrap();
        for suffix in ["-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{suffix}", path.display()));
        }
        stage(&path, &bytes, &backup.summary(&bytes).sha256).unwrap();
        apply_pending(&path).unwrap();
        equal(original, state(&path));
        assert!(pending_summary(&path).unwrap().is_none());
        let db = super::super::open(&path).unwrap();
        assert_eq!(
            db.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "wal"
        );
        assert_eq!(
            db.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        db.execute("INSERT INTO play_events(track_id,started_at,played_ms,duration_ms,end_reason,source_origin) VALUES ('a',300,1,1,'error','manual')", []).unwrap();
        assert!(db.last_insert_rowid() > 8);
    }
    #[test]
    fn staged_restore_can_cancel_detects_changed_file_and_keeps_safety_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        fixture(&path);
        let bytes = snapshot(&path).unwrap();
        let backup = inspect(&bytes).unwrap();
        assert!(stage(&path, &bytes, "changed").is_err());
        assert!(pending_summary(&path).unwrap().is_none());
        stage(&path, &bytes, &backup.summary(&bytes).sha256).unwrap();
        cancel(&path).unwrap();
        cancel(&path).unwrap();
        assert!(pending_summary(&path).unwrap().is_none());
        stage(&path, &bytes, &backup.summary(&bytes).sha256).unwrap();
        super::super::open(&path)
            .unwrap()
            .execute(
                "UPDATE tracks SET title='Changed after export' WHERE id='a'",
                [],
            )
            .unwrap();
        let before = state(&path);
        apply_pending(&path).unwrap();
        equal(backup.tables, state(&path));
        let safety = fs::read_dir(dir.path())
            .unwrap()
            .map(|p| p.unwrap().path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("metadata-before-restore-")
            })
            .unwrap();
        equal(
            before,
            inspect(&read_file(&safety).unwrap()).unwrap().tables,
        );
    }
    #[test]
    fn corrupt_future_duplicate_type_and_foreign_key_backups_do_not_change_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        fixture(&path);
        let bytes = snapshot(&path).unwrap();
        let original = state(&path);
        for mutation in 0..8 {
            let mut b: Backup = serde_json::from_slice(&bytes).unwrap();
            match mutation {
                0 => b.version = 999,
                1 => {
                    b.tables.get_mut("play_events").unwrap().rows[0][1] =
                        Value::from("missing-track")
                }
                2 => {
                    let row = b.tables["tracks"].rows[0].clone();
                    b.tables.get_mut("tracks").unwrap().rows.push(row);
                }
                3 => b.tables.get_mut("tracks").unwrap().rows[0][12] = Value::from("1"),
                4 => b.tables.get_mut("tracks").unwrap().rows[0][13] = Value::from(99),
                5 => {
                    b.tables.get_mut("track_sources").unwrap().rows[1][3] =
                        Value::from("https://cdn.invalid/audio?token=secret")
                }
                6 => {
                    b.tables.remove("entity_affinity");
                }
                _ => b.tables.get_mut("play_events").unwrap().rows[0][2] = Value::from(u64::MAX),
            }
            let bad = serde_json::to_vec(&b).unwrap();
            assert!(inspect(&bad).is_err(), "mutation {mutation}");
            assert!(stage(&path, &bad, "invalid").is_err());
            // Even errors discovered after deleting/inserting rows roll back atomically.
            assert!(restore(&path, &b).is_err());
        }
        equal(original, state(&path));
        assert!(inspect(&bytes[..bytes.len() - 10]).is_err());
        assert!(inspect(&vec![b' '; MAX_BYTES + 1]).is_err());
    }
    #[test]
    fn json_and_csv_preserve_newlines_in_local_paths_but_m3u_refuses_line_injection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        fixture(&path);
        let local = dir
            .path()
            .join("music\ntrack.flac")
            .to_string_lossy()
            .into_owned();
        super::super::open(&path)
            .unwrap()
            .execute("UPDATE track_sources SET source_id=? WHERE id=42", [&local])
            .unwrap();
        let bytes = snapshot(&path).unwrap();
        inspect(&bytes).unwrap();
        let csv = export_list(&path, Some("list"), "csv").unwrap();
        let rows = crate::sources::import::parse_csv(std::str::from_utf8(&csv).unwrap()).unwrap();
        assert_eq!(rows[1].source.as_ref().unwrap().source_id, local);
        assert!(export_list(&path, Some("list"), "m3u8").is_err());
    }

    #[test]
    fn atomic_export_replaces_existing_file_and_rejects_relative_or_missing_parent() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("backup.json");
        write_file(&file, b"original").unwrap();
        write_file(&file, b"replacement").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"replacement");
        assert!(write_file(&dir.path().join("missing/backup.json"), b"bad").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"replacement");
        assert!(write_file(Path::new("relative.json"), b"bad").is_err());
    }

    #[test]
    fn csv_and_m3u8_round_trip_order_likes_unicode_sources_and_metadata_only_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        fixture(&path);
        for format in ["csv", "m3u8"] {
            let bytes = export_list(&path, Some("list"), format).unwrap();
            let file = dir.path().join(format!("playlist.{format}"));
            write_file(&file, &bytes).unwrap();
            let parsed = crate::sources::import::parse_file(&file).unwrap();
            assert_eq!(
                parsed
                    .tracks
                    .iter()
                    .map(|t| t.title.as_str())
                    .collect::<Vec<_>>(),
                vec!["第二首", "Song, \"one\"", "Online"]
            );
            assert!(!parsed.tracks[0].loved && parsed.tracks[1].loved && parsed.tracks[2].loved);
            assert!(parsed.tracks[0].source.is_none());
            assert_eq!(parsed.tracks[1].duration_ms, 180123);
            assert_eq!(parsed.tracks[1].isrc.as_deref(), Some("USAAA1234567"));
            assert_eq!(
                parsed.tracks[2].source.as_ref().unwrap().source_id,
                "https://www.bilibili.com/video/BVfixture?p=2"
            );
            let dest = dir.path().join(format!("imported-{format}.sqlite"));
            let imported = super::super::library::persist(&dest, parsed).unwrap();
            let library = super::super::library::read(&dest, Some(&imported.playlist_id)).unwrap();
            assert_eq!(library.tracks.iter().filter(|t| t.loved).count(), 2);
            let loved = export_list(&dest, Some("loved"), format).unwrap();
            assert!(!String::from_utf8(loved).unwrap().contains("第二首"));
        }
    }
}
