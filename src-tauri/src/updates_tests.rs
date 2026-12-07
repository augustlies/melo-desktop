use super::*;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};
const PUBLIC: &str = include_str!("../tests/fixtures/updater/public.key");
const SIGNATURE: &str = include_str!("../tests/fixtures/updater/payload.sig");
const PAYLOAD: &[u8] = include_bytes!("../tests/fixtures/updater/payload");
fn manifest(origin: &str, signature: &str) -> serde_json::Value {
    json!({"version":"9.9.9","notes":"Original synthetic fixture","platforms":{"windows-x86_64":{"url":format!("{origin}/update.exe"),"signature":signature.trim()}}})
}
fn app() -> tauri::App<tauri::test::MockRuntime> {
    app_for_version("0.1.0")
}
fn app_for_version(version: &str) -> tauri::App<tauri::test::MockRuntime> {
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.package_info_mut().version = version.parse().unwrap();
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({"pubkey":PUBLIC.trim(), "requireSignedVersion":true,"dangerousInsecureTransportProtocol":true,"endpoints":["https://example.invalid/latest.json"]}),
    );
    tauri::test::mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap()
}
fn serve(tamper: bool) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let base = origin.clone();
    let worker = thread::spawn(move || {
        for n in 0..2 {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            loop {
                let mut b = [0];
                if socket.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                request.push(b[0]);
                if request.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let bytes = if n == 0 {
                serde_json::to_vec(&manifest(&base, SIGNATURE)).unwrap()
            } else if tamper {
                b"tampered installer".to_vec()
            } else {
                PAYLOAD.to_vec()
            };
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
            socket.write_all(&bytes).unwrap();
        }
    });
    (origin, worker)
}
#[test]
fn real_updater_discovers_new_version_and_verifies_original_signed_fixture() {
    for tamper in [false, true] {
        let (origin, worker) = serve(tamper);
        let app = app();
        let updater = app
            .updater_builder()
            .pubkey(PUBLIC.trim())
            .target("windows-x86_64")
            .endpoints(vec![format!("{origin}/latest.json").parse().unwrap()])
            .unwrap()
            .build()
            .unwrap();
        let update = tauri::async_runtime::block_on(updater.check())
            .unwrap()
            .unwrap();
        assert_eq!(update.current_version, "0.1.0");
        assert_eq!(update.version, "9.9.9");
        let result = tauri::async_runtime::block_on(download(&update, true));
        if tamper {
            assert_eq!(result.unwrap_err(), "Update signature verification failed");
        } else {
            assert_eq!(result.unwrap(), PAYLOAD);
        }
        worker.join().unwrap();
    }
}
#[test]
fn bad_signature_version_mismatch_and_non_newer_manifests_are_rejected() {
    let app = app();
    let updater = app
        .updater_builder()
        .pubkey(PUBLIC.trim())
        .target("windows-x86_64")
        .build()
        .unwrap();
    let update = updater
        .restore_update(manifest("https://example.invalid", SIGNATURE))
        .unwrap()
        .unwrap();
    update.verify(PAYLOAD).unwrap();
    // Windows checkout used to convert this signed LF payload to CRLF.
    // Git must preserve the fixture bytes; the verifier must reject any rewrite.
    let crlf = String::from_utf8(PAYLOAD.to_vec())
        .unwrap()
        .replace('\n', "\r\n");
    assert!(update.verify(crlf.as_bytes()).is_err());
    let mut forged = manifest("https://example.invalid", SIGNATURE);
    forged["version"] = json!("10.0.0");
    assert!(updater
        .restore_update(forged)
        .unwrap()
        .unwrap()
        .verify(PAYLOAD)
        .is_err());
    let mut bad = manifest("https://example.invalid", "invalid signature");
    assert!(updater
        .restore_update(bad.clone())
        .unwrap()
        .unwrap()
        .verify(PAYLOAD)
        .is_err());
    bad["version"] = json!("0.0.1");
    assert!(updater.restore_update(bad).unwrap().is_none());
}
#[test]
fn opt_out_is_durable_and_single_flight_guard_releases_after_errors() {
    let root = tempfile::tempdir().unwrap();
    assert!(preference(root.path(), None).unwrap());
    assert!(!preference(root.path(), Some(false)).unwrap());
    assert!(!preference(root.path(), None).unwrap());
    assert!(preference(root.path(), Some(true)).unwrap());
    assert!(preference(root.path(), None).unwrap());
    let state = Updates::default();
    let guard = state.acquire().unwrap();
    assert!(state.acquire().is_err());
    drop(guard);
    assert!(state.acquire().is_ok());
}

