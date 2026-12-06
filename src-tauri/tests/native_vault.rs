//! Run explicitly against an isolated Linux Secret Service, or a uniquely
//! named Windows Credential Manager entry. No real account data is used.
use std::{path::PathBuf, process::Command};

use melo_desktop_lib::auth::vault::{SecretId, SystemKeyStore, Vault};
use zeroize::Zeroizing;

const SERVICE: &str = "io.augustlies.melo.vault-test";

fn synthetic_cookie() -> String {
    format!(
        "melo_synthetic_cookie={}",
        "synthetic-0123456789;".repeat(500)
    )
}

struct TestEntry(keyring::Entry);
impl Drop for TestEntry {
    fn drop(&mut self) {
        let _ = self.0.delete_credential();
    }
}

#[test]
#[ignore = "requires isolated Secret Service or Windows Credential Manager; see pnpm test:vault"]
fn native_keyring_restart() {
    if cfg!(target_os = "linux") {
        assert_eq!(
            std::env::var("MELO_TEST_VAULT_ISOLATED").as_deref(),
            Ok("1")
        );
    }
    let root = tempfile::Builder::new()
        .prefix("melo-vault-test-")
        .tempdir()
        .unwrap();
    let account = root.path().file_name().unwrap().to_str().unwrap();
    let entry = TestEntry(keyring::Entry::new(SERVICE, account).unwrap());
    assert!(matches!(entry.0.get_secret(), Err(keyring::Error::NoEntry)));
    for phase in [
        "write",
        "read",
        "update",
        "verify_update",
        "remove",
        "verify_remove",
    ] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "vault_restart_child", "--nocapture"])
            .env("MELO_VAULT_TEST_DIRECTORY", root.path())
            .env("MELO_VAULT_TEST_PHASE", phase)
            .status()
            .unwrap();
        assert!(result.success(), "vault subprocess failed in {phase}");
        assert_eq!(entry.0.get_secret().unwrap().len(), 32);
    }
    let bytes = std::fs::read(root.path().join("secrets.enc")).unwrap();
    assert!(!bytes
        .windows(21)
        .any(|value| value == b"melo_synthetic_cookie"));
    println!("PASS: {}-byte synthetic Cookie survived process restarts; OS keyring stores exactly 32 bytes; update/delete persisted", synthetic_cookie().len());
}

#[test]
#[ignore = "subprocess helper for native_keyring_restart"]
fn vault_restart_child() {
    let root = PathBuf::from(
        std::env::var_os("MELO_VAULT_TEST_DIRECTORY").expect("run native_keyring_restart"),
    );
    let account = root.file_name().unwrap().to_str().unwrap();
    let vault = Vault::new(root.clone(), SystemKeyStore::new(SERVICE, account));
    match std::env::var("MELO_VAULT_TEST_PHASE").unwrap().as_str() {
        "write" => {
            vault
                .set(SecretId::YtmCookie, Zeroizing::new(synthetic_cookie()))
                .unwrap();
        }
        "read" => {
            assert!(
                vault.get(SecretId::YtmCookie).unwrap().unwrap().as_str() == synthetic_cookie()
            );
            assert_eq!(vault.configured().unwrap(), [SecretId::YtmCookie]);
        }
        "update" => {
            vault
                .set(
                    SecretId::SpotifyTokens,
                    Zeroizing::new("synthetic-refresh".into()),
                )
                .unwrap();
            vault
                .set(
                    SecretId::YtmCookie,
                    Zeroizing::new(format!("{}updated", synthetic_cookie())),
                )
                .unwrap();
        }
        "verify_update" => {
            assert!(
                vault.get(SecretId::YtmCookie).unwrap().unwrap().as_str()
                    == format!("{}updated", synthetic_cookie())
            );
            assert!(
                vault
                    .get(SecretId::SpotifyTokens)
                    .unwrap()
                    .unwrap()
                    .as_str()
                    == "synthetic-refresh"
            );
        }
        "remove" => {
            vault.remove(SecretId::YtmCookie).unwrap();
        }
        "verify_remove" => {
            assert!(vault.get(SecretId::YtmCookie).unwrap().is_none());
            assert_eq!(vault.configured().unwrap(), [SecretId::SpotifyTokens]);
        }
        _ => panic!("invalid vault test phase"),
    }
}
