# Melo Desktop — Agent Rules

Read `TASK.md`, `PROGRESS.md`, and `docs/RESEARCH.md` chapter 5 (especially 5.1–5.4) before starting work. Work through the P0 → P1 → P2 acceptance checklist in order; keep this file and `PROGRESS.md` current.

## Architecture boundaries

- One Tauri v2 Rust package (`src-tauri`), organized in modules; no multi-crate workspace.
- Frontend-to-backend communication belongs only in `src/lib/ipc.ts`. Components must not call `invoke` or `listen` directly. Attach monotonically increasing request IDs where stale async responses could overwrite newer state.
- Keep stores small. Playback state may contain track, queue, and low-frequency clock anchors; never put high-frequency playback position in React state.
- `glisse` imports are restricted to `src/components/glass/`. Keep the backdrop effect off scrolling content and virtual-list containers; only use it for small floating controls. Keep a solid/low-performance fallback and respect reduced-motion preferences.
- Keep long libraries virtualized with `@tanstack/react-virtual` and isolate scrolling content with CSS containment.
- Rust async commands validate/map data only; never hold a player-engine lock across an await. Dispatch engine work through its dedicated command channel/thread.
- Store SQLite migrations in `src-tauri/src/db/migrations/`; use bundled rusqlite, WAL, and foreign keys. Keep credentials out of SQLite and source control.
- Network TLS must use rustls; `openssl-sys` and FFmpeg/C++ dependencies are prohibited. Never commit credentials, cookies, tokens, or private user data.
- Do not copy source from GPL reference players. Project license is intentionally undecided; do not add a LICENSE without owner direction.

## Checks before committing

Run the checks relevant to your change, and report any unavailable environment dependency honestly:

```sh
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm build
pnpm test
```

For desktop changes also run `pnpm tauri dev` / `pnpm tauri build` where the host dependencies permit. Add tests for behavior, not merely snapshots. Keep Linux screenshot evidence under `docs/screenshots/`; mark tests requiring Windows, audio hardware, or live credentials as pending owner verification rather than claiming them complete.

Browser acceptance: run `pnpm build && pnpm test:e2e` after installing Playwright Chromium. Native Linux acceptance: `pnpm test:desktop` launches `pnpm tauri dev` on its own Xvfb/Openbox/D-Bus session with temporary app data; it needs xvfb, openbox, xdotool, x11-utils, and scrot. Never run this driver on an existing desktop display. Keep Rust build output out of the Vite file watcher.

## Acceptance checklist (research chapter 5.4)

Check an item only with recorded evidence in `PROGRESS.md`. Hardware/live-account checks remain pending owner verification; do not block subsequent implementation on those checks.

- [x] P0.1 Tauri 2, React/TypeScript/Vite, Tailwind 4 and glisse toolchain; glisse skill installed; pinned Rust audio/SQLite/rustls dependencies, no openssl-sys.
- [x] P0.2 Linux `pnpm tauri dev`: frameless drag region, floating glisse playback control, full research library schema initialized with WAL. Screenshot and pointer-driven native window evidence recorded. Legacy prototype V1 upgrades to schema 2 without losing tracks.
- [ ] P0.3 Bundled yt-dlp + JS runtime: search/resolve YTM WebM Opus, Bilibili DASH and local FLAC/MP3; native decode, play/pause/switch/seek without Opus panic. Audio hardware/live sources pending.
- [ ] P0.4 Windows release/CI NSIS installer, actual Windows 10/11 installation/startup/WASAPI playback. CI artifact exists; owner verification pending.
- [ ] P1.1 Envelope credential vault: keyring 32-byte key + AES-256-GCM file; >4,000-byte Windows Cookie restart round-trip. Implementation and native Linux/Windows CI tests passed (10,522-byte Cookie); Windows 10/11 owner verification pending.
- [ ] P1.2 Independent YTM WebView login/manual Cookie fallback; Spotify BYOK PKCE loopback login and saved tracks/playlist ISRC sync. Implementation and isolated automated tests added; live accounts and Windows login pending owner verification.
- [ ] P1.3 Spotify/YTM/Bilibili/CSV/M3U playlist import; persistent browsing, conservative lazy matching, background fill and source fallback implemented and tested. Local/native import evidence recorded; live playlist access and remote timing pending owner verification.
- [ ] P1.4 ListenBrainz lookup/radio; optional Last.fm/LLM interfaces; tested cooldown/skip penalties, 70/30 queues and artist spacing. Implementation, deterministic tests and native 21/9 queue/playback-history evidence recorded; live accounts and Windows owner verification pending.
- [x] P1.5 Full JSON/CSV/M3U8 export/import and SQLite restore of playlists, likes, bans and history; exclude credentials/audio. All 11 schema-4 metadata tables matched exactly after deleting SQLite and restarting the real Linux app; Rust/browser/native evidence recorded.
- [x] P2.1 Pin/reorder Speed Dial, HCT palette worker, 2,000-track virtualized scrolling, layered effects and glass/solid appearance. Linux/browser evidence recorded; Windows hardware performance pending owner verification.
- [x] P2.2 Local → TTML/YRC → LRCLIB → YTM lyrics and independent rAF word clock. Rust/provider fixtures, React Profiler, Chromium and native Linux evidence recorded; live provider coverage/Windows remain owner verification.
- [ ] P2.3 souvlaki SMTC/MPRIS metadata, position and local PNG artwork implemented; isolated Linux MPRIS acceptance and Windows build evidence in PROGRESS.md. Windows lock screen/SMTC, Snap Layout/multiple DPI remain owner verification.
- [ ] P2.4 ReplayGain/EBU R128, bounded local predecode gapless and rubato implemented; Linux automated evidence in PROGRESS.md. Remaining: rustypipe/BotGuard with yt-dlp fallback; OpenSubsonic/HTTP/plugin providers and private GitHub/WebDAV metadata sync.

