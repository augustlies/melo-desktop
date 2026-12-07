# Third-party notices

The project's own license is undecided. This file records notices for the
Chinese normalization dictionaries and lyrics parsing dependencies; it does
not license Melo itself.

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
