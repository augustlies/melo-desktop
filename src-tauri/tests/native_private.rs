//! Full LoadPrivate path with real encrypted storage, OS keyring and loopback
//! sockets. No credentials, output device or existing account are required.
use melo_desktop_lib::{
    audio::engine::{PlayerCommand, PlayerEvent, PlayerHandle, PlayerNotification},
    auth::vault::{SecretId, Vault},
};
use std::{
    any::Any,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const TIMEOUT: Duration = Duration::from_secs(5);
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Http,
    Opensubsonic,
}

// Only this integration-test process replaces the builder. The real backend
// still uses Vault::system; every OS access is remapped to a disposable entry.
struct IsolatedKeys {
    native: Box<keyring::credential::CredentialBuilder>,
    account: String,
}
impl keyring::credential::CredentialBuilderApi for IsolatedKeys {
    fn build(
        &self,
        target: Option<&str>,
        service: &str,
        user: &str,
    ) -> keyring::Result<Box<keyring::credential::Credential>> {
        assert!(target.is_none());
        assert_eq!(service, "io.augustlies.melo");
        assert_eq!(user, "vault-master-key-v1");
        self.native
            .build(None, "io.augustlies.melo.private-load-test", &self.account)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
struct Cleanup(keyring::Entry);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = self.0.delete_credential();
    }
}

