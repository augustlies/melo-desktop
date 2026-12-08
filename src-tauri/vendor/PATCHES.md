# tauri-plugin-decoration 3.0.5 (MIT)

Unmodified upstream Rust/JS/CSS implementation from the crates.io 3.0.5 package.
The sole patch is Cargo.toml's Linux `gtk` version: `=0.18.2` -> `0.19`.
Tauri 2.13 and rfd 0.18 already link GTK 0.19; Cargo resolves target-specific
`links` conflicts even though Melo enables this plugin **only on Windows**.
Linux plugin support is not compiled, tested, or claimed by Melo. Keep this
patch until upstream's manifest supports the current Tauri dependency graph.
The original MIT license is in tauri-plugin-decoration/LICENSE.

# stream-download 0.16.1 (MIT OR Apache-2.0; MIT option used)

Vendored Rust sources and normalized manifests from the crates.io 0.16.1
package; upstream tag v0.16.1 resolves to
`74bd011587b2a4f67c12f870f92ca8368991ec99` in
<https://github.com/aschey/stream-download-rs>. Both original license texts from
that tag are retained; the MIT text is also bundled with the application.

- `src/source/mod.rs`: after prefetch completes, notify an already satisfied
  requested position. The upstream first chunk after a Range seek records the
  cached range but does not wake the blocked reader. A one-chunk response can
  therefore wait for unrelated background gap filling or the total deadline.
  Preserve explicit prefetch barriers; notify only after `prefetch_complete`.
- `src/settings.rs`, `src/source/{mod,handle}.rs`, `src/lib.rs`: add opt-in
  `defer_gap_downloads(true)`, enabled by Melo's progressive source only for
  seekable, known-length streams. At response EOF, park instead of fetching
  unrelated gaps. Reads request the first missing byte and continue across
  short Range responses; cached reads and exact EOF stay local. Suppress stale
  demand for already cached bytes/active writer positions, retain cancellation
  while parked, and never mark a sparse cache complete. The default still
  backfills automatically; unknown-length/non-seekable streams keep that path.
- `src/lib.rs`: remove the unused `tracing::error` import, exposed as a warning
  when building the dependency from a local path.
- `src/settings.rs`: also remove trailing whitespace from one documentation line.

Melo's loopback HTTP regression exercises 10,000 small WebM blocks, a skipped
2 MiB Void and a one-chunk padded tail. No upstream GPL code is involved and
this is a patched dependency, not a second application crate/workspace member.
Further original HTTP regressions scan/restore/decode a valid Opus WebM with an
8 MiB Void, compare all 12,000 PCM frames, read across multiple short responses,
and check idle cancel/deadline/drop plus default backfill compatibility.
