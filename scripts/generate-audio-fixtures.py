#!/usr/bin/env python3
"""Generate original stereo tones. Requires flac, lame, opusenc and mkvmerge, never FFmpeg.
The checked-in tiny fixtures allow cargo test on hosts without these tools.
"""
from pathlib import Path
import math
import struct
import subprocess
import tempfile
import wave

out = Path(__file__).resolve().parents[1] / 'src-tauri/tests/fixtures'
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(prefix='melo-tones-') as scratch:
    wav = Path(scratch) / 'tone.wav'
    with wave.open(str(wav), 'wb') as stream:
        stream.setparams((2, 2, 48000, 0, 'NONE', 'not compressed'))
        stream.writeframes(b''.join(struct.pack('<hh', int(8192 * math.sin(2 * math.pi * 440 * i / 48000)), int(4096 * math.sin(2 * math.pi * 660 * i / 48000))) for i in range(12000)))
    subprocess.run(['flac', '--silent', '--force', '-o', str(out / 'tone.flac'), str(wav)], check=True)
    subprocess.run(['lame', '--silent', str(wav), str(out / 'tone.mp3')], check=True)
    subprocess.run(['opusenc', '--quiet', '--serial', '42', str(wav), str(out / 'tone.opus')], check=True)
    subprocess.run(['mkvmerge', '--webm', '-o', str(out / 'tone.webm'), str(out / 'tone.opus')], check=True)
