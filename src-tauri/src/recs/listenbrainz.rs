use super::{valid_mbid, Bucket, Candidate};
use reqwest::{
    blocking::{Client, RequestBuilder},
    header::{HeaderMap, HeaderValue, AUTHORIZATION},
};
use serde_json::{json, Value};
use std::{
    io::Read,
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub const ORIGIN: &str = "https://api.listenbrainz.org";
const MAX_RESPONSE: u64 = 2 * 1024 * 1024;
#[derive(Clone, Copy, Debug)]
pub enum Mode {
    Easy,
    Medium,
    Hard,
}
impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Medium => "medium",
            Self::Hard => "hard",
        }
    }
    fn bucket(self) -> Bucket {
        if matches!(self, Self::Hard) {
            Bucket::Explore
        } else {
            Bucket::Safe
        }
    }
}
pub struct ListenBrainz {
    http: Http,
    token: Zeroizing<String>,
    origin: String,
}
pub struct Http {
    client: Client,
    last: Option<Instant>,
}
impl Http {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            client: Client::builder()
                .use_rustls_tls()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(25))
                .user_agent("MeloDesktop/0.1 (https://github.com/augustlies/melo-desktop)")
                .build()
                .map_err(|_| "无法创建推荐请求客户端")?,
            last: None,
        })
    }
    pub fn get(&self, url: &str) -> RequestBuilder {
        self.client.get(url)
    }
    pub fn post(&self, url: &str) -> RequestBuilder {
        self.client.post(url)
    }
    pub fn json(&mut self, request: RequestBuilder) -> Result<Value, String> {
        if let Some(last) = self.last {
            if let Some(wait) = Duration::from_millis(1100).checked_sub(last.elapsed()) {
                thread::sleep(wait);
            }
        }
        self.last = Some(Instant::now());
        let response = request
            .send()
            .map_err(|_| "推荐服务请求失败或超时，请稍后重试")?;
        if !response.status().is_success() {
            return Err(match response.status().as_u16() {
                401 | 403 => "推荐服务拒绝授权，请检查自己的 Token / API Key",
                429 => "推荐服务限流，请稍后再试",
                _ => "推荐服务暂时不可用",
            }
            .into());
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE)
        {
            return Err("推荐服务响应过大".into());
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "推荐响应读取失败")?;
        if bytes.len() as u64 > MAX_RESPONSE {
            return Err("推荐服务响应过大".into());
        }
        serde_json::from_slice(&bytes).map_err(|_| "推荐服务返回了无效 JSON".into())
    }
}
impl ListenBrainz {
    pub fn new(token: Zeroizing<String>) -> Result<Self, String> {
        validate_token(&token)?;
        Ok(Self {
            http: Http::new()?,
            token,
            origin: ORIGIN.into(),
        })
    }
    fn headers(&self) -> Result<HeaderMap, String> {
        let mut value = HeaderValue::from_str(&format!("Token {}", self.token.as_str()))
            .map_err(|_| "ListenBrainz Token 无效")?;
        value.set_sensitive(true);
        let mut map = HeaderMap::new();
        map.insert(AUTHORIZATION, value);
        Ok(map)
    }
    pub fn lookup(&mut self, seeds: &[Candidate]) -> Result<Vec<Option<(String, String)>>, String> {
        if seeds.is_empty() || seeds.len() > 15 {
            return Err("lookup 每批需 1–15 首种子".into());
        }
        let body = json!({"recordings":seeds.iter().map(|c|json!({"artist_name":c.artist,"recording_name":c.title})).collect::<Vec<_>>()});
        let request = self
            .http
            .post(&format!("{}/1/metadata/lookup/", self.origin))
            .headers(self.headers()?)
            .json(&body);
        let value = self.http.json(request)?;
        parse_lookup(&value, seeds)
    }
    pub fn radio(&mut self, artist_mbids: &[String], mode: Mode) -> Result<Vec<Candidate>, String> {
        if artist_mbids.is_empty()
            || artist_mbids.len() > 5
            || artist_mbids.iter().any(|id| !valid_mbid(id))
        {
            return Err("请先为喜欢的音乐查找 MusicBrainz 艺人身份".into());
        }
        let prompt = artist_mbids
            .iter()
            .map(|id| format!("artist:({id})"))
            .collect::<Vec<_>>()
            .join(" ");
        let request = self
            .http
            .get(&format!("{}/1/explore/lb-radio", self.origin))
            .headers(self.headers()?)
            .query(&[("prompt", prompt.as_str()), ("mode", mode.name())]);
        parse_radio(&self.http.json(request)?, mode)
    }
}
pub fn validate_token(token: &str) -> Result<(), String> {
    if !valid_mbid(token) {
        return Err("ListenBrainz User Token 应为账号设置页中的 UUID".into());
    }
    Ok(())
}
fn parse_lookup(
    value: &Value,
    seeds: &[Candidate],
) -> Result<Vec<Option<(String, String)>>, String> {
    let rows = value
        .as_array()
        .or_else(|| value.get("recordings").and_then(Value::as_array))
        .ok_or("ListenBrainz lookup 响应结构无效")?;
    if rows.len() != seeds.len() {
        return Err("ListenBrainz lookup 数量与请求不符".into());
    }
    Ok(rows
        .iter()
        .zip(seeds)
        .map(|(row, seed)| {
            let recording = row.get("recording_mbid")?.as_str()?;
            let artist = row.get("artist_mbids")?.as_array()?.first()?.as_str()?;
            // The mapper is fuzzy. Do not bind an unrelated recording just because it returned a result.
            let title = row.get("recording_name")?.as_str()?;
            let name = row.get("artist_credit_name")?.as_str()?;
            let norm = crate::sources::matcher::normalize;
            (valid_mbid(recording)
                && valid_mbid(artist)
                && norm(title) == norm(&seed.title)
                && norm(name) == norm(&seed.artist))
            .then(|| (recording.to_lowercase(), artist.to_lowercase()))
        })
        .collect())
}
fn recording_id(track: &Value) -> Option<String> {
    track
        .get("identifier")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .find_map(|identifier| {
            let url = url::Url::parse(identifier).ok()?;
            if url.host_str() != Some("musicbrainz.org")
                || !["https", "http"].contains(&url.scheme())
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return None;
            }
            let id = url.path().strip_prefix("/recording/")?;
            valid_mbid(id).then(|| id.to_lowercase())
        })
}
pub fn parse_radio(value: &Value, mode: Mode) -> Result<Vec<Candidate>, String> {
    let tracks = value
        .pointer("/payload/jspf/playlist/track")
        .and_then(Value::as_array)
        .ok_or("ListenBrainz radio 响应结构无效")?;
    if tracks.len() > 500 {
        return Err("ListenBrainz radio 候选过多".into());
    }
    Ok(tracks
        .iter()
        .enumerate()
        .filter_map(|(i, track)| {
            let title = track.get("title")?.as_str()?.trim();
            let artist = track.get("creator")?.as_str()?.trim();
            if title.is_empty() || artist.is_empty() || title.len() > 2048 || artist.len() > 2048 {
                return None;
            }
            let recording_mbid = recording_id(track)?;
            Some(Candidate {
                id: format!("lb:{recording_mbid}"),
                title: title.into(),
                artist: artist.into(),
                album: track.get("album").and_then(Value::as_str).map(String::from),
                duration_ms: track.get("duration").and_then(Value::as_u64).unwrap_or(0),
                isrc: None,
                recording_mbid: Some(recording_mbid),
                artist_mbid: None,
                tags: Vec::new(),
                bucket: mode.bucket(),
                relevance: (1.0 - i as f64 / 1000.0).max(0.0),
                loved: false,
                completed: 0,
                loops: 0,
                skips: 0,
                affinity: 0.0,
                disliked: false,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
    };
    const TOKEN: &str = "db92a151-1ac2-438b-bc43-b82e149ddd50";
    const RECORDING: &str = "8f3471b5-7e6a-48da-86a9-c1c07a0f47ae";
    fn radio_fixture() -> Value {
        json!({"payload":{"jspf":{"playlist":{"track":[{"title":"Song","creator":"Artist","album":"Album","duration":180000,"identifier":[format!("https://musicbrainz.org/recording/{RECORDING}")]}]}}}})
    }
    #[test]
    fn jspf_is_metadata_only_and_modes_map_to_separate_buckets() {
        for mode in [Mode::Easy, Mode::Medium, Mode::Hard] {
            let rows = parse_radio(&radio_fixture(), mode).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].bucket, mode.bucket());
            assert_eq!(rows[0].duration_ms, 180000);
        }
        let mut bad = radio_fixture();
        bad["payload"]["jspf"]["playlist"]["track"][0]["identifier"] =
            json!(["https://evil.test/recording/no"]);
        assert!(parse_radio(&bad, Mode::Hard).unwrap().is_empty());
        assert!(parse_radio(&json!({"error":"bad"}), Mode::Easy).is_err());
    }
    #[test]
    fn authenticated_post_lookup_and_three_radio_modes_use_the_documented_contract() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (sender, receiver) = mpsc::channel();
        let server = thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut bytes = Vec::new();
                let header_end = loop {
                    let mut buf = [0; 2048];
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buf[..n]);
                    if let Some(i) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let header = String::from_utf8_lossy(&bytes[..header_end]);
                let length = header
                    .lines()
                    .find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|s| s.parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                while bytes.len() < header_end + length {
                    let mut buf = [0; 2048];
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buf[..n]);
                }
                let request = String::from_utf8(bytes).unwrap();
                assert!(request
                    .to_lowercase()
                    .contains(&format!("authorization: token {TOKEN}")));
                let response=if request.starts_with("POST "){json!([{"recording_mbid":RECORDING,"artist_mbids":[TOKEN],"recording_name":"Song","artist_credit_name":"Artist"}])}else{radio_fixture()}.to_string();
                sender.send(request).unwrap();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
            }
        });
        let mut provider = ListenBrainz::new(Zeroizing::new(TOKEN.into())).unwrap();
        provider.origin = origin;
        let seed = parse_radio(&radio_fixture(), Mode::Easy).unwrap().remove(0);
        let lookup = provider.lookup(&[seed]).unwrap();
        assert_eq!(lookup[0], Some((RECORDING.into(), TOKEN.into())));
        for mode in [Mode::Easy, Mode::Medium, Mode::Hard] {
            assert_eq!(provider.radio(&[TOKEN.into()], mode).unwrap().len(), 1);
        }
        server.join().unwrap();
        let requests: Vec<_> = receiver.try_iter().collect();
        assert!(requests[0].starts_with("POST /1/metadata/lookup/ "));
        assert!(requests[0].contains("\"recordings\""));
        for (request, mode) in requests[1..].iter().zip(["easy", "medium", "hard"]) {
            assert!(request.starts_with("GET /1/explore/lb-radio?prompt="));
            assert!(request.contains(&format!("mode={mode}")));
        }
    }
    #[test]
    fn fuzzy_mapping_cannot_poison_a_seed_and_service_bodies_are_never_echoed() {
        let seed = parse_radio(&radio_fixture(), Mode::Easy).unwrap().remove(0);
        let rows = json!([{"recording_mbid":RECORDING,"artist_mbids":[TOKEN],"recording_name":"Wrong Song","artist_credit_name":"Artist"}]);
        assert_eq!(parse_lookup(&rows, &[seed]).unwrap(), vec![None]);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            assert!(stream.read(&mut buf).unwrap() > 0);
            let body = "synthetic-private-response";
            write!(stream,"HTTP/1.1 429 Too Many Requests\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let mut http = Http::new().unwrap();
        let error = http.json(http.get(&address)).unwrap_err();
        assert!(error.contains("限流"));
        assert!(!error.contains("synthetic"));
        server.join().unwrap();
    }
}

