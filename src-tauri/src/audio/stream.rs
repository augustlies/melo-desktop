use std::{
    io::{Read, Take},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

use stream_download::{storage::temp::TempStorageProvider, Settings, StreamDownload};
use url::Url;

const MAX_AUDIO_BYTES: u64 = 512 * 1024 * 1024;
const PREFETCH_BYTES: u64 = 512 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    #[error("audio URL must be a credential-free HTTP(S) URL")]
    InvalidUrl,
    #[error("stream initialization failed: {0}")]
    Initialize(String),
    #[error("audio stream exceeds the 512 MiB safety limit")]
    TooLarge,
    #[error("audio stream read failed: {0}")]
    Read(#[from] std::io::Error),
    #[error("audio stream load was superseded")]
    Cancelled,
}

/// Validate an ephemeral provider URL before any network access. Signed URLs may
/// contain query credentials, but URL userinfo and non-HTTP schemes are rejected.
pub fn validate_audio_url(value: &str) -> Result<Url, StreamError> {
    let url = Url::parse(value).map_err(|_| StreamError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(StreamError::InvalidUrl);
    }
    Ok(url)
}

/// Prefetch a network stream into stream-download's temporary storage, then
/// materialize a bounded payload for Symphonia. This is deliberately off the
/// async IPC executor; progressive decode is a later engine milestone.
pub fn download_bounded(
    value: &str,
    generation: Arc<AtomicU64>,
    expected_generation: u64,
) -> Result<Vec<u8>, StreamError> {
    if generation.load(Ordering::Acquire) != expected_generation {
        return Err(StreamError::Cancelled);
    }
    let url = validate_audio_url(value)?;
    tauri::async_runtime::block_on(async move {
        let mut reader = StreamDownload::new_http(
            url,
            TempStorageProvider::new(),
            Settings::default().prefetch_bytes(PREFETCH_BYTES),
        )
        .await
        .map_err(|error| StreamError::Initialize(error.to_string()))?;
        let cancelled = reader.cancellation_token();
        let watcher_done = Arc::new(AtomicBool::new(false));
        let watcher_finished = Arc::clone(&watcher_done);
        let watcher_generation = Arc::clone(&generation);
        let watcher = thread::spawn(move || {
            while !watcher_finished.load(Ordering::Acquire) {
                if watcher_generation.load(Ordering::Acquire) != expected_generation {
                    cancelled.cancel();
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        });
        let mut bytes = Vec::new();
        let mut bounded: Take<&mut StreamDownload<TempStorageProvider>> =
            (&mut reader).take(MAX_AUDIO_BYTES + 1);
        let read_result = bounded.read_to_end(&mut bytes);
        watcher_done.store(true, Ordering::Release);
        let _ = watcher.join();
        if generation.load(Ordering::Acquire) != expected_generation {
            return Err(StreamError::Cancelled);
        }
        read_result?;
        if bytes.len() as u64 > MAX_AUDIO_BYTES {
            return Err(StreamError::TooLarge);
        }
        Ok(bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_signed_http_stream_urls_without_persisting_them() {
        let url = validate_audio_url("https://cdn.example/audio?signature=ephemeral")
            .expect("valid signed URL");
        assert_eq!(url.host_str(), Some("cdn.example"));
        assert!(validate_audio_url("file:///tmp/audio.flac").is_err());
        assert!(validate_audio_url("https://user:pass@cdn.example/audio").is_err());
        assert!(validate_audio_url("not a URL").is_err());
    }

    #[test]
    fn superseded_stream_is_cancelled_before_network_access() {
        let generation = Arc::new(AtomicU64::new(2));
        let error = download_bounded("https://example.invalid/audio", generation, 1)
            .expect_err("stale generation should not start a request");
        assert!(matches!(error, StreamError::Cancelled));
    }
}
