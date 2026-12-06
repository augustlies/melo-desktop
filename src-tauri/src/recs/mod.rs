pub mod history;
pub mod lastfm;
pub mod listenbrainz;
pub mod llm_dj;
pub mod reranker;
pub mod service;

use crate::sources::matcher::normalize;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Safe,
    Explore,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub isrc: Option<String>,
    pub recording_mbid: Option<String>,
    pub artist_mbid: Option<String>,
    pub tags: Vec<String>,
    pub bucket: Bucket,
    pub relevance: f64,
    pub loved: bool,
    pub completed: u32,
    pub loops: u32,
    pub skips: u32,
    pub affinity: f64,
    pub disliked: bool,
}
impl Candidate {
    pub fn norm(&self) -> String {
        format!(
            "{}::{}",
            normalize(self.artist.trim()),
            normalize(self.title.trim())
        )
    }
    pub fn artist_key(&self) -> String {
        primary_artist(&self.artist)
    }
    pub fn keys(&self) -> Vec<(String, String)> {
        let mut keys = vec![
            ("track".into(), self.id.clone()),
            ("norm_key".into(), self.norm()),
            (
                "fingerprint".into(),
                cooling_fingerprint(&self.artist, &self.title),
            ),
        ];
        if let Some(isrc) = &self.isrc {
            keys.push(("isrc".into(), isrc.to_uppercase()));
        }
        if let Some(mbid) = &self.recording_mbid {
            keys.push(("recording_mbid".into(), mbid.to_lowercase()));
        }
        keys
    }
    pub fn score(&self) -> f64 {
        self.relevance.clamp(0.0, 1.0)
            + 2.0 * u8::from(self.loved) as f64
            + 0.25 * self.completed.min(20) as f64
            + 0.15 * self.loops.min(20) as f64
            + self.affinity.clamp(-5.0, 5.0)
            - 3.0 * self.skips as f64
    }
}
pub fn valid_mbid(s: &str) -> bool {
    uuid::Uuid::parse_str(s).is_ok_and(|id| !id.is_nil())
}

/// Fingerprints are only for cooldown/deduplication, never for binding an audio source.
pub fn cooling_fingerprint(artist: &str, title: &str) -> String {
    let mut title = normalize(title);
    if let Some(i) = title.find("remaster") {
        if let Some(start) = title[..i].rfind(['(', '[', '-']) {
            title.truncate(start);
        }
    }
    let compact = |s: &str| {
        normalize(s)
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    format!("{}::{}", compact(artist), compact(&title))
}

pub fn primary_artist(artist: &str) -> String {
    let name = artist.split([',', '&', ';', '、']).next().unwrap_or(artist);
    let name = normalize(name);
    name.split(" feat.")
        .next()
        .unwrap_or(&name)
        .trim()
        .to_string()
}

#[cfg(test)]
mod fingerprint_tests {
    use super::*;
    #[test]
    fn remaster_and_punctuation_aliases_share_cooldown_without_merging_live_or_remix() {
        assert_eq!(
            cooling_fingerprint(" 藝人 ", "Song (2011 Remastered)"),
            cooling_fingerprint("艺人", "song")
        );
        assert_ne!(
            cooling_fingerprint("Artist", "Song (Live)"),
            cooling_fingerprint("Artist", "Song")
        );
        assert_ne!(
            cooling_fingerprint("Artist", "Song (Remix)"),
            cooling_fingerprint("Artist", "Song")
        );
    }
}
