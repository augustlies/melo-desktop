use std::{
    io::{Read, Seek, SeekFrom, Take, Write},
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
    storage::{temp::TempStorageProvider, StorageProvider},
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

fn size_limit_error() -> std::io::Error {
    std::io::Error::other("audio stream exceeds configured limit")
}

/// Progress callbacks run after storage writes. Enforce the compressed-byte
/// ceiling here so an unknown-length response cannot overshoot on disk by an
/// arbitrarily large HTTP chunk, including after a sparse Range seek.
struct LimitedStorage {
    temporary: TempStorageProvider,
    max_bytes: u64,
    too_large: Arc<AtomicBool>,
}

struct LimitedWriter {
    file: std::fs::File,
    max_bytes: u64,
    too_large: Arc<AtomicBool>,
}

impl StorageProvider for LimitedStorage {
    type Reader = <TempStorageProvider as StorageProvider>::Reader;
    type Writer = LimitedWriter;

    fn into_reader_writer(
        self,
        content_length: Option<u64>,
    ) -> std::io::Result<(Self::Reader, Self::Writer)> {
        let (reader, file) = self.temporary.into_reader_writer(content_length)?;
        Ok((
            reader,
            LimitedWriter {
                file,
                max_bytes: self.max_bytes,
                too_large: self.too_large,
            },
        ))
    }
}

impl Write for LimitedWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let position = self.file.stream_position()?;
        if !buffer.is_empty()
            && position
                .checked_add(buffer.len() as u64)
                .is_none_or(|end| end > self.max_bytes)
        {
            self.too_large.store(true, Ordering::Release);
            return Err(size_limit_error());
        }
        self.file.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Seek for LimitedWriter {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(position)
    }
}

/// stream-download awaits Range/reconnect headers inside its download loop,
/// outside that loop's cancellation select. Fence the HTTP requests themselves,
/// including the initial headers, with the same generation and total deadline.
#[derive(Clone)]
struct LoadClient {
    inner: Client,
    generation: Arc<AtomicU64>,
    expected: u64,
    started: std::time::Instant,
    timeout: Duration,
    timed_out: Arc<AtomicBool>,
    cancellation: CancellationToken,
    private_origin: Option<url::Origin>,
}

impl LoadClient {
    fn check(&self) -> std::io::Result<()> {
        if self.generation.load(Ordering::Acquire) != self.expected {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "audio stream load was superseded",
            ));
        }
        if self.started.elapsed() >= self.timeout {
            self.timed_out.store(true, Ordering::Release);
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "audio stream request timed out",
            ));
        }
        if self.cancellation.is_cancelled() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "audio stream was closed",
            ));
        }
        Ok(())
    }

    fn check_url(&self, url: &Url) -> std::io::Result<()> {
        self.check()?;
        if self.private_origin.as_ref().is_some_and(|origin| {
            *origin != url.origin()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.fragment().is_some()
        }) {
            return Err(std::io::Error::other(
                "Media URL must stay on the configured server origin",
            ));
        }
        Ok(())
    }

    async fn media(&self, url: &Url, range: Option<String>) -> std::io::Result<reqwest::Response> {
        self.check_url(url)?;
        let mut request = self.inner.get(url.clone());
        if let Some(range) = range {
            request = request.header("range", range);
        }
        let response = self.send(request).await?;
        if self.private_origin.is_some()
            && response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| {
                    let value = value.to_ascii_lowercase();
                    value.contains("json") || value.contains("xml") || value.contains("text/html")
                })
        {
            return Err(std::io::Error::other(
                "Source returned an error document instead of audio",
            ));
        }
        Ok(response)
    }

    async fn send(
        &self,
        request: stream_download::http::reqwest::RequestBuilder,
    ) -> std::io::Result<stream_download::http::reqwest::Response> {
        self.check()?;
        let response = request.send();
        tokio::pin!(response);
        loop {
            tokio::select! {
                result = &mut response => {
                    self.check()?;
                    let response = result.map_err(|error| {
                        if error.is_timeout() {
                            self.timed_out.store(true, Ordering::Release);
                            std::io::Error::new(std::io::ErrorKind::TimedOut, "audio stream request timed out")
                        } else {
                            std::io::Error::other(if self.private_origin.is_some() { error.without_url() } else { error })
                        }
                    })?;
                    if self.private_origin.is_some() && !response.status().is_success() {
                        return Err(std::io::Error::other(format!("Source HTTP {}", response.status().as_u16())));
                    }
                    return Ok(response);
                }
                () = tokio::time::sleep(Duration::from_millis(5)) => self.check()?,
                () = self.cancellation.cancelled() => self.check()?,
            }
        }
    }
}

// stream-download records Url::Display in its tracing span. Signed queries and
// Subsonic authentication must never become diagnostics, even at debug level.
struct MediaUrl(Url);
impl std::fmt::Display for MediaUrl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("[audio resource]")
    }
}

impl stream_download::http::Client for LoadClient {
    type Url = MediaUrl;
    type Headers = stream_download::http::reqwest::header::HeaderMap;
    type Response = stream_download::http::reqwest::Response;
    type Error = std::io::Error;

    fn create() -> Self {
        Self {
            inner: Client::new(),
            generation: Arc::new(AtomicU64::new(0)),
            expected: 0,
            started: std::time::Instant::now(),
            timeout: REQUEST_TIMEOUT,
            timed_out: Arc::new(AtomicBool::new(false)),
            cancellation: CancellationToken::new(),
            private_origin: None,
        }
    }

    async fn get(&self, url: &MediaUrl) -> Result<Self::Response, Self::Error> {
        self.media(&url.0, None).await
    }

    async fn get_range(
        &self,
        url: &MediaUrl,
        start: u64,
        end: Option<u64>,
    ) -> Result<Self::Response, Self::Error> {
        let range = match end {
            Some(end) => format!("bytes={start}-{end}"),
            None => format!("bytes={start}-"),
        };
        self.media(&url.0, Some(range)).await
    }
}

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
/// decoder reads the ranges it needs; after a seek reaches EOF, unrequested
/// gaps wait for reader demand. Downloading is cancelled when the generation
/// changes or the source is dropped. The mutex adapts MediaSource's Sync bound;
/// no player-engine lock is held while reading or waiting for network bytes.
struct ProgressiveSource {
    reader: std::sync::Mutex<StreamDownload<LimitedStorage>>,
    cancellation: CancellationToken,
    timed_out: Arc<AtomicBool>,
    too_large: Arc<AtomicBool>,
    watcher: tokio::task::JoinHandle<()>,
    requests: LoadClient,
    position: u64,
    max_bytes: u64,
}

