use std::{
    io::{Read, Seek, SeekFrom, Take},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

use stream_download::{
    http::{reqwest::Client, HttpStream},
    source::SourceStream,
    storage::temp::TempStorageProvider,
    Settings, StreamDownload,
};
use symphonia::core::io::MediaSource;
use tokio_util::sync::CancellationToken;
use url::Url;

const MAX_AUDIO_BYTES: u64 = 512 * 1024 * 1024;
const PREFETCH_BYTES: u64 = 512 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const RETRY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    #[error("audio URL must be a credential-free HTTP(S) URL")]
    InvalidUrl,
    #[error("stream initialization failed: {0}")]
    Initialize(String),
    #[error("audio stream exceeds the configured safety limit")]
    TooLarge,
    #[error("audio stream read failed: {0}")]
    Read(#[from] std::io::Error),
    #[error("audio stream load was superseded")]
    Cancelled,
    #[error("audio stream request timed out")]
    Timeout,
    #[error("audio stream decode failed: {0}")]
    Decode(String),
}

/// A stream-download reader exposed as Symphonia's seekable media source. The
/// decoder reads only the ranges it needs; the download task continues in the
/// background and is cancelled when the generation changes or the source is
/// dropped. The mutex is only the adapter required by MediaSource's Sync bound;
/// no player-engine lock is held while reading or waiting for network bytes.
struct ProgressiveSource {
    reader: std::sync::Mutex<StreamDownload<TempStorageProvider>>,
    cancellation: CancellationToken,
    timed_out: Arc<AtomicBool>,
    too_large: Arc<AtomicBool>,
    watcher_done: Arc<AtomicBool>,
    watcher: Option<thread::JoinHandle<()>>,
}

impl Read for ProgressiveSource {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut reader = self
            .reader
            .lock()
            .map_err(|_| std::io::Error::other("stream reader lock poisoned"))?;
        let position = reader.stream_position()?;
        if position >= MAX_AUDIO_BYTES {
            self.too_large.store(true, Ordering::Release);
            return Err(std::io::Error::other(
                "audio stream exceeds configured limit",
            ));
        }
        let length = buffer.len().min((MAX_AUDIO_BYTES - position) as usize);
        reader.read(&mut buffer[..length])
    }
}

impl Seek for ProgressiveSource {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        let mut reader = self
            .reader
            .lock()
            .map_err(|_| std::io::Error::other("stream reader lock poisoned"))?;
        let target = match position {
            SeekFrom::Start(position) => position,
            SeekFrom::Current(delta) => reader.stream_position()?.saturating_add_signed(delta),
            SeekFrom::End(delta) => reader
                .content_length()
                .ok_or_else(|| std::io::Error::other("stream length is unknown"))?
                .saturating_add_signed(delta),
        };
        if target > MAX_AUDIO_BYTES {
            self.too_large.store(true, Ordering::Release);
            return Err(std::io::Error::other(
                "audio stream exceeds configured limit",
            ));
        }
        reader.seek(SeekFrom::Start(target))
    }
}

impl MediaSource for ProgressiveSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.reader.lock().ok()?.content_length()
    }
}

