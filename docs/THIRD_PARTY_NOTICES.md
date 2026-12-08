# Third-party notices

Melo's original code and artwork are licensed under MIT; see the root `LICENSE`.
Third-party dependencies retain their own licenses. This file records notices
for selected bundled dependencies and data; it does not relicense them.

- **ferrous-opencc 0.4.0** — apoint123, Apache License 2.0.
  <https://github.com/apoint123/ferrous-opencc>
- Its bundled Simplified/Traditional Chinese conversion data originates from
  **OpenCC** — the OpenCC contributors, Apache License 2.0.
  <https://github.com/BYVoid/OpenCC>

Melo uses the pure Rust `t2s-conversion` feature for metadata comparison.
No GPL player source or GPL conversion library has been copied into Melo.
The Apache License 2.0 text is included in
[licenses/Apache-2.0.txt](licenses/Apache-2.0.txt).

- **lofty 0.25.5** — Serial, MIT OR Apache-2.0 (Apache-2.0 option used).
  <https://github.com/Serial-ATA/lofty-rs>
- **roxmltree 0.21.2** — Yevhenii Reizner, MIT OR Apache-2.0 (Apache-2.0 option used).
  <https://github.com/RazrFalcon/roxmltree>

Lyrics timeline parsers and the DOM renderer are original Melo code. AMLL is
accessed only as a user-triggered remote data source; no AGPL/GPL lyric-renderer
or reference-player source, and no provider lyrics archive, is bundled.

- **souvlaki 0.9.3** — Aldo Acevedo and contributors, MIT.
  <https://github.com/Sinono3/souvlaki>; license: [souvlaki-MIT.txt](licenses/souvlaki-MIT.txt).
- **image 0.25.9** — image-rs contributors, MIT OR Apache-2.0 (Apache-2.0 option used).
  <https://github.com/image-rs/image>; PNG/JPEG/WebP features only, no native codec/FFmpeg dependency.
- **tauri-plugin-decoration 3.0.5** — Siddharth / oovz, MIT.
  <https://github.com/oovz/tauri-plugin-decoration>; license: [tauri-plugin-decoration-MIT.txt](licenses/tauri-plugin-decoration-MIT.txt).
  Vendored upstream implementation is enabled only on Windows. The sole local manifest
  patch updates its Linux GTK dependency pin to resolve the Tauri 2.13 dependency graph;
  details: `src-tauri/vendor/PATCHES.md`. It is a dependency of the single Tauri package,
  not a workspace or an additional application crate.

- **rubato 0.16.2** — HEnquist and contributors, MIT.
  <https://github.com/HEnquist/rubato>; license: [rubato-MIT.txt](licenses/rubato-MIT.txt).
  Uses the pure Rust sinc resampler with default FFT features disabled.
- **ebur128 0.1.11** — Sebastian Dröge and contributors, MIT.
  <https://github.com/sdroege/ebur128>; license: [ebur128-MIT.txt](licenses/ebur128-MIT.txt).
  Uses Rust integrated loudness and true-peak analysis, without the optional C tests/API.

- **md-5 0.10.6** — RustCrypto developers, MIT OR Apache-2.0 (MIT option used).
  <https://github.com/RustCrypto/hashes>; license: [md-5-MIT.txt](licenses/md-5-MIT.txt).
  Used only for Subsonic's specified salted token protocol, not for vault encryption.
- **tauri-plugin-updater 2.14.1** / **tauri-plugin-process 2.4.0** — Tauri Programme
  within The Commons Conservancy, Apache-2.0 OR MIT (Apache-2.0 option used).
  <https://github.com/tauri-apps/plugins-workspace>; Apache-2.0 text included above.
  Updater uses rustls without native TLS or OpenSSL. Self-hosted protocol adapters
  and update fixtures are original Melo code/data.

- **stream-download 0.16.1** — Austin Schey, MIT OR Apache-2.0 (MIT option used).
  <https://github.com/aschey/stream-download-rs>; license:
  [stream-download-MIT.txt](licenses/stream-download-MIT.txt).
  Vendored with a post-Range prefetch wakeup fix and import/comment cleanup;
  exact provenance and patches are recorded in `src-tauri/vendor/PATCHES.md`.
  Only rustls HTTP and temporary-file storage features are enabled.
