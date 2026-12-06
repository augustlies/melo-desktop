//! PKCE and bounded Spotify metadata transport. Tokens never cross IPC or enter SQLite.
use super::{
    session::Session,
    vault::{MasterKeyStore, SecretId, Vault},
};
use aes_gcm::aead::{rand_core::RngCore, OsRng};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
use zeroize::Zeroizing;

const SCOPES: &str = "user-library-read playlist-read-private playlist-read-collaborative";
const MAX_BODY: u64 = 8 * 1024 * 1024;
const MAX_PAGES: usize = 2000;
pub fn unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn random_secret() -> Result<Zeroizing<String>, String> {
    let mut bytes = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| "系统随机数不可用")?;
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(bytes)))
}
pub fn validate_client_id(id: &str) -> Result<(), String> {
    if id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err("请输入 Spotify 开发者面板中的 32 位 Client ID".into())
    }
}
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub struct Login {
    listener: TcpListener,
    pub redirect_uri: String,
    pub authorization_url: Url,
    verifier: Zeroizing<String>,
    state: Zeroizing<String>,
    client_id: String,
}
impl Login {
    pub fn bind(client_id: &str, port: u16) -> Result<Self, String> {
        validate_client_id(client_id)?;
        if port < 1024 {
            return Err("回调端口须在 1024–65535 之间".into());
        }
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
            .map_err(|_| "回调端口已被占用，请更换端口并更新 Spotify Redirect URI")?;
        listener
            .set_nonblocking(true)
            .map_err(|_| "无法配置回调监听")?;
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let verifier = random_secret()?;
        let state = random_secret()?;
        let mut authorization_url: Url = "https://accounts.spotify.com/authorize".parse().unwrap();
        authorization_url.query_pairs_mut().extend_pairs([
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", &redirect_uri),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge(&verifier)),
            ("state", &state),
            ("scope", SCOPES),
        ]);
        Ok(Self {
            listener,
            redirect_uri,
            authorization_url,
            verifier,
            state,
            client_id: client_id.into(),
        })
    }
    pub fn wait(&self, session: &Session, timeout: Duration) -> Result<Zeroizing<String>, String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            session.check()?;
            match self.listener.accept() {
                Ok((mut stream, peer)) => {
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    stream
                        .set_read_timeout(Some(Duration::from_millis(500)))
                        .map_err(|_| "无法读取登录回调")?;
                    stream
                        .set_write_timeout(Some(Duration::from_millis(500)))
                        .map_err(|_| "无法发送登录回调")?;
                    let mut bytes = Zeroizing::new(Vec::new());
                    let mut buffer = [0; 1024];
                    while bytes.len() < 8192 && !bytes.ends_with(b"\r\n\r\n") {
                        session.check()?;
                        if Instant::now() >= deadline {
                            return Err("Spotify 登录已超时，请重试".into());
                        }
                        match stream.read(&mut buffer) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => bytes.extend_from_slice(&buffer[..n]),
                        }
                    }
                    let result = std::str::from_utf8(&bytes)
                        .ok()
                        .and_then(|request| callback(request, &self.redirect_uri, &self.state));
                    let (status, body) = if result.is_some() {
                        ("200 OK", "Melo: You can close this tab.")
                    } else {
                        (
                            "400 Bad Request",
                            "Melo: Invalid callback. Continue in the original login tab.",
                        )
                    };
                    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                    if let Some(result) = result {
                        session.check()?;
                        return result;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                Err(_) => return Err("回调监听失败".into()),
            }
        }
        Err("Spotify 登录已超时，请重试".into())
    }
}
// Invalid paths/hosts/state must not consume the login. Duplicated query keys
// are rejected, and denial is accepted only with the correct state.
fn callback(
    request: &str,
    redirect: &str,
    state: &str,
) -> Option<Result<Zeroizing<String>, String>> {
    if request.len() > 8192 || !request.ends_with("\r\n\r\n") {
        return None;
    }
    let mut lines = request.split("\r\n");
    let parts: Vec<_> = lines.next()?.split(' ').collect();
    if parts.len() != 3
        || parts[0] != "GET"
        || parts[2] != "HTTP/1.1"
        || !parts[1].starts_with("/callback?")
    {
        return None;
    }
    let base: Url = redirect.parse().ok()?;
    let hosts: Vec<_> = lines
        .filter_map(|line| line.split_once(':'))
        .filter(|(key, _)| key.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.trim())
        .collect();
    if hosts != [format!("127.0.0.1:{}", base.port()?).as_str()] {
        return None;
    }
    let url = base.join(parts[1]).ok()?;
    if url.path() != "/callback" || url.fragment().is_some() {
        return None;
    }
    let mut keys = HashSet::new();
    let mut code = None;
    let mut received_state = None;
    let mut denied = false;
    for (key, value) in url.query_pairs() {
        if !keys.insert(key.to_string()) {
            return None;
        }
        match key.as_ref() {
            "state" => received_state = Some(value.into_owned()),
            "code" => code = Some(Zeroizing::new(value.into_owned())),
            "error" => denied = true,
            _ => {}
        }
    }
    if received_state.as_deref() != Some(state) {
        return None;
    }
    if denied {
        return Some(Err("Spotify 授权已拒绝".into()));
    }
    code.filter(|value| !value.is_empty()).map(Ok)
}

