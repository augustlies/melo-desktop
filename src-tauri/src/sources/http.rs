//! Minimal JSON source contract. Authentication never leaves the configured origin.
use super::{
    import::{ImportTrack, Source},
    selfhost::{self, Config, LIMIT},
};
use crate::audio::stream::PrivateLoad;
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
pub(crate) fn search(
    load: &PrivateLoad,
    config: &Config,
    query: &str,
) -> Result<Vec<ImportTrack>, String> {
    let mut url = config.endpoint("search");
    url.query_pairs_mut().extend_pairs([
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
    ]);
    let data: Search = serde_json::from_value(load.json(url, selfhost::MAX_JSON)?)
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
pub(crate) fn resolve(
    load: &crate::audio::stream::PrivateLoad,
    config: &Config,
    id: &str,
) -> Result<Url, String> {
    let mut url = config.endpoint("resolve");
    url.query_pairs_mut()
        .extend_pairs([("id", id), ("quality", "lossless")]);
    let response = load.json(url, selfhost::MAX_JSON)?;
    let data: Media =
        serde_json::from_value(response).map_err(|_| "Invalid HTTP source resolve response")?;
    if data.id != id {
        return Err("HTTP source track identity mismatch".into());
    }
    config.check_media_url(&data.url)
}