## Priority owner feedback (TASK.md, 2026-12-07 02:24)

- [x] 10:28 clean visual pass: near-black/white canvas, small corner HCT glow, vivid original SVG covers without tile/cover overlays, clear small floating glass and neutral high-contrast text. Color theme persists independently of glass/solid in Appearance. Evidence: `docs/screenshots/clean-*.png`; details and checks in PROGRESS.md. Keep full-page artwork fog and translucent content panels removed.
- [x] Liquid glass pass: actual Glisse SVG refraction/dispersion and rim on the playback capsule, top controls, selected navigation and tile hover; frosted queue/appearance dialogs, original cover artwork atmosphere, solid/reduced-effects fallback. Chromium evidence is `docs/screenshots/glass-*.png`; Linux WebKitGTK remains a frosted fallback. See PROGRESS.md for verification and remaining P0.3/P2 work.
- `pnpm test:audio` uses a private PulseAudio server/socket and records its null sink; it never attaches to an existing desktop audio server. CI needs `pulseaudio` and `pulseaudio-utils`. Ordinary `cargo test` deliberately ignores the hardware-opening integration test; the audio driver runs it explicitly.
- Playback events carry the initiating load request ID (including later Playing/Position/Error events). Preserve this session tag and keep the independent DOM playback clock outside React renders.
- P1.1 vault implementation lives in `src-tauri/src/auth/vault.rs`; keyring holds only the 32-byte key, never provider payloads. Keep plaintext reads backend-only, perform vault operations in blocking workers, and preserve encrypted files on keyring/authentication errors. `pnpm test:vault` owns an isolated D-Bus/GNOME keyring; Windows CI uses uniquely named disposable entries. Windows 10/11 owner verification remains pending.

- P1.2 accounts use `auth/session.rs` provider slots: serialize login/sync/remove and preserve cancellation generations. YTM's incognito remote WebView must never receive the main window capability or injected credential-reading JS. Native cookies may include HttpOnly; keep values backend-only and retain YouTube domain/path scope. Cookie inputs clear immediately after submission. Only YouTube requests may read the YTM vault; other providers must work independently of its keyring/errors.
- Spotify uses BYOK Client ID, S256 PKCE and an exact IPv4 loopback redirect. Never add a client secret or send token payloads over IPC. Keep pagination on the fixed API origin, reject redirects/cycles, and fetch a full snapshot before the SQLite transaction. `external_track_ids` holds metadata IDs separately from playable `track_sources`; preserve likes/bans/history on resync and sign-out.
- Finish `pnpm build` before Rust checks that embed `dist`; do not rebuild/clean `dist` concurrently with `tauri::generate_context!()`.

