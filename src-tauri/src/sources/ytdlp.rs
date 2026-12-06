use std::{
    ffi::OsString,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

const MAX_LIMIT: u8 = 20;
const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const PROCESS_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Debug, Clone)]
pub struct SidecarPaths {
    pub app_data_dir: PathBuf,
    pub resource_dir: PathBuf,
}

impl SidecarPaths {
    pub fn new(app_data_dir: PathBuf, resource_dir: PathBuf) -> Self {
        Self {
            app_data_dir,
            resource_dir,
        }
    }

    fn candidates(&self, name: &str) -> impl Iterator<Item = PathBuf> + '_ {
        let executable = executable_name(name);
        [
            self.app_data_dir.join("sidecars").join(&executable),
            self.resource_dir.join("sidecars").join(&executable),
            self.resource_dir.join(&executable),
        ]
        .into_iter()
    }

    fn binary(&self) -> Result<PathBuf, YtDlpError> {
        self.candidates("yt-dlp")
            .find(|path| is_executable_file(path))
            .ok_or(YtDlpError::NotInstalled)
    }

    fn runtime(&self) -> Option<PathBuf> {
        self.candidates("deno")
            .find(|path| is_executable_file(path))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum YtDlpError {
    #[error("yt-dlp sidecar is not installed")]
    NotInstalled,
    #[error("search query must not be empty")]
    EmptyQuery,
    #[error("result limit must be between 1 and {MAX_LIMIT}")]
    InvalidLimit,
    #[error("only http(s) URLs are accepted")]
    InvalidUrl,
    #[error("failed to start yt-dlp: {0}")]
    Spawn(#[source] io::Error),
    #[error("yt-dlp timed out after {PROCESS_TIMEOUT:?}")]
    Timeout,
    #[error("yt-dlp output exceeded {MAX_OUTPUT_BYTES} bytes")]
    OutputTooLarge,
    #[error("yt-dlp exited unsuccessfully ({status}): {stderr}")]
    ProcessFailed { status: ExitStatus, stderr: String },
    #[error("yt-dlp returned invalid JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("yt-dlp returned no usable audio stream URL")]
    NoAudioStream,
    #[error("yt-dlp output contains no track metadata")]
    NoMetadata,
    #[error("sidecar output reader failed: {0}")]
    ReadOutput(#[source] io::Error),
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrackCandidate {
    pub id: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub webpage_url: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedStream {
    pub headers: std::collections::BTreeMap<String, String>,
    pub url: String,
    pub format_id: Option<String>,
    pub extension: Option<String>,
    pub audio_codec: Option<String>,
    pub duration_ms: Option<u64>,
}

pub struct YtDlpClient {
    paths: SidecarPaths,
    timeout: Duration,
    max_output_bytes: usize,
    cookie_file: Option<crate::auth::ytm::CookieFile>,
}

impl YtDlpClient {
    pub fn new(paths: SidecarPaths) -> Self {
        Self {
            paths,
            timeout: PROCESS_TIMEOUT,
            max_output_bytes: MAX_OUTPUT_BYTES,
            cookie_file: None,
        }
    }

    pub fn with_cookie_file(mut self, file: Option<crate::auth::ytm::CookieFile>) -> Self {
        self.cookie_file = file;
        self
    }

    pub fn search(&self, query: &str, limit: u8) -> Result<Vec<TrackCandidate>, YtDlpError> {
        self.search_provider(query, limit, false)
    }

    pub fn search_provider(
        &self,
        query: &str,
        limit: u8,
        bilibili: bool,
    ) -> Result<Vec<TrackCandidate>, YtDlpError> {
        let query = query.trim();
        if query.is_empty() {
            return Err(YtDlpError::EmptyQuery);
        }
        if !(1..=MAX_LIMIT).contains(&limit) {
            return Err(YtDlpError::InvalidLimit);
        }
        let search_target = format!(
            "{}{limit}:{query}",
            if bilibili { "bilisearch" } else { "ytsearch" }
        );
        let mut args = base_args(self.paths.runtime());
        args.extend([
            OsString::from("--flat-playlist"),
            OsString::from("--default-search"),
            OsString::from("ytsearch"),
            OsString::from("--playlist-end"),
            OsString::from(limit.to_string()),
            OsString::from("--"),
            OsString::from(search_target),
        ]);
        let json = self.run(args)?;
        parse_candidates(&json)
    }

    pub fn playlist(&self, url: &str) -> Result<(String, Vec<TrackCandidate>), YtDlpError> {
        validate_url(url)?;
        let mut args = base_args(self.paths.runtime());
        args.extend(
            [
                "--flat-playlist",
                "--yes-playlist",
                "--playlist-end",
                "10001",
                "--",
                url,
            ]
            .map(OsString::from),
        );
        let json = self.run(args)?;
        let value: serde_json::Value = serde_json::from_str(&json)?;
        let candidates = parse_candidates(&json)?;
        if candidates.len() > 10_000
            || value
                .get("playlist_count")
                .and_then(|v| v.as_u64())
                .is_some_and(|n| n > 10_000)
        {
            return Err(YtDlpError::OutputTooLarge);
        }
        Ok((
            value
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("导入歌单")
                .into(),
            candidates,
        ))
    }

    pub fn resolve(&self, url: &str) -> Result<TrackCandidate, YtDlpError> {
        validate_url(url)?;
        let mut args = base_args(self.paths.runtime());
        args.extend([
            OsString::from("--no-playlist"),
            OsString::from("--"),
            OsString::from(url),
        ]);
        let json = self.run(args)?;
        parse_candidates(&json)?
            .into_iter()
            .next()
            .ok_or(YtDlpError::NoMetadata)
    }

    /// Resolve an audio-only format URL. These URLs are signed and temporary;
    /// callers should use them immediately rather than persist them.
    pub fn resolve_audio(&self, url: &str) -> Result<ResolvedStream, YtDlpError> {
        validate_url(url)?;
        let mut args = base_args(self.paths.runtime());
        args.extend([
            OsString::from("--no-playlist"),
            OsString::from("--format"),
            OsString::from("bestaudio[acodec=opus]/bestaudio"),
            OsString::from("--"),
            OsString::from(url),
        ]);
        let json = self.run(args)?;
        parse_audio_stream(&json)
    }

    fn run(&self, mut args: Vec<OsString>) -> Result<String, YtDlpError> {
        if let Some(file) = &self.cookie_file {
            let index = args
                .iter()
                .position(|arg| arg == "--")
                .unwrap_or(args.len());
            args.splice(
                index..index,
                [
                    OsString::from("--cookies"),
                    file.path().as_os_str().to_owned(),
                ],
            );
        }
        let binary = self.paths.binary()?;
        let output = run_process(&binary, &args, self.timeout, self.max_output_bytes)?;
        if !output.status.success() {
            let stderr = if self.cookie_file.is_some() {
                "认证请求失败；请检查 Cookie 或稍后重试".into()
            } else {
                String::from_utf8_lossy(&output.stderr).trim().to_owned()
            };
            return Err(YtDlpError::ProcessFailed {
                status: output.status,
                stderr: if stderr.is_empty() {
                    "no diagnostic output".into()
                } else {
                    stderr
                },
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

fn base_args(runtime: Option<PathBuf>) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--dump-single-json"),
        OsString::from("--skip-download"),
        OsString::from("--no-warnings"),
        OsString::from("--no-call-home"),
        OsString::from("--ignore-config"),
    ];
    if let Some(runtime) = runtime {
        args.push(OsString::from("--js-runtimes"));
        args.push(OsString::from(format!("deno:{}", runtime.display())));
    }
    args
}

fn parse_audio_stream(json: &str) -> Result<ResolvedStream, YtDlpError> {
    let value: serde_json::Value = serde_json::from_str(json)?;
    let format = value
        .get("requested_formats")
        .and_then(serde_json::Value::as_array)
        .and_then(|formats| formats.first())
        .unwrap_or(&value);
    let url = format
        .get("url")
        .and_then(serde_json::Value::as_str)
        .filter(|url| validate_url(url).is_ok())
        .ok_or(YtDlpError::NoAudioStream)?;
    let duration_ms = value
        .get("duration")
        .and_then(serde_json::Value::as_f64)
        .filter(|duration| duration.is_finite() && *duration >= 0.0)
        .map(|duration| (duration * 1000.0).round() as u64);
    let headers = format
        .get("http_headers")
        .or_else(|| value.get("http_headers"))
        .and_then(serde_json::Value::as_object)
        .map(|headers| {
            headers
                .iter()
                .filter_map(|(key, value)| {
                    // Only media request headers; never forward Cookie/Authorization.
                    if [
                        "user-agent",
                        "referer",
                        "origin",
                        "accept",
                        "accept-language",
                    ]
                    .contains(&key.to_ascii_lowercase().as_str())
                    {
                        value.as_str().map(|v| (key.clone(), v.to_owned()))
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(ResolvedStream {
        headers,
        url: url.to_owned(),
        format_id: format
            .get("format_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        extension: format
            .get("ext")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        audio_codec: format
            .get("acodec")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        duration_ms,
    })
}

fn parse_candidates(json: &str) -> Result<Vec<TrackCandidate>, YtDlpError> {
    let value: serde_json::Value = serde_json::from_str(json)?;
    let mut candidates = Vec::new();
    if let Some(entries) = value.get("entries").and_then(serde_json::Value::as_array) {
        for entry in entries {
            if let Some(candidate) = candidate_from_value(entry) {
                candidates.push(candidate);
            }
        }
    } else if let Some(candidate) = candidate_from_value(&value) {
        candidates.push(candidate);
    }
    if candidates.is_empty() {
        return Err(YtDlpError::NoMetadata);
    }
    Ok(candidates)
}

fn candidate_from_value(value: &serde_json::Value) -> Option<TrackCandidate> {
    let title = value.get("title")?.as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let artist = value
        .get("artist")
        .or_else(|| value.get("uploader"))
        .or_else(|| value.get("channel"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let album = value
        .get("album")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let duration_ms = value
        .get("duration")
        .and_then(serde_json::Value::as_f64)
        .filter(|duration| duration.is_finite() && *duration >= 0.0)
        .map(|duration| (duration * 1000.0).round() as u64);
    let webpage_url = value
        .get("webpage_url")
        .or_else(|| value.get("original_url"))
        .or_else(|| value.get("url"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Some(TrackCandidate {
        id: value
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        title: title.to_owned(),
        artist,
        album,
        duration_ms,
        webpage_url: webpage_url.and_then(|raw| {
            if raw.starts_with("https://") {
                Some(raw)
            } else if value
                .get("ie_key")
                .and_then(|v| v.as_str())
                .is_some_and(|v| v.eq_ignore_ascii_case("youtube"))
            {
                Some(format!("https://music.youtube.com/watch?v={raw}"))
            } else {
                None
            }
        }),
    })
}

fn validate_url(url: &str) -> Result<(), YtDlpError> {
    let parsed = url::Url::parse(url).map_err(|_| YtDlpError::InvalidUrl)?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(YtDlpError::InvalidUrl);
    }
    Ok(())
}

fn executable_name(name: &str) -> String {
    let target = if cfg!(target_os = "windows") {
        "x86_64-pc-windows-msvc"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    if cfg!(target_os = "windows") {
        format!("{name}-{target}.exe")
    } else {
        format!("{name}-{target}")
    }
}

fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

struct ProcessOutput {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

fn run_process(
    binary: &Path,
    args: &[OsString],
    timeout: Duration,
    max_output_bytes: usize,
) -> Result<ProcessOutput, YtDlpError> {
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(YtDlpError::Spawn)?;
    let stdout = spawn_reader(
        child.stdout.take().expect("stdout pipe was requested"),
        max_output_bytes,
    );
    let stderr = spawn_reader(
        child.stderr.take().expect("stderr pipe was requested"),
        max_output_bytes.min(64 * 1024),
    );

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait().map_err(YtDlpError::Spawn)? {
            Some(status) => break status,
            None if Instant::now() >= deadline => {
                terminate(&mut child);
                return Err(YtDlpError::Timeout);
            }
            None => thread::sleep(POLL_INTERVAL),
        }
    };
    let stdout = join_reader(stdout, &mut child)?;
    let stderr = join_reader(stderr, &mut child)?;
    Ok(ProcessOutput {
        status,
        stdout,
        stderr,
    })
}

type Reader = thread::JoinHandle<Result<Vec<u8>, YtDlpError>>;

fn spawn_reader<R: Read + Send + 'static>(mut reader: R, limit: usize) -> Reader {
    thread::spawn(move || {
        let mut output = Vec::new();
        let mut buffer = [0_u8; 8192];
        loop {
            let read = reader.read(&mut buffer).map_err(YtDlpError::ReadOutput)?;
            if read == 0 {
                return Ok(output);
            }
            if output.len().saturating_add(read) > limit {
                return Err(YtDlpError::OutputTooLarge);
            }
            output.extend_from_slice(&buffer[..read]);
        }
    })
}

fn join_reader(reader: Reader, child: &mut Child) -> Result<Vec<u8>, YtDlpError> {
    match reader.join() {
        Ok(result) => result,
        Err(_) => {
            terminate(child);
            Err(YtDlpError::ReadOutput(io::Error::other(
                "sidecar output reader panicked",
            )))
        }
    }
}

fn terminate(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::io::Write;
    use std::{fs, fs::File};
    use tempfile::tempdir;

    #[test]
    fn flat_youtube_ids_become_page_identities_and_bilibili_pages_remain_scoped() {
        let rows = parse_candidates(r#"{"entries":[{"id":"abcdef","title":"Song","url":"abcdef","ie_key":"Youtube","duration":180},{"id":"BVabc","title":"Other","url":"https://www.bilibili.com/video/BVabc?p=2","duration":200}]}"#).unwrap();
        assert_eq!(
            rows[0].webpage_url.as_deref(),
            Some("https://music.youtube.com/watch?v=abcdef")
        );
        assert_eq!(rows[1].duration_ms, Some(200000));
        assert_eq!(
            rows[1].webpage_url.as_deref(),
            Some("https://www.bilibili.com/video/BVabc?p=2")
        );
    }

    #[cfg(unix)]
    #[test]
    fn playlist_sidecar_uses_flat_metadata_only_and_never_resolves_audio() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join("sidecars")).unwrap();
        let binary = dir.path().join("sidecars").join(executable_name("yt-dlp"));
        fs::write(&binary, r##"#!/bin/sh
case " $* " in
  *" --flat-playlist --yes-playlist --playlist-end 10001 -- "*) ;;
  *) exit 1;;
esac
printf '%s' '{"title":"Fixture playlist","entries":[{"title":"Song","artist":"Artist","duration":180,"url":"https://www.bilibili.com/video/BVabc?p=1"}]}'
"##).unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        let client = YtDlpClient::new(SidecarPaths::new(
            dir.path().to_owned(),
            dir.path().to_owned(),
        ));
        let (name, rows) = client
            .playlist("https://www.bilibili.com/medialist/play/ml123")
            .unwrap();
        assert_eq!(name, "Fixture playlist");
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn parses_playlist_and_uses_fallback_artist_fields() {
        let json = r#"{
          "entries": [
            {"id":"a1","title":"First","uploader":"Artist","duration":61.25,"webpage_url":"https://music.youtube.com/watch?v=a1"},
            {"id":"a2","title":"Second","artist":"Singer","album":"Record","duration":null}
          ]
        }"#;
        let result = parse_candidates(json).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].artist.as_deref(), Some("Artist"));
        assert_eq!(result[0].duration_ms, Some(61_250));
        assert_eq!(result[1].album.as_deref(), Some("Record"));
    }

    #[test]
    fn parses_audio_only_format_and_rejects_invalid_stream_urls() {
        let json = r#"{
          "duration": 123.5,
          "requested_formats": [{
            "url": "https://cdn.example/audio?sig=temporary",
            "format_id": "251",
            "ext": "webm",
            "acodec": "opus"
          }]
        }"#;
        let stream = parse_audio_stream(json).unwrap();
        assert_eq!(stream.url, "https://cdn.example/audio?sig=temporary");
        assert_eq!(stream.format_id.as_deref(), Some("251"));
        assert_eq!(stream.extension.as_deref(), Some("webm"));
        assert_eq!(stream.audio_codec.as_deref(), Some("opus"));
        assert_eq!(stream.duration_ms, Some(123_500));

        assert!(matches!(
            parse_audio_stream(r#"{"url":"file:///etc/passwd"}"#),
            Err(YtDlpError::NoAudioStream)
        ));
        assert!(matches!(
            parse_audio_stream(r#"{"title":"no stream"}"#),
            Err(YtDlpError::NoAudioStream)
        ));
    }

    #[test]
    fn rejects_empty_query_invalid_limit_and_non_http_url() {
        let client = YtDlpClient::new(SidecarPaths::new("/missing".into(), "/missing".into()));
        assert!(matches!(
            client.search("  ", 5),
            Err(YtDlpError::EmptyQuery)
        ));
        assert!(matches!(
            client.search("song", 0),
            Err(YtDlpError::InvalidLimit)
        ));
        assert!(matches!(
            client.resolve("file:///tmp/song.mp3"),
            Err(YtDlpError::InvalidUrl)
        ));
        assert!(matches!(
            client.resolve("not a url"),
            Err(YtDlpError::InvalidUrl)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn process_output_is_bounded_and_timeout_is_enforced() {
        let dir = tempdir().unwrap();
        let script = dir.path().join("emit");
        let mut file = File::create(&script).unwrap();
        writeln!(file, "#!/bin/sh").unwrap();
        writeln!(file, "printf '1234567890'").unwrap();
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let result = run_process(&script, &[], Duration::from_secs(1), 4);
        assert!(matches!(result, Err(YtDlpError::OutputTooLarge)));

        let mut file = File::create(&script).unwrap();
        writeln!(file, "#!/bin/sh").unwrap();
        writeln!(file, "sleep 1").unwrap();
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(matches!(
            run_process(&script, &[], Duration::from_millis(10), 1024),
            Err(YtDlpError::Timeout)
        ));
    }

    #[test]
    fn sidecar_paths_prefer_user_updated_binary() {
        let dir = tempdir().unwrap();
        let app = dir.path().join("app");
        let resources = dir.path().join("resources");
        fs::create_dir_all(app.join("sidecars")).unwrap();
        fs::create_dir_all(resources.join("sidecars")).unwrap();
        File::create(app.join("sidecars").join(executable_name("yt-dlp"))).unwrap();
        File::create(resources.join("sidecars").join(executable_name("yt-dlp"))).unwrap();
        let paths = SidecarPaths::new(app.clone(), resources);
        assert_eq!(
            paths.binary().unwrap(),
            app.join("sidecars").join(executable_name("yt-dlp"))
        );
    }
    #[cfg(unix)]
    #[test]
    fn sidecar_receives_private_cookie_path_only_and_failure_is_redacted() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        let binaries = dir.path().join("sidecars");
        fs::create_dir(&binaries).unwrap();
        let script = binaries.join(executable_name("yt-dlp"));
        fs::write(
            &script,
            r#"#!/bin/sh
while [ "$#" -gt 0 ]; do
  if [ "$1" = "--cookies" ]; then
    shift
    test -f "$1" || exit 2
    test "$(stat -c '%a' "$1")" = "600" || exit 3
    cat "$1" >&2
    exit 1
  fi
  shift
done
exit 4
"#,
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let jar =
            crate::auth::ytm::cookie_file(&dir.path().join("auth"), "SID=synthetic-must-not-leak")
                .unwrap();
        let path = jar.path().to_owned();
        let client = YtDlpClient::new(SidecarPaths::new(dir.path().into(), dir.path().into()))
            .with_cookie_file(Some(jar));
        let error = client
            .resolve_audio("https://music.youtube.com/watch?v=synthetic")
            .unwrap_err()
            .to_string();
        assert!(error.contains("认证请求失败"));
        assert!(!error.contains("synthetic-must-not-leak"));
        drop(client);
        assert!(!path.exists());
        // A Bilibili request succeeds even if the unrelated YTM vault cannot
        // be read. No keyring is touched and no Cookie argument is supplied.
        fs::write(
            &script,
            "#!/bin/sh\nprintf '%s' '{\"id\":\"synthetic\",\"title\":\"Bilibili fixture\"}'\n",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("auth")).unwrap();
        fs::write(
            dir.path().join("auth/secrets.enc"),
            b"unreadable vault fixture",
        )
        .unwrap();
        let client = crate::commands::accounts::configured_sidecar(
            SidecarPaths::new(dir.path().into(), dir.path().into()),
            false,
        )
        .unwrap();
        assert_eq!(
            client
                .resolve("https://www.bilibili.com/video/synthetic")
                .unwrap()
                .title,
            "Bilibili fixture"
        );
    }
}