#[test]
#[ignore = "requires the downloaded signed Release manifest and NSIS installer; never installs"]
fn verify_downloaded_release_without_installing() {
    let manifest_path = std::env::var_os("MELO_UPDATE_MANIFEST").expect("manifest path");
    let installer_path = std::env::var_os("MELO_UPDATE_INSTALLER").expect("installer path");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(manifest_path).unwrap()).unwrap();
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let public = config
        .pointer("/plugins/updater/pubkey")
        .unwrap()
        .as_str()
        .unwrap();
    let target = if manifest.pointer("/platforms/windows-x86_64-nsis").is_some() {
        "windows-x86_64-nsis"
    } else {
        "windows-x86_64"
    };
    let app = app_for_version(
        &std::env::var("MELO_UPDATE_FROM_VERSION").unwrap_or_else(|_| "0.1.0".into()),
    );
    let updater = app
        .updater_builder()
        .pubkey(public)
        .target(target)
        .build()
        .unwrap();
    let update = updater
        .restore_update(manifest.clone())
        .unwrap()
        .expect("a newer release than the simulated older client");
    assert_eq!(update.version, config["version"].as_str().unwrap());
    let bytes = std::fs::read(&installer_path).unwrap();
    assert!(bytes.len() > 1024 * 1024 && bytes.len() <= MAX_INSTALLER);
    assert!(
        bytes.starts_with(b"MZ"),
        "must be an actual Windows installer"
    );
    update
        .verify(&bytes)
        .expect("production public key, signed version and installer must agree");
    let mut tampered = bytes.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(update.verify(&tampered).is_err());
    let mut forged = manifest;
    forged["version"] = json!("99.99.99");
    assert!(updater
        .restore_update(forged)
        .unwrap()
        .unwrap()
        .verify(&bytes)
        .is_err());
    if let Ok(endpoint) = std::env::var("MELO_UPDATE_ENDPOINT") {
        assert!(endpoint.starts_with("https://"));
        assert!(config["plugins"]["updater"]["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|configured| configured.as_str() == Some(&endpoint)));
        let live = app
            .updater_builder()
            .pubkey(public)
            .target(target)
            .timeout(Duration::from_secs(30))
            .endpoints(vec![endpoint.parse().unwrap()])
            .unwrap()
            .build()
            .unwrap();
        let discovered = tauri::async_runtime::block_on(live.check())
            .expect("anonymous production endpoint must be readable")
            .expect("older client must discover the published update");
        assert_eq!(discovered.version, update.version);
        assert_eq!(discovered.download_url, update.download_url);
        discovered.verify(&bytes).unwrap();
    }
    let filename = Path::new(&installer_path)
        .file_name()
        .unwrap()
        .to_string_lossy();
    assert!(update.download_url.path().ends_with(filename.as_ref()));
    println!(
        "Verified production updater {} -> {}, {} installer bytes; tamper/version forgery rejected; no install executed",
        update.current_version,
        update.version,
        bytes.len()
    );
}

#[test]
fn older_preference_workers_cannot_overwrite_a_newer_opt_out() {
    let root = tempfile::tempdir().unwrap();
    let state = Updates::default();
    let old = state.preference_generation.fetch_add(1, Ordering::AcqRel) + 1;
    let new = state.preference_generation.fetch_add(1, Ordering::AcqRel) + 1;
    assert!(
        !state
            .apply_preference(root.path(), Some(false), new, 20)
            .unwrap()
            .enabled
    );
    assert!(
        !state
            .apply_preference(root.path(), Some(true), old, 19)
            .unwrap()
            .enabled
    );
    assert!(!preference(root.path(), None).unwrap());
}
