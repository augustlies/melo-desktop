# 桌面端 Melo 个人音乐播放器工程落地技术调研报告（2026 版）

从零构建定位为“桌面端版 aarush-io/melo”、在 Linux 开发调试并交付至 Windows 10/11 运行的个人音乐播放器，在 2026 年的 Tauri 与 Rust 生态下已经具备轻量化、高帧率与数据完全自持的成熟工程路径。最终推荐锁定的端到端技术架构为：前端采用 **Tauri v2（2.10–2.13）+ React 18/19 + TypeScript + Vite + Tailwind CSS v4（@tailwindcss/vite 4.3.5）+ glisse 1.0.2 + @tanstack/react-virtual 3.14.31**，通过严格的 Z 轴合成层隔离规避液态玻璃折射在 WebKitGTK 与 WebView2 下的重绘坍塌；后端收敛为**纯 Rust 单体模块化结构**（避免过早拆分为多 Crate Workspace），以 **symphonia 0.6.1 + opus-decoder + cpal 0.18.0 + stream-download 0.16.1** 替代存在无间隙播放限制的 rodio 或引入 C++ 编译负担的 FFmpeg，并由 **rusqlite 0.41.1（bundled + WAL 模式）** 承载曲库、多源懒匹配缓存与本地推歌重排引擎<sup>1</sup>。

面向 2025–2026 年上游接口与平台风控的剧烈变动，本调研提前定位了四条必须在一开始就写入架构约束的工程红线。第一，**Last.fm 付费墙剧变**：自 2026 年 12 月 1 日起，Last.fm 仅对已有 API Key 的 Scrobble 相关方法免除付费，新建 API Key 以及调用 track.getSimilar、artist.getSimilar、tag.getTopTracks 等推歌元数据接口均已强制要求 Last.fm Pro 订阅，因此必须将 **ListenBrainz（LB Radio）** 扶正为免费主召回源，将 Last.fm 调整为可选 BYOK（自备 Pro Key）增强源<sup>13</sup>。第二，**Spotify 2026 Dev Mode 收紧**：2026 年 2 月新规要求开发者应用所有者持有 Spotify Premium、回调必须使用显式回环 IP http://127.0.0.1:PORT、歌单端点更名为 /items 且仅返回用户本人创建或协作的歌单内容，所幸官方在 3 月 9 日撤销了删除 external_ids 的计划，跨源精准锚点 **ISRC 得以保留**<sup>17</sup>。第三，**YouTube SABR 与 yt-dlp 强制 JS 运行时**：自 2025 年 11 月起 yt-dlp 解析 YouTube 强制依赖外部 JavaScript 运行时（推荐 Deno ≥2.3 或 QuickJS-NG ≥0.12.0）及 yt-dlp-ejs，且在 2026 年 web_safari 下线与 SABR 推进背景下需配合 PO Token 生成器应对 403 风控<sup>21</sup>。第四，**Windows 系统层集成暗坑**：Windows Credential Manager 单条凭据存在 **2,560 字节硬上限**（会直接拒存 Google/YTM Cookie），且 Windows SMTC 媒体控件无法解码 WebP 封面图（必须本地转码为 PNG）<sup>27</sup>。

## 一、Tauri v2 + React + 0kzh/glisse 跨平台工程与参考借鉴

### 1.1 参考项目拆解：借鉴精华与精简架构避坑

在动手初始化仓库前，对 cwuom/NeriPlayer-Desktop、hoowhoami/EchoMusic 与 aarush-io/melo 三个同类项目的架构取舍进行横向拆解，能够清晰划定个人桌面播放器 MVP 的能力边界，避免早期陷入工程复杂度泥潭。

| **参考项目**                 | **核心技术栈与体量**                                                                               | **最值得借鉴的工程设计**                                                                                                                                                                                                                                                                                                | **从零自建 MVP 应规避的过度复杂点**                                                                                                                                                                                                                                                                                                               |
|------------------------------|----------------------------------------------------------------------------------------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| **cwuom/NeriPlayer-Desktop** | Tauri 2 + Vue 3 + TypeScript + Rust Workspace（GPL-3.0）<sup>30</sup>                              | 严格双进程边界（前端绝不直连音乐平台，全部请求、文件与系统操作经 Rust IPC，并为异步请求附带序列号防旧结果覆盖新状态）<sup>32</sup>；严禁在 async 命令内持有 PlayerEngine 锁，统一通过 run_player_blocking 调度<sup>32</sup>；基于私有 GitHub 仓库或强 ETag WebDAV 的元数据自托管同步（绝不同步音频文件）<sup>33</sup>。 | 拆分为 6 个独立子 Crate（neri-common/model/platform/playback/library/listentogether）并维护 module-boundaries.json 门禁与 Android 端手写对齐的 ProtoBuf 字段<sup>32</sup>；在 build.rs 中内嵌 C++ FFmpeg Shim 与 10+10 段原生 DSP 编译链（会严重破坏跨平台编译流畅度）<sup>32</sup>；一起听（Listen Together）WebSocket 联机子系统<sup>32</sup>。 |
| **hoowhoami/EchoMusic**      | Electron 43.7 + Vue 3.5 + Vite 8 + Node.js 本地服务 + Rust NAPI（napi-rs）（GPL-3.0）<sup>35</sup> | 即便使用 Electron 外壳，仍把音频解码与输出下沉至 Rust 原生扩展，并在切换 DSP 预设时保留已缓冲音频防止切换卡顿与爆音<sup>35</sup>；外部插件仓库通过统一清单（echo-plugins.json）解耦主题与功能扩展<sup>37</sup>。                                                                                                        | Electron 带来庞大安装包体积（Linux 发行包达 93–148 MB）<sup>36</sup>与“Node.js 进程内服务 + napi-rs 桥接”双后端冗余；强依赖单一平台（酷狗）第三方 Node 逆向 API，抗风控与广覆盖能力不足<sup>35</sup>。                                                                                                                                            |
| **aarush-io/melo**           | Kotlin 原生 Android（Android 8.0+）<sup>39</sup>                                                   | 克制的视觉层级（Home 顶部首屏 Speed Dial 固定网格、封面动态取色渗透至全页、Liquid Glass 支持透明度/模糊/饱和度/色调微调并可一键切回纯色 Solid 风格）<sup>39</sup>；Spotify 纯元数据定位（绝不尝试直连加密音频流，统一映射至 YouTube Music 播放）<sup>39</sup>；预留第三方无损音源 Add-on 架构<sup>39</sup>。            | 重型端侧 AI 混音引擎 AutoMix（集成 ONNX Runtime、Beat This!、open-unmix 与 Signalsmith Stretch 做节拍与人声分离）<sup>39</sup>；基于 libusb/Oboe 的 USB DAC 独占位精确输出（桌面端首期应优先保证 WASAPI 与 PipeWire 稳定共享输出）<sup>12</sup>。                                                                                                 |

综合上述拆解，自建项目的整体骨架应确立清晰的 Tauri v2 双进程边界：WebView 渲染进程仅承担 Melo 界面呈现、动态取色、虚拟列表与逐词歌词渲染，通过携带递增序列号的 IPC 命令与低频时钟锚点事件与后端通信；Rust 原生后端进程不再拆分多 Crate Workspace，而是在单一 src-tauri 包内划分为音频引擎、多音源调度、SQLite 推歌存储、系统认证集成四大模块。这种高内聚的单包模块化结构既继承了 NeriPlayer 的并发安全纪律<sup>32</sup>，又大幅降低了 AI Coding Agent 跨 Crate 修改 Trait 与依赖图的出错率。

### 1.2 0kzh/glisse 在双端渲染内核下的表现差异与性能红线

