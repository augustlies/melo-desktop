# 施工进度 / Handoff

Status: IN PROGRESS — P0 in progress. Repository started empty (only TASK.md and docs/RESEARCH.md existed). No acceptance item is marked complete until its full stated verification passes.

## 验收清单

### P0 — 工程骨架、原生音频与双端构建
- [ ] P0.1 Tauri 2 + React/TypeScript/Vite + Tailwind v4 + glisse toolchain; Rust dependencies pinned/checked, no openssl-sys.
- [ ] P0.2 Linux Tauri dev launch, frameless drag region, floating glass player, SQLite V1 WAL initialization.
- [ ] P0.3 yt-dlp + JS runtime packaging; YTM/Bilibili/local decode and native play/pause/seek checks.
- [ ] P0.4 Windows release workflow and NSIS CI artifact; Windows installation/audio owner verification pending.

### P1 — 推荐、多账号、迁歌
- [ ] P1.1 Encrypted credential vault and >4 KB Windows credential round-trip (owner verification pending).
- [ ] P1.2 YTM login + Spotify PKCE and library synchronization (live credentials/Windows verification pending).
- [ ] P1.3 Playlist import, lazy matching, fallback provider and matcher tests.
- [ ] P1.4 ListenBrainz recs and deterministic reranker/cooldown tests.
- [ ] P1.5 JSON/CSV/M3U8 portability export/import and restore tests.

### P2 — 视觉、歌词、系统集成、扩展
- [ ] P2.1 Speed Dial, palette worker, virtualized library, solid/glass switch and screenshots.
- [ ] P2.2 Lyrics cascade and independent rAF word synchronization.
- [ ] P2.3 SMTC/MPRIS metadata/PNG artwork and Windows Snap Layout (owner verification pending).
- [ ] P2.4 ReplayGain/gapless/resampling, rustypipe fallback, OpenSubsonic, plugin/sync options.

## 本轮完成
- 按要求重读 `TASK.md`、`PROGRESS.md` 与 `docs/RESEARCH.md` 第五章 5.1–5.4，沿 P0 顺序推进。
- 配置 Rust stable 1.100.1、Clippy 与 Debian Tauri 构建依赖；添加 Tauri v2 CLI 和单 crate `src-tauri/` Rust package、Tauri 配置、无边框主窗 capability 与应用图标。
- 实现 SQLite V1 初始迁移：应用数据目录自动建库、WAL、foreign keys、schema version 与幂等初始化；加入临时文件数据库测试。
- 新建独占前端边界 `src/lib/ipc.ts` 与带 request ID 的原生 `app_status` command。未让组件直接调用 Tauri API。
- 为项目 `.gitignore` 添加 Rust 构建产物与生成目录忽略项。
- 本轮继续 P0.1：锁定 `symphonia 0.6.1`（AAC/FLAC/MP3/Ogg/Vorbis/WAV 等）、`opus-decoder 0.1.1`、`cpal 0.18.0`（Linux PipeWire/PulseAudio）、`stream-download 0.16.1`（关闭默认 TLS，启用 rustls）及 `tauri-plugin-shell 2.6.0`；注册 shell 插件。更新并提交 Cargo.lock。
- 为补齐本机音频构建环境安装 ALSA、PipeWire、PulseAudio 开发头文件。后续运行检查可成功编译上述依赖。

## 验证与环境情况
- `cargo check --manifest-path src-tauri/Cargo.toml`: 通过（包含本轮新加的 Rust 音频、rustls 流下载与 shell 插件依赖）。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: 通过；Cargo 额外提示四个尚未进入 Rust 模块的新增依赖暂未被 crate 引用，待音频模块落地时消除。
- `cargo test --manifest-path src-tauri/Cargo.toml`: 通过，1 个 SQLite 初始化测试。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: 通过。
- `cargo tree --manifest-path src-tauri/Cargo.toml`: 无 `openssl-sys`；当前仅 SQLite/Tauri 基础依赖，还未加入音频/网络/Sidecar 依赖。
- `pnpm build` 与 `pnpm test`: 通过（1 file, 2 tests）。
- `pnpm tauri build`: 通过，生成 Debian 和 RPM 安装包。初始默认 AppImage 打包因缺少工具所需方形图标失败；暂把 Linux targets 收敛到可成功生成的 deb/rpm。
- 本机没有屏幕/桌面会话，也没有声卡；`pnpm tauri dev` 运行态、拖拽/玻璃控件、Playwright 截图与真实音频仍未验证。Windows release/CI 还未创建和执行，Windows 安装及 WASAPI 待主人实机验证。

## 决策 / 坑
- 配置了 Rust stable 并装齐 Linux WebKitGTK 4.1、librsvg 等 Tauri 开发依赖，已消除上一轮 Rust 未配置的阻塞。
- 暂不勾选 P0.1 / P0.2：依赖锁定清单（symphonia/cpal/opus/stream-download/shell plugin）、glisse 使用边界内的浮动播放器接入与 Linux GUI dev 验证仍未完成；数据库建库本身具备自动化验证。
- P0.3/P0.4 与所有 P1/P2 项均未开始/未验收。未引入音频测试素材或第三方专有素材，无密钥、Cookie、token，也未添加 LICENSE。

## 下一轮
1. 继续 P0.1/P0.3：落地 Rust audio 模块基础（Symphonia 解码测试、CPAL 输出边界、命令通道），让当前锁定的音频依赖真实进入实现；检查 Opus 解码桥接方式，避免误以为 `opus-decoder` 自动集成进 Symphonia。
2. 继续 P0.2：把 glisse 组件限制在 `src/components/glass/` 并用于底部悬浮播放条，完善拖动 CSS/按钮权限；尝试 Tauri dev 并记录 GUI 环境限制。
3. 此后按序做 yt-dlp/JS runtime sidecar 与 Windows CI/release；未通过完整验收的 checklist 一律保持未勾选。
