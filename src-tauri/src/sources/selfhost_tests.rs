use super::*;
use crate::{
    db::{self, library},
    sources::import::{ImportBatch, ImportTrack},
};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::mpsc,
    thread,
};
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
fn decode_fixture(
    config: &Config,
    value: &str,
    generation: Arc<AtomicU64>,
    expected: u64,
    max: u64,
) -> Result<crate::audio::decoder::DecodedAudio, String> {
    decode_config(
        config,
        value,
        generation,
        expected,
        max,
        std::time::Instant::now(),
        Duration::from_secs(30),
    )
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
    let audio = decode_fixture(
        &c,
        &tracks[0].source.as_ref().unwrap().source_id,
        Arc::new(AtomicU64::new(1)),
        1,
        1024 * 1024,
    )
    .unwrap();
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
        let result = decode_fixture(
            &c,
            &c.identity("a&b").unwrap(),
            Arc::new(AtomicU64::new(1)),
            1,
            max,
        );
        if max == 100 {
            assert!(result.unwrap_err().contains("limit"));
        } else {
            assert_eq!(result.unwrap().samples.len(), 4800);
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
    assert!(decode_fixture(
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
    assert!(decode_fixture(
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
        let error = decode_fixture(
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

fn read_request(socket: &mut std::net::TcpStream) -> String {
    // Windows accepted sockets inherit the listener's nonblocking flag.
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        assert_eq!(socket.read(&mut byte).unwrap(), 1);
        request.push(byte[0]);
        assert!(request.len() < 32768);
    }
    String::from_utf8(request).unwrap()
}
fn metadata(kind: Kind, origin: &str) -> Vec<u8> {
    serde_json::to_vec(&match kind {
        Kind::Http => json!({"id":"fixture/id+&汉字","url":format!("{origin}/music/audio?signature=synthetic-private-query")}),
        Kind::Opensubsonic => json!({"subsonic-response":{"status":"ok","song":song()}}),
    }).unwrap()
}
#[test]
fn private_resolution_and_audio_headers_bodies_cancel_and_close_under_one_deadline() {
    use std::time::Instant;
    // Two protocols x four stalled stages x cancellation/deadline = 16 loads.
    for kind in [Kind::Http, Kind::Opensubsonic] {
        for stage in 0..4 {
            for expire in [false, true] {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let origin = format!("http://{}", listener.local_addr().unwrap());
                let c = config(kind, &format!("{origin}/music/"));
                let (stalled_tx, stalled_rx) = mpsc::channel();
                let server = thread::spawn(move || {
                    let meta = metadata(kind, &origin);
                    let mut socket = listener.accept().unwrap().0;
                    let request = read_request(&mut socket);
                    if kind == Kind::Http {
                        assert!(request.contains("x-fixture-key: synthetic-http-secret"));
                    }
                    if stage >= 2 {
                        write!(
                            socket,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            meta.len()
                        )
                        .unwrap();
                        socket.write_all(&meta).unwrap();
                        drop(socket);
                        socket = listener.accept().unwrap().0;
                        let request = read_request(&mut socket);
                        if kind == Kind::Http {
                            assert!(request.contains("x-fixture-key: synthetic-http-secret"));
                        } else {
                            assert!(request.contains("stream.view?"));
                        }
                    }
                    if stage % 2 == 1 {
                        let body = if stage == 1 { meta } else { wav() };
                        write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: {}\r\nConnection: close\r\n\r\n",
                            body.len(), if stage == 1 { "application/json" } else { "audio/wav" }).unwrap();
                        socket.write_all(&body[..4]).unwrap();
                    }
                    stalled_tx.send(()).unwrap();
                    // Cancellation must actually drop the live TCP request.
                    match socket.read(&mut [0; 1]) {
                        Ok(0) => (),
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::ConnectionReset
                                    | std::io::ErrorKind::ConnectionAborted
                            ) => {}
                        other => panic!("private load kept its stalled socket: {other:?}"),
                    }
                });
                let generation = Arc::new(AtomicU64::new(1));
                let owner = Arc::downgrade(&generation);
                let loading = Arc::clone(&generation);
                let (tx, rx) = mpsc::channel();
                let worker = thread::spawn(move || {
                    let value = c.identity("fixture/id+&汉字").unwrap();
                    tx.send(decode_config(
                        &c,
                        &value,
                        loading,
                        1,
                        1024 * 1024,
                        Instant::now(),
                        if expire {
                            Duration::from_millis(400)
                        } else {
                            Duration::from_secs(30)
                        },
                    ))
                    .unwrap();
                });
                stalled_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                let cancelled = Instant::now();
                if !expire {
                    generation.store(2, Ordering::Release);
                }
                let error = rx
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap()
                    .unwrap_err();
                assert!(cancelled.elapsed() < Duration::from_secs(2));
                assert!(
                    error.contains(if expire { "timed out" } else { "superseded" }),
                    "stage {stage}: {error}"
                );
                for secret in ["synthetic", "fixture-user", "127.0.0.1", "http://"] {
                    assert!(
                        !error.contains(secret),
                        "private diagnostic leaked: {error}"
                    );
                }
                worker.join().unwrap();
                server.join().unwrap();
                drop(generation);
                let end = Instant::now() + Duration::from_secs(2);
                while owner.upgrade().is_some() {
                    assert!(
                        Instant::now() < end,
                        "private load retained generation owner"
                    );
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }
}
#[test]
fn private_resolve_and_media_reject_redirects_documents_mismatch_and_oversized_json() {
    for kind in [Kind::Http, Kind::Opensubsonic] {
        let (base, _, worker) = server(vec![(
            302,
            "application/json",
            b"synthetic-secret".to_vec(),
        )]);
        let c = config(kind, &base);
        let error = decode_fixture(
            &c,
            &c.identity("fixture/id+&汉字").unwrap(),
            Arc::new(AtomicU64::new(1)),
            1,
            MAX_AUDIO,
        )
        .unwrap_err();
        assert!(error.contains("302"));
        assert!(!error.contains("synthetic"));
        worker.join().unwrap();
        for response in [
            (302, "text/plain", b"synthetic-secret".to_vec()),
            (401, "text/plain", b"synthetic-secret".to_vec()),
            (200, "application/JSON", b"synthetic-secret".to_vec()),
            (200, "text/html", b"synthetic-secret".to_vec()),
            (200, "audio/wav", b"invalid synthetic-secret".to_vec()),
        ] {
            let (base, _, worker) = server(vec![
                (200, "application/json", metadata(kind, "__ORIGIN__")),
                response,
            ]);
            let c = config(kind, &base);
            let error = decode_fixture(
                &c,
                &c.identity("fixture/id+&汉字").unwrap(),
                Arc::new(AtomicU64::new(1)),
                1,
                MAX_AUDIO,
            )
            .unwrap_err();
            assert!(!error.contains("synthetic"));
            assert!(!error.contains("fixture-user"));
            worker.join().unwrap();
        }
        let (base, _, worker) = server(vec![(
            200,
            "application/json",
            vec![b' '; MAX_JSON as usize + 1],
        )]);
        let c = config(kind, &base);
        assert!(decode_fixture(
            &c,
            &c.identity("fixture/id+&汉字").unwrap(),
            Arc::new(AtomicU64::new(1)),
            1,
            MAX_AUDIO
        )
        .unwrap_err()
        .contains("2 MiB"));
        worker.join().unwrap();
    }
}

struct PrivateRangeFixture {
    base: String,
    requests: Arc<std::sync::Mutex<Vec<(String, usize)>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl PrivateRangeFixture {
    fn new(kind: Kind, bytes: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let base = format!("{origin}/music/");
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = Arc::clone(&requests);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let worker = thread::spawn(move || {
            let bytes = Arc::new(bytes);
            let mut workers = Vec::new();
            while !stopped.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let bytes = Arc::clone(&bytes);
                        let observed = Arc::clone(&observed);
                        let stopped = Arc::clone(&stopped);
                        let origin = origin.clone();
                        workers.push(thread::spawn(move || {
                            let request = read_request(&mut socket);
                            if request.contains("/resolve?") || request.contains("/getSong.view?") {
                                let body = metadata(kind, &origin);
                                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                                socket.write_all(&body).unwrap();
                                observed.lock().unwrap().push((request, 0));
                                return;
                            }
                            let range = request.lines().find_map(|line| line.strip_prefix("range: bytes="));
                            let start = range.map_or(0, |range| range.split('-').next().unwrap().parse::<usize>().unwrap());
                            let end = (start + 65536).min(bytes.len());
                            assert!(start < end);
                            socket.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                            if range.is_some() {
                                write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", end - start, start, end - 1, bytes.len()).unwrap();
                            } else {
                                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
                            }
                            socket.write_all(&bytes[start..end]).unwrap();
                            let initial = range.is_none();
                            observed.lock().unwrap().push((request, end - start));
                            if initial {
                                while !stopped.load(Ordering::Acquire) { thread::sleep(Duration::from_millis(2)); }
                            }
                        }));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2))
                    }
                    Err(error) => panic!("private range fixture: {error}"),
                }
            }
            for worker in workers {
                worker.join().unwrap();
            }
        });
        Self {
            base,
            requests,
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for PrivateRangeFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.worker.take().unwrap().join().unwrap();
    }
}
#[test]
fn authenticated_webm_ranges_skip_eight_mib_void_and_match_original_pcm() {
    let original = include_bytes!("../../tests/fixtures/tone.webm");
    let expected =
        crate::audio::decoder::decode(std::io::Cursor::new(original.as_slice())).unwrap();
    let mut bytes = original[..36].to_vec();
    bytes.extend_from_slice(&[0x18, 0x53, 0x80, 0x67]);
    bytes.extend_from_slice(&[0; 8]);
    bytes.extend_from_slice(&original[4147..4356]);
    bytes.extend_from_slice(&[0xec, 0x10, 0x80, 0, 0]);
    bytes.resize(bytes.len() + 8 * 1024 * 1024, 0);
    bytes.extend_from_slice(&original[5419..9758]);
    let segment_size = (1_u64 << 56) | (bytes.len() as u64 - 48);
    bytes[40..48].copy_from_slice(&segment_size.to_be_bytes());
    for kind in [Kind::Http, Kind::Opensubsonic] {
        let fixture = PrivateRangeFixture::new(kind, bytes.clone());
        let mut c = config(kind, &fixture.base);
        if kind == Kind::Http {
            c.header_name = "Authorization".into();
            c.header_value = "Bearer synthetic-http-secret".into();
        }
        let audio = decode_fixture(
            &c,
            &c.identity("fixture/id+&汉字").unwrap(),
            Arc::new(AtomicU64::new(1)),
            1,
            MAX_AUDIO,
        )
        .unwrap();
        assert_eq!(audio.samples.len(), 12_000 * audio.channels as usize);
        assert_eq!(audio.samples, expected.samples);
        thread::sleep(Duration::from_millis(100));
        let requests = fixture.requests.lock().unwrap();
        assert_eq!(requests.len(), 4, "one metadata and three audio requests");
        let transferred: usize = requests.iter().map(|(_, n)| n).sum();
        assert_eq!(transferred, 135_411);
        for (request, _) in requests.iter() {
            assert!(!request.to_ascii_lowercase().contains("cookie:"));
            assert!(!request.contains("synthetic-secret"));
            if kind == Kind::Http {
                assert!(request.contains("authorization: Bearer synthetic-http-secret"));
            } else {
                assert!(request.contains("u=fixture-user&t="));
            }
        }
        assert!(
            requests
                .iter()
                .filter(|(r, _)| r.contains("range: bytes="))
                .count()
                >= 2
        );
    }
}

#[test]
fn private_redirect_location_never_receives_authentication() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    target.set_nonblocking(true).unwrap();
    for kind in [Kind::Http, Kind::Opensubsonic] {
        for audio in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let c = config(kind, &format!("{origin}/music/"));
            let location = format!("http://{}/stolen", target.local_addr().unwrap());
            let worker = thread::spawn(move || {
                let mut socket = listener.accept().unwrap().0;
                read_request(&mut socket);
                if audio {
                    let meta = metadata(kind, &origin);
                    write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        meta.len()
                    )
                    .unwrap();
                    socket.write_all(&meta).unwrap();
                    drop(socket);
                    socket = listener.accept().unwrap().0;
                    read_request(&mut socket);
                }
                write!(socket, "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            });
            let error = decode_fixture(
                &c,
                &c.identity("fixture/id+&汉字").unwrap(),
                Arc::new(AtomicU64::new(1)),
                1,
                MAX_AUDIO,
            )
            .unwrap_err();
            assert!(!error.contains("synthetic"));
            worker.join().unwrap();
            assert_eq!(
                target.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
    }
}

#[test]
fn private_truncated_http_audio_cannot_return_successful_partial_pcm() {
    for kind in [Kind::Http, Kind::Opensubsonic] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let c = config(kind, &format!("{origin}/music/"));
        let worker = thread::spawn(move || {
            let mut socket = listener.accept().unwrap().0;
            read_request(&mut socket);
            let meta = metadata(kind, &origin);
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                meta.len()
            )
            .unwrap();
            socket.write_all(&meta).unwrap();
            drop(socket);
            let mut socket = listener.accept().unwrap().0;
            read_request(&mut socket);
            let body = wav();
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            socket.write_all(&body[..body.len() / 2]).unwrap();
        });
        let result = decode_config(
            &c,
            &c.identity("fixture/id+&汉字").unwrap(),
            Arc::new(AtomicU64::new(1)),
            1,
            MAX_AUDIO,
            std::time::Instant::now(),
            Duration::from_secs(2),
        );
        assert!(
            result.is_err(),
            "truncated private HTTP response returned partial PCM"
        );
        worker.join().unwrap();
    }
}

fn search_document(kind: Kind, health_only: bool) -> Value {
    match kind {
        Kind::Http => {
            json!({"tracks":[{"id":"fixture/id+&汉字","title":"Original Fixture","artist":"Melo Test","durationMs":2000,"isrc":"USAAA2600001"}]})
        }
        Kind::Opensubsonic if health_only => json!({"subsonic-response":{"status":"ok"}}),
        Kind::Opensubsonic => {
            json!({"subsonic-response":{"status":"ok","searchResult3":{"song":[song()]}}})
        }
    }
}

#[test]
fn account_search_and_health_cancel_stalled_headers_bodies_release_slot_and_retry() {
    use crate::auth::session::Slot;
    use std::time::Instant;
    // Both protocols, both operations, both HTTP stages and both terminal paths.
    for kind in [Kind::Http, Kind::Opensubsonic] {
        for health_only in [false, true] {
            for partial_body in [false, true] {
                for expire in [false, true] {
                    let directory = tempfile::tempdir().unwrap();
                    let path = directory.path().join("library.sqlite");
                    drop(db::open(&path).unwrap());
                    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                    let base = format!("http://{}/music/", listener.local_addr().unwrap());
                    let c = config(kind, &base);
                    let (stalled_tx, stalled_rx) = mpsc::channel();
                    let server = thread::spawn(move || {
                        let bytes =
                            serde_json::to_vec(&search_document(kind, health_only)).unwrap();
                        for stalled in [true, false] {
                            let mut socket = listener.accept().unwrap().0;
                            let request = read_request(&mut socket);
                            if kind == Kind::Http {
                                assert!(request.contains("x-fixture-key: synthetic-http-secret"));
                                assert!(request.starts_with("GET /music/search?"));
                            } else {
                                let method = if health_only {
                                    "ping.view?"
                                } else {
                                    "search3.view?"
                                };
                                assert!(request.starts_with(&format!("GET /music/rest/{method}")));
                                assert!(request.contains("u=fixture-user&t="));
                                assert!(!request.contains("synthetic-secret"));
                            }
                            if !stalled || partial_body {
                                write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
                                socket
                                    .write_all(if stalled { &bytes[..4] } else { &bytes })
                                    .unwrap();
                            }
                            if stalled {
                                stalled_tx.send(()).unwrap();
                                match socket.read(&mut [0; 1]) {
                                    Ok(0) => (),
                                    Err(error)
                                        if matches!(
                                            error.kind(),
                                            std::io::ErrorKind::ConnectionReset
                                                | std::io::ErrorKind::ConnectionAborted
                                        ) => {}
                                    other => panic!(
                                        "cancelled account operation kept TCP socket: {other:?}"
                                    ),
                                }
                            }
                        }
                    });
                    let slot = Arc::new(Slot::default());
                    let session = slot.begin_request(11).unwrap();
                    let (generation, expected) = session.generation();
                    let generation_owner = Arc::downgrade(&generation);
                    let worker_path = path.clone();
                    let (done_tx, done_rx) = mpsc::channel();
                    let worker = thread::spawn(move || {
                        let load = requests(
                            &c,
                            generation,
                            expected,
                            Instant::now(),
                            if expire {
                                Duration::from_millis(400)
                            } else {
                                Duration::from_secs(30)
                            },
                        )
                        .unwrap();
                        let result = if health_only {
                            health(&c, &load)
                        } else {
                            crate::commands::selfhost::import_config(
                                &worker_path,
                                &c,
                                "Original",
                                &load,
                            )
                            .map(|_| ())
                        };
                        drop(load);
                        drop(session);
                        done_tx.send(result).unwrap();
                    });
                    stalled_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                    assert!(slot.begin().is_err(), "overlapping operation was admitted");
                    let cancelled = Instant::now();
                    if !expire {
                        slot.cancel_request(11);
                    }
                    let error = done_rx
                        .recv_timeout(Duration::from_secs(2))
                        .unwrap()
                        .unwrap_err();
                    assert!(cancelled.elapsed() < Duration::from_secs(2));
                    assert!(
                        error.contains(if expire { "timed out" } else { "superseded" }),
                        "{error}"
                    );
                    for secret in ["synthetic", "fixture-user", "127.0.0.1", "http://"] {
                        assert!(!error.contains(secret), "{error}");
                    }
                    worker.join().unwrap();
                    let db = db::open(&path).unwrap();
                    for table in ["tracks", "playlists", "track_sources", "entity_affinity"] {
                        assert_eq!(
                            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row
                                .get::<_, i64>(
                                0
                            ))
                            .unwrap(),
                            0,
                            "cancelled import modified {table}"
                        );
                    }
                    drop(db);
                    // Same slot, same server: retry must use the new generation.
                    let session = slot.begin_request(12).unwrap();
                    slot.cancel_request(11);
                    session.check().expect("late cancellation affected retry");
                    let c = config(kind, &base);
                    let (generation, expected) = session.generation();
                    let load = requests(
                        &c,
                        generation,
                        expected,
                        Instant::now(),
                        Duration::from_secs(3),
                    )
                    .unwrap();
                    if health_only {
                        health(&c, &load).unwrap();
                    } else {
                        assert_eq!(
                            crate::commands::selfhost::import_config(&path, &c, "Original", &load)
                                .unwrap()
                                .tracks,
                            1
                        );
                        // Cancellation arriving after commit cannot undo a reported success.
                        slot.cancel_request(12);
                    }
                    let db = db::open(&path).unwrap();
                    assert_eq!(
                        db.query_row("SELECT count(*) FROM tracks", [], |row| row
                            .get::<_, i64>(0))
                            .unwrap(),
                        i64::from(!health_only)
                    );
                    drop(db);
                    drop(load);
                    drop(session);
                    drop(slot);
                    assert!(
                        generation_owner.upgrade().is_none(),
                        "account generation owner leaked"
                    );
                    server.join().unwrap();
                }
            }
        }
    }
}

#[test]
fn account_deadline_and_cancel_before_http_do_not_connect() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    for kind in [Kind::Http, Kind::Opensubsonic] {
        let c = config(kind, &format!("http://{}/", listener.local_addr().unwrap()));
        assert!(requests(
            &c,
            Arc::new(AtomicU64::new(2)),
            1,
            std::time::Instant::now(),
            Duration::from_secs(30)
        )
        .is_err());
        assert!(requests(
            &c,
            Arc::new(AtomicU64::new(1)),
            1,
            std::time::Instant::now() - Duration::from_secs(31),
            Duration::from_secs(30)
        )
        .is_err());
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn account_search_and_health_reject_redirect_targets_and_oversized_json() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    target.set_nonblocking(true).unwrap();
    for kind in [Kind::Http, Kind::Opensubsonic] {
        for health_only in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let c = config(
                kind,
                &format!("http://{}/music/", listener.local_addr().unwrap()),
            );
            let location = format!("http://{}/stolen", target.local_addr().unwrap());
            let worker = thread::spawn(move || {
                let mut socket = listener.accept().unwrap().0;
                read_request(&mut socket);
                write!(socket, "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            });
            let load = requests(
                &c,
                Arc::new(AtomicU64::new(1)),
                1,
                std::time::Instant::now(),
                Duration::from_secs(3),
            )
            .unwrap();
            let result = if health_only {
                health(&c, &load)
            } else {
                search_with_requests(&c, "Original", &load).map(|_| ())
            };
            assert!(result.unwrap_err().contains("302"));
            worker.join().unwrap();
            assert_eq!(
                target.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            for content in [
                vec![b' '; MAX_JSON as usize + 1],
                b"synthetic-private-document".to_vec(),
            ] {
                let (base, _, worker) = server(vec![(200, "application/json", content)]);
                let c = config(kind, &base);
                let load = requests(
                    &c,
                    Arc::new(AtomicU64::new(1)),
                    1,
                    std::time::Instant::now(),
                    Duration::from_secs(3),
                )
                .unwrap();
                let result = if health_only {
                    health(&c, &load)
                } else {
                    search_with_requests(&c, "Original", &load).map(|_| ())
                };
                let error = result.unwrap_err();
                assert!(!error.contains("synthetic"));
                worker.join().unwrap();
            }
        }
    }
}

// Inject only synthetic validated configs, bypassing the OS vault. Use the same
// request builder as Provider and the real matcher/SQLite transaction path.
struct MatchFixture {
    config: Config,
    timeout: Duration,
}
impl AudioSourceProvider for MatchFixture {
    fn id(&self) -> &'static str {
        self.config.kind.id()
    }
    fn search(&self, _: &str) -> Result<Vec<TrackCandidate>, String> {
        panic!("matcher must pass its session")
    }
    fn search_checked(
        &self,
        query: &str,
        session: &crate::auth::session::Session,
    ) -> Result<Vec<TrackCandidate>, String> {
        search_for_match(
            &self.config,
            query,
            session,
            std::time::Instant::now(),
            self.timeout,
        )
    }
    fn resolve(&self, _: &Source) -> Result<ResolvedStream, String> {
        panic!("matching must not resolve media")
    }
}

#[test]
fn matcher_search_cancels_headers_bodies_without_late_binding_releases_slot_and_retries() {
    use crate::auth::session::Slot;
    use std::time::Instant;
    for kind in [Kind::Http, Kind::Opensubsonic] {
        for partial_body in [false, true] {
            for expire in [false, true] {
                let directory = tempfile::tempdir().unwrap();
                let path = directory.path().join("library.sqlite");
                library::persist(
                    &path,
                    ImportBatch {
                        name: "original fixture".into(),
                        platform: "csv".into(),
                        origin_id: None,
                        tracks: vec![ImportTrack {
                            loved: true,
                            title: "Original Fixture".into(),
                            artist: "Melo Test".into(),
                            album: None,
                            duration_ms: 2000,
                            isrc: None,
                            source: None,
                        }],
                    },
                )
                .unwrap();
                let id = library::read(&path, None).unwrap().tracks[0].id.clone();
                let before: Value =
                    serde_json::from_slice(&db::portability::snapshot(&path).unwrap()).unwrap();
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let base = format!("http://{}/music/", listener.local_addr().unwrap());
                let (stalled_tx, stalled_rx) = mpsc::channel();
                let server = thread::spawn(move || {
                    let bytes = serde_json::to_vec(&search_document(kind, false)).unwrap();
                    for stalled in [true, false] {
                        let mut socket = listener.accept().unwrap().0;
                        let request = read_request(&mut socket);
                        if kind == Kind::Http {
                            assert!(request.contains("x-fixture-key: synthetic-http-secret"));
                            assert!(request.starts_with("GET /music/search?"));
                        } else {
                            assert!(request.starts_with("GET /music/rest/search3.view?"));
                            assert!(request.contains("u=fixture-user&t="));
                            assert!(!request.contains("synthetic-secret"));
                        }
                        if !stalled || partial_body {
                            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
                            socket
                                .write_all(if stalled { &bytes[..4] } else { &bytes })
                                .unwrap();
                        }
                        if stalled {
                            stalled_tx.send(()).unwrap();
                            match socket.read(&mut [0; 1]) {
                                Ok(0) => (),
                                Err(error)
                                    if matches!(
                                        error.kind(),
                                        std::io::ErrorKind::ConnectionReset
                                            | std::io::ErrorKind::ConnectionAborted
                                    ) => {}
                                other => panic!("matcher retained stalled socket: {other:?}"),
                            }
                        }
                    }
                });
                let slot = Arc::new(Slot::default());
                let session = slot.begin().unwrap();
                let (generation, _) = session.generation();
                let owner = Arc::downgrade(&generation);
                drop(generation);
                let provider = MatchFixture {
                    config: config(kind, &base),
                    timeout: if expire {
                        Duration::from_millis(500)
                    } else {
                        Duration::from_secs(30)
                    },
                };
                let worker_path = path.clone();
                let worker_id = id.clone();
                let (done_tx, done_rx) = mpsc::channel();
                let worker = thread::spawn(move || {
                    let result = super::super::provider::match_sources_checked(
                        &worker_path,
                        &worker_id,
                        &[&provider],
                        &session,
                    );
                    drop(session);
                    done_tx.send(result).unwrap();
                });
                stalled_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                assert!(slot.begin().is_err());
                // Account operations have a distinct lifecycle from matching.
                let accounts = crate::auth::session::AccountJobs::default();
                accounts.selfhost.cancel();
                assert!(matches!(
                    done_rx.recv_timeout(Duration::from_millis(50)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ));
                let cancelled = Instant::now();
                if !expire {
                    slot.cancel();
                }
                let error = done_rx
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap()
                    .unwrap_err();
                assert!(cancelled.elapsed() < Duration::from_secs(2));
                if !expire {
                    assert!(error.contains("取消"), "{error}");
                }
                worker.join().unwrap();
                assert!(library::sources(&path, &id).unwrap().is_empty());
                if !expire {
                    let after: Value =
                        serde_json::from_slice(&db::portability::snapshot(&path).unwrap()).unwrap();
                    assert_eq!(
                        before["tables"], after["tables"],
                        "cancelled match mutated metadata"
                    );
                } else {
                    assert_eq!(library::get(&path, &id).unwrap().match_status, "failed");
                }
                let retry = slot.begin().unwrap();
                let provider = MatchFixture {
                    config: config(kind, &base),
                    timeout: Duration::from_secs(3),
                };
                super::super::provider::match_sources_checked(&path, &id, &[&provider], &retry)
                    .unwrap();
                let sources = library::sources(&path, &id).unwrap();
                assert_eq!(sources.len(), 1);
                assert_eq!(sources[0].source.provider, kind.id());
                assert_eq!(
                    provider
                        .config
                        .track_id(&sources[0].source.source_id)
                        .unwrap(),
                    "fixture/id+&汉字"
                );
                assert!(library::get(&path, &id).unwrap().loved);
                drop(retry);
                drop(slot);
                assert!(owner.upgrade().is_none(), "matcher session owner leaked");
                server.join().unwrap();
            }
        }
    }
}

#[test]
fn matcher_deadline_includes_time_before_vault_return_and_cancelled_sessions_never_connect() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    for kind in [Kind::Http, Kind::Opensubsonic] {
        let c = config(kind, &format!("http://{}/", listener.local_addr().unwrap()));
        let slot = Arc::new(crate::auth::session::Slot::default());
        let session = slot.begin().unwrap();
        let error = search_for_match(
            &c,
            "Original",
            &session,
            std::time::Instant::now() - Duration::from_secs(1),
            Duration::from_millis(10),
        )
        .unwrap_err();
        assert!(error.contains("timed out"), "{error}");
        slot.cancel();
        assert!(search_for_match(
            &c,
            "Original",
            &session,
            std::time::Instant::now(),
            Duration::from_secs(30)
        )
        .is_err());
    }
    assert!(
        matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
}
