use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempDir};
use zeroize::Zeroizing;

/// Accept a Cookie request header or an exported Netscape cookie jar. Only
/// YouTube domains may reach the sidecar, and no values are put in argv.
pub fn normalize_cookie(input: &str) -> Result<Zeroizing<String>, String> {
    if input.len() > 512 * 1024 || input.trim().is_empty() {
        return Err("Cookie 为空或超过 512 KiB".into());
    }
    let mut rows = Vec::new();
    if input.lines().any(|line| line.split('\t').count() == 7) {
        for line in input.lines() {
            let http_only = line.starts_with("#HttpOnly_");
            let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let parts: Vec<_> = line.split('\t').collect();
            if parts.len() != 7
                || !youtube_domain(parts[0])
                || !valid_name(parts[5])
                || parts[6].chars().any(char::is_control)
                || !["TRUE", "FALSE"].contains(&parts[1])
                || !["TRUE", "FALSE"].contains(&parts[3])
                || !parts[2].starts_with('/')
                || parts[4].parse::<u64>().is_err()
            {
                return Err("Cookie 文件包含不支持的域或格式".into());
            }
            rows.push(format!(
                "{}{line}",
                if http_only { "#HttpOnly_" } else { "" }
            ));
        }
    } else {
        let header = input
            .trim()
            .strip_prefix("Cookie:")
            .unwrap_or(input.trim())
            .trim();
        if header.chars().any(char::is_control) {
            return Err("Cookie 请求头不能包含换行".into());
        }
        for pair in header.split(';') {
            let (name, value) = pair
                .trim()
                .split_once('=')
                .ok_or("Cookie 格式应为 name=value")?;
            if !valid_name(name) || value.is_empty() {
                return Err("Cookie 名称或值无效".into());
            }
            rows.push(format!(".youtube.com\tTRUE\t/\tTRUE\t0\t{name}\t{value}"));
        }
    }
    if rows.is_empty() {
        return Err("没有可用的 YouTube Cookie".into());
    }
    Ok(Zeroizing::new(format!(
        "# Netscape HTTP Cookie File\n{}\n",
        rows.join("\n")
    )))
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
}
pub fn youtube_domain(domain: &str) -> bool {
    let domain = domain.trim_start_matches('.');
    domain == "youtube.com" || domain.ends_with(".youtube.com")
}
/// Non-YouTube providers must remain usable without unlocking this vault.
pub fn uses_cookie(url: &str) -> bool {
    url::Url::parse(url).ok().is_some_and(|url| {
        matches!(url.scheme(), "https" | "http")
            && url
                .host_str()
                .is_some_and(|host| youtube_domain(host) || host == "youtu.be")
    })
}
pub fn login_navigation(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(|host| {
            youtube_domain(host) || host == "accounts.google.com" || host == "consent.google.com"
        })
}

