//! Deterministic conservative cross-provider matching; never take search rank as identity.
use std::{collections::BTreeSet, sync::OnceLock};
use unicode_normalization::UnicodeNormalization;

pub fn normalize(value: &str) -> String {
    static CONVERTER: OnceLock<ferrous_opencc::OpenCC> = OnceLock::new();
    let converter = CONVERTER.get_or_init(|| {
        ferrous_opencc::OpenCC::from_config(ferrous_opencc::config::BuiltinConfig::T2s)
            .expect("bundled Apache-2.0 OpenCC dictionary")
    });
    converter
        .convert(&value.nfkc().collect::<String>())
        .to_lowercase()
}
fn compact(value: &str) -> String {
    normalize(value)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn versions(value: &str) -> BTreeSet<&'static str> {
    let text = normalize(value);
    let tokens: BTreeSet<_> = text.split(|c: char| !c.is_alphanumeric()).collect();
    [
        ("live", &["live", "现场"][..]),
        ("cover", &["cover", "翻唱"]),
        ("instrumental", &["instrumental", "karaoke", "伴奏", "消音"]),
        ("remix", &["remix", "混音"]),
        ("nightcore", &["nightcore"]),
        ("slowed", &["slowed", "慢速"]),
        ("sped", &["sped up", "加速"]),
        ("8d", &["8d"]),
        ("mv", &["mv", "official video", "music video"]),
        ("reaction", &["reaction"]),
        ("piano", &["piano", "钢琴版"]),
    ]
    .into_iter()
    .filter_map(|(version, words)| {
        words
            .iter()
            .any(|word| {
                if word.chars().all(|c| c.is_ascii_alphanumeric()) {
                    tokens.contains(word)
                } else {
                    text.contains(word)
                }
            })
            .then_some(version)
    })
    .collect()
}
fn artists(value: &str) -> BTreeSet<String> {
    normalize(value)
        .replace(" - topic", "")
        .replace("official", "")
        .replace([',', '，', '、', '/', '&', ';', '；'], "|")
        .replace("feat.", "|")
        .replace("feat ", "|")
        .replace("ft.", "|")
        .split('|')
        .map(compact)
        .filter(|s| !s.is_empty())
        .collect()
}
fn title(value: &str) -> String {
    let value = normalize(value);
    let mut result = value;
    for word in [
        "official audio",
        "official lyric video",
        "lyric video",
        "lyrics",
        "audio",
        "official",
    ] {
        result = result.replace(word, "");
    }
    compact(&result)
}
#[derive(Debug)]
pub struct Identity<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub duration_ms: u64,
    pub isrc: Option<&'a str>,
}
pub fn score(target: &Identity<'_>, candidate: &Identity<'_>) -> Option<f64> {
    if versions(target.title) != versions(candidate.title) {
        return None;
    }
    // Unknown lengths are not safe enough for an automatic cross-source bind.
    if target.duration_ms == 0 || candidate.duration_ms == 0 {
        return None;
    }
    let delta = target.duration_ms.abs_diff(candidate.duration_ms);
    if delta > 15_000 {
        return None;
    }
    if delta <= 3_000 && target.isrc.is_some() && target.isrc == candidate.isrc {
        return Some(1.0);
    }
    let target_title = title(target.title);
    let candidate_title = title(candidate.title);
    if target_title.is_empty() || target_title != candidate_title {
        return None;
    }
    let a = artists(target.artist);
    let b = artists(candidate.artist);
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let overlap = a.intersection(&b).count() as f64 / a.union(&b).count() as f64;
    let duration = if delta <= 3_000 {
        1.0
    } else {
        if delta <= 8_000 {
            1.0 - 0.5 * (delta - 3_000) as f64 / 5_000.0
        } else {
            0.5 * (15_000 - delta) as f64 / 7_000.0
        }
    };
    let score = 0.4 + 0.3 * overlap + 0.3 * duration;
    (score >= 0.72 && overlap >= 0.5).then_some(score)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_wrong_versions_symmetrically_and_honors_duration() {
        let target = Identity {
            title: "Song",
            artist: "Artist",
            duration_ms: 180_000,
            isrc: None,
        };
        for version in [
            "MV",
            "Official Video",
            "cover",
            "翻唱",
            "Live",
            "伴奏",
            "instrumental",
            "remix",
            "nightcore",
            "slowed",
            "sped up",
            "8D",
            "reaction",
            "钢琴版",
        ] {
            let name = format!("Song ({version})");
            let candidate = Identity {
                title: &name,
                ..target
            };
            assert_eq!(score(&target, &candidate), None, "{version}");
            assert_eq!(score(&candidate, &target), None, "reverse {version}");
        }
        assert!(score(
            &target,
            &Identity {
                title: "Song (Official Audio)",
                artist: "Artist - Topic",
                duration_ms: 183_000,
                isrc: None
            }
        )
        .is_some());
        assert!(score(
            &target,
            &Identity {
                duration_ms: 188_000,
                ..target
            }
        )
        .is_some());
        assert_eq!(
            score(
                &target,
                &Identity {
                    duration_ms: 195_001,
                    ..target
                }
            ),
            None
        );
        assert_eq!(
            score(
                &target,
                &Identity {
                    duration_ms: 0,
                    ..target
                }
            ),
            None
        );
        assert_eq!(
            score(
                &target,
                &Identity {
                    title: "Song (Part Two)",
                    ..target
                }
            ),
            None
        );
        assert_eq!(
            score(
                &target,
                &Identity {
                    artist: "Wrong artist",
                    ..target
                }
            ),
            None
        );
    }
    #[test]
    fn nfkc_traditional_and_artist_sets_match_and_isrc_is_not_a_version_bypass() {
        let target = Identity {
            title: "愛的ＳＯＮＧ",
            artist: "藝人 feat. Guest",
            duration_ms: 200_000,
            isrc: Some("TEST12345678"),
        };
        let candidate = Identity {
            title: "爱的song (Official Audio)",
            artist: "Guest & 艺人",
            ..target
        };
        assert_eq!(score(&target, &candidate), Some(1.0));
        assert_eq!(
            score(
                &target,
                &Identity {
                    title: "愛的ＳＯＮＧ (Live)",
                    ..candidate
                }
            ),
            None
        );
        assert_eq!(
            score(
                &target,
                &Identity {
                    duration_ms: 216_000,
                    ..candidate
                }
            ),
            None
        );
    }
}
