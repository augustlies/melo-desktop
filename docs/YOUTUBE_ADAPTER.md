# YouTube Music adapter / YouTube Music 解析

Melo 的搜索、视频页元数据和曲库 YTM 音源解析先走原创 Rust Innertube HTTP 路径，失败后才启动已打包的 yt-dlp 和独立 Deno。曲库匹配仍检查标题、艺人、版本与时长，不因原生搜索返回结果就自动绑定。歌单导入仍使用 yt-dlp 的 flat-playlist 路径。

Search, video-page metadata and library YTM resolution first use an original Rust Innertube HTTP adapter, then fall back to bundled yt-dlp and external Deno. Title, artist, version and duration checks still apply to library matching. Playlist imports continue to use flat-playlist metadata extraction.

## Native path

- Only anonymous requests to `https://music.youtube.com/` and its fixed `youtubei/v1/search` / `player` endpoints. No vault, cookies, authorization, API keys or visitor identifiers. No redirects.
- The homepage supplies `INNERTUBE_CLIENT_VERSION`; JSON is parsed without executing scripts. Only the bounded version string is cached in memory for one hour. HTTP 400/403 invalidates it for the next operation. Browser session/tracking configuration is discarded.
- Songs-only search returns at most 20 canonical page identities, deduplicated in server order, with artist/album/duration metadata when available. Unknown duration remains unknown. No continuation or per-result network request.
- The player must return `OK`, echo the requested video ID and describe a non-live track. Direct adaptive audio prefers default Opus, then AAC; explicit surround/DRM formats are skipped because the native path supports mono/stereo. Only credential-free HTTPS `*.googlevideo.com/videoplayback` URLs are accepted; signed CDN addresses remain temporary and never enter SQLite/backups.
- Cipher-only formats and URLs containing `n` require the sidecar. The adapter never strips or invents challenge parameters, and skips alternate dubbed tracks. SABR-only responses, login requirements, unexpected response shapes and HTTP failures also fall back once.
- Each HTTP request has a 3-second connection / 8-second total timeout and 2 MiB body limit. A cold operation can need homepage + API requests before the existing 30-second sidecar timeout. All work stays in blocking workers; IPC request IDs, playback load IDs and source exclusions are unchanged. Superseded foreground work can finish its bounded request, but cannot overwrite the new playback session.
- Resolved audio is handed to the native engine as a seekable `stream-download` temporary source with a 512 MiB compressed-byte ceiling, on-demand reads without a prefetch barrier, and a total 30-second load deadline starting before the first headers. Initial, Range and reconnect requests all observe generation cancellation; querying the local reader position never starts HTTP. Symphonia reads packets from that source without first materializing a full compressed-byte vector; decoded PCM remains independently capped at 512 MiB. The WebM DiscardPadding metadata pass still runs before decode and may scan headers through the full container, so this removes the duplicate whole-track byte buffer but does not promise instant WebM Ready on high-latency sources.

## Challenge boundary and limits

The official bundled yt-dlp executable includes its own EJS solver and receives the explicit bundled Deno path. Cookie-enabled fallback retains the existing private temporary-jar and redacted-error handling. Other providers never open the YTM vault. This keeps external JS execution out of Rust's dependency graph; `rustypipe` (GPL), `deno_core`, embedded V8, OpenSSL and FFmpeg are not added.

**This is not an original BotGuard/PO-token generator.** yt-dlp's EJS signature/`n` handling does not by itself establish PO-token availability. Live playback can still require a supported account/session or a future separately implemented integrity helper. Native direct-URL fixture tests prove format selection and fallback, not current upstream audio availability. P0.3/P2.4 live playback and Windows physical audio remain pending owner verification.

独立 BotGuard/PO-token 生成器仍待实现；Deno/EJS 签名求解不等于已经拿到 PO token。原生匿名搜索成功也不能代替真实音频下载、账号、Windows 或物理耳听验收。

## Verification

`cargo test --manifest-path src-tauri/Cargo.toml sources::youtube` uses original synthetic JSON and private loopback HTTP fixtures. It covers anonymous request bodies, version cache/expiry, metadata identity, missing durations, duplicate rows, audio selection, challenge fallback, malformed/oversized/redirect/429 responses, bounded slow requests, and an actual synthetic sidecar process receiving the external Deno argument on Unix. Ordinary tests do not contact YouTube or an OS keyring.

An optional anonymous live probe prints counts/timings and player availability only; it never archives provider payloads, credentials or signed URLs:

```sh
MELO_YTM_LIVE_PROBE=1 cargo test --manifest-path src-tauri/Cargo.toml \
  sources::youtube::tests::live_anonymous_probe -- --ignored --exact --nocapture
```

The probe does not download/play audio or assert a successful BotGuard challenge. Recorded results and pending work belong in `PROGRESS.md`.

Since 0.1.21 the metadata pass uses at most 64 KiB lookahead and retains nearby payload skips inside that window. Large elements still seek; non-WebM probing reads only four bytes. The MIT stream-download dependency has a documented first-post-Range-chunk wakeup patch (see `src-tauri/vendor/PATCHES.md`).

Since 0.1.22 the compressed-byte ceiling is enforced before temporary-storage writes, including sparse Range writes and unknown-length/chunked responses. A resource exactly at the ceiling remains valid; confirming its EOF still observes the original load generation and deadline. Deterministic transport tests inject a 64-byte ceiling instead of allocating 512 MiB; these establish boundary behavior, not live-provider acceptance.

Since 0.1.23 the progressive source opts into deferred gap downloads: after a seekable known-length response ends, skipped ranges wait for explicit reader demand instead of automatically backfilling from the first hole. Reads spanning short responses continue until satisfied, cached reads/EOF stay local, and parked tasks still stop on cancellation, deadline or drop. The setting defaults off for other users of the vendored dependency; unknown-length/non-seekable streams retain their previous behavior. An original 8 MiB Void WebM fixture measures scan/idle/decode requests and verifies 12,000 PCM frames against the original; this does not establish live-provider or hardware readiness.

Since 0.1.24 progressive-load cancellation/deadline monitors use the shared Tokio runtime instead of a dedicated OS thread per source. Drop cancels HTTP and downloader tokens and aborts the monitor without joining a thread. Completed downloads release monitors while cached reads retain their fences. An isolated 256-load HTTP stress test checks actual socket closure, private temporary-cache removal and owner release; Linux also checks bounded OS thread growth. This is synthetic resource-lifetime evidence, not a live-provider timing guarantee.
