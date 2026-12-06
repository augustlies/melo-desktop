# Melo Desktop — Agent Rules

Read `TASK.md`, `PROGRESS.md`, and `docs/RESEARCH.md` chapter 5 (especially 5.1–5.4) before starting work. Work through the P0 → P1 → P2 acceptance checklist in order; keep this file and `PROGRESS.md` current.

## Architecture boundaries

- One Tauri v2 Rust package (`src-tauri`), organized in modules; no multi-crate workspace.
- Frontend-to-backend communication belongs only in `src/lib/ipc.ts`. Components must not call `invoke` or `listen` directly. Attach monotonically increasing request IDs where stale async responses could overwrite newer state.
- Keep stores small. Playback state may contain track, queue, and low-frequency clock anchors; never put high-frequency playback position in React state.
- `glisse` imports are restricted to `src/components/glass/`. Keep the backdrop effect off scrolling content and virtual-list containers; only use it for small floating controls. Keep a solid/low-performance fallback and respect reduced-motion preferences.
- Keep long libraries virtualized with `@tanstack/react-virtual` and isolate scrolling content with CSS containment.
- Rust async commands validate/map data only; never hold a player-engine lock across an await. Dispatch engine work through its dedicated command channel/thread.
- Store SQLite migrations in `src-tauri/src/db/migrations/`; use bundled rusqlite, WAL, and foreign keys. Keep credentials out of SQLite and source control.
- Network TLS must use rustls; `openssl-sys` and FFmpeg/C++ dependencies are prohibited. Never commit credentials, cookies, tokens, or private user data.
- Do not copy source from GPL reference players. Project license is intentionally undecided; do not add a LICENSE without owner direction.

## Checks before committing

Run the checks relevant to your change, and report any unavailable environment dependency honestly:

```sh
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm build
pnpm test
```

For desktop changes also run `pnpm tauri dev` / `pnpm tauri build` where the host dependencies permit. Add tests for behavior, not merely snapshots. Keep Linux screenshot evidence under `docs/screenshots/`; mark tests requiring Windows, audio hardware, or live credentials as pending owner verification rather than claiming them complete.
