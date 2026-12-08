#!/usr/bin/env python3
"""Own a private D-Bus + GNOME keyring with temporary data, never a user's vault."""
from pathlib import Path
import os
import signal
import subprocess
import tempfile
import time


def inside_session(root):
    control = root / 'control'
    control.mkdir(mode=0o700)
    with (root / 'keyring.log').open('w') as log:
        daemon = subprocess.Popen([
            'gnome-keyring-daemon', '--foreground', '--components=secrets',
            '--control-directory=' + str(control), '--unlock',
        ], stdin=subprocess.PIPE, stdout=log, stderr=log, start_new_session=True)
        try:
            # Synthetic password for this disposable test collection only.
            daemon.stdin.write(b'melo-disposable-test-keyring\n')
            daemon.stdin.close()
            for _ in range(100):
                if daemon.poll() is not None:
                    raise RuntimeError('private keyring exited: ' + (root / 'keyring.log').read_text())
                probe = subprocess.run([
                    'dbus-send', '--session', '--print-reply', '--dest=org.freedesktop.DBus',
                    '/org/freedesktop/DBus', 'org.freedesktop.DBus.GetNameOwner',
                    'string:org.freedesktop.secrets',
                ], capture_output=True, timeout=5)
                if probe.returncode == 0:
                    break
                time.sleep(.05)
            else:
                raise RuntimeError('private Secret Service did not become ready')
            subprocess.run([
                'cargo', 'test', '--manifest-path', 'src-tauri/Cargo.toml', '--test', 'native_vault',
                '--', '--ignored', '--exact', 'native_keyring_restart', '--nocapture',
            ], check=True, timeout=300)
            subprocess.run([
                'cargo', 'test', '--manifest-path', 'src-tauri/Cargo.toml', '--test', 'native_private',
                '--', '--ignored', '--exact', 'private_load_vault_engine_same_id_recovery', '--nocapture',
            ], check=True, timeout=300)
        finally:
            if daemon.poll() is None:
                os.killpg(daemon.pid, signal.SIGTERM)
                try:
                    daemon.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(daemon.pid, signal.SIGKILL)
                    daemon.wait()


if __name__ == '__main__':
    import sys
    if len(sys.argv) == 2 and sys.argv[1] == '--private-session':
        assert os.environ.get('MELO_TEST_VAULT_ISOLATED') == '1'
        inside_session(Path(os.environ['MELO_VAULT_SMOKE_ROOT']))
    else:
        with tempfile.TemporaryDirectory(prefix='melo-keyring-smoke-') as scratch:
            root = Path(scratch)
            env = os.environ | {'MELO_TEST_VAULT_ISOLATED': '1', 'MELO_VAULT_SMOKE_ROOT': scratch}
            for name in ['XDG_DATA_HOME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_RUNTIME_DIR']:
                directory = root / name.lower()
                directory.mkdir(mode=0o700)
                env[name] = str(directory)
            # Remove inherited service locations before starting a fresh bus.
            for name in ['DBUS_SESSION_BUS_ADDRESS', 'DBUS_SESSION_BUS_PID', 'GNOME_KEYRING_CONTROL', 'DISPLAY', 'WAYLAND_DISPLAY']:
                env.pop(name, None)
            subprocess.run(['dbus-run-session', '--', sys.executable, __file__, '--private-session'], env=env, check=True, timeout=630)
