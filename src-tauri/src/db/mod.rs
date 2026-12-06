use rusqlite::Connection;
use std::{fs, path::Path};

const MIGRATION_1: &str = include_str!("migrations/001_init.sql");

pub fn initialize(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create database directory: {error}"))?;
    }
    let mut connection =
        Connection::open(path).map_err(|error| format!("open database: {error}"))?;
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(|error| format!("enable WAL: {error}"))?;
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .map_err(|error| format!("enable foreign keys: {error}"))?;

    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| format!("read schema version: {error}"))?;
    if version < 1 {
        let transaction = connection
            .transaction()
            .map_err(|error| format!("begin migration: {error}"))?;
        transaction
            .execute_batch(MIGRATION_1)
            .map_err(|error| format!("apply migration 1: {error}"))?;
        transaction
            .pragma_update(None, "user_version", 1)
            .map_err(|error| format!("set schema version: {error}"))?;
        transaction
            .commit()
            .map_err(|error| format!("commit migration: {error}"))?;
    }
    Ok(())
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
        let connection = Connection::open(path).expect("open database");
        let journal: String = connection
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .expect("journal mode");
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("schema version");
        assert_eq!(journal.to_lowercase(), "wal");
        assert_eq!(version, 1);
        assert!(connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE name = 'tracks'",
                [],
                |row| row.get::<_, String>(0)
            )
            .is_ok());
    }
}