impl Drop for ProgressiveSource {
    fn drop(&mut self) {
        self.cancellation.cancel();
        self.watcher_done.store(true, Ordering::Release);
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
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
    download_bounded_with_limit(
        value,
        generation,
        expected_generation,
        MAX_AUDIO_BYTES,
        PREFETCH_BYTES,
    )
}

pub fn download_with_headers(
    value: &str,
    headers: std::collections::BTreeMap<String, String>,
    generation: Arc<AtomicU64>,
    expected: u64,
) -> Result<Vec<u8>, StreamError> {
    if generation.load(Ordering::Acquire) != expected {
        return Err(StreamError::Cancelled);
    }
    let url = validate_audio_url(value)?;
    tauri::async_runtime::block_on(download_bounded_async(
        url,
        generation,
        expected,
        MAX_AUDIO_BYTES,
        PREFETCH_BYTES,
        CONNECT_TIMEOUT,
        REQUEST_TIMEOUT,
        headers,
    ))
}

/// Decode directly from the bounded stream-download source. Unlike the legacy
/// byte-vector helper, this starts Symphonia as soon as the requested probe and
/// packet ranges are available and never materializes a second full-track copy.
pub fn decode_with_headers(
    value: &str,
    headers: std::collections::BTreeMap<String, String>,
    generation: Arc<AtomicU64>,
    expected: u64,
) -> Result<crate::audio::decoder::DecodedAudio, StreamError> {
    if generation.load(Ordering::Acquire) != expected {
        return Err(StreamError::Cancelled);
    }
    let url = validate_audio_url(value)?;
    let source = tauri::async_runtime::block_on(open_progressive(
        url,
        generation.clone(),
        expected,
        CONNECT_TIMEOUT,
        REQUEST_TIMEOUT,
        headers,
    ))?;
    let timed_out = Arc::clone(&source.timed_out);
    let too_large = Arc::clone(&source.too_large);
    let decode_generation = Arc::clone(&generation);
    let decoded = crate::audio::decoder::decode_cancellable_bounded(
        source,
        decode_generation.clone(),
        expected,
        512 * 1024 * 1024,
    );
    if decode_generation.load(Ordering::Acquire) != expected {
        return Err(StreamError::Cancelled);
    }
    if too_large.load(Ordering::Acquire) {
        return Err(StreamError::TooLarge);
    }
    if timed_out.load(Ordering::Acquire) {
        return Err(StreamError::Timeout);
    }
    decoded.map_err(|error| match error {
        crate::audio::decoder::DecodeError::Cancelled => StreamError::Cancelled,
        other => StreamError::Decode(other.to_string()),
    })
}

async fn open_progressive(
    url: Url,
    generation: Arc<AtomicU64>,
    expected_generation: u64,
    connect_timeout: Duration,
    request_timeout: Duration,
    headers: std::collections::BTreeMap<String, String>,
) -> Result<ProgressiveSource, StreamError> {
    let mut media_headers = stream_download::http::reqwest::header::HeaderMap::new();
    for (key, value) in headers {
        if ![
            "user-agent",
            "referer",
            "origin",
            "accept",
            "accept-language",
        ]
        .contains(&key.to_ascii_lowercase().as_str())
        {
            continue;
        }
        let name = stream_download::http::reqwest::header::HeaderName::from_bytes(key.as_bytes())
            .map_err(|_| StreamError::InvalidUrl)?;
        let value = stream_download::http::reqwest::header::HeaderValue::from_str(&value)
            .map_err(|_| StreamError::InvalidUrl)?;
        media_headers.insert(name, value);
    }
    let client = Client::builder()
        .default_headers(media_headers)
        .connect_timeout(connect_timeout)
        .timeout(request_timeout)
        .build()
        .map_err(|error| StreamError::Initialize(error.to_string()))?;
    let stream = HttpStream::new(client, url)
        .await
        .map_err(|error| StreamError::Initialize(error.to_string()))?;
    if stream
        .content_length()
        .is_some_and(|length| length > MAX_AUDIO_BYTES)
    {
        return Err(StreamError::TooLarge);
    }
    let too_large = Arc::new(AtomicBool::new(false));
    let progress_too_large = Arc::clone(&too_large);
    let reader = StreamDownload::from_stream(
        stream,
        TempStorageProvider::new(),
        Settings::default()
            .prefetch_bytes(PREFETCH_BYTES)
            .retry_timeout(RETRY_TIMEOUT)
            .on_progress(move |_, state, cancellation| {
                if state.current_chunk.end > MAX_AUDIO_BYTES {
                    progress_too_large.store(true, Ordering::Release);
                    cancellation.cancel();
                }
            }),
    )
    .await
    .map_err(|error| StreamError::Initialize(error.to_string()))?;
    let cancellation = reader.cancellation_token();
    let watcher_done = Arc::new(AtomicBool::new(false));
    let watcher_finished = Arc::clone(&watcher_done);
    let watcher_generation = Arc::clone(&generation);
    let watcher_cancel = cancellation.clone();
    let timed_out = Arc::new(AtomicBool::new(false));
    let watcher_timed_out = Arc::clone(&timed_out);
    let started = std::time::Instant::now();
    let watcher = thread::spawn(move || {
        while !watcher_finished.load(Ordering::Acquire) {
            if watcher_generation.load(Ordering::Acquire) != expected_generation {
                watcher_cancel.cancel();
                break;
            }
            if started.elapsed() >= request_timeout {
                watcher_timed_out.store(true, Ordering::Release);
                watcher_cancel.cancel();
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });
    Ok(ProgressiveSource {
        reader: std::sync::Mutex::new(reader),
        cancellation,
        timed_out,
        too_large,
        watcher_done,
        watcher: Some(watcher),
    })
}

#[allow(clippy::too_many_arguments)] // Explicit limits/timeouts are independently injected by transport tests.
async fn download_bounded_async(
    url: Url,
    generation: Arc<AtomicU64>,
    expected_generation: u64,
    max_bytes: u64,
    prefetch_bytes: u64,
    connect_timeout: Duration,
    request_timeout: Duration,
    headers: std::collections::BTreeMap<String, String>,
) -> Result<Vec<u8>, StreamError> {
    let mut media_headers = stream_download::http::reqwest::header::HeaderMap::new();
    for (key, value) in headers {
        if ![
            "user-agent",
            "referer",
            "origin",
            "accept",
            "accept-language",
        ]
        .contains(&key.to_ascii_lowercase().as_str())
        {
            continue;
        }
        let name = stream_download::http::reqwest::header::HeaderName::from_bytes(key.as_bytes())
            .map_err(|_| StreamError::InvalidUrl)?;
        let value = stream_download::http::reqwest::header::HeaderValue::from_str(&value)
            .map_err(|_| StreamError::InvalidUrl)?;
        media_headers.insert(name, value);
    }
    let client = Client::builder()
        .default_headers(media_headers)
        .connect_timeout(connect_timeout)
        .timeout(request_timeout)
        .build()
        .map_err(|error| StreamError::Initialize(error.to_string()))?;
    let stream = HttpStream::new(client, url)
        .await
        .map_err(|error| StreamError::Initialize(error.to_string()))?;
    let mut reader = StreamDownload::from_stream(
        stream,
        TempStorageProvider::new(),
        Settings::default()
            .prefetch_bytes(prefetch_bytes)
            .retry_timeout(RETRY_TIMEOUT),
    )
    .await
    .map_err(|error| StreamError::Initialize(error.to_string()))?;
    let cancelled = reader.cancellation_token();
    let watcher_done = Arc::new(AtomicBool::new(false));
    let watcher_finished = Arc::clone(&watcher_done);
    let watcher_generation = Arc::clone(&generation);
    let timed_out = Arc::new(AtomicBool::new(false));
    let watcher_timed_out = Arc::clone(&timed_out);
    let started = std::time::Instant::now();
    let watcher = thread::spawn(move || {
        while !watcher_finished.load(Ordering::Acquire) {
            if watcher_generation.load(Ordering::Acquire) != expected_generation {
                cancelled.cancel();
                break;
            }
            if started.elapsed() >= request_timeout {
                watcher_timed_out.store(true, Ordering::Release);
                cancelled.cancel();
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });
    let mut bytes = Vec::new();
    let mut bounded: Take<&mut StreamDownload<TempStorageProvider>> =
        (&mut reader).take(max_bytes.saturating_add(1));
    let read_result = bounded.read_to_end(&mut bytes);
    watcher_done.store(true, Ordering::Release);
    let _ = watcher.join();
    if generation.load(Ordering::Acquire) != expected_generation {
        return Err(StreamError::Cancelled);
    }
    if timed_out.load(Ordering::Acquire) {
        return Err(StreamError::Timeout);
    }
    read_result?;
    if bytes.len() as u64 > max_bytes {
        return Err(StreamError::TooLarge);
    }
    Ok(bytes)
}

fn download_bounded_with_limit(
    value: &str,
    generation: Arc<AtomicU64>,
    expected_generation: u64,
    max_bytes: u64,
    prefetch_bytes: u64,
) -> Result<Vec<u8>, StreamError> {
    download_bounded_with_timeouts(
        value,
        generation,
        expected_generation,
        max_bytes,
        prefetch_bytes,
        CONNECT_TIMEOUT,
        REQUEST_TIMEOUT,
    )
}

fn download_bounded_with_timeouts(
    value: &str,
    generation: Arc<AtomicU64>,
    expected_generation: u64,
    max_bytes: u64,
    prefetch_bytes: u64,
    connect_timeout: Duration,
    request_timeout: Duration,
) -> Result<Vec<u8>, StreamError> {
    if generation.load(Ordering::Acquire) != expected_generation {
        return Err(StreamError::Cancelled);
    }
    let url = validate_audio_url(value)?;
    tauri::async_runtime::block_on(download_bounded_async(
        url,
        generation,
        expected_generation,
        max_bytes,
        prefetch_bytes,
        connect_timeout,
        request_timeout,
        Default::default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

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

    /// Minimal deterministic HTTP fixture; the server can delay body chunks to
    /// exercise in-flight cancellation without reaching the public network.
    fn serve(
        status: &'static str,
        advertised_length: usize,
        body: Vec<u8>,
        chunk_delay: Duration,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture");
        let address = listener.local_addr().expect("fixture address");
        thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept client");
            let mut request = [0; 1024];
            let _ = socket.read(&mut request);
            write!(socket, "HTTP/1.1 {status}\r\nContent-Length: {advertised_length}\r\nConnection: close\r\n\r\n").expect("write headers");
            let _ = socket.flush();
            for chunk in body.chunks(256) {
                if !chunk_delay.is_zero() {
                    thread::sleep(chunk_delay);
                }
                if socket.write_all(chunk).is_err() {
                    break;
                }
                let _ = socket.flush();
            }
        });
        format!("http://{address}/audio")
    }

    #[test]
    fn localhost_stream_reads_successful_response_and_enforces_size_limit() {
        let url = serve("200 OK", 4, vec![1, 2, 3, 4], Duration::ZERO);
        let bytes = download_bounded_with_limit(&url, Arc::new(AtomicU64::new(1)), 1, 4, 1)
            .expect("read fixture response");
        assert_eq!(bytes, [1, 2, 3, 4]);

        let url = serve("200 OK", 8, vec![0; 8], Duration::ZERO);
        let error = download_bounded_with_limit(&url, Arc::new(AtomicU64::new(1)), 1, 4, 1)
            .expect_err("oversized payload must be rejected");
        assert!(matches!(error, StreamError::TooLarge));
    }

    #[test]
    fn localhost_http_errors_and_truncated_bodies_are_reported() {
        let url = serve("404 Not Found", 0, vec![], Duration::ZERO);
        assert!(matches!(
            download_bounded_with_limit(&url, Arc::new(AtomicU64::new(1)), 1, 16, 1,),
            Err(StreamError::Initialize(_))
        ));

        let url = serve("200 OK", 12, vec![1, 2, 3], Duration::ZERO);
        assert!(download_bounded_with_limit(&url, Arc::new(AtomicU64::new(1)), 1, 16, 1,).is_err());
    }

    #[test]
    fn stalled_http_body_is_bounded_by_the_request_timeout() {
        let url = serve("200 OK", 16, vec![1; 16], Duration::from_millis(500));
        let started = std::time::Instant::now();
        let result = download_bounded_with_timeouts(
            &url,
            Arc::new(AtomicU64::new(1)),
            1,
            1024,
            1,
            Duration::from_secs(1),
            Duration::from_millis(100),
        );
        assert!(matches!(result, Err(StreamError::Timeout)));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn progressive_source_rejects_advertised_audio_over_the_compressed_limit() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind oversized fixture");
        let address = listener.local_addr().expect("fixture address");
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept request");
            let mut request = [0; 1024];
            let _ = socket.read(&mut request);
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                MAX_AUDIO_BYTES + 1
            )
            .expect("write oversized headers");
            let _ = socket.flush();
        });
        let result = tauri::async_runtime::block_on(open_progressive(
            Url::parse(&format!("http://{address}/audio")).expect("fixture URL"),
            Arc::new(AtomicU64::new(1)),
            1,
            Duration::from_secs(1),
            Duration::from_secs(1),
            Default::default(),
        ));
        assert!(matches!(result, Err(StreamError::TooLarge)));
        server.join().expect("fixture server");
    }

    #[test]
    fn cancellation_interrupts_an_in_flight_local_response() {
        let url = serve(
            "200 OK",
            64 * 1024,
            vec![7; 64 * 1024],
            Duration::from_millis(20),
        );
        let generation = Arc::new(AtomicU64::new(1));
        let worker_generation = Arc::clone(&generation);
        let worker = thread::spawn(move || {
            download_bounded_with_limit(&url, worker_generation, 1, 128 * 1024, 1)
        });
        thread::sleep(Duration::from_millis(80));
        generation.store(2, Ordering::Release);
        let result = worker.join().expect("download worker");
        assert!(matches!(result, Err(StreamError::Cancelled)));
    }
}
