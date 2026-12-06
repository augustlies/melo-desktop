use super::{
    lastfm,
    listenbrainz::{ListenBrainz, Mode},
    llm_dj, Bucket, Candidate,
};
use crate::{
    auth::{
        session::Session,
        vault::{SecretId, Vault},
    },
    db::{library, recs},
};
use std::{collections::HashSet, path::Path};
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct QueueItem {
    track: library::Track,
    bucket: Bucket,
    reason: String,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    items: Vec<QueueItem>,
    notice: String,
}
fn queue(
    path: &std::path::Path,
    candidates: Vec<Candidate>,
    prefix: &str,
) -> Result<Queue, String> {
    let count = candidates.len();
    let mut items = Vec::new();
    for c in candidates {
        items.push(QueueItem {
            track: library::get(path, &c.id)?,
            bucket: c.bucket,
            reason: if c.bucket == Bucket::Safe {
                "从你喜欢的音乐出发"
            } else {
                "给耳朵一点新鲜感"
            }
            .into(),
        });
    }
    Ok(Queue {
        items,
        notice: if count == 0 {
            format!("{prefix}候选不足，暂时无法满足 70/30 和艺人间距。多收藏一些艺人的音乐，或连接 ListenBrainz 后再试。冷却与屏蔽会继续生效。")
        } else {
            format!("{prefix}已准备 {count} 首 · 70% 稳妥 / 30% 探索；这些旋律会休息 7 天，不会重复推荐。")
        },
    })
}
pub fn generate(
    path: &Path,
    vault: Option<&Vault>,
    session: &Session,
    online: bool,
    use_lastfm: bool,
) -> Result<Queue, String> {
    let now = crate::auth::spotify::unix_time() as i64;
    let state = recs::snapshot(path, now)?;
    let mut seeds: Vec<_> = state
        .candidates
        .iter()
        .filter(|c| !c.disliked && (c.loved || c.completed > 0))
        .cloned()
        .collect();
    seeds.sort_by(|a, b| b.score().total_cmp(&a.score()).then(a.id.cmp(&b.id)));
    seeds.truncate(15);
    let mut overrides = Vec::new();
    if online {
        if seeds.is_empty() {
            return Err("先在曲库收藏几首喜欢的音乐，作为推荐种子".into());
        }
        let token = vault
            .as_ref()
            .unwrap()
            .get(SecretId::ListenbrainzToken)
            .map_err(|e| e.to_string())?
            .ok_or("请先在账号页保存免费的 ListenBrainz User Token")?;
        let mut provider = ListenBrainz::new(token)?;
        let missing: Vec<_> = seeds
            .iter()
            .filter(|c| c.artist_mbid.is_none())
            .cloned()
            .collect();
        if !missing.is_empty() {
            let mappings = provider.lookup(&missing)?;
            session.check()?;
            for (seed, mapping) in missing.iter().zip(mappings) {
                if let Some((recording, artist)) = mapping {
                    recs::set_mapping(path, &seed.id, &recording, &artist)?;
                    if let Some(c) = seeds.iter_mut().find(|c| c.id == seed.id) {
                        c.recording_mbid = Some(recording);
                        c.artist_mbid = Some(artist);
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        let artists: Vec<_> = seeds
            .iter()
            .filter_map(|c| c.artist_mbid.clone())
            .filter(|id| seen.insert(id.clone()))
            .take(5)
            .collect();
        let mut recalled = Vec::new();
        for mode in [Mode::Easy, Mode::Medium, Mode::Hard] {
            session.check()?;
            recalled.extend(provider.radio(&artists, mode)?);
        }
        session.check()?;
        overrides = recs::cache_candidates(path, &recalled, now)?;
    }
    let mut prefix = String::new();
    if use_lastfm {
        let seed = seeds.first().ok_or("先收藏音乐，再使用 Last.fm 增强")?;
        let key = vault
            .as_ref()
            .unwrap()
            .get(SecretId::LastfmKey)
            .map_err(|e| e.to_string())?
            .ok_or("请先保存自己的 Last.fm Pro API Key")?;
        let mut pool = recs::snapshot(path, now)?.candidates;
        match lastfm::enhance(&mut pool, seed, key) {
            Ok(()) => {
                for c in pool {
                    let bucket = overrides
                        .iter()
                        .find(|(id, _, _)| id == &c.id)
                        .map(|(_, b, _)| *b)
                        .unwrap_or(c.bucket);
                    overrides.push((c.id, bucket, c.relevance));
                }
            }
            Err(error) => prefix = format!("{error}；本次使用其他候选。"),
        }
    }
    let out = recs::finalize(path, &overrides, None, now, || session.check())?;
    queue(path, out, &prefix)
}
pub fn dj(path: &Path, session: &Session, json: &str) -> Result<Queue, String> {
    let suggestions = llm_dj::parse(json)?;
    let now = crate::auth::spotify::unix_time() as i64;
    let state = recs::snapshot(path, now)?;
    let selected = llm_dj::select(&suggestions, &state.candidates);
    let mut playable = HashSet::new();
    let mut overrides = Vec::new();
    for c in selected {
        if !library::sources(path, &c.id)?.is_empty() {
            playable.insert(c.id.clone());
            overrides.push((c.id.clone(), c.bucket, 1.0));
        }
    }
    if playable.is_empty() {
        return Err("DJ 候选没有命中已有可播放曲目。未匹配或编造的歌曲不会加入队列".into());
    }
    let out = recs::finalize(path, &overrides, Some(&playable), now, || session.check())?;
    queue(path, out, "DJ JSON 已经曲库、音源与冷却筛选。")
}
pub fn context(path: &Path) -> Result<serde_json::Value, String> {
    let state = recs::snapshot(path, crate::auth::spotify::unix_time() as i64)?;
    let favorites: Vec<_> = state
        .candidates
        .iter()
        .filter(|c| c.loved && !c.disliked)
        .take(15)
        .map(|c| serde_json::json!({"title":c.title,"artist":c.artist}))
        .collect();
    let cooldown: Vec<_> = state
        .candidates
        .iter()
        .filter(|c| c.keys().iter().any(|k| state.blocked.contains(k)))
        .map(|c| c.artist.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .take(30)
        .collect();
    let avoid: Vec<_> = state
        .candidates
        .iter()
        .filter(|c| c.skips > 0 || c.disliked)
        .take(30)
        .map(|c| serde_json::json!({"artist":c.artist,"tags":c.tags}))
        .collect();
    Ok::<_, String>(
        serde_json::json!({"response_format":{"type":"json_schema","json_schema":{"name":"melo_dj","strict":true,"schema":llm_dj::schema()}},"taste":{"favorites":favorites,"cooldown_artists":cooldown,"avoid":avoid},"instruction":"Suggest up to 20 tracks for the user's mood. Return only the JSON object. Suggestions will be checked against the local library and cooldowns."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::session::Slot;
    use std::sync::Arc;
    #[test]
    fn offline_service_produces_two_disjoint_30_track_queues_without_a_vault() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let db = crate::db::open(&path).unwrap();
        for i in 0..60 {
            db.execute("INSERT INTO tracks(id,title,artist,norm_key,loved,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,0,0)",rusqlite::params![format!("id-{i:02}"),format!("Song {i}"),format!("Artist {i}"),format!("artist {i}::song {i}"),i<42]).unwrap();
        }
        let slot = Arc::new(Slot::default());
        let session = slot.begin().unwrap();
        let first = generate(&path, None, &session, false, false).unwrap();
        assert_eq!(first.items.len(), 30);
        assert_eq!(
            first
                .items
                .iter()
                .filter(|i| i.bucket == Bucket::Safe)
                .count(),
            21
        );
        let second = generate(&path, None, &session, false, false).unwrap();
        assert_eq!(second.items.len(), 30);
        assert!(second
            .items
            .iter()
            .all(|c| !first.items.iter().any(|a| a.track.id == c.track.id)));
        let third = generate(&path, None, &session, false, false).unwrap();
        assert!(third.items.is_empty());
        assert!(third.notice.contains("候选不足"));
    }
    #[test]
    fn dj_handoff_rejects_invented_tracks_and_exports_only_selected_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let db = crate::db::open(&path).unwrap();
        db.execute("INSERT INTO tracks(id,title,artist,norm_key,loved,created_at,updated_at) VALUES ('one','Favorite','Artist','artist::favorite',1,0,0)",[]).unwrap();
        let slot = Arc::new(Slot::default());
        let session = slot.begin().unwrap();
        let output = r#"{"tracks":[{"title":"Invented","artist":"Artist","album":null,"reason":"mood","vibe_tags":[]}]}"#;
        assert!(dj(&path, &session, output)
            .err()
            .unwrap()
            .contains("没有命中"));
        let profile = context(&path).unwrap();
        assert_eq!(profile["taste"]["favorites"][0]["title"], "Favorite");
        let text = profile.to_string();
        assert!(!text.contains("source_id"));
        assert!(!text.contains("token"));
        assert!(profile["response_format"]["json_schema"]["strict"]
            .as_bool()
            .unwrap());
    }
}
