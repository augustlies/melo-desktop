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
- P0.3 音频输出基础：新增 `src-tauri/src/audio/output.rs`，通过 CPAL 默认输出设备播放 f32/f64 输出流；增加 8 秒上限的交错 PCM 缓冲，队列满时拒绝写入，回调遇到缓冲竞争/欠载输出静音，支持清空并暴露设备采样率/声道信息。添加无声卡可运行的队列容量/排空单测。暂未接入独立播放器命令线程、解码器、重采样或声道布局转换，不代表播放闭环完成。
- 继续 P0.2：新增 `src/components/glass/GlassPlayButton.tsx`，让底部悬浮播放胶囊的主播放控件实际使用 glisse，并将依赖限制在 `src/components/glass/`；为低性能样式补上控件的纯色兼容。修正曲库曲目行中错误的 button 嵌套，改为可键盘操作的行容器。
- 为 Vitest 增加 glisse 需要的 `ResizeObserver` / `matchMedia` 测试环境 polyfill；保留真实组件渲染测试而非 mock 掉 glisse。
- 继续 P0.1/P0.3：在 `src-tauri/src/audio/decoder.rs` 实现基于 Symphonia 0.6.1 的容器/音轨探测与 f32 交错 PCM 解码入口，明确只能放在后续播放器工作线程调用；新增内存 WAV 与畸形输入测试，覆盖采样率、声道与样本转换。兼容核对发现报告中版本号相同但 Symphonia 0.6.1 API 与旧版差异明显，已按当前 AudioCodecParameters/TrackType/Option<Packet> 接口实现。将 `audio` 模块公开给后续音频引擎复用。
- 按要求重读 `TASK.md`、`PROGRESS.md` 与 `docs/RESEARCH.md` 第五章 5.1–5.4，沿 P0 顺序推进。
- 配置 Rust stable 1.100.1、Clippy 与 Debian Tauri 构建依赖；添加 Tauri v2 CLI 和单 crate `src-tauri/` Rust package、Tauri 配置、无边框主窗 capability 与应用图标。
- 实现 SQLite V1 初始迁移：应用数据目录自动建库、WAL、foreign keys、schema version 与幂等初始化；加入临时文件数据库测试。
- 新建独占前端边界 `src/lib/ipc.ts` 与带 request ID 的原生 `app_status` command。未让组件直接调用 Tauri API。
- 为项目 `.gitignore` 添加 Rust 构建产物与生成目录忽略项。
- 本轮继续 P0.1：锁定 `symphonia 0.6.1`（AAC/FLAC/MP3/Ogg/Vorbis/WAV 等）、`opus-decoder 0.1.1`、`cpal 0.18.0`（Linux PipeWire/PulseAudio）、`stream-download 0.16.1`（关闭默认 TLS，启用 rustls）及 `tauri-plugin-shell 2.6.0`；注册 shell 插件。更新并提交 Cargo.lock。
- 为补齐本机音频构建环境安装 ALSA、PipeWire、PulseAudio 开发头文件。后续运行检查可成功编译上述依赖。

## 验证与环境情况
- `cargo check --manifest-path src-tauri/Cargo.toml`: 通过（包含本轮新加的 Rust 音频、rustls 流下载与 shell 插件依赖）。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: 通过。本轮 Clippy 和 Cargo test 执行时仍有 Cargo manifest 提示 `cpal`、`opus-decoder`、`stream-download` 尚未被 crate 引用；这些依赖虽已锁定，但输出/Opus/流式输入适配尚未实现。
- `cargo test --manifest-path src-tauri/Cargo.toml`: 通过，当前包括 2 个解码器测试、1 个 CPAL PCM 队列测试与 1 个 SQLite 初始化测试（共 4 项）。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: 通过。
- `cargo tree --manifest-path src-tauri/Cargo.toml`: 无 `openssl-sys`（已包含音频、rustls 流下载及 Tauri shell 依赖）。
- `pnpm build`: 通过；`pnpm test`: 通过（1 file, 2 tests）。首次接入 glisse 时测试暴露 jsdom 缺少 `ResizeObserver`/`matchMedia`，已通过测试环境 polyfill 修复；渲染仍会输出 jsdom 未实现 canvas `getContext` 的提示，不影响两项测试通过。
- `pnpm tauri build`: 通过，生成 Debian 和 RPM 安装包。初始默认 AppImage 打包因缺少工具所需方形图标失败；暂把 Linux targets 收敛到可成功生成的 deb/rpm。
- 本机没有物理屏幕/桌面会话；使用 `timeout 45s xvfb-run -a pnpm tauri dev` 冒烟通过：Vite ready、Tauri Rust app 编译完成并启动，进程持续运行至预期 timeout（124）后终止。该方式只证明启动无崩溃，不验证视觉/拖拽/玻璃交互；Playwright 截图仍未做。无声卡，CPAL 真实输出、Windows release/CI 及 WASAPI 仍未验证，Windows 安装待主人实机验证。

## 决策 / 坑
- 本轮 Symphonia 编译验证暴露其 0.6.1 API 与旧示例不同（AudioDecoderOptions、AudioCodecParameters、TrackType、`next_packet() -> Option<Packet>`），实现已适配实际锁定依赖；单测通过。解码器目前整段解码到内存，适用于确定性验证/原型，不作为长音频实时流播放方案；本轮建立 CPAL 有界输出队列，但还未实现播放命令线程与 decoder -> output 管线。
- 本轮格式化也整理了 `src-tauri/src/db/mod.rs` 原有行宽，未改变数据库行为。
- 配置了 Rust stable 并装齐 Linux WebKitGTK 4.1、librsvg 等 Tauri 开发依赖，已消除上一轮 Rust 未配置的阻塞。
- 暂不勾选 P0.1 / P0.2：虽然本轮已把 glisse 用于底部播放按钮，但音频依赖仍有未使用项，且 `pnpm tauri dev` Linux GUI 运行态、窗口拖拽/真实玻璃效果尚未验证；数据库建库本身具备自动化验证。
- P0.3/P0.4 与所有 P1/P2 项均未开始/未验收。未引入音频测试素材或第三方专有素材，无密钥、Cookie、token，也未添加 LICENSE。

## 下一轮
1. 继续 P0.3：实现独立播放器线程/命令通道，把解码器输出以设备采样率/声道格式喂给 CPAL 队列；落实暂停、恢复、Seek、切歌及避免整轨解码驻留内存的流式策略；评估 Ogg Opus 解码支持并明确 `opus-decoder` 与 Symphonia 的桥接。当前主机没有声卡，播放运行态需标记待主人验证。
2. 继续 P0.2：补充 glisse 浮动播放条其余小面积控件与应用 drag region 权限校验；尝试 Tauri dev 并记录 GUI 环境限制。
3. 此后按序做 yt-dlp/JS runtime sidecar 与 Windows CI/release；未通过完整验收的 checklist 一律保持未勾选。
