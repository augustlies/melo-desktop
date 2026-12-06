#!/usr/bin/env python3
"""Own a private PulseAudio server/socket and record its null sink monitor.
Never connects to or changes an existing desktop/server/audio device.
"""
from pathlib import Path
import math
import os
import signal
import struct
import subprocess
import tempfile
import time

children = []
with tempfile.TemporaryDirectory(prefix='melo-audio-smoke-') as scratch:
    root = Path(scratch)
    runtime = root / 'runtime'
    runtime.mkdir(mode=0o700)
    env = os.environ | {
        'XDG_RUNTIME_DIR': str(runtime),
        'PULSE_SERVER': 'unix:' + str(root / 'pulse.sock'),
        'PULSE_COOKIE': str(root / 'unused-cookie'),
        'MELO_TEST_AUDIO_ISOLATED': '1',
    }
    try:
        with (root / 'pulse.log').open('w') as pulse_log:
            pulse = subprocess.Popen(['pulseaudio', '-n', '--daemonize=no', '--use-pid-file=no', '--exit-idle-time=-1',
                '--load=module-native-protocol-unix socket=' + str(root / 'pulse.sock') + ' auth-anonymous=1',
                '--load=module-null-sink sink_name=melo_null rate=48000 channels=2'], env=env, stdout=pulse_log, stderr=pulse_log, start_new_session=True)
            children.append(pulse)
            for _ in range(100):
                if pulse.poll() is not None:
                    raise RuntimeError((root / 'pulse.log').read_text())
                probe = subprocess.run(['pactl', 'info'], env=env, capture_output=True)
                if probe.returncode == 0:
                    break
                time.sleep(.05)
            else:
                raise RuntimeError('isolated PulseAudio server did not become ready')
            with (root / 'capture.f32').open('wb') as recording:
                recorder = subprocess.Popen(['parec', '--device=melo_null.monitor', '--format=float32le', '--rate=48000', '--channels=2', '--raw', '--latency-msec=10'], env=env, stdout=recording, stderr=subprocess.PIPE, start_new_session=True)
                children.append(recorder)
                subprocess.run(['cargo', 'test', '--manifest-path', 'src-tauri/Cargo.toml', '--test', 'native_audio', '--', '--ignored', '--nocapture'], env=env, check=True, timeout=180)
                time.sleep(.3)
                recorder.terminate()
                recorder.wait(timeout=5)
            data = (root / 'capture.f32').read_bytes()
            samples = [value[0] for value in struct.iter_unpack('<f', data[:len(data) - len(data) % 4])]
            assert samples and all(math.isfinite(sample) for sample in samples)
            active = [sample for sample in samples if abs(sample) > .001]
            assert len(active) > 4800, f'expected audible PCM in the null sink recording, got {len(active)} samples'
            rms = math.sqrt(sum(sample * sample for sample in active) / len(active))
            assert .02 < rms < .5, f'unexpected tone RMS: {rms}'
            print(f'PASS: isolated null sink recorded {len(active)} non-silent samples; active RMS={rms:.4f}', flush=True)
    finally:
        for child in reversed(children):
            if child.poll() is None:
                os.killpg(child.pid, signal.SIGTERM)
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(child.pid, signal.SIGKILL)
                    child.wait()