glisse（npm 包名 glisse，2026 年 10 月下旬开源，当前版本 **1.0.2**，MIT 协议，零运行时依赖，要求 React 18+）并非简单的 backdrop-filter: blur() 半透明磨砂封装，而是完整实现了 23 个 iOS 26 风格控件（涵盖 Button、Switch、Slider、SegmentedControl、TabBar、Toolbar、Sheet、Menu、Sidebar 等）与 4 种玻璃材质的液态玻璃组件库<sup>1</sup>。它在导入时会自动将自身样式表注入 \<head\> 最前端（确保宿主 Tailwind 样式默认胜出，也支持在入口显式导入 glisse/styles.css），并提供面向 AI 编程助手的官方技能包 \`npx skills add 0kzh/glisse<sup>40</sup>。

然而，Tauri v2 在开发机与交付端运行于两套截然不同的浏览器内核——Windows 10/11 使用 **Edge WebView2（Chromium/Blink）**，Linux 使用 **WebKitGTK（WebKit）**——在液态玻璃折射、CSS backdrop-filter 与弹簧动画三个层面存在实质性差异，必须提前划定性能红线。

在**边缘折射机制**上，液态玻璃的核心质感来源于模拟 Snell 定律的边缘位移折射与轮廓高光<sup>40</sup>。Chromium 支持通过 backdrop-filter: url(#svg-filter) 直接对元素后方的实时合成像素执行 SVG feDisplacementMap 滤镜，但 **WebKit 内核（包含 Safari 与 Linux WebKitGTK）长期存在未解决的标准互操作缺陷（WebKit Bug \#245510），不支持在 backdrop-filter 中执行 feDisplacementMap**<sup>44</sup>。为此，glisse 采用双路径策略：当未标记背景节点时，仅 Chromium 呈现实时折射，WebKit 退化为磨砂与高光描边；只有在底层背景元素显式添加 **data-glisse-backdrop** 属性后，glisse 才会在 WebKit 与 Firefox 中通过**复制背景节点并对副本施加 SVG 滤镜**的方式补齐边缘折射效果<sup>40</sup>。

在**滤镜开销与弹簧动画**方面，目前尚无针对 glisse 在 Linux WebKitGTK 与 Windows WebView2 之间弹簧动画帧率的独立第三方基准测试（流传的 120fps 表现源于作者与媒体在 Chrome 和 Safari 上的报告）<sup>48</sup>。从底层渲染管线机理来看，弹簧交互若仅驱动 transform 与 opacity，在双端合成器上均较为轻量；但一旦在拖拽、滚动或弹窗缩放过程中高频改变玻璃层尺寸或导致底层大子树重排，双端都会触及性能天花板。在 Linux WebKitGTK 端，有评测指出 WebKit 执行此类 SVG 位移滤镜时可能回落至 CPU 计算（单帧耗时约 40 ms 级别）<sup>40</sup>，尽管 WebKitGTK 2.54（2026 年 9 月发布）已将合成绘制迁移至 Skia 调用，减少了滤镜与遮罩的中间缓冲开销<sup>50</sup>，弱 GPU 或软件合成器环境下叠加多层 backdrop-filter 仍会显著掉帧<sup>51</sup>。在 Windows WebView2 端，Chromium 134 起亦曾曝出 backdrop-filter 结合 SVG feDisplacementMap 在超大尺寸元素（如 2000–3000px 宽全屏面板）上出现长 Commit/Paint 阻塞的已知回归（Chromium Issue \#404285923）<sup>52</sup>。

因此，隔离千首级长列表并守住流畅度必须执行三条硬性约束：其一，曲库与歌单长列表全部交由 **@tanstack/react-virtual（3.14.31）**<sup>10</sup> 虚拟化，将活跃 DOM 行数锁死在视口可见范围（约 20–40 行）；其二，**data-glisse-backdrop 严禁挂在滚动内容区或虚拟列表容器上**（否则在 WebKitGTK 下触发大子树 DOM 克隆，导致滚动同步抖动、重复 ID 与无障碍焦点陷阱<sup>44</sup>），而必须**唯一挂载于最底层的低频静态/缓变封面氛围背景层**，中层内容区独立滚动并施加 contain: layout style paint 隔离；其三，仅在底部悬浮播放胶囊、顶部轻量导航栏、弹窗 Sheet 与滑块等**小面积浮层**克制使用 glisse，并参照 Melo 的 Solid 模式在全局提供 html\[data-perf="low"\] 一键降级开关，关闭全部 SVG 折射与模糊，同时响应系统的 prefers-reduced-motion 关闭非必要弹簧动画<sup>39</sup>。

<img src="media/image9.png" style="width:6.45833in;height:3.52083in" />

### 1.3 Windows 11 无边框标题栏、窗口材质取舍与跨平台交付管线

在 Windows 11 窗口定制上，Tauri v2 最简单的无边框路径是在 tauri.conf.json 中将 "decorations": false，配合前端 data-tauri-drag-region 与 src-tauri/capabilities/default.json 中的 core:window:allow-start-dragging、core:window:allow-internal-toggle-maximize 权限，并在 Windows 端补充 CSS \*\[data-tauri-drag-region\] { app-region: drag; } 以支持触控与触控笔拖拽<sup>54</sup>。需要注意两点：data-tauri-drag-region 不会自动继承到子元素<sup>55</sup>；且关闭原生装饰后会丢失 Windows 11 鼠标悬停最大化按钮时弹出的 **Snap Layout（分屏布局）** 浮窗。工程上推荐分步落地：P0 阶段先用轻量自定义标题栏快速成型；P2 打磨阶段引入 **tauri-plugin-decoration（3.0.5）**，它在保持原生装饰隐藏启动后再接管自绘控件，完整保留 Windows 11 Snap Layout 命中区并在异常时自动回退原生框体（需注意其 Linux 支持要求 GTK 3.24、WebKitGTK 4.1 与 Wayland 环境，其他合成器未经发布认证，且 Windows 11 需在多 DPI 缩放下实测最大化按钮几何坐标）<sup>54</sup>。

在系统级窗口材质 window-vibrancy（当前版本 **0.8.1**，2026 年 9 月发布<sup>57</sup>）与 glisse 的配合取舍上，**明确建议默认放弃 Acrylic / Blur，采用不透明低饱和底板叠加 WebView 内部封面氛围渗透**。一方面，window-vibrancy 官方文档已对 Windows 10 1903+ / Windows 11 build 22000 上的 Acrylic（apply_acrylic）与 Windows 11 build 22621 上的 Blur（apply_blur）给出了明确的性能警告<sup>59</sup>；另一方面，开启窗口透明（transparent: true 与 body { background: transparent }\[cite: 57\]）会将杂乱的桌面壁纸混入播放器背景，直接削弱 Melo “单色低饱和底板 + 当前专辑封面动态渗透”的视觉纯净度，同时叠加 DWM 模糊与 glisse折射会徒增 GPU 带宽开销。如确有原生系统感偏好，仅建议在 Windows 11 且无封面/纯静息态时可选开启极低开销的apply_mica或apply_tabbed<sup>59</sup>。

在「Linux 开发机 → Windows 10/11 交付」构建管线上，本地交叉编译与云端 CI 的分工十分明确：

| **构建管线**                                            | **核心命令与前置依赖**                                                                                                     | **优势**                                                                                                                                                 | **局限与适用阶段**                                                                                                                                                       |
|---------------------------------------------------------|----------------------------------------------------------------------------------------------------------------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| **方案 A：Linux 本地 cargo-xwin**                       | pnpm tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc（Linux 端需装 llvm、nsis 与 cargo-xwin）<sup>61</sup> | 离线快速验证 Rust Windows MSVC 目标能否编通，直接产出 NSIS .exe 安装包，无需等待云端排队<sup>62</sup>。                                                  | 无法原生调用 Windows signtool.exe 签名（需另配 osslsigncode），不能产出依赖 WiX 的 .msi，也无法验证实机 WebView2 与 WASAPI 运行态<sup>62</sup>。适合开发期本地编译冒烟。 |
| **方案 B：GitHub Actions windows-latest（主推交付线）** | 使用官方 tauri-apps/tauri-action 在原生 windows-latest Runner 上构建并发布至 GitHub Releases<sup>62</sup>                  | Tauri 官方首选多端交付方案，原生 MSVC 工具链零折腾，个人项目在 GitHub Actions 免费额度内完全够用，且自动托管 Release 资产供应用内检查更新<sup>62</sup>。 | 需提交代码触发 CI，单次完整构建耗时略长（可通过 Rust Cargo 缓存大幅加速）。适合作为 P0 起的标准发布管线。                                                                |

无论走哪条管线，都必须死守两条**零踩坑跨编译依赖红线**：第一，**全链路禁用 openssl-sys**——在 Linux 交叉编译 Windows MSVC 目标时，链接 OpenSSL 静态库极易触发路径与符号错误<sup>66</sup>，因此 reqwest、stream-download 等网络 Crate 必须显式配置 default-features = false 并开启纯 Rust TLS（rustls-tls / reqwest-rustls）<sup>67</sup>；第二，**拒绝复杂 C++ FFI 依赖**——后端存储选用内置单文件 C 编译的 **rusqlite（features = \["bundled"\]）**<sup>9</sup>，音频全栈采用纯 Rust 的 symphonia + opus-decoder + cpal<sup>4</sup>，彻底绕开 FFmpeg 与 libopus\` 的交叉编译噩梦。

## 二、1:1 复刻 Melo 视觉体验与沉浸式逐词歌词

### 2.1 React + Tailwind CSS v4 + 0kzh/glisse 还原 Melo 设计系统

aarush-io/melo 的视觉辨识度建立在三个克制的原则之上：首屏即达的高效入口、由当前曲目封面驱动的全页动态色阶，以及仅落在交互浮层上的液态玻璃质感<sup>39</sup>。将其移植到桌面宽屏时，需要在“呼吸感留白”与“键鼠高信息密度”之间找到精确平衡。

在**空间布局与 Speed Dial 网格主页**设计上，整体窗体采用极简三段式结构：左侧或顶部配置克制的窄幅导航条，中部为自适应主内容视口，底部居中悬浮一只采用 glisse 渲染的胶囊播放条（Floating Player Pill），使播放控制脱离传统通栏底边栏的沉重感。Home 页面最顶部第一视口严格对标 Melo，直接放置 **Speed Dial 网格**<sup>39</sup>——在桌面宽屏下按断点自适应为 4–6 列正方形圆角磁贴，收纳用户手动固定（Pinned）的歌单、专辑、艺人或高频单曲；默认仅展示高对比度封面与极简标题，悬停时浮现即时播放控件。Speed Dial 下方衔接“防腻今日推荐流（70/30 混排）”与“最近收听”，曲目列表单行高度收敛在 48–52px，将平台徽标、音质标签等次级元信息收纳为低对比度单色小胶囊或悬停显示，让视觉焦点留在封面缩略图、排版层级与主色高亮上。

在**专辑封面异步取色与 Material You 色阶平滑渗透**上，推荐采用 Google 官方 Material Design 3 色彩算法库 **@material/material-color-utilities（0.4.0）**<sup>70</sup>，并放进独立 Web Worker 中执行以彻底规避主线程掉帧。当切歌事件触发后，Rust 后端先返回本地缓存封面路径（并按内容哈希查 SQLite artwork_palette_cache 表，命中即 0ms 复用）；未命中时，Worker 将封面缩放至轻量位图提取主种子色，利用该库的 **HCT（Hue / Chroma / Tone）** 色彩空间生成完整的亮/暗双模式色阶 Token（含底板 surface、容器 surfaceContainer、主题强调 primary 与文本对比色 onSurface）<sup>70</sup>。若某些轻量化卡片仅需快速提取主色与活力色，亦可辅以 **node-vibrant（4.0.4）** 或 **fast-average-color**<sup>71</sup>。生成后的色阶 Token 通过 CSS Custom Properties 注入文档根节点，与 Tailwind CSS v4（@tailwindcss/vite 4.3.5）<sup>11</sup> 的主题变量及 glisse 玻璃色调变量联动；底层 Layer 0 氛围背景采用双层柔和径向渐变交叉淡入（600–800ms Transition），让每首歌的色彩像墨滴一样平滑渗透整个画布而不产生刺眼的瞬间闪切。

### 2.2 逐词/逐字同步歌词：数据源级联与零重渲染 React 引擎

逐词卡拉 OK 同步歌词是 Melo 沉浸体验的核心环节<sup>39</sup>。桌面端落地需要同时打通**高覆盖逐词数据源级联**与**高帧率零卡顿前端渲染**两个工程环节。

在后端数据源编排上，由 Rust 统一发起四级级联检索并将结果落盘至 SQLite lyrics_cache，前端不感知具体供应商差异：

| **级联顺序** | **数据源**                                                    | **同步粒度与格式**                 | **2026 年接入要点与避坑指南**                                                                                                                                                                                                                                                                                                                                                                                                                                          |
|--------------|---------------------------------------------------------------|------------------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| **L1**       | **本地嵌入标签 / 同目录文件**                                 | 逐行 LRC / 增强 ELRC / TTML        | 本地曲库通过 lofty 0.25.5 读取内嵌歌词帧及同目录同名 .lrc/.ttml 文件，零网络开销<sup>8</sup>。                                                                                                                                                                                                                                                                                                                                                                         |
| **L2**       | **逐词词库（BetterLyrics 生态 / AMLL TTML DB / 网易云 YRC）** | **逐词/逐字（TTML / YRC / ELRC）** | **2026 关键限制**：api.betterlyrics.org/getLyrics（主源为按 ISRC 索引的 lrc.red）已实施分级限流与防滥用——**已有缓存的曲目可免 Key 读取，但未缓存曲目的上游回源需专属 X-API-Key（官方明确不对外发放），且高频抓取会触发边缘封 IP**<sup>73</sup>。因此必须先查本地 SQLite 缓存、严控回源频率，并级联查询众包开放库 **AMLL TTML DB** 与 **BetterLyrics Unison**；华语与日系曲目补充回退至网易云 music.163.com/api/song/lyric 解析 YRC 逐字时间轴及中文翻译<sup>73</sup>。 |
| **L3**       | **LRCLIB（lrclib.net）**                                      | 逐行同步 LRC                       | 完全免费开放、无需 Key。首选 GET https://lrclib.net/api/get 传入精确四元组（歌名、艺人、专辑、时长），未命中再降级 /api/search 并结合时长容差过滤<sup>75</sup>。                                                                                                                                                                                                                                                                                                       |
| **L4**       | **YouTube Music 原生歌词**                                    | 静态或逐行同步                     | 复用当前 YTM Track ID 顺带拉取作为兜底，保障冷门与翻唱曲目至少呈现可读纯文本歌词。                                                                                                                                                                                                                                                                                                                                                                                     |

在前端渲染实现上，首先必须评估开源组件的许可证与硬件开销：**AMLL（amll-dev/applemusic-like-lyrics）** 提供了目前前端最接近 iPad Apple Music 的弹簧物理滚动与逐词渐亮组件（含 React 绑定及 LRC/YRC/QRC/TTML 解析器），但该项目采用强传染性的 **AGPL-3.0 协议**，截至 2026 年底仅余单名活跃维护者，且官方标明全特效流畅运行在 1080p 与 4K 下分别建议 GTX 10 系和 RTX 2070 以上独显<sup>74</sup>。若项目定位个人闭源自用可直接参考其架构；若计划采用宽松开源协议（MIT），推荐重点参考 BetterLyrics 抽离出的 **MIT 协议独立 Web Component 逐词渲染引擎 better-lyrics/braccato**<sup>76</sup>，或自研轻量化 DOM 渲染器。

无论采用哪种渲染器，杜绝逐词歌词拖垮 React 性能的核心在于“低频时钟锚点 + 独立 requestAnimationFrame 直接操作 DOM”架构。切忌让 Rust 后端每 50ms 推送一次 currentTime 写入 React State 或 Zustand Store（否则会导致播放页与数百个词元节点每秒触发 20 次 Virtual DOM Diff）。正确做法是：Rust 音频引擎基于 cpal 0.18 新增的 StreamTrait::now() 硬件音频时钟<sup>12</sup>，仅在切歌、暂停/恢复、用户 Seek、变速以及每隔 1 秒的防漂移校准时，发送一条极简时钟锚点事件 { trackId, anchorPosMs, anchorInstantMs, isPlaying, playbackRate }。歌词组件内部脱离 React 状态流，在独立 rAF 回调中通过 pos = anchorPosMs + (performance.now() - anchorInstantMs) \* playbackRate 推算亚毫秒播放位置，经二分查找定位当前激活行与当前词元后，直接更新对应 DOM 元素的 CSS 自定义属性 --word-progress（驱动 background-clip: text / mask-image 扫光渐亮）与行级 transform: translate3d(...) 弹簧位移。整个逐词推进过程实现 **0 次 React 树重渲染**，在普通核显笔记本上也能稳定跑满显示器刷新率。

## 三、“防腻 + 避雷”混合推歌引擎、多账号登录与极低迁移成本

### 3.1 外部高质量音乐图谱对比与 2026 年政策剧变应对

自 2024 年 11 月 27 日起，Spotify 已对新注册应用关闭了 Recommendations、Related Artists 与 Audio Features 端点<sup>78</sup>，转向开放音乐图谱是桌面独立播放器的必然选择。但 2026 年底外部音乐图谱生态发生了实质性收紧，必须据此重构主副召回源优先级。

| **召回源**                                          | **2026 年 12 月最新政策与准入现状**                                                                                                                                                                                                                                                                                                                                                                                                                              | **核心接口、探索调节与关联度**                                                                                                                                                                                                                                                                                                                                                                                           | **Rust 接入策略与避坑指南**                                                                                                                                                                                                                                                                                                                                                                             |
|-----------------------------------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| **ListenBrainz / LB Radio（主推・零成本主召回源）** | 由 MetaBrainz 基金会运营，**完全免费、无付费墙**。但**重要避坑**：为抵御 AI 爬虫滥用，高开销端点 /1/explore/lb-radio 与 /1/metadata/lookup/ 目前均**不再支持完全无 Token 的匿名调用**，必须携带免费账号即可生成的 User Token（lb-radio 限流为单 Token 每 5 秒 5 次）<sup>13</sup>。                                                                                                                                                                              | GET /1/explore/lb-radio 原生支持 mode=easy\|medium\|hard 三档探索难度及多实体加权 Prompt（如 artist:(MBID):2:medium tag:(shoegaze,dream pop)::or）<sup>82</sup>。接口本身不提供独立数字流行度区间参数，而是通过 easy（偏熟悉热门）到 hard（偏小众探索）间接控制；如需精细流行度区间筛选，可调用 GET /1/lb-radio/artist/{seed_artist_mbid}，其直接返回相似艺人及各曲目的 total_listen_count 供本地区间过滤<sup>81</sup>。 | **MBID 映射技巧**：LB Radio 对艺人拼写极为严格（必须与 MusicBrainz 完全一致）<sup>83</sup>。Rust 后端应批量调用 POST /1/metadata/lookup/（附带免费 User Token）将本地红心与高完播曲目解析为 artist_mbids 与 recording_mbid 并永久存入 SQLite<sup>80</sup>。注意该端点默认映射到原版规范专辑而非精选集<sup>84</sup>，用于推歌召回反而更干净；若需精确发行版映射可按需回退 MusicBrainz API<sup>84</sup>。 |
| **Last.fm API（降级为可选 BYOK Pro 增强源）**       | **重大 2026 剧变**：自 **2026 年 12 月 1 日**起，Last.fm 强制要求持有 **Last.fm Pro 订阅**方可新建 API Key 及调用所有非 Scrobble 接口（官方在 11 月底仅对存量 Key 的 track.scrobble、track.updateNowPlaying、track.removeNowPlaying、auth.getToken、auth.getSession 豁免付费）<sup>13</sup>。官方 ToS 规定本地临时缓存总额上限为 **50 MB** 且不得静态归档，警告持续每秒多次调用可能封号（第三方 API 目录估算参考值约为 5 req/s/IP，未经官方确认）<sup>85</sup>。 | track.getSimilar、artist.getSimilar 与 tag.getTopTracks 在海量流行、独立及华语大众曲库上的协同过滤关联度依然优于 ListenBrainz<sup>13</sup>。                                                                                                                                                                                                                                                                             | 架构上作为**可选增强源**：应用零配置开箱默认走 ListenBrainz，若用户自身已订阅 Last.fm Pro 并在设置页填入自有 API Key，则自动激活并与 LB Radio 候选池做去重并集召回；同时严格遵守 50 MB 临时缓存上限与动态刷新要求<sup>86</sup>。                                                                                                                                                                        |
| **可选 LLM 自然语言点歌（扩展口）**                 | 兼容标准 OpenAI Chat Completions 协议，可无缝对接云端模型或本地 Ollama。                                                                                                                                                                                                                                                                                                                                                                                         | 将自然语言场景需求（如“深夜写代码、纯器乐或低人声、接近 Nujabes 但节奏更克制”）转化为精准候选曲单。                                                                                                                                                                                                                                                                                                                      | 为防止大模型幻觉胡编或推到雷区，Rust 后端先从 SQLite 组装精简品味画像（Top 15 红心曲目/艺人、近 14 天冷却艺人、高频秒切雷区艺人/标签），强制要求模型按 Strict JSON Schema 输出 20 首候选曲目 { title, artist, album?, reason, vibe_tags }，随后全部灌入本地冷却漏斗与多音源精准匹配器，未匹配或命中黑名单的条目直接剔除。                                                                               |

### 3.2 本地“防腻 + 避雷”重排引擎（SQLite 可落地打分与队列规则）

外部音乐图谱只解决“找得出关联新歌（召回）”，真正根治“天天推重复、老推不喜欢”的核心是完全运行在本地 SQLite 上的四阶段确定性漏斗：外部多路召回进入本地后，依次经过硬性冷却与黑名单剔除、基于细粒度听歌行为的动态打分重排，最终按 70/30 稳妥与探索比例交错编织为播放队列。

<img src="media/image8.png" style="width:6.45833in;height:3.52083in" />

在工程落地时，本地重排引擎由三组清晰且可单元测试的确定性规则构成。首先是**双维度冷却与歌手间距防抖**：所有近 **14 天**内有效播放（时长 ≥30 秒）的曲目强制过滤，且必须同时按 isrc、recording_mbid 与规范化指纹 norm_key（normalize(artist) + '::' + normalize(title)）三重比对，防止同一首歌的专辑版、单曲版与 Remaster 版绕过冷却；同样关键的是**曝光冷却**——近 **7 天**内已推入推荐队列但用户跳过或未点播的曲目立即写入 rec_cooldowns，彻底消灭“昨天不点、今天换个顺序继续推”的疲惫感。编织队列时维护长度为 5 的艺人滑动窗口，强制任意连续 5 首不出现同一主艺人，且单批 30 首推荐中同一艺人上限为 2 首。

其次是**细粒度负反馈惩罚与可解释正向重排**。play_events 表完整记录每次播放的 played_ms、duration_ms、end_reason（completed / manual_skip / seek_skip / manual_ban）及 is_looped。当一首曲目在播放 **2–30 秒之间触发 manual_skip**（排除前 2 秒的误触连点），引擎立即施加单曲强降权（-3.0 分并写入 60 天冷却；若累计秒切达到 2 次，自动升级为永久软黑名单 dislike_level = 2），同时对同主艺人的本地亲和度施加 -0.35 轻度衰减、对关联曲风标签施加 -0.15 微弱衰减，且艺人/标签负向衰减引入 30 天时间半衰期，避免用户某天临时不想听某类情绪而永久误杀整个曲风。单曲最终重排得分按以下公式计算：

<img src="media/image10.png" style="width:6.45833in;height:0.58239in" />

其中 <img src="media/image2.png" style="width:1.18321in;height:0.22498in" /> 为外部图谱归一化关联度，<img src="media/image7.png" style="width:0.45078in;height:0.22964in" /> 为红心标记，<img src="media/image3.png" style="width:0.76576in;height:0.22473in" /> 与 <img src="media/image4.png" style="width:0.45781in;height:0.22474in" /> 分别为历史完播与循环次数，<img src="media/image1.png" style="width:0.52266in;height:0.22761in" /> 与 <img src="media/image5.png" style="width:0.34414in;height:0.22663in" /> 为 SQLite 聚合的艺人/标签净亲和分，<img src="media/image6.png" style="width:0.41159in;height:0.22226in" /> 为单曲历史跳过惩罚。

最后是 **70% 稳妥同款 + 30% 高探索度队列编织**。引擎将召回候选显式划分为两个隔离桶：稳妥桶（占 70%）来源于基于近期红心与高完播艺人 MBID 调用的 LB Radio easy / medium 模式及可选 Last.fm 相似曲目<sup>83</sup>；探索桶（占 30%）来源于 LB Radio hard 模式（相似标签扩展、小众关联艺人或 recs::unlistened）<sup>83</sup>以及用户导入歌单中尚未播放过的长尾曲目。队列按固定节拍模板（如每轮 **2 首稳妥 → 1 首探索 → 3 首稳妥 → 1 首探索**，且第 1 首强制取稳妥桶最高分保证开场即贴合品味）交错输出，实现“熟悉感托底、惊喜感不断线”的日常听感。

### 3.3 多账号登录与零摩擦迁入/迁出

在 **YouTube Music 登录**方面，Tauri v2 自 **2.4.0** 起原生提供了 WebviewWindow::cookies_for_url(url) 接口，支持完整读取包含 HttpOnly 与 Secure 标志的会话 Cookie；tauri-runtime **2.13.0** 进一步支持 Windows WebView2 命名 Profile，可将登录会话与主界面数据隔离<sup>3</sup>。工程流程为：用户点击登录后，Rust 创建独立 ytm-login 窗口加载 https://music.youtube.com，轮询检测到 SAPISID、SID、VISITOR_INFO1_LIVE 等核心认证 Cookie 就绪后立即提取、写入本地加密凭据仓并**立刻销毁登录窗口**（防止页面常驻导致 Google 后台自动轮换令已提取 Cookie 失效）<sup>91</sup>。考虑到 Google 偶尔会拦截嵌入式 WebView 登录，界面上务必保留一个“从桌面浏览器粘贴 Cookie Header / cookies.txt”的手动兜底入口<sup>92</sup>。复用登录态后，既可同步个人 YTM 歌单与喜欢曲目，又能直接喂给 yt-dlp / rustypipe 用于流解析——若用户拥有 YouTube Premium，携带该登录态还可免除 GVS PO Token 校验并降低风控概率<sup>24</sup>。

在 **Spotify 登录**方面，必须逐条适配 **2026 年 2 月至 7 月的最新 Development Mode 规则**，切忌照搬旧版文档。首先，2026 年 2 月 11 日起，新建 Dev Mode 应用的所有者必须持有有效 **Spotify Premium 订阅**（断费即停用），单应用最多授权 5 名测试用户，2026 年 7 月 23 日起单开发者 Client ID 上限已回调至 25 个<sup>17</sup>；因此客户端绝不内置共享 Client ID，而是在设置页提供 3 分钟引导让用户自建个人应用并填入自己的 Client ID<sup>96</sup>。其次，OAuth 流程采用无 Client Secret 的 **PKCE** 授权，Rust 在本地回环地址起临时回调监听服务；**核心避坑点**在于 Spotify 官方已明确禁止 localhost 作为回调域名，必须使用显式 IPv4/IPv6 回环地址 **http://127.0.0.1:\<PORT\>/callback**<sup>19</sup>（另据 Spotify 开发者社区 2026 年 8 月的反馈，部分令牌存在约 180 天后需重新授权的现象，UI 应内置一键续期提示<sup>98</sup>）。第三，在 2026 端点适配上，同步本人红心曲库仍使用 **GET /v1/me/tracks**（每页最多 50 首，2026 年 8 月实测有效）<sup>20</sup>，拉取本人歌单列表使用 GET /v1/me/playlists（GET /users/{id}/playlists 已移除）<sup>17</sup>，读取歌单曲目已从 /tracks 全面更名为 **GET /v1/playlists/{id}/items** 且响应体路径变为 **items.items\[\].item**<sup>17</sup>；尤为关键的是，新规下该接口**仅返回用户本人创建或协作的歌单曲目**，对他人创建、用户仅收藏的歌单只返回基础信息而省略 items\[cite: 17, 20, 102\]。尽管 popularity、available_markets与批量GET /tracks?ids=...均已被移除且搜索上限缩至 10 条\[cite: 17, 18, 20\]，但官方已于 2026 年 3 月 9 日撤销了删除external_ids 的变更，因此所有拉回的曲目均完整保留 \*\*external_ids.isrc\`<sup>18</sup>，成为跨平台精准匹配的最强主键。

在**万能歌单导入与懒匹配**机制上，为消除迁移门槛，应用提供统一的“粘贴链接 / 拖入文件”入口并由 Rust 按域名分流解析元数据：对于 Spotify 公开歌单链接或 API 受限的他人关注歌单，自动回落至免登录解析公开 Embed 页面（open.spotify.com/embed/playlist/{id}）<sup>103</sup>，同时在界面诚实提示 Spotify 公开 Embed 存在 **50 首截断上限**（超过 50 首的他人歌单建议一键导入 Exportify CSV/M3U）<sup>105</sup>；对于 YouTube / YTM 歌单，直接调用 yt-dlp --flat-playlist -J 秒级拉取纯列表元数据；对于 B 站合集与公开收藏夹，通过 WBI 签名接口读取元数据（携带标准 Chrome UA 与 buvid3 防 412 风控）<sup>106</sup>；对于国内平台，网易云公开歌单可通过社区公开详情接口按 playlist_id 直接读取曲目、艺人、专辑与时长<sup>108</sup>，而 QQ 音乐在 2026 年缺乏稳定的免登录公开歌单接口（仅能依赖类似 NeriPlayer-Desktop 或 MusicFree 插件的社区逆向实现，建议同时将 CSV / M3U8 导入作为无损兜底通道）<sup>109</sup>。所有导入曲目均在 1–3 秒内先以 match_status = 'unmatched' 落盘至 SQLite，并立即向 entity_affinity 写入温和冷启动权重（如 +0.4），让新用户导入歌单的瞬间即可启动精准推歌；当用户点击列表中任意歌曲时，调度器立刻以最高优先级对该曲及其后两首待播曲目执行瞬时多源匹配，其余曲目则交由后台低速队列（限速防风控）静默缓存至 track_sources 表。

## 四、多音源自动兜底、高精度匹配与 Rust 原生播放引擎

### 4.1 统一 AudioSourceProvider 抽象与可插拔外部音源扩展

Rust 后端通过统一的异步 Trait 屏蔽内置源与外部扩展源的实现差异，使播放队列、缓存层与前端 UI 完全面向“逻辑曲目 ID”而非某个具体平台：

> Rust
>
> \#\[async_trait\]  
> pub trait AudioSourceProvider: Send + Sync {  
> fn id(&self) -\> &'static str; // "local" \| "ytm" \| "bilibili" \| "opensubsonic" \| "plugin:\*"  
> fn priority(&self) -\> u8; // 默认优先级（可由用户配置覆盖）  
> async fn search(&self, query: &SearchQuery) -\> Result\<Vec\<SourceCandidate\>\>;  
> async fn resolve_stream(&self, source_id: &str, quality: QualityPref) -\> Result\<ResolvedStream\>;  
> async fn health_check(&self) -\> ProviderStatus;  
> }

自动兜底调度器遵循“**本地/自建无损优先 → 语种偏好在线主力源 → 失败自动降级切源**”链路：播放任意逻辑曲目时，首先检索由 **lofty（0.25.5）** 扫描入库的本地硬盘无损/音频文件（零延迟、免网络）<sup>8</sup>以及用户已配置的自建服无损音轨；未命中再按曲目语种与特征路由至主力在线源——全球正版曲库优先 **YouTube Music**，华语、ACG 二次元与 Live 现场优先 **Bilibili DASH 音频流**。一旦首选源返回 HTTP 403/412、版权不可用或试听截断，解析器借鉴 NeriPlayer 的容错策略，先尝试同源次级音质，仍失败则立即顺延切换至次优先级 AudioSourceProvider 并累加原源 fail_count，全过程对听众几乎无感<sup>34</sup>。

面向外部音源插槽，建议提供由简到繁的三层可插拔扩展能力。第一层是**开箱即用的自建服协议（Navidrome / OpenSubsonic）**，直接集成纯 Rust 异步客户端 **opensubsonic**（完整覆盖 Subsonic 1.16.1 与 OpenSubsonic 扩展，支持 search3、getSong、stream_chunked 分块流式拉取及 getTranscodeDecision 转码协商；需特别处理 Navidrome 以 HTTP 200 包裹 JSON error 对象且省略空数组的特性）<sup>111</sup>。第二层是**轻量 HTTP 无损源契约**，仅需外部微服务暴露 GET /search?q=&isrc= 与 GET /resolve?id=&quality= 两个 JSON 端点并支持自定义鉴权 Header，即可 30 秒接入个人部署的社区无损源。第三层是 **MusicFree 风格外部插件兼容槽（P2 选配）**：社区大量插件遵循 IPluginDefine 接口规范（核心包含 platform、search、getMediaSource、importMusicSheet、getLyric）<sup>110</sup>，由于 P0 阶段已为 yt-dlp 配备了外部 JS 运行时（Deno 或 QuickJS），后续只需编写极薄的沙箱桥接脚本通过 JSON-RPC over stdio 将 JS 插件包装为 Rust 侧的 AudioSourceProvider，即可安全兼容社区插件而不污染 Rust 核心进程。

### 4.2 跨源高精度曲目匹配算法

将 Spotify 或第三方歌单元数据映射至 YouTube Music 与 B 站音频流时，直接取搜索首位极易命中含冗长剧情前奏的 MV、素人翻唱、Live 现场或伴奏消音版。推荐在 sources/matcher.rs 中实现如下四步确定性匹配打分流水线：

1.  **ISRC 强锚点优先检索**：当目标曲目携带来自 Spotify 或 MusicBrainz 的 isrc 时，优先以 ISRC 字符串直接向 YouTube Music 等支持源发起检索；若命中且候选时长与目标偏差 ≤3 秒，直接锁定为最高置信度（1.0），通常可直接命中官方自动生成的纯录音室 Topic 音轨。

2.  **元数据规范化与多艺人集合匹配**：对标题与艺人执行 Unicode NFKC 标准化、繁简统一与小写化，将合作艺人分隔符（feat.、ft.、&、、、/）拆分为艺人集合计算 Jaccard 重合度，同时提取括号内版本修饰词留待下一步校验。

3.  **版本关键词对称过滤**：维护敏感版本词表（live、cover、翻唱、伴奏、instrumental、karaoke、remix、nightcore、slowed、sped up、8d、mv、official video、reaction、钢琴版）。规则严格对称：当目标标题**不含**某关键词而候选标题**包含**该关键词时，施加硬惩罚（扣 0.5–1.0 分直接出局）；反之若目标标题明确标注 (Live)，则对不含 live 的录音室版降权。

4.  **时长容差与来源特征加权**：计算时长绝对误差 Δt = \|候选时长 - 目标时长\|。Δt ≤ 3 秒 记满分加权（+0.30），3–8 秒 线性衰减，Δt \> 15 秒 直接拒收（可精准剔除带片头片尾的 MV）。在 YTM 源中额外偏好 TrackType::Song 与官方 - Topic 频道（+0.15）<sup>117</sup>，在 B 站源中偏好官方音乐号与高码率 DASH/FLAC 音轨<sup>118</sup>。综合分门槛设为 0.72，低于阈值自动流转至下一音源兜底。

### 4.3 2026 年 YouTube 与 B 站音频流提取现状及 Sidecar 切换设计

2025 至 2026 年间，YouTube 与 B 站均大幅收紧了无认证流提取接口，选型必须紧贴最新现实。

在 **YouTube / YouTube Music** 侧，YouTube 已于 2025 年 4 月将 web 客户端的传统 HTTPS adaptiveFormats 切换为自研 SABR 协议，并在 2026 年 7 月下线了曾免登录免 PO Token 的 web_safari 客户端，部分会话下的 mweb 与 web_embedded 也正逐步转向 SABR-only<sup>25</sup>。与此同时，自 yt-dlp 2025.11.12 起（2026 年底已迭代至 2026.11.23 等版本），求解 YouTube JavaScript n-challenge **强制依赖外部 JS 运行时**——官方首选 **Deno ≥2.3**，其次为 Node ≥22 或 **QuickJS ≥2025-04-26 / QuickJS-NG ≥0.12.0**（Bun 已被弃用，旧版 QuickJS 执行耗时可长达数分钟）<sup>21</sup>。工程上有一个重要利好：**官方 PyInstaller 单文件可执行程序（yt-dlp.exe / yt-dlp_linux）已内置 yt-dlp-ejs（当前 0.8.0）求解脚本**<sup>21</sup>，只需在同目录放置 deno 或轻量 qjs 可执行文件即可工作<sup>21</sup>。针对非 YouTube Premium 用户的 GVS 403 风控，手动复制 PO Token 已因绑定 Video ID 而不再实用，2026 年标准做法是集成基于 Rust 的 **rustypipe-botguard（0.1.2，2026 年 11 月发布）** 或其配套 yt-dlp 插件（bgutil-ytdlp-pot-provider-rs / yt-dlp-get-pot-rustypipe），通过本地快照 bg_snapshot.bin 复用 BotGuard VM 环境高速签发 PO Token<sup>24</sup>。

在 **Bilibili** 侧，B 站并无官方公开 API，所有 api.bilibili.com/x/player/wbi/playurl 调用均强制要求 **WBI 签名（w_rid 与 wts 参数）**<sup>106</sup>。2026 年高频风控码包括 -352（WBI 签名过期/缺失或缺少 buvid3 设备 Cookie）、**HTTP 412**（IP 速率受限或 User-Agent 异常——2026 年实测即使 Cookie 与 WBI 均有效，未伪装标准现代 Chrome UA 仍会触发 412），以及 code: 0 但数据为空且仅返回 v_voucher 的静默风控<sup>106</sup>。解析 DASH 响应时可按权限选取常规音轨或携带 SESSDATA 解锁的杜比/FLAC 高规格音轨，且**严禁擅自替换已签名直链的 CDN Hostname**，否则会破坏签名直接报 403<sup>118</sup>。

基于上述现状，最稳妥的工程演进路径是 **“P0 yt-dlp Sidecar 双源快速闭环 → P2 原生 rustypipe 提速 + Sidecar 热更新兜底”**。P0 阶段通过 **tauri-plugin-shell（2.6.0，MSRV 1.90）** 的 externalBin 打包双平台 yt-dlp 二进制（按三元组命名 binaries/yt-dlp-x86_64-pc-windows-msvc.exe 与 binaries/yt-dlp-x86_64-unknown-linux-gnu）并同目录配轻量 qjs 或引导 deno\[cite: 21, 127, 128, 129\]，同时在应用数据目录设计\*\*独立 Sidecar 热更新机制\*\*（优先运行数据目录中经 yt-dlp -U更新过的最新二进制，找不到再回落至打包内置版），确保 YouTube 算法变更时用户无需等重打客户端安装包即可秒级恢复。P2 阶段在AudioSourceProvider 抽象后新增纯 Rust 的 \*\*rustypipe\*\*（开启 userdata特性）+rustypipe-botguard原生 Provider\[cite: 93, 125\]，将 YTM 搜歌与直链解析耗时从 Sidecar 冷启动级别压缩至进程内直连级别，若原生解析遇上游 A/B 测试波动则自动回退yt-dlp\` Sidecar。

### 4.4 音频引擎与系统集成选型结论

桌面端音乐播放器应当坚定采用 **Rust 后端原生播放引擎**，而非前端 Web Audio / \<audio\>。前端音频播放不仅无法直接为 B 站/YTM 防盗链流注入自定义 Referer/Cookie/User-Agent（被迫额外搭建本地 HTTP 代理服务器<sup>9</sup>），而且缺乏可控的跨采样率无间隙切换（Gapless）、真实 EBU R128 / ReplayGain 响度均衡管线与硬件时钟精度，在窗口最小化或后台切出时也更易受 WebView 调度策略影响。下方交互决策矩阵汇总了音频引擎、流提取、构建交付与外部图谱四个关键维度的 2026 最终选型与避坑红线。

<img src="media/image11.png" style="width:6.45833in;height:5.40625in" />

在 Rust 音频引擎内部选型上，虽然 rodio（0.22.1）上手最快且底层同样基于 cpal 与 symphonia，但上游在 2026 年正进行核心引擎重写，且多个 Rust 播放器项目明确指出 **rodio 在无间隙播放（Gapless）上存在上游结构性限制**<sup>6</sup>。因此最终生产引擎应直接采用 **symphonia 0.6.1 + opus-decoder + cpal 0.18.0 + stream-download 0.16.1** 配合定长无锁环形缓冲区（Ring Buffer）自建独立播放线程，从而完整掌控预解码 Gapless 衔接、软音量淡入淡出、ReplayGain / EBU R128 响度均衡与真峰值限幅器<sup>4</sup>。落地该引擎必须提前规避四处 2026 最新版本细节：

第一，**symphonia 0.6.1（2026 年 8 月发布，Rust 2024，MSRV 1.85）至今仍未内置 Opus 解码器**<sup>4</sup>；而 YouTube Music 音频大量使用 WebM/Opus 封装。解决方案是在 Cargo 中引入纯 Rust **opus-decoder** Crate 并注册到 Symphonia 的解码注册表，无需任何 libopus C FFI 绑定<sup>4</sup>。第二，**防范 Symphonia 0.6 的 Ogg/Opus Seek 崩溃**：实测发现若底层流探测期间未正确暴露可寻址性，首次拖动 Ogg/Opus 进度条会在音频线程触发 Option::unwrap() Panic 拖垮整个进程<sup>29</sup>；因此使用 stream-download（0.16.1，务必设置 default-features = false 并仅启用 http、reqwest-rustls、temp-storage 避免带入 OpenSSL）<sup>7</sup> 包装远程流时，对已知 Content-Length 的音频显式透传 is_seekable() == true，并在 seek() 调用外加 Panic 捕获保护。第三，**拥抱 cpal 0.18.0 的跨端升级并适配破坏性变更**：0.18.0 首次带来原生 Linux **PipeWire** 与 **PulseAudio** 后端（开启对应 Feature 后按 PipeWire \> PulseAudio \> ALSA 自动择优，根治过去 Linux 上直连 ALSA default 报 DeviceBusy 的顽疾；注意 Linux 宿主机需安装 libasound2-dev、libpipewire-0.3-dev、libdbus-1-dev），同时 Windows **WASAPI** 已支持系统默认设备切换自动重路由与可读 FriendlyName\[cite: 12, 131, 132\]；升级时须留意 0.18.0 默认采样率改为优先 \*\*48 kHz\*\*（不同采样率曲目无缝衔接时可引入纯 Rust 重采样库 \*\*rubato\*\*\[cite: 133\]），且创建音频流后\*\*必须显式调用 stream.play()\` 才会触发输出回调<sup>12</sup>。

在系统级集成 Crate 上，**souvlaki（0.9.3，MSRV 1.87）** 负责统一对接 Windows SMTC 与 Linux MPRIS2（Linux 端强烈建议启用 default-features = false, features = \["use_zbus"\] 走纯 Rust D-Bus）<sup>134</sup>。集成时存在两个高频实机暗坑：一是 Windows 初始化 MediaControls 必须传入主窗口的原生 HWND（在 Tauri v2 setup 钩子中通过 window.window_handle()?.as_raw() 提取 Win32WindowHandle）<sup>59</sup>；二是 **Windows SMTC 无法解码 WebP 格式的专辑封面**（即便系统装有 WebP 扩展也只显示空白占位图）<sup>29</sup>，而 YouTube Music 封面普遍为 WebP，因此 Rust 后端在缓存封面图时必须同步转存一份本地 PNG 缩略图专门供 SMTC 与 MPRIS 使用<sup>29</sup>。

至于本地密钥托管 **keyring**（稳定版 **3.6.2/3.6.3**，v4.x 已演进至默认每平台单一原生存储、v5 维基亦引入 zsecret 等新特性<sup>136</sup>），在 Tauri v2 双端落地时有两大必避暗坑：其一，**Windows Credential Manager 对单条凭据值存在 2,560 字节（1,280 个 UTF-16 字符）硬上限**<sup>27</sup>，完整的 Google/YTM Cookie 串或 Spotify OAuth 载荷极易超限触发 TooLong 导致 Windows 端登录直接失败（OpenAI Codex CLI 在 2026 年 2 月曾遭遇同一问题）<sup>27</sup>；其二，Linux 桌面依赖运行中的 Secret Service 守护进程（GNOME Keyring / KWallet），且每次 D-Bus IPC 读写耗时可达数十至数百毫秒<sup>137</sup>。最优雅的跨平台解决方案是采用**信封加密法（Envelope Encryption）**<sup>142</sup>：keyring 中**仅存一个 32 字节（Base64 仅 44 字节）随机生成的 AES-256-GCM 主密钥**，应用启动时只需读一次密钥环，随后用该主密钥将任意长度的 YTM Cookie、Spotify Refresh Token 与可选 API Key 加密落盘至本地 secrets.enc 文件。这一设计一次性同时根治了 Windows 2,560 字节截断与 Linux 密钥环高频读取卡顿问题（开发调试期还可按 cfg(debug_assertions) 降低解锁弹窗打扰<sup>32</sup>）。

## 五、可直接用于 AI Vibe Coding 的精简 MVP 蓝图

为确保本地 AI Coding Agent（在仓库根目录执行 npx skills add 0kzh/glisse 后<sup>42</sup>）能够稳定推进而不产生分层腐化，下面给出高度克制的单体目录约束、完整 SQLite 迁移契约、零锁定导出同步方案与分阶段验收清单。

### 5.1 精简 Tauri v2 目录结构与 AI 编程约束

| **目录 / 文件路径**            | **核心职责与 AI Coding Agent 强制边界（写入 AGENTS.md）**                                                                                                                                                                                      |
|--------------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| src/lib/ipc.ts                 | **唯一**允许调用 @tauri-apps/api/core (invoke) 与 listen 的通信层；封装递增 requestId 防旧异步结果覆盖新状态<sup>32</sup>。                                                                                                                    |
| src/stores/                    | 极简 Zustand 状态：playerStore.ts（仅存当前曲目、队列与低频时钟锚点，严禁存高频 currentTime）、themeStore.ts（动态取色变量与 glass/solid 模式）、libraryStore.ts。                                                                             |
| src/workers/palette.worker.ts  | 离屏调用 @material/material-color-utilities 异步提取封面 HCT 亮暗色阶，绝不阻塞 UI 线程<sup>70</sup>。                                                                                                                                         |
| src/components/glass/          | **唯一**允许导入 glisse 的目录：FloatingPlayerBar.tsx、FloatingNav.tsx、QueueSheet.tsx、GlassControls.tsx。                                                                                                                                    |
| src/components/lyrics/         | ImmersiveLyrics.tsx：独立 rAF 驱动逐词扫光与弹簧滚动，保证推进期间 React 树重渲染为 0。                                                                                                                                                        |
| src/pages/                     | HomePage.tsx（首屏 Speed Dial + 70/30 推荐流）、LibraryPage.tsx（@tanstack/react-virtual 虚拟列表，严禁挂 data-glisse-backdrop）、SearchPage.tsx、SettingsPage.tsx。                                                                           |
| src-tauri/src/main.rs & lib.rs | Tauri v2 Builder、插件初始化（shell、opener、dialog）、AppState 注入、窗口自定义与 souvlaki 媒体会话绑定。                                                                                                                                     |
| src-tauri/src/commands/        | 薄 IPC 命令入口（playback.rs、library.rs、recs.rs、auth.rs、import_export.rs）；仅做参数校验与错误映射，**严禁在 async 命令内持有播放引擎锁**<sup>32</sup>。                                                                                   |
| src-tauri/src/audio/           | Rust 原生播放核心：engine.rs（专用播放线程 + Command Channel）、decoder.rs（symphonia 0.6.1 + opus-decoder）、stream.rs（stream-download 0.16.1）、output.rs（cpal 0.18.0 WASAPI/PipeWire）、dsp.rs（ReplayGain / 音量平滑 / rubato 重采样）。 |
| src-tauri/src/sources/         | provider.rs（AudioSourceProvider）、matcher.rs（四步跨源精准打分器）、ytdlp.rs（Sidecar 与热更新管理）、bilibili.rs（WBI 签名与 DASH）、local.rs（lofty 0.25.5 扫描）、subsonic.rs（opensubsonic）、plugin.rs（HTTP/JS 外部音源桥）。          |
| src-tauri/src/recs/            | listenbrainz.rs（MBID Lookup + LB Radio）、lastfm.rs（可选 Pro Key）、llm_dj.rs（自然语言 JSON 点歌）、reranker.rs（冷却漏斗 + 切歌惩罚 + 70/30 队列编织）。                                                                                   |
| src-tauri/src/db/              | mod.rs（rusqlite 0.41.1 bundled + WAL 连接管理）、migrations.rs（幂等建表）、repo\_\*.rs 与 portability.rs（JSON/CSV/M3U 导出导入及 GitHub/WebDAV 同步口）。                                                                                   |
| src-tauri/src/auth/            | vault.rs（keyring 32B 主密钥 + AES-256-GCM 加密文件仓<sup>27</sup>）、ytm.rs（独立 WebView Cookie 提取）、spotify.rs（2026 PKCE 127.0.0.1 授权）。                                                                                             |

之所以在后端直接采用 **rusqlite（0.41.1，features = \["bundled"\]）** 而非官方 tauri-plugin-sql（2.6.0）<sup>8</sup>，是因为 tauri-plugin-sql 主要服务于前端 JS 直连 SQLite 的场景<sup>144</sup>，而本项目的推歌重排、冷却过滤、本地大曲库扫描与多源懒匹配全在 Rust 侧执行。直接由 Rust 掌控 rusqlite（配合 PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; 与精细复合索引）能避免跨 IPC 序列化损耗，并防止大歌单后台同步锁死播放记录写入<sup>29</sup>。

### 5.2 核心 SQLite 表结构（V1 初始化迁移脚本）

> SQL
>
> PRAGMA journal_mode = WAL;  
> PRAGMA synchronous = NORMAL;  
> PRAGMA foreign_keys = ON;  
>   
> -- 1. 统一逻辑曲库（平台无关的“一首歌”，支持多音源挂载）  
> CREATE TABLE IF NOT EXISTS tracks (  
> id TEXT PRIMARY KEY, -- UUIDv7  
> title TEXT NOT NULL,  
> artist TEXT NOT NULL,  
> album TEXT,  
> duration_ms INTEGER NOT NULL DEFAULT 0,  
> isrc TEXT, -- 最高优先级跨源锚点（Spotify 2026 保留）  
> recording_mbid TEXT, -- ListenBrainz / MusicBrainz 锚点  
> artist_mbid TEXT,  
> norm_key TEXT NOT NULL, -- normalize(artist) \|\| '::' \|\| normalize(title)  
> cover_url TEXT,  
> cover_local_png TEXT, -- 本地 PNG 缓存路径（确保 Windows SMTC 显示封面）  
> replaygain_db REAL,  
> loved INTEGER NOT NULL DEFAULT 0, -- 0/1 红心  
> dislike_level INTEGER NOT NULL DEFAULT 0, -- 0正常, 1轻度降权, 2永久拉黑  
> match_status TEXT NOT NULL DEFAULT 'unmatched', -- unmatched \| matched \| failed  
> created_at INTEGER NOT NULL,  
> updated_at INTEGER NOT NULL  
> );  
> CREATE INDEX IF NOT EXISTS idx_tracks_isrc ON tracks(isrc) WHERE isrc IS NOT NULL;  
> CREATE INDEX IF NOT EXISTS idx_tracks_norm ON tracks(norm_key);  
> CREATE INDEX IF NOT EXISTS idx_tracks_loved ON tracks(loved, dislike_level);  
>   
> -- 2. 多播放源匹配缓存（一首逻辑曲目可同时绑定本地/YTM/B站/Navidrome等）  
> CREATE TABLE IF NOT EXISTS track_sources (  
> id INTEGER PRIMARY KEY AUTOINCREMENT,  
> track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,  
> provider TEXT NOT NULL, -- local \| ytm \| bilibili \| opensubsonic \| plugin:\*  
> source_id TEXT NOT NULL, -- 本地路径 / videoId / bvid:cid / songId  
> quality_score INTEGER NOT NULL DEFAULT 0,  
> match_score REAL NOT NULL DEFAULT 1.0, -- 匹配打分器置信度 0.0~1.0  
> codec TEXT, -- flac \| opus \| aac \| mp3  
> fail_count INTEGER NOT NULL DEFAULT 0,  
> last_verified INTEGER NOT NULL,  
> UNIQUE(track_id, provider, source_id)  
> );  
> CREATE INDEX IF NOT EXISTS idx_sources_track ON track_sources(track_id, fail_count, quality_score DESC);  
>   
> -- 3. 播放历史与切歌/完播行为反馈（驱动本地重排）  
> CREATE TABLE IF NOT EXISTS play_events (  
> id INTEGER PRIMARY KEY AUTOINCREMENT,  
> track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,  
> started_at INTEGER NOT NULL,  
> played_ms INTEGER NOT NULL,  
> duration_ms INTEGER NOT NULL,  
> end_reason TEXT NOT NULL, -- completed \| manual_skip \| seek_skip \| manual_ban \| error  
> is_looped INTEGER NOT NULL DEFAULT 0,  
> source_origin TEXT NOT NULL -- manual \| rec_safe \| rec_explore \| llm_dj \| playlist  
> );  
> CREATE INDEX IF NOT EXISTS idx_events_track_time ON play_events(track_id, started_at DESC);  
> CREATE INDEX IF NOT EXISTS idx_events_started ON play_events(started_at DESC);  
>   
> -- 4. 冷却期表与艺人/标签亲和度  
> CREATE TABLE IF NOT EXISTS rec_cooldowns (  
> entity_type TEXT NOT NULL, -- track \| norm_key \| artist  
> entity_key TEXT NOT NULL,  
> reason TEXT NOT NULL, -- played \| exposed \| skipped \| manual_ban  
> cooldown_until INTEGER NOT NULL, -- Unix 秒，永久拉黑设为 9999999999  
> PRIMARY KEY (entity_type, entity_key)  
> );  
> CREATE INDEX IF NOT EXISTS idx_cooldown_until ON rec_cooldowns(cooldown_until);  
>   
> CREATE TABLE IF NOT EXISTS entity_affinity (  
> entity_type TEXT NOT NULL, -- artist \| tag  
> entity_key TEXT NOT NULL, -- 规范化艺人名或流派标签  
> score REAL NOT NULL DEFAULT 0.0,  
> skip_count INTEGER NOT NULL DEFAULT 0,  
> updated_at INTEGER NOT NULL,  
> PRIMARY KEY (entity_type, entity_key)  
> );  
>   
> -- 5. 歌单与 Home Speed Dial 固定磁贴  
> CREATE TABLE IF NOT EXISTS playlists (  
> id TEXT PRIMARY KEY,  
> name TEXT NOT NULL,  
> description TEXT,  
> cover_url TEXT,  
> origin_platform TEXT NOT NULL DEFAULT 'local', -- local \| spotify \| ytm \| bilibili \| netease \| csv  
> origin_id TEXT,  
> is_pinned INTEGER NOT NULL DEFAULT 0, -- 1 = 置顶显示于 Speed Dial  
> pin_order INTEGER NOT NULL DEFAULT 0,  
> created_at INTEGER NOT NULL,  
> updated_at INTEGER NOT NULL  
> );  
>   
> CREATE TABLE IF NOT EXISTS playlist_tracks (  
> playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,  
> track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,  
> position INTEGER NOT NULL,  
> added_at INTEGER NOT NULL,  
> PRIMARY KEY (playlist_id, track_id)  
> );  
>   
> -- 6. 歌词与封面动态取色持久化缓存  
> CREATE TABLE IF NOT EXISTS lyrics_cache (  
> track_id TEXT PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,  
> provider TEXT NOT NULL, -- local \| ttml_word \| yrc \| lrclib \| ytm  
> format TEXT NOT NULL, -- ttml \| elrc \| lrc \| plain  
> content TEXT NOT NULL,  
> translated TEXT,  
> fetched_at INTEGER NOT NULL  
> );  
>   
> CREATE TABLE IF NOT EXISTS artwork_palette_cache (  
> cover_hash TEXT PRIMARY KEY, -- cover_url 或字节 SHA256  
> seed_argb INTEGER NOT NULL,  
> tokens_json TEXT NOT NULL, -- Material You 亮/暗 CSS 变量 JSON  
> updated_at INTEGER NOT NULL  
> );

### 5.3 永不锁定与跨设备轻量同步规范

为保证个人听歌资产彻底摆脱平台与软件绑定，db/portability.rs 同时提供离线全量导出与自托管云同步两条路径。离线端支持一键导出带版本号的**完整 JSON 备份包**（包含全部逻辑曲库元数据、歌单、红心、黑名单、听歌事件历史与亲和度，严禁写入凭据与音频缓存文件），并支持任意歌单与红心列表一键导出通用 **CSV**（标准列：Title, Artist, Album, ISRC, DurationMs, Loved）与 **M3U8**（本地曲目写路径，在线曲目保留 \#EXTINF 元数据头），且可随时无损重导恢复。云端预留借鉴 NeriPlayer 的 SyncBackend Trait，首期对接两个零运维私有存储——**私有 GitHub 仓库**（通过 Personal Access Token 读写单一 sync-state.json，按 updated_at 与逻辑删除墓碑确定性合并）与支持强 **ETag** 乐观锁写入的 **WebDAV**，始终只同步轻量元数据而绝不同步音频文件<sup>33</sup>。

### 5.4 P0 到 P2 三阶段严格可执行验收清单

将下述清单直接写入仓库 AGENTS.md，要求 AI Coding Agent 逐项跑通验证并提交后再推进至下一阶段：

**P0 阶段：工程骨架、原生音频发声与双端构建闭环**

1.  初始化 Tauri v2 + React + TypeScript + Vite + @tailwindcss/vite（4.3.5）+ glisse（1.0.2）项目并安装 npx skills add 0kzh/glisse；验证 Cargo.toml 依赖树中不存在 openssl-sys，锁定 rustls-tls、rusqlite（0.41.1 bundled）、symphonia（0.6.1）、opus-decoder、cpal（0.18.0，Linux 开启 pipewire/pulseaudio）、stream-download（0.16.1，default-features = false）与 tauri-plugin-shell（2.6.0）。

2.  在 Linux 开发机运行 pnpm tauri dev，确认无边框拖拽标题栏、基础 glisse 底部播放条与 SQLite V1\_\_init.sql（WAL 模式）自动初始化正常。

3.  跑通 yt-dlp Sidecar（配同目录 Deno/QuickJS-NG 运行时）分别搜歌并解析 1 首 YouTube Music（WebM Opus）曲目、1 首 B 站 DASH 音频与 1 首本地 FLAC/MP3，经 Rust 原生音频线程解码由 PipeWire 发声，验证播放、暂停、切歌与拖动 Seek（确认 Ogg/Opus 拖动不触发 Panic）。

4.  落地 .github/workflows/release.yml（windows-latest + tauri-apps/tauri-action，CI 自动拉取 Windows 版 yt-dlp.exe 与 JS 运行时置入 binaries/），实测产出 Windows 10/11 NSIS .exe 安装包并在 Windows 实机验证安装启动与 WASAPI 播放发声。

**P1 阶段：“防腻 + 避雷”推歌引擎、多账号登录与零摩擦迁歌**

1.  落地 auth/vault.rs（keyring 托管 32 字节主密钥 + AES-256-GCM 本地加密文件），在 Windows 实机测试写入与重启读取超过 4,000 字节的模拟 Cookie 载荷，确认彻底绕过 2,560 字节系统上限。

2.  跑通 **YouTube Music 独立 WebView 登录**（cookies_for_url 读取 + 自动关窗 + 手动粘贴 Cookie 兜底）与 **Spotify PKCE 登录**（用户自填 Client ID、http://127.0.0.1:\<PORT\>/callback 回调、同步 GET /me/tracks 与本人 GET /playlists/{id}/items 并落盘 external_ids.isrc）。

3.  跑通**万能歌单导入与懒匹配**：实测粘贴 Spotify 公开链接、YouTube 歌单、B 站收藏夹与本地 CSV/M3U，验证 3 秒内落盘元数据并写入冷启动亲和分；点播未匹配曲目验证瞬时高精度匹配并播放（单元测试覆盖 MV/翻唱/Live/伴奏过滤与时长容差），后台队列低速静默补齐其余曲目；故意令主源报错验证自动切源兜底。

4.  跑通**混合推歌引擎**：接入 ListenBrainz /1/metadata/lookup/ 与 /1/explore/lb-radio（easy/medium/hard），预留 Last.fm Pro BYOK 与 LLM 心情点歌 JSON 接口；通过 Rust 单元测试验证：① 近 14 天已播与近 7 天已推曲目被强制过滤；② 2–30 秒手动切歌触发强降权与 60 天冷却，累计 2 次自动永久屏蔽；③ 生成的 30 首队列严格满足 70% 稳妥 + 30% 探索比例且连续 5 首不出现同一主艺人。

5.  上线**一键导出/导入**（完整 JSON 备份包 + 通用 CSV + M3U8），验证清空 SQLite 后从导出包 100% 恢复歌单、红心、黑名单与听歌历史。

**P2 阶段：1:1 Melo 视觉打磨、沉浸式逐词歌词、系统集成与插件生态**

1.  1:1 落地 Melo 视觉体验：上线 Home 顶部可固定与排序的 **Speed Dial 网格**；palette.worker.ts 接入 @material/material-color-utilities 提取封面 HCT 亮暗色阶并平滑渗透至底层氛围层与 glisse 变量；落实 Z 轴三层隔离（@tanstack/react-virtual 加载 2,000 首长列表实测顺滑滚动），提供“液态玻璃 / 纯色（Solid）”一键切换。

2.  上线四级级联歌词（本地 → 逐词 TTML/YRC → LRCLIB → YTM）与独立 rAF 时钟锚点逐词卡拉 OK 页面，经 React DevTools Profiler 验证逐词推进期间 React 组件树重渲染次数为 0。

3.  集成 **souvlaki（0.9.3）** 接管 Windows SMTC 与 Linux MPRIS2 媒体键，实测 Windows 锁屏与任务栏媒体浮窗完整展示歌名、艺人、播放进度与**本地转码 PNG 专辑封面**；集成 tauri-plugin-decoration（3.0.5）恢复 Windows 11 悬停最大化按钮的 Snap Layout。

4.  落地音频与扩展进阶能力：启用本地 ReplayGain / EBU R128 响度均衡、Symphonia 预解码 Gapless 无间隙切换与 rubato 重采样；接入原生 **rustypipe + rustypipe-botguard（0.1.2）** 升级 YTM 搜歌与直链速度（保留 yt-dlp Sidecar 兜底）；开放 OpenSubsonic（Navidrome）、轻量 HTTP 无损源与可选 MusicFree JS 插件槽，以及私有 GitHub 仓库 / WebDAV 轻量同步。

#### 引用的著作

1.  glisse/package.json at main - 0kzh - GitHub, [<u>https://github.com/0kzh/glisse/blob/main/package.json</u>](https://github.com/0kzh/glisse/blob/main/package.json)

2.  Changelog \| Kubeli, [<u>https://kubeli.dev/changelog/</u>](https://kubeli.dev/changelog/)

3.  tauri-runtime@2.13.0, [<u>https://tauri.app/release/tauri-runtime/v2.13.0/</u>](https://tauri.app/release/tauri-runtime/v2.13.0/)

4.  lyrion-anywhere/docs/plans/native-apps.md at main - GitHub, [<u>https://github.com/JameZUK/lyrion-anywhere/blob/main/docs/plans/native-apps.md</u>](https://github.com/JameZUK/lyrion-anywhere/blob/main/docs/plans/native-apps.md)

5.  Symphonia — Rust audio library // Lib.rs, [<u>https://lib.rs/crates/symphonia</u>](https://lib.rs/crates/symphonia)

6.  CHANGELOG.md - 10knamesmore/Mineral - GitHub, [<u>https://github.com/10knamesmore/Mineral/blob/main/CHANGELOG.md</u>](https://github.com/10knamesmore/Mineral/blob/main/CHANGELOG.md)

7.  stream-download - crates.io: Rust Package Registry, [<u>https://crates.io/crates/stream-download/0.16.1/dependencies</u>](https://crates.io/crates/stream-download/0.16.1/dependencies)

8.  sysutils/coxswain: Two-panel file manager for the terminal, Norton, [<u>https://www.freshports.org/sysutils/coxswain/</u>](https://www.freshports.org/sysutils/coxswain/)

9.  GitHub - velunahq/veluna: Ad-free desktop music streaming, [<u>https://github.com/rry0ku/veluna</u>](https://github.com/rry0ku/veluna)

10. tanstack/react-virtual - NPM, [<u>https://www.npmjs.com/package/@tanstack/react-virtual</u>](https://www.npmjs.com/package/@tanstack/react-virtual)

11. @tailwindcss/vite - npm, [<u>https://www.npmjs.com/package/@tailwindcss/vite?activeTab=versions</u>](https://www.npmjs.com/package/@tailwindcss/vite?activeTab=versions)

12. cpal 0.18 is out! Native PipeWire & PulseAudio, unified errors, and, [<u>https://www.reddit.com/r/rust/comments/1tzhn42/cpal_018_is_out_native_pipewire_pulseaudio/</u>](https://www.reddit.com/r/rust/comments/1tzhn42/cpal_018_is_out_native_pipewire_pulseaudio/)

13. Last.fm will start charging for API keys since December 1st, [<u>https://community.metabrainz.org/t/last-fm-will-start-charging-for-api-keys-since-december-1st/816060</u>](https://community.metabrainz.org/t/last-fm-will-start-charging-for-api-keys-since-december-1st/816060)

14. Scrobbling - Navidrome, [<u>https://www.navidrome.org/docs/usage/features/scrobbling/</u>](https://www.navidrome.org/docs/usage/features/scrobbling/)

15. Last.FM API Update: Pro will not be required to use scrobbling, [<u>https://www.reddit.com/r/selfhosted/comments/1y6r65n/lastfm_api_update_pro_will_not_be_required_to_use/</u>](https://www.reddit.com/r/selfhosted/comments/1y6r65n/lastfm_api_update_pro_will_not_be_required_to_use/)

16. Last.fm scrobbling in Navidrome will require a Pro-backed API key, [<u>https://www.reddit.com/r/navidrome/comments/1xzj4aq/lastfm_scrobbling_in_navidrome_will_require_a/</u>](https://www.reddit.com/r/navidrome/comments/1xzj4aq/lastfm_scrobbling_in_navidrome_will_require_a/)

17. February 2026 Web API Dev Mode Changes - Migration Guide, [<u>https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide</u>](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide)

18. Spotify Web API Alternative: Deprecated Calls, [<u>https://spotify.checkleaked.cc/spotify-web-api-alternative</u>](https://spotify.checkleaked.cc/spotify-web-api-alternative)

19. Redirect URIs - Spotify for Developers, [<u>https://developer.spotify.com/documentation/web-api/concepts/redirect_uri</u>](https://developer.spotify.com/documentation/web-api/concepts/redirect_uri)

20. Web API Changelog - February 2026 - Spotify for Developers, [<u>https://developer.spotify.com/documentation/web-api/references/changes/february-2026</u>](https://developer.spotify.com/documentation/web-api/references/changes/february-2026)

21. EJS · yt-dlp/yt-dlp Wiki - GitHub, [<u>https://github.com/yt-dlp/yt-dlp/wiki/ejs</u>](https://github.com/yt-dlp/yt-dlp/wiki/ejs)

22. yt-dlp/ejs: External JavaScript for yt-dlp supporting many runtimes, [<u>https://github.com/yt-dlp/ejs</u>](https://github.com/yt-dlp/ejs)

23. yt-dlp release 2025.11.12 : r/youtubedl - Reddit, [<u>https://www.reddit.com/r/youtubedl/comments/1oux9gy/ytdlp_release_20251112/</u>](https://www.reddit.com/r/youtubedl/comments/1oux9gy/ytdlp_release_20251112/)

24. YouTube PO Token Guide - yt-dlp - GitHub, [<u>https://github.com/yt-dlp/yt-dlp/wiki/Po-Token-Guide</u>](https://github.com/yt-dlp/yt-dlp/wiki/Po-Token-Guide)

25. \[youtube\] Both mweb and web_embedded have become SABR-only, [<u>https://github.com/yt-dlp/yt-dlp/issues/17666</u>](https://github.com/yt-dlp/yt-dlp/issues/17666)

26. Video players completely broken - Help! - VRChat Ask Forum, [<u>https://ask.vrchat.com/t/video-players-completely-broken/48829</u>](https://ask.vrchat.com/t/video-players-completely-broken/48829)

27. OAuth tokens too long for Windows keyring · Issue \#10353 - GitHub, [<u>https://github.com/openai/codex/issues/10353</u>](https://github.com/openai/codex/issues/10353)

28. keyring package - common.queueb.org/keyring - Go Packages, [<u>https://pkg.go.dev/common.queueb.org/keyring</u>](https://pkg.go.dev/common.queueb.org/keyring)

29. Changelog - Psysonic, [<u>https://psysonic.de/changelog.html</u>](https://psysonic.de/changelog.html)

30. GitHub - cwuom/NeriPlayer-Desktop, [<u>https://github.com/cwuom/NeriPlayer-Desktop</u>](https://github.com/cwuom/NeriPlayer-Desktop)

31. cwuom/NeriPlayer-Desktop — GitHub trending stats & insights, [<u>https://trendshift.io/repositories/283317</u>](https://trendshift.io/repositories/283317)

32. NeriPlayer-Desktop/docs/implementation_EN.md at main - GitHub, [<u>https://github.com/cwuom/NeriPlayer-Desktop/blob/main/docs/implementation_EN.md</u>](https://github.com/cwuom/NeriPlayer-Desktop/blob/main/docs/implementation_EN.md)

33. GitHub - cwuom/NeriPlayer: A native Android audio player that, [<u>https://github.com/cwuom/NeriPlayer</u>](https://github.com/cwuom/NeriPlayer)

34. NeriPlayer — a music player for your phone and computer, [<u>https://neri.kano.kim/en/</u>](https://neri.kano.kim/en/)

35. hoowhoami/EchoMusic: 一个简约的第三方酷狗概念版音乐播放器, [<u>https://github.com/hoowhoami/EchoMusic</u>](https://github.com/hoowhoami/EchoMusic)

36. Releases · hoowhoami/EchoMusic - GitHub, [<u>https://github.com/hoowhoami/EchoMusic/releases</u>](https://github.com/hoowhoami/EchoMusic/releases)

37. hoowhoami/EchoMusicPlugins: EchoMusic的插件仓库 - GitHub, [<u>https://github.com/hoowhoami/EchoMusicPlugins</u>](https://github.com/hoowhoami/EchoMusicPlugins)

38. EchoMusicPlugins/echo-plugins.json at main - GitHub, [<u>https://github.com/hoowhoami/EchoMusicPlugins/blob/main/echo-plugins.json</u>](https://github.com/hoowhoami/EchoMusicPlugins/blob/main/echo-plugins.json)

39. [<u>https://github.com/aarush-io/melo/blob/main/README.md</u>](https://github.com/aarush-io/melo/blob/main/README.md)

40. Glisse, Apple Liquid Glass in React (free open source code), [<u>https://www.setproduct.com/freebies/glisse</u>](https://www.setproduct.com/freebies/glisse)

41. Glisse: Open-source React Library of 23 Components, [<u>https://creatorstoolbox.com/products/glisse</u>](https://creatorstoolbox.com/products/glisse)

42. glisse \| npm.io, [<u>https://npm.io/package/glisse</u>](https://npm.io/package/glisse)

43. glisse/README.md at main · 0kzh/glisse - GitHub, [<u>https://github.com/0kzh/glisse/blob/main/README.md</u>](https://github.com/0kzh/glisse/blob/main/README.md)

44. Filter Effects: define interoperable backdrop displacement/refraction, [<u>https://github.com/w3c/svgwg/issues/1142</u>](https://github.com/w3c/svgwg/issues/1142)

45. 245510 – backdrop-filter: url(#some-svg-filter) doesn't work with, [<u>https://bugs.webkit.org/show_bug.cgi?id=245510</u>](https://bugs.webkit.org/show_bug.cgi?id=245510)

46. Activity · 0kzh/glisse - GitHub, [<u>https://github.com/0kzh/glisse/activity?ref=main</u>](https://github.com/0kzh/glisse/activity?ref=main)

47. \[2026.12.01\] Today's Top 25 GitHub Trending Repositories \| AI情報, [<u>https://note.com/aiwaribiki/n/n3bea978b7215?hl=en</u>](https://note.com/aiwaribiki/n/n3bea978b7215?hl=en)

48. Repositories \| HubSet, [<u>https://hubset.live/repos</u>](https://hubset.live/repos)

49. 这套React 组件库支持AI 一键迁移\|kelvinzhang\|Glisse 1.0 - 新浪, [<u>https://www.sina.cn/news/detail/5371423745115934.html</u>](https://www.sina.cn/news/detail/5371423745115934.html)

50. WebKitGTK 2.54 highlights, [<u>https://webkitgtk.org/2026/09/16/webkitgtk-2.54-highlights.html</u>](https://webkitgtk.org/2026/09/16/webkitgtk-2.54-highlights.html)

51. performance mode (data-ca-perf auto/high/low) that drops backdrop, [<u>https://github.com/codeatlasdev/ui/issues/665</u>](https://github.com/codeatlasdev/ui/issues/665)

52. backdrop-filter with SVG filter takes a long time to paint \[404285923\], [<u>https://issues.chromium.org/issues/404285923</u>](https://issues.chromium.org/issues/404285923)

53. Changelog - Liquid Glass UI - OneMoreThink, [<u>https://liquidglass.onemorethink.dev/changelog</u>](https://liquidglass.onemorethink.dev/changelog)

54. GitHub - oovz/tauri-plugin-decoration: Native window controls, [<u>https://github.com/oovz/tauri-plugin-decoration</u>](https://github.com/oovz/tauri-plugin-decoration)

55. Window Customization - Tauri, [<u>https://v2.tauri.app/learn/window-customization/</u>](https://v2.tauri.app/learn/window-customization/)

56. How to drag an overlay window tauri - Stack Overflow, [<u>https://stackoverflow.com/questions/78401420/how-to-drag-an-overlay-window-tauri</u>](https://stackoverflow.com/questions/78401420/how-to-drag-an-overlay-window-tauri)

57. window-vibrancy - crates.io: Rust Package Registry, [<u>https://crates.io/crates/window-vibrancy</u>](https://crates.io/crates/window-vibrancy)

58. Releases · tauri-apps/window-vibrancy - GitHub, [<u>https://github.com/tauri-apps/window-vibrancy/releases</u>](https://github.com/tauri-apps/window-vibrancy/releases)

59. Core Library \| tauri-apps/window-vibrancy - DeepWiki, [<u>https://deepwiki.com/tauri-apps/window-vibrancy/2-core-library</u>](https://deepwiki.com/tauri-apps/window-vibrancy/2-core-library)

60. Windows Implementation \| tauri-apps/window-vibrancy - DeepWiki, [<u>https://deepwiki.com/tauri-apps/window-vibrancy/2.2.1-windows-implementation</u>](https://deepwiki.com/tauri-apps/window-vibrancy/2.2.1-windows-implementation)

61. Windows Installer \| Tauri, [<u>https://v2.tauri.app/distribute/windows-installer/</u>](https://v2.tauri.app/distribute/windows-installer/)

62. Cross-compiling a Tauri app for x86-64 Linux from an ARM Mac (no, [<u>https://www.codejam.info/2026/04/cross-compiling-tauri-linux-arm-mac.html</u>](https://www.codejam.info/2026/04/cross-compiling-tauri-linux-arm-mac.html)

63. Installation \| sopaco/saga-reader - DeepWiki, [<u>https://deepwiki.com/sopaco/saga-reader/2.1-installation</u>](https://deepwiki.com/sopaco/saga-reader/2.1-installation)

64. cross compilling from linux to other platforms · Issue \#1114 - GitHub, [<u>https://github.com/tauri-apps/tauri/issues/1114</u>](https://github.com/tauri-apps/tauri/issues/1114)

65. Melo: Open Source Alternative to Spotify and YouTube Music, [<u>https://www.opensourcealternatives.to/item/melo</u>](https://www.opensourcealternatives.to/item/melo)

66. \[bug\] When using cargo-xwin , setting the environment variable, [<u>https://github.com/tauri-apps/tauri/issues/10416</u>](https://github.com/tauri-apps/tauri/issues/10416)

67. stream-download - Lib.rs, [<u>https://lib.rs/crates/stream-download</u>](https://lib.rs/crates/stream-download)

68. [<u>https://index.crates.io/ob/fs/obfsck</u>](https://index.crates.io/ob/fs/obfsck)

69. Changelog - kōan, [<u>https://koan.rocks/docs/changelog/</u>](https://koan.rocks/docs/changelog/)

70. material-color-utilities - NPM, [<u>https://www.npmjs.com/package/@material/material-color-utilities</u>](https://www.npmjs.com/package/@material/material-color-utilities)

71. Technologies - Endless Lifecycle Support - TuxCare Vulnerabilities, [<u>https://tuxcare.com/cve-tracker/technologies/?package=react-router&ecosystem=javascript</u>](https://tuxcare.com/cve-tracker/technologies/?package=react-router&ecosystem=javascript)

72. node-vibrant - NPM, [<u>https://npmjs.com/package/node-vibrant</u>](https://npmjs.com/package/node-vibrant)

73. API for Better Lyrics - A browser extension for YouTube Music - GitHub, [<u>https://github.com/better-lyrics/api</u>](https://github.com/better-lyrics/api)

74. GitHub - amll-dev/applemusic-like-lyrics: An Apple Music style lyric, [<u>https://github.com/amll-dev/applemusic-like-lyrics</u>](https://github.com/amll-dev/applemusic-like-lyrics)

75. GitHub - alfzcore/Syncanto: Multi-provider lyrics scraper written in, [<u>https://github.com/alfzcore/Syncanto</u>](https://github.com/alfzcore/Syncanto)

76. Better Lyrics - GitHub, [<u>https://github.com/better-lyrics</u>](https://github.com/better-lyrics)

77. librelyrics-lrclib - PyPI, [<u>https://pypi.org/project/librelyrics-lrclib/</u>](https://pypi.org/project/librelyrics-lrclib/)

78. Spotify API BPM and Key After the Audio Features Deprecation, [<u>https://sonovault.now/resources/spotify-audio-features-api</u>](https://sonovault.now/resources/spotify-audio-features-api)

79. listenbrainz-server/listenbrainz/webserver/views/explore_api.py at, [<u>https://github.com/metabrainz/listenbrainz-server/blob/master/listenbrainz/webserver/views/explore_api.py</u>](https://github.com/metabrainz/listenbrainz-server/blob/master/listenbrainz/webserver/views/explore_api.py)

80. Metadata — ListenBrainz 0.1.0 documentation - Read the Docs, [<u>https://listenbrainz.readthedocs.io/en/latest/users/api/metadata.html</u>](https://listenbrainz.readthedocs.io/en/latest/users/api/metadata.html)

81. Swagger UI - GitHub Pages, [<u>https://rain0r.github.io/listenbrainz-openapi/index.html</u>](https://rain0r.github.io/listenbrainz-openapi/index.html)

82. Miscellaneous — ListenBrainz 0.1.0 documentation - Read the Docs, [<u>https://listenbrainz.readthedocs.io/en/latest/users/api/misc.html</u>](https://listenbrainz.readthedocs.io/en/latest/users/api/misc.html)

83. LB Radio Prompt Reference — Troi 0.1.0 documentation, [<u>https://troi.readthedocs.io/en/latest/lb_radio.html</u>](https://troi.readthedocs.io/en/latest/lb_radio.html)

84. ListenBrainz lookup for exact recording, [<u>https://community.metabrainz.org/t/listenbrainz-lookup-for-exact-recording/724552</u>](https://community.metabrainz.org/t/listenbrainz-lookup-for-exact-recording/724552)

85. Last.fm Rate Limits - APIs.io, [<u>https://apis.io/rate-limits/lastfm/lastfm-rate-limits/</u>](https://apis.io/rate-limits/lastfm/lastfm-rate-limits/)

86. API Terms of Service - Last.fm, [<u>https://www.last.fm/api/tos</u>](https://www.last.fm/api/tos)

87. track.getSimilar - API Docs - Last.fm, [<u>https://www.last.fm/api/show/track.getSimilar</u>](https://www.last.fm/api/show/track.getSimilar)

88. artist.getSimilar - API Docs - Last.fm, [<u>https://www.last.fm/api/show/artist.getSimilar</u>](https://www.last.fm/api/show/artist.getSimilar)

89. tauri@2.4.0, [<u>https://v2.tauri.app/release/tauri/v2.4.0/</u>](https://v2.tauri.app/release/tauri/v2.4.0/)

90. WebviewWindow in tauri::webview - Rust - Docs.rs, [<u>https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindow.html</u>](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindow.html)

91. zuno/docs/architecture.md at main - GitHub, [<u>https://github.com/noFAYZ/zuno/blob/main/docs/architecture.md</u>](https://github.com/noFAYZ/zuno/blob/main/docs/architecture.md)

92. Limusic Android \| Svelte Themes, [<u>https://sveltethemes.dev/DumDuky/limusic-android</u>](https://sveltethemes.dev/DumDuky/limusic-android)

93. GitHub - TeamPiped/rustypipe: Rust client for the public YouTube, [<u>https://github.com/TeamPiped/rustypipe</u>](https://github.com/TeamPiped/rustypipe)

94. (Youtube) 'Web' Only Has SABR Formats Issue \#12482 Yt-Dlp - Scribd, [<u>https://www.scribd.com/document/989146185/youtube-web-only-has-SABR-formats-Issue-12482-yt-dlp-yt-dlp</u>](https://www.scribd.com/document/989146185/youtube-web-only-has-SABR-formats-Issue-12482-yt-dlp-yt-dlp)

95. What Changed in the Spotify API in 2026 (and How to Adapt Your, [<u>https://www.endpoint51.com/blog/spotify-api-2026-changes/</u>](https://www.endpoint51.com/blog/spotify-api-2026-changes/)

96. spotify-mcp by Stipe15 - Glama, [<u>https://glama.ai/mcp/servers/Stipe15/spotify-mcp</u>](https://glama.ai/mcp/servers/Stipe15/spotify-mcp)

97. Authorization Code with PKCE Flow \| Spotify for Developers, [<u>https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow</u>](https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow)

98. February 2026 Spotify for Developers update: thread, [<u>https://community.spotify.com/forum/en/discussion/comment/7456665</u>](https://community.spotify.com/forum/en/discussion/comment/7456665)

99. Get User's Saved Tracks - Web API Reference \| Spotify for Developers, [<u>https://developer.spotify.com/documentation/web-api/reference/get-users-saved-tracks</u>](https://developer.spotify.com/documentation/web-api/reference/get-users-saved-tracks)

100. boombox-core 0.3.1 on Cargo - Libraries.io, [<u>https://libraries.io/cargo/boombox-core</u>](https://libraries.io/cargo/boombox-core)

101. spotify-sdk/CHANGELOG.md at main · jonathan343/spotify-sdk, [<u>https://github.com/jonathan343/spotify-sdk/blob/main/CHANGELOG.md</u>](https://github.com/jonathan343/spotify-sdk/blob/main/CHANGELOG.md)

102. Shipping an Import Flow Under 2026 Development Mode Limits, [<u>https://musicapi.com/blog/spotify-library-import-api</u>](https://musicapi.com/blog/spotify-library-import-api)

103. Spotify API pipeline for public artist, album, track and ... - GitHub, [<u>https://github.com/ScrapingBee/spotify-api</u>](https://github.com/ScrapingBee/spotify-api)

104. spotifyscraper - PyPI, [<u>https://pypi.org/project/spotifyscraper/</u>](https://pypi.org/project/spotifyscraper/)

105. Spotify Playlist & Podcast Change Monitor - Apify, [<u>https://apify.com/fascinating_lentil/spotify-metadata-scraper</u>](https://apify.com/fascinating_lentil/spotify-metadata-scraper)

106. \[BiliBili\] Webpage and WBI sign succeed, but x/player/wbi/playurl, [<u>https://github.com/yt-dlp/yt-dlp/issues/16571</u>](https://github.com/yt-dlp/yt-dlp/issues/16571)

107. Bilibili API in 2026: Official API? 5 Ways to Get Data - Scrapers, [<u>https://scrapers.practicemysql.com/blog/bilibili-api</u>](https://scrapers.practicemysql.com/blog/bilibili-api)

108. NetEase Cloud Music Playlist API - EveryInfra, [<u>https://everyinfra.com/en/netease-music-api/playlist</u>](https://everyinfra.com/en/netease-music-api/playlist)

109. implementation.md - cwuom/NeriPlayer-Desktop - GitHub, [<u>https://github.com/cwuom/NeriPlayer-Desktop/blob/main/docs/implementation.md</u>](https://github.com/cwuom/NeriPlayer-Desktop/blob/main/docs/implementation.md)

110. MusicFree插件协议详解：理解IPlugin接口设计与实现 - CSDN博客, [<u>https://blog.csdn.net/gitblog_01035/article/details/151172862?utm_source=gitcode_aigc_v1_t0&index=related&type=card&</u>](https://blog.csdn.net/gitblog_01035/article/details/151172862?utm_source=gitcode_aigc_v1_t0&index=related&type=card&)

111. Complete async Rust client for the OpenSubsonic/Subsonic REST API, [<u>https://github.com/M0Rf30/opensubsonic-rs</u>](https://github.com/M0Rf30/opensubsonic-rs)

112. Subsonic and OpenSubsonic API - Navidrome, [<u>https://www.navidrome.org/docs/developers/subsonic-api/</u>](https://www.navidrome.org/docs/developers/subsonic-api/)

113. opensubsonic - Rust - Docs.rs, [<u>https://docs.rs/opensubsonic</u>](https://docs.rs/opensubsonic)

114. 真诚无价/MediaflowPluginSdk - Gitee, [<u>https://gitee.com/magicBegin/mediaflow-plugin-sdk</u>](https://gitee.com/magicBegin/mediaflow-plugin-sdk)

115. 不带音源的MusicFree 怎么放歌：插件安装与播放链路实战 - CSDN博客, [<u>https://blog.csdn.net/gitblog_00909/article/details/161594958</u>](https://blog.csdn.net/gitblog_00909/article/details/161594958)

116. MusicFree：插件化架构驱动的开源音乐播放器技术解析 - CSDN博客, [<u>https://blog.csdn.net/gitblog_00084/article/details/161592942</u>](https://blog.csdn.net/gitblog_00084/article/details/161592942)

117. rustypipe/CHANGELOG.md at main - TeamPiped - GitHub, [<u>https://github.com/TeamPiped/rustypipe/blob/main/CHANGELOG.md</u>](https://github.com/TeamPiped/rustypipe/blob/main/CHANGELOG.md)

118. Bilibili Signed CDN Selector - Greasy Fork, [<u>https://greasyfork.org/en/scripts/588191-bilibili-signed-cdn-selector</u>](https://greasyfork.org/en/scripts/588191-bilibili-signed-cdn-selector)

119. \[youtube\] \`web\` only has SABR formats · Issue \#12482 - yt-dlp - GitHub, [<u>https://github.com/yt-dlp/yt-dlp/issues/12482</u>](https://github.com/yt-dlp/yt-dlp/issues/12482)

120. yt-dlp Version History - VideoHelp, [<u>https://www.videohelp.com/software/yt-dlp/version-history</u>](https://www.videohelp.com/software/yt-dlp/version-history)

121. yt-dlp-ejs - PyPI, [<u>https://pypi.org/project/yt-dlp-ejs/</u>](https://pypi.org/project/yt-dlp-ejs/)

122. \[Announcement\] Upcoming new requirements for YouTube downloads, [<u>https://github.com/yt-dlp/yt-dlp/issues/14404</u>](https://github.com/yt-dlp/yt-dlp/issues/14404)

123. GitHub - jim60105/bgutil-ytdlp-pot-provider-rs: Proof-of-origin token, [<u>https://github.com/jim60105/bgutil-ytdlp-pot-provider-rs</u>](https://github.com/jim60105/bgutil-ytdlp-pot-provider-rs)

124. yt-dlp-get-pot-rustypipe - PyPI, [<u>https://pypi.org/project/yt-dlp-get-pot-rustypipe/</u>](https://pypi.org/project/yt-dlp-get-pot-rustypipe/)

125. rustypipe_botguard - Rust - Docs.rs, [<u>https://docs.rs/rustypipe-botguard</u>](https://docs.rs/rustypipe-botguard)

126. How to get Bilibili SESSDATA cookie? - DLPanda.com, [<u>https://dlpanda.com/article/how-to-get-bilibili-sessdata-cookie</u>](https://dlpanda.com/article/how-to-get-bilibili-sessdata-cookie)

127. spotatui/CHANGELOG.md at main - GitHub, [<u>https://github.com/LargeModGames/spotatui/blob/main/CHANGELOG.md</u>](https://github.com/LargeModGames/spotatui/blob/main/CHANGELOG.md)

128. GitHub - RustAudio/rodio: Rust audio playback library, [<u>https://github.com/rustaudio/rodio</u>](https://github.com/rustaudio/rodio)

129. souvlaki - crates.io: Rust Package Registry, [<u>https://crates.io/crates/souvlaki</u>](https://crates.io/crates/souvlaki)

130. GitHub - Sinono3/souvlaki: A cross-platform library for handling OS, [<u>https://github.com/Sinono3/souvlaki</u>](https://github.com/Sinono3/souvlaki)

131. keyring - crates.io: Rust Package Registry, [<u>https://crates.io/crates/keyring/3.6.2</u>](https://crates.io/crates/keyring/3.6.2)

132. keyring - crates.io: Rust Package Registry, [<u>https://crates.io/crates/keyring/4.0.0-rc.1</u>](https://crates.io/crates/keyring/4.0.0-rc.1)

133. Keyring Crate · open-source-cooperative/keyring-rs Wiki - GitHub, [<u>https://github.com/open-source-cooperative/keyring-rs/wiki/Keyring-Crate</u>](https://github.com/open-source-cooperative/keyring-rs/wiki/Keyring-Crate)

134. Most popular Rust libraries - Lib.rs, [<u>https://lib.rs/std</u>](https://lib.rs/std)

135. Debian -- Software Packages in "sid", Subsection rust, [<u>https://packages.debian.org/sid/rust/</u>](https://packages.debian.org/sid/rust/)

136. secretx-desktop - crates.io: Rust Package Registry, [<u>https://crates.io/crates/secretx-desktop</u>](https://crates.io/crates/secretx-desktop)

137. encryptman-keyring - crates.io: Rust Package Registry, [<u>https://crates.io/crates/encryptman-keyring</u>](https://crates.io/crates/encryptman-keyring)

138. tauri-plugin-sql - crates.io: Rust Package Registry, [<u>https://crates.io/crates/tauri-plugin-sql</u>](https://crates.io/crates/tauri-plugin-sql)

139. Is there any reliable guide to make and manipulate a database in, [<u>https://www.reddit.com/r/rust/comments/1er56si/is_there_any_reliable_guide_to_make_and/</u>](https://www.reddit.com/r/rust/comments/1er56si/is_there_any_reliable_guide_to_make_and/)

140. RustFox：10MB极速API调试工具的技术实现原创 - CSDN博客, [<u>https://blog.csdn.net/weixin_28842269/article/details/165274945</u>](https://blog.csdn.net/weixin_28842269/article/details/165274945)

141. SQLite — A Single-File DB for Local Apps \| CodingStairs, [<u>https://codingstairs.duckdns.org/en/notes/frontend/11-sqlite-local</u>](https://codingstairs.duckdns.org/en/notes/frontend/11-sqlite-local)