impl ProgressiveSource {
    fn check(&self) -> std::io::Result<()> {
        self.requests.check().map_err(|error| {
            // Interrupted is retryable to Read::read_exact/read_to_end and
            // decoder probes. A superseded/closed source never becomes usable
            // again: retrying it can spin forever and occupy the loading lane.
            if error.kind() == std::io::ErrorKind::Interrupted {
                std::io::Error::new(std::io::ErrorKind::ConnectionAborted, error)
            } else {
                error
            }
        })?;
        if self.too_large.load(Ordering::Acquire) {
            return Err(size_limit_error());
        }
        Ok(())
    }
}

impl Read for ProgressiveSource {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        self.check()?;
        let mut reader = self
            .reader
            .lock()
            .map_err(|_| std::io::Error::other("stream reader lock poisoned"))?;
        let position = self.position;
        if position == self.max_bytes {
            // Exact-size files are valid. For unknown lengths, wait for EOF
            // (or the bounded writer's overflow error) under the same deadline
            // and generation. Never expose a byte beyond the ceiling.
            let result = reader.read(&mut [0; 1]);
            self.check()?;
            return match result? {
                0 => Ok(0),
                _ => {
                    self.too_large.store(true, Ordering::Release);
                    Err(size_limit_error())
                }
            };
        }
        let length = buffer.len().min((self.max_bytes - position) as usize);
        let result = reader.read(&mut buffer[..length]);
        self.check()?;
        let read = result?;
        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for ProgressiveSource {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.check()?;
        // Querying a cursor is local. The underlying stream's Seek(Current(0))
        // can otherwise start a Range request before any data is cached.
        if matches!(position, SeekFrom::Current(0)) {
            return Ok(self.position);
        }
        let mut reader = self
            .reader
            .lock()
            .map_err(|_| std::io::Error::other("stream reader lock poisoned"))?;
        let target = match position {
            SeekFrom::Start(position) => position,
            SeekFrom::Current(delta) => {
                self.position.checked_add_signed(delta).ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid stream seek")
                })?
            }
            SeekFrom::End(delta) => reader
                .content_length()
                .ok_or_else(|| std::io::Error::other("stream length is unknown"))?
                .checked_add_signed(delta)
                .ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid stream seek")
                })?,
        };
        if target > self.max_bytes {
            self.too_large.store(true, Ordering::Release);
            return Err(size_limit_error());
        }
        if target == self.position {
            return Ok(target);
        }
        let result = reader.seek(SeekFrom::Start(target));
        self.check()?;
        self.position = result?;
        Ok(self.position)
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
        self.requests.cancellation.cancel();
        self.cancellation.cancel();
        // Abort schedules destruction of the monitor on the shared runtime;
        // never join/sleep on the loading worker while rapidly switching tracks.
        self.watcher.abort();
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

/// Backend-only authenticated load context. Resolution, initial headers, Range
/// requests and cached reads share one generation and total deadline. This is
/// deliberately separate from the public provider-header allowlist.
pub(crate) struct PrivateLoad {
    requests: LoadClient,
}

impl PrivateLoad {
    pub(crate) fn new(
        origin: url::Origin,
        headers: reqwest::header::HeaderMap,
        generation: Arc<AtomicU64>,
        expected: u64,
        started: std::time::Instant,
        timeout: Duration,
    ) -> Result<Self, String> {
        let inner = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(headers)
            .connect_timeout(Duration::from_secs(5))
            .timeout(timeout)
            .user_agent("Melo/0.1")
            .build()
            .map_err(|_| "Unable to initialize source HTTP client")?;
        let load = Self {
            requests: LoadClient {
                inner,
                generation,
                expected,
                started,
                timeout,
                timed_out: Arc::new(AtomicBool::new(false)),
                cancellation: CancellationToken::new(),
                private_origin: Some(origin),
            },
        };
        load.check()?;
        Ok(load)
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        self.requests.check().map_err(|error| error.to_string())
    }

    pub(crate) fn json(&self, url: Url, max_bytes: u64) -> Result<serde_json::Value, String> {
        tauri::async_runtime::block_on(async {
            self.requests
                .check_url(&url)
                .map_err(|error| error.to_string())?;
            let mut response = self
                .requests
                .send(self.requests.inner.get(url))
                .await
                .map_err(|error| error.to_string())?;
            if response
                .content_length()
                .is_some_and(|length| length > max_bytes)
            {
                return Err("Source JSON exceeds 2 MiB".into());
            }
            let mut bytes = Vec::new();
            loop {
                self.check()?;
                let chunk = response.chunk();
                tokio::pin!(chunk);
                let next = loop {
                    tokio::select! {
                        result = &mut chunk => {
                            self.check()?;
                            break result.map_err(|error| {
                                if error.is_timeout() { "audio stream request timed out" } else { "Unable to read source JSON" }
                            })?;
                        },
                        () = tokio::time::sleep(Duration::from_millis(5)) => self.check()?,
                    }
                };
                self.check()?;
                let Some(chunk) = next else { break };
                if bytes.len() as u64 + chunk.len() as u64 > max_bytes {
                    return Err("Source JSON exceeds 2 MiB".into());
                }
                bytes.extend_from_slice(&chunk);
            }
            serde_json::from_slice(&bytes).map_err(|_| "Invalid source JSON".into())
        })
    }

    pub(crate) fn decode(
        &self,
        url: Url,
        max_bytes: u64,
    ) -> Result<crate::audio::decoder::DecodedAudio, String> {
        let source = tauri::async_runtime::block_on(open_progressive_with_client(
            max_bytes,
            url,
            self.requests.clone(),
            TempStorageProvider::new(),
        ))
        .map_err(|error| self.safe_error(error))?;
        decode_progressive(
            source,
            Arc::clone(&self.requests.generation),
            self.requests.expected,
        )
        .map_err(|error| self.safe_error(error))
    }

    fn safe_error(&self, error: StreamError) -> String {
        // Decoder/transport errors can include an authenticated URL or a server
        // document. Only bounded, local diagnostics may cross the IPC boundary.
        match error {
            StreamError::Cancelled | StreamError::Timeout | StreamError::TooLarge => {
                error.to_string()
            }
            _ => "Unable to load or decode source audio".into(),
        }
    }
}

impl Drop for PrivateLoad {
    fn drop(&mut self) {
        self.requests.cancellation.cancel();
    }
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
        MAX_AUDIO_BYTES,
        url,
        generation.clone(),
        expected,
        CONNECT_TIMEOUT,
        REQUEST_TIMEOUT,
        headers,
    ))?;
    decode_progressive(source, generation, expected)
}

