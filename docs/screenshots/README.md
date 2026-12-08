# UI evidence / 验收截图

- `v2-search-history-dark.png` / `v2-search-history-light-solid.png`: Chromium with explicitly simulated IPC and original search metadata. Chinese dark glass and 900×600 English light/solid/reduced motion; local recent terms, keyboard replay, removal/clear/opt-out across reload, pending-result isolation and empty/error/retry states are covered. No live provider or audio acceptance.
- `v2-search-history-native-ci.png`: downloaded and visually inspected artifact from successful CI 47837126969, same production commit as signed v0.1.10. History-off copy, real checkbox and paused transport are visible; its JSON confirms local keyboard opt-out/opt-in without a submitted live query.
- `v2-search-history-native.png` / `.json`: real Linux Tauri/WebKitGTK on the driver's private Xvfb/D-Bus/PulseAudio. Keyboard opt-out/opt-in persisted to disposable WebKit storage without submitting the typed query; playback stayed paused. Linux frost fallback; this does not establish remote search or Windows behavior.
- `v2-keyboard-dark.png`, `v2-keyboard-light-solid.png`: Chromium preview, real keyboard events and bilingual help in dark glass / 900×600 light solid with reduced motion. Tests cover seek and volume repeats, queue/lyrics/search focus, native focused buttons/sliders, IME, dialogs, Escape focus restoration and persistent opt-out. These are UI behavior evidence, not native audio. Compact help scrolls to all rows and the opt-out.
- `v2-keyboard-native.png` / `v2-keyboard-native.json`: real Tauri/WebKitGTK in the driver’s private Xvfb/D-Bus/PulseAudio session with synthetic local audio; X11 keys are checked against MPRIS and isolated WebKit preferences. No injected IPC or live credentials; Windows focused-window behavior and physical listening remain owner verification.

- `v2-memory-restored.png`, `v2-memory-queue.png`: Chromium with explicitly simulated IPC and original metadata. A reload restores the selection paused at 12 seconds, offline seeking changes the target, and explicit Play resolves then seeks before Play; the queue retains order. `v2-memory-light-solid.png` shows the remembered-state opt-out in English at 900×600 with reduced motion and a centered solid dialog. These are UI/IPC contract evidence, not audio or provider playback.
- `v2-memory-native-restored.png`, `v2-memory-native-resumed.png` / `v2-memory-native.json`: the real Linux driver restarts Tauri using its private Xvfb/D-Bus/PulseAudio and synthetic local music. It checks the same 30-track queue / 12-second checkpoint, paused startup with no new history, then actual CPAL/MPRIS resume and a fresh listening duration that excludes the restored offset. Windows installation/listening remain owner verification.

- `v2-volume-dark.png`, `v2-volume-light.png`: Chromium browser preview of the real controlled Glisse sliders, shared capsule/settings state, percentage, Chinese/English labels and saved volume/mute. `v2-volume-compact-solid.png` checks all player buttons/sliders stay inside the capsule at 900×600 with reduced motion and solid controls. These screenshots do not play audio.
- `v2-volume-native.png`: real Tauri/WebKitGTK in the desktop driver's private Xvfb/D-Bus/PulseAudio session. Pointer opening and keyboard slider/mute changes save 42% / muted in that temporary WebKit origin's local storage; the native restart/11-table restore regression checks persistence. `v2-volume-audio.json` is separate recorded production CPAL output from an original +0.4 DC probe: 50% → 25% → mute → level change while muted → unmute 50% → 100%, with stereo equality, bounded ramps, no initial unity-volume leak and unchanged load identity. It does not establish Windows hardware/physical listening acceptance.

- `v2-search-fixture.png`: Chromium search UI with original synthetic metadata supplied by simulated IPC, matching the new native adapter's existing response contract. The browser test checks album/duration rendering, an unknown duration, retained results after a fallback error, successful retry, monotonically increasing search request IDs and no audio resolution on search. It does not run Rust, access an account or establish live audio playback. The separately executed real anonymous Rust search result is recorded in [ytm-native-linux.json](../verification/ytm-native-linux.json).

