//! Envelope encryption: only a 32-byte key enters the OS credential store.
//! Call from a blocking worker. Every operation reloads under a process-wide
//! file lock, so two windows/processes cannot overwrite each other's secrets.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use aes_gcm::aead::rand_core::RngCore;
use aes_gcm::{
    aead::{Aead, KeyInit, OsRng, Payload},
    Aes256Gcm, Nonce,
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const HEADER: &[u8; 8] = b"MELOVLT\x01";
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;
const MAX_PLAINTEXT: usize = 1024 * 1024;
const MAX_FILE: usize = MAX_PLAINTEXT + HEADER.len() + NONCE_BYTES + TAG_BYTES;
const SERVICE: &str = "io.augustlies.melo";
const ACCOUNT: &str = "vault-master-key-v1";

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("系统凭据库不可用或已锁定，请解锁后重试")]
    KeyringUnavailable,
    #[error("加密文件存在，但系统凭据库中的主密钥丢失；原文件已保留")]
    MissingKey,
    #[error("系统凭据库中的主密钥格式无效；原文件已保留")]
    InvalidKey,
    #[error("凭据文件版本或格式无效；原文件已保留")]
    InvalidFormat,
    #[error("凭据文件校验失败：文件已损坏或密钥不匹配；原文件已保留")]
    Authentication,
    #[error("凭据内容为空或超出 1 MiB 大小限制")]
    InvalidPayload,
    #[error("另一项凭据操作正在进行，请重试")]
    Busy,
    #[error("无法读写凭据文件")]
    Io(#[source] std::io::Error),
    #[error("系统随机数生成失败")]
    Random,
}

impl From<std::io::Error> for VaultError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretId {
    YtmCookie,
    SpotifyTokens,
    ListenbrainzToken,
    LastfmKey,
    SubsonicConfig,
    HttpSourceConfig,
}

type Secrets = BTreeMap<SecretId, Zeroizing<String>>;
type MasterKey = Zeroizing<[u8; 32]>;

/// Kept injectable to exercise failure paths without touching a user's keyring.
pub trait MasterKeyStore: Send + Sync {
    fn load(&self) -> Result<Option<MasterKey>, VaultError>;
    fn store(&self, key: &[u8; 32]) -> Result<(), VaultError>;
}

pub struct SystemKeyStore {
    service: String,
    account: String,
}

impl SystemKeyStore {
    pub fn new(service: &str, account: &str) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry, VaultError> {
        keyring::Entry::new(&self.service, &self.account)
            .map_err(|_| VaultError::KeyringUnavailable)
    }
}

impl MasterKeyStore for SystemKeyStore {
    fn load(&self) -> Result<Option<MasterKey>, VaultError> {
        match self.entry()?.get_secret() {
            Ok(bytes) => {
                let bytes = Zeroizing::new(bytes);
                if bytes.len() != 32 {
                    return Err(VaultError::InvalidKey);
                }
                let mut key = Zeroizing::new([0; 32]);
                key.copy_from_slice(&bytes);
                Ok(Some(key))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(VaultError::KeyringUnavailable),
        }
    }

    fn store(&self, key: &[u8; 32]) -> Result<(), VaultError> {
        self.entry()?
            .set_secret(key)
            .map_err(|_| VaultError::KeyringUnavailable)
    }
}

pub struct Vault<K = SystemKeyStore> {
    directory: PathBuf,
    keys: K,
}

impl Vault<SystemKeyStore> {
    /// Lazy: does not unlock the keyring or create a key at application startup.
    pub fn system(app_data: &Path) -> Self {
        Self::new(app_data.join("auth"), SystemKeyStore::new(SERVICE, ACCOUNT))
    }
}

impl<K: MasterKeyStore> Vault<K> {
    pub fn new(directory: PathBuf, keys: K) -> Self {
        Self { directory, keys }
    }

    pub fn configured(&self) -> Result<Vec<SecretId>, VaultError> {
        let _lock = self.lock()?;
        Ok(self.read()?.0.into_keys().collect())
    }

    /// Backend only: plaintext is never exposed through an IPC read command.
    pub fn get(&self, id: SecretId) -> Result<Option<Zeroizing<String>>, VaultError> {
        let _lock = self.lock()?;
        Ok(self.read()?.0.remove(&id))
    }

    pub fn set(&self, id: SecretId, value: Zeroizing<String>) -> Result<(), VaultError> {
        if value.is_empty() || value.len() > MAX_PLAINTEXT {
            return Err(VaultError::InvalidPayload);
        }
        let _lock = self.lock()?;
        let (mut secrets, key) = self.read()?;
        secrets.insert(id, value);
        let plaintext =
            Zeroizing::new(serde_json::to_vec(&secrets).map_err(|_| VaultError::InvalidPayload)?);
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(VaultError::InvalidPayload);
        }
        let key = match key {
            Some(key) => key,
            None => self.key_for_new_file()?,
        };
        self.write(&plaintext, &key)
    }

