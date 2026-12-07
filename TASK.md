# 施工单：桌面版 Melo（melo-desktop）

你是这个仓库唯一的施工者，在无人值守的循环里一轮一轮跑（每轮是一次全新会话）。主人在睡觉/上课，**不要停下来问问题，自己拍板**，把决定写进 PROGRESS.md。

## 目标
按 `docs/RESEARCH.md`（主人的技术调研报告，必须先读第五章 5.1–5.4）从零做出“桌面版 aarush-io/melo”：Tauri v2 + React + TypeScript + Vite + Tailwind v4 + glisse 液态玻璃，Rust 后端 symphonia + cpal + rusqlite(bundled, WAL) + yt-dlp sidecar。Linux（这台 titan）开发，交付 Windows 10/11 安装包。
期限：2026-12-07 北京时间 22:00 前完成 P0→P1→P2 全部验收清单（5.4），按顺序推进。

## 每轮怎么干
1. 先读 `PROGRESS.md`（没有就建），看上一轮交接和下一步。
2. 干下一块活：小步、能编译、能测。每完成一个清单项就 `git commit` 并 `git push origin main`。
3. 本轮结束前（感觉上下文快满、或干了很久）：更新 PROGRESS.md（清单勾选状态、本轮做了啥、遇到的坑、下一步具体干啥），提交并推送。
4. 全部 P0–P2 清单完成且 CI 出了 Windows 安装包后，在 PROGRESS.md 第一行写 `STATUS: DONE`。

## 验证规矩（每项都要真跑）
- `cargo clippy`、`cargo test`、`pnpm build`、`pnpm test`（自己加 vitest）都要过；Linux 上 `pnpm tauri build` 能出包。
- 这台机器没声卡没屏幕：音频用解码单元测试 + 空输出设备/文件输出验证；界面用 Vite 预览 + Playwright(chromium) 截图，存 `docs/screenshots/`，每个阶段末更新一次截图（首页、曲库、播放页、歌词页、设置）。
- Windows：写 `.github/workflows/release.yml`（windows-latest + tauri-apps/tauri-action，打 NSIS .exe），再加一个 `ci.yml`（push 时 Linux 检查 + Windows 构建，产物传 artifact）。推送后看 Actions 结果，修到绿。另用 cargo-xwin 在本地做 Windows 编译冒烟。
- 需要 Windows 实机、真实账号登录、真实耳朵才能验的项：做完代码和自动化测试后，在 PROGRESS.md 标“待主人实机验证”，然后继续往下，不要卡住。
- 需要的工具自己装（apt 装 libwebkit2gtk-4.1-dev 等、deno、yt-dlp、cargo-xwin、llvm、nsis、playwright 等）。

## 硬约束
- 全链路不许出现 openssl-sys（reqwest 用 rustls）；不引 FFmpeg/C++ 依赖。
- 单个 src-tauri 包、模块化；目录按 5.1；AGENTS.md 写进仓库。
- 不许把任何密钥、Cookie、token 写进仓库。Spotify/Last.fm 等一律用户自填（BYOK）。
- 仓库以后要公开：**不要复制** NeriPlayer-Desktop / EchoMusic（GPL）或其他项目的代码，只借鉴思路；第三方素材只用许可允许的。README 中英双语，写清楚怎么构建。LICENSE 先不加（主人定）。
- 界面默认简体中文，带英文切换。视觉对标 Melo（Speed Dial、封面取色渗透、玻璃/纯色切换），要好看，不要做成后台管理页。
- 别动这台机器上 /root/work 下其他目录和任何正在跑的服务（OpenBot、Keyguard、melo-zh 的 cron）。
- 不花钱、不发公开帖子、不把仓库改成公开。

## 仓库
- 本地：/root/work/melo-desktop；远程 `git@gh-melo-desktop:augustlies/melo-desktop.git`（私有），分支 main。
- 提交作者：`augustlies <augustlies@users.noreply.github.com>`。