- `clean-home.png`, `clean-home-light.png`: current clean dark/white canvas, vivid original vector artwork, uncovered tiles and a small HCT corner glow. `clean-player-detail.png` shows the actual Chromium SVG lens over content. Visual comparison used Melo's reference home/player images outside this repository; none of their artwork or code was copied.
- `clean-home-solid.png`, `clean-home-light-solid.png`: independent persisted color theme with glass unmounted. `clean-appearance-light.png`, `clean-queue.png`: real Chromium dialogs. `clean-library[-light].png`, `clean-accounts[-light].png`: semantic text and surface colors in both themes; browser native/account actions remain disabled.
- `clean-home-native.png`, `clean-speed-dial-native.png`: actual Tauri/WebKitGTK in the driver's private Xvfb/Openbox/D-Bus/PulseAudio session, before/after synthetic playlist import and real persistent pin sorting. Linux remains the frost fallback, not Chromium refraction. The complete native regression also checks playback and 11-table restore.

- `p0-home-glass.png`: 1280×820 Chromium production preview, default glass playback control.
- `p0-home-solid.png`: the same preview with the persisted solid appearance; glass effects are unmounted and the playback button remains keyboard accessible.
- `p0-native-linux.png`: actual Linux Tauri/WebKitGTK window captured by scrot after pointer-driven drag, maximize/restore and minimize/restore checks in an isolated Xvfb/Openbox/D-Bus session.

- `glass-home.png`, `glass-player-detail.png`: actual Chromium Glisse refraction, RGB dispersion, bright rim and transparent capsule over scrolling content; the first tile is hovered.
- `glass-queue.png`, `glass-appearance.png`: frosted native-dialog overlays; Escape/focus return and appearance switching are exercised by Playwright.
- `glass-solid.png`: effects unmounted, including native solid dialog fallback; no SVG backdrop refraction.
- `glass-library.png`, `glass-search.png`: connected library/search views in browser preview. Search/live playback are enabled in the desktop application.

Run `pnpm build && pnpm test:e2e` to refresh browser evidence and `pnpm test:desktop` to refresh native evidence. These images use original SVG illustrations and demo metadata. They demonstrate the UI, not live-provider access or physical audio output. CPAL output has separate recorded-null-sink evidence from `pnpm test:audio` in PROGRESS.md.

玻璃版实际使用 Glisse 的 SVG 位移折射与色散，不对滚动容器挂 backdrop；纯色版卸载效果。Linux WebKitGTK 为磨砂降级，不能据其截图声称已验证 Chromium 折射。参考 Melo 截图仅用于视觉对比，没有复制 GPL 源码或专辑素材。封面为本仓库原创 SVG 插画；歌词证据见下方，歌词内容均为原创测试短句。

- `p1-library.png`: browser preview of the library import routes; native actions are disabled.
- `p1-import-fixture.png`: Chromium interaction with an explicitly simulated IPC backend and synthetic metadata. This is UI evidence, not actual SQLite/native/provider proof.
- `p1-library-empty-native.png`, `p1-library-native.png`: actual isolated Linux WebKitGTK library before/after the real GTK file chooser imports a temporary synthetic CSV. The driver checks ordered playlist members, ISRC, duration and cold-start affinity in the real SQLite database.

- `p1-recommendations-preview.png`: Chromium preview of recommendation controls and optional DJ JSON handoff; native/network actions disabled.
- `p1-recommendations-fixture.png`: explicitly simulated IPC queue after a ban, showing immediate removal and the request origin passed into playback. It is not live-provider or native-audio proof.
- `p1-recommendations-native.png`, `p1-recommendations-playing-native.png`: actual isolated WebKitGTK window with synthetic metadata seeded into the temporary database. The real homepage command generates 30 exposures (21 safe / 9 explore); real CPAL playback and pointer-driven skip persist elapsed playing time, origin and penalty in SQLite, using this driver's private PulseAudio null sink. Physical audio and live accounts remain owner verification.

- `p1-portability-fixture.png`, `p1-portability-confirm-fixture.png`: Chromium with explicitly simulated IPC; current-list export and a checked restore preview/confirmation, followed by cancelling the staged restore. Counts are synthetic, not native evidence.
- `p1-portability-native.png`, `p1-portability-confirm-native.png`, `p1-portability-restored-native.png`: actual isolated Tauri/WebKitGTK, real GTK JSON save/open, explicit restore confirmation and next-launch restore after deleting the disposable SQLite database. The driver compares every column in all 11 tables against the exported JSON, including actual null-sink playback history/checkpoints and synthetic library metadata; it does not access user files or live credentials.


