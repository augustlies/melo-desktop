use super::{Bucket, Candidate};
use std::collections::{HashMap, HashSet};

pub type Identity = (String, String);
pub fn eligible(c: &Candidate, blocked: &HashSet<Identity>) -> bool {
    !c.disliked && !c.artist_key().is_empty() && !c.keys().iter().any(|key| blocked.contains(key))
}

/// No weakening of cooldown, identity uniqueness, bucket ratio, or artist spacing.
/// Return only whole 10-track groups; a shortage is visible to the caller.
pub fn weave(mut candidates: Vec<Candidate>, blocked: &HashSet<Identity>) -> Vec<Candidate> {
    candidates.retain(|c| eligible(c, blocked));
    candidates.sort_by(|a, b| {
        a.bucket_order()
            .cmp(&b.bucket_order())
            .then_with(|| b.score().total_cmp(&a.score()))
            .then(a.id.cmp(&b.id))
    });
    let mut identities = HashSet::new();
    candidates.retain(|c| {
        let keys = c.keys();
        if keys.iter().any(|k| identities.contains(k)) {
            false
        } else {
            identities.extend(keys);
            true
        }
    });
    let known_artists: HashMap<_, _> = candidates
        .iter()
        .filter_map(|c| {
            c.artist_mbid
                .as_ref()
                .filter(|id| super::valid_mbid(id))
                .map(|id| (c.artist_key(), id.to_lowercase()))
        })
        .collect();
    let artist_keys: Vec<_> = candidates
        .iter()
        .map(|c| {
            c.artist_mbid
                .as_ref()
                .filter(|id| super::valid_mbid(id))
                .map(|id| id.to_lowercase())
                .or_else(|| known_artists.get(&c.artist_key()).cloned())
                .unwrap_or_else(|| c.artist_key())
        })
        .collect();
    for count in [30, 20, 10] {
        if candidates
            .iter()
            .filter(|c| c.bucket == Bucket::Safe)
            .count()
            < count * 7 / 10
            || candidates
                .iter()
                .filter(|c| c.bucket == Bucket::Explore)
                .count()
                < count * 3 / 10
            || artist_keys.iter().collect::<HashSet<_>>().len() * 2 < count
        {
            continue;
        }
        let mut out = Vec::new();
        let mut used = HashSet::new();
        let mut artists = HashMap::new();
        let mut budget = 100_000;
        if search(
            &candidates,
            &artist_keys,
            count,
            &mut out,
            &mut used,
            &mut artists,
            &mut budget,
        ) {
            return out.into_iter().map(|i| candidates[i].clone()).collect();
        }
    }
    Vec::new()
}
impl Candidate {
    fn bucket_order(&self) -> u8 {
        if self.bucket == Bucket::Safe {
            0
        } else {
            1
        }
    }
}
fn bucket_at(index: usize) -> Bucket {
    if [2, 5, 8].contains(&(index % 10)) {
        Bucket::Explore
    } else {
        Bucket::Safe
    }
}
fn search(
    c: &[Candidate],
    artist_keys: &[String],
    count: usize,
    out: &mut Vec<usize>,
    used: &mut HashSet<usize>,
    artists: &mut HashMap<String, usize>,
    budget: &mut usize,
) -> bool {
    if out.len() == count {
        return true;
    }
    if *budget == 0 {
        return false;
    }
    let bucket = bucket_at(out.len());
    let mut tried_artists = HashSet::new();
    for (index, candidate) in c.iter().enumerate() {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        if candidate.bucket != bucket || used.contains(&index) {
            continue;
        }
        let artist = artist_keys[index].clone();
        if artists.get(&artist).copied().unwrap_or(0) >= 2
            || out.iter().rev().take(4).any(|i| artist_keys[*i] == artist)
            || !tried_artists.insert(artist.clone())
        {
            continue;
        }
        out.push(index);
        used.insert(index);
        *artists.entry(artist.clone()).or_default() += 1;
        if search(c, artist_keys, count, out, used, artists, budget) {
            return true;
        }
        out.pop();
        used.remove(&index);
        *artists.get_mut(&artist).unwrap() -= 1;
        if *budget == 0 {
            break;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    pub fn candidate(i: usize, bucket: Bucket) -> Candidate {
        Candidate {
            id: format!("track-{i}"),
            title: format!("Song {i}"),
            artist: format!("Artist {}", i % 25),
            album: None,
            duration_ms: 180000,
            isrc: None,
            recording_mbid: None,
            artist_mbid: None,
            tags: vec![],
            bucket,
            relevance: 1.0 - i as f64 / 1000.0,
            loved: false,
            completed: 0,
            loops: 0,
            skips: 0,
            affinity: 0.0,
            disliked: false,
        }
    }
    #[test]
    fn thirty_tracks_have_exact_ratio_spacing_artist_cap_and_deterministic_order() {
        let pool: Vec<_> = (0..100)
            .map(|i| {
                candidate(
                    i,
                    if i < 70 {
                        Bucket::Safe
                    } else {
                        Bucket::Explore
                    },
                )
            })
            .collect();
        let out = weave(pool.clone(), &HashSet::new());
        assert_eq!(out.len(), 30);
        assert_eq!(out.iter().filter(|c| c.bucket == Bucket::Safe).count(), 21);
        assert_eq!(out[0].id, "track-0");
        for window in out.windows(5) {
            assert_eq!(
                window
                    .iter()
                    .map(Candidate::artist_key)
                    .collect::<HashSet<_>>()
                    .len(),
                5
            );
        }
        for c in &out {
            assert!(
                out.iter()
                    .filter(|other| other.artist_key() == c.artist_key())
                    .count()
                    <= 2
            );
        }
        assert_eq!(
            out.iter().map(|c| &c.id).collect::<Vec<_>>(),
            weave(pool, &HashSet::new())
                .iter()
                .map(|c| &c.id)
                .collect::<Vec<_>>()
        );
    }
    #[test]
    fn shortages_never_relax_rules_or_return_an_unbalanced_queue() {
        let mut pool: Vec<_> = (0..60).map(|i| candidate(i, Bucket::Safe)).collect();
        assert!(weave(pool.clone(), &HashSet::new()).is_empty());
        pool.extend((70..73).map(|i| candidate(i, Bucket::Explore)));
        assert_eq!(weave(pool.clone(), &HashSet::new()).len(), 10);
        for c in &mut pool {
            c.artist = "Same".into();
        }
        assert!(weave(pool, &HashSet::new()).is_empty());
    }
    #[test]
    fn aliases_and_bans_are_filtered_before_deduplication_and_scoring() {
        let mut c = candidate(0, Bucket::Safe);
        c.isrc = Some("usaaa1234567".into());
        c.recording_mbid = Some("one".into());
        for key in c.keys() {
            assert!(!eligible(&c, &HashSet::from([key])));
        }
        c.disliked = true;
        assert!(!eligible(&c, &HashSet::new()));
        assert_eq!(c.score(), 1.0);
        c.skips = 1;
        assert_eq!(c.score(), -2.0);
    }
}
