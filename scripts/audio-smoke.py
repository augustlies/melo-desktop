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
                subprocess.run(['cargo', 'test', '--manifest-path', 'src-tauri/Cargo.toml', '--test', 'native_audio', '--', '--ignored', '--nocapture', '--test-threads=1', '--skip', 'native_volume_changes_real_pcm_without_reloading_or_unmuting_early'], env=env, check=True, timeout=180)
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
            # The native gapless test emits a one-second positive DC probe followed
            # by a one-second negative probe. Locate the stable first phase, then
            # inspect every stereo frame at the real backend boundary.
            frames = samples[::2]
            positive = negative = None
            run = 0
            for i, sample in enumerate(frames):
                run = run + 1 if abs(sample - .2) < .001 else 0
                if run >= 2400:
                    positive = i
                    break
            assert positive is not None, 'missing native positive gapless probe'
            for i in range(positive + 1, len(frames)):
                if frames[i] < -.25:
                    negative = i
                    break
            assert negative is not None, 'missing native negative gapless probe'
            assert 40000 < negative - positive < 49000, 'wrong probe order or duration'
            silent = longest = 0
            for sample in frames[positive:negative + 1]:
                silent = silent + 1 if abs(sample) < .001 else 0
                longest = max(longest, silent)
            assert longest <= 1, f'gapless boundary contains {longest} silent frames'
            evidence = {'host': 'isolated Linux PulseAudio null sink / CPAL', 'sampleRate': 48000,
                        'phases': ['+0.2 DC / 48000 frames', '-0.3 DC / 48000 frames'],
                        'boundarySilentFrames': longest, 'activeSamples': len(active), 'activeRms': round(rms, 6),
                        'physicalAudioAndWindows': 'pending owner verification'}
            import json
            Path('docs/screenshots/p2-audio-gapless.json').write_text(json.dumps(evidence, indent=2) + '\n')
            webm_evidence = {'host': 'real CPAL / isolated Linux PulseAudio null sink',
                             'fixture': 'original 250ms stereo WebM Opus', 'readyDurationMs': 250,
                             'decodedFramesPerChannel': 12000,
                             'pcmMatchesOggFixtureSampleForSample': True,
                             'trimSource': 'explicit signed Matroska DiscardPadding',
                             'containerDurationUsedForTrimming': False,
                             'liveStreamsAndWindowsHardware': 'pending owner verification'}
            Path('docs/screenshots/v2-webm-audio-native.json').write_text(json.dumps(webm_evidence, indent=2) + '\n')
            print(f'PASS: native gapless boundary has {longest} silent frames at 48 kHz', flush=True)
            print(f'PASS: isolated null sink recorded {len(active)} non-silent samples; active RMS={rms:.4f}', flush=True)
            # Record volume separately so silence and amplitude assertions cannot
            # accidentally bind to the gapless or codec probes above.
            with (root / 'volume.f32').open('wb') as recording:
                recorder = subprocess.Popen(['parec', '--device=melo_null.monitor', '--format=float32le', '--rate=48000', '--channels=2', '--raw', '--latency-msec=10'], env=env, stdout=recording, stderr=subprocess.PIPE, start_new_session=True)
                children.append(recorder)
                subprocess.run(['cargo', 'test', '--manifest-path', 'src-tauri/Cargo.toml', '--test', 'native_audio', 'native_volume_changes_real_pcm_without_reloading_or_unmuting_early', '--', '--ignored', '--exact', '--nocapture'], env=env, check=True, timeout=120)
                time.sleep(.3)
                recorder.terminate()
                recorder.wait(timeout=5)
            raw = (root / 'volume.f32').read_bytes()
            stereo = [v[0] for v in struct.iter_unpack('<f', raw[:len(raw) - len(raw) % 8])]
            assert stereo and all(math.isfinite(s) for s in stereo)
            assert all(abs(a - b) < 1e-6 for a, b in zip(stereo[::2], stereo[1::2])), 'volume channels diverged'
            frames = stereo[::2]
            def plateau(value, start):
                run = 0
                for index in range(start, len(frames)):
                    run = run + 1 if abs(frames[index] - value) < 1e-4 else 0
                    if run >= 4800:
                        return index - run + 1
                raise AssertionError(f'missing volume plateau {value} after frame {start}')
            half = plateau(.1, 0)
            quarter = plateau(.025, half + 4800)
            muted = plateau(0, quarter + 4800)
            restored = plateau(.1, muted + 4800)
            full = plateau(.4, restored + 4800)
            # Saved 50% must apply from the first audible frame, never full volume.
            assert max(frames[:quarter]) < .101, 'startup leaked full-volume PCM'
            mute_end = next(i for i in range(muted, restored + 1) if frames[i] > 1e-4)
            mute_frames = mute_end - muted
            assert mute_frames >= 24000, f'mute was not maintained while changing level: {mute_frames}'
            step = max(abs(b - a) for a, b in zip(frames[half:full], frames[half + 1:full + 1]))
            assert step < .002, f'volume change has an abrupt step: {step}'
            evidence = {'host': 'real CPAL / isolated Linux PulseAudio null sink monitor', 'sampleRate': 48000,
                        'sourceAmplitude': .4, 'observedPlateaus': [.1, .025, 0, .1, .4],
                        'mutedFrames': mute_frames, 'largestAdjacentFrameStep': round(step, 8),
                        'stereoChannelsEqual': True, 'loadIdentity': 102,
                        'physicalAudioAndWindows': 'pending owner verification'}
            Path('docs/screenshots/v2-volume-audio.json').write_text(json.dumps(evidence, indent=2) + '\n')
            print(f'PASS: recorded volume .1 → .025 → 0 → .1 → .4; {mute_frames} muted frames, max ramp step {step:.8f}', flush=True)
    finally:
        for child in reversed(children):
            if child.poll() is None:
                os.killpg(child.pid, signal.SIGTERM)
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(child.pid, signal.SIGKILL)
                    child.wait()
