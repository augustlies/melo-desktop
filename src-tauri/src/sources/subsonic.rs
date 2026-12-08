//! Subsonic 1.16.1 token authentication; OpenSubsonic optional fields are optional.
use super::{
    import::{ImportTrack, Source},
    selfhost::{self, Config, LIMIT},
};
use aes_gcm::aead::{rand_core::RngCore, OsRng};
use md5::{Digest, Md5};
use reqwest::blocking::Client;
use serde_json::Value;
use url::Url;
use zeroize::Zeroizing;
fn endpoint(config: &Config, method: &str, params: &[(&str, &str)]) -> Result<Url, String> {
    let mut random = [0; 16];
    OsRng
        .try_fill_bytes(&mut random)
        .map_err(|_| "Unable to create Subsonic salt")?;
    let salt: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let mut hash = Md5::new();
    hash.update(config.password.as_bytes());
    hash.update(salt.as_bytes());
    let token = Zeroizing::new(format!("{:x}", hash.finalize()));
    let mut url = config.endpoint(&format!("rest/{method}"));
    url.query_pairs_mut()
        .extend_pairs([
            ("u", config.username.as_str()),
            ("t", token.as_str()),
            ("s", salt.as_str()),
            ("v", "1.16.1"),
            ("c", "Melo"),
            ("f", "json"),
        ])
        .extend_pairs(params.iter().copied());
    Ok(url)
}
pub fn request(
    client: &Client,
    config: &Config,
    method: &str,
    params: &[(&str, &str)],
) -> Result<Value, String> {
    let response = client
        .get(endpoint(config, method, params)?)
        .send()
        .map_err(|_| "Subsonic request failed")?;
    response_data(selfhost::json(response)?)
}
fn response_data(json: Value) -> Result<Value, String> {
    let data = json
        .get("subsonic-response")
        .ok_or("Missing Subsonic response envelope")?;
    if data.get("status").and_then(Value::as_str) != Some("ok") {
        // Never echo the server's free-form message (may contain request credentials).
        let code = data
            .pointer("/error/code")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        return Err(format!("Subsonic API error {code}"));
    }
    Ok(data.clone())
}
pub fn search(client: &Client, config: &Config, query: &str) -> Result<Vec<ImportTrack>, String> {
    let data = request(
        client,
        config,
        "search3.view",
        &[
            ("query", query),
            ("songCount", "50"),
            ("songOffset", "0"),
            ("artistCount", "0"),
            ("albumCount", "0"),
        ],
    )?;
    let empty = Vec::new();
    let result = data
        .get("searchResult3")
        .ok_or("Missing Subsonic search result")?;
    let rows = match result.get("song") {
        Some(rows) => rows.as_array().ok_or("Invalid Subsonic song list")?,
        None => &empty,
    };
    if rows.len() > LIMIT {
        return Err("Subsonic search exceeded result limit".into());
    }
    rows.iter().map(|row| track(config, row)).collect()
}
fn track(config: &Config, row: &Value) -> Result<ImportTrack, String> {
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .ok_or("Subsonic song has no ID")?;
    if row.get("isDir").and_then(Value::as_bool) == Some(true)
        || row
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|s| s != "music")
    {
        return Err("Subsonic search returned a non-music item".into());
    }
    Ok(ImportTrack {
        loved: false,
        title: row
            .get("title")
            .and_then(Value::as_str)
            .ok_or("Subsonic song has no title")?
            .into(),
        artist: row
            .get("artist")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        album: row.get("album").and_then(Value::as_str).map(str::to_string),
        duration_ms: row
            .get("duration")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .checked_mul(1000)
            .ok_or("Invalid Subsonic duration")?,
        isrc: row.get("isrc").and_then(Value::as_str).map(str::to_string),
        source: Some(Source {
            provider: config.kind.id().into(),
            source_id: config.identity(id)?,
        }),
    })
}
pub(crate) fn stream(
    load: &crate::audio::stream::PrivateLoad,
    config: &Config,
    id: &str,
) -> Result<Url, String> {
    let data = response_data(load.json(
        endpoint(config, "getSong.view", &[("id", id)])?,
        selfhost::MAX_JSON,
    )?)?;
    let song = data.get("song").ok_or("Missing Subsonic song")?;
    if song.get("id").and_then(Value::as_str) != Some(id) {
        return Err("Subsonic song identity mismatch".into());
    }
    track(config, song)?;
    // Explicit raw mode: preserve server-side FLAC/Opus and avoid lossy transcoding.
    endpoint(config, "stream.view", &[("id", id), ("format", "raw")])
}
