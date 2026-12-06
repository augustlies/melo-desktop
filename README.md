# Melo Desktop

A private, local-first desktop music player inspired by Melo. The application is being built with Tauri 2, React, TypeScript, Vite, Tailwind CSS 4, and a modular Rust backend.

桌面音乐播放器，基于 Tauri 2、React 和 Rust 构建。已打通本地文件选择、yt-dlp 搜索/链接解析与原生播放、暂停、Seek、切歌；浏览器仅为界面预览。新增液态玻璃播放胶囊、封面氛围、队列和外观弹窗，支持纯色与系统减少动态效果降级。首页磁贴/推荐曲目仍为演示内容，本地导入的队列暂只在本次会话保留。真实 YTM/B 站访问可能要求登录或触发风控，尚未验收。

> Early development: native local playback and provider search/resolve are connected to the UI; browser playback is only a visual preview. Glisse supplies optical refraction on Chromium and a frosted fallback on WebKitGTK. Home recommendations and pinned tiles remain demo content; imported queues are currently session-only. Live providers, Windows installation/audio and physical output still need verification. See [PROGRESS.md](PROGRESS.md).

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
pnpm test:desktop # Linux: Xvfb, D-Bus, Openbox, xdotool, xprop, xwininfo, scrot
```

`test:desktop` launches `pnpm tauri dev` in a dedicated display and D-Bus session, uses a temporary app data directory, checks drag/maximize/minimize/close with real pointer events, and inspects the initialized SQLite schema/WAL. It does not verify audio output. Browser and Linux native screenshots are stored under [docs/screenshots](docs/screenshots/).

`test:desktop` 在独立显示与 D-Bus 会话中启动桌面程序，使用临时数据目录，实际点击验证窗口控制与拖拽，并检查数据库初始化；不验证音频。玻璃/纯色切换在标题栏，跟随系统减少动态效果设置自动降级。数据库会将旧版两表骨架升级到完整曲库结构（schema 2），保留已有曲目与音源路径。

This repository does not include any provider credentials or copyrighted audio. Configure your own accounts/keys only in the application when those integrations are implemented. No project license has been selected yet.

凭据仓库 / Credential vault（P1.1）:

Rust 后端现提供信封加密仓库：Windows Credential Manager / Linux Secret Service / macOS Keychain 只保管随机 **32 字节**主密钥，Cookie 与 Spotify token 写入应用数据目录的 `auth/secrets.enc`（AES-256-GCM，每次写入使用新随机 nonce）。超过 4,000 字节的内容不会触及 Windows 单项凭据大小限制。文件先写同目录临时文件并同步，再原子替换；跨进程文件锁保护读改写。系统凭据库不可用、密钥丢失、文件篡改或版本不兼容时明确失败并保留原文件，绝不自动重建密钥或回退明文。Linux 运行需要已解锁的 Secret Service（如 GNOME Keyring）；启动应用不会主动解锁凭据库。凭据文件与主密钥必须一起保留，单独复制加密文件到另一台机器不能解密。

The Rust vault stores only a random **32-byte** AES key in the OS keyring and encrypts provider secrets in `auth/secrets.enc` under the app data directory. AES-256-GCM authenticates the version header and ciphertext, with a fresh random nonce per write. Updates use a synced, same-directory temporary file, atomic replacement and a process lock. Missing/locked keyrings, missing keys and damaged files fail explicitly without overwriting existing data or using plaintext storage. IPC offers save/delete/presence only; plaintext reads stay in Rust. Account login screens and provider use of these credentials are the next P1.2 task.

`pnpm test:vault` uses disposable Linux keyring/data directories on its own D-Bus session and tests a **10,522-byte synthetic Cookie across separate processes**, including update/delete. Ordinary `cargo test` runs failure-path unit tests and skips the native keyring tests. Windows CI explicitly runs the same restart test with a unique Credential Manager test entry and deletes that entry afterward:

```sh
cargo test --release --manifest-path src-tauri/Cargo.toml --test native_vault -- --ignored --exact native_keyring_restart --nocapture
```

Linux 自动化测试不会连接现有桌面 keyring；Windows 测试只使用随机命名的测试条目，不读取真实账号。Windows CI 已通过真实 Credential Manager 的 10,522 字节 Cookie 跨进程测试；Windows 10/11 实机凭据库验证仍待主人完成。

`pnpm test:audio` starts a private PulseAudio server and records the null sink monitor while the production CPAL engine plays original FLAC, MP3, Ogg Opus and WebM Opus fixtures. It checks play/pause/seek/switch/finish and validates non-silent PCM energy. It never connects to an existing desktop audio server. Physical PipeWire/WASAPI listening is separate owner verification.

`pnpm test:audio` 使用独立 PulseAudio socket 与空设备，录音确认生产 CPAL 管线确实输出 PCM，不会接触正在运行的桌面声音服务。音源和 PCM 暂为各 512 MiB 上限的整轨加载，尚非渐进播放；重采样为基础帧映射，WebM 尾部 padding 与高质量重采样/无缝衔接留待 P2。仅为 opus-decoder 0.1.1 关闭开发/测试构建的整数溢出检查，使其依赖的移位运算与 release 一致，应用代码仍保留检查和解码 panic 边界。
