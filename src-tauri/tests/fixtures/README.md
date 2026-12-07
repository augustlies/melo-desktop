These four tiny audio files contain only an original, generated 250ms stereo
sine tone (440Hz left, 660Hz right), not recordings of music. Regenerate them
with `python3 scripts/generate-audio-fixtures.py` from the repository root.
The script uses flac, lame, opusenc and mkvmerge as development tools. Neither
FFmpeg nor those encoders are linked into or shipped with Melo.

Tests check sample rate, channel separation, signal energy, decoding bounds,
and FLAC/MP3/Ogg Opus/WebM Opus durations. Symphonia MKV 0.6.1 does not propagate
DiscardPadding into its packets, so WebM currently retains up to one packet
of trailing padding; precise WebM gapless trimming remains P2 work.

`media-cover.webp` is an original 128×128 geometric blue/orange/teal illustration,
created with Pillow's raster drawing primitives and lossless WebP encoder. No
third-party album art is included. Rust tests verify WebP-to-PNG dimensions,
local sidecar/embedded precedence and bounded decoding; native acceptance places
it next to a disposable synthetic WAV and checks the real MPRIS PNG file.