## 看护提示
- （12-06 23:20）节奏太慢：每轮只做一小步就收工，照这速度一天做不完。每轮至少啃完一整个清单项（含验证）再结束，一轮干 30–90 分钟很正常；小改动不必每次都结束本轮。
- 没屏幕可以 apt 装 xvfb，用 xvfb-run 跑 pnpm tauri dev 做运行态冒烟；截图用 Vite preview + Playwright。
- 尽早把 .github/workflows（Windows NSIS 构建）推上去，让 CI 并行跑起来。
- （12-07 00:10）GitHub Actions 从 7a3419b 起全红：Windows NSIS 挂在「Download yt-dlp and Deno sidecars」步骤；Rust checks (Linux) 挂在 cargo clippy -D warnings（CI 上多半是 sidecar 二进制缺失或未用依赖告警）。下一轮先修好 CI 再继续功能，CI 绿了才算 P0.4。sidecar 下载要用固定版本 URL、Windows 用 pwsh 或 bash 都行但要写对文件名（带 target triple 后缀）。
- （12-07 01:05）titan 看不到私有仓库的 Actions 日志，看护会把失败日志放到 /root/work/md-ci/latest-ci-failure.txt（仓库外），先读它再改，别盲修。dcfadb3 的两个真实原因：
  1. Rust checks (Linux)：clippy 时 tauri::generate_context!() panic——frontendDist "../dist" 不存在。CI 在跑 cargo clippy/test 前要先 pnpm build（或 mkdir -p dist 放个占位 index.html）。
  2. Windows NSIS：PowerShell 7 里 [System.IO.Compression.ZipFileExtensions]::ExtractToDirectory 三参数重载不存在，deno zip 没解压，后面 copy deno.exe 报 ENOENT。改用 Expand-Archive -Path x.zip -DestinationPath dir -Force，或 tar -xf（Windows 自带 bsdtar）。
- （12-07 01:10）titan 已装 gh 并以 augustlies 登录（scope repo/workflow），你现在能自己看私有仓库 Actions：gh run list -R augustlies/melo-desktop、gh run view <id> --log-failed、gh run rerun、gh release 等。推送后自己盯 CI 直到绿，别盲修。别打印 token，也别把它写进仓库。