fn decode_progressive(
    source: ProgressiveSource,
    generation: Arc<AtomicU64>,
    expected: u64,
) -> Result<crate::audio::decoder::DecodedAudio, StreamError> {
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

#[allow(clippy::too_many_arguments)] // Tests inject a small compressed-byte ceiling.
async fn open_progressive(
    max_bytes: u64,
    url: Url,
    generation: Arc<AtomicU64>,
    expected_generation: u64,
    connect_timeout: Duration,
    request_timeout: Duration,
    headers: std::collections::BTreeMap<String, String>,
) -> Result<ProgressiveSource, StreamError> {
    open_progressive_with_storage(
        max_bytes,
        url,
        generation,
        expected_generation,
        connect_timeout,
        request_timeout,
        headers,
        TempStorageProvider::new(),
    )
    .await
}

#[allow(clippy::too_many_arguments)] // Isolated resource tests supply their own temporary directory.
async fn open_progressive_with_storage(
    max_bytes: u64,
    url: Url,
    generation: Arc<AtomicU64>,
    expected_generation: u64,
    connect_timeout: Duration,
    request_timeout: Duration,
    headers: std::collections::BTreeMap<String, String>,
    temporary: TempStorageProvider,
) -> Result<ProgressiveSource, StreamError> {
    let started = std::time::Instant::now();
    if generation.load(Ordering::Acquire) != expected_generation {
        return Err(StreamError::Cancelled);
    }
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
    let timed_out = Arc::new(AtomicBool::new(false));
    let requests = LoadClient {
        inner: client,
        generation: Arc::clone(&generation),
        expected: expected_generation,
        started,
        timeout: request_timeout,
        timed_out: Arc::clone(&timed_out),
        cancellation: CancellationToken::new(),
        private_origin: None,
    };
    open_progressive_with_client(max_bytes, url, requests, temporary).await
}

async fn open_progressive_with_client(
    max_bytes: u64,
    url: Url,
    requests: LoadClient,
    temporary: TempStorageProvider,
) -> Result<ProgressiveSource, StreamError> {
    let generation = Arc::clone(&requests.generation);
    let expected_generation = requests.expected;
    let timed_out = Arc::clone(&requests.timed_out);
    let started = requests.started;
    let request_timeout = requests.timeout;
    let stream = HttpStream::new(requests.clone(), MediaUrl(url))
        .await
        .map_err(|error| {
            if generation.load(Ordering::Acquire) != expected_generation {
                StreamError::Cancelled
            } else if timed_out.load(Ordering::Acquire) {
                StreamError::Timeout
            } else {
                StreamError::Initialize(error.to_string())
            }
        })?;
    if stream
        .content_length()
        .is_some_and(|length| length > max_bytes)
    {
        return Err(StreamError::TooLarge);
    }
    let too_large = Arc::new(AtomicBool::new(false));
    let reader = StreamDownload::from_stream(
        stream,
        LimitedStorage {
            temporary,
            max_bytes,
            too_large: Arc::clone(&too_large),
        },
        Settings::default()
            // The decoder already requests its own probe/packet ranges. Avoid
            // withholding small reads behind a half-megabyte prefetch barrier.
            .prefetch_bytes(0)
            // WebM validation seeks to the tail, then restores the beginning.
            // Leave skipped payloads alone until the decoder requests them.
            .defer_gap_downloads(true)
            .retry_timeout(RETRY_TIMEOUT),
    )
    .await
    .map_err(|error| StreamError::Initialize(error.to_string()))?;
    let cancellation = reader.cancellation_token();
    let watcher_generation = Arc::clone(&generation);
    let watcher_cancel = cancellation.clone();
    let watcher_timed_out = Arc::clone(&timed_out);
    let watcher_requests = requests.cancellation.clone();
    let watcher = tokio::spawn(async move {
        loop {
            if watcher_generation.load(Ordering::Acquire) != expected_generation {
                watcher_requests.cancel();
                watcher_cancel.cancel();
                break;
            }
            if started.elapsed() >= request_timeout {
                watcher_timed_out.store(true, Ordering::Release);
                watcher_requests.cancel();
                watcher_cancel.cancel();
                break;
            }
            tokio::select! {
                // A completed download needs no monitor; cached reads still
                // validate the generation/deadline through LoadClient::check.
                () = watcher_cancel.cancelled() => break,
                () = watcher_requests.cancelled() => break,
                () = tokio::time::sleep(Duration::from_millis(5)) => {},
            }
        }
    });
    Ok(ProgressiveSource {
        reader: std::sync::Mutex::new(reader),
        cancellation,
        timed_out,
        too_large,
        watcher,
        requests,
        position: 0,
        max_bytes,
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
        sync::mpsc,
    };

    fn request(socket: &mut std::net::TcpStream) -> String {
        // Accepted sockets can inherit a nonblocking listener on Windows.
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            bytes.push(byte[0]);
            assert!(bytes.len() < 8192);
        }
        String::from_utf8(bytes).unwrap().to_ascii_lowercase()
    }

    // A seekable server with bounded responses. The initial body pauses after
    // 64 KiB; Range responses end normally, including a one-chunk EOF tail.
    struct RangeFixture {
        url: Url,
        requests: Arc<std::sync::Mutex<Vec<(usize, usize)>>>,
        stop: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl RangeFixture {
        fn new(bytes: Vec<u8>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url =
                Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
            listener.set_nonblocking(true).unwrap();
            let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
            let observed = requests.clone();
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            let worker = thread::spawn(move || {
                let bytes = Arc::new(bytes);
                let mut workers = Vec::new();
                while !stopped.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut socket, _)) => {
                            let bytes = bytes.clone();
                            let observed = observed.clone();
                            let stopped = stopped.clone();
                            workers.push(thread::spawn(move || {
                                socket.set_nonblocking(false).unwrap();
                                socket.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                                let mut headers = Vec::new();
                                while !headers.ends_with(b"\r\n\r\n") {
                                    let mut byte = [0];
                                    if socket.read_exact(&mut byte).is_err() { return; }
                                    headers.push(byte[0]);
                                    assert!(headers.len() < 8192);
                                }
                                let headers = String::from_utf8(headers).unwrap().to_ascii_lowercase();
                                let range = headers.lines().find_map(|line| line.strip_prefix("range: bytes="));
                                let start = range.map_or(0, |range| range.split('-').next().unwrap().parse::<usize>().unwrap());
                                let end = (start + 64 * 1024).min(bytes.len());
                                assert!(start < end);
                                socket.set_write_timeout(Some(Duration::from_secs(1))).unwrap();
                                let response = if range.is_some() {
                                    write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", end - start, start, end - 1, bytes.len())
                                } else {
                                    write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", bytes.len())
                                };
                                if response.is_err() { return; }
                                let sent = socket.write_all(&bytes[start..end]).is_ok();
                                observed.lock().unwrap().push((start, if sent { end - start } else { 0 }));
                                if range.is_none() {
                                    while !stopped.load(Ordering::Acquire) {
                                        thread::sleep(Duration::from_millis(2));
                                    }
                                }
                            }));
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2))
                        }
                        Err(error) => panic!("range fixture: {error}"),
                    }
                }
                for worker in workers {
                    worker.join().unwrap();
                }
            });
            Self {
                url,
                requests,
                stop,
                worker: Some(worker),
            }
        }

        fn snapshot(&self) -> Vec<(usize, usize)> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Drop for RangeFixture {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            self.worker.take().unwrap().join().unwrap();
        }
    }

    // Run in a child test process: process-wide thread counts otherwise include
    // unrelated parallel tests. Socket EOF, weak owners and the private cache
    // directory verify actual cleanup, not just a signalled cancellation token.
    #[test]
    fn rapid_remote_loads_release_connections_watchers_and_cache() {
        const CHILD: &str = "MELO_STREAM_RESOURCE_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "audio::stream::tests::rapid_remote_loads_release_connections_watchers_and_cache", "--nocapture"])
                .env(CHILD, "1")
                .status().unwrap();
            assert!(
                status.success(),
                "isolated remote resource regression failed"
            );
            return;
        }
        const BATCH: usize = 64;
        const ROUNDS: usize = 4;
        let cache = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = active.clone();
        let server = thread::spawn(move || {
            let mut sockets = Vec::new();
            while !stopped.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        request(&mut socket);
                        write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\nx").unwrap();
                        socket.set_nonblocking(true).unwrap();
                        sockets.push(socket);
                        observed.fetch_add(1, Ordering::AcqRel);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => panic!("accept: {e}"),
                }
                sockets.retain_mut(|socket| match socket.read(&mut [0; 1]) {
                    Ok(0) => {
                        observed.fetch_sub(1, Ordering::AcqRel);
                        false
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::ConnectionReset
                                | std::io::ErrorKind::ConnectionAborted
                        ) =>
                    {
                        observed.fetch_sub(1, Ordering::AcqRel);
                        false
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => true,
                    other => panic!("unexpected client bytes/close: {other:?}"),
                });
                thread::sleep(Duration::from_millis(1));
            }
        });
        let open = |generation| {
            tauri::async_runtime::block_on(open_progressive_with_storage(
                MAX_AUDIO_BYTES,
                url.clone(),
                generation,
                1,
                Duration::from_secs(2),
                Duration::from_secs(20),
                Default::default(),
                TempStorageProvider::new_in(cache.path()),
            ))
            .unwrap()
        };
        // Warm the shared runtime/client machinery before taking a baseline.
        drop(open(Arc::new(AtomicU64::new(1))));
        let wait = |condition: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + Duration::from_secs(3);
            while !condition() {
                assert!(
                    std::time::Instant::now() < end,
                    "resources survived cancellation/drop"
                );
                thread::sleep(Duration::from_millis(2));
            }
        };
        wait(&|| active.load(Ordering::Acquire) == 0);
        #[cfg(target_os = "linux")]
        let threads_before = std::fs::read_dir("/proc/self/task").unwrap().count();
        #[cfg(target_os = "linux")]
        let mut thread_growth = 0;
        #[cfg(not(target_os = "linux"))]
        let thread_growth = "not measured on this platform";
        for round in 0..ROUNDS {
            let mut sources = Vec::new();
            let mut owners = Vec::new();
            for _ in 0..BATCH {
                let generation = Arc::new(AtomicU64::new(1));
                owners.push(Arc::downgrade(&generation));
                let mut source = open(generation);
                let mut prefix = [0];
                source.read_exact(&mut prefix).unwrap();
                assert_eq!(prefix, [b'x']);
                sources.push(source);
            }
            assert_eq!(active.load(Ordering::Acquire), BATCH);
            assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), BATCH);
            #[cfg(target_os = "linux")]
            {
                thread_growth = thread_growth.max(
                    std::fs::read_dir("/proc/self/task")
                        .unwrap()
                        .count()
                        .saturating_sub(threads_before),
                );
            }
            if round % 2 == 0 {
                for owner in &owners {
                    owner.upgrade().unwrap().store(2, Ordering::Release);
                }
                for source in &mut sources {
                    assert_eq!(
                        source.read(&mut [0; 1]).unwrap_err().kind(),
                        std::io::ErrorKind::ConnectionAborted
                    );
                    assert_eq!(
                        source.seek(SeekFrom::Start(0)).unwrap_err().kind(),
                        std::io::ErrorKind::ConnectionAborted
                    );
                }
                // Supersession must close stalled bodies even while the old
                // source is still retained by its decoding worker.
                wait(&|| {
                    active.load(Ordering::Acquire) == 0
                        && sources.iter().all(|source| source.watcher.is_finished())
                });
            }
            drop(sources);
            wait(&|| {
                active.load(Ordering::Acquire) == 0
                    && owners.iter().all(|owner| owner.upgrade().is_none())
                    && std::fs::read_dir(cache.path()).unwrap().next().is_none()
            });
        }
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        println!("Remote cleanup: {} loads, peak {} sockets/cache files, final 0 sockets/cache/owners, OS thread growth {}", BATCH * ROUNDS, BATCH, thread_growth);
        #[cfg(target_os = "linux")]
        assert!(
            thread_growth < 8,
            "per-load watcher threads grew by {thread_growth}"
        );
    }

    #[test]
    fn cancelled_cached_read_exact_is_terminal_instead_of_retrying_forever() {
        let url = serve("200 OK", 4, vec![1, 2, 3, 4], Duration::ZERO);
        let generation = Arc::new(AtomicU64::new(1));
        let mut source = tauri::async_runtime::block_on(open_progressive(
            MAX_AUDIO_BYTES,
            Url::parse(&url).unwrap(),
            generation.clone(),
            1,
            Duration::from_secs(1),
            Duration::from_secs(3),
            Default::default(),
        ))
        .unwrap();
        source.read_to_end(&mut Vec::new()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while !source.watcher.is_finished() {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        source.seek(SeekFrom::Start(0)).unwrap();
        generation.store(2, Ordering::Release);
        let (done, completed) = mpsc::channel();
        let worker = thread::spawn(move || {
            done.send(source.read_exact(&mut [0; 1])).unwrap();
        });
        let early = completed.recv_timeout(Duration::from_millis(100));
        // Release an old Interrupted retry loop so the failing regression also
        // joins cleanly. Production generations never revert.
        generation.store(1, Ordering::Release);
        if early.is_err() {
            completed
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap();
        }
        worker.join().unwrap();
        assert_eq!(
            early
                .expect("read_exact retried cancellation forever")
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::ConnectionAborted
        );
    }
    #[test]
    fn completed_download_releases_monitor_but_keeps_cached_reads_fenced() {
        let url = serve("200 OK", 4, vec![1, 2, 3, 4], Duration::ZERO);
        let generation = Arc::new(AtomicU64::new(1));
        let mut source = tauri::async_runtime::block_on(open_progressive(
            MAX_AUDIO_BYTES,
            Url::parse(&url).unwrap(),
            generation.clone(),
            1,
            Duration::from_secs(1),
            Duration::from_secs(3),
            Default::default(),
        ))
        .unwrap();
        let mut bytes = Vec::new();
        source.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, [1, 2, 3, 4]);
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while !source.watcher.is_finished() {
            assert!(
                std::time::Instant::now() < deadline,
                "completed download retained its monitor"
            );
            thread::sleep(Duration::from_millis(2));
        }
        source.seek(SeekFrom::Start(0)).unwrap();
        source.read_exact(&mut [0; 4]).unwrap();
        generation.store(2, Ordering::Release);
        assert_eq!(
            source.seek(SeekFrom::Start(0)).unwrap_err().kind(),
            std::io::ErrorKind::ConnectionAborted
        );
        assert_eq!(
            source.read(&mut [0; 1]).unwrap_err().kind(),
            std::io::ErrorKind::ConnectionAborted
        );
    }

    #[test]
    fn webm_scan_restore_and_decode_do_not_backfill_unrequested_void() {
        let original = include_bytes!("../../tests/fixtures/tone.webm");
        // Keep the original EBML header, Info, Tracks and audio Cluster. Omit
        // SeekHead/Cues (their offsets change) and update the Segment size.
        let mut bytes = original[..36].to_vec();
        bytes.extend_from_slice(&[0x18, 0x53, 0x80, 0x67]);
        bytes.extend_from_slice(&[0; 8]);
        bytes.extend_from_slice(&original[4147..4356]);
        bytes.extend_from_slice(&[0xec, 0x10, 0x80, 0, 0]); // 8 MiB Void
        bytes.resize(bytes.len() + 8 * 1024 * 1024, 0);
        let tail = bytes.len();
        bytes.extend_from_slice(&original[5419..9758]);
        let segment_size = (1_u64 << 56) | (bytes.len() as u64 - 48);
        bytes[40..48].copy_from_slice(&segment_size.to_be_bytes());
        let local = crate::audio::decoder::decode(std::io::Cursor::new(bytes.clone()));
        assert!(
            local.is_ok(),
            "synthetic container must decode locally: {local:?}"
        );
        let fixture = RangeFixture::new(bytes);
        let generation = Arc::new(AtomicU64::new(1));
        let mut source = tauri::async_runtime::block_on(open_progressive(
            MAX_AUDIO_BYTES,
            fixture.url.clone(),
            generation.clone(),
            1,
            Duration::from_secs(1),
            Duration::from_secs(3),
            Default::default(),
        ))
        .unwrap();
        let padding = super::super::webm::inspect(&mut source, &|| false).unwrap();
        assert_eq!(padding.frames(1, 12), (0, 168));
        assert_eq!(source.stream_position().unwrap(), 0);
        thread::sleep(Duration::from_millis(100));
        let after_scan = fixture.snapshot();
        assert_eq!(
            after_scan.len(),
            2,
            "unsolicited gap requests: {after_scan:?}"
        );
        assert_eq!(after_scan[0].0, 0);
        assert!(after_scan[1].0 >= tail);
        let decoded = crate::audio::decoder::decode_cancellable(source, generation, 1).unwrap();
        let reference =
            crate::audio::decoder::decode(std::io::Cursor::new(original.as_slice())).unwrap();
        assert_eq!(decoded.samples, reference.samples);
        assert_eq!(decoded.samples.len(), 12_000 * decoded.channels as usize);
        let after_decode = fixture.snapshot();
        // Symphonia requests one 64 KiB lookbehind before the Cluster. That
        // explicit decoder demand is allowed; unrelated early gaps are not.
        assert_eq!(after_decode.len(), 3);
        assert_eq!(after_decode[2].0, tail - 64 * 1024);
        assert!(after_decode.iter().map(|(_, size)| size).sum::<usize>() < 136 * 1024);
        println!("WebM scan/idle={after_scan:?}, decode={after_decode:?}, PCM frames=12000, skipped Void=8388608");
    }

    #[test]
    fn deferred_gaps_resume_for_reads_spanning_multiple_responses_and_exact_eof() {
        let bytes: Vec<_> = (0..512 * 1024).map(|index| (index % 251) as u8).collect();
        let fixture = RangeFixture::new(bytes.clone());
        let mut source = tauri::async_runtime::block_on(open_progressive(
            MAX_AUDIO_BYTES,
            fixture.url.clone(),
            Arc::new(AtomicU64::new(1)),
            1,
            Duration::from_secs(1),
            Duration::from_secs(3),
            Default::default(),
        ))
        .unwrap();
        // Cache the prefix, jump to EOF, then return without an uncached Seek:
        // Read itself must fetch the first missing byte and continue after each
        // short response. It must not return sparse-file zeros or deadlock.
        source.read_exact(&mut [0; 16]).unwrap();
        source.seek(SeekFrom::End(-16)).unwrap();
        let mut tail = [0; 16];
        source.read_exact(&mut tail).unwrap();
        assert_eq!(tail, bytes[bytes.len() - 16..]);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(fixture.snapshot().len(), 2);
        assert_eq!(source.read(&mut [0; 1]).unwrap(), 0);
        assert_eq!(source.seek(SeekFrom::End(0)).unwrap(), bytes.len() as u64);
        // End one response exactly where the previously cached tail begins,
        // while an unrelated earlier hole remains. The read target is in that
        // cached continuation, so it must wake without another HTTP response.
        let start = bytes.len() - 16 - 64 * 1024;
        source.seek(SeekFrom::Start(start as u64)).unwrap();
        let mut suffix = vec![0; 64 * 1024 + 16];
        source.read_exact(&mut suffix).unwrap();
        assert_eq!(suffix, bytes[start..]);
        source.seek(SeekFrom::Start(0)).unwrap();
        let mut decoded = Vec::new();
        source.read_to_end(&mut decoded).unwrap();
        assert_eq!(decoded, bytes);
        assert_eq!(source.read(&mut [0; 1]).unwrap(), 0);
        println!("Demand read across 512 KiB: {:?}", fixture.snapshot());
        source.seek(SeekFrom::Start(0)).unwrap();
        source.read_exact(&mut [0; 32]).unwrap();
    }

    #[test]
    fn deferred_gap_idle_task_stops_on_cancel_deadline_and_drop() {
        for action in ["cancel", "deadline", "drop"] {
            let fixture = RangeFixture::new(vec![7; 1024 * 1024]);
            let generation = Arc::new(AtomicU64::new(1));
            let mut source = tauri::async_runtime::block_on(open_progressive(
                MAX_AUDIO_BYTES,
                fixture.url.clone(),
                generation.clone(),
                1,
                Duration::from_secs(1),
                if action == "deadline" {
                    Duration::from_millis(300)
                } else {
                    Duration::from_secs(3)
                },
                Default::default(),
            ))
            .unwrap();
            source.read_exact(&mut [0; 4]).unwrap();
            source.seek(SeekFrom::End(-4)).unwrap();
            source.read_exact(&mut [0; 4]).unwrap();
            thread::sleep(Duration::from_millis(50));
            assert_eq!(fixture.snapshot().len(), 2);
            let handle = source.reader.lock().unwrap().handle();
            if action == "drop" {
                drop(source);
            } else {
                if action == "cancel" {
                    generation.store(2, Ordering::Release);
                }
                tauri::async_runtime::block_on(async {
                    tokio::time::timeout(Duration::from_secs(1), source.cancellation.cancelled())
                        .await
                        .unwrap();
                });
                let expected = if action == "cancel" {
                    std::io::ErrorKind::ConnectionAborted
                } else {
                    std::io::ErrorKind::TimedOut
                };
                assert_eq!(
                    source.seek(SeekFrom::Start(0)).unwrap_err().kind(),
                    expected
                );
                assert_eq!(source.read(&mut [0; 1]).unwrap_err().kind(), expected);
            }
            tauri::async_runtime::block_on(async {
                tokio::time::timeout(Duration::from_secs(1), handle.wait_for_completion())
                    .await
                    .unwrap();
            });
            assert_eq!(
                fixture.snapshot().len(),
                2,
                "idle task must not backfill during {action}"
            );
        }
    }

    #[test]
    fn stream_default_still_backfills_gaps_without_reader_demand() {
        let bytes = vec![7; 512 * 1024];
        let fixture = RangeFixture::new(bytes.clone());
        let mut reader = tauri::async_runtime::block_on(async {
            let client = Client::builder()
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap();
            let stream = HttpStream::new(client, fixture.url.clone()).await.unwrap();
            StreamDownload::from_stream(
                stream,
                TempStorageProvider::new(),
                Settings::default().prefetch_bytes(0),
            )
            .await
            .unwrap()
        });
        reader.read_exact(&mut [0; 16]).unwrap();
        reader.seek(SeekFrom::End(-16)).unwrap();
        reader.read_exact(&mut [0; 16]).unwrap();
        tauri::async_runtime::block_on(async {
            tokio::time::timeout(
                Duration::from_secs(2),
                reader.handle().wait_for_completion(),
            )
            .await
            .unwrap();
        });
        assert!(
            fixture.snapshot().len() > 2,
            "default must keep its eager gap behavior"
        );
        reader.seek(SeekFrom::Start(0)).unwrap();
        let mut restored = Vec::new();
        reader.read_to_end(&mut restored).unwrap();
        assert_eq!(restored, bytes);
    }

    #[test]
    fn first_chunk_wakes_zero_prefetch_reads_but_preserves_explicit_barriers() {
        for prefetch in [0, 1024] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url =
                Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
            let (sent, seen) = mpsc::channel();
            let (release, released) = mpsc::channel();
            let server = thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                request(&mut socket);
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: 2048\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                socket.write_all(&[7; 16]).unwrap();
                sent.send(()).unwrap();
                released.recv_timeout(Duration::from_secs(3)).unwrap();
                let _ = socket.write_all(&[7; 2032]);
            });
            let (done, completed) = mpsc::channel();
            let worker = thread::spawn(move || {
                let mut reader = tauri::async_runtime::block_on(async {
                    let client = Client::builder()
                        .timeout(Duration::from_secs(2))
                        .build()
                        .unwrap();
                    let stream = HttpStream::new(client, url).await.unwrap();
                    StreamDownload::from_stream(
                        stream,
                        TempStorageProvider::new(),
                        Settings::default().prefetch_bytes(prefetch),
                    )
                    .await
                    .unwrap()
                });
                let mut byte = [0];
                let result = reader.read_exact(&mut byte).map(|()| byte);
                done.send(result).unwrap();
            });
            seen.recv_timeout(Duration::from_secs(3)).unwrap();
            let early = completed.recv_timeout(Duration::from_millis(100));
            release.send(()).unwrap();
            let result = if prefetch == 0 {
                early.expect("available first chunk must wake zero-prefetch reads")
            } else {
                assert!(
                    matches!(early, Err(mpsc::RecvTimeoutError::Timeout)),
                    "an explicit prefetch barrier must not return early"
                );
                completed.recv_timeout(Duration::from_secs(1)).unwrap()
            };
            assert_eq!(result.unwrap(), [7]);
            worker.join().unwrap();
            server.join().unwrap();
        }
    }

    #[test]
    fn webm_metadata_scan_batches_http_ranges_and_skips_large_void() {
        // Original EBML fixture: 10,000 tiny blocks, a 2 MiB Void, then one
        // explicitly padded packet. Each response stops after 128 KiB, forcing
        // genuine Range requests without sending the whole container eagerly.
        let mut bytes = vec![
            0x1a, 0x45, 0xdf, 0xa3, 0x80, 0x18, 0x53, 0x80, 0x67, 0xff, 0x1f, 0x43, 0xb6, 0x75,
            0xff,
        ];
        for _ in 0..10_000 {
            bytes.extend_from_slice(&[0xa3, 0x87, 0x81, 0, 0, 0, 1, 2, 3]);
        }
        bytes.extend_from_slice(&[0xec, 0x10, 0x20, 0, 0]);
        bytes.resize(bytes.len() + 2 * 1024 * 1024, 0);
        bytes.extend_from_slice(&[
            0xa0, 0x94, 0xa1, 0x87, 0x81, 0, 0, 0, 1, 2, 3, 0x75, 0xa2, 0x88,
        ]);
        bytes.extend_from_slice(&3_500_000_i64.to_be_bytes());
        let bytes = Arc::new(bytes);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = stop.clone();
        let server = thread::spawn(move || {
            let mut workers = Vec::new();
            let mut offsets = Vec::new();
            let mut sent = 0;
            let deadline = std::time::Instant::now() + Duration::from_secs(6);
            while !server_stop.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        socket.set_nonblocking(false).unwrap();
                        socket
                            .set_read_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        let mut headers = Vec::new();
                        while !headers.ends_with(b"\r\n\r\n") && headers.len() < 8192 {
                            let mut byte = [0];
                            if socket.read_exact(&mut byte).is_err() {
                                break;
                            }
                            headers.push(byte[0]);
                        }
                        // Dropping the decoded source may cancel a connection
                        // just accepted for background gap filling.
                        if !headers.ends_with(b"\r\n\r\n") {
                            continue;
                        }
                        let request = String::from_utf8(headers).unwrap().to_ascii_lowercase();
                        let start = request
                            .lines()
                            .find_map(|line| {
                                line.strip_prefix("range: bytes=")?
                                    .split('-')
                                    .next()?
                                    .parse::<usize>()
                                    .ok()
                            })
                            .unwrap_or(0);
                        assert!(start < bytes.len());
                        offsets.push(start);
                        assert!(offsets.len() <= 16, "too many metadata Range requests");
                        let end = (start + 128 * 1024).min(bytes.len());
                        let bytes = bytes.clone();
                        let stop = server_stop.clone();
                        sent += end - start;
                        workers.push(thread::spawn(move || {
                            socket.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                            let response = if start == 0 {
                                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", bytes.len())
                            } else {
                                write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", end - start, start, end - 1, bytes.len())
                            };
                            if response.is_err() { return; }
                            let _ = socket.write_all(&bytes[start..end]);
                            let deadline = std::time::Instant::now() + Duration::from_secs(5);
                            while !stop.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
                                thread::sleep(Duration::from_millis(5));
                            }
                        }));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2))
                    }
                    Err(error) => panic!("accept metadata fixture: {error}"),
                }
            }
            for worker in workers {
                worker.join().unwrap();
            }
            (offsets, sent)
        });
        let result = (|| {
            let mut source = tauri::async_runtime::block_on(open_progressive(
                MAX_AUDIO_BYTES,
                url,
                Arc::new(AtomicU64::new(1)),
                1,
                Duration::from_secs(2),
                Duration::from_secs(4),
                Default::default(),
            ))?;
            let padding = super::super::webm::inspect(&mut source, &|| false)?;
            assert_eq!(padding.frames(1, 10_000), (0, 168));
            assert_eq!(source.stream_position()?, 0);
            // Decoder must still see the initial bytes after scan lookahead.
            let mut magic = [0; 4];
            source.read_exact(&mut magic)?;
            assert_eq!(magic, [0x1a, 0x45, 0xdf, 0xa3]);
            Ok::<_, StreamError>(())
        })();
        stop.store(true, Ordering::Release);
        let (offsets, sent) = server.join().unwrap();
        println!("WebM metadata HTTP: offsets={offsets:?}, body bytes={sent}");
        result.unwrap();
        assert_eq!(offsets.len(), 2, "unexpected requests: {offsets:?}");
        assert!(offsets.iter().any(|offset| *offset > 2 * 1024 * 1024));
        assert!(sent < 256 * 1024, "Void payload downloaded: {sent} bytes");
    }

    #[test]
    fn progressive_initial_headers_are_cancelled_without_waiting_for_http_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
        let (requested, request_seen) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            request(&mut socket);
            requested.send(()).unwrap();
            let _ = released.recv_timeout(Duration::from_secs(3));
        });
        let generation = Arc::new(AtomicU64::new(1));
        let loading_generation = generation.clone();
        let (done, completed) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = tauri::async_runtime::block_on(open_progressive(
                MAX_AUDIO_BYTES,
                url,
                loading_generation,
                1,
                Duration::from_secs(2),
                Duration::from_secs(2),
                Default::default(),
            ));
            done.send(matches!(result, Err(StreamError::Cancelled)))
                .unwrap();
        });
        request_seen.recv_timeout(Duration::from_secs(3)).unwrap();
        generation.store(2, Ordering::Release);
        let result = completed.recv_timeout(Duration::from_secs(1));
        release.send(()).unwrap();
        server.join().unwrap();
        worker.join().unwrap();
        assert!(result.unwrap(), "stale headers must cancel promptly");
    }

    #[test]
    fn progressive_range_headers_obey_cancellation_and_total_load_deadline() {
        for cancel in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url =
                Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
            let (requested, request_seen) = mpsc::channel();
            let (release, released) = mpsc::channel();
            let server = thread::spawn(move || {
                let (mut initial, _) = listener.accept().unwrap();
                request(&mut initial);
                write!(initial, "HTTP/1.1 200 OK\r\nContent-Length: 2097152\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n").unwrap();
                initial.write_all(&[1; 16]).unwrap();
                listener.set_nonblocking(true).unwrap();
                let deadline = std::time::Instant::now() + Duration::from_secs(3);
                let mut range = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(
                                std::time::Instant::now() < deadline,
                                "missing Range request"
                            );
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(error) => panic!("accept Range: {error}"),
                    }
                };
                assert!(request(&mut range).contains("range: bytes=1048576-"));
                requested.send(()).unwrap();
                let _ = released.recv_timeout(Duration::from_secs(3));
            });
            let generation = Arc::new(AtomicU64::new(1));
            let loading_generation = generation.clone();
            let (done, completed) = mpsc::channel();
            let worker = thread::spawn(move || {
                let mut source = tauri::async_runtime::block_on(open_progressive(
                    MAX_AUDIO_BYTES,
                    url,
                    loading_generation,
                    1,
                    Duration::from_secs(2),
                    if cancel {
                        Duration::from_secs(2)
                    } else {
                        Duration::from_millis(400)
                    },
                    Default::default(),
                ))
                .unwrap();
                assert_eq!(source.stream_position().unwrap(), 0);
                assert_eq!(
                    source.seek(SeekFrom::Current(-1)).unwrap_err().kind(),
                    std::io::ErrorKind::InvalidInput
                );
                assert_eq!(source.stream_position().unwrap(), 0);
                let mut byte = [0];
                source.read_exact(&mut byte).unwrap();
                assert_eq!(byte, [1]);
                assert_eq!(source.stream_position().unwrap(), 1);
                assert_eq!(
                    source.seek(SeekFrom::Current(-2)).unwrap_err().kind(),
                    std::io::ErrorKind::InvalidInput
                );
                assert_eq!(source.stream_position().unwrap(), 1);
                let result = source.seek(SeekFrom::Start(1024 * 1024));
                let timed_out = source.timed_out.load(Ordering::Acquire);
                drop(source);
                done.send((result.is_err(), timed_out)).unwrap();
            });
            request_seen.recv_timeout(Duration::from_secs(3)).unwrap();
            if cancel {
                generation.store(2, Ordering::Release);
            }
            let result = completed.recv_timeout(Duration::from_secs(1));
            release.send(()).unwrap();
            server.join().unwrap();
            worker.join().unwrap();
            let (failed, timed_out) = result.expect("blocked Range must stop within one second");
            assert!(failed, "an aborted seek must not report a usable position");
            assert_eq!(timed_out, !cancel);
        }
    }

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
    fn compressed_storage_never_writes_past_limit_even_after_sparse_seeks() {
        for (offset, size) in [(0, 65), (63, 2), (4096, 1)] {
            let too_large = Arc::new(AtomicBool::new(false));
            let storage = LimitedStorage {
                temporary: TempStorageProvider::new(),
                max_bytes: 64,
                too_large: too_large.clone(),
            };
            let (mut reader, mut writer) = storage.into_reader_writer(None).unwrap();
            writer.write_all(&[7; 32]).unwrap();
            writer.seek(SeekFrom::Start(offset)).unwrap();
            assert!(writer.write_all(&vec![9; size]).is_err());
            assert!(too_large.load(Ordering::Acquire));
            assert_eq!(writer.file.metadata().unwrap().len(), 32);
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, [7; 32]);
        }
        let too_large = Arc::new(AtomicBool::new(false));
        let (_, mut writer) = LimitedStorage {
            temporary: TempStorageProvider::new(),
            max_bytes: 64,
            too_large: too_large.clone(),
        }
        .into_reader_writer(Some(64))
        .unwrap();
        writer.seek(SeekFrom::Start(63)).unwrap();
        writer.write_all(&[7]).unwrap();
        writer.flush().unwrap();
        assert_eq!(writer.file.metadata().unwrap().len(), 64);
        assert!(!too_large.load(Ordering::Acquire));
    }

    #[test]
    fn progressive_unknown_length_overflow_is_sticky_and_never_returns_extra_bytes() {
        // Both close-delimited and chunked HTTP have no advertised body length.
        for chunked in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url =
                Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
            let (release, released) = mpsc::channel();
            let server = thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                request(&mut socket);
                let encoding = if chunked {
                    "Transfer-Encoding: chunked\r\n"
                } else {
                    ""
                };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\n{encoding}Connection: close\r\n\r\n"
                )
                .unwrap();
                if chunked {
                    socket.write_all(b"40\r\n").unwrap();
                }
                socket.write_all(&[7; 64]).unwrap();
                if chunked {
                    socket.write_all(b"\r\n").unwrap();
                }
                released.recv_timeout(Duration::from_secs(3)).unwrap();
                if chunked {
                    let _ = socket.write_all(b"10000\r\n");
                }
                let _ = socket.write_all(&[9; 65536]);
                if chunked {
                    let _ = socket.write_all(b"\r\n0\r\n\r\n");
                }
            });
            let mut source = tauri::async_runtime::block_on(open_progressive(
                64,
                url,
                Arc::new(AtomicU64::new(1)),
                1,
                Duration::from_secs(1),
                Duration::from_secs(2),
                Default::default(),
            ))
            .unwrap();
            assert_eq!(source.byte_len(), None);
            let mut prefix = [0; 64];
            source.read_exact(&mut prefix).unwrap();
            assert_eq!(prefix, [7; 64]);
            release.send(()).unwrap();
            let mut byte = [42];
            assert!(source.read(&mut byte).is_err());
            assert_eq!(byte, [42]);
            assert_eq!(source.position, 64);
            assert!(source.too_large.load(Ordering::Acquire));
            assert!(source.read(&mut byte).is_err());
            assert!(source.seek(SeekFrom::Start(0)).is_err());
            server.join().unwrap();
        }
    }

    #[test]
    fn progressive_unknown_length_eof_probe_obeys_generation_and_deadline() {
        for cancel in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url =
                Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
            let (release, released) = mpsc::channel();
            let server = thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                request(&mut socket);
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                    .unwrap();
                socket.write_all(&[7; 64]).unwrap();
                let _ = released.recv_timeout(Duration::from_secs(3));
            });
            let generation = Arc::new(AtomicU64::new(1));
            let mut source = tauri::async_runtime::block_on(open_progressive(
                64,
                url,
                generation.clone(),
                1,
                Duration::from_secs(1),
                if cancel {
                    Duration::from_secs(2)
                } else {
                    Duration::from_millis(300)
                },
                Default::default(),
            ))
            .unwrap();
            source.read_exact(&mut [0; 64]).unwrap();
            let (done, completed) = mpsc::channel();
            let (probing, probe_started) = mpsc::channel();
            let worker = thread::spawn(move || {
                probing.send(()).unwrap();
                let result = source.read(&mut [0; 1]);
                assert!(!source.too_large.load(Ordering::Acquire));
                done.send(result.map_err(|error| error.kind())).unwrap();
            });
            probe_started.recv_timeout(Duration::from_secs(1)).unwrap();
            assert!(
                matches!(
                    completed.recv_timeout(Duration::from_millis(50)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ),
                "an unknown-length response must wait for EOF before deciding it is oversized"
            );
            if cancel {
                generation.store(2, Ordering::Release);
            }
            let result = completed.recv_timeout(Duration::from_secs(1));
            release.send(()).unwrap();
            server.join().unwrap();
            worker.join().unwrap();
            assert_eq!(
                result.unwrap().unwrap_err(),
                if cancel {
                    std::io::ErrorKind::ConnectionAborted
                } else {
                    std::io::ErrorKind::TimedOut
                }
            );
        }
    }

    #[test]
    fn progressive_exact_limit_is_eof_for_known_and_unknown_lengths() {
        for framing in ["known", "close", "chunked"] {
            let known_length = framing == "known";
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url =
                Url::parse(&format!("http://{}/audio", listener.local_addr().unwrap())).unwrap();
            let server = thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                request(&mut socket);
                let length = if known_length {
                    "Content-Length: 64\r\n"
                } else if framing == "chunked" {
                    "Transfer-Encoding: chunked\r\n"
                } else {
                    ""
                };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\n{length}Connection: close\r\n\r\n"
                )
                .unwrap();
                if framing == "chunked" {
                    socket.write_all(b"40\r\n").unwrap();
                }
                socket.write_all(&[7; 64]).unwrap();
                if framing == "chunked" {
                    socket.write_all(b"\r\n0\r\n\r\n").unwrap();
                }
            });
            let mut source = tauri::async_runtime::block_on(open_progressive(
                64,
                url,
                Arc::new(AtomicU64::new(1)),
                1,
                Duration::from_secs(1),
                Duration::from_secs(2),
                Default::default(),
            ))
            .unwrap();
            assert_eq!(source.byte_len(), known_length.then_some(64));
            let mut bytes = Vec::new();
            source
                .read_to_end(&mut bytes)
                .expect("exact limit is a valid resource, not overflow");
            assert_eq!(bytes, [7; 64]);
            assert_eq!(source.read(&mut [0; 1]).unwrap(), 0);
            assert!(!source.too_large.load(Ordering::Acquire));
            assert_eq!(source.seek(SeekFrom::Start(0)).unwrap(), 0);
            source.read_exact(&mut [0; 64]).unwrap();
            assert_eq!(source.read(&mut [0; 1]).unwrap(), 0);
            server.join().unwrap();
        }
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
            MAX_AUDIO_BYTES,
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
