# Melo Desktop

A private, local-first desktop music player inspired by Melo. The application is being built with Tauri 2, React, TypeScript, Vite, Tailwind CSS 4, and a modular Rust backend.

> Early development: the current preview is a frontend shell. Playback, library persistence, and provider integrations are not implemented yet.

## Development / 开发

Requirements / 环境：Node.js 22 and pnpm. Tauri development additionally requires Rust stable and the platform dependencies listed in the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm dev       # Browser preview at http://127.0.0.1:5173
pnpm build     # Type-check and production bundle
pnpm test      # Vitest suite
```

The desktop application commands will be available after the Tauri backend scaffold is added. / Tauri 后端骨架完成后将补充桌面端运行与打包命令。

This repository does not include any provider credentials or copyrighted audio. Configure your own accounts/keys only in the application when those integrations are implemented. No project license has been selected yet.
