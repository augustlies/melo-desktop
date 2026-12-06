These four tiny audio files contain only an original, generated 250ms stereo
sine tone (440Hz left, 660Hz right), not recordings of music. Regenerate them
with `python3 scripts/generate-audio-fixtures.py` from the repository root.
The script uses flac, lame, opusenc and mkvmerge as development tools. Neither
FFmpeg nor those encoders are linked into or shipped with Melo.

Tests check sample rate, channel separation, signal energy, decoding bounds,
and FLAC/MP3/Ogg Opus/WebM Opus durations. Symphonia MKV 0.6.1 does not propagate
DiscardPadding into its packets, so WebM currently retains up to one packet
of trailing padding; precise WebM gapless trimming remains P2 work.
