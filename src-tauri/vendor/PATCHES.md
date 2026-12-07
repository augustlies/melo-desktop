# tauri-plugin-decoration 3.0.5 (MIT)

Unmodified upstream Rust/JS/CSS implementation from the crates.io 3.0.5 package.
The sole patch is Cargo.toml's Linux `gtk` version: `=0.18.2` -> `0.19`.
Tauri 2.13 and rfd 0.18 already link GTK 0.19; Cargo resolves target-specific
`links` conflicts even though Melo enables this plugin **only on Windows**.
Linux plugin support is not compiled, tested, or claimed by Melo. Keep this
patch until upstream's manifest supports the current Tauri dependency graph.
The original MIT license is in tauri-plugin-decoration/LICENSE.