- `p2-speed-dial-fixture.png`: Chromium with explicitly simulated playlist IPC; pins are reordered/unpinned/re-pinned and survive browser reload through the fixture backend. Actual production HCT worker updates artwork colors.
- `p2-library-2000-fixture.png`: actual Chromium/TanStack rendering of 2,000 synthetic tracks supplied by simulated IPC, scrolled to track 2,000. The test checks bounded DOM rows, filter behavior, temporary scrolling frost and restored SVG refraction. `p2-scroll-metrics.json` records 120 real rAF frame intervals at 28 px/frame; this is Linux browser evidence, not a Windows FPS claim.
- `p2-home-en-solid.png`: persisted English interface and solid appearance; the same test exercises English Library, Accounts and queue before returning to Chinese.
- `p2-speed-dial-edit-native.png`, `p2-speed-dial-native.png`: actual isolated Tauri/WebKitGTK, keyboard-driven move-right action on the real homepage, confirmed in SQLite; pin order is also compared after deleting SQLite and restoring the complete backup at restart.
- `p2-library-2000-native.png`: real GTK file chooser imports a 2,000-track synthetic CSV into the disposable database; real pointer/keyboard scrolling in the contained virtual list. Native screenshots remain WebKitGTK frost, not Chromium refraction or live-account evidence.

- `p2-lyrics-word-fixture.png`: Chromium with explicitly simulated library/lyrics/player IPC. Original Chinese test lines and a synthetic translation exercise the actual independent word renderer, pause and line seeking; not live-provider/audio proof.
- `p2-lyrics-light-solid-fixture.png`: the same fixture in English UI, light theme, solid and reduced motion. Music metadata and lyric text remain unchanged by UI language.
- `p2-lyrics-empty.png`: honest browser-preview empty state; no invented lyrics for demo songs, no remote requests.
- `p2-lyrics-word-native.png`: actual Tauri/WebKitGTK in the driver's private Xvfb/Openbox/D-Bus/PulseAudio session. A synthetic WAV and original same-name ELRC are created in temporary storage; the actual lyric button invokes Rust and writes `local/elrc` into SQLite. The subsequent JSON export/delete/restart recovery compares every column of all 11 metadata tables, including the new lyrics row. No user music, live lyrics, credentials or existing display/audio services are used.

- `p2-media-playing-native.png`: actual Linux Tauri/WebKitGTK playing an original synthetic WAV after real MPRIS Next/Previous/Stop/restart commands. The app UI still uses its original demo illustration; it is not a screenshot of an OS media flyout. `p2-media-mpris.json` records the real private-D-Bus checks for metadata/duration, paused/advancing position, absolute/backward seeking, PlayPause, Next/Previous and Stop/restart, plus local WebP-to-PNG magic/dimensions. The PNG is read from the actual MPRIS `mpris:artUrl` file and its cache path is checked in SQLite. No Windows lock screen, Snap Layout or live-account acceptance is implied.


- `p2-audio-settings.png`: actual Chromium rendering of persisted normalization controls, tested in Chinese and English. Browser preview does not produce native audio.
- `p2-audio-gapless.json`: `pnpm test:audio` records two original DC probes through the production CPAL engine into a private PulseAudio null sink, finds both phases and counts silent frames at their boundary. It also runs the original FLAC/MP3/Ogg/WebM pause/seek/switch tests. No existing desktop audio server or physical device is used.
- `p2-gapless-native.png`, `p2-gapless-native.json`: real Linux Tauri/WebKitGTK, the private MPRIS session and temporary SQLite. The driver waits for a 45-second synthetic local track to finish naturally, checks the next track's distinct playing metadata and the old session's durable `completed` history. Sample continuity is measured separately by the null-sink probe; these artifacts do not establish Windows hardware playback, arbitrary WebM padding support or live-provider acceptance.

