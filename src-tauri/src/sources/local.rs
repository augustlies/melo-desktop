//! Local metadata import. No audio decode, network, vault or player-engine work.
use super::import::{ImportBatch, ImportTrack, Source};
use lofty::{
    file::{AudioFile, TaggedFileExt},
    prelude::*,
};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_FILES: usize = 10_000;
const MAX_ENTRIES: usize = 50_000;
const MAX_DEPTH: usize = 32;
const READ_BUDGET: usize = 8 * 1024 * 1024;

#[derive(Clone, Default, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub discovered: usize,
    pub processed: usize,
    pub imported: usize,
    pub skipped: usize,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    #[serde(flatten)]
    pub library: crate::db::library::ImportSummary,
    pub skipped: usize,
    pub warnings: Vec<String>,
}
pub struct Scan {
    pub batch: ImportBatch,
    pub progress: Progress,
    pub warnings: Vec<String>,
}
fn audio(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        ["flac", "mp3", "wav", "ogg", "opus", "webm", "m4a", "aac"]
            .contains(&s.to_ascii_lowercase().as_str())
    })
}
/// A byte/operation/time budget also bounds malformed tags and format scanners.
/// Only regular files are opened. Cancellation is checked on each parser read/seek.
struct Reader<'a> {
    file: File,
    remaining: usize,
    operations: usize,
    deadline: Instant,
    check: &'a dyn Fn() -> Result<(), String>,
}
impl Reader<'_> {
    fn check(&mut self) -> io::Result<()> {
        self.operations += 1;
        if (self.check)().is_err() || self.operations > 100_000 || Instant::now() > self.deadline {
            return Err(io::Error::other(
                "Local metadata read cancelled or limit exceeded",
            ));
        }
        Ok(())
    }
}
impl Read for Reader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        if buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            return Err(io::Error::other("Local metadata exceeds 8 MiB read budget"));
        }
        let count = buf.len().min(self.remaining);
        let count = self.file.read(&mut buf[..count])?;
        self.remaining -= count;
        Ok(count)
    }
}
impl Seek for Reader<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.check()?;
        self.file.seek(position)
    }
}
fn metadata(path: &Path, check: &dyn Fn() -> Result<(), String>) -> Result<ImportTrack, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > 2 * 1024 * 1024 * 1024 {
        return Err("Not a regular audio file, or exceeds 2 GiB".into());
    }
    // WebM/ADTS have no Lofty tag reader. Symphonia probes their audio header only.
    let webm_or_aac = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("webm") || s.eq_ignore_ascii_case("aac"));
    let mut track = ImportTrack {
        loved: false,
        title: path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("本地音乐")
            .into(),
        artist: String::new(),
        album: None,
        duration_ms: 0,
        isrc: None,
        source: Some(Source {
            provider: "local".into(),
            source_id: path.to_str().ok_or("Non-Unicode audio path")?.into(),
        }),
    };
    if webm_or_aac {
        // Symphonia MediaSource requires 'static, so use an independently bounded reader.
        let reader = Reader {
            file: file.try_clone().map_err(|e| e.to_string())?,
            remaining: READ_BUDGET,
            operations: 0,
            deadline: Instant::now() + Duration::from_secs(3),
            check,
        };
        let duration = probe_duration(reader)?;
        track.duration_ms = duration;
    } else {
        let reader = Reader {
            file,
            remaining: READ_BUDGET,
            operations: 0,
            deadline: Instant::now() + Duration::from_secs(3),
            check,
        };
        let probe = lofty::probe::Probe::new(reader)
            .guess_file_type()
            .map_err(|e| e.to_string())?;
        let tagged = probe
            .options(
                lofty::config::ParseOptions::new()
                    .read_cover_art(false)
                    .max_junk_bytes(64 * 1024),
            )
            .read()
            .map_err(|e| e.to_string())?;
        track.duration_ms = tagged
            .properties()
            .duration()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(title) = tag.title().filter(|s| !s.trim().is_empty()) {
                track.title = title.trim().into();
            }
            track.artist = tag.artist().map(|s| s.trim().into()).unwrap_or_default();
            track.album = tag
                .album()
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().into());
            // Invalid optional ISRC tags do not make otherwise playable files unusable.
            track.isrc = tag
                .get_string(ItemKey::Isrc)
                .map(|s| s.trim().replace('-', "").to_ascii_uppercase())
                .filter(|s| s.len() == 12 && s.bytes().all(|c| c.is_ascii_alphanumeric()));
        }
    }
    super::import::validate_track(&mut track)?;
    check()?;
    Ok(track)
}
fn probe_duration(reader: Reader<'_>) -> Result<u64, String> {
    use symphonia::core::{
        codecs::CodecParameters,
        formats::{probe::Hint, FormatOptions, TrackType},
        io::{MediaSourceStream, MediaSourceStreamOptions},
        meta::MetadataOptions,
    };
    // Probe only an 8 MiB prefix: never decode or walk the complete audio stream.
    let mut bytes = Vec::new();
    reader
        .take(READ_BUDGET as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            MediaSourceStream::new(
                Box::new(io::Cursor::new(bytes)),
                MediaSourceStreamOptions::default(),
            ),
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("No audio track")?;
    let duration = track
        .duration
        .and_then(|ts| track.time_base.and_then(|base| base.calc_duration(ts)));
    if !matches!(track.codec_params, Some(CodecParameters::Audio(_))) {
        return Err("No audio track".into());
    }
    Ok(duration
        .map(|t| (t.as_nanos() / 1_000_000) as u64)
        .unwrap_or(0))
}
fn collect(
    path: &Path,
    depth: usize,
    entries: &mut usize,
    files: &mut Vec<PathBuf>,
    seen: &mut HashSet<PathBuf>,
    check: &dyn Fn() -> Result<(), String>,
    notify: &mut dyn FnMut(Progress),
) -> Result<(), String> {
    check()?;
    *entries += 1;
    if *entries > MAX_ENTRIES || depth > MAX_DEPTH {
        return Err("文件夹超过 50,000 个条目或 32 层深度；未导入任何曲目".into());
    }
    let info = fs::symlink_metadata(path).map_err(|e| format!("无法读取文件夹条目：{e}"))?;
    // Do not follow symbolic links/junctions, devices or sockets.
    if info.file_type().is_symlink() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return Ok(());
        }
    }
    if info.is_dir() {
        let mut children = Vec::new();
        for child in fs::read_dir(path).map_err(|e| format!("无法读取文件夹：{e}"))? {
            check()?;
            children.push(child.map_err(|e| e.to_string())?.path());
            if children.len() + *entries > MAX_ENTRIES {
                return Err("文件夹超过 50,000 个条目；未导入任何曲目".into());
            }
        }
        children.sort();
        for child in children {
            collect(&child, depth + 1, entries, files, seen, check, notify)?;
        }
    } else if info.is_file() && audio(path) {
        let canonical = fs::canonicalize(path).map_err(|e| e.to_string())?;
        if seen.insert(canonical.clone()) {
            files.push(canonical);
            if files.len() > MAX_FILES {
                return Err("一次最多导入 10,000 首本地音乐；未导入任何曲目".into());
            }
            if files.len().is_multiple_of(100) {
                notify(Progress {
                    discovered: files.len(),
                    ..Default::default()
                });
            }
        }
    }
    Ok(())
}
pub fn scan(
    paths: Vec<String>,
    check: &dyn Fn() -> Result<(), String>,
    mut notify: impl FnMut(Progress),
) -> Result<Scan, String> {
    if paths.is_empty()
        || paths.len() > MAX_FILES
        || paths
            .iter()
            .any(|s| s.len() > 32_768 || s.contains('\0') || !Path::new(s).is_absolute())
    {
        return Err("请选择本地音乐文件或文件夹（最多 10,000 项）".into());
    }
    let name = if paths.len() == 1 && Path::new(&paths[0]).is_dir() {
        Path::new(&paths[0])
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("本地音乐")
            .to_string()
    } else {
        "本地音乐".into()
    };
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut entries = 0;
    notify(Progress::default());
    for path in &paths {
        collect(
            Path::new(path),
            0,
            &mut entries,
            &mut files,
            &mut seen,
            check,
            &mut notify,
        )?;
    }
    files.sort();
    let mut progress = Progress {
        discovered: files.len(),
        ..Default::default()
    };
    notify(progress.clone());
    let mut warnings = Vec::new();
    let mut tracks = Vec::new();
    let mut last = Instant::now();
    for path in files {
        check()?;
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| metadata(&path, check))) {
            Ok(Ok(track)) => {
                tracks.push(track);
                progress.imported += 1;
            }
            _ => {
                progress.skipped += 1;
                if warnings.len() < 20 {
                    warnings.push(
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
            }
        }
        check()?;
        progress.processed += 1;
        if last.elapsed() >= Duration::from_millis(100) {
            notify(progress.clone());
            last = Instant::now();
        }
    }
    check()?;
    notify(progress.clone());
    if tracks.is_empty() {
        return Err("没有找到可读取的音乐文件；曲库未改动".into());
    }
    Ok(Scan {
        batch: ImportBatch {
            name,
            platform: "local".into(),
            origin_id: None,
            tracks,
        },
        progress,
        warnings,
    })
}

#[cfg(test)]
mod tests;