## 主人反馈（12-07 02:24，最高优先级，插队先做）
主人看了 p0-native-linux.png：「这个玻璃的效果不行，不如 melo」。现在的播放胶囊/顶栏只是半透明暗色块，看不出是玻璃。要求做到安卓 Melo 那种液态玻璃观感：
- 参考：Melo 截图 /root/work/melo-ref/docs/assets/img/readme/；Melo 玻璃实现 /root/work/melo-ref/app/src/main/java/in/melo/ui/glass/（MeloGlass.kt、ClearLiquidGlass.kt，GPL 只看思路不抄）；算法源头 /root/work/kyant-alg/backdrop（Kyant0，Apache-2.0，可移植着色/折射公式，保留许可头和 NOTICE）。
- Melo 参数：blur + lens(高 24dp, 强度 24dp, depthEffect, chromaticAberration) + Highlight.Default 边缘高光 + 发丝描边；不同表面分 Clear/Frost 两档。
- 关键是边缘折射（背景在玻璃边缘被弯折放大）、亮边高光、轻微色散、饱和度提升；玻璃底下要有有颜色的内容才看得出来（用当前歌曲封面做流动的模糊氛围背景、列表内容滚到胶囊下面可见）。
- 实现方向：Windows WebView2 是 Chromium，支持 backdrop-filter: url(#svg) 里的 feDisplacementMap/feTurbulence 等做折射，或用 WebGL/canvas 自绘；glisse 能做就充分用它（现在只用在一个按钮上，太少），不够就自己写，玻璃代码都放 src/components/glass/。Linux WebKitGTK 不支持时降级为磨砂。
- 覆盖：底部播放胶囊、顶栏按钮、侧栏选中项、磁贴悬停、弹窗。做完用 Playwright（Chromium）截图到 docs/screenshots/glass-*.png，自己看图对比 Melo 截图挑毛病再改，直到一眼能看出是液态玻璃。

## 主人反馈 2（12-07 10:28，最高优先级，插队先做）
主人看了 glass-home.png：「还是感觉一股怪味，灰蒙蒙的」。对照 /root/work/melo-ref/docs/assets/img/readme/home.png、player.png，差别在这里，逐条改：
- Melo 底色是接近纯黑（深色）/ 干净白（浅色），只在边角有一点点封面取色的暗绿光晕；我们是满屏棕灰雾状渐变 + 大面积半透明灰罩层，所以发闷发脏。去掉全屏雾化渐变和灰色蒙层，底色改纯净深色，氛围光只留很淡的一角。
- Melo 内容（封面、磁贴）是全出血、高饱和、实色直接铺，不盖玻璃；我们给磁贴、侧栏、区块都套了半透明灰面板。玻璃只用在浮在内容上的东西：底部播放胶囊、顶栏圆按钮、选中态药丸、弹窗。其他表面用实色或干脆无底。
- 玻璃本身要「清」不要「雾」：减小模糊/白雾 tint，提高饱和度（backdrop saturate 1.6–1.8 左右）和亮度，让底下的颜色透出来更鲜；描边是细亮发丝线，不要灰边。
- 文字对比度拉高：主文字纯白/近黑，次级文字别用灰褐色。
- 封面示例图换成更鲜艳、对比更强的插画或纯色块，别用低饱和灰粉调。
- 改完用 Playwright 截 docs/screenshots/clean-home.png 等，跟 Melo 截图并排自己看：整体要「黑底 + 鲜艳封面 + 少量清透玻璃」，不灰不雾才算过。

## 主人要求 3（12-07 14:24，插队先做）：自动更新
主人原话：「要能热更新，不要每次更新还要我自己拉一个安装包」。
- 用 tauri-plugin-updater（+ process 插件重启）：启动时和每 6 小时后台检查，有新版自动下载，下完弹一个小提示「新版本已准备好，重启更新」，点一下即装（Windows installMode passive，不弹安装向导），也可设置里关自动更新。
- 生成 updater 签名密钥对：公钥写进 tauri.conf.json；私钥和密码只放 GitHub Actions secrets（TAURI_SIGNING_PRIVATE_KEY / _PASSWORD），本机备份放 /root/work/md-secrets/（chmod 600），绝不进仓库、不打印。
- CI：main 上 tauri.conf 版本号变化时，自动打 tag、构建签名 NSIS、生成 latest.json、发 GitHub Release。每次有功能合入就递增补丁版本号。
- 更新地址先写成可配置的 endpoints（占位 https://github.com/augustlies/melo-desktop/releases/latest/download/latest.json）；仓库目前私有，私有仓库的 Release 未登录下载不到，最终放哪等主人定，先别把任何仓库改公开。
- 加单测/模拟服务器测试：旧版本能发现新版本、签名错误会拒绝。

## 主人决定（12-07 15:31）：源码公开
仓库 augustlies/melo-desktop 已改为公开。所以：
- 自动更新地址就用 https://github.com/augustlies/melo-desktop/releases/latest/download/latest.json，Release 公开发布。
- 补 LICENSE（选 MIT 或 Apache-2.0，与已有依赖许可兼容；若移植了 Kyant0 backdrop 的算法，用 Apache-2.0 并加 NOTICE 标注来源）。README 补安装说明和截图。
- 公开后更要守住：任何密钥、cookie、token 不进仓库和 CI 日志；提交前自查。

- [看护 16:40] 上一轮空转近两小时无提交、反复"Stopping work"。新一轮请直接：先 gh run list 看最近 CI 失败（settings modal 测试），修好提交推送，再继续 PROGRESS 未完成项；不要等待回应或自行宣布阻塞，遇到重连错误就重试。

## 第二阶段（12-07 17:25 主人：「继续优化，把这个播放器变好 100 倍」）
P0–P2 之后不停，持续打磨到 2026-12-20。不要写 STATUS: DONE。每轮挑最影响「好用、好看、好听」的事做，做完发补丁版本（自动更新会推给主人）。方向，按价值排：
1. 播放体验：秒开（预取下一首、缓存流地址）、切歌无缝、拖进度不卡、断网/失效自动换源、音量/均衡器、睡眠定时、播放记忆（重开接着放）。
2. 界面：对标 Apple Music / Spotify 桌面版的完成度——全屏「正在播放」页（大封面+封面取色背景+逐字歌词大字滚动）、迷你播放器/置顶小窗、流畅过渡动画、键盘快捷键和全局媒体键、托盘菜单、深浅色都精致，所有页面无粗糙空状态。坚持纯净底+鲜艳封面+清透浮层玻璃，不要回到灰蒙蒙。
3. 发现：搜索更快更准（联想、历史、按歌手/专辑/歌单分组）、首页推荐更像人选的、电台/无限续播。
4. 曲库：拖文件夹导入本地音乐、标签/封面自动补全、智能歌单、多选批量操作。
5. 稳定性：启动速度、内存、长时间播放不泄漏、崩溃自动上报到本地日志；每项改进写测试。
每轮在 PROGRESS.md 记「本轮改了什么、怎么验证的、截图」，截图放 docs/screenshots/v2-*.png，自己看图挑毛病。不碰主人账号密码；需要真实账号/Windows 实机才能验证的写进「待主人验证」。