- `p2-update-ready.png`, `p2-update-settings.png`, `p2-selfhost-fixture.png`: Chromium with explicitly simulated IPC; prepared-update notice, opt-out controls and self-hosted source forms. `p2-update-settings-native.png` is actual isolated Linux WebKitGTK; the driver checks the saved opt-out across restart and full metadata restore. Actual anonymous download/discovery and production-key verification of the public NSIS are recorded separately in [v0.1.6 verification](../releases/v0.1.6-verification.json); no test runs the installer.


- `v2-sleep-timer-dark.png` / `v2-sleep-timer-light-solid.png`: 0.1.7 sleep timer, Chromium simulated IPC with original synthetic track metadata, Chinese glass / English 900×600 light solid reduced motion. Countdown and native expiry behavior are separately tested; these browser images do not prove real audio or provider access.
- `v2-sleep-timer-native-active.png` / `v2-sleep-timer-native-expired.png` / `v2-sleep-timer-native.json`: real Linux Tauri/WebKitGTK under the driver's private Xvfb, D-Bus and PulseAudio. A one-minute timer runs through 35 seconds paused and minimized playback, pauses at 60.218 seconds, retains position/history and accepts explicit media Play afterward. The saved output remains muted at 42%; this proves transport timing, not physical listening.

### v0.1.9 Now Playing

- `v2-now-playing-lyrics-dark.png` / `v2-now-playing-lyrics-light-solid.png`: Chromium, explicitly simulated native IPC with original synthetic lyrics and metadata; same mounted transport/lyric clock, 1280×820 dark glass and 900×600 English light/solid/reduced motion.
- `v2-now-playing-empty-light-solid.png`: browser preview with original long metadata, paused playback memory and honest missing-lyrics state; no audio or provider acceptance.
- `v2-now-playing-native.png`: real Linux Tauri/WebKitGTK on the driver's private Xvfb/D-Bus/PulseAudio; original local ELRC, paused MPRIS session and position preserved across expand/Escape. Linux frost fallback; Windows appearance and physical audio remain owner verification.

- `v2-now-playing-native-ci.png`: actual final CI 47832867219 artifact, downloaded and inspected after the native image assertion passed: sidebar marker gone (max channel mean 10), 18,878 bright lyric pixels. Earlier CI 47829786743 missed the cover click and its ordinary lyric-page image is excluded. Production app code matches the immutable signed v0.1.9 tag.
- Public 0.1.9 NSIS discovery/download and production signature evidence: [v0.1.9 verification](../releases/v0.1.9-verification.json). Windows installation/restart and physical audio remain owner verification.


### v0.1.12 Local folder import

- `v2-local-folder-import.png`: Chromium with simulated IPC and two original synthetic tracks; Chinese dark glass, imported playlist and skipped corrupt-file count.
- `v2-local-folder-import-light-solid.png`: Chromium simulated IPC, English 900×600 light/solid/reduced motion; active progress and cancellation control. Cancellation waits for the worker result.
- `v2-local-folder-import-native.png` / `.json`: real Linux Tauri/WebKitGTK, private Xvfb/D-Bus/PulseAudio and GTK directory chooser; temporary original WAV files including a nested track, ordered SQLite metadata/canonical paths and corrupt MP3 rejection. No owner files/accounts, remote source matching or physical listening. Windows directory chooser remains owner verification.

### v0.1.13 Native drag import

- `v2-local-drop-hover.png` / `v2-local-drop-imported.png`: Chromium with explicitly simulated native IPC; Chinese dark drop target and ordered synthetic result. No player load/seek/stop/play is dispatched.
- `v2-local-drop-light-solid.png`: Chromium simulated IPC, English 900×600 light/solid/reduced motion; clear drop target with the same mounted transport.
- `v2-local-drop-native-hover.png` / `v2-local-drop-native.png` / `.json`: actual Linux GTK URI-list drag into Tauri/WebKitGTK, private Xvfb/D-Bus/PulseAudio and synthetic WAVs. Unicode/space folder plus a separate file and duplicate nested path yield three ordered canonical sources, corrupt MP3 skipped, no new playback/history. Windows Explorer and physical listening remain owner verification.

### v0.1.14 Mini player

