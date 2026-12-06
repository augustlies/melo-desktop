use std::io::{Read, Take};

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
pub fn download_bounded(value: &str) -> Result<Vec<u8>, StreamError> {
    let url = validate_audio_url(value)?;
    tauri::async_runtime::block_on(async move {
        let mut reader = StreamDownload::new_http(
            url,
            TempStorageProvider::new(),
            Settings::default().prefetch_bytes(PREFETCH_BYTES),
        )
        .await
        .map_err(|error| StreamError::Initialize(error.to_string()))?;
        let mut bytes = Vec::new();
        let mut bounded: Take<&mut StreamDownload<TempStorageProvider>> =
            (&mut reader).take(MAX_AUDIO_BYTES + 1);
        bounded.read_to_end(&mut bytes)?;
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
}
