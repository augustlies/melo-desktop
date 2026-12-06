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


def set_maximized(window, expected):
    # A visible native window can precede WebView hydration. Require an actual
    # successful UI action instead of treating a fixed startup delay as readiness.
    for _ in range(3):
        if maximized(window) == expected:
            return
        click(window, 95)
        try:
            eventually(lambda: maximized(window) == expected, 'Waiting for window control', seconds=5)
            return
        except AssertionError:
            pass
    raise AssertionError(f'Maximize control did not set maximized={expected}')


def drag_titlebar(window):
    before = geometry(window)
    for attempt in range(3):
        box = geometry(window)
        start_x, start_y = box['X'] + 650, box['Y'] + 35
        command('xdotool', 'windowactivate', '--sync', window)
        args = ['xdotool', 'mousemove', '--sync', str(start_x), str(start_y), 'mousedown', '1', 'sleep', '0.8']
        # Real intermediate motion events give GTK/WM time to begin the drag on
        # software-rendered CI runners before releasing the mouse button.
        for step in range(1, 9):
            args.extend(['mousemove', '--sync', str(start_x + step * 10), str(start_y + step * 5), 'sleep', '0.15'])
        command(*args, 'mouseup', '1')
        time.sleep(0.5)
        after = geometry(window)
        print(f'Drag attempt {attempt + 1}: {box} -> {after}', flush=True)
        if after['X'] >= before['X'] + 50:
            return
    raise AssertionError('Dragging the custom titlebar did not move the window')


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
                children.append(subprocess.Popen(['pnpm', 'tauri', 'dev', '--no-watch'], env=env, stdout=log, stderr=log, start_new_session=True))
                def startup_window():
                    if children[-1].poll() is not None or 'could not compile' in log_path.read_text(errors='replace'):
                        raise RuntimeError('Tauri build exited or failed before creating the window; see compiler log')
                    return command('xdotool', 'search', '--onlyvisible', '--name', '^Melo$').splitlines()[0]
                window = eventually(startup_window, 'Tauri window did not appear', seconds=360)
                eventually(lambda: geometry(window)['WIDTH'] == 1280, 'Unexpected window geometry')
                # The native window exists slightly before the WebView is interactive.
                time.sleep(3)
                database = Path(env['XDG_DATA_HOME']) / 'io.augustlies.melo' / 'library.sqlite'
                eventually(database.exists, 'SQLite database was not created')
                with sqlite3.connect(database) as connection:
                    assert connection.execute('PRAGMA journal_mode').fetchone()[0] == 'wal'
                    assert connection.execute('PRAGMA user_version').fetchone()[0] == 3
                    tables = {row[0] for row in connection.execute("SELECT name FROM sqlite_master WHERE type='table'")}
                    assert {'tracks', 'track_sources', 'playlists', 'play_events', 'lyrics_cache', 'external_track_ids'} <= tables
                print('PASS: Linux Tauri dev launch and isolated complete library schema/WAL initialization', flush=True)

                command('xdotool', 'windowmove', '--sync', window, '120', '90')
                command('xdotool', 'windowactivate', '--sync', window)
                set_maximized(window, True)
                set_maximized(window, False)
                print('PASS: custom maximize control maximizes and restores; WebView is interactive', flush=True)

                time.sleep(1)
                drag_titlebar(window)
                print('PASS: frameless titlebar drag moves the native window', flush=True)

                click(window, 127)
                eventually(lambda: 'IsUnMapped' in command('xwininfo', '-id', window), 'Minimize control did not hide the window')
                command('xdotool', 'windowactivate', '--sync', window)
                eventually(lambda: 'IsViewable' in command('xwininfo', '-id', window), 'Unable to restore minimized window')
                print('PASS: custom minimize control hides the native window', flush=True)

                Path('docs/screenshots').mkdir(parents=True, exist_ok=True)
                command('scrot', '--overwrite', '--focused', 'docs/screenshots/p0-native-linux.png')
                box = geometry(window)
                command('xdotool', 'mousemove', '--sync', str(box['X'] + 85), str(box['Y'] + 303), 'click', '1')
                time.sleep(1)
                command('scrot', '--overwrite', '--focused', 'docs/screenshots/p1-accounts-native.png')
                for attempt in range(2):
                    if attempt:
                        command('xdotool', 'mousemove', '--sync', str(box['X'] + 85), str(box['Y'] + 166), 'click', '1')
                        time.sleep(0.5)
                        command('xdotool', 'mousemove', '--sync', str(box['X'] + 85), str(box['Y'] + 303), 'click', '1')
                        time.sleep(1)
                    command('xdotool', 'windowactivate', '--sync', window)
                    command('xdotool', 'mousemove', '--sync', str(box['X'] + 375), str(box['Y'] + 395), 'click', '1')
                    login = eventually(lambda: command('xdotool', 'search', '--onlyvisible', '--name', 'YouTube Music').splitlines()[0], 'Independent YTM login window did not open')
                    assert login != window
                    time.sleep(1)
                    command('xdotool', 'windowactivate', '--sync', login, 'key', 'alt+F4')
                    eventually(lambda: subprocess.run(['xdotool', 'search', '--onlyvisible', '--name', 'YouTube Music'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 1, 'YTM login did not close')
                    # The worker polls closure, emits its completion, and releases
                    # the provider slot. A second successful open proves retry.
                    time.sleep(2)
                command('xdotool', 'windowactivate', '--sync', window)
                print('PASS: independent YTM native WebView opens, closes and can be retried without credentials', flush=True)
                # Real GTK file chooser -> IPC -> SQLite import. Synthetic
                # metadata only; no user files or account/network dependency.
                fixture = Path(scratch) / 'native-playlist.csv'
                fixture.write_text('Title,Artist,Album,ISRC,DurationMs\nNative CSV Song,Melo Test,Fixture,USAAA1234567,180000\nSecond Song,Melo Test,Fixture,USAAA1234568,200000\n')
                box = geometry(window)
                command('xdotool', 'mousemove', '--sync', str(box['X'] + 85), str(box['Y'] + 258), 'click', '1')
                time.sleep(1)
                command('scrot', '--overwrite', '--focused', 'docs/screenshots/p1-library-empty-native.png')
                command('xdotool', 'mousemove', '--sync', str(box['X'] + 1140), str(box['Y'] + 212), 'click', '1')
                chooser = eventually(lambda: command('xdotool', 'search', '--onlyvisible', '--name', '导入歌单').splitlines()[0], 'Native playlist file chooser did not appear')
                command('xdotool', 'windowactivate', '--sync', chooser, 'key', 'ctrl+l')
                time.sleep(0.3)
                command('xdotool', 'type', '--clearmodifiers', '--delay', '3', str(fixture))
                time.sleep(1)
                command('xdotool', 'key', '--clearmodifiers', 'Return')
                # GTK can use the first Return to resolve the location entry.
                # Click the actual Open control if the dialog remains visible.
                time.sleep(0.8)
                if subprocess.run(['xdotool', 'search', '--onlyvisible', '--name', '导入歌单'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
                    chooser_box = geometry(chooser)
                    print(f'GTK chooser awaiting confirmation: {chooser_box}', flush=True)
                    command('xdotool', 'mousemove', '--sync', str(chooser_box['X'] + chooser_box['WIDTH'] - 50), str(chooser_box['Y'] + chooser_box['HEIGHT'] - 25), 'click', '1')
                def imported_rows():
                    with sqlite3.connect(database) as connection:
                        return connection.execute('SELECT COUNT(*) FROM tracks').fetchone()[0] == 2
                eventually(imported_rows, 'Native CSV import did not persist two tracks')
                with sqlite3.connect(database) as connection:
                    assert connection.execute('SELECT title,duration_ms,isrc FROM tracks ORDER BY title').fetchall() == [('Native CSV Song', 180000, 'USAAA1234567'), ('Second Song', 200000, 'USAAA1234568')]
                    assert connection.execute('SELECT COUNT(*) FROM playlist_tracks').fetchone()[0] == 2
                    assert connection.execute('SELECT score FROM entity_affinity').fetchone()[0] == 0.4
                    assert connection.execute('SELECT COUNT(*) FROM track_sources').fetchone()[0] == 0
                command('xdotool', 'windowactivate', '--sync', window)
                time.sleep(1)
                command('scrot', '--overwrite', '--focused', 'docs/screenshots/p1-library-native.png')
                print('PASS: real native CSV chooser imports ordered metadata, ISRC and cold-start affinity without eagerly resolving audio', flush=True)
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
