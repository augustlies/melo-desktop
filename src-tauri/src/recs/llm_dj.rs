//! Local JSON handoff for an optional Chat Completions/Ollama DJ. No cloud call
//! or paid default. Suggestions must resolve to a known, playable library item.
use super::Candidate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    title: String,
    artist: String,
    album: Option<String>,
    reason: String,
    vibe_tags: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    tracks: Vec<Suggestion>,
}
pub fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"properties":{"tracks":{"type":"array","minItems":1,"maxItems":20,"items":{"type":"object","additionalProperties":false,"properties":{"title":{"type":"string"},"artist":{"type":"string"},"album":{"type":["string","null"]},"reason":{"type":"string"},"vibe_tags":{"type":"array","items":{"type":"string"}}},"required":["title","artist","album","reason","vibe_tags"]}}},"required":["tracks"]})
}
pub fn parse(text: &str) -> Result<Vec<Suggestion>, String> {
    if text.len() > 65536 {
        return Err("DJ JSON 超过 64 KiB".into());
    }
    let output: Output =
        serde_json::from_str(text).map_err(|_| "DJ JSON 格式无效，请按接口模板输出")?;
    if output.tracks.is_empty()
        || output.tracks.len() > 20
        || output.tracks.iter().any(|s| {
            s.title.trim().is_empty()
                || s.artist.trim().is_empty()
                || s.title.len() > 2048
                || s.artist.len() > 2048
                || s.reason.len() > 2048
                || s.album.as_ref().is_some_and(|a| a.len() > 2048)
                || s.vibe_tags.len() > 10
                || s.vibe_tags.iter().any(|t| t.len() > 128)
        })
    {
        return Err("DJ JSON 曲目数量或字段长度无效".into());
    }
    Ok(output.tracks)
}
pub fn select<'a>(suggestions: &[Suggestion], pool: &'a [Candidate]) -> Vec<&'a Candidate> {
    let norm = crate::sources::matcher::normalize;
    let mut seen = HashSet::new();
    suggestions
        .iter()
        .filter_map(|s| {
            pool.iter()
                .find(|c| norm(&c.title) == norm(&s.title) && norm(&c.artist) == norm(&s.artist))
        })
        .filter(|c| seen.insert(c.id.clone()))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unknown_fields_and_unstructured_output() {
        assert!(parse("here are some songs").is_err());
        assert!(parse(r#"{"tracks":[],"token":"no"}"#).is_err());
        assert!(schema()["additionalProperties"] == false);
    }
}
