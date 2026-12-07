use super::*;
use lofty::{
    prelude::TagExt,
    tag::{Tag, TagType},
};
use std::cell::Cell;

fn wav(path: &Path) {
    // Original 100 ms silent mono PCM, no external encoder or user files.
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF");
    bytes.extend(1636u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(8000u32.to_le_bytes());
    bytes.extend(16000u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(1600u32.to_le_bytes());
    bytes.resize(1644, 0);
    fs::write(path, bytes).unwrap();
}
fn tags(path: &Path) {
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title("Original melody".into());
    tag.set_artist("Melo test artist".into());
    tag.set_album("Synthetic album".into());
    tag.insert_text(ItemKey::Isrc, "USAAA1234567".into());
    tag.save_to_path(path, lofty::config::WriteOptions::default())
        .unwrap();
}
#[test]
fn nested_tags_fallback_unicode_and_partial_bad_files_are_ordered_and_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("原创音乐");
    fs::create_dir_all(root.join("nested")).unwrap();
    wav(&root.join("a.WAV"));
    tags(&root.join("a.WAV"));
    wav(&root.join("nested/无标签.wav"));
    fs::write(root.join("bad.mp3"), b"broken audio").unwrap();
    fs::write(root.join("notes.txt"), b"not audio").unwrap();
    let scan = scan(
        vec![
            root.to_str().unwrap().into(),
            root.join("a.WAV").to_str().unwrap().into(),
        ],
        &|| Ok(()),
        |_| {},
    )
    .unwrap();
    assert_eq!(scan.progress.discovered, 3);
    assert_eq!(scan.progress.skipped, 1);
    assert_eq!(scan.warnings, ["bad.mp3"]);
    assert_eq!(scan.batch.name, "本地音乐");
    assert_eq!(scan.batch.tracks[0].title, "Original melody");
    assert_eq!(scan.batch.tracks[0].artist, "Melo test artist");
    assert_eq!(
        scan.batch.tracks[0].album.as_deref(),
        Some("Synthetic album")
    );
    assert_eq!(scan.batch.tracks[0].isrc.as_deref(), Some("USAAA1234567"));
    assert_eq!(scan.batch.tracks[0].duration_ms, 100);
    assert_eq!(scan.batch.tracks[1].title, "无标签");
    assert_eq!(scan.batch.tracks[1].artist, "");
    let database = dir.path().join("library.sqlite");
    let first = crate::db::library::persist(&database, scan.batch).unwrap();
    let id = crate::db::library::read(&database, Some(&first.playlist_id))
        .unwrap()
        .tracks[0]
        .id
        .clone();
    let db = crate::db::open(&database).unwrap();
    db.execute(
        "UPDATE tracks SET loved=1,dislike_level=2 WHERE id=?",
        [&id],
    )
    .unwrap();
    db.execute("INSERT INTO play_events(track_id,session_id,started_at,played_ms,duration_ms,end_reason,is_looped,source_origin) VALUES (?,'local-test',1,55,100,'error',0,'manual')", [&id]).unwrap();
    let affinity: f64 = db
        .query_row("SELECT SUM(score) FROM entity_affinity", [], |r| r.get(0))
        .unwrap();
    let again = scan_for(&root);
    crate::db::library::persist(&database, again.batch).unwrap();
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM track_sources", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        db.query_row(
            "SELECT loved*10+dislike_level FROM tracks WHERE id=?",
            [&id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        12
    );
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM play_events WHERE session_id='local-test' AND played_ms=55",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT SUM(score) FROM entity_affinity", [], |r| r
            .get::<_, f64>(0))
            .unwrap(),
        affinity
    );
}
fn scan_for(root: &Path) -> Scan {
    scan(vec![root.to_str().unwrap().into()], &|| Ok(()), |_| {}).unwrap()
}
#[test]
fn existing_original_flac_mp3_opus_and_webm_fixtures_import_without_pcm_decode() {
    let dir = tempfile::tempdir().unwrap();
    for (extension, bytes) in [
        (
            "flac",
            include_bytes!("../../../tests/fixtures/tone.flac").as_slice(),
        ),
        (
            "mp3",
            include_bytes!("../../../tests/fixtures/tone.mp3").as_slice(),
        ),
        (
            "opus",
            include_bytes!("../../../tests/fixtures/tone.opus").as_slice(),
        ),
        (
            "webm",
            include_bytes!("../../../tests/fixtures/tone.webm").as_slice(),
        ),
    ] {
        fs::write(
            dir.path().join(format!("original-{extension}.{extension}")),
            bytes,
        )
        .unwrap();
    }
    let scan = scan_for(dir.path());
    assert_eq!(scan.progress.processed, 4);
    assert_eq!(scan.progress.skipped, 0, "{:?}", scan.warnings);
    assert_eq!(scan.batch.tracks.len(), 4);
    for track in scan.batch.tracks {
        assert_eq!(track.source.as_ref().unwrap().provider, "local");
        if !track.title.ends_with("webm") {
            assert!(track.duration_ms > 0, "{} has no duration", track.title);
        }
    }
}
#[test]
fn cancel_during_scan_or_transaction_never_leaves_partial_metadata() {
    let dir = tempfile::tempdir().unwrap();
    wav(&dir.path().join("a.wav"));
    wav(&dir.path().join("b.wav"));
    let calls = Cell::new(0);
    assert!(scan(
        vec![dir.path().to_str().unwrap().into()],
        &|| {
            calls.set(calls.get() + 1);
            if calls.get() > 5 {
                Err("cancel".into())
            } else {
                Ok(())
            }
        },
        |_| {}
    )
    .is_err());
    let database = dir.path().join("test.sqlite");
    let scan = scan_for(dir.path());
    let calls = Cell::new(0);
    assert!(
        crate::db::library::persist_checked(&database, scan.batch, &|| {
            calls.set(calls.get() + 1);
            if calls.get() > 4 {
                Err("cancel".into())
            } else {
                Ok(())
            }
        })
        .is_err()
    );
    let db = crate::db::open(&database).unwrap();
    for table in ["tracks", "playlists", "track_sources", "entity_affinity"] {
        assert_eq!(
            db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
#[test]
fn invalid_inputs_and_empty_or_oversized_trees_do_not_import() {
    assert!(scan(vec!["relative".into()], &|| Ok(()), |_| {}).is_err());
    let dir = tempfile::tempdir().unwrap();
    assert!(scan(
        vec![dir.path().to_str().unwrap().into()],
        &|| Ok(()),
        |_| {}
    )
    .is_err());
    let mut nested = dir.path().to_path_buf();
    for _ in 0..34 {
        nested.push("sub");
        fs::create_dir(&nested).unwrap();
    }
    wav(&nested.join("a.wav"));
    let result = scan(
        vec![dir.path().to_str().unwrap().into()],
        &|| Ok(()),
        |_| {},
    );
    assert!(result.is_err_and(|error| error.contains("32")));
}
#[cfg(unix)]
#[test]
fn symlinks_cycles_and_special_files_are_not_followed() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    wav(&dir.path().join("inside.wav"));
    wav(&external.path().join("outside.wav"));
    symlink(dir.path(), dir.path().join("cycle")).unwrap();
    symlink(external.path(), dir.path().join("outside")).unwrap();
    symlink(
        external.path().join("outside.wav"),
        dir.path().join("link.wav"),
    )
    .unwrap();
    assert_eq!(scan_for(dir.path()).batch.tracks.len(), 1);
}
#[test]
fn metadata_budget_rejects_reads_and_cancelled_parser_operations() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.wav");
    wav(&path);
    let mut reader = Reader {
        file: File::open(&path).unwrap(),
        remaining: 2,
        operations: 0,
        deadline: Instant::now() + Duration::from_secs(3),
        check: &|| Ok(()),
    };
    assert_eq!(reader.read(&mut [0; 8]).unwrap(), 2);
    assert!(reader.read(&mut [0; 1]).is_err());
    let mut reader = Reader {
        file: File::open(&path).unwrap(),
        remaining: READ_BUDGET,
        operations: 0,
        deadline: Instant::now() + Duration::from_secs(3),
        check: &|| Err("cancel".into()),
    };
    assert!(reader.seek(SeekFrom::Start(0)).is_err());
}

#[test]
fn discovery_announces_cancellable_job_before_walking_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    wav(&dir.path().join("first.wav"));
    let cancel = Cell::new(false);
    let mut notifications = 0;
    let result = scan(
        vec![dir.path().to_str().unwrap().into()],
        &|| {
            if cancel.get() {
                Err("cancel".into())
            } else {
                Ok(())
            }
        },
        |progress| {
            assert_eq!(progress.discovered, 0);
            notifications += 1;
            cancel.set(true);
        },
    );
    assert!(result.is_err());
    assert_eq!(notifications, 1);
}
