//! Minimal JSON source contract. Authentication never leaves the configured origin.
use super::{
    import::{ImportTrack, Source},
    selfhost::{self, Config, LIMIT},
};
use reqwest::blocking::Client;
use serde::Deserialize;
use url::Url;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    id: String,
    title: String,
    artist: String,
    album: Option<String>,
    #[serde(default)]
    duration_ms: u64,
    isrc: Option<String>,
}
#[derive(Deserialize)]
struct Search {
    tracks: Vec<Track>,
}
#[derive(Deserialize)]
struct Media {
    id: String,
    url: String,
}
pub fn search(client: &Client, config: &Config, query: &str) -> Result<Vec<ImportTrack>, String> {
    let response = client
        .get(config.endpoint("search"))
        .headers(config.headers()?)
        .query(&[
            ("q", query),
            (
                "isrc",
                if query.len() == 12 && query.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    query
                } else {
                    ""
                },
            ),
            ("limit", "50"),
        ])
        .send()
        .map_err(|_| "HTTP source search failed")?;
    let data: Search = serde_json::from_value(selfhost::json(response)?)
        .map_err(|_| "Invalid HTTP source search response")?;
    if data.tracks.len() > LIMIT {
        return Err("HTTP source search exceeded result limit".into());
    }
    data.tracks
        .into_iter()
        .map(|t| {
            Ok(ImportTrack {
                loved: false,
                title: t.title,
                artist: t.artist,
                album: t.album,
                duration_ms: t.duration_ms,
                isrc: t.isrc,
                source: Some(Source {
                    provider: config.kind.id().into(),
                    source_id: config.identity(&t.id)?,
                }),
            })
        })
        .collect()
}
pub fn resolve(client: &Client, config: &Config, id: &str) -> Result<Url, String> {
    let response = client
        .get(config.endpoint("resolve"))
        .headers(config.headers()?)
        .query(&[("id", id), ("quality", "lossless")])
        .send()
        .map_err(|_| "HTTP source resolve failed")?;
    let data: Media = serde_json::from_value(selfhost::json(response)?)
        .map_err(|_| "Invalid HTTP source resolve response")?;
    if data.id != id {
        return Err("HTTP source track identity mismatch".into());
    }
    config.check_media_url(&data.url)
}
