# Melo Desktop

A private, local-first desktop music player inspired by Melo. The application is being built with Tauri 2, React, TypeScript, Vite, Tailwind CSS 4, and a modular Rust backend.

桌面音乐播放器，基于 Tauri 2、React 和 Rust 构建。当前已完成工程骨架、无边框窗口、玻璃/纯色控件与 SQLite 曲库表结构。界面中的音乐仍为演示数据；原生音频引擎和 yt-dlp 接口尚未与界面打通，不代表已能完整听歌。

> Early development: the desktop shell, window controls and SQLite library schema work. The UI uses demo tracks; the native audio engine and yt-dlp commands are not yet connected to the player UI. See [PROGRESS.md](PROGRESS.md) for verified features and remaining work.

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
pnpm test:desktop # Linux: Xvfb, D-Bus, Openbox, xdotool, xprop, xwininfo, scrot
```

`test:desktop` launches `pnpm tauri dev` in a dedicated display and D-Bus session, uses a temporary app data directory, checks drag/maximize/minimize/close with real pointer events, and inspects the initialized SQLite schema/WAL. It does not verify audio output. Browser and Linux native screenshots are stored under [docs/screenshots](docs/screenshots/).

`test:desktop` 在独立显示与 D-Bus 会话中启动桌面程序，使用临时数据目录，实际点击验证窗口控制与拖拽，并检查数据库初始化；不验证音频。玻璃/纯色切换在标题栏，跟随系统减少动态效果设置自动降级。数据库会将旧版两表骨架升级到完整曲库结构（schema 2），保留已有曲目与音源路径。

This repository does not include any provider credentials or copyrighted audio. Configure your own accounts/keys only in the application when those integrations are implemented. No project license has been selected yet.