/// Preserve native cookie scope, path, secure flag and expiry. HttpOnly
/// cookies are available here because this uses the native cookie API.
pub fn native_cookie_jar(
    cookies: &[tauri::webview::Cookie<'_>],
) -> Result<Zeroizing<String>, String> {
    let mut jar = Zeroizing::new(String::from("# Netscape HTTP Cookie File\n"));
    for cookie in cookies {
        let domain = cookie.domain().unwrap_or("music.youtube.com");
        // cookie::Cookie strips the leading dot. A youtube.com cookie returned
        // for music.youtube.com necessarily covers subdomains; reconstruct it.
        // Exact-host cookies stay conservatively scoped to the queried host.
        let domain = if domain == "youtube.com" {
            ".youtube.com"
        } else {
            domain
        };
        if !youtube_domain(domain) {
            continue;
        }
        let expiry = cookie
            .expires_datetime()
            .map(|time| time.unix_timestamp().max(0))
            .unwrap_or(0);
        use std::fmt::Write;
        writeln!(
            jar,
            "{}{}\t{}\t{}\t{}\t{}\t{}\t{}",
            if cookie.http_only() == Some(true) {
                "#HttpOnly_"
            } else {
                ""
            },
            domain,
            if domain.starts_with('.') {
                "TRUE"
            } else {
                "FALSE"
            },
            cookie.path().unwrap_or("/"),
            if cookie.secure() == Some(true) {
                "TRUE"
            } else {
                "FALSE"
            },
            expiry,
            cookie.name(),
            cookie.value()
        )
        .map_err(|_| "无法读取 Cookie")?;
    }
    normalize_cookie(&jar)
}

/// Each plaintext jar has its own leased private directory. Cleanup skips
/// active calls in other Melo processes and reclaims jars after a process crash.
pub struct CookieFile {
    file: NamedTempFile,
    _lease: File,
    _directory: TempDir,
}
impl CookieFile {
    pub fn path(&self) -> &Path {
        self.file.path()
    }
}
fn private_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
fn cleanup_lock(directory: &Path) -> std::io::Result<File> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(directory)?;
    let lock = private_file(&directory.join("cleanup.lock"))?;
    fs2::FileExt::lock_exclusive(&lock)?;
    Ok(lock)
}
fn sweep(directory: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with("ytm-") || !entry.file_type()?.is_dir()
        {
            continue;
        }
        let lease_path = entry.path().join("lease.lock");
        let lease = match OpenOptions::new().read(true).write(true).open(lease_path) {
            Ok(file) => file,
            Err(_) => continue,
        };
        if fs2::FileExt::try_lock_exclusive(&lease).is_ok() {
            drop(lease);
            std::fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}
pub fn cleanup_abandoned(directory: PathBuf) -> Result<(), String> {
    // Avoid creating credential directories merely by launching the app.
    if !directory.exists() {
        return Ok(());
    }
    let _lock = cleanup_lock(&directory).map_err(|_| "无法清理临时 Cookie")?;
    sweep(&directory).map_err(|_| "无法清理临时 Cookie".into())
}
pub fn cookie_file(directory: &Path, cookie: &str) -> Result<CookieFile, String> {
    let normalized = normalize_cookie(cookie)?;
    let _lock = cleanup_lock(directory).map_err(|_| "无法创建临时凭据目录")?;
    sweep(directory).map_err(|_| "无法清理上次的临时凭据")?;
    let private_dir = tempfile::Builder::new()
        .prefix("ytm-")
        .tempdir_in(directory)
        .map_err(|_| "无法创建临时凭据目录")?;
    let lease =
        private_file(&private_dir.path().join("lease.lock")).map_err(|_| "无法创建临时凭据锁")?;
    fs2::FileExt::lock_exclusive(&lease).map_err(|_| "无法锁定临时凭据")?;
    let mut file = NamedTempFile::new_in(private_dir.path()).map_err(|_| "无法创建临时凭据文件")?;
    file.write_all(normalized.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|_| "无法写入临时凭据文件")?;
    Ok(CookieFile {
        file,
        _lease: lease,
        _directory: private_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cookie_input_is_scoped_and_rejects_injection() {
        let jar = normalize_cookie("Cookie: SAPISID=synthetic=a; SID=test").unwrap();
        assert!(jar.contains(".youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tsynthetic=a"));
        assert_eq!(*normalize_cookie(&jar).unwrap(), *jar);
        for bad in [
            "SID=x\r\nAuthorization: x",
            ".evil.com\tTRUE\t/\tTRUE\t0\tSID\tx",
            "bad name=x",
            "",
            "SID=",
        ] {
            assert!(normalize_cookie(bad).is_err());
        }
        assert!(!login_navigation(
            &"https://youtube.com.evil.test".parse().unwrap()
        ));
        assert!(!login_navigation(
            &"http://music.youtube.com".parse().unwrap()
        ));
        assert!(login_navigation(
            &"https://accounts.google.com/ServiceLogin".parse().unwrap()
        ));
        assert!(uses_cookie("https://music.youtube.com/watch?v=synthetic"));
        assert!(uses_cookie("https://youtu.be/synthetic"));
        assert!(!uses_cookie("https://www.bilibili.com/video/synthetic"));
        assert!(!uses_cookie(
            "https://youtube.com.evil.test/watch?v=synthetic"
        ));
        assert!(!uses_cookie("file:///youtube.com"));
    }
    #[test]
    fn temporary_cookie_removed_on_failure_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let path;
        {
            let file = cookie_file(dir.path(), "SID=synthetic").unwrap();
            path = file.path().to_owned();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    file.file.as_file().metadata().unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
        }
        assert!(!path.exists());
    }
    #[test]
    fn native_cookie_export_preserves_scope_httponly_and_secure() {
        let cookies = [
            tauri::webview::Cookie::build(("SAPISID", "synthetic"))
                .domain(".youtube.com")
                .path("/")
                .secure(true)
                .http_only(true)
                .build(),
            tauri::webview::Cookie::build(("HOSTONLY", "synthetic"))
                .path("/music")
                .build(),
            tauri::webview::Cookie::build(("FOREIGN", "excluded"))
                .domain("accounts.google.com")
                .build(),
        ];
        let jar = native_cookie_jar(&cookies).unwrap();
        assert!(jar.contains("#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\tsynthetic"));
        assert!(jar.contains("music.youtube.com\tFALSE\t/music\tFALSE\t0\tHOSTONLY\tsynthetic"));
        assert!(!jar.contains("FOREIGN"));
    }
    #[test]
    fn cleanup_reclaims_abandoned_jars_but_preserves_active_calls() {
        let dir = tempfile::tempdir().unwrap();
        let active = cookie_file(dir.path(), "SID=synthetic").unwrap();
        let abandoned = dir.path().join("ytm-abandoned");
        std::fs::create_dir(&abandoned).unwrap();
        drop(private_file(&abandoned.join("lease.lock")).unwrap());
        std::fs::write(abandoned.join("cookies"), "synthetic stale cookie").unwrap();
        cleanup_abandoned(dir.path().to_owned()).unwrap();
        assert!(!abandoned.exists());
        assert!(active.path().exists());
        let second = cookie_file(dir.path(), "SID=second").unwrap();
        assert!(active.path().exists());
        assert!(second.path().exists());
    }
}
