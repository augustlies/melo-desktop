use rusqlite::Connection;
use std::{fs, path::Path, time::Duration};

const MIGRATION_1: &str = include_str!("migrations/001_init.sql");
const MIGRATION_2: &str = include_str!("migrations/002_library_schema.sql");
const MIGRATION_3: &str = include_str!("migrations/003_external_track_ids.sql");
const MIGRATION_4: &str = include_str!("migrations/004_recommendations.sql");
const SCHEMA_VERSION: i64 = 4;
pub mod library;
pub mod portability;
pub mod recs;
pub mod spotify;

pub fn initialize(path: &Path) -> Result<(), String> {
    open(path).map(|_| ())
}

/// Every connection must enable foreign keys; that PRAGMA is not persisted by SQLite.
pub fn open(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create database directory: {error}"))?;
    }
    let mut connection =
        Connection::open(path).map_err(|error| format!("open database: {error}"))?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(|error| format!("set database busy timeout: {error}"))?;
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(|error| format!("enable WAL: {error}"))?;
    connection
        .pragma_update(None, "synchronous", "NORMAL")
        .map_err(|error| format!("set synchronous mode: {error}"))?;
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .map_err(|error| format!("enable foreign keys: {error}"))?;

    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| format!("read schema version: {error}"))?;
    if version > SCHEMA_VERSION {
        return Err(format!(
            "database schema {version} is newer than supported {SCHEMA_VERSION}"
        ));
    }
    for (target_version, sql) in [
        (1, MIGRATION_1),
        (2, MIGRATION_2),
        (3, MIGRATION_3),
        (4, MIGRATION_4),
    ] {
        if version >= target_version {
            continue;
        }
        let transaction = connection
            .transaction()
            .map_err(|error| format!("begin migration: {error}"))?;
        transaction
            .execute_batch(sql)
            .map_err(|error| format!("apply migration {target_version}: {error}"))?;
        transaction
            .pragma_update(None, "user_version", target_version)
            .map_err(|error| format!("set schema version: {error}"))?;
        transaction
            .commit()
            .map_err(|error| format!("commit migration: {error}"))?;
    }
    Ok(connection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_wal_schema_and_is_idempotent() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("db/library.sqlite");
        initialize(&path).expect("initialize database");
        initialize(&path).expect("initialize again");
        let connection = open(&path).expect("open database");
        let journal: String = connection
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .expect("journal mode");
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("schema version");
        assert_eq!(journal.to_lowercase(), "wal");
        assert_eq!(version, SCHEMA_VERSION);
        for table in [
            "tracks",
            "track_sources",
            "play_events",
            "rec_cooldowns",
            "entity_affinity",
            "playlists",
            "playlist_tracks",
            "lyrics_cache",
            "artwork_palette_cache",
        ] {
            assert!(
                connection
                    .query_row(
                        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?",
                        [table],
                        |row| row.get::<_, String>(0)
                    )
                    .is_ok(),
                "missing table: {table}"
            );
        }
        assert_eq!(
            connection
                .query_row("PRAGMA foreign_keys", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            connection
                .query_row("PRAGMA synchronous", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn upgrades_prototype_tracks_and_sources_without_losing_metadata() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("old.sqlite");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(MIGRATION_1).unwrap();
        old.pragma_update(None, "user_version", 1).unwrap();
        old.execute("INSERT INTO tracks(id, title, artist, album, duration_ms, source_id, created_at) VALUES ('one', ' Song ', ' Artist ', 'Album', 123000, '/music/one.flac', '2026-12-06 12:00:00')", []).unwrap();
        old.execute(
            "INSERT INTO tracks(id, title, artist) VALUES ('two', '歌曲', '艺人')",
            [],
        )
        .unwrap();
        drop(old);

        let connection = open(&path).unwrap();
        let track = connection.query_row("SELECT title, artist, album, duration_ms, norm_key, loved, created_at = updated_at FROM tracks WHERE id = 'one'", [], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, i64>(3)?, row.get::<_, String>(4)?, row.get::<_, i64>(5)?, row.get::<_, bool>(6)?))).unwrap();
        assert_eq!(
            track,
            (
                " Song ".into(),
                " Artist ".into(),
                "Album".into(),
                123000,
                "artist::song".into(),
                0,
                true
            )
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT provider, source_id FROM track_sources WHERE track_id = 'one'",
                    [],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                )
                .unwrap(),
            ("local".into(), "/music/one.flac".into())
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT duration_ms FROM tracks WHERE id = 'two'",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
        drop(connection);
        let reopened = open(&path).unwrap();
        assert_eq!(
            reopened
                .query_row("SELECT COUNT(*) FROM track_sources", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn enforces_foreign_keys_uniqueness_and_cascading_cleanup() {
        let directory = tempfile::tempdir().unwrap();
        let connection = open(&directory.path().join("library.sqlite")).unwrap();
        connection.execute("INSERT INTO tracks(id, title, artist, norm_key, created_at, updated_at) VALUES ('one', 'Song', 'Artist', 'artist::song', 0, 0)", []).unwrap();
        connection.execute("INSERT INTO playlists(id, name, created_at, updated_at) VALUES ('list', 'Playlist', 0, 0)", []).unwrap();
        connection
            .execute(
                "INSERT INTO playlist_tracks VALUES ('list', 'one', 0, 0)",
                [],
            )
            .unwrap();
        assert!(connection
            .execute(
                "INSERT INTO playlist_tracks VALUES ('list', 'one', 1, 0)",
                []
            )
            .is_err());
        assert!(connection
            .execute(
                "INSERT INTO playlist_tracks VALUES ('list', 'missing', 1, 0)",
                []
            )
            .is_err());
        connection.execute("INSERT INTO track_sources(track_id, provider, source_id, last_verified) VALUES ('one', 'local', '/song.flac', 0)", []).unwrap();
        assert!(connection.execute("INSERT INTO track_sources(track_id, provider, source_id, last_verified) VALUES ('one', 'local', '/song.flac', 0)", []).is_err());
        connection.execute("INSERT INTO play_events(track_id, started_at, played_ms, duration_ms, end_reason, source_origin) VALUES ('one', 0, 1, 1, 'completed', 'manual')", []).unwrap();
        connection
            .execute(
                "INSERT INTO lyrics_cache VALUES ('one', 'local', 'lrc', '[00:00]Song', NULL, 0)",
                [],
            )
            .unwrap();
        connection
            .execute("DELETE FROM tracks WHERE id = 'one'", [])
            .unwrap();
        for table in [
            "playlist_tracks",
            "track_sources",
            "play_events",
            "lyrics_cache",
        ] {
            assert_eq!(
                connection
                    .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM playlists", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn rejects_future_schema_without_downgrading_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("future.sqlite");
        let connection = Connection::open(&path).unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        drop(connection);
        assert!(open(&path).unwrap_err().contains("newer than supported"));
        assert_eq!(
            Connection::open(&path)
                .unwrap()
                .query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            99
        );
    }
}
