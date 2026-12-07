//! Bounded raster-only artwork. No credentials, SVG scripts, or remote URLs reach SMTC.
use image::{ImageFormat, ImageReader};
use lofty::file::TaggedFileExt;
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read},
    path::{Path, PathBuf},
    time::Duration,
};

const MAX_BYTES: u64 = 8 * 1024 * 1024;

fn read(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
}
fn allowed_remote(value: &str) -> Option<url::Url> {
    let url = url::Url::parse(value).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port_or_known_default() == Some(443)
        && ["ytimg.com", "googleusercontent.com", "scdn.co", "hdslb.com"]
            .iter()
            .any(|domain| host == *domain || host.ends_with(&format!(".{domain}"))))
    .then_some(url)
}
fn remote(value: &str) -> Option<Vec<u8>> {
    let url = allowed_remote(value)?;
    let response = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(6))
        .build()
        .ok()?
        .get(url)
        .send()
        .ok()?
        .error_for_status()
        .ok()?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > MAX_BYTES) {
        return None;
    }
    let mut bytes = Vec::new();
    response.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
}
pub(super) fn png(cache: &Path, bytes: &[u8]) -> Option<PathBuf> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let thumbnail = decoded
        .thumbnail(decoded.width().min(512), decoded.height().min(512))
        .to_rgba8();
    std::fs::create_dir_all(cache).ok()?;
    // Hash normalized pixels, so reading our own PNG cannot create a second cache identity.
    let mut hash = Sha256::new();
    hash.update(thumbnail.width().to_le_bytes());
    hash.update(thumbnail.height().to_le_bytes());
    hash.update(thumbnail.as_raw());
    let name = format!("{:x}.png", hash.finalize());
    let path = cache.join(name);
    // Atomic replace: an interrupted write can never become a valid cache entry.
    let temporary = tempfile::Builder::new()
        .suffix(".png")
        .tempfile_in(cache)
        .ok()?;
    thumbnail
        .save_with_format(temporary.path(), ImageFormat::Png)
        .ok()?;
    temporary.persist(&path).ok()?;
    Some(path)
}
fn local(cache: &Path, audio: &Path) -> Option<PathBuf> {
    for extension in ["png", "jpg", "jpeg", "webp"] {
        if let Some(path) = read(&audio.with_extension(extension)).and_then(|b| png(cache, &b)) {
            return Some(path);
        }
    }
    // Tag parsing is off the engine thread; avoid unbounded files/tag allocations.
    if std::fs::metadata(audio).ok()?.len() > 256 * 1024 * 1024 {
        return None;
    }
    let tagged = lofty::probe::Probe::open(audio)
        .ok()?
        .options(lofty::config::ParseOptions::new().read_properties(false))
        .read()
        .ok()?;
    for tag in tagged.tags() {
        for picture in tag.pictures() {
            if let Some(path) = png(cache, picture.data()) {
                return Some(path);
            }
        }
    }
    None
}
pub(super) fn prepare(database: &Path, id: Option<&str>, audio: Option<&Path>) -> Option<PathBuf> {
    let cache = database.parent()?.join("artwork/media");
    let local = audio.and_then(|audio| local(&cache, audio));
    let path = local.or_else(|| {
        let id = id?;
        let db = crate::db::open(database).ok()?;
        let (saved, url): (Option<String>, Option<String>) = db
            .query_row(
                "SELECT cover_local_png,cover_url FROM tracks WHERE id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()?;
        // Restored paths are only hints, and may never read arbitrary backup-controlled files.
        if let Some(saved) = saved.map(PathBuf::from).filter(|p| {
            p.parent() == Some(cache.as_path())
                && !p.is_symlink()
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.len() == 68
                        && n.ends_with(".png")
                        && n[..64].bytes().all(|c| c.is_ascii_hexdigit())
                })
        }) {
            if let Some(bytes) = read(&saved) {
                if let Some(path) = png(&cache, &bytes) {
                    return Some(path);
                }
            }
        }
        let url = url.or_else(|| {
            // Canonical YouTube identity only; no signed audio/thumbnail URL is persisted.
            let source = crate::db::library::sources(database, id)
                .ok()?
                .into_iter()
                .find(|s| s.source.provider == "ytm")?
                .source
                .source_id;
            let parsed = url::Url::parse(&source).ok()?;
            let video = parsed.query_pairs().find(|(k, _)| k == "v")?.1.into_owned();
            if video.is_empty()
                || video.len() > 128
                || !video
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
            {
                return None;
            }
            Some(format!("https://i.ytimg.com/vi/{video}/hqdefault.jpg"))
        });
        remote(url.as_deref()?).and_then(|b| png(&cache, &b))
    });
    if let (Some(id), Some(path)) = (id, &path) {
        if let Ok(db) = crate::db::open(database) {
            let _ = db.execute(
                "UPDATE tracks SET cover_local_png=?1 WHERE id=?2",
                rusqlite::params![path.to_string_lossy(), id],
            );
        }
    }
    path
}
/// Souvlaki 0.9.3's Windows loader strips file:// without URL decoding.
/// MPRIS needs a properly escaped file URI; do not use one representation for both.
pub(super) fn file_uri(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        path.to_str().map(|p| format!("file://{p}"))
    }
    #[cfg(not(windows))]
    {
        url::Url::from_file_path(path).ok().map(Into::into)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converts_webp_to_real_bounded_png_and_escapes_local_uri() {
        let temp = tempfile::tempdir().unwrap();
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(900, 600, image::Rgba([20, 160, 240, 255]))
            .write_to(&mut bytes, ImageFormat::WebP)
            .unwrap();
        let path = png(&temp.path().join("封面 space"), bytes.get_ref()).unwrap();
        assert_eq!(&std::fs::read(&path).unwrap()[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(
            png(path.parent().unwrap(), &std::fs::read(&path).unwrap()),
            Some(path.clone())
        );
        let picture = image::open(&path).unwrap();
        assert_eq!((picture.width(), picture.height()), (512, 341));
        assert!(file_uri(&path).unwrap().starts_with("file://"));
        #[cfg(not(windows))]
        assert!(file_uri(&path).unwrap().contains("%20"));
        assert!(png(temp.path(), b"<svg onload='attack'/>").is_none());
        assert!(png(temp.path(), &vec![0; MAX_BYTES as usize + 1]).is_none());
    }
    #[test]
    fn sidecar_overrides_embedded_art_and_missing_cache_regenerates() {
        use lofty::{
            file::TaggedFileExt,
            picture::Picture,
            prelude::TagExt,
            tag::{Tag, TagType},
        };
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("library.sqlite");
        crate::db::initialize(&db_path).unwrap();
        let audio = temp.path().join("synthetic.mp3");
        std::fs::write(&audio, include_bytes!("../../tests/fixtures/tone.mp3")).unwrap();
        let bytes = include_bytes!("../../tests/fixtures/media-cover.webp");
        let mut tagged = lofty::read_from_path(&audio).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        let mut embedded_png = Cursor::new(Vec::new());
        image::load_from_memory(bytes)
            .unwrap()
            .write_to(&mut embedded_png, ImageFormat::Png)
            .unwrap();
        tag.push_picture(Picture::from_reader(&mut Cursor::new(embedded_png.get_ref())).unwrap());
        tagged.insert_tag(tag);
        tagged
            .primary_tag()
            .unwrap()
            .save_to_path(&audio, lofty::config::WriteOptions::default())
            .unwrap();
        let embedded = prepare(&db_path, None, Some(&audio)).unwrap();
        assert_eq!(
            (
                image::open(&embedded).unwrap().width(),
                image::open(&embedded).unwrap().height()
            ),
            (128, 128)
        );
        image::RgbaImage::from_pixel(50, 40, image::Rgba([200, 80, 20, 255]))
            .save(audio.with_extension("png"))
            .unwrap();
        let sidecar = prepare(&db_path, None, Some(&audio)).unwrap();
        assert_ne!(sidecar, embedded);
        assert_eq!(image::open(&sidecar).unwrap().width(), 50);
        std::fs::remove_file(&sidecar).unwrap();
        assert_eq!(prepare(&db_path, None, Some(&audio)), Some(sidecar));
        let mut oversized = Cursor::new(Vec::new());
        image::RgbaImage::new(8193, 1)
            .write_to(&mut oversized, ImageFormat::Png)
            .unwrap();
        assert!(png(temp.path(), oversized.get_ref()).is_none());
    }
    #[test]
    fn remote_artwork_has_fixed_credential_free_https_hosts() {
        assert!(allowed_remote("https://i.ytimg.com/vi/test/hqdefault.webp").is_some());
        for url in [
            "http://i.ytimg.com/x",
            "https://i.ytimg.com.evil.test/x",
            "https://secret@i.ytimg.com/x",
            "http://127.0.0.1/x",
            "file:///secret",
            "https://i.ytimg.com:444/x",
        ] {
            assert!(allowed_remote(url).is_none());
        }
    }
}
