//! Original, bounded self-hosted protocol adapters. Configs and authenticated
//! stream URLs stay backend-only; IPC/SQLite carry a server hash + track ID.
use super::{
    import::{ImportTrack, Source},
    provider::AudioSourceProvider,
    ytdlp::{ResolvedStream, TrackCandidate},
};
use crate::auth::vault::{SecretId, Vault};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use url::Url;
use zeroize::{Zeroize, Zeroizing};

pub const MAX_JSON: u64 = 2 * 1024 * 1024;
const MAX_AUDIO: u64 = 512 * 1024 * 1024;
pub const LIMIT: usize = 50;
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Opensubsonic,
    Http,
}
impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Opensubsonic => "opensubsonic",
            Self::Http => "http",
        }
    }
    pub fn secret(self) -> SecretId {
        match self {
            Self::Opensubsonic => SecretId::SubsonicConfig,
            Self::Http => SecretId::HttpSourceConfig,
        }
    }
    fn scheme(self) -> &'static str {
        match self {
            Self::Opensubsonic => "melo-subsonic",
            Self::Http => "melo-http",
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub kind: Kind,
    pub base_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub header_name: String,
    #[serde(default)]
    pub header_value: String,
    #[serde(default)]
    pub allow_insecure: bool,
}
impl Drop for Config {
    fn drop(&mut self) {
        self.password.zeroize();
        self.header_value.zeroize();
        self.username.zeroize();
    }
}
impl Config {
    pub fn validate(&mut self) -> Result<(), String> {
        if self.base_url.len() > 2048 {
            return Err("Server URL is too long".into());
        }
        let mut base = Url::parse(self.base_url.trim()).map_err(|_| "Invalid server URL")?;
        if !matches!(base.scheme(), "https" | "http")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || (base.scheme() == "http" && !self.allow_insecure)
        {
            return Err(
                "Use a credential-free HTTPS server URL; HTTP requires explicit consent".into(),
            );
        }
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        self.base_url = base.to_string();
        if self.username.len() > 512
            || self.password.len() > 8192
            || self.header_value.len() > 16384
        {
            return Err("Server credentials exceed limits".into());
        }
        if self.kind == Kind::Opensubsonic
            && (self.username.trim().is_empty() || self.password.is_empty())
        {
            return Err("OpenSubsonic requires a username and password".into());
        }
        if self.kind == Kind::Http {
            self.headers()?;
        }
        Ok(())
    }
    pub fn fingerprint(&self) -> String {
        // Endpoint identity, not credential identity: password changes retain bindings.
        format!("{:x}", Sha256::digest(self.base_url.as_bytes()))[..32].to_string()
    }
    pub fn identity(&self, id: &str) -> Result<String, String> {
        if id.is_empty() || id.len() > 512 || id.chars().any(char::is_control) {
            return Err("Invalid server track ID".into());
        }
        let mut url =
            Url::parse(&format!("{}://{}/", self.kind.scheme(), self.fingerprint())).unwrap();
        url.path_segments_mut()
            .unwrap()
            .push(&URL_SAFE_NO_PAD.encode(id));
        Ok(url.into())
    }
    pub fn track_id(&self, value: &str) -> Result<String, String> {
        let source = identity(value)?;
        let url = Url::parse(value).unwrap();
        if source.provider != self.kind.id() || url.host_str() != Some(self.fingerprint().as_str())
        {
            return Err(
                "This source belongs to a different server; reconnect that server or import again"
                    .into(),
            );
        }
        decode_id(&url.path()[1..])
    }