- `v2-mini-player.png` / `v2-mini-player-light-solid.png`: Chromium browser preview, 420×260, Chinese dark glass and English light/solid/reduced motion with original long metadata. The same mounted transport retains paused progress, queue and likes; browser pinning is disabled. Separate simulated Windows-clearance and IPC tests do not establish Windows native behavior.
- `v2-mini-player-native.png` / `.json`: the real Linux Tauri main window in the driver's private Xvfb/Openbox/D-Bus/PulseAudio. Native 420×260 geometry, actual always-on-top then reset, pointer dragging/Play/Pause, Escape and maximized/normal-bound restoration are checked against real MPRIS and temporary SQLite history identity. Linux uses the frost fallback. Windows pinning, Snap/mixed DPI, fullscreen and physical listening remain owner verification.

### v0.1.15 Queue editing

- `v2-queue-editor.png`: Chromium, Chinese dark/glass, reordered/removed queue while the same transport remains paused at 12,345 ms. Preview metadata, no live provider acceptance.
- `v2-queue-editor-light-solid.png`: Chromium 900×600, English light/solid/reduced motion, virtualized 2,000-track original fixture after keyboard reorder/removal; 1,999 tracks remain and no horizontal overflow.
- `v2-queue-editor-native.png` / `.json`: isolated real X11/WebKitGTK keyboard reorder and reverse, persisted queue order, unchanged paused MPRIS metadata/position and SQLite history-session count. Native run result is recorded in PROGRESS.md; Windows remains owner verification.

### v0.1.17 Recently played

- `v2-recent-listening.png`: Chromium with explicitly simulated library/history IPC; two distinct original synthetic tracks are ordered newest first, and the same paused transport remains mounted.
- `v2-recent-listening-light-solid.png`: English 900×600 light/solid/reduced-motion browser view, with contained scrolling and no horizontal overflow.
- `v2-recent-listening-native.png` / `.json`: real Linux Tauri/WebKitGTK over isolated synthetic play history and private Xvfb/D-Bus/PulseAudio. The native driver checks the actual history view and unchanged paused MPRIS/history; Rust and Chromium separately verify ordered CSV/M3U8 export scope. No account or owner music data is used.
- `v2-recent-listening-export-native.png`: real GTK export chooser opened from the currently selected recent-history view.

### v0.1.20 HTTP loading cancellation

- `v2-http-load-cancellation.json`: private-loopback Rust behavior evidence for stalled initial/Range headers, shared cancellation/deadline, small available reads and local cursor queries. No public provider, credentials or physical audio.
- `v2-http-load-native.png`: inspected Linux Tauri/WebKitGTK baseline regression from this round's isolated Xvfb/D-Bus/PulseAudio run, showing original local ELRC and a paused native session. This is local playback UI evidence; HTTP cancellation is established by the loopback tests above. Windows appearance/listening remains pending.

### v0.1.21 Buffered WebM metadata

- `v2-webm-buffered-scan.json`: original synthetic EBML fixtures and real private-loopback HTTP. Measures 10,000 blocks with 64 KiB lookahead, a 2 MiB skipped Void, restored offsets and explicit 168-frame tail trim; also records the single-chunk Range wakeup fix and unchanged cancellation/prefetch barriers. It is metadata/transport evidence, not live-provider or physical-audio acceptance.
- `v2-webm-buffered-native.png`: inspected local lyrics/paused playback regression from this round's real Linux Tauri/WebKitGTK run on private Xvfb/D-Bus/PulseAudio. HTTP behavior is established by the Rust fixtures above. Native WebM's 250ms Ready and real PCM are separately tested by `pnpm test:audio`; Windows/live listening remains pending.

### v0.1.22 Strict HTTP byte limits

- `v2-http-byte-limit.json`: deterministic tests with an injected 64-byte ceiling, private loopback HTTP (Content-Length, connection-close, chunked), actual temporary-file length checks, exact EOF/rereads, sticky overflow, generation cancellation and deadline enforcement. Production keeps its 512 MiB ceiling. No live-provider or physical-listening acceptance is claimed.
- `v2-http-byte-limit-native.png`: inspected original local ELRC/paused playback from this round's real Linux Tauri/WebKitGTK acceptance on isolated Xvfb/D-Bus/PulseAudio. The clean near-black canvas, vivid original flower cover and four readable lyric lines remain intact. This screenshot records a local UI regression; the byte limits are established by HTTP/storage tests above. Windows/live listening remains pending.