#[derive(Serialize, Deserialize)]
pub struct Tokens {
    client_id: String,
    access_token: Zeroizing<String>,
    refresh_token: Zeroizing<String>,
    expires_at: u64,
}
#[derive(Deserialize)]
struct TokenResponse {
    access_token: Zeroizing<String>,
    refresh_token: Option<Zeroizing<String>>,
    expires_in: u64,
    token_type: String,
    scope: Option<String>,
}
#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MetadataTrack {
    pub external_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub isrc: Option<String>,
    pub cover_url: Option<String>,
}
pub struct MetadataPlaylist {
    pub external_id: String,
    pub name: String,
    pub tracks: Vec<MetadataTrack>,
    pub saved: bool,
}
pub struct Snapshot {
    pub playlists: Vec<MetadataPlaylist>,
}
pub struct Api {
    client: Client,
    accounts: Url,
    api: Url,
}
impl Api {
    pub fn production() -> Result<Self, String> {
        Ok(Self {
            client: Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| "无法初始化网络")?,
            accounts: "https://accounts.spotify.com/".parse().unwrap(),
            api: "https://api.spotify.com/v1/".parse().unwrap(),
        })
    }
    pub fn exchange(&self, login: &Login, code: &str) -> Result<Tokens, String> {
        let response = self.token(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &login.redirect_uri),
            ("client_id", &login.client_id),
            ("code_verifier", &login.verifier),
        ])?;
        self.tokens(&login.client_id, response, None)
    }
    fn token(&self, fields: &[(&str, &str)]) -> Result<TokenResponse, String> {
        let response = self
            .client
            .post(self.accounts.join("api/token").unwrap())
            .form(fields)
            .send()
            .map_err(|_| "Spotify 认证网络失败，请重试")?;
        let response: TokenResponse = json(response)?;
        if !response.token_type.eq_ignore_ascii_case("bearer")
            || response.access_token.is_empty()
            || response.expires_in == 0
            || response.expires_in > 86400
        {
            return Err("Spotify token 响应格式无效".into());
        }
        if response.scope.as_deref().is_some_and(|scopes| {
            SCOPES
                .split_whitespace()
                .any(|scope| !scopes.split_whitespace().any(|granted| granted == scope))
        }) {
            return Err("Spotify 未授予曲库和歌单读取权限，请重新登录".into());
        }
        Ok(response)
    }
    fn tokens(
        &self,
        client: &str,
        response: TokenResponse,
        previous: Option<Zeroizing<String>>,
    ) -> Result<Tokens, String> {
        let refresh_token = response
            .refresh_token
            .filter(|v| !v.is_empty())
            .or(previous)
            .ok_or("Spotify 未返回 refresh token，请重新登录")?;
        Ok(Tokens {
            client_id: client.into(),
            access_token: response.access_token,
            refresh_token,
            expires_at: unix_time() + response.expires_in,
        })
    }
    pub fn authorized<K: MasterKeyStore>(
        &self,
        vault: &Vault<K>,
        session: &Session,
    ) -> Result<Tokens, String> {
        let secret = vault
            .get(SecretId::SpotifyTokens)
            .map_err(|e| e.to_string())?
            .ok_or("请先登录 Spotify")?;
        let tokens: Tokens =
            serde_json::from_str(&secret).map_err(|_| "Spotify 凭据格式无效，请重新登录")?;
        validate_client_id(&tokens.client_id)?;
        if tokens.expires_at > unix_time() + 60 {
            return Ok(tokens);
        }
        session.check()?;
        let response = self.token(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &tokens.refresh_token),
            ("client_id", &tokens.client_id),
        ])?;
        let tokens = self.tokens(&tokens.client_id, response, Some(tokens.refresh_token))?;
        session.check()?;
        save_tokens(vault, &tokens)?;
        Ok(tokens)
    }
    fn get(&self, url: Url, token: &str) -> Result<serde_json::Value, String> {
        // Pagination cannot send bearer credentials to another origin/path.
        if url.origin() != self.api.origin()
            || !url.path().starts_with(self.api.path())
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err("Spotify 分页地址无效".into());
        }
        let response = self
            .client
            .get(url)
            .bearer_auth(token)
            .send()
            .map_err(|_| "Spotify 网络失败，请重试")?;
        json(response)
    }
    fn pages(
        &self,
        first: &str,
        token: &str,
        session: &Session,
    ) -> Result<Vec<serde_json::Value>, String> {
        let mut url = self.api.join(first).map_err(|_| "Spotify 请求地址无效")?;
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for _ in 0..MAX_PAGES {
            session.check()?;
            if !seen.insert(url.to_string()) {
                return Err("Spotify 分页循环，未改动本地曲库".into());
            }
            let page = self.get(url, token)?;
            let rows = page
                .get("items")
                .and_then(|v| v.as_array())
                .ok_or("Spotify 列表响应格式无效")?;
            items.extend(rows.iter().cloned());
            if items.len() > 100_000 {
                return Err("Spotify 同步超过 100,000 项上限".into());
            }
            match page.get("next") {
                Some(serde_json::Value::Null) => return Ok(items),
                Some(serde_json::Value::String(next)) => {
                    url = next.parse().map_err(|_| "Spotify 分页地址无效")?
                }
                _ => return Err("Spotify 分页响应无效".into()),
            }
        }
        Err("Spotify 分页超过上限，未改动本地曲库".into())
    }
    pub fn playlist(
        &self,
        id: &str,
        tokens: &Tokens,
        session: &Session,
    ) -> Result<Snapshot, String> {
        if id.len() != 22 || !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err("Spotify 歌单 ID 无效".into());
        }
        session.check()?;
        let metadata = self.get(
            self.api
                .join(&format!("playlists/{id}"))
                .map_err(|_| "歌单地址无效")?,
            &tokens.access_token,
        )?;
        let tracks = parse_items(self.pages(
            &format!("playlists/{id}/items?limit=50"),
            &tokens.access_token,
            session,
        )?);
        session.check()?;
        Ok(Snapshot {
            playlists: vec![MetadataPlaylist {
                external_id: id.into(),
                name: metadata
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Spotify 歌单")
                    .into(),
                tracks,
                saved: false,
            }],
        })
    }

    pub fn snapshot(&self, tokens: &Tokens, session: &Session) -> Result<Snapshot, String> {
        session.check()?;
        let me = self.get(self.api.join("me").unwrap(), &tokens.access_token)?;
        let owner = me
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .ok_or("Spotify 账号响应无效")?;
        let saved = self.pages("me/tracks?limit=50", &tokens.access_token, session)?;
        let mut playlists = vec![MetadataPlaylist {
            external_id: format!("saved:{owner}"),
            name: "Spotify · 喜欢的音乐".into(),
            saved: true,
            tracks: parse_items(saved),
        }];
        for playlist in self.pages("me/playlists?limit=50", &tokens.access_token, session)? {
            if playlist.pointer("/owner/id").and_then(|v| v.as_str()) != Some(owner) {
                continue;
            }
            let Some(id) = playlist
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|v| v.bytes().all(|c| c.is_ascii_alphanumeric()) && !v.is_empty())
            else {
                return Err("Spotify 歌单 ID 无效".into());
            };
            let rows = self.pages(
                &format!("playlists/{id}/items?limit=50"),
                &tokens.access_token,
                session,
            )?;
            playlists.push(MetadataPlaylist {
                external_id: id.into(),
                name: playlist
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Spotify 歌单")
                    .into(),
                tracks: parse_items(rows),
                saved: false,
            });
            if playlists
                .iter()
                .map(|list| list.tracks.len())
                .sum::<usize>()
                > 100_000
            {
                return Err("Spotify 同步超过 100,000 项上限".into());
            }
        }
        session.check()?;
        Ok(Snapshot { playlists })
    }
}
fn json<T: serde::de::DeserializeOwned>(response: Response) -> Result<T, String> {
    match response.status().as_u16() {
        200..=299 => {}
        401 => return Err("Spotify 登录已失效，请重新登录".into()),
        403 => return Err("Spotify 拒绝访问，请检查应用模式、账号白名单和读取权限".into()),
        429 => return Err("Spotify 请求过于频繁，请稍后同步".into()),
        _ => return Err("Spotify 服务返回错误，请稍后重试".into()),
    }
    let mut body = Zeroizing::new(Vec::new());
    response
        .take(MAX_BODY + 1)
        .read_to_end(&mut body)
        .map_err(|_| "无法读取 Spotify 响应")?;
    if body.len() as u64 > MAX_BODY {
        return Err("Spotify 响应超过大小上限".into());
    }
    serde_json::from_slice(&body).map_err(|_| "Spotify 响应格式无效".into())
}
pub fn save_tokens<K: MasterKeyStore>(vault: &Vault<K>, tokens: &Tokens) -> Result<(), String> {
    let value = Zeroizing::new(serde_json::to_string(tokens).map_err(|_| "无法保存 Spotify 凭据")?);
    vault
        .set(SecretId::SpotifyTokens, value)
        .map_err(|e| e.to_string())
}
fn parse_items(items: Vec<serde_json::Value>) -> Vec<MetadataTrack> {
    items
        .into_iter()
        .filter_map(|item| {
            let track = item.get("item").or_else(|| item.get("track"))?;
            if track.get("is_local").and_then(|v| v.as_bool()) == Some(true)
                || track.get("type").and_then(|v| v.as_str()) != Some("track")
            {
                return None;
            }
            let external_id = track.get("id")?.as_str()?.to_string();
            if external_id.is_empty() {
                return None;
            }
            Some(MetadataTrack {
                external_id,
                title: track.get("name")?.as_str()?.into(),
                artist: track
                    .get("artists")?
                    .as_array()?
                    .iter()
                    .filter_map(|v| v.get("name")?.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                album: track
                    .pointer("/album/name")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                duration_ms: track
                    .get("duration_ms")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0)
                    .min(i64::MAX as u64),
                isrc: track
                    .pointer("/external_ids/isrc")
                    .and_then(|v| v.as_str())
                    .filter(|v| !v.is_empty())
                    .map(|v| v.to_ascii_uppercase()),
                cover_url: track
                    .pointer("/album/images/0/url")
                    .and_then(|v| v.as_str())
                    .filter(|v| v.starts_with("https://"))
                    .map(str::to_owned),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{session::Slot, vault::VaultError};
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    struct Keys(Mutex<Option<[u8; 32]>>);
    impl MasterKeyStore for Keys {
        fn load(&self) -> Result<Option<Zeroizing<[u8; 32]>>, VaultError> {
            Ok(self.0.lock().unwrap().map(Zeroizing::new))
        }
        fn store(&self, key: &[u8; 32]) -> Result<(), VaultError> {
            *self.0.lock().unwrap() = Some(*key);
            Ok(())
        }
    }
    fn session() -> Session {
        Arc::new(Slot::default()).begin().unwrap()
    }
    fn mock(
        responses: Vec<(&'static str, u16, serde_json::Value)>,
    ) -> (Api, std::thread::JoinHandle<Vec<String>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}/", server.local_addr().unwrap());
        server.set_nonblocking(true).unwrap();
        let response_origin = origin.clone();
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (path, status, body) in responses {
                let start = Instant::now();
                let mut stream = loop {
                    match server.accept() {
                        Ok((stream, _)) => break stream,
                        Err(_) if start.elapsed() < Duration::from_secs(8) => {
                            std::thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("missing mock request {path}: {e}"),
                    }
                };
                // Winsock inherits FIONBIO from the listener; Unix accept does
                // not. Read a complete HTTP request in bounded blocking mode.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                let mut chunk = [0; 4096];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..n]);
                    if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&request[..end]);
                        let len = head
                            .lines()
                            .filter_map(|l| l.split_once(':'))
                            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                            .map(|(_, v)| v.trim().parse::<usize>().unwrap())
                            .unwrap_or(0);
                        if request.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                let request = String::from_utf8(request).unwrap();
                assert!(
                    request.lines().next().unwrap().contains(path),
                    "unexpected path: {}",
                    request.lines().next().unwrap()
                );
                requests.push(request);
                let body = body.to_string().replace("$ORIGIN", &response_origin);
                write!(stream,"HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            }
            requests
        });
        let mut api = Api::production().unwrap();
        api.accounts = origin.parse().unwrap();
        api.api = Url::parse(&origin).unwrap().join("v1/").unwrap();
        (api, handle)
    }
    fn track(id: &str) -> serde_json::Value {
        json!({"id":id,"type":"track","name":"歌曲","artists":[{"name":"艺人"}],"album":{"name":"专辑","images":[]},"duration_ms":123456,"external_ids":{"isrc":"test12345678"}})
    }
    #[test]
    fn pkce_rfc7636_and_strict_callback_validation() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let redirect = "http://127.0.0.1:43821/callback";
        let request =
            |target: &str| format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:43821\r\n\r\n");
        assert_eq!(
            &**callback(
                &request("/callback?code=synthetic&state=expected"),
                redirect,
                "expected"
            )
            .unwrap()
            .unwrap(),
            "synthetic"
        );
        for path in [
            "/callback?code=x&state=wrong",
            "/callback?code=x",
            "/wrong?code=x&state=expected",
            "/callback?code=x&state=expected&state=expected",
            "/callback?code=x&code=y&state=expected",
        ] {
            assert!(callback(&request(path), redirect, "expected").is_none());
        }
        assert!(callback(
            &request("/callback?error=access_denied&state=expected"),
            redirect,
            "expected"
        )
        .unwrap()
        .is_err());
        assert!(callback(
            &request("/callback?code=x&state=expected")
                .replace("Host: 127.0.0.1:43821", "Host: evil.test"),
            redirect,
            "expected"
        )
        .is_none());
        assert!(validate_client_id("invalid").is_err());
    }
    #[test]
    fn actual_loopback_rejects_wrong_state_then_accepts_code_and_times_out_or_cancels() {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let login = Login::bind(&"a".repeat(32), port).unwrap();
        let state = login.state.to_string();
        let redirect = login.redirect_uri.clone();
        let sender = std::thread::spawn(move || {
            let client = Client::builder().no_proxy().build().unwrap();
            assert_eq!(
                client
                    .get(format!("{redirect}?code=x&state=wrong"))
                    .send()
                    .unwrap()
                    .status(),
                400
            );
            assert_eq!(
                client
                    .get(format!("{redirect}?code=synthetic&state={state}"))
                    .send()
                    .unwrap()
                    .status(),
                200
            );
        });
        assert_eq!(
            &**login.wait(&session(), Duration::from_secs(3)).unwrap(),
            "synthetic"
        );
        sender.join().unwrap();
        assert!(login
            .wait(&session(), Duration::from_millis(60))
            .unwrap_err()
            .contains("超时"));
        let slot = Arc::new(Slot::default());
        let active = slot.begin().unwrap();
        assert!(slot.begin().is_err());
        slot.cancel();
        assert!(login
            .wait(&active, Duration::from_secs(3))
            .unwrap_err()
            .contains("取消"));
        drop(active);
        assert!(slot.begin().is_ok());
    }
    #[test]
    fn exchange_posts_verifier_and_redirect_without_client_secret() {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let login = Login::bind(&"a".repeat(32), port).unwrap();
        let (api, handle) = mock(vec![(
            "/api/token",
            200,
            json!({"access_token":"synthetic-access","refresh_token":"synthetic-refresh","token_type":"Bearer","expires_in":3600,"scope":SCOPES}),
        )]);
        let tokens = api.exchange(&login, "synthetic-code").unwrap();
        assert_eq!(&*tokens.refresh_token, "synthetic-refresh");
        let request = handle.join().unwrap().remove(0);
        let fields: std::collections::HashMap<_, _> =
            url::form_urlencoded::parse(request.split("\r\n\r\n").nth(1).unwrap().as_bytes())
                .into_owned()
                .collect();
        assert_eq!(fields["code_verifier"], *login.verifier);
        assert_eq!(fields["redirect_uri"], login.redirect_uri);
        assert!(!fields.contains_key("client_secret"));
    }
    #[test]
    fn expired_access_refresh_preserves_refresh_token_and_errors_preserve_vault() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("auth"), Keys(Mutex::new(None)));
        let tokens = Tokens {
            client_id: "a".repeat(32),
            access_token: Zeroizing::new("old-access".into()),
            refresh_token: Zeroizing::new("synthetic-refresh".into()),
            expires_at: 0,
        };
        save_tokens(&vault, &tokens).unwrap();
        let (api, handle) = mock(vec![(
            "/api/token",
            200,
            json!({"access_token":"new-access","token_type":"bearer","expires_in":3600}),
        )]);
        let refreshed = api.authorized(&vault, &session()).unwrap();
        handle.join().unwrap();
        assert_eq!(&*refreshed.refresh_token, "synthetic-refresh");
        assert_eq!(&*refreshed.access_token, "new-access");
        let stored = vault.get(SecretId::SpotifyTokens).unwrap().unwrap();
        assert!(stored.contains("new-access"));
        let mut expired = refreshed;
        expired.expires_at = 0;
        save_tokens(&vault, &expired).unwrap();
        let before = std::fs::read(dir.path().join("auth/secrets.enc")).unwrap();
        let (api, handle) = mock(vec![(
            "/api/token",
            401,
            json!({"error":"synthetic-refresh MUST NOT LEAK"}),
        )]);
        let error = api.authorized(&vault, &session()).err().unwrap();
        handle.join().unwrap();
        assert!(!error.contains("synthetic-refresh"));
        assert_eq!(
            before,
            std::fs::read(dir.path().join("auth/secrets.enc")).unwrap()
        );
    }
    #[test]
    fn paginated_saved_tracks_and_only_owned_playlist_items_persist_isrc() {
        let (api, handle) = mock(vec![
            ("/v1/me ", 200, json!({"id":"owner"})),
            (
                "/v1/me/tracks?limit=50",
                200,
                json!({"items":[{"track":track("saved")},{"track":null}],"next":"$ORIGINv1/me/tracks?offset=1"}),
            ),
            (
                "/v1/me/tracks?offset=1",
                200,
                json!({"items":[{"track":track("saved2")}],"next":null}),
            ),
            (
                "/v1/me/playlists?limit=50",
                200,
                json!({"items":[{"id":"mine","name":"我的歌单","owner":{"id":"owner"}},{"id":"foreign","owner":{"id":"other"}}],"next":null}),
            ),
            (
                "/v1/playlists/mine/items?limit=50",
                200,
                json!({"items":[{"item":track("playlist")}],"next":null}),
            ),
        ]);
        let tokens = Tokens {
            client_id: "a".repeat(32),
            access_token: Zeroizing::new("synthetic-access".into()),
            refresh_token: Zeroizing::new("synthetic-refresh".into()),
            expires_at: unix_time() + 3600,
        };
        let snapshot = api.snapshot(&tokens, &session()).unwrap();
        let requests = handle.join().unwrap();
        assert_eq!(snapshot.playlists.len(), 2);
        assert_eq!(
            snapshot.playlists[1].tracks[0].isrc.as_deref(),
            Some("TEST12345678")
        );
        assert!(requests.iter().all(|r| r
            .to_lowercase()
            .contains("authorization: bearer synthetic-access")));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let result = crate::db::spotify::persist(&path, snapshot).unwrap();
        assert_eq!(result.playlists, 2);
        assert_eq!(result.tracks, 2);
    }
    #[test]
    fn public_playlist_uses_authenticated_fixed_origin_pagination_and_preserves_isrc() {
        let (api, handle) = mock(vec![
            (
                "/v1/playlists/1234567890123456789012",
                200,
                json!({"name":"Public playlist"}),
            ),
            (
                "/v1/playlists/1234567890123456789012/items",
                200,
                json!({"items":[{"item":track("one")}],"next":"$ORIGINv1/playlists/1234567890123456789012/items?offset=1"}),
            ),
            (
                "offset=1",
                200,
                json!({"items":[{"track":track("two")}],"next":null}),
            ),
        ]);
        let tokens = Tokens {
            client_id: "a".repeat(32),
            access_token: Zeroizing::new("synthetic".into()),
            refresh_token: Zeroizing::new("synthetic-refresh".into()),
            expires_at: unix_time() + 3600,
        };
        let snapshot = api
            .playlist("1234567890123456789012", &tokens, &session())
            .unwrap();
        assert_eq!(snapshot.playlists[0].name, "Public playlist");
        assert_eq!(snapshot.playlists[0].tracks.len(), 2);
        assert!(!snapshot.playlists[0].saved);
        assert!(snapshot.playlists[0].tracks[0].isrc.is_some());
        assert_eq!(handle.join().unwrap().len(), 3);
    }

    #[test]
    fn pagination_rejects_cross_origin_and_cycles_before_sending_bearer() {
        let (api, handle) = mock(vec![(
            "/v1/me/tracks",
            200,
            json!({"items":[],"next":"https://evil.test/steal"}),
        )]);
        assert!(api
            .pages("me/tracks", "synthetic", &session())
            .unwrap_err()
            .contains("地址无效"));
        handle.join().unwrap();
        let (api, handle) = mock(vec![(
            "/v1/me/tracks",
            200,
            json!({"items":[],"next":"$ORIGINv1/me/tracks"}),
        )]);
        assert!(api
            .pages("me/tracks", "synthetic", &session())
            .unwrap_err()
            .contains("循环"));
        handle.join().unwrap();
        let (api, handle) = mock(vec![(
            "/v1/me/tracks",
            200,
            json!({"items":[],"next":null}),
        )]);
        assert!(api
            .pages("me/tracks", "synthetic", &session())
            .unwrap()
            .is_empty());
        handle.join().unwrap();
    }
}
