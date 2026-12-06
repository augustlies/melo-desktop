# P0 evidence / 验收截图

- `p0-home-glass.png`: 1280×820 Chromium production preview, default glass playback control.
- `p0-home-solid.png`: the same preview with the persisted solid appearance; glass effects are unmounted and the playback button remains keyboard accessible.
- `p0-native-linux.png`: actual Linux Tauri/WebKitGTK window captured by scrot after pointer-driven drag, maximize/restore and minimize/restore checks in an isolated Xvfb/Openbox/D-Bus session.

Run `pnpm build && pnpm test:e2e` to refresh browser evidence and `pnpm test:desktop` to refresh native evidence. The desktop driver also checks automatic database initialization in a temporary data directory. These screenshots use CSS gradient placeholder artwork and demo track metadata; they do not demonstrate audio playback. Future library/player/lyrics/settings pages still require their own screenshots when implemented.

这些是 P0 工程骨架的真实运行截图，封面为项目自绘 CSS 渐变、曲目为演示数据，不表示音频验收通过。原生测试隔离显示会话及数据目录；后续曲库、播放页、歌词和设置页实现后仍需分别截图。
