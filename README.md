# Melo Desktop

An open-source, local-first desktop music player inspired by Melo, built with Tauri 2, React, TypeScript, Vite, Tailwind CSS 4, and a modular Rust backend. Original code and artwork: [MIT](LICENSE); dependencies retain their own licenses.

桌面音乐播放器，基于 Tauri 2、React 和 Rust 构建。已打通本地文件选择、yt-dlp 搜索/链接解析与原生播放、暂停、Seek、切歌；浏览器仅为界面预览。新增液态玻璃播放胶囊、封面氛围、队列和外观弹窗，支持纯色与系统减少动态效果降级。首页推荐已接入本地冷却/反馈和 ListenBrainz 召回，Speed Dial 已支持固定与排序真实歌单，顶栏支持简中/英文切换；歌单和本地文件路径保存到 SQLite 曲库。真实 YTM/B 站访问可能要求登录或触发风控，尚未验收。

> Early development: native local playback and provider search/resolve are connected to the UI; browser playback is only a visual preview. Glisse supplies optical refraction on Chromium and a frosted fallback on WebKitGTK. Home recommendations use local feedback/cooldowns with optional ListenBrainz recall; Speed Dial pins and orders real playlists, with a persistent Chinese/English UI switch. Playlists and imported local paths persist in SQLite. Live providers, Windows installation/audio and physical output still need verification. See [PROGRESS.md](PROGRESS.md).

## Install / 安装

