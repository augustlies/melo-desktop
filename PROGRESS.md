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
- Read TASK.md, this initially absent PROGRESS.md (created), and `docs/RESEARCH.md` chapter 5.1–5.4 as required.
- Scaffolded the initial React/Vite web preview: simplified Chinese Melo-style home screen, pinned Speed Dial cards, sample track list, sidebar and floating player controls; responsive/reduced-motion/low-perf CSS baseline.
- Added Tailwind CSS v4/Vite integration, Vitest + Testing Library setup, and initial home/player interaction tests.
- Added AGENTS.md architecture/security/check instructions and bilingual README build notes. Glisse is installed but not imported yet; by design future usage must live only under `src/components/glass/`.

## 验证与环境情况
- `pnpm build`: passed.
- `pnpm test`: passed (1 file, 2 tests). Initial runs caught duplicated accessible controls; selectors were corrected.
- Committed as `142aa01` (`feat: scaffold Melo desktop web preview`) and pushed to `origin/main`.
- Rust toolchain: unavailable; `rustup` reports no default toolchain selected. Therefore Cargo checks, Tauri commands/build, audio checks, screenshot capture, cargo-xwin, and CI/release validation are not done.
- The homepage is a static UI preview only; sample playback controls do not yet produce audio. No native backend or Windows CI has been created.
- No secrets, cookies, media assets copied from reference projects, or license file added.

## Decisions / pitfalls
- Start with browser-previewable frontend shell before Tauri/Rust because the repository had no implementation and this host has no configured Rust toolchain.
- Drawn gradients are used instead of bundled album art to avoid unlicensed third-party content. Real palette extraction remains for P2.
- Do not mark unverified requirements complete. Establish toolchain and native scaffold as the next P0 step.

## 下一轮
1. Rerun `pnpm test` and `pnpm build`; fix until both pass.
2. Install/configure Rust stable if the environment permits, then add Tauri v2 CLI/backend and SQLite V1 migration/WAL initialization.
3. Implement the exclusive IPC module and core native command; continue P0.1/P0.2. Maintain screenshots under `docs/screenshots/` once Playwright/Chromium is installed.