- P1.3 imports and provider matching live in `sources/import.rs`, `sources/matcher.rs`, `sources/provider.rs` and `db/library.rs`. Persist canonical video page identities only; never signed CDN URLs or URL credentials. Preserve exact Bilibili part (`p`) and deduplicate logical tracks without merging conflicting ISRCs. Metadata imports are atomic; only new logical tracks seed bounded artist affinity.
- Library playback retries failed resolution/download/decode sources with bounded exclusions and source health counts. Preserve the initiating engine load ID, pause intent during fallback, and discard stale resolution/events; output-device errors after Ready must not trigger a network retry storm. Background matching is opt-in, uses a cancellable single slot and a pause between tracks, and defers the next track while foreground resolution runs. Unknown durations and version mismatches must not auto-bind.
- `pnpm test:desktop` also exercises a real GTK CSV chooser with synthetic data, then asserts SQLite playlist order, ISRC and affinity. Keep its `--no-watch` launch deterministic and run it only on its dedicated Xvfb display.

- P1.4 recommendation orchestration is in `recs/service.rs`, providers in `recs/listenbrainz.rs` / `lastfm.rs` / `llm_dj.rs`, and transactional feedback/exposure in `db/recs.rs` (schema 4). Offline generation must not read the vault. User Tokens / BYOK keys remain backend-only after submission; no automatic paid-model calls or static Last.fm response archive.
- `recs/history.rs` owns a separate history channel/thread. Register the library context before dispatching the initiating engine load; preserve the load ID across fallback and events. Count only Playing intervals, never position jumps or paused time. Durable `playing` checkpoints update the same session row; final feedback applies penalties exactly once. An interrupted checkpoint is not a completion/manual skip. Exposure must revalidate cooldown/ban state and commit atomically; never relax 70/30 or artist spacing to fill a shortage.
- `pnpm test:desktop` now also owns a private PulseAudio socket/null sink for synthetic recommendation playback/skip history. It never attaches to existing display/audio services. Ordinary cargo tests still skip hardware/keyring helpers; fixture/provider tests do not establish live-account acceptance.

- Preserve explicit upgrade conversion for existing JSON backup versions whenever a later database migration changes exported columns; do not silently truncate or coerce historical data.
- P1.5 portability lives in `db/portability.rs` and thin blocking-worker commands in `commands/import_export.rs`. Complete JSON v1/schema 4 has an explicit table/column allowlist; never enumerate the vault/audio/artwork files. Preserve session IDs, interrupted checkpoints, negative affinity and canonical source identities.
- JSON restore is staged only after temporary-SQLite validation, a count preview and SHA-256 recheck. Apply only at next startup under the exclusive `library.lock`, before any engine/history/background tasks exist; keep a pre-restore JSON safety copy and replace metadata in one transaction. Never restore underneath running writers or apply imported historical feedback again.
- CSV/M3U8 export the selected list in order with positive likes and optional durable source references; importing them must not clear existing likes/bans/history. Metadata-only M3U8 entries use EXTINF plus bounded Melo comments; never invent playable URLs. Keep full-history recovery in JSON and keep save/open IPC in `ipc.ts`.

- P2.1 Speed Dial uses the existing playlists.is_pinned/pin_order fields and atomic library_set_pinned; keep JSON schema-4 restore compatibility. Home reads playlist summaries only. Preserve keyboard sorting and stale-response guards.
- HCT quantization/theme generation lives in palette.worker.ts, with cancellation, bounded cache and neutral/artwork fallback in useArtworkPalette.ts. Do not move color analysis onto the React/UI thread. Keep Glisse token changes within the glass wrappers/styles.
- useScrollingEffects.ts changes DOM only: temporarily frost small floating controls and pause atmosphere during scrolling, then restore SVG optics after at least 180 ms and three idle frames. Never attach backdrop effects to the library/list. Keep paused playback rAF free of redundant DOM writes.
- Use useLanguage/translations for new UI and accessible labels. Preserve user music metadata and raw backend/provider diagnostics. Browser scroll metrics describe their actual host; never claim stable hardware FPS from headless results.

