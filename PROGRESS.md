# 施工进度 / Handoff

Status: IN PROGRESS — P0.1/P0.2 已验收，继续 P0.3。Windows NSIS CI 已产出安装包；Windows 实机/真实账号/音频硬件验证仍待主人进行。

## 本轮完成（2026-12-07，北京时间：P0.1/P0.2 验收）
- 远端最终验收：代码提交 `8c4ab98` 对应 [CI run 47683980616](https://github.com/augustlies/melo-desktop/actions/runs/47683980616) 全绿，Frontend checks、Rust checks (Linux)、Windows NSIS build 均成功；上传 `melo-windows-nsis`、`melo-browser-evidence` 与 `melo-native-linux-evidence` artifacts。Linux runner 日志确认 23 项 Rust tests 通过，实际拖拽从 (120,90) 到 (200,130)，最大化/还原/最小化/关闭/SQLite 检查均通过。末尾仅文档交接提交使用 `[skip ci]`，不重复构建已验证的相同代码。
- 先读取 TASK.md、PROGRESS.md、RESEARCH 第五章及当前 Actions：最近三次（截至 `47680277037`）均全绿，未继续盲修已有 CI。通过 skill-installer 从 `0kzh/glisse/skills/glisse` 安装并阅读官方 glisse 指南（与报告要求的 skills 安装来源相同），依据实际 API 使用 `size="sm"`、`icon` 和 `--lg-*` 变量，移除直接覆盖玻璃按钮材质的样式。P0.1 是依赖/工具链验收，不因 Opus 尚未接入而继续挂起；Opus 实播属于 P0.3。
- 完成无边框窗口的最小化、最大化/还原、关闭按钮及对应最小权限；原生操作统一通过 `src/lib/ipc.ts`。修正标题栏子元素拖拽标记，预览模式禁用原生窗口按钮，错误可重试且操作序号阻止旧错误覆盖新状态。
- 增加玻璃/纯色切换与本地持久化，跟随系统减少动态/透明效果自动降级；纯色模式卸载 glisse 按钮效果、停止背景模糊，保留键盘操作。滚动区加 CSS containment，900×600 最小窗口不再把播放条挤出窗口；Vite 忽略 Rust 构建目录且端口冲突时明确失败。
- 原生运行检查发现旧 V1 只有 `schema_migrations/tracks` 两张骨架表，与研究 5.2 不符。新增 `002_library_schema.sql` 补齐全部九张业务表与索引，并事务迁移旧曲目、音源路径、时长与时间戳。旧 V1 保留为历史迁移，当前 user_version=2；每个连接启用 WAL、foreign_keys、synchronous=NORMAL 和 busy_timeout。测试覆盖旧库保留、重复初始化、外键拒绝孤儿、唯一约束、级联清理、未来版本拒绝降级。
- 新增 `pnpm test:desktop`：独立 Xvfb + Openbox + D-Bus + 临时 XDG 数据/配置目录启动真实 `pnpm tauri dev`，通过 xdotool 真正拖动窗口、点击最大化/还原/最小化/关闭，查询实际生成 SQLite 的表、schema=2 与 WAL；所有这些验收通过。没有接触现存显示会话/其他服务。GTK/Xvfb 的标题栏双击最大化实验未通过，保留已验证的自定义最大化按钮，不宣称双击验证成功；后续 Windows/Snap Layout 验证需关注该行为。
- 新增 3 项 Playwright Chromium 行为验收（玻璃/纯色持久化、键盘播放按钮、系统偏好动态切换、最小窗口与滚动可达性）；Vitest 修正跨测试残留的 DOM，增加窗口命令/失败/过期错误及纯色交互测试。保存并目视核对 `docs/screenshots/p0-home-glass.png`、`p0-home-solid.png`、`p0-native-linux.png`。尚未实现的曲库/播放/歌词/设置页不伪造截图。
- CI 纳入 Chromium 浏览器验收与独立 Linux 原生窗口验收，上传对应截图/失败证据；README 补齐中英双语桌面构建及验证命令，并明确 UI 仍为演示数据、尚未与音频 IPC 打通。AGENTS.md 补入研究要求的 P0→P2 验收清单，P0.1/P0.2 勾选。
- 本地已通过：Rust fmt/Clippy、23 项 Rust tests、`pnpm build`、7 项 Vitest、3 项 Chromium tests、`pnpm test:desktop`、`pnpm tauri build`（deb/rpm），依赖树无 openssl-sys/FFmpeg；Windows MSVC `cargo xwin check` 也通过。保留既存 `opus-decoder` 未使用 manifest 提示与 jsdom canvas 提示，均非失败。首个推送 `2e718b8` 的 run `47683288830`：前端和 Windows NSIS 均成功；Linux fmt/Clippy/23 项测试均通过，但原生测试在“单次大幅移动指针”的拖拽步骤失败（已读取 job 日志并下载失败截图，界面与数据库正常）。改为先以真实最大化/还原反馈确认 WebView 可交互、激活窗口后发送连续小步鼠标事件，并输出前后坐标；本地重跑所有原生检查成功。测试仍要求实际窗口移动 ≥50px，没有改为直接调用窗口移动 API 充当拖拽验收。修复后的 CI 已全绿，见本节首条记录。

## 本轮完成（2026-12-07）
- 继续 P0.3 音频解码安全性：整曲解码原先没有 PCM 输出上限，512 MiB 的在线压缩音频可能膨胀成远大于输入的内存占用。本轮为 Symphonia 解码增加 512 MiB f32 PCM 上限，在追加每个 packet 解码结果前以 checked arithmetic 预检并返回明确的 `PcmLimitExceeded` 错误；限制同时覆盖本地文件与在线流，未触及 Tauri IPC/引擎锁行为。新增低额度上限拒绝与边界额度成功测试。
- 按 TASK.md 新增的 01:10 交接使用已配置的 `gh` 查询私有 Actions 并读取 job 日志：旧 run `47676968833`、`47677423518` 的 Windows NSIS 均在 sidecar staging 失败，日志确认 PowerShell 7 的 `Expand-Archive` 内部仍调用不可用的 .NET `ExtractToDirectory` 三参数重载。改用系统内置 `tar -xf <zip> -C <dir>` 后，最新 run `47677782468` 全绿：Frontend checks、Linux Rust checks、Windows NSIS build 均成功；Windows 构建已上传 artifact，下载核对 `Melo_0.1.0_x64-setup.exe`（58,840,605 bytes）。P0.4 仍不勾选：CI/安装包工作流已确认，但 Windows 10/11 实机安装启动与 WASAPI 发声需主人验证。Linux 本地 `pnpm tauri build` 也已通过；PCM 上限只限制峰值内存，在线链路仍为有界整轨下载和整轨解码，不是渐进播放。

## 本轮完成（2026-12-07）
- 按 TASK.md 新增的 01:05 交接读取仓库外 `/root/work/md-ci/latest-ci-failure.txt`，基于真实 GitHub Actions 错误修复 P0.4：Windows PowerShell 改用 `Expand-Archive -Path ... -DestinationPath ... -Force`，不再调用不存在的 ZipFileExtensions 三参数重载；Linux Rust job 在 clippy/test 之前安装 pnpm 依赖并 `pnpm build`，保证 Tauri `generate_context!()` 所需 `dist/` 存在。
- 安装 cargo-xwin、LLVM/LLD 与 MSVC CRT，并通过 `PATH=$HOME/.local/bin:$PATH cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc`。首次交叉检查另发现仓库缺少 Windows 必需的 `src-tauri/icons/icon.ico`；从现有仓库图标 PNG 派生包含 16–256px 六尺寸的 ICO 并纳入版本控制后，Windows MSVC Rust `cargo check` 成功。该检查不是 Windows NSIS 构建或安装测试。
- Sidecar staging 的 Node 语法检查与 Linux x64 实际下载/执行验证通过（yt-dlp `2026.12.06`、Deno `2.9.8`）。本机没有 `gh`，也没有私有 Actions 授权，故修复后的 Windows runner 与远端 CI 尚不能确认，P0.4 不勾选。
- 验证通过：`cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`、`cargo test --manifest-path src-tauri/Cargo.toml`（18 tests）、`pnpm build`、`pnpm test`（2 tests）、`cargo tree` openssl-sys 门禁及 Windows `cargo xwin check`。Cargo 仍提示验收预锁定但未集成的 `opus-decoder` unused manifest dependency；Vitest 的 jsdom canvas 提示仍存在，不影响通过。
- 本轮仅修 CI 缺陷与补齐 Windows 图标/本地交叉编译环境，不代表 P0.1–P2 验收完成；所有清单状态维持原样。Linux `pnpm tauri build` 本轮未重跑。

## 验收清单

### P0 — 工程骨架、原生音频与双端构建
- [x] P0.1 Tauri 2 + React/TypeScript/Vite + Tailwind v4 + glisse toolchain/skill; Rust dependencies pinned/checked, no openssl-sys.
- [x] P0.2 Linux Tauri dev launch, pointer-verified frameless drag/window controls, floating glass control with solid fallback, complete library schema/WAL (legacy V1 → schema 2), Chromium/native screenshots.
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
- P0.4 CI 红灯继续跟进（本地通过，远端状态待确认）：把 Sidecar staging 下载由依赖各 runner 上 `curl` 的外部进程改为 Node 22 原生 `fetch` 流式写盘；保留 GitHub release 重定向、固定 URL、最多 4 次重试和 15 分钟单次超时，检查 HTTP 状态/响应体/空文件并在失败时清理残片。这样规避 Windows runner 上 curl 版本/行为差异，也避免把约 40 MB Sidecar 整体载入内存。Linux 实际下载 yt-dlp 2026.12.06 与 Deno 2.9.8 成功。完整本地检查通过（18 Rust tests、2 前端 tests，`pnpm tauri build` 生成 deb/rpm）。无 `gh` 或 Actions 网页/凭据渠道，无法确认之前具体失败日志或本次远端结果；P0.4 不勾选，Windows NSIS artifact/runner 尚未确认。
- P0.3 在线流超时与取消完善：`stream-download` 改用显式 rustls reqwest client，设置 10 秒连接超时、30 秒请求/读取上限和 5 秒重试窗口；读取阶段额外由取消 watcher 实施硬截止并触发 stream cancellation，避免服务端停发数据时阻塞音频工作线程。新增 localhost 慢响应测试验证超时返回，并保留正在下载时 generation 取消测试。当前测试覆盖初始化后的读取超时；DNS/连接超时与超时期间的新播放控制仍需专项验证。真实网络源播放、渐进解码及声卡验证未完成，P0.3 不勾选。
- P0.3 在线加载线程隔离：将在线下载与整轨解码从专用音频引擎控制循环移至独立工作线程，完成后通过内部命令回传结果；新的 Load 会清除旧解码音频，generation 检查阻止过期加载覆盖新状态。引擎在网络等待期间可继续接收 Stop/切歌等控制指令，不再因下载冻结命令循环。当前仍是 512 MiB 上限的整曲下载并整轨解码，且没有声卡/真实在线源可做实际播放验收，P0.3 不勾选。之前 CI 红灯修复尚未获得远端结果确认：本环境没有 `gh`，也没有浏览器授权渠道，所以无法把 P0.4 标为通过。
- 继续处理 P0.4 CI 红灯：核查发现 Linux Rust job 在干净 checkout 中未准备 Tauri 配置要求的 `sidecars/*` 资源；本机 checkout 恰有忽略的 sidecar 文件，因此无法复现 CI 环境差异。已在 Linux Rust job 安装 Node/unzip 并于 fmt/clippy/test 前调用固定版本 sidecar staging 脚本，让 CI 构建环境与真实资源布局一致。脚本同时强化空下载检查与 PowerShell 单引号路径转义。确认固定 Windows yt-dlp 与 Deno release URL 当前可达。修正临时 Cargo lint suppression（Cargo 不支持该 lint key）；Clippy 仍通过但 Cargo 对验收预锁定、暂未接入的 `opus-decoder` 有 manifest unused 提示，不影响 Clippy exit code。CI 远端结果仍未查到，P0.4 不勾选。
- 跟进 TASK.md 新增的 CI 红灯交接：将 yt-dlp / Deno 下载改为固定版本、固定 GitHub release URL，Sidecar 文件名加入目标三元组（Linux `x86_64-unknown-linux-gnu` / Windows `x86_64-pc-windows-msvc`）；Rust resolver 与打包资源路径同步适配。修复 staging 临时目录与仓库工作目录可能跨卷时 `rename` 失败的问题，改为在输出目录复制文件。Linux 实测下载、构建 deb/rpm，并检查 deb 中包含带 triple 的 sidecar。Windows Actions runner 仍需远程验证，P0.4 不勾选。
- P0.3 在线传输自动化验证：新增可调上限/预取参数的内部下载函数及 localhost HTTP fixture，覆盖成功响应、HTTP 404、截断响应、超上限拒绝与正在读取时 generation 取消；无需公网上游或音频硬件。播放仍然是有限内存整轨下载后解码，初始化阶段取消、网络超时及真实在线源播放未验证。
- P0.3 加入在线加载取消 generation：PlayerHandle 每次收到新播放控制命令即递增原子代数，在线加载携带代数；Stop/切歌等可在播放线程等待网络读取时令 stream-download 的取消 token 触发，过时代数不再回报旧错误或 Ready。引擎 Drop 也会先取消当前下载。新增过期代数在发起网络请求前被拒绝的单测。实现仍使用 512 MiB 有界整轨缓冲和整轨解码，且尚未对真实在途网络响应做取消/超时注入测试；P0.3 不勾选，实际播放仍待进一步验证。
- P0.3 在线流进入播放引擎（基础闭环，尚未验收播放）：新增 `audio::stream`，以锁定的 `stream-download` 通过 rustls HTTP(S) 获取有界临时缓冲，URL 校验拒绝非 HTTP(S) 和 userinfo；512 KiB 预取、512 MiB 上限，超限返回错误。添加 `player_load_url` 后端命令及唯一 IPC 层 `loadStreamUrl`，专用音频线程下载后交给 Symphonia 解码。当前为整曲临时缓冲后整轨解码，不是边下载边播放；加载期间引擎线程暂不能响应切歌/取消，真实网络、网络失败、在线格式与输出设备仍未验证，不能宣称在线播放完成。
- P0.3 在线源准备：新增 yt-dlp 音频格式解析接口 `resolve_audio`/`ytdlp_resolve_audio`，搜索/元数据解析之外可通过 `bestaudio/best` 请求获得可立即使用的签名音频 URL，并返回 format/codec/extension/duration；只接受 HTTP(S) URL，注明 URL 为临时签名地址不应持久化。前端仍只经 `src/lib/ipc.ts` 调用。新增 fixture 单测覆盖 WebM/Opus 音频格式提取、时长和拒绝 `file://`/缺失 URL。当前只完成 sidecar 到音频 URL 的解析，尚未把流式下载/解码接入播放器，不能宣称在线播放完成。
- P0.3 Sidecar 受控调用层：新增 `src-tauri/src/sources/ytdlp.rs`，按“应用数据目录用户更新版 → 打包 resource/sidecars 回退版”的顺序定位 yt-dlp，并自动发现同目录 Deno；所有调用都使用固定元数据参数模板、`--ignore-config`/`--no-call-home`、`--` 参数终止符，禁止 shell 拼接。搜索最多 20 条、解析仅接受 http(s) URL，进程有 30 秒超时、stdout 2 MiB/stderr 64 KiB 上限，返回结构化 track 元数据。新增 `ytdlp_search`/`ytdlp_resolve` Tauri IPC，使用 request ID 和 `spawn_blocking`，错误通过结构化响应返回，不阻塞 async 命令或播放器锁；前端调用集中在 `src/lib/ipc.ts`。单测覆盖 JSON playlist/artist 回退、输入校验、输出上限、超时和用户更新版优先级。P0.3 仍不视为完成：尚未接入在线音频流、真实 YTM/B 站解析/播放和 Windows runner 验证。
- P0.3 Sidecar 打包基础（未视为播放闭环完成）：新增 `scripts/fetch-sidecars.mjs`，在当前 x64 Linux/Windows 构建机下载 yt-dlp 官方 latest 稳定版和 Deno latest release；解压并将二进制放入被 gitignore 忽略的 `src-tauri/sidecars/`，Tauri bundle 配置将它们作为应用资源带入安装包。CI 与 release Windows job 均在打包前执行该脚本，避免提交二进制到仓库。Linux 本地已实际下载 yt-dlp 2026.12.06 与 Deno 2.9.8 并构建 deb/rpm，检查 deb 内容确认两者落在 `usr/lib/Melo/sidecars/`。现已补上 Rust 资源路径/应用数据优先级解析和 yt-dlp 搜索/解析 IPC，但尚未接在线源播放；Windows runner 上的脚本和 NSIS 产物仍待 Actions 验证。
- P0.3 播放器 Seek 边界修复：seek 超过曲目时长现在夹到最后一个完整音频帧，并向前端反馈夹取后的真实位置；对无效声道数/采样率和极大输入值做安全处理。新增越界、非整帧尾部和无效音频单测。暂停/恢复的线程级行为与真实设备仍未验证。
- 提前启动 P0.4 Windows 交付管线：新增 `.github/workflows/ci.yml`（前端 build/test、Linux Rust fmt/clippy/test 和 openssl-sys 门禁、Windows NSIS 构建并上传 artifact）与 `.github/workflows/release.yml`（tag/手动触发、tauri-apps/tauri-action、NSIS 草稿 Release）。这只是基础工作流，不勾选 P0.4：尚未接 yt-dlp/JS runtime 自动下载入包、Actions 未经远端运行，Windows 安装与音频也未实测。
- P0.3 继续推进：将 `PlayerHandle` 注入 Tauri managed state，并新增 `player_load/play/pause/seek/stop` IPC 命令，经有界职责边界只向专用音频线程发送命令，不在 async 命令里做解码或持锁等待。新增统一前端 `src/lib/ipc.ts` 封装和可卸载的 `player:event` 监听；后端 Ready/Error/Finished/Position 事件以 serde 类型序列化，播放位置降为约 1 秒一次（Seek 立即反馈）。Rust 控制接口已接通，但设备无声卡，播放链路暂时不能做实际发声验收；实现仍整轨解码到内存，Seek 越界、事件/播放时钟准确性仍需完善验证。
- 继续 P0.3：新增专用 `melo-audio-engine` 播放线程与 mpsc 命令/事件通道，实现本地文件 Load、Play、Pause、Seek、Stop、Shutdown 的引擎工作流；线程内调用 Symphonia 解码并分块送入 CPAL 有界队列，支持暂停/恢复、清队列 seek 和结束/错误/位置事件。输出设备采样率与声道布局不匹配时先用轻量线性帧抽取/通道映射做适配（不是高质量 DSP 重采样）。新增 44.1kHz mono 到 48kHz stereo 转换测试。引擎当前尚未挂入 Tauri AppState/IPC，也没有实际音频设备验证，不能据此视为播放闭环验收完成。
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
- 本轮 PCM 内存上限改动：`cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`、`cargo test --manifest-path src-tauri/Cargo.toml`（20 tests）、`pnpm build`、`pnpm test`（2 tests）、`pnpm tauri build`（Linux deb/rpm）均通过。Cargo 仍提示验收预锁定但未集成的 `opus-decoder` unused manifest dependency；Vitest 仍有既存 jsdom canvas 提示。没有物理音频设备/Windows 实机验证。
- 新获取 Windows Sidecar staging 日志：确认 PowerShell 7 的 `Expand-Archive` 兼容性错误及后续 `deno.exe` 缺失。已改用 Windows runner 自带 `tar` 解压；`node --check scripts/fetch-sidecars.mjs` 与 Linux x64 实际 sidecar 下载/版本检查通过（yt-dlp 2026.12.06、Deno 2.9.8）。修改后的 run `47677782468` 全绿，Windows NSIS 构建与 artifact 上传通过；下载并核对 58.8 MB 安装程序。真实 Windows 安装运行与 WASAPI 仍需主人实机验证。
- 本轮 Sidecar staging 验证：`node --check scripts/fetch-sidecars.mjs`、`node scripts/fetch-sidecars.mjs` 下载/解压并执行版本检查均通过（yt-dlp 2026.12.06、Deno 2.9.8）。本轮只改 staging 前的二进制自检，因此未重跑 Rust/前端/Tauri 全量检查；上一轮全量检查通过记录见上文。Windows staging/NSIS runner 与远端 Actions 结果仍无法验证（无 `gh`/授权渠道）。
- 本轮在线流超时改动：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（18 tests）、`pnpm build`、`pnpm test`（2 tests）、`pnpm tauri build`（Linux deb/rpm）均通过；Cargo 仍提示锁定但暂未接入的 `opus-decoder` unused dependency，Vitest 有既存 jsdom canvas 提示。未见 `openssl-sys`（cargo tree 检查）。连接/DNS超时、Windows runner 和实时音频仍未验证。
- 本轮线程隔离改动验证：`cargo fmt --manifest-path src-tauri/Cargo.toml`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`、`cargo test --manifest-path src-tauri/Cargo.toml`（17 tests）、`pnpm build`、`pnpm test`（2 tests）均通过；`cargo tree` 无 `openssl-sys`。Clippy/test 仍打印 `opus-decoder` unused manifest 提示；Vitest 仍有 jsdom canvas 提示。未做声卡、实时网络源、Windows runner/安装验证。
- 本轮 12-07 后续改动：`node --check scripts/fetch-sidecars.mjs`、Linux sidecar 固定版本实际下载（yt-dlp 2026.12.06、Deno 2.9.8）、`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（17 tests）、`pnpm build`、`pnpm test`（2 tests）、`pnpm tauri build`（deb/rpm）均通过；包内确认 Sidecar triple 文件名正确，`cargo tree` 无 `openssl-sys`。本轮另将 staging 加入 Linux CI 以显式满足 Tauri resources glob。Clippy 命令退出成功，但 Cargo 仍报告 `opus-decoder` 未在代码中使用；保留它是因 P0.1 验收要求锁定该依赖，此 manifest warning 不影响命令退出。Windows Actions runner 仍需远程验证，P0.4 不勾选。
- 本轮 generation/cancel 改动：`cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`、`cargo test --manifest-path src-tauri/Cargo.toml` 通过（14 tests）；`pnpm build` 与 `pnpm test` 通过（2 tests）；`pnpm tauri build` 通过并生成 Linux deb/rpm；`cargo tree` 未发现 `openssl-sys`。Cargo 仅提示 `opus-decoder` 仍未被直接使用；Vitest 仍有既存 jsdom canvas 提示。未做实时网络中断、物理音频设备与 Windows 验证。
- 本轮在线加载基础：`cargo fmt`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`、`cargo test --manifest-path src-tauri/Cargo.toml`（13 tests）、`pnpm build`、`pnpm test`（2 tests）通过。仍有 opus-decoder unused dependency 提示和 jsdom canvas 提示；没有执行真实网络音频/设备播放验证。
- 本轮在线流解析改动：`cargo fmt`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`、`cargo test --manifest-path src-tauri/Cargo.toml`（12 tests）、`pnpm build`、`pnpm test`（2 tests）、`pnpm tauri build`（Linux deb/rpm）均通过。Cargo 仍提示暂未接入的 `opus-decoder` 与 `stream-download` unused dependency；测试有 jsdom canvas 提示。
- 尝试用打包的 yt-dlp 对公共 YouTube 测试视频 `BaW_jenozKc` 获取流元数据，yt-dlp 返回 `This video is unavailable`，因此不能据此验证线上解析成功；测试视频/平台可用性受外部变化影响，本轮以固定 JSON fixture 验证解析器，真实在线流与无凭据可重复公开视频验证待继续。
- Sidecar 配置本轮检查：`node --check scripts/fetch-sidecars.mjs` 通过；在 Linux x64 实际下载并执行 `yt-dlp --version`（2026.12.06）与 `deno --version`（2.9.8）；`pnpm tauri build` 通过并生成 deb/rpm，使用 `dpkg-deb -c` 确认两项 sidecar 确实已包含。Windows 脚本分支尚不能在 Linux 环境执行验证。
- 本轮完整检查：`cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`、`cargo test --manifest-path src-tauri/Cargo.toml` 均通过（11 tests）；`pnpm build`、`pnpm test` 均通过（2 tests）；`pnpm tauri build` 通过并生成 Linux deb/rpm，`dpkg-deb -c` 确认 yt-dlp/Deno 位于 `usr/lib/Melo/sidecars/`。Cargo 仍提示暂未接入的 `opus-decoder`、`stream-download` unused dependency；测试有既存 jsdom canvas 提示。依赖树未发现 `openssl-sys`。
- 尝试查询 GitHub Actions 结果时发现本机无 `gh` 命令（`gh: command not found`），故未能核实远端运行状态；推送后需在 Actions 网页确认。
- 工作流修改后本机重跑 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（5 tests）、`pnpm build`、`pnpm test`（2 tests）均通过；仅有既存的 opus-decoder/stream-download 未使用 manifest 提示与 jsdom canvas 提示。`cargo tree` 未发现 openssl-sys。当前环境没有 Python、Ruby 或 actionlint/YAML parser，无法本地做 GitHub Actions 专用语义 lint；Windows job 只能推送后由 Actions 验证。
- 本轮 P0.3 IPC 接线：`cargo fmt --check`（格式化后通过）、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 通过、`cargo test --manifest-path src-tauri/Cargo.toml` 通过（5 tests）；`pnpm build`、`pnpm test` 通过（1 file, 2 tests）；`pnpm tauri build` 通过并生成 Linux deb/rpm。依赖树检查此前通过，无 `openssl-sys`。cargo 仍对暂未实际接入的 `opus-decoder` 与 `stream-download` 发 manifest unused dependency 提示，不影响检查。
- `cargo check --manifest-path src-tauri/Cargo.toml`: 通过（包含本轮新加的 Rust 音频、rustls 流下载与 shell 插件依赖）。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: 通过。本轮 Clippy 和 Cargo test 执行时仍有 Cargo manifest 提示 `cpal`、`opus-decoder`、`stream-download` 尚未被 crate 引用；这些依赖虽已锁定，但输出/Opus/流式输入适配尚未实现。
- `cargo test --manifest-path src-tauri/Cargo.toml`: 本轮通过，共 5 项（2 个解码器、1 个队列、1 个引擎采样率/声道转换、1 个 SQLite 初始化）。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: 本轮通过；仅 Cargo 提示 opus-decoder 与 stream-download 仍未被 crate 使用。
- `cargo tree --manifest-path src-tauri/Cargo.toml`: 无 `openssl-sys`（已包含音频、rustls 流下载及 Tauri shell 依赖）。
- `pnpm build`: 本轮通过；`pnpm test`: 通过（1 file, 2 tests）。首次接入 glisse 时测试暴露 jsdom 缺少 `ResizeObserver`/`matchMedia`，已通过测试环境 polyfill 修复；渲染仍会输出 jsdom 未实现 canvas `getContext` 的提示，不影响两项测试通过。
- 本轮 `pnpm tauri build`: 通过，重新生成 Linux deb/rpm；`cargo tree` 检查无 `openssl-sys`。
- `pnpm tauri build`: 通过，生成 Debian 和 RPM 安装包。初始默认 AppImage 打包因缺少工具所需方形图标失败；暂把 Linux targets 收敛到可成功生成的 deb/rpm。
- 本机没有物理屏幕/桌面会话；使用 `timeout 45s xvfb-run -a pnpm tauri dev` 冒烟通过：Vite ready、Tauri Rust app 编译完成并启动，进程持续运行至预期 timeout（124）后终止。该方式只证明启动无崩溃，不验证视觉/拖拽/玻璃交互；Playwright 截图仍未做。无声卡，CPAL 真实输出、Windows release/CI 及 WASAPI 仍未验证，Windows 安装待主人实机验证。

## 决策 / 坑
- Sidecar 只取 yt-dlp 与 Deno 官方 GitHub latest release；构建产物随应用资源一起打包且不纳入版本控制。该方式可以随官方更新但不保证可复现，后续应考虑将版本号/校验和固定到构建配置，并通过 Rust 启动接口把应用数据目录中用户更新版置于打包版之前。当前 CI 下载时需要联网并依赖 Linux `unzip`/Windows PowerShell。
- 本轮 IPC 只处理 command channel 入队，持有 `Mutex<PlayerHandle>` 的时间仅为非阻塞 send；事件桥接以独立线程轮询，不将高频播放位置写入前端 React 状态。当前引擎队列光标位置并非硬件实际播放时钟，且播放事件基于入队进度，所以仍是原型时钟，不能宣称精准进度/真实发声验收通过。
- 本轮 Symphonia 编译验证暴露其 0.6.1 API 与旧示例不同（AudioDecoderOptions、AudioCodecParameters、TrackType、`next_packet() -> Option<Packet>`），实现已适配实际锁定依赖；单测通过。解码器目前整段解码到内存，适用于确定性验证/原型，不作为长音频实时流播放方案；本轮建立 CPAL 有界输出队列，但还未实现播放命令线程与 decoder -> output 管线。
- 本轮格式化也整理了 `src-tauri/src/db/mod.rs` 原有行宽，未改变数据库行为。
- 配置了 Rust stable 并装齐 Linux WebKitGTK 4.1、librsvg 等 Tauri 开发依赖，已消除上一轮 Rust 未配置的阻塞。
- 暂不勾选 P0.1 / P0.2：虽然本轮已把 glisse 用于底部播放按钮，但音频依赖仍有未使用项，且 `pnpm tauri dev` Linux GUI 运行态、窗口拖拽/真实玻璃效果尚未验证；数据库建库本身具备自动化验证。
- P0.3 尚未完成；P0.4 仅已铺设基础 CI/release 工作流，仍未完成验收。所有 P1/P2 项均未开始/未验收。未引入音频测试素材或第三方专有素材，无密钥、Cookie、token，也未添加 LICENSE。

## 下一轮
1. 继续 P0.3：目前 App 仍是演示曲目与本地 UI 播放开关，必须将搜索/本地导入、音频加载和 Ready/Error/Finished 事件真正接入界面，再验收点播/暂停/切歌/Seek；所有 invoke/listen 留在 ipc.ts，增加防旧请求覆盖的序号。
2. 音频重点：接入 opus-decoder（当前只锁定未使用，YTM WebM Opus 不能据此声称能解码）；评估渐进/分块解码替代整轨下载 + 整轨 PCM。加入不依赖声卡的引擎输出注入/空设备，验证暂停、seek、切歌取消与时钟/队列尾部排空；现有时钟只基于入队进度，尚不准确。
3. 真实 YTM/B站解析、Windows 安装/WASAPI 与真实耳朵听音继续标待主人实机验证，不阻塞其他代码建设。P0.4 Windows NSIS artifact 已有全绿证据；每次推送用 gh 检查最新 CI。标题栏双击在 GTK/Xvfb 未验收，最大化按钮已验收；Windows Snap Layout 留待 P2.3。
4. P0.1/P0.2 本轮已完成；P1/P2 尚未开始。P2.1 已有基础纯色切换，但 Speed Dial 持久化排序、palette worker、2,000 首虚拟列表与其余页面截图仍需完整施工。
