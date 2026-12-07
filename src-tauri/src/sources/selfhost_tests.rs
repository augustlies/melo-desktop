use super::*;
use crate::{
    db::{self, library},
    sources::import::{ImportBatch, ImportTrack},
};
use serde_json::{json, Value};
use std::{io::Write, net::TcpListener, sync::mpsc, thread};
fn config(kind: Kind, base: &str) -> Config {
    let mut c = Config {
        kind,
        base_url: base.into(),
        username: "fixture-user".into(),
        password: "synthetic-secret".into(),
        header_name: if kind == Kind::Http {
            "X-Fixture-Key".into()
        } else {
            String::new()
        },
        header_value: if kind == Kind::Http {
            "synthetic-http-secret".into()
        } else {
            String::new()
        },
        allow_insecure: true,
    };
    c.validate().unwrap();
    c
}
// Own loopback socket only. Requests are captured in memory, never archived credentials.
fn server(
    responses: Vec<(u16, &'static str, Vec<u8>)>,
) -> (String, mpsc::Receiver<String>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        for (status, content, body) in responses {
            let body = if content.contains("json") {
                String::from_utf8(body)
                    .unwrap()
                    .replace("__ORIGIN__", &format!("http://{address}"))
                    .into_bytes()
            } else {
                body
            };
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            loop {
                let mut byte = [0];
                if socket.read(&mut byte).unwrap_or(0) == 0 {
                    break;
                }
                request.push(byte[0]);
                if request.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let _ = tx.send(String::from_utf8(request).unwrap());
            let _=write!(socket,"HTTP/1.1 {status} Fixture\r\nContent-Type: {content}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len());
            let _ = socket.write_all(&body);
        }
    });
    (format!("http://{address}/music/"), rx, handle)
}
fn js(v: Value) -> (u16, &'static str, Vec<u8>) {
    (200, "application/json", serde_json::to_vec(&v).unwrap())
}
fn song() -> Value {
    json!({"id":"fixture/id+&汉字","title":"Original Fixture","artist":"Melo Test","album":"Synthetic","duration":2,"isrc":"USAAA2600001","type":"music"})
}
fn wav() -> Vec<u8> {
    let frames = 4800u32;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + frames * 2).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(48000u32.to_le_bytes());
    bytes.extend(96000u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend((frames * 2).to_le_bytes());
    for i in 0..frames {
        bytes.extend(
            ((i as f32 / 48000. * 440. * std::f32::consts::TAU)
                .sin()
                .mul_add(6000., 0.) as i16)
                .to_le_bytes(),
        );
    }
    bytes
}
#[test]
fn identities_scope_server_and_encode_arbitrary_ids_without_secrets() {
    for kind in [Kind::Opensubsonic, Kind::Http] {
        let c = config(kind, "https://music.example/subpath");
        for id in [
            "fixture/id+&汉字",
            "..",
            "%2f",
            "space song",
            "song?token=not-a-query",
        ] {
            let value = c.identity(id).unwrap();
            assert_eq!(identity(&value).unwrap().provider, kind.id());
            assert_eq!(c.track_id(&value).unwrap(), id);
            assert!(!value.contains("synthetic-secret"));
            assert!(config(kind, "https://other.example/")
                .track_id(&value)
                .is_err());
            for suffix in ["?token=bad", "#fragment", "/extra"] {
                assert!(identity(&format!("{value}{suffix}")).is_err());
            }
        }
        assert!(c.identity("\r\n").is_err());
        assert!(c.identity(&"a".repeat(513)).is_err());
    }
    for value in [
        "melo-http://abc/id",
        "melo-http://00000000000000000000000000000000/AA",
        "melo-http://00000000000000000000000000000000/%41",
    ] {
        assert!(identity(value).is_err());
    }
}
#[test]
fn configuration_and_stream_origins_reject_injection_and_require_http_consent() {
    let mut c = config(Kind::Http, "https://music.example/base/");
    for base in [
        "https://user:pass@music.example",
        "file:///tmp",
        "https://music.example/?token=x",
        "https://music.example/#x",
    ] {
        c.base_url = base.into();
        assert!(c.validate().is_err());
    }
    c.base_url = "http://127.0.0.1:8000".into();
    c.allow_insecure = false;
    assert!(c.validate().is_err());
    c.allow_insecure = true;
    c.validate().unwrap();
    assert!(c
        .check_media_url("http://127.0.0.1:8000/audio?signature=ephemeral")
        .is_ok());
    for url in [
        "http://127.0.0.1:8001/audio",
        "https://evil.test/audio",
        "http://u:p@127.0.0.1:8000/audio",
        "http://127.0.0.1:8000/audio#x",
    ] {
        assert!(c.check_media_url(url).is_err());
    }
    for header in [
        "Cookie",
        "Host",
        "Proxy-Authorization",
        "Connection",
        "X-Key\r\nBad",
    ] {
        c.header_name = header.into();
        assert!(c.headers().is_err());
    }
    c.header_name = "Authorization".into();
    c.header_value = "Bearer x\r\nCookie: bad".into();
    assert!(c.headers().is_err());
}
#[test]
fn subsonic_search_and_original_audio_use_fresh_salted_auth_and_native_decode() {
    let (base, rx, worker) = server(vec![
        js(json!({"subsonic-response":{"status":"ok","searchResult3":{"song":[song()]}}})),
        js(json!({"subsonic-response":{"status":"ok","song":song()}})),
        (200, "audio/wav", wav()),
    ]);
    let c = config(Kind::Opensubsonic, &base);
    let tracks = search(&c, "Original").unwrap();
    assert_eq!(tracks[0].duration_ms, 2000);
    assert_eq!(tracks[0].isrc.as_deref(), Some("USAAA2600001"));
    let bytes = download_config(
        &c,
        &tracks[0].source.as_ref().unwrap().source_id,
        Arc::new(AtomicU64::new(1)),
        1,
        1024 * 1024,
    )
    .unwrap();
    let audio = crate::audio::decoder::decode(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(audio.sample_rate, 48000);
    assert_eq!(audio.samples.len(), 4800);
    let requests: Vec<_> = (0..3)
        .map(|_| rx.recv_timeout(Duration::from_secs(3)).unwrap())
        .collect();
    worker.join().unwrap();
    let mut salts = std::collections::HashSet::new();
    for request in &requests {
        assert!(!request.contains("synthetic-secret"));
        assert!(!request.to_lowercase().contains("cookie:"));
        let url = Url::parse(&format!(
            "http://fixture{}",
            request.split_whitespace().nth(1).unwrap()
        ))
        .unwrap();
        let params: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        let salt = &params["s"];
        assert!(salts.insert(salt.clone()));
        assert_eq!(
            params["t"],
            format!(
                "{:x}",
                md5::Md5::digest(format!("synthetic-secret{salt}").as_bytes())
            )
        );
        assert_eq!(params["f"], "json");
    }
    assert!(requests[2].contains("format=raw"));
}
#[test]
fn http_contract_auth_stays_backend_and_resolved_audio_is_bounded_and_decodable() {
    let (base, rx, worker) = server(vec![js(
        json!({"tracks":[{"id":"a&b","title":"Original Fixture","artist":"Melo Test","durationMs":100,"isrc":"USAAA2600001"}]}),
    )]);
    let c = config(Kind::Http, &base);
    let tracks = search(&c, "USAAA2600001").unwrap();
    let request = rx.recv().unwrap();
    worker.join().unwrap();
    assert!(request.contains("isrc=USAAA2600001"));
    assert!(request.contains("x-fixture-key: synthetic-http-secret"));
    assert!(!serde_json::to_string(&tracks)
        .unwrap()
        .contains("synthetic-http-secret"));
    for max in [1024 * 1024, 100] {
        let (base, rx, worker) = server(vec![
            js(json!({"id":"a&b", "url":"__ORIGIN__/music/audio?signature=synthetic"})),
            (200, "audio/wav", wav()),
        ]);
        let c = config(Kind::Http, &base);
        let result = download_config(
            &c,
            &c.identity("a&b").unwrap(),
            Arc::new(AtomicU64::new(1)),
            1,
            max,
        );
        if max == 100 {
            assert!(result.unwrap_err().contains("limit"));
        } else {
            assert_eq!(
                crate::audio::decoder::decode(std::io::Cursor::new(result.unwrap()))
                    .unwrap()
                    .samples
                    .len(),
                4800
            );
        }
        for _ in 0..2 {
            let r = rx.recv().unwrap();
            assert!(r.contains("x-fixture-key: synthetic-http-secret"));
            assert!(!r.to_lowercase().contains("cookie:"));
        }
        worker.join().unwrap();
    }
    let (base, _, worker) = server(vec![js(
        json!({"id":"a&b","url":"https://evil.invalid/audio"}),
    )]);
    let c = config(Kind::Http, &base);
    assert!(download_config(
        &c,
        &c.identity("a&b").unwrap(),
        Arc::new(AtomicU64::new(1)),
        1,
        100
    )
    .unwrap_err()
    .contains("origin"));
    worker.join().unwrap();
}
#[test]
fn empty_arrays_and_http_200_api_errors_do_not_become_tracks() {
    let (base, _, worker) = server(vec![
        js(json!({"subsonic-response":{"status":"ok","searchResult3":{}}})),
        js(
            json!({"subsonic-response":{"status":"failed","error":{"code":40,"message":"synthetic-secret"}}}),
        ),
    ]);
    let c = config(Kind::Opensubsonic, &base);
    assert!(search(&c, "empty").unwrap().is_empty());
    let error = search(&c, "error").unwrap_err();
    assert_eq!(error, "Subsonic API error 40");
    worker.join().unwrap();
}
#[test]
fn selfhost_imports_preserve_likes_and_backup_all_three_formats_without_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite");
    let c = config(Kind::Opensubsonic, "https://music.example/");
    let mut t = ImportTrack {
        loved: true,
        title: "Original Fixture".into(),
        artist: "Melo Test".into(),
        album: None,
        duration_ms: 100,
        isrc: Some("USAAA2600001".into()),
        source: Some(Source {
            provider: c.kind.id().into(),
            source_id: c.identity("fixture/id+&汉字").unwrap(),
        }),
    };
    let batch = |t: ImportTrack| ImportBatch {
        name: "Server".into(),
        platform: "opensubsonic".into(),
        origin_id: Some("fixture".into()),
        tracks: vec![t],
    };
    library::persist(&path, batch(t.clone())).unwrap();
    t.loved = false;
    library::persist(&path, batch(t.clone())).unwrap();
    t.isrc = Some("USAAA2600002".into());
    assert!(library::persist(&path, batch(t))
        .err()
        .unwrap()
        .contains("ISRC"));
    let list = library::read(&path, None).unwrap();
    assert_eq!(list.tracks.len(), 1);
    assert!(list.tracks[0].loved);
    let db = db::open(&path).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM track_sources", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    drop(db);
    let snapshot = db::portability::snapshot(&path).unwrap();
    let backup = db::portability::inspect(&snapshot).unwrap();
    assert_eq!(backup.summary(&snapshot).tracks, 1);
    assert!(!String::from_utf8(snapshot.clone())
        .unwrap()
        .contains("synthetic-secret"));
    let summary = backup.summary(&snapshot);
    db::portability::stage(&path, &snapshot, &summary.sha256).unwrap();
    db::portability::apply_pending(&path).unwrap();
    assert!(library::read(&path, None).unwrap().tracks[0].loved);
    for format in ["csv", "m3u8"] {
        let file = dir.path().join(format!("roundtrip.{format}"));
        let bytes = db::portability::export_list(&path, None, format).unwrap();
        std::fs::write(&file, bytes).unwrap();
        let imported = crate::sources::import::parse_file(&file).unwrap();
        assert_eq!(
            imported.tracks[0].source.as_ref().unwrap().source_id,
            c.identity("fixture/id+&汉字").unwrap()
        );
    }
}

#[test]
fn protocol_failures_limits_and_cancelled_loads_do_not_bind_or_download() {
    let cases = vec![
        (
            js(
                json!({"tracks":[{"id":"a","title":"Bad","artist":"Fixture","durationMs":86400001}]}),
            ),
            "时长",
        ),
        (
            js(json!({"tracks":vec![json!({"id":"a","title":"Song","artist":"Fixture"});LIMIT+1]})),
            "limit",
        ),
        (
            (200, "application/json", vec![b' '; MAX_JSON as usize + 1]),
            "2 MiB",
        ),
        ((302, "application/json", Vec::new()), "302"),
        ((401, "application/json", Vec::new()), "401"),
    ];
    for (response, needle) in cases {
        let (base, _, worker) = server(vec![response]);
        let c = config(Kind::Http, &base);
        assert!(search(&c, "fixture").unwrap_err().contains(needle));
        worker.join().unwrap();
    }
    let c = config(Kind::Http, "https://example.invalid/");
    assert!(download_config(
        &c,
        &c.identity("a").unwrap(),
        Arc::new(AtomicU64::new(2)),
        1,
        100
    )
    .unwrap_err()
    .contains("superseded"));
    for body in [
        json!({"id":"wrong","url":"https://example.invalid/audio"}),
        json!({"error":{"message":"synthetic-http-secret"}}),
    ] {
        let (base, _, worker) = server(vec![js(body)]);
        let c = config(Kind::Http, &base);
        let error = download_config(
            &c,
            &c.identity("a").unwrap(),
            Arc::new(AtomicU64::new(1)),
            1,
            100,
        )
        .unwrap_err();
        assert!(!error.contains("synthetic-http-secret"));
        worker.join().unwrap();
    }
}