    pub fn endpoint(&self, path: &str) -> Url {
        Url::parse(&self.base_url).unwrap().join(path).unwrap()
    }
    pub fn headers(&self) -> Result<HeaderMap, String> {
        let mut headers = HeaderMap::new();
        if self.kind == Kind::Http
            && (!self.header_name.is_empty() || !self.header_value.is_empty())
        {
            let key = self.header_name.to_ascii_lowercase();
            if (key != "authorization" && !key.starts_with("x-")) || self.header_value.is_empty() {
                return Err("Use Authorization or an X-* authentication header".into());
            }
            let name = HeaderName::from_bytes(key.as_bytes())
                .map_err(|_| "Invalid authentication header name")?;
            let mut value = HeaderValue::from_str(&self.header_value)
                .map_err(|_| "Invalid authentication header value")?;
            value.set_sensitive(true);
            headers.insert(name, value);
        }
        Ok(headers)
    }
    pub fn check_media_url(&self, value: &str) -> Result<Url, String> {
        let url = super::super::audio::stream::validate_audio_url(value)
            .map_err(|_| "Invalid media URL")?;
        if url.origin() != Url::parse(&self.base_url).unwrap().origin() || url.fragment().is_some()
        {
            return Err("Media URL must stay on the configured server origin".into());
        }
        Ok(url)
    }
}
/// Durable opaque identities have no endpoint URL, password, token, or signed CDN query.
pub fn identity(value: &str) -> Result<Source, String> {
    let url = Url::parse(value).map_err(|_| "Invalid self-hosted source identity")?;
    let kind = match url.scheme() {
        "melo-subsonic" => Kind::Opensubsonic,
        "melo-http" => Kind::Http,
        _ => return Err("Unknown self-hosted source".into()),
    };
    let host = url.host_str().unwrap_or("");
    let path = &url.path()[1.min(url.path().len())..];
    if host.len() != 32
        || !host
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || path.is_empty()
        || path.len() > 1536
        || path.contains('/')
        || path.contains(['\r', '\n'])
    {
        return Err("Invalid self-hosted source identity".into());
    }
    decode_id(path)?;
    if value != format!("{}://{host}/{path}", kind.scheme()) {
        return Err("Noncanonical self-hosted source identity".into());
    }

    Ok(Source {
        provider: kind.id().into(),
        source_id: value.into(),
    })
}
fn decode_id(path: &str) -> Result<String, String> {
    let bytes = URL_SAFE_NO_PAD
        .decode(path)
        .map_err(|_| "Invalid self-hosted track ID")?;
    let id = String::from_utf8(bytes).map_err(|_| "Invalid self-hosted track ID")?;
    if id.is_empty()
        || id.len() > 512
        || id.chars().any(char::is_control)
        || URL_SAFE_NO_PAD.encode(&id) != path
    {
        return Err("Invalid self-hosted track ID".into());
    }
    Ok(id)
}
pub fn is_identity(value: &str) -> bool {
    value.starts_with("melo-subsonic:") || value.starts_with("melo-http:")
}
pub fn load(app_data: &Path, kind: Kind) -> Result<Config, String> {
    let json = Vault::system(app_data)
        .get(kind.secret())
        .map_err(|e| e.to_string())?
        .ok_or("Self-hosted source is not connected")?;
    let mut config: Config =
        serde_json::from_str(&json).map_err(|_| "Invalid encrypted source configuration")?;
    config.validate()?;
    if config.kind != kind {
        return Err("Source configuration mismatch".into());
    }
    Ok(config)
}
pub fn save(app_data: &Path, mut config: Config) -> Result<(), String> {
    config.validate()?;
    let json = Zeroizing::new(
        serde_json::to_string(&config).map_err(|_| "Unable to encode source configuration")?,
    );
    Vault::system(app_data)
        .set(config.kind.secret(), json)
        .map_err(|e| e.to_string())
}
/// A single backend-only generation/deadline covers search or health headers/body.
pub(crate) fn requests(
    config: &Config,
    generation: Arc<AtomicU64>,
    expected: u64,
    started: std::time::Instant,
    timeout: Duration,
) -> Result<crate::audio::stream::PrivateLoad, String> {
    crate::audio::stream::PrivateLoad::new(
        Url::parse(&config.base_url).unwrap().origin(),
        config.headers()?,
        generation,
        expected,
        started,
        timeout,
    )
}
pub fn query(value: &str) -> Result<&str, String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
        return Err("Search must contain 1–512 bytes of text".into());
    }
    Ok(value)
}
#[cfg(test)]
fn search(config: &Config, query_text: &str) -> Result<Vec<ImportTrack>, String> {
    let load = requests(
        config,
        Arc::new(AtomicU64::new(0)),
        0,
        std::time::Instant::now(),
        Duration::from_secs(30),
    )?;
    search_with_requests(config, query_text, &load)
}
pub(crate) fn search_with_requests(
    config: &Config,
    query_text: &str,
    load: &crate::audio::stream::PrivateLoad,
) -> Result<Vec<ImportTrack>, String> {
    load.check()?;
    let query_text = query(query_text)?;
    let tracks = match config.kind {
        Kind::Opensubsonic => super::subsonic::search(load, config, query_text)?,
        Kind::Http => super::http::search(load, config, query_text)?,
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for mut track in tracks {
        load.check()?;
        super::import::validate_track(&mut track)?;
        if let Some(source) = &track.source {
            if seen.insert(source.source_id.clone()) {
                out.push(track);
            }
        }
    }
    Ok(out)
}
pub(crate) fn health(
    config: &Config,
    load: &crate::audio::stream::PrivateLoad,
) -> Result<(), String> {
    match config.kind {
        Kind::Opensubsonic => {
            super::subsonic::request(load, config, "ping.view", &[])?;
        }
        Kind::Http => {
            search_with_requests(config, "Melo", load)?;
        }
    }
    Ok(())
}
pub struct Provider {
    pub app_data: PathBuf,
    pub kind: Kind,
}
/// Matching has its own session; account cancellation must not affect it.
fn search_for_match(
    config: &Config,
    query: &str,
    session: &crate::auth::session::Session,
    started: std::time::Instant,
    timeout: Duration,
) -> Result<Vec<TrackCandidate>, String> {
    session.check()?;
    let (generation, expected) = session.generation();
    let requests = requests(config, generation, expected, started, timeout)?;
    let tracks = search_with_requests(config, query, &requests)?;
    requests.check()?;
    Ok(tracks
        .into_iter()
        .map(|t| TrackCandidate {
            id: None,
            title: t.title,
            artist: Some(t.artist),
            album: t.album,
            duration_ms: Some(t.duration_ms),
            webpage_url: t.source.map(|s| s.source_id),
        })
        .collect())
}
impl AudioSourceProvider for Provider {
    fn id(&self) -> &'static str {
        self.kind.id()
    }
    fn search(&self, query: &str) -> Result<Vec<TrackCandidate>, String> {
        let slot = Arc::new(crate::auth::session::Slot::default());
        self.search_checked(query, &slot.begin()?)
    }
    fn search_checked(
        &self,
        query: &str,
        session: &crate::auth::session::Session,
    ) -> Result<Vec<TrackCandidate>, String> {
        let started = std::time::Instant::now();
        session.check()?;
        let config = load(&self.app_data, self.kind)?;
        search_for_match(&config, query, session, started, Duration::from_secs(30))
    }
    fn resolve(&self, source: &Source) -> Result<ResolvedStream, String> {
        let config = load(&self.app_data, self.kind)?;
        config.track_id(&source.source_id)?;
        Ok(ResolvedStream {
            url: source.source_id.clone(),
            headers: Default::default(),
            format_id: None,
            extension: None,
            audio_codec: None,
            duration_ms: None,
        })
    }
}
/// Called exclusively by the bounded foreground loading worker. Credentials,
/// resolution and authenticated media never cross the backend boundary.
pub fn decode(
    app_data: &Path,
    value: &str,
    generation: Arc<AtomicU64>,
    expected: u64,
) -> Result<crate::audio::decoder::DecodedAudio, String> {
    let started = std::time::Instant::now();
    if generation.load(Ordering::Acquire) != expected {
        return Err("Source load was superseded".into());
    }
    let source = identity(value)?;
    let kind = if source.provider == Kind::Opensubsonic.id() {
        Kind::Opensubsonic
    } else {
        Kind::Http
    };
    let config = load(app_data, kind)?;
    decode_config(
        &config,
        value,
        generation,
        expected,
        MAX_AUDIO,
        started,
        Duration::from_secs(30),
    )
}
#[allow(clippy::too_many_arguments)] // Tests inject small byte ceilings and a total deadline.
fn decode_config(
    config: &Config,
    value: &str,
    generation: Arc<AtomicU64>,
    expected: u64,
    max_bytes: u64,
    started: std::time::Instant,
    timeout: Duration,
) -> Result<crate::audio::decoder::DecodedAudio, String> {
    let id = config.track_id(value)?;
    let load = crate::audio::stream::PrivateLoad::new(
        Url::parse(&config.base_url).unwrap().origin(),
        config.headers()?,
        generation,
        expected,
        started,
        timeout,
    )?;
    let url = match config.kind {
        Kind::Opensubsonic => super::subsonic::stream(&load, config, &id)?,
        Kind::Http => super::http::resolve(&load, config, &id)?,
    };
    load.check()?;
    load.decode(config.check_media_url(url.as_str())?, max_bytes)
}

#[cfg(test)]
#[path = "selfhost_tests.rs"]
mod tests;
