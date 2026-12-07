//! Original, anonymous Innertube fast path. No provider implementation source
//! is copied here. Unhandled player/JS/integrity challenges stay behind the
//! existing yt-dlp + external Deno boundary, never inside the Rust process.
use super::ytdlp::{ResolvedStream, SidecarPaths, TrackCandidate};
use reqwest::blocking::{Client as HttpClient, RequestBuilder};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    io::Read,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

const ORIGIN: &str = "https://music.youtube.com";
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/145.0.0.0 Safari/537.36";
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_DURATION: u64 = 86_400_000;
const CONFIG_TTL: Duration = Duration::from_secs(3600);
type ConfigCache = Arc<Mutex<Option<(Instant, String)>>>;

#[derive(Debug, PartialEq, thiserror::Error)]
enum Error {
    #[error("YTM query/limit or canonical video identity is invalid")]
    InvalidInput,
    #[error("YTM network request failed")]
    Network,
    #[error("YTM HTTP {0}")]
    Http(u16),
    #[error("YTM response exceeds 2 MiB")]
    TooLarge,
    #[error("YTM response/configuration is unsupported")]
    Unsupported,
    #[error("YTM player requires authentication, JS or integrity handling")]
    Challenge,
}

struct Client {
    http: HttpClient,
    origin: String,
    config: ConfigCache,
}
impl Client {
    fn production() -> Result<Self, Error> {
        static CONFIG: OnceLock<ConfigCache> = OnceLock::new();
        Self::new(
            ORIGIN.into(),
            CONFIG.get_or_init(|| Arc::new(Mutex::new(None))).clone(),
            Duration::from_secs(8),
        )
    }
    fn new(origin: String, config: ConfigCache, timeout: Duration) -> Result<Self, Error> {
        Ok(Self {
            http: HttpClient::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(3))
                .timeout(timeout)
                .user_agent(USER_AGENT)
                .build()
                .map_err(|_| Error::Network)?,
            origin,
            config,
        })
    }
    fn bytes(&self, request: RequestBuilder) -> Result<Vec<u8>, Error> {
        let response = request.send().map_err(|_| Error::Network)?;
        if !response.status().is_success() {
            return Err(Error::Http(response.status().as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_BYTES as u64)
        {
            return Err(Error::TooLarge);
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Network)?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        Ok(bytes)
    }
    fn version(&self) -> Result<String, Error> {
        // No HTTP, HTML parsing or sidecar work while this short cache lock is held.
        if let Some((expires, version)) = self
            .config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if Instant::now() < *expires {
                return Ok(version.clone());
            }
        }
        let bytes = self.bytes(self.http.get(format!("{}/", self.origin)))?;
        let version =
            bootstrap_version(std::str::from_utf8(&bytes).map_err(|_| Error::Unsupported)?)?;
        *self.config.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now() + CONFIG_TTL, version.clone()));
        Ok(version)
    }
    fn request(&self, operation: Operation, mut body: Value) -> Result<Value, Error> {
        body["context"] = json!({"client": {
            "clientName": "WEB_REMIX", "clientVersion": self.version()?, "hl": "en", "gl": "US"
        }});
        // Only these fixed paths can be requested. No Cookie, Authorization,
        // visitor ID, API key or vault access on this anonymous path.
        let path = match operation {
            Operation::Search => "search",
            Operation::Player => "player",
        };
        let bytes = self.bytes(
            self.http
                .post(format!(
                    "{}/youtubei/v1/{path}?prettyPrint=false",
                    self.origin
                ))
                .header("Origin", ORIGIN)
                .header("Referer", format!("{ORIGIN}/"))
                .json(&body),
        );
        if matches!(bytes, Err(Error::Http(400 | 403))) {
            // A later operation may re-bootstrap after a protocol version change.
            *self.config.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let value: Value = serde_json::from_slice(&bytes?).map_err(|_| Error::Unsupported)?;
        if value.get("error").is_some() {
            return Err(Error::Challenge);
        }
        Ok(value)
    }
    fn search(&self, query: &str, limit: u8) -> Result<Vec<TrackCandidate>, Error> {
        validate_search(query, limit)?;
        // Protobuf field 2 -> field 17 -> field 1 = 1 selects songs.
        // No continuations, per-row player requests or whole-playlist extraction.
        let value = self.request(
            Operation::Search,
            json!({"query":query.trim(), "params":"EgWKAQIIAQ=="}),
        )?;
        search_rows(&value, limit)
    }
    fn player(&self, id: &str) -> Result<Value, Error> {
        let value = self.request(Operation::Player, json!({"videoId":id}))?;
        if value
            .pointer("/playabilityStatus/status")
            .and_then(Value::as_str)
            != Some("OK")
        {
            return Err(Error::Challenge);
        }
        // An echoed identity is mandatory before metadata or a stream can bind.
        if value
            .pointer("/videoDetails/videoId")
            .and_then(Value::as_str)
            != Some(id)
            || value
                .pointer("/videoDetails/isLiveContent")
                .and_then(Value::as_bool)
                == Some(true)
        {
            return Err(Error::Unsupported);
        }
        Ok(value)
    }
}
enum Operation {
    Search,
    Player,
}

