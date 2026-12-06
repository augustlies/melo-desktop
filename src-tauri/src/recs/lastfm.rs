//! Optional BYOK enhancement. Similarity results stay in memory and only boost
//! existing library candidates; there is no static Last.fm response archive.
use super::{listenbrainz::Http, Candidate};
use serde_json::Value;
use std::collections::HashMap;
use zeroize::Zeroizing;

pub fn validate_key(key: &str) -> Result<(), String> {
    if key.len() != 32 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Last.fm API Key 应为 32 位十六进制字符".into());
    }
    Ok(())
}
pub fn enhance(
    pool: &mut [Candidate],
    seed: &Candidate,
    key: Zeroizing<String>,
) -> Result<(), String> {
    validate_key(&key)?;
    let mut http = Http::new()?;
    let request = http.get("https://ws.audioscrobbler.com/2.0/").query(&[
        ("method", "track.getSimilar"),
        ("api_key", key.as_str()),
        ("artist", seed.artist.as_str()),
        ("track", seed.title.as_str()),
        ("format", "json"),
        ("limit", "100"),
        ("autocorrect", "0"),
    ]);
    let value = http.json(request)?;
    let scores = parse(&value)?;
    for c in pool {
        if let Some(score) = scores.get(&c.norm()) {
            c.relevance = c.relevance.max(*score);
        }
    }
    Ok(())
}
fn parse(value: &Value) -> Result<HashMap<String, f64>, String> {
    if value.get("error").is_some() {
        return Err("Last.fm 增强不可用，请检查自己的 Pro / API Key".into());
    }
    let rows = value
        .pointer("/similartracks/track")
        .and_then(Value::as_array)
        .ok_or("Last.fm 响应结构无效")?;
    if rows.len() > 100 {
        return Err("Last.fm 候选过多".into());
    }
    let norm = crate::sources::matcher::normalize;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let title = row.get("name")?.as_str()?;
            let artist = row.pointer("/artist/name")?.as_str()?;
            let score = row
                .get("match")?
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| row.get("match")?.as_f64())?;
            score.is_finite().then(|| {
                (
                    format!("{}::{}", norm(artist), norm(title)),
                    score.clamp(0.0, 1.0),
                )
            })
        })
        .collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_bounded_similarity_and_sanitizes_api_errors() {
        let scores=parse(&serde_json::json!({"similartracks":{"track":[{"name":"Song","artist":{"name":"Artist"},"match":"0.8"}]}})).unwrap();
        assert_eq!(scores["artist::song"], 0.8);
        let error = parse(&serde_json::json!({"error":6,"message":"synthetic-key-must-not-leak"}))
            .unwrap_err();
        assert!(!error.contains("synthetic-key"));
        assert!(validate_key("bad").is_err());
    }
}