从 [最新 Release](https://github.com/augustlies/melo-desktop/releases/latest) 下载 `Melo_<版本>_x64-setup.exe`，运行安装并启动 Melo。目标平台为 Windows 10/11 x64，需要 WebView2 Runtime。安装包已包含 yt-dlp 与 Deno，不必单独安装。当前为早期版本，Windows 实机安装、WASAPI 声音与系统媒体控件仍待验证；更新包有 Melo updater 签名，这不等同于 Windows Authenticode/SmartScreen 信誉认证。

Download `Melo_<version>_x64-setup.exe` from the [latest release](https://github.com/augustlies/melo-desktop/releases/latest), run it, then launch Melo. Targets Windows 10/11 x64 with WebView2 Runtime; yt-dlp and Deno are bundled. Windows installation, physical audio and OS media controls remain pending owner verification. Updater signatures do not establish Windows Authenticode/SmartScreen reputation.

0.1.1 及以上版本启动时和每六小时检查更新，下载并验签后点击「重启更新」安装；可在外观设置关闭。0.1.0 需要先手动安装一次新版。Linux 可按下方命令构建 deb/rpm；当前自动 Release 仅发布 Windows NSIS。

Versions 0.1.1 and later check for updates at startup and every six hours. Click **Restart to update** after the download is verified; Appearance settings can disable updates. Version 0.1.0 needs one manual upgrade. Build Linux deb/rpm locally using the commands below; automated releases currently publish Windows NSIS only.

音量 / Volume（0.1.5）：播放条可直接调音量或静音，「音频设置」显示百分比。音量与静音状态独立于响度均衡，重开应用继续保留；拖动滑杆会取消静音，调到零后点取消静音会回到上次非零音量。支持方向键、Home / End 和纯色/减少动态效果模式。音量在原生引擎平滑应用，已入队的少量音频播放完后生效。

Adjust volume or mute directly in the playback bar; Audio settings shows the percentage. Volume and mute persist independently of loudness normalization. Moving the slider unmutes; unmuting at zero restores your last audible level. Arrow keys, Home / End, solid mode and reduced motion are supported. The native engine smooths changes after its short existing audio queue drains.

播放记忆 / Resume（0.1.6）：自动记住当前曲目、队列与进度；重开默认暂停，点击播放才重新查找音源并从上次位置继续。也可先调整进度，再点播放。在「播放队列」关闭「记住播放进度与队列」会立即清除快照。每 5 秒及暂停/拖动/页面退出时保存，异常退出可能丢失最后约 5 秒；最多 2,000 首 / 1 MiB。记忆仅在这台设备，不在曲库 JSON 备份中，不含临时流地址、请求头或凭据。

The current track, queue and position are remembered locally. Restoring playback stays paused and does not resolve audio until you press Play, which resolves a fresh source and seeks before audio starts. You can adjust the position first. Disable “Remember progress and queue” in Play queue to clear the snapshot immediately. Checkpoints run every five seconds and on pause, seek or page exit; a crash can lose roughly the last five seconds. Storage is bounded to 2,000 tracks / 1 MiB and excluded from library backups; temporary stream URLs, headers and credentials are never stored.

Open **Audio settings → Sleep timer** to pause after 15/30/45/60 minutes or a custom 1–180 minutes. The native engine keeps time while the window is minimized and while playback is paused. Replacing or cancelling the timer takes effect immediately. Expiry preserves your track, queue and position; press Play to continue. A timer lasts only for the current app process and is cancelled on quit. System suspend/hibernation timing and Windows physical output still need owner verification.

在**音频设置 → 睡眠定时**中选择 15/30/45/60 分钟，或自定 1–180 分钟。原生引擎负责计时，窗口最小化和暂停播放期间仍有效，可随时重设或取消。到时暂停并保留曲目、队列和进度，点击播放可接着听；退出应用会取消定时。系统睡眠/休眠计时和 Windows 实际输出仍待主人验证。

正在播放 / Now Playing（0.1.9）：点击播放条封面展开大封面与逐字歌词，侧栏收起，播放、进度、音量、收藏与队列仍是同一组控件。左上角返回或 `Esc` 回到原页面；弹窗打开时 `Esc` 先关弹窗。深浅色、纯色和减少动态效果均可用，进入页面只读本地/缓存歌词，联网查找仍须手动开启。没有实际封面时使用仓库原创插画。

Click the playback cover to expand Now Playing. The existing transport, word clock and queue keep running. Collapse or press `Esc` to return; dialogs take Escape first. Lyrics remain offline until you explicitly request an online lookup. Missing covers use original Melo illustrations. Light/dark, solid and reduced motion are supported.

播放队列 / Play queue（0.1.15）：在「接下来播放」中上移/下移、移除或清空其余曲目；聚焦曲目后可用 `Alt + ↑ / ↓` 排序。当前曲目保留，编辑不打断播放或重置进度，只修改队列、不删除曲库。长队列虚拟化；开启播放记忆时保存新顺序，重开后暂停恢复。

In **Up next**, reorder with arrow buttons or `Alt + ↑ / ↓`, remove tracks, or clear the rest. The current track keeps playing. Edits affect only the queue, which remains virtualized for large libraries. Playback memory saves the order and restores it paused on reopen.

曲库多选（0.1.16）：勾选曲目或全选当前筛选结果，可一次喜欢/取消喜欢最多2,000首。修改在一个事务中保存，失败保留选择；切换歌单或筛选会清空选择。「播放选中」按列表顺序替换播放队列；勾选和收藏操作不打断播放。

Select tracks in **Library**, then like/unlike up to 2,000 at once. Changes save atomically; failures keep your selection. Changing the playlist or filter clears the selection. **Play selected** replaces the playback queue in list order; selecting or liking tracks preserves current playback.

最近播放 / Recently played（0.1.17）：侧栏入口从真实播放历史按最近聆听排列，每首只显示一次，最多2,000首；零聆听和永久屏蔽记录不进入列表。可照常筛选、收藏，并将当前顺序导出为 CSV/M3U8。浏览和导出不会启动音频；只有点「播放选中」才会替换队列。

**Recently played** uses durable listening history, newest first, with each track shown once and a 2,000-track bound. Zero-listening events and permanently hidden tracks are excluded. Search, likes and CSV/M3U8 export keep the displayed order; browsing/exporting never starts playback. Only **Play selected** changes the queue.

迷你播放器 / Mini player（0.1.14）：点击顶栏小窗图标，把当前窗口收成420×260的小播放器；可置顶、拖动、调整大小、切歌、暂停、调音量和进度。按 `Esc`、点击展开或封面恢复原窗口/页面，队列和音频设置会先展开再打开。播放会话与队列继续保留，退出小窗恢复原来的窗口尺寸、位置、最大化与置顶状态。小窗状态仅在本次运行中有效。

Use the top-bar mini-player button for a compact 420×260 window with optional always-on-top, transport, volume and seeking. Press `Esc`, expand or click the cover to restore your window and page. Queue/audio dialogs expand first. The same playback session and queue continue; original geometry, maximization and pinning return on exit. Compact mode lasts for this session only.

键盘快捷键 / Keyboard shortcuts（0.1.8）：顶栏键盘按钮或 `?` 打开帮助。空格播放/暂停，`←` / `→` 后退/前进 5 秒，`Ctrl` / `⌘` + `←` / `→` 切歌，`↓` / `↑` 调整音量 5%，`M` 静音，`L` 歌词，`Q` 队列，`Ctrl` / `⌘` + `K` 打开并聚焦搜索。仅在 Melo 窗口内生效；输入文字、操作控件和打开弹窗时保留原有按键行为。帮助里可关闭快捷键并记住选择，系统媒体键独立可用。

Open help from the top-bar keyboard button or `?`. Space plays/pauses; Left/Right seek five seconds; Ctrl/Cmd + Left/Right switch tracks; Down/Up change volume by 5%; M mutes; L opens lyrics; Q opens the queue; Ctrl/Cmd + K focuses search. These shortcuts work inside the focused Melo window and leave typing, controls and dialogs to their native keyboard behavior. Help has a persistent opt-out; OS media keys work independently.

本地文件夹导入 / Local folder import（0.1.12）：从原生文件夹选择器递归读取 FLAC、MP3、WAV、OGG、Opus、WebM、M4A、AAC 的标签与时长，跳过损坏文件并显示进度；导入前完整扫描、单事务提交，保留已有红心、屏蔽、播放历史与音源健康。只保存绝对本地路径，不上传音频或凭据。停止导入会等待后台确认；若事务已提交则如实显示完成。

Use **Library → Import music folder** to scan local metadata recursively and create an ordered playlist. Corrupt audio is skipped; existing likes, bans and history are preserved. **Stop import** waits for the worker result, reporting success if the transaction already committed. Discovery never decodes audio or contacts online providers.

拖入曲库 / Drag into Library（0.1.13）：打开曲库后，可直接从文件管理器拖入音乐文件、文件夹或二者混合；递归扫描、路径去重、进度与停止操作沿用同一导入流程。导入不会启动播放、替换队列或中断当前音乐；已有导入/文件选择器或应用弹窗打开时忽略新拖入。浏览器预览不能读取本机路径。

Open **Library** and drop music files or folders from your file manager. Mixed selections, Unicode paths and nested folders use the same bounded metadata scanner, atomic import and cancellation flow. Imports preserve the current track and queue. New drops are ignored during another import, a chooser or an app dialog; browser preview cannot import native paths. Windows file-manager drag behavior remains owner verification.

搜索 / Search（0.1.10）：最近 12 个成功搜索词只保存在本机，输入时筛选历史，点击记录或按 Enter 才搜索。可逐条删除、清空或关闭；关闭立即清空，链接不进入历史，搜索词也不进入曲库备份。失败保留上一组结果并支持重试；修改输入后，过时响应不会覆盖结果或写回历史。

Keeps 12 successful search terms on this device. Typing filters recent searches locally; click a term or press Enter to search. Remove individual terms, clear history or turn remembering off to erase it. Links are excluded, and history stays out of library backups. Failed requests retain the previous results with retry; editing the input prevents abandoned responses from replacing results or repopulating history.

## Screenshots / 截图

![深色首页 / Dark home](docs/screenshots/clean-home.png)
![浅色首页 / Light home](docs/screenshots/clean-home-light.png)
![逐词歌词 / Word lyrics](docs/screenshots/p2-lyrics-word-fixture.png)

首页为 Chromium 浏览器预览，使用原创插画与演示元数据；歌词图使用明确模拟的 IPC 和原创合成歌词。截图展示界面，真实 Linux 窗口、音频与恢复证据分别记录在 [PROGRESS.md](PROGRESS.md) 和[截图说明](docs/screenshots/README.md)。

Home images show the Chromium preview with original artwork and demo metadata. Lyrics use simulated IPC and original synthetic text. See [PROGRESS.md](PROGRESS.md) and [evidence notes](docs/screenshots/README.md) for separately recorded native Linux, audio and restore acceptance.

## Development / 开发

Requirements / 环境：Node.js 22 and pnpm. Tauri development additionally requires Rust stable and the platform dependencies listed in the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm dev       # Browser preview at http://127.0.0.1:5173
pnpm build     # Type-check and production bundle
pnpm test      # Vitest suite
node scripts/fetch-sidecars.mjs # Download pinned official yt-dlp + Deno binaries
pnpm tauri dev # Native desktop development
pnpm tauri build # Linux deb/rpm; Windows: append --bundles nsis
```

Linux 构建需要 WebKitGTK 4.1、GTK 3、ALSA、PipeWire/PulseAudio、D-Bus 与 librsvg 开发包；CI 中列有完整 apt 依赖。Windows 构建需要 Visual Studio C++ Build Tools、Rust MSVC 与 WebView2。Sidecar 下载需要网络，不需要账号凭据。GitHub Actions 的 `melo-windows-nsis` artifact 提供 Windows 安装程序，安装与真实音频输出仍待实机验证。

Linux needs the WebKitGTK 4.1, GTK 3, ALSA, PipeWire/PulseAudio, D-Bus and librsvg development packages; the CI workflow lists the apt dependencies. Windows needs the MSVC build tools, Rust MSVC and WebView2. Sidecars are fetched from pinned official releases. CI uploads an NSIS installer as `melo-windows-nsis`; installation and hardware audio still need owner verification.

验证 / Verification:

```sh
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm build
pnpm test
pnpm exec playwright install --with-deps chromium
pnpm test:e2e   # Production preview, keyboard/fallback tests and screenshots
pnpm test:audio # Private PulseAudio null sink + recorded PCM; needs pulseaudio/pulseaudio-utils
pnpm test:vault # Linux: private D-Bus + GNOME keyring; needs gnome-keyring and dbus
pnpm test:desktop # Linux: Xvfb, D-Bus, Openbox, xdotool, xprop, xwininfo, scrot, python3-pil, python3-gi, GTK3, gdbus, PulseAudio
```

`test:desktop` launches `pnpm tauri dev` in a dedicated display and D-Bus session, uses a temporary app data directory, checks drag/maximize/minimize/close with real pointer events, and inspects the initialized SQLite schema/WAL. It also generates a real 21/9 recommendation queue from synthetic temporary metadata and checks playback/skip history through a private PulseAudio null sink. Physical audio output is not verified. Browser and Linux native screenshots are stored under [docs/screenshots](docs/screenshots/).

`test:desktop` 在独立显示与 D-Bus 会话中启动桌面程序，使用临时数据目录，实际点击验证窗口控制与拖拽、数据库初始化、合成曲库的 21/9 推荐队列，以及私有 PulseAudio 空输出上的播放/切歌记录；不验证物理声音。玻璃/纯色切换在标题栏，跟随系统减少动态效果设置自动降级。数据库会将旧版两表骨架升级到完整曲库结构（schema 4），保留已有曲目与音源路径。

This repository does not include provider credentials or copyrighted audio. Configure your own accounts/keys in the application. Melo's original code and artwork use the [MIT license](LICENSE); [third-party notices](docs/THIRD_PARTY_NOTICES.md) retain the applicable dependency terms. No GPL reference-player source or Kyant backdrop implementation has been copied into this project.

凭据仓库 / Credential vault（P1.1）:

Rust 后端现提供信封加密仓库：Windows Credential Manager / Linux Secret Service / macOS Keychain 只保管随机 **32 字节**主密钥，Cookie 与 Spotify token 写入应用数据目录的 `auth/secrets.enc`（AES-256-GCM，每次写入使用新随机 nonce）。超过 4,000 字节的内容不会触及 Windows 单项凭据大小限制。文件先写同目录临时文件并同步，再原子替换；跨进程文件锁保护读改写。系统凭据库不可用、密钥丢失、文件篡改或版本不兼容时明确失败并保留原文件，绝不自动重建密钥或回退明文。Linux 运行需要已解锁的 Secret Service（如 GNOME Keyring）；启动应用不会主动解锁凭据库。凭据文件与主密钥必须一起保留，单独复制加密文件到另一台机器不能解密。

The Rust vault stores only a random **32-byte** AES key in the OS keyring and encrypts provider secrets in `auth/secrets.enc` under the app data directory. AES-256-GCM authenticates the version header and ciphertext, with a fresh random nonce per write. Updates use a synced, same-directory temporary file, atomic replacement and a process lock. Missing/locked keyrings, missing keys and damaged files fail explicitly without overwriting existing data or using plaintext storage. IPC offers Cookie save, credential deletion and presence only; plaintext reads stay in Rust. Spotify tokens can only be written by the native authorization flow.

`pnpm test:vault` uses disposable Linux keyring/data directories on its own D-Bus session and tests a **10,522-byte synthetic Cookie across separate processes**, including update/delete. Ordinary `cargo test` runs failure-path unit tests and skips the native keyring tests. Windows CI explicitly runs the same restart test with a unique Credential Manager test entry and deletes that entry afterward:

```sh
cargo test --release --manifest-path src-tauri/Cargo.toml --test native_vault -- --ignored --exact native_keyring_restart --nocapture
```

Linux 自动化测试不会连接现有桌面 keyring；Windows 测试只使用随机命名的测试条目，不读取真实账号。Windows CI 已通过真实 Credential Manager 的 10,522 字节 Cookie 跨进程测试；Windows 10/11 实机凭据库验证仍待主人完成。

`pnpm test:audio` starts a private PulseAudio server and records the null sink monitor while the production CPAL engine plays original FLAC, MP3, Ogg Opus and WebM Opus fixtures. It checks play/pause/seek/switch/finish and validates non-silent PCM energy. It never connects to an existing desktop audio server. Physical PipeWire/WASAPI listening is separate owner verification.

`pnpm test:audio` 使用独立 PulseAudio socket 与空设备，录音确认生产 CPAL 管线确实输出 PCM，不会接触正在运行的桌面声音服务。远程音源使用有界临时流按需读取，压缩音频和解码 PCM 各限 512 MiB；PCM 仍整轨解码后播放。0.1.20 让初始/Range/重连响应头共享加载取消与总时限，并移除渐进读取的预取门槛；rubato sinc 重采样和本地预解码无缝衔接已实现，下一首 PCM 上限为 128 MiB；超限/未准备好时正常按需加载。0.1.18 的原创有界 EBML pass 补读 Symphonia MKV 0.6.1 未透传的 DiscardPadding，按明确元数据修整 Opus 末包；不宣称所有在线容器均已实测。仅为 opus-decoder 0.1.1 关闭开发/测试构建的整数溢出检查，使其依赖的移位运算与 release 一致，应用代码仍保留检查和解码 panic 边界。


账号连接 / Account connections（P1.2）:

侧栏「账号」提供 YouTube Music 独立无痕 WebView 登录。Rust 用 `cookies_for_url` 读取包含 HttpOnly 的 Cookie，检测到登录会话后加密保存并关闭窗口；关闭窗口或取消会终止等待，5 分钟自动超时。该远端窗口没有主窗口的 IPC capability。Google 可能拒绝嵌入式浏览器登录，此时在自己的浏览器登录 music.youtube.com，复制 Cookie 请求头或 YouTube 域 Netscape Cookie 内容，粘贴到手动入口保存。输入框立即清空，界面只能读取配置状态。yt-dlp 调用通过应用私有目录中的临时 Cookie 文件获取会话，正常结束、报错或超时后删除；Cookie 值不会进入命令行或错误日志。异常终止遗留的临时文件会在下次启动或使用时清理，文件锁保护其他进程仍在使用的文件。

The Accounts page opens an independent incognito YouTube Music WebView and extracts cookies through the native API, including HttpOnly cookies, then closes the window after encrypted storage. Cancellation/window closure and a five-minute timeout are supported. Google may block embedded sign-in; paste a Cookie request header or YouTube-only Netscape cookie jar from your own signed-in browser as the fallback. Cookie values never appear in sidecar arguments or diagnostic errors; a private temporary cookie file is removed when the call finishes, fails or times out. Leased private directories allow startup/next-use cleanup to remove crash leftovers while preserving active calls in other Melo processes.

Spotify 需要用户在 Developer Dashboard 创建自己的应用，并将账号加入开发模式白名单。输入 **Client ID**（不需要 Client Secret）与回调端口，登记完全一致的 `http://127.0.0.1:43821/callback`（或你选择的端口）。点击「在浏览器授权」后通过系统浏览器完成 PKCE S256；Rust 仅监听 IPv4 loopback，验证回调路径、Host、一次性 state，支持取消和 5 分钟超时。refresh token 只进加密仓库，过期 access token 自动刷新。随后点击「同步收藏与本人歌单」分页获取 `/me/tracks`、本人歌单 `/playlists/{id}/items`，保存 `external_ids.isrc`，所有分页成功后才事务提交到 SQLite。重新同步更新歌单成员，不删除已有红心、屏蔽或历史；移除账号只删除凭据，保留音乐元数据。Spotify 不作为音频播放源；跨源匹配与持久化曲库浏览已接通，见下文。

For Spotify, bring your own Developer Dashboard Client ID and register the exact loopback redirect URI shown on the Accounts page. No client secret is used. The system browser handles PKCE S256 authorization; Rust verifies the callback path, Host and random state, with cancellation and a five-minute timeout. Tokens stay in the encrypted vault, and expiring access tokens refresh before sync. Saved tracks and owned playlist items are fetched with bounded, same-origin pagination and committed atomically, including ISRC metadata. Sync preserves local likes, bans and history; sign-out preserves metadata. Spotify metadata is separate from playable sources; cross-provider matching and persistent library presentation are available as described below. Live account access and Windows sign-in still require owner verification.


歌单导入与音源匹配 / Playlist import and matching（P1.3）:

进入「曲库」导入 UTF-8 CSV/M3U/M3U8，或粘贴 Spotify 公开歌单、YouTube 歌单、B 站收藏夹（`space.bilibili.com/.../favlist?fid=...`）。Spotify 链接需先连接 BYOK 账号，并受 Spotify API 权限限制；不绕过平台访问限制。推荐 CSV 列为 `Title,Artist,Album,ISRC,DurationMs`，也兼容常见 `Track Name,Artist Name(s),Album Name,Duration (ms)` 表头；ISRC 可留空。M3U 支持 EXTINF、相对于歌单文件的本地路径与 YouTube/B 站视频页。临时 CDN/带凭据 URL 不入库；不下载导入音频。

在曲库可浏览歌单、筛选和保存红心。导入元数据不逐首找音源；点播时先用本地/缓存，再懒匹配 YouTube 与 B 站，解析或加载失败自动尝试其他源。匹配会比较繁简/NFKC 标准化的标题、多艺人、版本和时长，不自动用翻唱、Live、MV 或伴奏替换原版。缺少时长的 CSV 曲目不会冒险自动匹配，可补充 DurationMs 或导入原版页面/M3U/本地文件。点击「后台补齐音源」以低速批量匹配（单批最多 2,000 首，曲目间至少 2 秒，可停止）；前台点播存在时不启动下一首后台匹配。正在执行的外部请求需等其有界超时后才能结束。临时签名音频 URL 仅供即时播放，SQLite 只缓存原视频页。`ferrous-opencc` 的 Apache-2.0 字典负责繁简标准化，许可见 [第三方说明](docs/THIRD_PARTY_NOTICES.md)。

Open **Library** to import UTF-8 CSV/M3U/M3U8 or paste a Spotify/YouTube playlist or Bilibili favorites URL. Spotify requires your connected BYOK account and applicable API access. CSV uses `Title,Artist,Album,ISRC,DurationMs`; common Spotify export headers are also accepted. M3U supports EXTINF, relative local paths and supported video page URLs. Imports commit metadata atomically, seed bounded cold-start artist affinity, and preserve likes/bans/history when matching existing tracks. File imports create a new playlist; reimporting the same remote playlist replaces its membership atomically.

Playback prefers local/cached sources, then conservatively matches title, artist sets, version and duration across YouTube/Bilibili. Resolution or media-load failures trigger another source. Unknown durations are not automatically matched. Background matching is opt-in, limited to 2,000 unmatched tracks per batch, with a two-second pause between tracks and a stop control. Foreground requests postpone the next background track. Network/provider latency is not covered by the local metadata import timing test; live accounts, regional restrictions and Windows hardware behavior still need verification. The UI preview uses demo data; the explicitly simulated import screenshot is identified in [screenshot evidence](docs/screenshots/README.md).


混合推荐 / Hybrid recommendations（P1.4）:

首页点击「为我选一组」从本地红心/听过的曲目与未听长尾生成推荐，默认不访问凭据库或网络。联网发现需在「账号」加密保存自己免费的 **ListenBrainz User Token**，然后在首页勾选 ListenBrainz。应用将最多 15 首红心/高完播种子批量 POST 到 `/1/metadata/lookup/`，保守验证标题/艺人后保存 MBID，再调用 easy/medium/hard LB Radio。请求无重定向，限制响应大小和超时，每次至少间隔 1.1 秒；取消后丢弃结果，当前请求最多需等其超时。远端返回的只有元数据，音源仍在点播时懒匹配；JSPF 缺时长时按已确认的 recording MBID 懒查 MusicBrainz 规范录音长度，未知时长继续拒绝自动绑定。

过滤同时比较曲目 ID、ISRC、recording MBID、标准化指纹（含 Remaster/标点别名）：有效播放 ≥30 秒冷却 14 天；进入推荐队列即曝光冷却 7 天。手动切歌在 **2,000 ≤ 实听毫秒 < 30,000** 时扣 3 分、冷却 60 天；第二次自动永久屏蔽，并轻度扣除主艺人/标签亲和分，负亲和分按 30 天半衰期恢复。前 2 秒误触、错误和拖动进度不触发秒切惩罚。搜索直接点播也会先登记曲库身份，纳入同一份历史和反馈。后端独立工作线程按引擎 Playing 事件累计实听时间，暂停和 seek 跳过的时长不计入；低频检查点防止当前听满 30 秒的歌再次入选，正常结束/切歌时幂等落盘完整反馈。崩溃遗留的 `playing` 检查点保留已听时间，不冒充完播或手动切歌。

每组优先 30 首，严格 21 稳妥 / 9 探索、任意连续 5 首主艺人不同、单组同艺人最多 2 首。候选不足只返回满足相同比例的 20/10 首或明确提示，不放宽冷却/黑名单；屏蔽按钮立即移除该曲，可再换一组重排。推荐播到结尾停止，不自动循环整组。曲库仍可手动点播冷却中的音乐。候选扫描有 5,000 首上限，编排有固定搜索预算；它是保守确定性筛选，不保证对任意约束组合都找到数学上最优队列。

Last.fm 为可选自备 Pro Key 增强，只在明确勾选后调用 `track.getSimilar`，结果仅在内存中提升已有候选的关联度，不静态归档 Last.fm 响应。心情点歌提供可复制的精简品味画像和 Chat Completions Strict JSON Schema，以及 JSON 曲单导入接口，供用户自行选择模型；应用不会自动调用付费模型。候选须精确命中已有带音源的曲库条目，再经过同样的冷却和编排，幻觉条目被丢弃。真实 ListenBrainz/Last.fm 账号召回质量、配额和 Windows 行为待主人验证。

Home recommendations default to an offline library pool. Optional ListenBrainz recall requires your free User Token in Accounts and an explicit checkbox; the vault stores it encrypted. A bounded batch lookup maps favorite/high-completion seeds to MBIDs, then easy/medium/hard LB Radio supply separate safe/exploration pools. Missing JSPF lengths are looked up lazily from MusicBrainz by confirmed recording ID; playback source matching remains conservative. HTTP calls use rustls, fixed origins, disabled redirects, bounded responses/timeouts and a 1.1-second interval.

Direct search playback first registers a logical library identity for the same history/likes/feedback path. The backend records actual playing time independently of React, including durable low-frequency checkpoints. Heard tracks (≥30 seconds) cool for 14 days, exposed recommendations for seven days. An early manual skip (2–30 seconds, upper bound exclusive) earns a three-point penalty and 60-day cooldown; two such skips permanently ban the track. Accidental clicks, seeks and failures do not earn skip penalties. Artist/tag negative affinity has a 30-day half-life. Identity aliases cannot bypass cooldowns. Queues maintain exact 70/30 buckets, no repeated primary artist in any five-track window, and at most two songs per artist; shortages return smaller balanced groups or an explanation. Recommendations do not automatically loop at queue end.

Last.fm Pro BYOK is an optional, explicit similarity boost with no persisted API-response cache. The DJ handoff exports a small taste profile and strict JSON schema for a user-selected Chat Completions-compatible model; imported suggestions must already match library tracks with cached sources and pass the same filters. No paid model is contacted automatically. Synthetic protocol/UI/native tests are separate from pending live-account and Windows owner verification.

备份与迁移 / Backup and portability（P1.5）:

「曲库 → 备份与迁移」可保存版本化完整 JSON，或导出当前歌单/红心/全部音乐为 CSV、M3U8。JSON v1 对应 schema 4，包含 11 张元数据表：曲目与所有音源身份、歌单及顺序/固定状态、红心/永久屏蔽、外部 metadata ID、全部播放历史（含未结束检查点）、冷却、标签、亲和度与负反馈分量、歌词和取色缓存。不包含凭据仓库、Cookie、Token、主密钥、音频文件或封面图片字节；本地文件路径只作引用，跨设备需自行迁移/重新定位文件。

恢复先在临时 SQLite 校验格式/版本、字段类型、唯一身份、外键与音源页面，再展示曲目/歌单/红心/屏蔽/历史数量。确认后在应用私有目录保存待恢复包，**关闭并重开 Melo 后替换整个曲库**；重启前仍可取消。启动时先获取独占曲库锁，在音频/历史/后台任务创建前执行单一事务；已有曲库先另存 `metadata-before-restore-<UUID>.json` 安全备份（应用数据目录）。检查后原文件变动会被 SHA-256 检测并拒绝。失败保留当前曲库和待恢复包，不执行部分合并；未来版本不强行降级。完整包限制 64 MiB / 1,000,000 条记录；导出不静默截断。

CSV 标准列为 `Title,Artist,Album,ISRC,DurationMs,Loved`，额外 `Source` 列保存首选本地路径或规范平台视频页；红心为 0/1，重新导入只增加红心，不清除原有收藏。M3U8 使用标准 `#EXTM3U`/`#EXTINF` 和路径/规范视频页，扩展注释 `#MELO-METADATA` 保留精确时长、专辑、ISRC 和红心；只有元数据的在线条目用 EXTINF + 注释保存，其他播放器可能忽略没有实际地址的条目，Melo 可无损重读这些字段。两种歌单文件通过原有 CSV/M3U 入口导入，限 16 MiB / 100,000 首；它们不承载完整历史/屏蔽/推荐反馈，完整恢复请用 JSON。音源地址不自动解析/下载。

Open **Library → Backup and migration** to export a versioned complete JSON backup or the current playlist/favorites/all tracks as CSV or M3U8. JSON v1 (schema 4) preserves all 11 metadata tables, including playlist ordering/pins, likes/bans, source and external identities, playback history/checkpoints, cooldowns, tags, positive/negative affinity, lyrics and palette caches. Credentials, keys, cookies, tokens, audio and artwork image bytes are excluded. Local paths are references; move or relink the actual files separately.

Restore validates the entire package in temporary SQLite, shows counts, and requires explicit confirmation. It is applied **at the next app launch**, before any player/history/background workers exist, under an exclusive library lease and a single SQLite transaction. An existing library receives an automatic `metadata-before-restore-<UUID>.json` safety backup in the app data directory. You can cancel a staged restore before restarting. SHA-256 detects changes between inspection and confirmation; invalid/future versions and broken identities/relationships fail without partial changes. Complete packages are bounded to 64 MiB / one million rows and never silently truncated.

CSV uses `Title,Artist,Album,ISRC,DurationMs,Loved` plus an optional `Source` column. M3U8 uses standard EXTINF and durable source pages/local paths, with `#MELO-METADATA` comments retaining exact metadata and likes. Metadata-only entries have no playable URL and may be ignored by other players; Melo reimports them. Both formats preserve order and add imported likes without clearing existing ones, use the CSV/M3U import entry, and are bounded to 16 MiB / 100,000 tracks. Use JSON for complete bans/history/recommendation state. Exports use synced same-directory temporary files and atomic replacement.


Speed Dial 与封面取色 / Speed Dial & artwork palette（P2.1）:

首页「管理固定」可固定最多 8 个已导入歌单，使用左右按钮排序或取消固定，点击磁贴进入对应曲库。顺序保存到 SQLite，并随完整 JSON 备份恢复；浏览器预览的磁贴明确标记为演示歌单。封面以 48×48 像素传入独立 worker，使用 Material Color Utilities 的 Celebi 量化、Score 选色与 HCT 亮暗主题生成氛围和 Glisse 配色；没有封面时沿用原创插画。缓存最多 64 份色板，封面切换会取消旧 worker。

Home → Manage pins lets you pin up to eight imported playlists, reorder them with arrow buttons, or unpin them. Tiles open the actual playlist. SQLite persists the order, including JSON backup/restore; browser preview tiles are explicitly labeled demos. A dedicated worker quantizes 48×48 artwork pixels with Material Color Utilities, scores a seed and generates HCT light/dark themes for the atmosphere and Glisse tokens. Original illustrations cover missing artwork. The in-memory palette cache holds 64 entries, and switching artwork cancels stale workers.

长列表始终只渲染可见窗口附近的行；浏览器验收实际加载 2,000 首并测量 120 帧滚动，再跳到最后一首和筛选中间曲目。滚动时暂用磨砂并暂停氛围漂移，停止至少 180 ms 且连续 3 个空闲帧后恢复完整折射；纯色/减少动态效果模式继续关闭光学效果。`docs/screenshots/p2-scroll-metrics.json` 保存这台 Linux 的实际帧间隔，不能据此宣称 Windows 硬件帧率。Linux 原生驱动另通过真实 GTK CSV 选择器导入 2,000 首并滚动截图。

Long lists render only nearby visible rows. Browser acceptance loads 2,000 tracks, measures 120 scrolling frames, then jumps to the final track and filters a middle track. Scrolling temporarily uses frost and pauses the atmosphere; full refraction returns after scrolling stops for at least 180 ms and three idle frames. Solid/reduced-effects modes keep optics off. Actual Linux frame intervals are recorded in `docs/screenshots/p2-scroll-metrics.json`; they do not establish Windows hardware performance. Native Linux acceptance separately imports 2,000 tracks through the real GTK chooser and captures scrolling.

顶栏 EN / 简中切换并记住界面语言，覆盖首页、曲库、搜索、账号、备份/队列/外观弹窗及原生文件选择标题。歌曲、歌单名和后端/上游原始诊断不翻译。The EN / 简中 control persists the interface language across Home, Library, Search, Accounts, backup/queue/appearance dialogs and native file chooser titles. Track/playlist names and original backend/provider diagnostics are preserved.

外观设置可选择深色 / 浅色，并独立记住液态玻璃 / 纯色。底色为近黑或干净白，仅右上角保留一小片 HCT 封面取色光晕；封面和磁贴不叠加玻璃或灰罩层，玻璃只用在播放胶囊、浮动按钮、选中态与弹窗。减少动态效果继续关闭光学和氛围。`docs/screenshots/clean-*.png` 包含 Chromium 深浅色/纯色，以及单独标明的真实 Linux 磨砂降级证据。

Appearance offers persisted Dark / Light independently of Liquid Glass / Solid. The near-black or white canvas has a small artwork-colored HCT glow in one corner. Artwork and tiles stay uncovered; glass belongs to the floating player, buttons, selection pills and dialogs. Reduced effects disable optics and atmosphere. `docs/screenshots/clean-*.png` records Chromium themes and separately labeled native Linux frost fallback.

## Lyrics / 歌词

播放胶囊右侧的麦克风按钮打开歌词页。本地同名 `.ttml` / `.yrc` / `.elrc` / `.lrc` 文件及音频内嵌 Lyrics/USLT 标签优先，随后读取 SQLite 缓存；只有点击「联网寻找歌词」才按 TTML/YRC → LRCLIB → 当前 YTM 曲目级联查询。逐词库先通过歌名、艺人、版本和时长保守核对网易云曲目身份，再查询 AMLL 的公开 TTML 文件与网易云 YRC；LRCLIB 先精确查询再搜索，歧义不自动绑定。没有时长的曲目不做跨平台自动匹配。BetterLyrics 的受限回源接口不调用，也不内置 Key。真实远端可用性与覆盖率仍需主人验证。

The microphone button opens Lyrics. Matching local `.ttml` / `.yrc` / `.elrc` / `.lrc` sidecars and embedded Lyrics/USLT tags take priority, followed by SQLite cache. **Find lyrics online** explicitly enables the TTML/YRC → LRCLIB → current YTM-track cascade. A conservative title/artist/version/duration check establishes Netease identity before querying the public AMLL TTML repository and Netease YRC; LRCLIB tries exact lookup before filtered search. Ambiguous or unknown-duration cross-platform results are skipped. Restricted BetterLyrics upstream retrieval is not called; no API key is bundled. Live coverage and provider availability remain owner verification.

歌词可点击跳转，翻译与正文分开显示；普通文本不伪造词时间。独立 rAF 读取播放时钟锚点，直接更新逐词渐亮和行滚动，不在 React state 中保存高频进度。支持暂停、前后 Seek、减少动态效果和深浅色/纯色；未找到歌词时显示空态。TTML 支持常用秒/毫秒/时钟表达式及 Apple/AMLL 文档时钟；不支持的帧/刻度时间和 sequential 容器会拒绝并继续级联。

Click a timed line to seek. Translation remains separate; plain lyrics receive no invented word timestamps. An independent rAF reads playback anchors and directly updates word highlights and line scrolling, with no high-frequency React state. Pause, forward/backward seeks, reduced motion and both color themes/solid mode are supported. The TTML parser supports common seconds/milliseconds/clock expressions and Apple/AMLL document timing; unsupported frame/tick expressions and sequential containers are rejected so lookup can fall back. Missing lyrics show an empty state.

联网查询为单槽，查询间隔至少 3 秒，未命中暂存 10 分钟；HTTP 超时 6 秒、响应上限 1 MiB、禁跳转。只有 YTM 末级读取 YTM Cookie，按域、路径与过期时间筛选后仅发往固定 YouTube HTTPS API；其余来源与离线读取不依赖密钥环。歌词缓存仍随原有完整 JSON 备份保存，不改变 schema 4。

Online lookups use a single slot, a three-second interval and a ten-minute negative cache. HTTP requests time out after six seconds, cap responses at 1 MiB and reject redirects. Only the final YTM tier reads YTM credentials; cookies retain domain/path/expiry scope and go only to fixed YouTube HTTPS API endpoints. Other providers and offline reading do not depend on the vault. Lyrics cache remains part of the existing schema-4 JSON backup.

系统媒体控制 / System media integration（P2.3）:

原生应用通过 souvlaki 0.9.3 接入 Linux MPRIS2 / Windows SMTC，展示歌名、艺人、专辑、实际解码时长和低频播放进度；支持系统播放/暂停/切歌/停止/Seek，以及 Linux Raise/Quit。事件带当前 load ID，沿用前端队列与原生播放线程，暂停期间不推进时钟。封面工作线程优先同名 PNG/JPEG/WebP，再读本地内嵌图片、已有安全缓存或受限 HTTPS 平台封面；统一生成不超过 512px 的本地 PNG。没有封面时使用应用图标，不冒充真实专辑图。转换/下载有大小和超时限制，不读账号凭据；系统媒体只获得本地文件。

The native app uses souvlaki 0.9.3 for Linux MPRIS2 and Windows SMTC metadata, actual duration/position and tagged transport/queue events. An independent worker converts local sidecars, embedded raster artwork or bounded platform HTTPS thumbnails into local PNGs (up to 512px); missing covers use the app icon. No credential access or signed audio URLs are involved. `pnpm test:desktop` calls real MPRIS over its private D-Bus, checks pause/seek/queue/stop/restart against real CPAL output, and verifies the converted WebP fixture's PNG bytes and dimensions.

Windows-only tauri-plugin-decoration 3.0.5 owns measured Snap Layout controls, starts hidden with native decorations, activates after frontend mount, and restores/reveals a native frame on failure. A ten-second startup watchdog also reveals the window if hydration fails. Linux retains its verified custom controls. A vendored MIT package changes only its incompatible Linux GTK manifest pin; see `src-tauri/vendor/PATCHES.md`. Windows 10/11 lock screen/SMTC artwork, Snap hover and 100/125/150/200% mixed-DPI monitor moves remain **pending owner verification**; cross-compilation and CI builds do not establish those hardware checks.

Windows 装饰插件只在主窗口获得能力；YTM 远端登录窗口不使用该能力。真实锁屏/媒体浮窗、Snap Layout 和多 DPI 尚待主人实机验证。


音频处理 / Audio processing（P2.4 第一部分）:

播放条的「音频设置」可开关曲目响度均衡，偏好本地保存，默认开启。本地 ReplayGain track gain 优先，随后读取 R128 Q7.8 标签（从 −23 LUFS 基准换算到 −18 LUFS）；没有标签时在加载线程用 EBU R128 / BS.1770 integrated gating 测量到 −18 LUFS。增益上限 +20 dB，以测得的过采样真峰值保留 −1 dB 余量，并限制最终数字样本；这不是带 lookahead 的真峰值砖墙限幅器。静音、短片段和无效标签不产生无限增益；开关平滑约 10ms。测量只留内存，不修改音频或 schema-4 / JSON-v1 元数据。

The playback bar's **Audio settings** toggles per-track normalization, enabled by default and persisted locally. Local ReplayGain tags take precedence, then R128 Q7.8 tags are adjusted from the −23 LUFS reference to −18 LUFS. Untagged PCM is analyzed on the loading worker with integrated EBU R128 gating. Gain is bounded to +20 dB and constrained by measured true peak with −1 dB headroom; final samples are clipped to the digital range. This is static peak protection, not a lookahead true-peak limiter. Silence, short clips and malformed tags receive safe fallbacks. A 10ms gain ramp smooths mode changes. Files and portable library metadata are unchanged.

rubato 的有界 sinc 重采样代替最近邻取样，扣除滤波延迟、冲洗内部尾部、按有理帧数输出；支持单/双声道 8–384 kHz 输入，本轮不新增环绕声 downmix。当前本地队列预解码一首（128 MiB 上限），接在同一 CPAL 输出流尾部，准备好才无缝衔接；换队列、暂停、Seek、停止与陈旧回包有独立保护。在线源保持按需加载，不在后台读 Cookie/匹配/下载。自动衔接先完成旧 history session，再登记新 load ID 与 MPRIS/SMTC 元数据；高频播放钟仍不进 React。

Bounded rubato sinc resampling replaces nearest-frame sampling, compensates filter delay, flushes internal padding and preserves the exact rational output length. Mono/stereo input at 8–384 kHz is supported. One upcoming local queue item is predecoded, capped at 128 MiB PCM, and appended to the same CPAL stream when ready. Remote sources stay lazy. Queue changes and seeks cancel stale speculation; automatic transitions retain separate load IDs, history sessions and media metadata without a frontend reload. Since 0.1.18, an original bounded EBML pass reads explicit WebM DiscardPadding and trims the associated Opus packet; live-container coverage remains pending. `pnpm test:audio` records a real +0.2 → −0.3 synthetic probe through its isolated null sink and checks for inserted silent frames; `pnpm test:desktop` validates natural local auto-advance and durable completed history. Windows hardware listening remains pending.

YTM 搜索与音源解析现优先使用原创 Rust Innertube 路径，动态读取客户端版本；需要签名/`n` 处理或登录时回退到 yt-dlp + 独立 Deno。远程 HTTP 音源由有界临时流直接交给 Symphonia，按需请求音频范围，不再先复制整条压缩音频到内存；解码 PCM、压缩字节数与请求时长仍有限额，WebM 的显式尾部 padding 检查会先扫描容器元数据。匿名搜索不读取凭据；音频直链仍不落盘。实现、验证与限制见 [YouTube adapter](docs/YOUTUBE_ADAPTER.md)。独立 BotGuard/PO-token 生成器、可选 JS plugin 与私有 GitHub/WebDAV 元数据同步仍待做，整项 P2.4 未标完成。

YTM search and resolution now try an original Rust Innertube adapter with a dynamically discovered client version, then fall back to yt-dlp + external Deno for signatures, `n` challenges or login. Anonymous search does not open the vault; temporary audio URLs are never persisted. See [adapter behavior and limits](docs/YOUTUBE_ADAPTER.md). An original BotGuard/PO-token generator, optional JS plugins and GitHub/WebDAV metadata sync remain pending.

自建音源 / Self-hosted sources：账号页现可连接 OpenSubsonic/Navidrome 与轻量 HTTP 源，
搜索导入最多 50 首并参与懒匹配/播放兜底；配置加密、原始音频优先，备份只含不带凭据的稳定身份。
协议、限制与英文说明见 [docs/SELF_HOSTED_SOURCES.md](docs/SELF_HOSTED_SOURCES.md)。
Real server accounts and Windows listening remain pending owner verification.

自动更新 / Automatic updates：启动时和每 6 小时自动检查，后台下载并验证签名；
准备完成后点击“重启更新”安装。外观设置中可关闭自动更新。Windows 使用 passive NSIS，
无需重新手动下载安装包。签名密钥不进仓库；main 的版本变化会触发签名 Release 和 latest.json。
公开 Release 的更新地址为 `https://github.com/augustlies/melo-desktop/releases/latest/download/latest.json`，
客户端匿名读取，无需 GitHub 账号或 PAT。原生 Windows 更新/重启仍待实机验证。

The app checks at startup and every six hours, downloads a signed update in the
background, and waits for **Restart to update** before installing. Appearance
settings can disable updates. Windows uses the passive NSIS installer and restarts
after installation. Version changes on main publish signed releases with latest.json.
The public GitHub Release endpoint is readable anonymously; no GitHub account or PAT
is required. Native Windows installation/restart still needs hardware verification.
See [docs/UPDATES.md](docs/UPDATES.md) for release/key rotation and verification notes.

0.1.18 improves WebM Opus endings using explicit DiscardPadding metadata. The original 250ms WebM fixture now decodes to exactly the same PCM as its Ogg Opus counterpart; native playback tests also require a 250ms duration. Live streams and Windows physical listening remain pending verification.

0.1.18 按 WebM 明确的 DiscardPadding 修整 Opus 尾部。原创 250ms WebM 与 Ogg Opus 夹具逐采样一致，原生播放也断言 250ms 时长；真实在线流和 Windows 物理听感仍待验证。

0.1.20 makes slow HTTP loads cancellable while waiting for initial, Range and reconnect headers. All requests share the original load deadline, position queries stay local, and the decoder can read small available ranges without a 512 KiB prefetch barrier. PCM is still decoded before playback; live providers and Windows physical listening remain pending.

0.1.21 用 64 KiB 有界缓冲合并 WebM 元数据扫描的小包读取与跳转，并修复 Range 尾部单块响应未唤醒读取的问题。大负载仍跳过、取消和尾部修整仍逐项校验；不保证真实上游立即 Ready。

0.1.21 batches WebM metadata reads/skips through a bounded 64 KiB buffer and fixes blocked readers after one-chunk Range responses. Large payloads are skipped, cancellation and explicit padding validation remain active. This does not establish instant Ready or live/Windows listening acceptance.

0.1.22 在临时文件写入前严格检查远程压缩音频限额，未知长度/分块响应也不能多写一个数据块。恰好达到 512 MiB 的合法文件可以正常返回 EOF；等待未知长度结尾仍受同一加载取消与总时限约束。

0.1.22 enforces the compressed-audio ceiling before temporary-file writes, including unknown-length and chunked responses. Exact-limit resources return EOF normally; waiting for an unknown-length ending retains the same cancellation generation and total deadline.

0.1.23 在远程 WebM 尾部校验后暂停无关缺口回填，解码器读到缺口时再继续下载。8 MiB Void 合成夹具扫描/闲置只需 2 次请求，含解码回看共 3 次；12,000 帧 PCM 与原始夹具逐样本一致。完整 padding 校验、加载取消和总时限保留；不代表真实上游秒开或 Windows 物理听感验收。

0.1.23 defers unrequested gap downloads after remote WebM tail validation, resuming when the decoder reads a missing range. An 8 MiB Void fixture uses two requests for scan/idle and three including decoder lookbehind, with all 12,000 PCM frames matching the original. Full padding validation, cancellation and the load deadline remain active; live readiness and Windows physical listening remain pending.

0.1.24 将远程加载的取消监视器移到共享异步运行时，切歌时无需等待专用监视线程退出。256 次合成 HTTP 加载回归验证连接关闭、临时缓存删除和任务所有者释放；Linux 的 64 路并发监视器不再增加 64 个系统线程。真实上游与 Windows 物理听感仍待验证。

0.1.24 moves remote-load cancellation monitors onto the shared async runtime, avoiding per-source watcher threads and blocking joins when switching tracks. A 256-load synthetic HTTP regression verifies socket closure, temporary-cache removal and owner release; 64 concurrent monitors no longer add 64 Linux OS threads. Live providers and Windows physical listening remain pending.

0.1.25 限制快速切歌时的后台解码并发：前台加载与本地下一首预解码各用一个工作线程，只保留最新待处理任务。Stop、Seek 和退出清除相应待处理任务；过期 Load/Stop 及失败回退的旧结果按 generation 丢弃，解码 panic 可恢复为错误。32 次合成 HTTP 回归覆盖停住的响应头/正文、Stop、保留原始加载 ID 的暂停回退及 404 后重试；这些不是线上或物理听感验收。

0.1.25 bounds blocking decode concurrency during rapid track changes: foreground loading and local next-track speculation each use one worker with only the latest pending job. Stop, Seek and shutdown clear the relevant pending jobs; generations reject stale Load/Stop commands and old same-ID fallback results, and decoder panics become recoverable errors. A 32-load synthetic HTTP regression covers stalled headers/bodies, Stop, paused same-ID fallback and recovery after HTTP 404; live and physical listening remain pending.

另修复永久取消被 `read_exact` 当作可重试中断、使旧解码循环不退出的问题；取消现在在媒体读取边界立即终止。Also fixes cancelled decoding that could retry forever: permanent cancellation is terminal at the media-reader boundary.

0.1.26 将 OpenSubsonic/HTTP 自建音源的播放解析与音频读取迁入可取消的有界临时流，不再先整包复制压缩音频。元数据、音频响应头/正文与 Range 请求共用加载代次和 30 秒总时限；鉴权只发往已配置同源，拒绝重定向，签名/鉴权查询不进入流日志。两种协议的合成 WebM 测试只读取 135,411 字节便跳过 8 MiB 空洞，12,000 帧 PCM 与原始夹具相同。仍先完成 PCM 解码再播放；系统密钥环调用、真实服务器和 Windows 听感不属于这些测试的覆盖范围。

0.1.26 moves OpenSubsonic/HTTP playback resolution and audio reads into cancellable bounded temporary streams, removing the full compressed-audio copy. Metadata, media headers/bodies and Range requests share the initiating generation and a 30-second total deadline. Authentication stays on the configured origin, redirects are rejected, and stream diagnostics redact signed/authentication queries. Synthetic WebM tests for both protocols skip an 8 MiB hole with 135,411 transferred bytes and reproduce all 12,000 PCM frames. Playback still waits for PCM decoding; OS keyring calls, live servers and Windows physical listening remain outside this fixture coverage.


0.1.27 为账号页的自建音源检查/搜索导入增加取消；离开账号页也会取消。响应头、正文和入库前检查共用操作代次及30秒总时限，后台结束后才能重试；已提交的导入仍报告成功。同源鉴权、禁重定向与2 MiB JSON上限保留。系统密钥环调用仍不可抢占；真实服务器与Windows实机验证待主人完成。

0.1.27 adds cancellation to self-hosted connection checks and search imports on the accounts page, including cancellation when leaving that page. HTTP headers, bodies and precommit checks share the operation generation and 30-second total deadline; retry waits for worker completion, and committed imports still report success. Same-origin authentication, disabled redirects and the 2 MiB JSON limit remain enforced. OS keyring calls remain uninterruptible; live-server and Windows hardware verification are pending.

0.1.28 让曲库「停止补齐」真正取消正在等待的自托管搜索，并在原工作结束后放开重试。取消后的搜索结果不会继续绑定音源、标记失败或启动下一次搜索；已提交的有效绑定保留。其他平台/系统密钥环的当前阻塞调用仍可能等待返回，前台点播解析不在本轮取消范围内。

0.1.28 connects the library's Stop matching action to pending self-hosted HTTP requests and releases retry only after the worker finishes. Late results cannot add bindings, mark a cancelled track failed or start another search; already committed bindings are retained. Other platforms and OS keyring calls can still wait for their current blocking operation. Foreground playback resolution is outside this cancellation change.