- P2.2 lyrics live in `lyrics/parse.rs`, `lyrics/providers.rs`, `lyrics/mod.rs` and `components/lyrics/`. Keep parser/HTTP/tag/SQLite work in blocking workers, outside the player engine. Preserve schema-4 lyrics_cache and JSON v1 compatibility. Local sidecars/tags override cached remote lyrics; ordinary page visits are offline, remote lookup requires the explicit action.
- Remote lyrics use one lookup slot, a 3-second request interval and a bounded 10-minute negative cache. Never scrape BetterLyrics uncached upstream or embed an API key. Verify metadata/version/duration before TTML/YRC/LRCLIB binding; only YTM's final tier may open the YTM vault, and only scoped YouTube cookies may reach the two fixed YouTube endpoints. Keep redirects disabled and lyrics as text, with bounded responses/XML/timeline sizes.
- The lyric renderer reads the existing low-frequency anchor from an independent rAF, binary-searches lines and writes DOM word progress/scroll transforms. Never store the word clock in React state or put backdrop effects on the lyric viewport. Preserve pause/seek/backwards-seek/empty/plain lyrics, reduced-motion behavior, stale identity guards and zero-update React Profiler tests. Test lyrics are original synthetic fixtures, not archived provider text.

- P2.3 media integration lives in `media/mod.rs` and `media/artwork.rs`. Media and artwork own separate workers; no OS/image/HTTP work holds the engine lock. Register Begin before dispatch, retain initiating load IDs on metadata and events, and reject stale OS controls in the frontend. Stop rejects delayed Ready while preserving OS Play restart. Playback positions remain low frequency; lyric/rAF clocks stay outside React state.
- Only local PNG file references reach souvlaki. Prefer local sidecars/tags, validate cache paths and raster limits; remote thumbnails use fixed HTTPS platform suffixes, no redirects, no vault/cookies and bounded time/bytes. Missing artwork uses the app icon. Keep schema-4/JSON-v1 compatibility and never add artwork bytes to backups.
- Windows-only decoration 3.0.5 starts with a hidden native frame, activates on main frontend mount and restores/reveals on failure; keep the startup watchdog and measured DPI clearance. YTM login must not receive `decoration:default`. The vendored MIT implementation's sole manifest patch is documented in `src-tauri/vendor/PATCHES.md`; Linux retains existing controls. Windows lock screen, Snap hover and mixed DPI remain owner verification, not cross-compile acceptance.

- The engine consumed-position floor may reset only on explicit Seek/Load/Stop; backend latency re-estimation around Pause must not rewind the published clock. Preserve the deterministic regression and native MPRIS pause-after-progress assertion.

- P2.4 DSP lives in `audio/dsp.rs`: tag/EBU R128 analysis stays on loading workers; rubato sinc buffers stay bounded on the engine worker, never the CPAL callback. Keep latency compensation, exact output frame counts, mono/stereo handling, finite-gain bounds and peak headroom. Normalization preference is separate from appearance and high-frequency clocks.
- Local gapless speculation owns one cancellable next-track slot (128 MiB PCM limit); never read the vault or match/download remote tracks speculatively. Fence delayed queue IPC by request ID and load identity. Queue edits must remove already-queued speculative PCM; Pause must preserve intent, and Seek/Stop/Load invalidate speculation. A new gapless load identity resets its clock; the existing identity's consumed-position floor must still never rewind.
- Automatic Transition must finish the previous history session before Begin/Ready/Playing for the new load, and register its media context before forwarding events. No frontend stop/reload on a validated transition. Preserve the real private-null-sink zero-silence probe and natural native MPRIS/history auto-advance assertions. WebM DiscardPadding and Windows physical listening are not covered by same-rate WAV continuity evidence.

- CPAL must request a supported bounded callback period; PulseAudio's unspecified default can exceed the application queue by seconds. Keep at least two callback periods in the bounded queue, propagate callback invalidation as a tagged engine error, and preserve the native unrecorded 45-second completion timing check (the monitor recorder can otherwise hide this bug).

- Before the remaining P2.4 extractor work, read the dependency findings in PROGRESS.md: rustypipe 0.11.4 is GPL-3.0, and rustypipe-botguard 0.1.2 directly embeds deno_core/V8 plus default reqwest TLS. Do not blindly add either to the app's Cargo graph. Preserve the no-C++/no-openssl-sys and undecided-license boundaries; investigate an original Rust protocol adapter with the existing approved Deno/yt-dlp sidecar boundary instead of copying GPL implementation source.
