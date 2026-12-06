# 施工进度 / Handoff

Status: IN PROGRESS — P0.1/P0.2 与液态玻璃反馈已验收；其余物理音频/Windows/真实账号按清单待主人验证。P1.1–P1.3 实现与隔离自动化已完成：账号、持久化曲库/歌单导入、保守懒匹配、后台补齐和自动切源。P1.3 在线歌单实际可访问性与端到端远端耗时待主人验证；下一项 P1.4。


## 本轮完成（2026-12-07，北京时间：P1.3 曲库、歌单导入与多源懒匹配）
- 已按顺序读取 TASK.md、PROGRESS.md、AGENTS.md 与 RESEARCH 第五章，并阅读 3.3/4.1/4.2 的导入与匹配要求及已安装 glisse skill；未访问用户真实凭据或其他 /root/work 服务。先检查最新 CI 日志修复真实 Windows fixture socket 问题，`77923a9` 对应 [run 47699610718](https://github.com/augustlies/melo-desktop/actions/runs/47699610718) Frontend/Linux/Windows 三项全绿后继续功能。
- 新增持久化曲库页：全部音乐/红心/歌单顺序浏览、曲库筛选、CSV/M3U 文件选择和平台歌单链接导入、导入数量与错误提示、用户启动/停止后台补齐。复用 TrackList 虚拟滚动，滚动内容没有 backdrop；侧栏红心入口与播放胶囊红心接 SQLite，保留玻璃/纯色/减少动态效果。前端 invoke/listen 仍只在 ipc.ts；列表切换、导入和播放异步结果均有请求 ID/递增操作序号保护。
- 新增 `sources/import.rs`：UTF-8/BOM CSV（含引号、逗号、跨行；兼容常见 Spotify CSV 表头）、EXTINF M3U/M3U8、相对于歌单的本地路径；限 16 MiB / 100,000 首并在事务前校验全部数据。平台页只保留规范化 YouTube video ID 与 B 站 BV/av + 分 P，不存 Cookie、URL 凭据、追踪参数、临时 CDN/签名音频地址。不支持的直接流 URL 明确报错；文件导入不会下载/解析每首音频。
- 新增 yt-dlp flat playlist 路径用于 YouTube 歌单与 B 站收藏夹（fid 或 /medialist/play/ml）；只取元数据，不跑逐首音频提取，受现有 30 秒 sidecar timeout / 2 MiB 输出与 10,000 首远端上限约束，超限失败而不写入部分曲库。补齐 flat YouTube 裸 ID → 页面地址转换与 B 站分 P 保留。Spotify 公开链接走已连接 BYOK 账号的固定 API origin，取歌单名称和全部 `/playlists/{id}/items` 分页后才提交，保留 ISRC；不绕过 Spotify 平台权限限制。跨 origin/循环/HTTP 重定向保护继续沿用 P1.2。
- 新增 `db/library.rs`，沿用 schema 3：事务落盘歌单、逻辑曲目、多源绑定，按已有来源/ISRC/标准化标题艺人与 3 秒时长容差去重（不按名称合并互相冲突的非空 ISRC），保持红心/屏蔽/历史。远端同歌单重复导入原子替换成员；文件导入创建新歌单；既有本地音频选择入口也改为保存路径到 SQLite。仅新增逻辑曲目对标准化艺人写 +0.2 冷启动亲和分、累计上限 5；Spotify 同步同样补了这项，重复导入不重复加分。
- 新增 provider trait 与 `matcher.rs`：纯 Rust Apache-2.0 `ferrous-opencc` 繁简转换 + Unicode NFKC、小写/标点标准化、多艺人集合重合，ISRC 优先查询、对称版本过滤（MV/翻唱/Live/伴奏/instrumental/karaoke/remix/nightcore/slowed/sped up/8D/reaction/钢琴版）、3 秒满分、3–8 秒衰减、超过 15 秒拒收与 0.72 门槛。不把“以 ISRC 搜到了结果”误当成候选已经证明有相同 ISRC；不删除未知括号内内容来冒充相同版本。缺少目标/候选时长时保守拒绝自动绑定，界面/README 提示补 DurationMs 或导入原版链接/本地文件。
- 点播逻辑曲目先取本地/缓存，再按 YTM → B 站懒匹配，优先首个可用源；解析失败累加 fail_count 并尝试其他源。引擎下载/解码阶段报错时前端携带已失败 source ID 排除列表重新解析，最多 12 次；换源保留暂停意图、旧 load ID 的事件无效，Ready 后的输出设备错误不盲目找别的网络源。签名 URL 仅即时传给引擎，SQLite 只保存页面身份。后台补齐为用户自选启动、单槽可取消、每批最多 2,000 首、曲目间至少 2 秒；有前台解析时不启动下一首后台匹配，当前正在执行的外部请求仍需等有界调用完成。
- 验证：fmt/Clippy (-D warnings)、**60 项 Rust tests**、**21 项 Vitest**、**8 项 Chromium tests**通过，普通 cargo test 仍明确跳过 3 个音频/keyring 环境 helper tests。新增覆盖 CSV 多行、M3U 相对路径与清理 URL、坏输入/事务中断回滚、重复导入保留红心/屏蔽、冷启动分幂等、公开 Spotify 分页、flat playlist 命令、版本/时长/繁简/多艺人过滤、故意主源解析 HTTP 403 → B 站成功、故意引擎加载失败 → 备用源、暂停意图与旧事件隔离。1,000 首 CSV 解析+落盘实测 **190 ms**（本机合成 fixture；不代表远端抓取耗时）。依赖树确认无 openssl-sys/FFmpeg；新增依赖均纯 Rust，第三方字典 Apache 许可随应用资源打包，项目根目录仍不添加 LICENSE。
- Windows MSVC `PATH=/root/.local/bin:$PATH cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc --all-targets` 通过。`pnpm test:desktop` 真实 Linux Tauri dev、拖拽/最大化/最小化/关闭、两次独立 YTM WebView 打开关闭、**GTK 文件选择器 → 临时 CSV → 实际 SQLite 歌单/ISRC/时长/亲和分断言**通过。驱动首次因编写中的源码触发 dev 自动重启而中断，改为 `--no-watch`；GTK 首次 Return 只解析路径，增加异步等待及必要时点击真实 Open 控件后完成，没有跳过持久化断言。Linux WebKit 的 incognito 远端窗口销毁后有 session 错误诊断，主窗口与后续文件导入未失败；并非 Google 登录成功证据。
- `pnpm tauri build` 已通过，产出 Linux deb **89.93 MiB** / rpm **89.94 MiB**；实际 `dpkg-deb -c` 核对内含 yt-dlp/Deno 及第三方字典说明和 Apache-2.0 许可文本。远端本轮完整 CI/Windows NSIS 全绿，见本节末尾。
- 新截图：`p1-library.png` 为浏览器预览；`p1-import-fixture.png` 明确是模拟 IPC 的 UI 验证；`p1-library-empty-native.png` / `p1-library-native.png` 为真实 Linux 窗口 CSV 导入前后证据，已目视检查。glass 与账号截图一并更新，歌词页仍未实现，未伪造截图。
- 仍待主人/后续验证：真实 Spotify/YTM/B站歌单访问、在线冷启动到可播放的耗时、Windows 10/11 文件选择/播放与物理音频。远端请求不能保证 3 秒内完成；本轮只证明本地 1,000 首元数据提交小于 3 秒，不把 fixture 当成 live。CSV 无时长不会自动匹配；纯文件名本地导入尚无完整标签扫描。P1.3 方框保留待实测，**按“不阻塞后续实现”规则下一块 P1.4**。

- 代码已推送 `3bc02c4`；[CI run 47701357393](https://github.com/augustlies/melo-desktop/actions/runs/47701357393) **全部成功**：Frontend checks（21 项 Vitest、8 项 Chromium）、Rust checks (Linux)（60 项单测、真实 Secret Service 重启、CPAL 四格式录音 **57,606 non-silent samples / RMS=0.1380**、真实窗口控制与 GTK CSV 导入）、Windows NSIS build（**56 项 Windows 单测**、真实 Credential Manager 的 **10,522B** Cookie 六次进程往返，系统条目始终 32B）。Windows 比 Linux 少 4 项为 cfg(unix) 测试。已读取各 job 日志并下载核对 `Melo_0.1.0_x64-setup.exe` **59,589,395 bytes**，识别为 Nullsoft Installer PE；浏览器/原生 Linux/Windows 安装包 artifacts 均已上传。Windows 构建约 8 分钟，最终通过，无新增失败需要交接。结尾仅补文档，使用 `[skip ci]` 避免对相同代码重复构建。


## 本轮完成（2026-12-07，北京时间：P1.3 前置 CI 修复）
- 读取最新远端 run `47693243514` 的失败日志：Linux 全绿，Windows 46 项单测中 Spotify HTTP fixture 读取连接报 WSAEWOULDBLOCK (10035)。Windows accept 继承监听 socket 的非阻塞模式；fixture 现显式切回 blocking 并保留 2 秒 read timeout，不改生产分页/安全断言。
- 本地 pnpm build、16 项 Vitest、fmt、Clippy 和 49 项 Rust tests 通过；先推送让 Windows 实际验证，同时继续 P1.3。

## 本轮完成（2026-12-07，北京时间：P1.2 账号连接与 Spotify 元数据同步）
- 开始时读取 TASK.md、PROGRESS.md、RESEARCH 5.1–5.4 和 AGENTS.md，确认上一轮私有 Actions 全绿后推进 P1.2；沿用 P1.1 vault，未读取真实 Cookie/token，未访问其他服务或账号。使用已安装 glisse skill，账号页只让小按钮使用玻璃材质，滚动表单不挂 backdrop。
- 新增侧栏「账号」页：YTM 独立窗口登录、手动 Cookie 请求头/Netscape 文件内容兜底、加密保存/移除；Spotify BYOK Client ID、明确展示可登记的 IPv4 loopback Redirect URI、系统浏览器授权、同步与退出。Cookie 输入框提交时立即清空，不写浏览器存储；读取接口仍只返回配置状态。前端监听和 invoke 只在 ipc.ts，YTM 完成事件带 requestId 丢弃旧会话；离开账号页取消待执行的登录/同步。
- 新增 auth/ytm.rs 与 accounts commands：独立 incognito 远端 WebView 不赋予主窗口 capability，只允许 YouTube/Google 账号相关 HTTPS 导航；后台用 cookies_for_url 读取包含 HttpOnly 的 Cookie，检测到登录会话且回到 music.youtube.com 后加密入 vault、自动关窗。支持关闭、取消和 5 分钟超时。保留 Cookie 域、路径、Secure/HttpOnly/过期时间；单测抓到 cookie crate 会剥掉域前点，已按查询域恢复 youtube.com 的子域标记，精确主机保持保守作用域。Google 是否允许此嵌入式登录仍需真实账号验证；手动入口可用。
- yt-dlp 搜索/元数据/音频解析现从 vault 取 YTM 会话，通过私有 0600 临时文件的**路径**传参，Cookie 值不放 argv；认证调用错误不转发原始 stderr。每次调用有独立临时目录和 lease 文件锁，正常完成/失败/超时均 RAII 删除，启动/下一次使用清理崩溃遗留，跳过其他进程正在使用的目录。Cookie 文件域限定 YouTube，媒体 HTTP 请求仍拒绝转发 Cookie/Authorization。新增假 sidecar 实际读取文件并故意把 Cookie 打到 stderr，验证错误脱敏和文件清理；未连接真实账号。
- 收尾复查修复跨 provider 串扰：仅 YouTube 搜索及 YouTube/youtu.be 链接读取 YTM vault，Bilibili 等其他链接不访问该凭据库。回归测试放置故意损坏的 vault 后通过假 sidecar 成功解析 B 站元数据，证明无关 keyring/凭据错误不会阻断其他源；49 项 Rust tests、Clippy、Windows all-targets 交叉检查和 Linux deb/rpm 再次通过。
- 新增 auth/spotify.rs：32 字节随机 verifier/state、RFC7636 S256 challenge、固定 Spotify authorize/token/API origin、用户自填 32 位 Client ID、无 Client Secret。只监听指定 127.0.0.1:PORT，回调严格校验 GET/path/Host/state、拒绝重复参数；错误回调不消费登录，正确拒绝授权可终止；有界请求、5 分钟超时、取消并释放端口。token 与 refresh token 仅保存 vault，过期前刷新；刷新不返回新 refresh token 时保留旧值，认证错误不写坏旧凭据、不输出响应体。
- Spotify 同步分页读取 /me、/me/tracks、/me/playlists（仅 owner 为当前账号）及 /playlists/{id}/items；支持 track/item 两种返回结构，跳过空项、本地项和非音乐。禁止跨 origin/路径分页、HTTP 重定向、分页循环；响应/页数/总条数与网络超时有界。所有页面获取成功后单个事务提交；429/403/网络错误给可操作提示，保留原曲库。provider 操作槽序列化登录/刷新/同步/删除并带取消 generation，不触碰播放引擎锁。
- schema **3** 新增 external_track_ids，元数据平台 ID 与可播放 track_sources 分离。按外部 ID/ISRC 合并逻辑曲目，落盘 external_ids.isrc、歌单顺序、收藏；重新同步原子替换对应歌单成员，保留已有 loved/dislike/history、固定与排序，退出账号仅移除凭据。当前同步结果可在账号页查看数量；统一曲库列表/歌单浏览及跨源点播随 P1.3 接入，不把 Spotify 当音频源。
- 本地验证：fmt、Clippy (-D warnings)、**49 项 Rust 单测**、**16 项 Vitest**、**6 项 Chromium tests**、隔离 Linux Secret Service 的 **10,522B** Cookie 六次进程重启往返均通过。覆盖实际 TCP loopback 错误 state→正确回调、取消/超时、RFC PKCE 向量、token exchange/refresh 与错误保留、真实 HTTP fixture 分页、仅本人歌单、ISRC 落盘、重复同步保留红心/屏蔽、事务中途失败回滚、Cookie 域/权限/临时清理/脱敏和过期 UI 事件。普通 cargo test 仍明确跳过 3 个需环境/helper integration tests。既存 jsdom canvas 提示不影响测试。
- Windows MSVC `PATH=/root/.local/bin:$PATH cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc --all-targets` 已通过；本机 LLVM wrapper 不在默认 PATH，首次缺 llvm-rc 后按既有配置修正。构建 dist 与 Rust 嵌入资源检查须顺序执行，避免并行重建 dist 删除正在嵌入的 asset；已写入 AGENTS.md。
- 浏览器截图 `p1-accounts.png`、`p1-cookie-fallback.png` 与现有 glass/p0 截图已更新并目视检查；Linux 原生账号页证据 `p1-accounts-native.png`。`pnpm test:desktop` 已通过 schema 3/WAL、真实拖拽 (120,90)→(200,130)、最大化/还原/最小化/关闭，以及独立 YTM 窗口打开→关闭→重新打开（未登录账号）；驱动先回首页再进账号页，避免错误提示插入后坐标变化影响重试。Linux `pnpm tauri build` 已生成 deb/rpm（约 89.6 MiB），依赖树门禁确认无 openssl-sys/ffmpeg-sys。Windows CI 扩展为运行全部 Rust 单测与原生 Credential Manager 重启测试；远端结果待推送后补充。
- 首轮 `320c0f7` 的远端 run `47691552790`：Frontend 与 Windows NSIS/全部 Windows 单测/真实 Credential Manager 重启均成功；Linux 49 项单测、vault 与 CPAL 录音成功，原生 dev 在链接 cdylib 时 LLVM lld **SIGBUS（signal 7）**，未创建窗口。日志未提供磁盘/内存数字，不能声称已证明磁盘满。针对构建资源压力，Linux CI 关闭 dev/test 的完整 debug info，并加 df/du/free 诊断；native driver 检测编译失败立即报错，不再等满 360 秒。生产 release 配置不变；本地用相同 DEBUG=0 环境跑 Clippy、49 项 Rust tests 和 pnpm test:desktop 全通过，窗口拖拽与两次独立登录窗打开/关闭均保留真实断言；修复后的远端结果见后续记录。
- P1.2 自动化仅使用合成凭据与 localhost fixture。**真实 Google/Spotify 账号授权、实时 /me/tracks 与本人歌单访问、Windows WebView2 登录和物理音频仍待主人验证**；未因无账号而停止后续工作，验收方框继续保留 pending，不把 fixture 等同 live 登录。Spotify 2026 的应用模式/账号白名单与平台风控可能限制真实请求。当前取消会等待一次正在进行的网络请求结束（单请求最多 30 秒）；同步总上限 100,000 项，超出会保留原数据并报错。

## 本轮完成（2026-12-07，北京时间：P1.1 信封加密凭据仓库）
- 开始时读取 TASK.md、PROGRESS.md、RESEARCH 第五章和 AGENTS.md，查询私有 Actions，确认上一轮 `47686998369` 全绿。P0.3 的登录/上游风控、物理音频与 P0.4 Windows 实机仍按规则待主人验证，不阻塞下一项。
- 新增 `auth/vault.rs`：Windows Credential Manager / Linux Secret Service / macOS Keychain 仅保存随机 **32 字节**主密钥；YTM Cookie / Spotify token 分项保存在应用数据目录 `auth/secrets.enc`，AES-256-GCM、每次写入随机 96-bit nonce、版本头作为 AAD。固定格式、1 MiB 明文总限额与有界读文件；密钥和临时明文使用 Zeroizing。Linux keyring 选用 sync-secret-service + crypto-rust，禁用默认后端与 OpenSSL，未引入明文/keyutils/mock 生产回退。
- 同目录 0600 加密临时文件先 sync，再原子替换；Unix auth 目录 0700 并同步父目录。跨进程文件锁覆盖读取、keyring 初始化与读改写，每次重读最新文件，避免多窗口/进程丢失更新；竞争返回可重试 Busy。损坏/版本错误/丢失密钥/错误密钥/凭据库锁定均明确报错，不覆盖旧文件、不自动更换旧库密钥；新密钥先存系统并回读确认，才写加密文件。删除单个平台保留其他凭据，启动应用不主动访问 keyring。
- 新增 `commands/auth.rs`，所有磁盘/keyring 工作放 spawn_blocking；IPC 只暴露保存、删除、配置状态，**没有明文读取接口**。前端封装仍仅在 ipc.ts，返回递增 requestId。此项只交付仓库和接口；账号 UI、手动 Cookie 输入与 provider 使用留给下一项 P1.2，不宣称账号登录已完成。README 补中英说明，AGENTS.md 补维护边界，gitignore 拦截 vault 文件。
- 新增 9 项行为单测：大 Unicode Cookie 重建 Vault 后读取、磁盘无明文、新 nonce、删除隔离、版本/nonce/密文/tag 篡改、截断、丢失/错误/不可用 keyring、不成功保存 key 时不写文件、单项/合计限额、写入原子替换前中断、跨句柄锁和最新状态、Unix 权限。全部通过；全量 Rust **36 项**单测通过，3 个依赖环境的 native/helper tests 在普通 cargo test 中明确 ignored。
- 新增 `pnpm test:vault`：临时 XDG 目录、私有 D-Bus、私有 GNOME keyring，移除继承的桌面/keyring 地址，退出只清理本 driver 的进程。实际六次启动独立测试子进程验证写入→读取→更新→重启读取→删除→重启读取，**10,522 字节模拟 Cookie** 往返成功，每个阶段核实 OS keyring 内容恰为 **32 字节**。没有接触真实 Cookie/现有 keyring。CI Linux 加该检查；Windows NSIS job 追加同一 restart integration test 与 vault 单测，使用唯一命名测试条目并自动删除。Windows 交叉 all-targets check 抓到既有 yt-dlp 单测 io::Write 只供 Unix 使用的 warning，已补 cfg(unix)。
- 当前验证：fmt / Clippy (-D warnings)、36 项 cargo tests、Linux Secret Service 原生跨进程测试、pnpm build、12 项 Vitest、5 项 Chromium tests 均通过；依赖树确认无 openssl-sys（`cargo tree -i openssl-sys` 返回不存在是预期，另用完整依赖树断言复核成功）。Windows MSVC cargo-xwin all-targets check 通过。Linux `pnpm tauri build` 生成 deb/rpm 成功；`pnpm test:desktop` 通过实际拖拽 (120,90)→(200,130)、最大化/还原/最小化/关闭和 SQLite/WAL 检查。远端 CI 全绿，证据见本节末。既存 jsdom canvas 提示仍非失败。
- 代码已提交推送 `ae3f33e`；[CI run 47688651181](https://github.com/augustlies/melo-desktop/actions/runs/47688651181) **全部成功**：Frontend checks、Rust checks (Linux)、Windows NSIS build 全绿。已读取 Linux/Windows job 日志：Linux 36 项单测、隔离 keyring 10,522B 跨进程往返、CPAL 四格式录音 57,606 非静音采样 / RMS=0.1380、真实窗口操作均通过；Windows **8 项 vault 单测 + 真实 Credential Manager 的 10,522 字节 Cookie 六次进程启动往返**均通过，每阶段核实系统条目恰为 32B，读/更新/删除持久化成功，测试条目退出自动清理。Windows 单测少 1 项是 Unix 权限测试按 cfg 排除。上传 melo-browser-evidence / melo-native-linux-evidence / melo-windows-nsis artifacts；下载核对 `Melo_0.1.0_x64-setup.exe` **59,202,344 bytes**，识别为 Nullsoft Installer PE。
- P1.1 代码和双平台自动化已完成；验收方框继续保留待主人 **Windows 10/11 实机**验证，不将 GitHub runner 冒充主人机器。下一块为 P1.2。结尾仅补交接文档，使用 `[skip ci]` 避免重复构建同一代码。

## 本轮完成（2026-12-07，北京时间：液态玻璃反馈 + P0.3 原生播放闭环）
- 开始时完整读取 TASK.md、PROGRESS.md 与 RESEARCH 5.1–5.4，查询 Actions 确认上一轮全绿。施工中发现 TASK.md 新增的 02:24 主人最高优先级反馈，按其要求先完成玻璃观感：阅读现有 glisse skill 和公开组件参数，目视对比指定 Melo home/player 截图；未复制 GPL 实现或专辑素材，也没有移植 Kyant 公式，因此无新增第三方源码许可文件。
- 播放胶囊、顶栏按钮、侧栏选中项、磁贴悬停按钮均接入 Glisse 材质；播放器启用真实 SVG 背景位移、RGB 色散与明显发丝亮边，配置 Clear/Frost 两档。修复旧 background 简写覆盖 Glisse 生成亮边、旧 backdrop-filter 覆盖光学滤镜的问题。新增四张原创 SVG 封面插画，按当前曲目切换整页模糊氛围并缓慢漂移，滚动内容可从播放胶囊下方透出。Glisse imports 与材质样式均集中 src/components/glass/；不对滚动内容/虚拟列表标 data-glisse-backdrop。Chromium 真折射；Linux WebKitGTK 使用磨砂/高光降级。
- 队列/外观弹窗使用 Glisse Modal，验证 Escape 关闭与焦点回归；纯色/减少动态效果模式卸载 Glisse 面板和按钮，弹窗改用原生 solid dialog，停止封面漂移动画及滤镜。顶部可开外观面板，磁贴、曲目、上下首和队列选择均可更新当前曲目/氛围。截图保存并目视检查 `glass-home.png`、`glass-player-detail.png`、`glass-queue.png`、`glass-appearance.png`、`glass-solid.png`、`glass-library.png`、`glass-search.png`；另更新三张 p0 截图。AGENTS.md 单独勾选这条插队反馈，**没有把整个 P2.1 冒充完成**。
- P0.3 接入原生文件选择、yt-dlp 搜歌/粘贴 YTM 或 B站链接、音源解析/加载与 Ready/Playing/Error/Finished 事件。原生播放状态由后端事件确认，失败可重试；本地导入暂为本次会话队列，不宣称元数据持久化已完成。全部 invoke/listen 与文件选择 IPC 留在 ipc.ts；每次加载及其后续事件带 load request ID，前端另用操作序号丢弃过期搜索/解析/控制错误。进度条 rAF 直接更新 DOM、无逐帧 React state；测试验证 120 帧只渲染一次，拖动 Seek 仅在松手时发送，键盘仍可操作。曲库超过 50 首用 @tanstack/react-virtual 与 containment；完整 2,000 首性能验收仍属 P2.1。
- 新增 WebM/Matroska 容器支持与注册到 Symphonia 的纯 Rust opus-decoder 适配器（OpusHead 校验、mono/stereo mapping 0、pre-skip、增益与 packet trimming）。原创 250ms 双声道正弦音生成 FLAC/MP3/Ogg Opus/WebM Opus fixtures，验证采样率、时长、声道能量与有效 PCM；生成工具仅为开发工具，不向应用引入 FFmpeg/C++。测试抓出旧解码器 copy_to_vec_interleaved 每包覆盖前包的缺陷，已修复为逐包追加，并保留 512 MiB PCM 上限与分包取消。依赖 opus-decoder 0.1.1 的 C 风格移位在 debug overflow-check 下 panic；仅该依赖的 dev/test profile 关闭 overflow-check，使其与 release 一致，应用自身保留检查和解码 panic 捕获。该取舍已记入 Cargo.toml/README。
- 重整专用引擎：本地解码也移到工作线程，切歌/Stop 使旧加载失效，Play/Pause/Seek 不再取消下载。无输出设备只在 Play 时返回错误，不使引擎线程退出；输出可注入可控空设备，覆盖暂停、Seek、切歌、过期结果、下采样末帧与尾部排空。有理帧映射避免分块取整漂移和末帧死循环；这仍是基础重采样，不替代 P2 rubato。yt-dlp 优先 Opus/audio-only，向媒体请求仅传必要 User-Agent/Referer/Origin/Accept 头，拒绝转发 Cookie/Authorization；localhost WebM 测试实际验证 Referer、原生解码与 Pause 不取消加载。
- 新增 `pnpm test:audio`：独立临时 PulseAudio server/socket + null sink + parec monitor，调用生产 CPAL 引擎真实播放四种格式，验证播放/暂停/Seek/切歌/Finished，并检查录音能量。第一次测试虽然引擎报告 Finished，录音却为静音，揭示“队列交给 CPAL 不等于后端已播放”的缺陷；现根据 CPAL 预计 playback timestamp 等待后端尾音排空，暂停冻结时钟，Seek/切歌重建输出流清除旧设备缓冲。最终录得 **57,606 个非静音采样，active RMS=0.1380**，四格式均通过；这不是物理 PipeWire/WASAPI/听感验收。driver 不连接现存音频服务；CI 已加同一检查及 pulseaudio/pulseaudio-utils 依赖。普通 cargo test 跳过这 1 项需要音频环境的 integration test，driver 显式运行它。
- 实际执行 bundled yt-dlp + Deno 的公开源验证：YTM search 和 YTM WebM Opus 解析均提示需要登录，Bilibili DASH 链接返回 HTTP 412；没有用 fixture 冒充 live-source 成功，没有保存/提交响应或临时签名 URL。因此 P0.3 继续不勾选，凭据流程/主人账号与物理音频检查待后续验证，但不阻塞 P1 实现。
- 本地验证已通过：Rust fmt/Clippy（-D warnings）、27 项 Rust 单测、1 项显式 CPAL/null-sink 集成测试、`pnpm build`、12 项 Vitest、5 项 Chromium tests、`pnpm test:desktop`（真实拖动 (120,90)→(200,130)、最大化/还原/最小化/关闭、SQLite schema 2/WAL）、`pnpm tauri build`（deb/rpm）、Windows MSVC `cargo xwin check`。依赖树确认无 openssl-sys；既存 jsdom canvas 提示非失败。Linux 原生 desktop driver 的私有 portal 提示无 PipeWire，不影响窗口验收；CPAL 音频由独立 PulseAudio 空设备另行验证。
- 已知范围：在线音频仍为各 512 MiB 上限的整轨下载/PCM；Symphonia MKV 0.6.1 未传递 DiscardPadding，WebM 会保留不到一个 packet 的尾部 padding；尚无渐进播放、高质量重采样、无缝切歌、持久化导入/点赞、真实账号、歌词页和完整英文切换。P0.4 的新 Windows NSIS 产物已由本轮远端 CI 确认，Windows 实机仍待主人验证。
- 代码已提交推送 `d6f8b4e`；[CI run 47686998369](https://github.com/augustlies/melo-desktop/actions/runs/47686998369) **全部成功**：Frontend checks、Rust checks (Linux)、Windows NSIS build 均全绿。已读取 Linux job 日志，确认 27 项单测、四格式 CPAL 检查与录音 **57,606 non-silent samples / RMS=0.1380**、真实拖拽及窗口控制全部通过。上传 `melo-browser-evidence`、`melo-native-linux-evidence`、`melo-windows-nsis` artifacts；下载核对 `Melo_0.1.0_x64-setup.exe`，59,129,828 bytes，识别为 Nullsoft Installer PE。结尾只补本文档交接，使用 `[skip ci]`，不重复构建已验收的相同代码。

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
1. 最高优先级 02:24 液态玻璃反馈已经处理，见本轮截图；不要回退成不透明底色。P0.3 剩余 live YTM/哔哩哔哩验证需要账号/上游允许，物理声卡与 Windows 实机需主人验证，按 AGENTS.md 不阻塞后续代码建设。
2. P1.1–P1.3 实现和隔离自动化已完成（见本轮记录），真实账号/Windows/远端延迟待主人验证。下一块按顺序推进 **P1.4**：ListenBrainz metadata lookup 与 easy/medium/hard radio provider、Last.fm BYOK/LLM JSON 接口、播放事件落盘与冷却/切歌惩罚、70/30 编织和 5 首艺人间距的确定性测试，再接首页推荐与队列；fixture 与 live 验证继续区分。保持 external_track_ids / track_sources 分工与请求 ID，不回退现有玻璃或凭据隔离。
3. P0.3 后续专项：做真实 Tauri UI 文件选择→点播的端到端验收（本轮已有 frontend session 测试 + 独立生产 CPAL 录音）；逐步替换整轨下载/解码为渐进有界管线，持续维护 load ID 和取消语义。WebM DiscardPadding、rubato 和更精确设备时钟属于 P2 音频打磨，勿把当前基础帧映射当作完成。
4. P2.1 仍需 Speed Dial 持久化 pin/reorder、HCT palette worker 和完整 2,000 首虚拟滚动验收；现有玻璃/纯色、原创封面与队列/外观弹窗为基础。P2.2 歌词页尚未实现，不能用现有播放器截图充当歌词证据。Windows Snap Layout/多 DPI、WASAPI 继续待主人实机验证。
