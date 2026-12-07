use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MAX_TRACKS: usize = 100_000;
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportTrack {
    #[serde(default)]
    pub loved: bool,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub isrc: Option<String>,
    pub source: Option<Source>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub provider: String,
    pub source_id: String,
}
#[derive(Debug)]
pub struct ImportBatch {
    pub name: String,
    pub platform: String,
    pub origin_id: Option<String>,
    pub tracks: Vec<ImportTrack>,
}
/// Persist canonical page identities only, never signed stream URLs or URL credentials.
pub fn page_source(value: &str) -> Result<Source, String> {
    if super::selfhost::is_identity(value) {
        return super::selfhost::identity(value);
    }
    let url = url::Url::parse(value).map_err(|_| "音源链接无效")?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err("音源必须是无凭据的 HTTPS 平台链接".into());
    }
    let host = url.host_str().unwrap_or("");
    let valid_id = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    };
    if [
        "youtube.com",
        "www.youtube.com",
        "music.youtube.com",
        "youtu.be",
    ]
    .contains(&host)
    {
        let id = if host == "youtu.be" {
            url.path().trim_matches('/').to_owned()
        } else {
            url.query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default()
        };
        if !valid_id(&id) {
            return Err("YouTube 视频 ID 无效".into());
        }
        return Ok(Source {
            provider: "ytm".into(),
            source_id: format!("https://music.youtube.com/watch?v={id}"),
        });
    }
    if ["www.bilibili.com", "bilibili.com"].contains(&host) {
        let mut parts = url.path().trim_matches('/').split('/');
        if parts.next() == Some("video") {
            if let Some(id) = parts
                .next()
                .filter(|id| valid_id(id) && (id.starts_with("BV") || id.starts_with("av")))
            {
                let page = url
                    .query_pairs()
                    .find(|(k, _)| k == "p")
                    .map(|(_, p)| p.parse::<u32>())
                    .transpose()
                    .map_err(|_| "B 站分 P 无效")?
                    .unwrap_or(1);
                return Ok(Source {
                    provider: "bilibili".into(),
                    source_id: format!("https://www.bilibili.com/video/{id}?p={page}"),
                });
            }
        }
    }
    Err("仅支持 YouTube/Bilibili 视频页；不导入临时音频 URL".into())
}
pub fn validate_track(track: &mut ImportTrack) -> Result<(), String> {
    track.title = track.title.trim().to_owned();
    track.artist = track.artist.trim().to_owned();
    if track.title.is_empty()
        || track.title.len() > 2048
        || track.artist.len() > 2048
        || track.album.as_ref().is_some_and(|v| v.len() > 2048)
        || track.duration_ms > 86_400_000
    {
        return Err("曲目标题、艺人或时长无效".into());
    }
    if let Some(isrc) = &mut track.isrc {
        *isrc = isrc.trim().replace('-', "").to_ascii_uppercase();
        if isrc.len() != 12 || !isrc.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err("ISRC 必须为 12 位字母数字".into());
        }
    }
    if let Some(source) = &track.source {
        if source.provider == "local" {
            let path = Path::new(&source.source_id);
            if !path.is_absolute() || source.source_id.contains('\0') {
                return Err("本地音源需要绝对路径".into());
            }
        } else if page_source(&source.source_id)?.provider != source.provider {
            return Err("音源平台不一致".into());
        }
    }
    Ok(())
}
pub fn parse_file(path: &Path) -> Result<ImportBatch, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "无法读取导入文件")?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取导入文件")?;
    if bytes.len() > MAX_BYTES {
        return Err("导入文件超过 16 MiB".into());
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "请使用 UTF-8 CSV/M3U8 文件")?
        .trim_start_matches('\u{feff}');
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let tracks = match extension.as_str() {
        "csv" => parse_csv(text)?,
        "m3u" | "m3u8" => parse_m3u(text, path.parent().unwrap_or(Path::new(".")))?,
        _ => return Err("请选择 CSV/M3U/M3U8 文件".into()),
    };
    Ok(ImportBatch {
        name: path
            .file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or("导入歌单")
            .into(),
        platform: extension,
        origin_id: None,
        tracks,
    })
}
pub fn parse_csv(text: &str) -> Result<Vec<ImportTrack>, String> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers = reader.headers().map_err(|_| "CSV 表头无效")?.clone();
    let index = |names: &[&str]| {
        headers
            .iter()
            .position(|h| names.iter().any(|n| h.eq_ignore_ascii_case(n)))
    };
    let title = index(&["Title", "Track Name"]).ok_or("CSV 需要 Title 列")?;
    let artist = index(&["Artist", "Artist Name(s)"]).ok_or("CSV 需要 Artist 列")?;
    let album = index(&["Album", "Album Name"]);
    let duration = index(&["DurationMs", "Duration (ms)"]);
    let isrc = index(&["ISRC"]);
    let loved = index(&["Loved"]);
    let source = index(&["Source"]);
    let mut tracks = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|_| "CSV 行格式无效；未改动曲库")?;
        let optional = |i: Option<usize>| {
            i.and_then(|i| row.get(i))
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let mut track = ImportTrack {
            loved: match optional(loved).as_deref() {
                None | Some("0") | Some("false") => false,
                Some("1") | Some("true") => true,
                _ => return Err("Loved 必须为 0/1 或 true/false".into()),
            },
            title: row.get(title).unwrap_or("").into(),
            artist: row.get(artist).unwrap_or("").into(),
            album: optional(album),
            duration_ms: optional(duration)
                .map(|v| v.parse())
                .transpose()
                .map_err(|_| "DurationMs 必须为非负整数")?
                .unwrap_or(0),
            isrc: optional(isrc),
            source: optional(source)
                .map(|value| {
                    if value.contains("://") {
                        page_source(&value)
                    } else {
                        Ok(Source {
                            provider: "local".into(),
                            source_id: value,
                        })
                    }
                })
                .transpose()?,
        };
        validate_track(&mut track)?;
        tracks.push(track);
        if tracks.len() > MAX_TRACKS {
            return Err("歌单超过 100,000 首".into());
        }
    }
    if tracks.is_empty() {
        return Err("歌单没有曲目".into());
    }
    Ok(tracks)
}
pub fn parse_m3u(text: &str, base: &Path) -> Result<Vec<ImportTrack>, String> {
    let mut tracks = Vec::new();
    let mut info: Option<(u64, String, String)> = None;
    let mut metadata: Option<ImportTrack> = None;
    for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(json) = line.strip_prefix("#MELO-METADATA:") {
            if metadata.is_some() {
                return Err("M3U8 元数据缺少对应条目".into());
            }
            metadata = Some(serde_json::from_str(json).map_err(|_| "M3U8 元数据无效")?);
        } else if line == "#MELO-NO-SOURCE" {
            let m = metadata.take().ok_or("M3U8 缺少元数据")?;
            if m.source.is_some() {
                return Err("M3U8 音源元数据冲突".into());
            }
            let mut track = ImportTrack {
                loved: m.loved,
                title: m.title,
                artist: m.artist,
                album: m.album,
                duration_ms: m.duration_ms,
                isrc: m.isrc,
                source: None,
            };
            validate_track(&mut track)?;
            tracks.push(track);
            info = None;
            if tracks.len() > MAX_TRACKS {
                return Err("歌单超过 100,000 首".into());
            }
        } else if let Some(value) = line.strip_prefix("#EXTINF:") {
            let (seconds, label) = value.split_once(',').ok_or("EXTINF 缺少曲目信息")?;
            let seconds: f64 = seconds.parse().map_err(|_| "EXTINF 时长无效")?;
            if !seconds.is_finite() || seconds > 86400.0 {
                return Err("EXTINF 时长无效".into());
            }
            let (artist, title) = label.split_once(" - ").unwrap_or(("", label));
            info = Some((
                (seconds.max(0.0) * 1000.0) as u64,
                artist.into(),
                title.into(),
            ));
        } else if !line.starts_with('#') {
            let source = if line.starts_with("https://") || line.contains("://") {
                page_source(line)?
            } else {
                let path = Path::new(line);
                let path = if path.is_absolute() {
                    path.to_owned()
                } else {
                    base.join(path)
                };
                Source {
                    provider: "local".into(),
                    source_id: path.to_string_lossy().into_owned(),
                }
            };
            let (duration_ms, artist, title) = info.take().unwrap_or_else(|| {
                (
                    0,
                    "".into(),
                    Path::new(line)
                        .file_stem()
                        .and_then(|v| v.to_str())
                        .unwrap_or(line)
                        .into(),
                )
            });
            let mut track = ImportTrack {
                loved: false,
                title,
                artist,
                album: None,
                duration_ms,
                isrc: None,
                source: Some(source),
            };
            if let Some(m) = metadata.take() {
                if m.source.as_ref().is_none_or(|s| {
                    s.provider != track.source.as_ref().unwrap().provider
                        || s.source_id != track.source.as_ref().unwrap().source_id
                }) {
                    return Err("M3U8 音源元数据冲突".into());
                }
                track.title = m.title;
                track.artist = m.artist;
                track.album = m.album;
                track.isrc = m.isrc;
                track.duration_ms = m.duration_ms;
                track.loved = m.loved;
            }
            validate_track(&mut track)?;
            tracks.push(track);
            if tracks.len() > MAX_TRACKS {
                return Err("歌单超过 100,000 首".into());
            }
        }
    }
    if metadata.is_some() {
        return Err("M3U8 末尾元数据缺少条目".into());
    }
    if tracks.is_empty() {
        return Err("歌单没有曲目".into());
    }
    Ok(tracks)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_quoted_multiline_and_m3u_relative_paths_preserve_metadata() {
        let tracks = parse_csv("Title,Artist,Album,ISRC,DurationMs\n\"One, two\",Artist,\"Line\nTwo\",USAAA1234567,180000\n").unwrap();
        assert_eq!(tracks[0].title, "One, two");
        assert_eq!(tracks[0].album.as_deref(), Some("Line\nTwo"));
        let base = std::env::current_dir().unwrap();
        let tracks = parse_m3u("#EXTM3U\n#EXTINF:180,Artist - Song\nmusic/song.flac\n#EXTINF:190,Artist - Other\nhttps://youtu.be/abcdef?token=not-stored\n", &base).unwrap();
        assert_eq!(tracks[0].duration_ms, 180000);
        assert!(tracks[0]
            .source
            .as_ref()
            .unwrap()
            .source_id
            .ends_with("music/song.flac"));
        assert_eq!(
            tracks[1].source.as_ref().unwrap().source_id,
            "https://music.youtube.com/watch?v=abcdef"
        );
    }
    #[test]
    fn invalid_input_and_credential_or_cdn_urls_rejected() {
        for text in [
            "Title,Artist,DurationMs\nSong,Artist,no\n",
            "Title,Artist,ISRC\nSong,Artist,bad\n",
            "Title\nSong\n",
        ] {
            assert!(parse_csv(text).is_err());
        }
        for url in [
            "https://user:secret@youtube.com/watch?v=abc",
            "http://youtube.com/watch?v=abc",
            "https://cdn.test/audio?sig=secret",
            "file:///etc/passwd",
        ] {
            assert!(page_source(url).is_err());
        }
        assert_eq!(
            page_source("https://www.bilibili.com/video/BVabc?p=2&token=not-stored")
                .unwrap()
                .source_id,
            "https://www.bilibili.com/video/BVabc?p=2"
        );
    }
}
