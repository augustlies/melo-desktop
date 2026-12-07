use super::{Raw, Remote, Track, MAX_BYTES};
use crate::{
    auth::vault::{SecretId, Vault},
    sources::matcher::{self, Identity},
};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{json, Value};
use std::{io::Read, time::Duration};
use zeroize::Zeroizing;

pub(super) struct Api<F> {
    client: Client,
    vault: Option<F>,
}
impl<F: FnOnce() -> Result<Vault, String>> Api<F> {
    pub fn new(vault: F) -> Result<Self, String> {
        let client = Client::builder()
            .timeout(Duration::from_secs(6))
            .connect_timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("MeloDesktop/0.1 (personal lyrics lookup)")
            .build()
            .map_err(|_| "Lyrics HTTP client unavailable")?;
        Ok(Self {
            client,
            vault: Some(vault),
        })
    }
    fn text(&self, request: RequestBuilder) -> Result<Option<String>, String> {
        let response = request
            .send()
            .map_err(|_| "Lyrics provider network request failed")?;
        if response.status() == 404 {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(format!(
                "Lyrics provider HTTP {}",
                response.status().as_u16()
            ));
        }
        let mut bytes = Vec::new();
        response
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| "Lyrics response read failed")?;
        if bytes.len() > MAX_BYTES {
            return Err("Lyrics provider response exceeds 1 MiB".into());
        }
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "Lyrics provider response is not UTF-8".into())
    }
    fn json(&self, request: RequestBuilder) -> Result<Option<Value>, String> {
        self.text(request)?
            .map(|s| serde_json::from_str(&s).map_err(|_| "Invalid lyrics provider JSON".into()))
            .transpose()
    }
    fn ytm_request(
        &self,
        method: &str,
        payload: Value,
        cookie: Option<&str>,
    ) -> Result<Option<Value>, String> {
        // These two literal paths are the only authenticated destinations; redirects are disabled.
        let endpoint = match method {
            "next" => "https://music.youtube.com/youtubei/v1/next",
            "browse" => "https://music.youtube.com/youtubei/v1/browse",
            _ => return Err("Invalid YTM lyrics operation".into()),
        };
        let mut body = payload;
        body["context"] = json!({"client":{"clientName":"WEB_REMIX","clientVersion":"1.20261201.01.00","hl":"en"}});
        let mut request = self
            .client
            .post(endpoint)
            .header("Origin", "https://music.youtube.com")
            .json(&body);
        if let Some(cookie) = cookie {
            request = request.header("Cookie", cookie);
        }
        self.json(request)
    }
}
fn matches(track: &Track, title: &str, artist: &str, duration: u64) -> bool {
    matcher::score(
        &Identity {
            title: &track.title,
            artist: &track.artist,
            duration_ms: track.duration,
            isrc: None,
        },
        &Identity {
            title,
            artist,
            duration_ms: duration,
            isrc: None,
        },
    )
    .is_some_and(|s| s >= 0.99)
}
fn lrclib_raw(value: &Value, track: &Track) -> Option<Raw> {
    if !matches(
        track,
        value["trackName"].as_str()?,
        value["artistName"].as_str()?,
        (value["duration"].as_f64()? * 1000.0) as u64,
    ) {
        return None;
    }
    if let Some(content) = value["syncedLyrics"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    {
        return Some(Raw {
            provider: "lrclib",
            format: "lrc",
            content: content.into(),
            translated: None,
        });
    }
    value["plainLyrics"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| Raw {
            provider: "lrclib",
            format: "plain",
            content: s.into(),
            translated: None,
        })
}
fn find<'a>(v: &'a Value, key: &str, depth: usize) -> Option<&'a Value> {
    if depth > 40 {
        return None;
    }
    match v {
        Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|v| find(v, key, depth + 1))),
        Value::Array(items) => items.iter().find_map(|v| find(v, key, depth + 1)),
        _ => None,
    }
}
/// Reconstruct a request header only for this exact HTTPS host/path. Stored jar scope is preserved.
fn cookie_header(jar: &str, now: u64) -> Zeroizing<String> {
    let mut pairs = Vec::new();
    for line in jar.lines() {
        let parts = line
            .strip_prefix("#HttpOnly_")
            .unwrap_or(line)
            .split('\t')
            .collect::<Vec<_>>();
        if parts.len() != 7 {
            continue;
        }
        let host = "music.youtube.com";
        let domain = parts[0].trim_start_matches('.');
        let scope = host == domain || (parts[1] == "TRUE" && host.ends_with(&format!(".{domain}")));
        let path = parts[2];
        let request_path = "/youtubei/v1/";
        let path_matches = request_path == path
            || (request_path.starts_with(path)
                && (path.ends_with('/') || request_path.as_bytes().get(path.len()) == Some(&b'/')));
        let expiry = parts[4].parse::<u64>().unwrap_or(1);
        if scope
            && crate::auth::ytm::youtube_domain(domain)
            && path_matches
            && (expiry == 0 || expiry > now)
            && !parts[5].contains(['\r', '\n', ';'])
            && !parts[6].contains(['\r', '\n', ';'])
        {
            pairs.push(format!("{}={}", parts[5], parts[6]));
        }
    }
    Zeroizing::new(pairs.join("; "))
}
impl<F: FnOnce() -> Result<Vault, String>> Remote for Api<F> {
    fn words(&mut self, track: &Track) -> Result<Vec<Raw>, String> {
        if track.duration == 0 {
            return Ok(vec![]);
        }
        // Search metadata first; neither search rank nor a partial title is an identity.
        let search = self.json(
            self.client
                .get("https://music.163.com/api/search/get")
                .query(&[
                    ("s", format!("{} {}", track.title, track.artist)),
                    ("type", "1".into()),
                    ("limit", "5".into()),
                ]),
        )?;
        let Some(search) = search else {
            return Ok(vec![]);
        };
        let songs = search
            .pointer("/result/songs")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut candidates = songs.iter().take(5).filter(|s| {
            let artist = s["artists"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v["name"].as_str())
                        .collect::<Vec<_>>()
                        .join(" / ")
                })
                .unwrap_or_default();
            matches(
                track,
                s["name"].as_str().unwrap_or(""),
                &artist,
                s["duration"].as_u64().unwrap_or(0),
            )
        });
        let Some(song) = candidates.next() else {
            return Ok(vec![]);
        };
        if candidates.next().is_some() {
            return Ok(vec![]);
        } // Ambiguous releases need manual identity, not a guess.
        let Some(id) = song["id"].as_u64() else {
            return Ok(vec![]);
        };
        // Open crowd-sourced TTML keyed by the conservatively verified Netease identity.
        let ttml = self.text(self.client.get(format!(
            "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main/ncm-lyrics/{id}.ttml"
        )));
        if let Ok(Some(content)) = ttml {
            let raw = Raw {
                provider: "ttml_word",
                format: "ttml",
                content,
                translated: None,
            };
            if raw.parsed().is_ok() {
                return Ok(vec![raw]);
            }
        }
        let value = self.json(
            self.client
                .get("https://music.163.com/api/song/lyric")
                .query(&[
                    ("id", id.to_string()),
                    ("yv", "-1".into()),
                    ("lv", "-1".into()),
                    ("tv", "-1".into()),
                ]),
        )?;
        Ok(value
            .and_then(|v| {
                v.pointer("/yrc/lyric")
                    .and_then(Value::as_str)
                    .map(|s| Raw {
                        provider: "yrc",
                        format: "yrc",
                        content: s.into(),
                        translated: v
                            .pointer("/tlyric/lyric")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                    })
            })
            .into_iter()
            .collect())
    }
    fn lrclib(&mut self, track: &Track) -> Result<Vec<Raw>, String> {
        if track.duration == 0 {
            return Ok(vec![]);
        }
        let exact = self.json(self.client.get("https://lrclib.net/api/get").query(&[
            ("track_name", track.title.clone()),
            ("artist_name", track.artist.clone()),
            ("album_name", track.album.clone()),
            ("duration", (track.duration as f64 / 1000.0).to_string()),
        ]));
        if let Ok(Some(v)) = &exact {
            if let Some(raw) = lrclib_raw(v, track) {
                return Ok(vec![raw]);
            }
        }
        // HTTP throttling/auth/network failures must not cause an immediate second request.
        if let Err(e) = exact {
            return Err(format!("LRCLIB: {e}"));
        }
        let search = self.json(
            self.client
                .get("https://lrclib.net/api/search")
                .query(&[("track_name", &track.title), ("artist_name", &track.artist)]),
        )?;
        let mut candidates = search
            .as_ref()
            .and_then(Value::as_array)
            .map(|items| items.iter().take(20).filter_map(|v| lrclib_raw(v, track)))
            .into_iter()
            .flatten();
        let first = candidates.next();
        if candidates.next().is_some() {
            return Ok(vec![]);
        }
        Ok(first.into_iter().collect())
    }
    fn ytm(&mut self, track: &Track) -> Result<Vec<Raw>, String> {
        let Some(id) = track
            .sources
            .iter()
            .filter(|(p, _)| p == "ytm")
            .find_map(|(_, s)| {
                url::Url::parse(s).ok().and_then(|u| {
                    if !matches!(
                        u.host_str(),
                        Some("music.youtube.com" | "www.youtube.com" | "youtube.com")
                    ) {
                        return None;
                    }
                    u.query_pairs()
                        .find(|(k, _)| k == "v")
                        .map(|(_, v)| v.into_owned())
                })
            })
        else {
            return Ok(vec![]);
        };
        if id.len() != 11
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Ok(vec![]);
        }
        let mut cookie = None;
        if let Some(factory) = self.vault.take() {
            let vault = factory()?;
            if vault
                .configured()
                .map_err(|_| "YTM lyrics vault unavailable")?
                .contains(&SecretId::YtmCookie)
            {
                if let Some(jar) = vault
                    .get(SecretId::YtmCookie)
                    .map_err(|_| "YTM lyrics vault unavailable")?
                {
                    cookie = Some(cookie_header(&jar, crate::auth::spotify::unix_time()));
                }
            }
        }
        let next = self.ytm_request(
            "next",
            json!({"videoId":id}),
            cookie.as_deref().map(String::as_str),
        )?;
        let Some(browse) = next.as_ref().and_then(|v| find_lyrics_browse(v, 0)) else {
            return Ok(vec![]);
        };
        let page = self.ytm_request(
            "browse",
            json!({"browseId":browse}),
            cookie.as_deref().map(String::as_str),
        )?;
        let text = page
            .as_ref()
            .and_then(|v| find(v, "musicDescriptionShelfRenderer", 0))
            .and_then(|s| s.pointer("/description/runs"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|r| r["text"].as_str())
                    .collect::<String>()
            });
        Ok(text
            .filter(|s| !s.trim().is_empty())
            .map(|content| Raw {
                provider: "ytm",
                format: "plain",
                content,
                translated: None,
            })
            .into_iter()
            .collect())
    }
}
fn find_lyrics_browse(v: &Value, depth: usize) -> Option<String> {
    if depth > 40 {
        return None;
    }
    if let Some(id) = v
        .get("browseId")
        .and_then(Value::as_str)
        .filter(|s| s.starts_with("MPLYt") && s.len() <= 512)
    {
        return Some(id.into());
    }
    match v {
        Value::Object(m) => m.values().find_map(|v| find_lyrics_browse(v, depth + 1)),
        Value::Array(a) => a.iter().find_map(|v| find_lyrics_browse(v, depth + 1)),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn track() -> Track {
        Track {
            id: "one".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            duration: 180000,
            sources: vec![],
        }
    }
    #[test]
    fn http_responses_are_bounded_and_redirects_never_receive_credentials() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        fn serve(status: &str, headers: &str, body: String) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let response = format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n{body}", body.len());
            std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(response.as_bytes());
            });
            format!("http://{address}/fixture")
        }
        let api = Api::new(|| panic!("HTTP fixtures do not read vault")).unwrap();
        let address = serve("200 OK", "", "Original fixture".into());
        assert_eq!(
            api.text(api.client.get(address)).unwrap().as_deref(),
            Some("Original fixture")
        );
        let address = serve("404 Not Found", "", "Missing".into());
        assert!(api.text(api.client.get(address)).unwrap().is_none());
        let address = serve(
            "429 Too Many Requests",
            "",
            "Sensitive body must not be echoed".into(),
        );
        assert_eq!(
            api.text(api.client.get(address)).unwrap_err(),
            "Lyrics provider HTTP 429"
        );
        let address = serve(
            "302 Found",
            "Location: http://127.0.0.1:1/credential-leak\r\n",
            "".into(),
        );
        assert_eq!(
            api.text(
                api.client
                    .get(address)
                    .header("Cookie", "synthetic=private")
            )
            .unwrap_err(),
            "Lyrics provider HTTP 302"
        );
        let address = serve("200 OK", "", "x".repeat(MAX_BYTES + 1));
        assert!(api
            .text(api.client.get(address))
            .unwrap_err()
            .contains("1 MiB"));
    }
    #[test]
    fn lrclib_rejects_wrong_versions_lengths_and_unknown_durations() {
        let mut v = json!({"trackName":"Song","artistName":"Artist","duration":180,"syncedLyrics":"[00:01]Hello"});
        assert!(lrclib_raw(&v, &track()).is_some());
        v["trackName"] = json!("Song (Live)");
        assert!(lrclib_raw(&v, &track()).is_none());
        v["trackName"] = json!("Song");
        v["duration"] = json!(190);
        assert!(lrclib_raw(&v, &track()).is_none());
        v["duration"] = json!(0);
        assert!(lrclib_raw(&v, &track()).is_none());
        v["duration"] = json!(180);
        v["artistName"] = json!("Other");
        assert!(lrclib_raw(&v, &track()).is_none());
    }
    #[test]
    fn ytm_scope_and_fixture_browse_do_not_leak_cookies() {
        let jar = ".youtube.com\tTRUE\t/\tTRUE\t0\tok\t1\nmusic.youtube.com\tFALSE\t/youtubei\tTRUE\t0\tpath\t2\nwww.youtube.com\tFALSE\t/\tTRUE\t0\twrong_host\t3\n.youtube.com\tTRUE\t/watch\tTRUE\t0\twrong_path\t4\n.youtube.com\tTRUE\t/\tTRUE\t1\texpired\t5";
        assert_eq!(&*cookie_header(jar, 100), "ok=1; path=2");
        let v = json!({"tabs":[{"browseId":"OTHER"},{"endpoint":{"browseId":"MPLYt-synthetic"}}]});
        assert_eq!(
            find_lyrics_browse(&v, 0).as_deref(),
            Some("MPLYt-synthetic")
        );
        let mut api = Api::new(|| panic!("Non-YTM lookup must never read vault")).unwrap();
        assert!(api.ytm(&track()).unwrap().is_empty());
        let mut unknown = track();
        unknown.duration = 0;
        assert!(api.words(&unknown).unwrap().is_empty());
        assert!(api.lrclib(&unknown).unwrap().is_empty());
    }
}