fn bootstrap_version(html: &str) -> Result<String, Error> {
    for tail in html.split("ytcfg.set(").skip(1).take(16) {
        // Read the first JSON value only; never evaluate JavaScript or retain
        // the rest of ytcfg (visitor/session data, tracking, experiment flags).
        if let Some(Ok(value)) = serde_json::Deserializer::from_str(tail)
            .into_iter::<Value>()
            .next()
        {
            if let Some(version) = value
                .get("INNERTUBE_CLIENT_VERSION")
                .and_then(Value::as_str)
                .filter(|v| {
                    !v.is_empty()
                        && v.len() <= 64
                        && v.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                })
            {
                return Ok(version.to_owned());
            }
        }
    }
    Err(Error::Unsupported)
}
fn validate_search(query: &str, limit: u8) -> Result<(), Error> {
    if query.trim().is_empty()
        || query.len() > 2048
        || query.chars().any(char::is_control)
        || !(1..=20).contains(&limit)
    {
        Err(Error::InvalidInput)
    } else {
        Ok(())
    }
}
fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
fn video_id(url: &str) -> Result<String, Error> {
    let source = super::import::page_source(url).map_err(|_| Error::InvalidInput)?;
    if source.provider != "ytm" {
        return Err(Error::InvalidInput);
    }
    let url = url::Url::parse(&source.source_id).map_err(|_| Error::InvalidInput)?;
    url.query_pairs()
        .find(|(k, _)| k == "v")
        .map(|(_, v)| v.into_owned())
        .filter(|id| valid_id(id))
        .ok_or(Error::InvalidInput)
}
fn text(value: &Value) -> Option<String> {
    let raw = if let Some(simple) = value.get("simpleText").and_then(Value::as_str) {
        simple.to_owned()
    } else {
        value
            .get("runs")?
            .as_array()?
            .iter()
            .filter_map(|r| r["text"].as_str())
            .collect::<String>()
    };
    bounded_text(&raw)
}
fn bounded_text(raw: &str) -> Option<String> {
    let raw = raw.trim();
    (!raw.is_empty() && raw.len() <= 2048 && !raw.contains('\0')).then(|| raw.to_owned())
}
fn duration(raw: &str) -> Option<u64> {
    let parts: Vec<_> = raw.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut seconds = 0_u64;
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let n = part.parse::<u64>().ok()?;
        if index > 0 && n >= 60 {
            return None;
        }
        seconds = seconds.checked_mul(60)?.checked_add(n)?;
    }
    seconds
        .checked_mul(1000)
        .filter(|n| *n > 0 && *n <= MAX_DURATION)
}
fn search_row(row: &Value) -> Option<TrackCandidate> {
    let columns = row.get("flexColumns")?.as_array()?;
    let title_text = columns
        .first()?
        .pointer("/musicResponsiveListItemFlexColumnRenderer/text")?;
    let id = row
        .pointer("/playlistItemData/videoId")
        .and_then(Value::as_str)
        .or_else(|| {
            title_text
                .pointer("/runs/0/navigationEndpoint/watchEndpoint/videoId")
                .and_then(Value::as_str)
        })
        .filter(|id| valid_id(id))?;
    let mut artists = Vec::new();
    let mut album = None;
    let mut duration_ms = None;
    for column in columns.iter().skip(1) {
        for run in column
            .pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")?
            .as_array()?
        {
            let Some(raw) = run["text"].as_str() else {
                continue;
            };
            let page_type = run.pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType").and_then(Value::as_str);
            match page_type {
                Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL") => {
                    if let Some(artist) = bounded_text(raw) {
                        if !artists.contains(&artist) {
                            artists.push(artist);
                        }
                    }
                }
                Some("MUSIC_PAGE_TYPE_ALBUM") => album = bounded_text(raw),
                _ => duration_ms = duration_ms.or_else(|| duration(raw)),
            }
        }
    }
    if let Some(fixed) = row["fixedColumns"].as_array() {
        for column in fixed {
            duration_ms = duration_ms.or_else(|| {
                text(column.pointer("/musicResponsiveListItemFixedColumnRenderer/text")?)
                    .and_then(|s| duration(&s))
            });
        }
    }
    Some(TrackCandidate {
        id: Some(id.into()),
        title: text(title_text)?,
        artist: bounded_text(&artists.join(" / ")),
        album,
        duration_ms,
        webpage_url: Some(format!("{ORIGIN}/watch?v={id}")),
    })
}
fn search_rows(value: &Value, limit: u8) -> Result<Vec<TrackCandidate>, Error> {
    let mut stack = vec![(value.get("contents").ok_or(Error::Unsupported)?, 0)];
    let mut budget = 32_000_usize;
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    while let Some((value, depth)) = stack.pop() {
        if budget == 0 || depth > 48 {
            return Err(Error::Unsupported);
        }
        budget -= 1;
        match value {
            Value::Object(map) => {
                if let Some(row) = map.get("musicResponsiveListItemRenderer") {
                    if let Some(candidate) = search_row(row) {
                        if seen.insert(candidate.id.clone()) {
                            rows.push(candidate);
                        }
                        if rows.len() == limit as usize {
                            break;
                        }
                    }
                    // Ignore menus, alternate watch endpoints and tracking under a row.
                } else {
                    stack.extend(map.values().rev().map(|v| (v, depth + 1)));
                }
            }
            Value::Array(items) => stack.extend(items.iter().rev().map(|v| (v, depth + 1))),
            _ => {}
        }
    }
    if rows.is_empty() {
        Err(Error::Unsupported)
    } else {
        Ok(rows)
    }
}
fn metadata(value: &Value, id: &str) -> Result<TrackCandidate, Error> {
    let details = &value["videoDetails"];
    Ok(TrackCandidate {
        id: Some(id.into()),
        title: details["title"]
            .as_str()
            .and_then(bounded_text)
            .ok_or(Error::Unsupported)?,
        artist: details["author"].as_str().and_then(bounded_text),
        album: None,
        duration_ms: details["lengthSeconds"]
            .as_str()
            .and_then(|v| v.parse::<u64>().ok())
            .and_then(|n| n.checked_mul(1000))
            .filter(|n| *n > 0 && *n <= MAX_DURATION),
        webpage_url: Some(format!("{ORIGIN}/watch?v={id}")),
    })
}
fn direct_url(raw: &str) -> bool {
    if raw.len() > 16 * 1024 {
        return false;
    }
    url::Url::parse(raw).ok().is_some_and(|url| {
        url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
            && url.port().is_none() && url.fragment().is_none() && url.path() == "/videoplayback"
            && url.host_str().is_some_and(|h| h.ends_with(".googlevideo.com"))
            // n must be transformed by a JS challenge solver, not guessed or stripped.
            && !url.query_pairs().any(|(k, _)| k == "n")
    })
}
fn audio(value: &Value, id: &str) -> Result<ResolvedStream, Error> {
    let candidate = metadata(value, id)?;
    let formats = value
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .ok_or(Error::Challenge)?;
    let mut usable = Vec::new();
    for format in formats.iter().take(256) {
        if format.get("signatureCipher").is_some()
            || format.get("cipher").is_some()
            || format.get("drmFamilies").is_some()
            || format.get("drmTrackType").is_some()
            || format["audioChannels"]
                .as_u64()
                .is_some_and(|n| !(1..=2).contains(&n))
            || format
                .pointer("/audioTrack/audioIsDefault")
                .and_then(Value::as_bool)
                == Some(false)
        {
            continue;
        }
        let Some(url) = format["url"].as_str().filter(|u| direct_url(u)) else {
            continue;
        };
        let Some(mime) = format["mimeType"].as_str() else {
            continue;
        };
        let (extension, codec) = match mime {
            "audio/webm; codecs=\"opus\"" => ("webm", "opus"),
            "audio/mp4; codecs=\"mp4a.40.2\"" => ("m4a", "aac"),
            _ => continue,
        };
        if format["contentLength"]
            .as_str()
            .is_some_and(|v| v.parse::<u64>().map_or(true, |n| n > 512 * 1024 * 1024))
        {
            continue;
        }
        usable.push((
            (codec == "opus", format["bitrate"].as_u64().unwrap_or(0)),
            format,
            url,
            extension,
            codec,
        ));
    }
    let (_, format, url, extension, codec) = usable
        .into_iter()
        .max_by_key(|row| row.0)
        .ok_or(Error::Challenge)?;
    Ok(ResolvedStream {
        url: url.into(),
        headers: BTreeMap::from([
            ("User-Agent".into(), USER_AGENT.into()),
            ("Referer".into(), format!("{ORIGIN}/")),
            ("Origin".into(), ORIGIN.into()),
        ]),
        format_id: format["itag"].as_u64().map(|n| n.to_string()),
        extension: Some(extension.into()),
        audio_codec: Some(codec.into()),
        duration_ms: candidate.duration_ms,
    })
}

