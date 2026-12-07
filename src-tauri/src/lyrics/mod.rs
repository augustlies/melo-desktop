//! Lyrics orchestration stays on blocking workers, independent of the audio engine.
pub mod parse;
mod providers;
use crate::db;
use lofty::{file::TaggedFileExt, tag::ItemKey};
use rusqlite::{params, OptionalExtension};
use std::{
    collections::HashMap,
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
pub const MAX_BYTES: usize = 1024 * 1024;
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub text: String,
    pub words: Vec<Word>,
    pub translation: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct Lyrics {
    pub provider: String,
    pub format: String,
    pub lines: Vec<Line>,
}
#[derive(Default, Debug, serde::Serialize)]
pub struct ResultData {
    pub lyrics: Option<Lyrics>,
    pub diagnostics: Vec<String>,
}
#[derive(Default)]
struct Limits {
    last: Option<Instant>,
    misses: HashMap<String, Instant>,
}
#[derive(Clone, Default)]
pub struct Jobs {
    gate: Arc<Mutex<()>>,
    limits: Arc<Mutex<Limits>>,
}
#[derive(Clone)]
pub(super) struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u64,
    pub sources: Vec<(String, String)>,
}
pub(super) struct Raw {
    pub provider: &'static str,
    pub format: &'static str,
    pub content: String,
    pub translated: Option<String>,
}
impl Raw {
    fn parsed(&self) -> Result<Lyrics, String> {
        let mut value = parse::parse(self.provider, self.format, &self.content)?;
        if let Some(translated) = &self.translated {
            if let Ok(translations) = parse::parse(self.provider, "lrc", translated) {
                for line in &mut value.lines {
                    line.translation = translations
                        .lines
                        .iter()
                        .find(|t| t.start_ms == line.start_ms)
                        .map(|t| t.text.clone())
                        .or(line.translation.take());
                }
            }
        }
        Ok(value)
    }
}
fn track(path: &Path, id: &str) -> Result<Track, String> {
    let connection = db::open(path)?;
    let mut track = connection
        .query_row(
            "SELECT title,artist,COALESCE(album,''),duration_ms FROM tracks WHERE id=?",
            [id],
            |r| {
                Ok(Track {
                    id: id.into(),
                    title: r.get(0)?,
                    artist: r.get(1)?,
                    album: r.get(2)?,
                    duration: r.get::<_, i64>(3)?.max(0) as u64,
                    sources: vec![],
                })
            },
        )
        .map_err(|e| e.to_string())?;
    track.sources = db::library::sources(path, id)?
        .into_iter()
        .map(|s| (s.source.provider, s.source.source_id))
        .collect();
    Ok(track)
}
fn cached(path: &Path, id: &str) -> Result<Option<Lyrics>, String> {
    let connection = db::open(path)?;
    let raw = connection
        .query_row(
            "SELECT provider,format,content,translated FROM lyrics_cache WHERE track_id=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(raw.and_then(|(provider, format, content, translated)| {
        let mut lyrics = parse::parse(&provider, &format, &content).ok()?;
        if let Some(translated) = translated.and_then(|s| parse::parse(&provider, "lrc", &s).ok()) {
            for line in &mut lyrics.lines {
                line.translation = translated
                    .lines
                    .iter()
                    .find(|t| t.start_ms == line.start_ms)
                    .map(|t| t.text.clone())
                    .or(line.translation.take());
            }
        }
        Some(lyrics)
    }))
}
fn save(path: &Path, id: &str, raw: &Raw) -> Result<(), String> {
    db::open(path)?.execute("INSERT INTO lyrics_cache(track_id,provider,format,content,translated,fetched_at) VALUES (?,?,?,?,?,?) ON CONFLICT(track_id) DO UPDATE SET provider=excluded.provider,format=excluded.format,content=excluded.content,translated=excluded.translated,fetched_at=excluded.fetched_at", params![id,raw.provider,raw.format,raw.content,raw.translated,crate::auth::spotify::unix_time() as i64]).map_err(|e| e.to_string())?;
    Ok(())
}
fn read_text(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}
fn local(track: &Track) -> Option<Raw> {
    for (_, source) in track.sources.iter().filter(|(p, _)| p == "local").take(16) {
        let path = Path::new(source);
        for format in ["ttml", "yrc", "elrc", "lrc"] {
            if let Some(content) = read_text(&path.with_extension(format)) {
                let raw = Raw {
                    provider: "local",
                    format,
                    content,
                    translated: None,
                };
                if raw.parsed().is_ok() {
                    return Some(raw);
                }
            }
        }
        // Lofty parses tags only (not audio), with its default 16 MiB item allocation limit; skip properties.
        let options = lofty::config::ParseOptions::new()
            .read_properties(false)
            .read_cover_art(false)
            .max_junk_bytes(1024 * 1024);
        if let Ok(tagged) = lofty::probe::Probe::open(path).and_then(|p| p.options(options).read())
        {
            for tag in tagged.tags() {
                for item in tag
                    .get_items(ItemKey::Lyrics)
                    .chain(tag.get_items(ItemKey::UnsyncLyrics))
                {
                    if let Some(content) = item.value().text().filter(|s| s.len() <= MAX_BYTES) {
                        for format in ["lrc", "plain"] {
                            let raw = Raw {
                                provider: "local",
                                format,
                                content: content.into(),
                                translated: None,
                            };
                            if raw.parsed().is_ok() {
                                return Some(raw);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}
pub(super) trait Remote {
    fn words(&mut self, track: &Track) -> Result<Vec<Raw>, String>;
    fn lrclib(&mut self, track: &Track) -> Result<Vec<Raw>, String>;
    fn ytm(&mut self, track: &Track) -> Result<Vec<Raw>, String>;
}
fn cascade(path: &Path, track: &Track, remote: &mut dyn Remote) -> ResultData {
    let mut result = ResultData::default();
    for tier in 0..3 {
        let candidates = match tier {
            0 => remote.words(track),
            1 => remote.lrclib(track),
            _ => remote.ytm(track),
        };
        match candidates {
            Ok(candidates) => {
                for raw in candidates {
                    match raw.parsed() {
                        Ok(lyrics) => {
                            if let Err(e) = save(path, &track.id, &raw) {
                                result.diagnostics.push(e);
                            }
                            result.lyrics = Some(lyrics);
                            return result;
                        }
                        Err(e) => result.diagnostics.push(format!("{}: {e}", raw.provider)),
                    }
                }
            }
            Err(e) => result.diagnostics.push(e),
        }
    }
    result
}
impl Jobs {
    pub fn lookup(
        &self,
        path: &Path,
        id: &str,
        online: bool,
        vault: impl FnOnce() -> Result<crate::auth::vault::Vault, String>,
    ) -> Result<ResultData, String> {
        let track = track(path, id)?;
        if let Some(raw) = local(&track) {
            let lyrics = raw.parsed()?;
            save(path, id, &raw)?;
            return Ok(ResultData {
                lyrics: Some(lyrics),
                diagnostics: vec![],
            });
        }
        if let Some(lyrics) = cached(path, id)? {
            return Ok(ResultData {
                lyrics: Some(lyrics),
                diagnostics: vec![],
            });
        }
        if !online {
            return Ok(ResultData::default());
        }
        let _guard = self
            .gate
            .try_lock()
            .map_err(|_| "Lyrics lookup is busy; retry after the current request")?;
        {
            let now = Instant::now();
            let mut limits = self
                .limits
                .lock()
                .map_err(|_| "Lyrics limits unavailable")?;
            limits
                .misses
                .retain(|_, t| now.duration_since(*t) < Duration::from_secs(600));
            if limits.misses.contains_key(id) {
                return Ok(ResultData {
                    lyrics: None,
                    diagnostics: vec!["No lyrics found recently; retry in 10 minutes".into()],
                });
            }
            if limits
                .last
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3))
            {
                return Err("Lyrics requests are limited to one every 3 seconds".into());
            }
            limits.last = Some(now);
        }
        let mut remote = providers::Api::new(vault)?;
        let result = cascade(path, &track, &mut remote);
        if result.lyrics.is_none() {
            let mut limits = self
                .limits
                .lock()
                .map_err(|_| "Lyrics limits unavailable")?;
            if limits.misses.len() >= 256 {
                limits.misses.clear();
            }
            limits.misses.insert(id.into(), Instant::now());
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        db::open(&path).unwrap().execute("INSERT INTO tracks(id,title,artist,album,duration_ms,norm_key,created_at,updated_at) VALUES ('one','Original song','Melo','Fixtures',45000,'melo::originalsong',0,0)", []).unwrap();
        (dir, path)
    }
    struct Fake {
        calls: Vec<u8>,
        success: u8,
    }
    impl Remote for Fake {
        fn words(&mut self, _: &Track) -> Result<Vec<Raw>, String> {
            self.calls.push(0);
            if self.success == 0 {
                Ok(vec![Raw { provider:"ttml_word",format:"ttml",content:"<tt><body><p begin='1s' end='3s'><span begin='0s' end='1s'>Hello </span><span begin='1s' end='2s'>world</span></p></body></tt>".into(),translated:None }])
            } else {
                Err("Synthetic word provider failure".into())
            }
        }
        fn lrclib(&mut self, _: &Track) -> Result<Vec<Raw>, String> {
            self.calls.push(1);
            Ok(vec![Raw {
                provider: "lrclib",
                format: "lrc",
                content: if self.success == 1 {
                    "[00:01]Original line"
                } else {
                    "Malformed fixture"
                }
                .into(),
                translated: None,
            }])
        }
        fn ytm(&mut self, _: &Track) -> Result<Vec<Raw>, String> {
            self.calls.push(2);
            Ok(vec![Raw {
                provider: "ytm",
                format: "plain",
                content: "Original fallback text".into(),
                translated: None,
            }])
        }
    }
    #[test]
    fn cascade_stops_at_first_valid_tier_and_cache_survives_restart_without_vault() {
        for success in 0..=2 {
            let (_dir, path) = fixture();
            let target = track(&path, "one").unwrap();
            let mut fake = Fake {
                calls: vec![],
                success,
            };
            let result = cascade(&path, &target, &mut fake);
            assert_eq!(fake.calls, (0..=success).collect::<Vec<_>>());
            let expected = result.lyrics.unwrap();
            assert_eq!(cached(&path, "one").unwrap().unwrap(), expected);
            let result = Jobs::default()
                .lookup(&path, "one", true, || panic!("Cache may not read vault"))
                .unwrap();
            assert_eq!(result.lyrics.unwrap(), expected);
        }
    }
    #[test]
    fn local_sidecars_override_cache_and_embedded_tags_are_read_without_network() {
        use lofty::{
            file::AudioFile,
            tag::{Tag, TagType},
        };
        let (dir, path) = fixture();
        let audio = dir.path().join("original.wav");
        let mut wav = b"RIFF".to_vec();
        wav.extend(38u32.to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(48000u32.to_le_bytes());
        wav.extend(96000u32.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(2u32.to_le_bytes());
        wav.extend(0i16.to_le_bytes());
        std::fs::write(&audio, wav).unwrap();
        let mut tagged = lofty::read_from_path(&audio).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(
            ItemKey::UnsyncLyrics,
            "[00:01]Embedded original lyric".into(),
        );
        tagged.insert_tag(tag);
        tagged
            .save_to_path(&audio, lofty::config::WriteOptions::default())
            .unwrap();
        db::open(&path).unwrap().execute("INSERT INTO track_sources(track_id,provider,source_id,last_verified) VALUES ('one','local',?,0)",[audio.to_str().unwrap()]).unwrap();
        let jobs = Jobs::default();
        let embedded = jobs
            .lookup(&path, "one", false, || {
                panic!("Offline must not read vault")
            })
            .unwrap();
        assert_eq!(
            embedded.lyrics.unwrap().lines[0].text,
            "Embedded original lyric"
        );
        std::fs::write(audio.with_extension("lrc"), "[00:02]Sidecar original lyric").unwrap();
        let value = jobs
            .lookup(&path, "one", false, || panic!("Local must not read vault"))
            .unwrap();
        assert_eq!(
            value.lyrics.unwrap().lines[0].text,
            "Sidecar original lyric"
        );
        std::fs::write(audio.with_extension("ttml"), "broken XML").unwrap();
        assert_eq!(
            jobs.lookup(&path, "one", false, || panic!())
                .unwrap()
                .lyrics
                .unwrap()
                .lines[0]
                .text,
            "Sidecar original lyric"
        );
    }
    #[test]
    fn offline_miss_does_not_read_vault_and_online_limits_are_bounded() {
        let (_dir, path) = fixture();
        let jobs = Jobs::default();
        assert!(jobs
            .lookup(&path, "one", false, || panic!())
            .unwrap()
            .lyrics
            .is_none());
        let guard = jobs.gate.lock().unwrap();
        assert!(jobs
            .lookup(&path, "one", true, || panic!())
            .unwrap_err()
            .contains("busy"));
        drop(guard);
        jobs.limits.lock().unwrap().last = Some(Instant::now());
        assert!(jobs
            .lookup(&path, "one", true, || panic!())
            .unwrap_err()
            .contains("3 seconds"));
        jobs.limits
            .lock()
            .unwrap()
            .misses
            .insert("one".into(), Instant::now());
        assert!(jobs
            .lookup(&path, "one", true, || panic!())
            .unwrap()
            .diagnostics[0]
            .contains("10 minutes"));
        assert!(jobs.lookup(&path, "missing", false, || panic!()).is_err());
    }
}