### v0.1.25 Bounded engine loading

- `v2-engine-loading.json`: original synthetic blocked jobs, private-loopback HTTP and cached-read cancellation. Records the two pre-fix failures, one-active/one-pending foreground/speculation lanes, capture cleanup, panic recovery, 32 connection closures, paused same-ID fallback and stale commands/completions. An additional 16 stalled-load shutdowns assert socket EOF and generation/output owner release without waiting for the network timeout. No owner credentials, live-provider or physical-audio claims.
- `v2-engine-loading-native.png`: inspected local lyrics/paused playback regression from this round's isolated real Linux Tauri/WebKitGTK acceptance. The HTTP/worker behavior is established by the Rust tests, not this local UI screenshot. Windows installation/listening remains pending.


### v0.1.27 Self-hosted account cancellation

- `v2-selfhost-cancel.png` / `v2-selfhost-cancel-light-en.png`: Chromium with explicitly simulated IPC, Chinese dark glass / English light and reduced motion. Cancellation remains beside the initiating action, blocks retry until worker completion and preserves the same transport. Only original synthetic search metadata is shown; inputs contain no credential payloads.
- `v2-selfhost-cancel.json`: separately executed private-loopback Rust assertions: 16 stalled header/body cases across both protocols and health/import, TCP EOF, scoped request cancellation, no cancelled import writes, retry and owner release. These are automated fixture results, not live-server/Windows hardware acceptance. Native desktop regression results are recorded in PROGRESS.md.
- `v2-selfhost-cancel-native.png`: inspected original local lyrics and paused transport from this round's real Tauri/WebKitGTK regression on private Xvfb/D-Bus/PulseAudio. It records local UI/playback compatibility; HTTP cancellation is established by the separate loopback tests. Windows hardware/live-server checks remain pending.
- Signed public NSIS discovery/download/production-signature evidence: [v0.1.27 verification](../releases/v0.1.27-verification.json). The immutable release tag points to 24c338e; the installer was verified without running it.

### v0.1.28 Background matching cancellation

- `v2-match-cancel.png`: inspected Chromium screenshot with simulated IPC and original synthetic metadata. The stopped 0/2 state permits retry, retains likes and the mounted paused transport, and keeps the list free of backdrop effects. The browser test also checks stale progress and two stop/retry cycles without playback commands. Network cancellation is established separately by Rust loopback tests, not this simulated UI.
- `v2-match-cancel.json`: recorded local automated test results and limits; live servers, Windows installation and physical listening remain owner verification.
- `v2-match-cancel-native.png`: inspected successful real Tauri/WebKitGTK local lyrics/paused transport on private display/audio; full regression returned 0. It does not establish live-server matching acceptance.
- `v2-match-cancel-native-first-failure.png`: inspected first native run's failure: UI still showed Native Radio 42 while MPRIS had advanced to 02 and Pause timed out. The unchanged production code passed the full isolated rerun; the first failure's cause remains unconfirmed and is explicitly pending investigation.
- Public delivery: [v0.1.28 verification](../releases/v0.1.28-verification.json), CI and signed release passed; immutable tag binds c8735d2. Anonymous local and Windows-runner checks verified the actual installer without executing it.

### v0.1.29 OS vault / private engine acceptance follow-up

- `v2-private-load-native.png`: inspected real Linux Tauri/WebKitGTK local original ELRC / paused Now Playing from this round's dedicated Xvfb/D-Bus/PulseAudio regression. Near-black canvas, vivid original flower and high-contrast lyrics; same paused capsule/session. It is local UI evidence, not authenticated HTTP playback.
- `v2-private-load-browser.png`: inspected Chromium account cancellation view with explicitly simulated IPC and synthetic metadata. Disabled controls show cancellation still awaiting backend completion; form and floating transport fit without overlap.
- `v2-private-load.json`: separately records the real OS-key/encrypted-vault/LoadPrivate engine loopback acceptance and its limits. No real credentials or provider responses are archived. This follow-up changes tests/CI only and retains the immutable 0.1.29 release.