fn fallback<T>(
    native: Result<T, Error>,
    sidecar: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    match native {
        Ok(value) => Ok(value),
        Err(Error::InvalidInput) => Err(Error::InvalidInput.to_string()),
        Err(reason) => sidecar().map_err(|e| format!("{reason}; yt-dlp fallback: {e}")),
    }
}
pub fn search(paths: SidecarPaths, query: &str, limit: u8) -> Result<Vec<TrackCandidate>, String> {
    validate_search(query, limit).map_err(|e| e.to_string())?;
    fallback(
        Client::production().and_then(|c| c.search(query, limit)),
        || {
            crate::commands::accounts::configured_sidecar(paths, true)?
                .search(query, limit)
                .map_err(|e| e.to_string())
        },
    )
}
pub fn resolve(paths: SidecarPaths, url: &str) -> Result<TrackCandidate, String> {
    let id = video_id(url).map_err(|e| e.to_string())?;
    let page = format!("{ORIGIN}/watch?v={id}");
    fallback(
        Client::production().and_then(|c| metadata(&c.player(&id)?, &id)),
        || {
            crate::commands::accounts::configured_sidecar(paths, true)?
                .resolve(&page)
                .map_err(|e| e.to_string())
        },
    )
}
pub fn resolve_audio(paths: SidecarPaths, url: &str) -> Result<ResolvedStream, String> {
    let id = video_id(url).map_err(|e| e.to_string())?;
    let page = format!("{ORIGIN}/watch?v={id}");
    fallback(
        Client::production().and_then(|c| audio(&c.player(&id)?, &id)),
        || {
            crate::commands::accounts::configured_sidecar(paths, true)?
                .resolve_audio(&page)
                .map_err(|e| e.to_string())
        },
    )
}

#[cfg(test)]
#[path = "youtube_tests.rs"]
mod tests;