/// JSPF may omit duration. Fetch the canonical recording length only when a
/// user/background matcher needs it; never guess a duration from a search hit.
pub fn ensure_duration_checked(
    path: &std::path::Path,
    id: &str,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    use rusqlite::{params, OptionalExtension};
    use std::sync::{Mutex, OnceLock};
    check()?;
    let mut db = crate::db::open(path)?;
    let recording: Option<String> = db
        .query_row(
            "SELECT recording_mbid FROM tracks WHERE id=?1 AND duration_ms=0",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(crate::db::library::err)?
        .flatten();
    let Some(recording) = recording.filter(|id| valid_mbid(id)) else {
        return Ok(());
    };
    static NEXT: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    let mut last = NEXT
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| "MusicBrainz 请求队列不可用")?;
    if let Some(at) = *last {
        if let Some(wait) = Duration::from_millis(1100).checked_sub(at.elapsed()) {
            thread::sleep(wait);
        }
    }
    let mut http = Http::new()?;
    check()?;
    *last = Some(Instant::now());
    let value = http.json(
        http.get(&format!(
            "https://musicbrainz.org/ws/2/recording/{recording}"
        ))
        .query(&[("fmt", "json")]),
    )?;
    let length = recording_length(&value, &recording)?;
    check()?;
    let tx = db.transaction().map_err(crate::db::library::err)?;
    tx.execute(
        "UPDATE tracks SET duration_ms=?1 WHERE id=?2 AND recording_mbid=?3 AND duration_ms=0",
        params![length as i64, id, recording],
    )
    .map_err(crate::db::library::err)?;
    check()?;
    tx.commit().map_err(crate::db::library::err)
}
fn recording_length(value: &Value, expected: &str) -> Result<u64, String> {
    if value.get("id").and_then(Value::as_str) != Some(expected) {
        return Err("MusicBrainz 返回的录音身份不符".into());
    }
    value
        .get("length")
        .and_then(Value::as_u64)
        .filter(|length| (1..=86_400_000).contains(length))
        .ok_or_else(|| "这首推荐暂无可靠时长；请导入原版链接或本地音频".to_string())
}
#[cfg(test)]
mod duration_tests {
    use super::*;
    #[test]
    fn only_a_known_recording_with_a_bounded_canonical_length_can_enable_matching() {
        assert_eq!(
            recording_length(&json!({"id":"expected","length":180000}), "expected").unwrap(),
            180000
        );
        for v in [
            json!({"id":"other","length":180000}),
            json!({"id":"expected"}),
            json!({"id":"expected","length":0}),
            json!({"id":"expected","length":86_400_001}),
        ] {
            assert!(recording_length(&v, "expected").is_err());
        }
    }
}