    pub fn remove(&self, id: SecretId) -> Result<(), VaultError> {
        let _lock = self.lock()?;
        let (mut secrets, key) = self.read()?;
        if secrets.remove(&id).is_none() {
            return Ok(());
        }
        let plaintext =
            Zeroizing::new(serde_json::to_vec(&secrets).map_err(|_| VaultError::InvalidPayload)?);
        let key = key.ok_or(VaultError::MissingKey)?;
        self.write(&plaintext, &key)
    }

    fn path(&self) -> PathBuf {
        self.directory.join("secrets.enc")
    }

    fn lock(&self) -> Result<File, VaultError> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&self.directory)?;
        let mut options = OpenOptions::new();
        options.create(true).read(true).write(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(self.directory.join("vault.lock"))?;
        fs2::FileExt::try_lock_exclusive(&lock).map_err(|error| {
            if error.kind() == std::io::ErrorKind::WouldBlock
                || error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
            {
                VaultError::Busy
            } else {
                VaultError::Io(error)
            }
        })?;
        Ok(lock)
    }

    fn read(&self) -> Result<(Secrets, Option<MasterKey>), VaultError> {
        let file = match File::open(self.path()) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Secrets::new(), None))
            }
            Err(error) => return Err(error.into()),
        };
        let mut bytes = Vec::new();
        file.take((MAX_FILE + 1) as u64).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_FILE
            || bytes.len() < HEADER.len() + NONCE_BYTES + TAG_BYTES
            || !bytes.starts_with(HEADER)
        {
            return Err(VaultError::InvalidFormat);
        }
        let key = self.keys.load()?.ok_or(VaultError::MissingKey)?;
        let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|_| VaultError::InvalidKey)?;
        let plaintext = Zeroizing::new(
            cipher
                .decrypt(
                    Nonce::from_slice(&bytes[HEADER.len()..HEADER.len() + NONCE_BYTES]),
                    Payload {
                        msg: &bytes[HEADER.len() + NONCE_BYTES..],
                        aad: HEADER,
                    },
                )
                .map_err(|_| VaultError::Authentication)?,
        );
        let secrets = serde_json::from_slice(&plaintext).map_err(|_| VaultError::InvalidFormat)?;
        Ok((secrets, Some(key)))
    }

    fn key_for_new_file(&self) -> Result<MasterKey, VaultError> {
        if let Some(key) = self.keys.load()? {
            return Ok(key);
        }
        let mut key = Zeroizing::new([0; 32]);
        OsRng
            .try_fill_bytes(key.as_mut())
            .map_err(|_| VaultError::Random)?;
        self.keys.store(&key)?;
        // Never persist ciphertext before confirming the OS stored its key.
        let stored = self.keys.load()?.ok_or(VaultError::MissingKey)?;
        if stored.as_ref() != key.as_ref() {
            return Err(VaultError::InvalidKey);
        }
        Ok(key)
    }

    fn write(&self, plaintext: &[u8], key: &[u8; 32]) -> Result<(), VaultError> {
        let pending = self.stage(plaintext, key)?;
        pending
            .persist(self.path())
            .map_err(|error| VaultError::Io(error.error))?;
        #[cfg(unix)]
        File::open(&self.directory)?.sync_all()?;
        Ok(())
    }

    fn stage(
        &self,
        plaintext: &[u8],
        key: &[u8; 32],
    ) -> Result<tempfile::NamedTempFile, VaultError> {
        let mut nonce = [0; NONCE_BYTES];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| VaultError::Random)?;
        let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| VaultError::InvalidKey)?;
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad: HEADER,
                },
            )
            .map_err(|_| VaultError::InvalidPayload)?;
        // Same-directory exclusive tempfile, 0600 on Unix. Only encrypted bytes
        // reach disk. Persist replaces atomically (also on Windows).
        let mut pending = tempfile::NamedTempFile::new_in(&self.directory)?;
        pending.write_all(HEADER)?;
        pending.write_all(&nonce)?;
        pending.write_all(&ciphertext)?;
        pending.as_file().sync_all()?;
        Ok(pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct TestKeys(Arc<Mutex<KeyState>>);

    #[derive(Default)]
    struct KeyState {
        key: Option<MasterKey>,
        unavailable: bool,
        reject_write: bool,
        writes: usize,
    }

    impl MasterKeyStore for TestKeys {
        fn load(&self) -> Result<Option<MasterKey>, VaultError> {
            let state = self.0.lock().unwrap();
            if state.unavailable {
                return Err(VaultError::KeyringUnavailable);
            }
            Ok(state.key.clone())
        }
        fn store(&self, key: &[u8; 32]) -> Result<(), VaultError> {
            let mut state = self.0.lock().unwrap();
            if state.reject_write {
                return Err(VaultError::KeyringUnavailable);
            }
            state.key = Some(Zeroizing::new(*key));
            state.writes += 1;
            Ok(())
        }
    }

    fn setup() -> (tempfile::TempDir, TestKeys, Vault<TestKeys>) {
        let root = tempfile::tempdir().unwrap();
        let keys = TestKeys::default();
        let vault = Vault::new(root.path().join("auth"), keys.clone());
        (root, keys, vault)
    }

    fn secret(value: &str) -> Zeroizing<String> {
        Zeroizing::new(value.into())
    }

    #[test]
    fn large_unicode_cookie_survives_reopen_and_disk_contains_only_ciphertext() {
        let (root, keys, vault) = setup();
        let cookie = format!("synthetic_cookie={}", "测试-0123456789".repeat(600));
        assert!(cookie.len() > 4000);
        vault.set(SecretId::YtmCookie, secret(&cookie)).unwrap();
        vault
            .set(SecretId::SpotifyTokens, secret("synthetic-refresh-token"))
            .unwrap();
        let bytes = fs::read(vault.path()).unwrap();
        assert!(!bytes.windows(16).any(|chunk| chunk == b"synthetic_cookie"));
        assert!(!bytes
            .windows(23)
            .any(|chunk| chunk == b"synthetic-refresh-token"));
        drop(vault);
        let reopened = Vault::new(root.path().join("auth"), keys.clone());
        assert!(reopened.get(SecretId::YtmCookie).unwrap().unwrap().as_str() == cookie);
        assert_eq!(keys.0.lock().unwrap().writes, 1);
        assert_eq!(
            reopened.configured().unwrap(),
            [SecretId::YtmCookie, SecretId::SpotifyTokens]
        );
    }

    #[test]
    fn fresh_nonce_on_every_write_and_remove_keeps_other_credentials() {
        let (_root, _keys, vault) = setup();
        vault
            .set(SecretId::YtmCookie, secret("synthetic-cookie"))
            .unwrap();
        let first = fs::read(vault.path()).unwrap();
        vault
            .set(SecretId::YtmCookie, secret("synthetic-cookie"))
            .unwrap();
        let second = fs::read(vault.path()).unwrap();
        assert_ne!(&first[8..20], &second[8..20]);
        assert_ne!(first, second);
        vault
            .set(SecretId::SpotifyTokens, secret("synthetic-refresh"))
            .unwrap();
        vault.remove(SecretId::YtmCookie).unwrap();
        assert!(vault.get(SecretId::YtmCookie).unwrap().is_none());
        assert!(
            vault
                .get(SecretId::SpotifyTokens)
                .unwrap()
                .unwrap()
                .as_str()
                == "synthetic-refresh"
        );
        vault.remove(SecretId::SpotifyTokens).unwrap();
        assert!(vault.configured().unwrap().is_empty());
    }

    #[test]
    fn tampered_version_nonce_ciphertext_tag_and_truncation_never_overwrite_original() {
        let (_root, _keys, vault) = setup();
        vault
            .set(SecretId::YtmCookie, secret("synthetic-cookie"))
            .unwrap();
        let original = fs::read(vault.path()).unwrap();
        for offset in [0, 7, 8, 20, original.len() - 1] {
            let mut damaged = original.clone();
            damaged[offset] ^= 0x80;
            fs::write(vault.path(), &damaged).unwrap();
            assert!(vault.get(SecretId::YtmCookie).is_err());
            assert!(vault
                .set(SecretId::YtmCookie, secret("new-cookie"))
                .is_err());
            assert_eq!(fs::read(vault.path()).unwrap(), damaged);
        }
        for length in [0, 7, 20, original.len() - 1] {
            fs::write(vault.path(), &original[..length]).unwrap();
            assert!(vault.remove(SecretId::YtmCookie).is_err());
            assert_eq!(fs::read(vault.path()).unwrap(), original[..length]);
        }
    }

    #[test]
    fn missing_wrong_or_unavailable_key_is_not_replaced() {
        let (_root, keys, vault) = setup();
        vault
            .set(SecretId::YtmCookie, secret("synthetic-cookie"))
            .unwrap();
        let original = fs::read(vault.path()).unwrap();
        let key = keys.0.lock().unwrap().key.clone();
        keys.0.lock().unwrap().key = None;
        assert!(matches!(
            vault.get(SecretId::YtmCookie),
            Err(VaultError::MissingKey)
        ));
        assert!(matches!(
            vault.set(SecretId::YtmCookie, secret("new")),
            Err(VaultError::MissingKey)
        ));
        keys.0.lock().unwrap().key = Some(Zeroizing::new([7; 32]));
        assert!(matches!(
            vault.get(SecretId::YtmCookie),
            Err(VaultError::Authentication)
        ));
        keys.0.lock().unwrap().unavailable = true;
        assert!(matches!(
            vault.set(SecretId::YtmCookie, secret("new")),
            Err(VaultError::KeyringUnavailable)
        ));
        assert_eq!(fs::read(vault.path()).unwrap(), original);
        assert_eq!(keys.0.lock().unwrap().writes, 1);
        keys.0.lock().unwrap().unavailable = false;
        keys.0.lock().unwrap().key = key;
        assert!(vault.get(SecretId::YtmCookie).unwrap().is_some());
    }

    #[test]
    fn inaccessible_keyring_never_creates_plaintext_fallback_or_ciphertext_without_key() {
        let (_root, keys, vault) = setup();
        assert!(vault.configured().unwrap().is_empty());
        vault.remove(SecretId::YtmCookie).unwrap();
        assert_eq!(keys.0.lock().unwrap().writes, 0);
        keys.0.lock().unwrap().reject_write = true;
        assert!(matches!(
            vault.set(SecretId::YtmCookie, secret("synthetic")),
            Err(VaultError::KeyringUnavailable)
        ));
        assert!(!vault.path().exists());
        assert_eq!(fs::read_dir(&vault.directory).unwrap().count(), 1); // lock only
    }

    #[test]
    fn limits_reject_empty_oversized_and_combined_payloads_without_changing_disk() {
        let (_root, _keys, vault) = setup();
        assert!(matches!(
            vault.set(SecretId::YtmCookie, secret("")),
            Err(VaultError::InvalidPayload)
        ));
        assert!(matches!(
            vault.set(SecretId::YtmCookie, secret(&"x".repeat(MAX_PLAINTEXT + 1))),
            Err(VaultError::InvalidPayload)
        ));
        vault
            .set(SecretId::YtmCookie, secret(&"x".repeat(MAX_PLAINTEXT / 2)))
            .unwrap();
        let original = fs::read(vault.path()).unwrap();
        assert!(matches!(
            vault.set(
                SecretId::SpotifyTokens,
                secret(&"y".repeat(MAX_PLAINTEXT / 2))
            ),
            Err(VaultError::InvalidPayload)
        ));
        assert_eq!(fs::read(vault.path()).unwrap(), original);
        fs::write(vault.path(), vec![0; MAX_FILE + 1]).unwrap();
        assert!(matches!(vault.configured(), Err(VaultError::InvalidFormat)));
    }

    #[test]
    fn interrupted_atomic_write_preserves_old_file_and_cleans_staging() {
        let (_root, keys, vault) = setup();
        vault
            .set(SecretId::YtmCookie, secret("old-cookie"))
            .unwrap();
        let original = fs::read(vault.path()).unwrap();
        let key = keys.load().unwrap().unwrap();
        let pending = vault
            .stage(br#"{"ytm_cookie":"new-cookie"}"#, &key)
            .unwrap();
        let temporary_path = pending.path().to_path_buf();
        assert_eq!(fs::read(vault.path()).unwrap(), original);
        assert!(fs::read(&temporary_path).unwrap().starts_with(HEADER));
        drop(pending); // failure/crash before the atomic replacement
        assert!(!temporary_path.exists());
        assert!(vault.get(SecretId::YtmCookie).unwrap().unwrap().as_str() == "old-cookie");
        vault
            .set(SecretId::YtmCookie, secret("new-cookie"))
            .unwrap();
        assert!(vault.get(SecretId::YtmCookie).unwrap().unwrap().as_str() == "new-cookie");
    }

    #[test]
    fn independent_handles_serialize_and_reload_latest_disk_state() {
        let (root, keys, first) = setup();
        let second = Vault::new(root.path().join("auth"), keys);
        let lock = first.lock().unwrap();
        assert!(matches!(
            second.set(SecretId::YtmCookie, secret("cookie")),
            Err(VaultError::Busy)
        ));
        drop(lock);
        first.set(SecretId::YtmCookie, secret("cookie")).unwrap();
        second
            .set(SecretId::SpotifyTokens, secret("refresh"))
            .unwrap();
        assert_eq!(first.configured().unwrap().len(), 2);
        first.remove(SecretId::YtmCookie).unwrap();
        assert_eq!(second.configured().unwrap(), [SecretId::SpotifyTokens]);
    }

    #[cfg(unix)]
    #[test]
    fn credential_directory_and_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let (_root, _keys, vault) = setup();
        vault.set(SecretId::YtmCookie, secret("synthetic")).unwrap();
        assert_eq!(
            fs::metadata(&vault.directory).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for entry in fs::read_dir(&vault.directory).unwrap() {
            assert_eq!(
                entry.unwrap().metadata().unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }
}