fn request(socket: &mut TcpStream, kind: Kind) -> url::Url {
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    socket.set_write_timeout(Some(TIMEOUT)).unwrap();
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        assert!(bytes.len() < 8192);
    }
    let text = String::from_utf8(bytes).unwrap();
    let target = text
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    let url = url::Url::parse(&format!("http://localhost{target}")).unwrap();
    if kind == Kind::Http {
        assert!(text
            .to_ascii_lowercase()
            .contains("x-melo-fixture: synthetic-private-key\r\n"));
    } else {
        use md5::Md5;
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params.get("u").unwrap(), "synthetic-user");
        let salt = params.get("s").unwrap();
        assert_eq!(salt.len(), 32);
        let expected = format!("{:x}", Md5::digest(format!("synthetic-password{salt}")));
        assert_eq!(params.get("t").unwrap(), &expected);
        assert!(!target.contains("synthetic-password"));
    }
    url
}
fn respond(socket: &mut TcpStream, status: u16, content: &str, body: &[u8]) {
    write!(socket, "HTTP/1.1 {status} Fixture\r\nContent-Type: {content}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
    socket.write_all(body).unwrap();
}
fn closed(socket: &mut TcpStream) {
    match socket.read(&mut [0; 1]) {
        Ok(0) => {}
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ) => {}
        _ => panic!("cancelled private load retained its socket"),
    }
}
fn event(player: &PlayerHandle) -> PlayerNotification {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match player.try_event() {
            Ok(n) => return n,
            Err(mpsc::TryRecvError::Empty) => {
                assert!(Instant::now() < deadline, "engine event timeout");
                thread::sleep(Duration::from_millis(2));
            }
            Err(e) => panic!("engine disconnected: {e}"),
        }
    }
}
fn quiet(player: &PlayerHandle) {
    let deadline = Instant::now() + Duration::from_millis(80);
    while Instant::now() < deadline {
        assert!(
            matches!(player.try_event(), Err(mpsc::TryRecvError::Empty)),
            "late event after settled private load"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
#[ignore = "requires isolated Secret Service or disposable Windows Credential Manager entry; pnpm test:vault"]
fn private_load_vault_engine_same_id_recovery() {
    if cfg!(target_os = "linux") {
        assert_eq!(
            std::env::var("MELO_TEST_VAULT_ISOLATED").as_deref(),
            Ok("1")
        );
    }
    let root = tempfile::Builder::new()
        .prefix("melo-private-load-")
        .tempdir()
        .unwrap();
    let account = root
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let native = keyring::default::default_credential_builder();
    let entry = Cleanup(keyring::Entry::new_with_credential(
        native
            .build(None, "io.augustlies.melo.private-load-test", &account)
            .unwrap(),
    ));
    assert!(matches!(entry.0.get_secret(), Err(keyring::Error::NoEntry)));
    keyring::set_default_credential_builder(Box::new(IsolatedKeys { native, account }));
    let fixture =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.webm");
    let player = PlayerHandle::spawn();
    for (index, kind) in [Kind::Http, Kind::Opensubsonic].into_iter().enumerate() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        // Nonblocking accept keeps even a failed client test from stranding a server.
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let base = format!("{origin}/music/");
        let (name, scheme, secret) = if kind == Kind::Http {
            ("http", "melo-http", SecretId::HttpSourceConfig)
        } else {
            ("opensubsonic", "melo-subsonic", SecretId::SubsonicConfig)
        };
        // Seed the documented encrypted config format through the real vault.
        // The loading worker must read/validate it itself, with no test hook.
        let json = serde_json::json!({
            "kind": name, "baseUrl": base,
            "username": "synthetic-user", "password": "synthetic-password",
            "headerName": if kind == Kind::Http { "X-Melo-Fixture" } else { "" },
            "headerValue": if kind == Kind::Http { "synthetic-private-key" } else { "" },
            "allowInsecure": true,
        });
        Vault::system(root.path())
            .set(secret, Zeroizing::new(json.to_string()))
            .unwrap();
        let fingerprint = format!("{:x}", Sha256::digest(base.as_bytes()));
        let identity = format!(
            "{scheme}://{}/{}",
            &fingerprint[..32],
            URL_SAFE_NO_PAD.encode("fixture-song")
        );
        let ciphertext = std::fs::read(root.path().join("auth/secrets.enc")).unwrap();
        for needle in [
            b"synthetic-password".as_slice(),
            b"synthetic-private-key",
            origin.as_bytes(),
        ] {
            assert!(!ciphertext.windows(needle.len()).any(|w| w == needle));
        }
        assert_eq!(entry.0.get_secret().unwrap().len(), 32);
        // Missing/wrong OS keys must fail without damaging encrypted configs or
        // starting HTTP. Repairing the key permits the same load ID to retry.
        let key = Zeroizing::new(entry.0.get_secret().unwrap());
        let recovery_id = 1000 + index as u64 * 100;
        for wrong_key in [false, true] {
            if wrong_key {
                entry.0.set_secret(&[0; 32]).unwrap();
            } else {
                entry.0.delete_credential().unwrap();
            }
            player
                .send(
                    recovery_id,
                    PlayerCommand::LoadPrivate {
                        app_data: root.path().into(),
                        identity: identity.clone(),
                    },
                )
                .unwrap();
            let failure = event(&player);
            assert_eq!(failure.request_id, recovery_id);
            assert!(matches!(failure.event, PlayerEvent::Error(_)));
            assert_eq!(
                std::fs::read(root.path().join("auth/secrets.enc")).unwrap(),
                ciphertext
            );
            assert!(
                matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
            );
            entry.0.set_secret(&key).unwrap();
        }
        let (accepted, requests) = mpsc::channel();
        let (disconnected, disconnects) = mpsc::channel();
        let server = thread::spawn(move || {
            let accept = || {
                let deadline = Instant::now() + TIMEOUT;
                loop {
                    match listener.accept() {
                        Ok((s, _)) => {
                            s.set_nonblocking(false).unwrap();
                            return s;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "fixture accept timeout");
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => panic!("fixture accept failed"),
                    }
                }
            };
            // Four stalls: metadata headers/body, media headers/body. Exercise
            // both Stop and a paused same-ID local fallback for each stage.
            for round in 0..10 {
                let mut socket = accept();
                let url = request(&mut socket, kind);
                assert_eq!(
                    url.path(),
                    if kind == Kind::Http {
                        "/music/resolve"
                    } else {
                        "/music/rest/getSong.view"
                    }
                );
                if round == 8 {
                    respond(
                        &mut socket,
                        404,
                        "text/plain",
                        b"synthetic-password must not escape",
                    );
                    continue;
                }
                if round < 8 && round % 4 < 2 {
                    if round % 4 == 1 {
                        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n{").unwrap();
                    }
                } else {
                    let json = if kind == Kind::Http {
                        serde_json::json!({"id":"fixture-song", "url":format!("{origin}/music/audio")})
                    } else {
                        serde_json::json!({"subsonic-response":{"status":"ok","song":{"id":"fixture-song","title":"Original Fixture","type":"music"}}})
                    };
                    respond(
                        &mut socket,
                        200,
                        "application/json",
                        &serde_json::to_vec(&json).unwrap(),
                    );
                    drop(socket);
                    socket = accept();
                    let url = request(&mut socket, kind);
                    assert_eq!(
                        url.path(),
                        if kind == Kind::Http {
                            "/music/audio"
                        } else {
                            "/music/rest/stream.view"
                        }
                    );
                    if round == 9 {
                        respond(
                            &mut socket,
                            200,
                            "audio/webm",
                            include_bytes!("fixtures/tone.webm"),
                        );
                        return;
                    }
                    if round % 4 == 3 {
                        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n\x1a\x45\xdf\xa3").unwrap();
                    }
                }
                accepted.send(round).unwrap();
                closed(&mut socket);
                disconnected.send(round).unwrap();
            }
        });
        for round in 0..8 {
            let id = 1000 + index as u64 * 100 + round;
            player
                .send(
                    id,
                    PlayerCommand::LoadPrivate {
                        app_data: root.path().into(),
                        identity: identity.clone(),
                    },
                )
                .unwrap();
            assert_eq!(requests.recv_timeout(TIMEOUT).unwrap(), round);
            player.send(id + 1, PlayerCommand::Pause).unwrap();
            assert_eq!(
                event(&player),
                PlayerNotification {
                    request_id: id,
                    event: PlayerEvent::Playing(false)
                }
            );
            if round < 4 {
                player.send(id + 2, PlayerCommand::Stop).unwrap();
                assert_eq!(
                    event(&player),
                    PlayerNotification {
                        request_id: id,
                        event: PlayerEvent::PositionMs(0)
                    }
                );
                assert_eq!(
                    event(&player),
                    PlayerNotification {
                        request_id: id,
                        event: PlayerEvent::Playing(false)
                    }
                );
            } else {
                player
                    .send(id, PlayerCommand::Load(fixture.clone()))
                    .unwrap();
                assert_eq!(
                    event(&player),
                    PlayerNotification {
                        request_id: id,
                        event: PlayerEvent::Ready { duration_ms: 250 }
                    }
                );
            }
            assert_eq!(disconnects.recv_timeout(TIMEOUT).unwrap(), round);
            quiet(&player);
        }
        let id = 2000 + index as u64;
        player
            .send(
                id,
                PlayerCommand::LoadPrivate {
                    app_data: root.path().into(),
                    identity: identity.clone(),
                },
            )
            .unwrap();
        let error = event(&player);
        assert_eq!(error.request_id, id);
        let PlayerEvent::Error(message) = error.event else {
            panic!("expected tagged private error")
        };
        for forbidden in ["synthetic", "http:", "fixture-song", "t=", "s="] {
            assert!(!message.contains(forbidden));
        }
        // The failed private source and the authenticated private retry share
        // their initiating ID. Ready, seek and pause keep that ID afterwards.
        player
            .send(
                id,
                PlayerCommand::LoadPrivate {
                    app_data: root.path().into(),
                    identity,
                },
            )
            .unwrap();
        assert_eq!(
            event(&player),
            PlayerNotification {
                request_id: id,
                event: PlayerEvent::Ready { duration_ms: 250 }
            }
        );
        player.send(id + 10, PlayerCommand::SeekMs(100)).unwrap();
        assert_eq!(
            event(&player),
            PlayerNotification {
                request_id: id,
                event: PlayerEvent::PositionMs(100)
            }
        );
        player.send(id + 11, PlayerCommand::Pause).unwrap();
        assert_eq!(
            event(&player),
            PlayerNotification {
                request_id: id,
                event: PlayerEvent::PositionMs(100)
            }
        );
        assert_eq!(
            event(&player),
            PlayerNotification {
                request_id: id,
                event: PlayerEvent::Playing(false)
            }
        );
        quiet(&player);
        server.join().unwrap();
    }
    drop(player);
    println!("PASS: real OS key / encrypted vault -> LoadPrivate -> authenticated metadata/media -> engine: 4 missing/wrong-key failures preserve ciphertext and start no HTTP; 16 stalled sockets closed, 8 Stop / 8 paused same-ID local fallbacks; 2 private 404 retries Ready=250ms / Seek=100ms with original IDs; no output opened or credentials exposed");
}
