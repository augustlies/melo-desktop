#!/usr/bin/env python3
"""Run only inside a dedicated Xvfb + D-Bus session (see pnpm test:desktop)."""

import os
from pathlib import Path
import signal
import sqlite3
import subprocess
import tempfile
import time


def command(*args):
    return subprocess.check_output(args, text=True, stderr=subprocess.DEVNULL).strip()


def eventually(check, description, seconds=15):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            value = check()
            if value:
                return value
        except (subprocess.CalledProcessError, sqlite3.Error):
            pass
        time.sleep(0.1)
    raise AssertionError(description)


def geometry(window):
    values = dict(line.split('=', 1) for line in command('xdotool', 'getwindowgeometry', '--shell', window).splitlines())
    return {key: int(values[key]) for key in ('X', 'Y', 'WIDTH', 'HEIGHT')}


def click(window, right_offset):
    box = geometry(window)
    command('xdotool', 'mousemove', '--sync', str(box['X'] + box['WIDTH'] - right_offset), str(box['Y'] + 35), 'click', '1')


def maximized(window):
    return '_NET_WM_STATE_MAXIMIZED_HORZ' in command('xprop', '-id', window, '_NET_WM_STATE')


def window_closed():
    return subprocess.run(['xdotool', 'search', '--onlyvisible', '--name', '^Melo$'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 1


def main():
    children = []
    with tempfile.TemporaryDirectory(prefix='melo-desktop-smoke-') as scratch:
        env = os.environ.copy()
        for name in ('XDG_DATA_HOME', 'XDG_CONFIG_HOME'):
            env[name] = str(Path(scratch) / name.lower())
            Path(env[name]).mkdir()
        log_path = Path(scratch) / 'desktop.log'
        try:
            with log_path.open('w') as log:
                children.append(subprocess.Popen(['openbox'], env=env, stdout=log, stderr=log, start_new_session=True))
                eventually(lambda: command('xprop', '-root', '_NET_SUPPORTING_WM_CHECK').startswith('_NET_SUPPORTING_WM_CHECK(WINDOW)'), 'Openbox did not start')
                children.append(subprocess.Popen(['pnpm', 'tauri', 'dev'], env=env, stdout=log, stderr=log, start_new_session=True))
                window = eventually(lambda: command('xdotool', 'search', '--onlyvisible', '--name', '^Melo$').splitlines()[0], 'Tauri window did not appear', seconds=360)
                eventually(lambda: geometry(window)['WIDTH'] == 1280, 'Unexpected window geometry')
                # The native window exists slightly before the WebView is interactive.
                time.sleep(3)
                database = Path(env['XDG_DATA_HOME']) / 'io.augustlies.melo' / 'library.sqlite'
                eventually(database.exists, 'SQLite database was not created')
                with sqlite3.connect(database) as connection:
                    assert connection.execute('PRAGMA journal_mode').fetchone()[0] == 'wal'
                    assert connection.execute('PRAGMA user_version').fetchone()[0] == 2
                    tables = {row[0] for row in connection.execute("SELECT name FROM sqlite_master WHERE type='table'")}
                    assert {'tracks', 'track_sources', 'playlists', 'play_events', 'lyrics_cache'} <= tables
                print('PASS: Linux Tauri dev launch and isolated complete library schema/WAL initialization', flush=True)

                command('xdotool', 'windowmove', '--sync', window, '120', '90')
                before = geometry(window)
                command('xdotool', 'mousemove', '--sync', str(before['X'] + 650), str(before['Y'] + 35), 'mousedown', '1', 'sleep', '0.3', 'mousemove', '--sync', str(before['X'] + 730), str(before['Y'] + 75), 'sleep', '0.3', 'mouseup', '1')
                eventually(lambda: geometry(window)['X'] >= before['X'] + 50, 'Dragging the custom titlebar did not move the window')
                print('PASS: frameless titlebar drag moves the native window', flush=True)

                time.sleep(1)
                click(window, 95)
                eventually(lambda: maximized(window), 'Maximize control did not maximize')
                click(window, 95)
                eventually(lambda: not maximized(window), 'Maximize control did not restore')
                print('PASS: custom maximize control maximizes and restores', flush=True)

                click(window, 127)
                eventually(lambda: 'IsUnMapped' in command('xwininfo', '-id', window), 'Minimize control did not hide the window')
                command('xdotool', 'windowactivate', '--sync', window)
                eventually(lambda: 'IsViewable' in command('xwininfo', '-id', window), 'Unable to restore minimized window')
                print('PASS: custom minimize control hides the native window', flush=True)

                Path('docs/screenshots').mkdir(parents=True, exist_ok=True)
                command('scrot', '--overwrite', '--focused', 'docs/screenshots/p0-native-linux.png')
                click(window, 63)
                eventually(window_closed, 'Close control did not close the native window')
                print('PASS: custom close control closes the native window', flush=True)
        except Exception:
            Path('test-results').mkdir(parents=True, exist_ok=True)
            subprocess.run(['scrot', '--overwrite', 'test-results/native-failure.png'], check=False)
            print(log_path.read_text()[-12000:], flush=True)
            raise
        finally:
            for child in reversed(children):
                try:
                    os.killpg(child.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
            for child in children:
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    os.killpg(child.pid, signal.SIGKILL)
                    child.wait()


if __name__ == '__main__':
    main()
