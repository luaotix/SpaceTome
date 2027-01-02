"""Exercise original images end to end on a disposable noninteractive station."""
import base64
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import struct
import sys
import time
import uuid

from clip_station import (ARTIFACTS, Child, Source, _api, _check, _launch, begin, c, card_click,
                          editions, find, get_pid, input_workers, metric, migrate, png, point_for, post,
                          post_key, prepare, send, snapshot, u, visible, w, wait)


def exercise():
    work = begin('clip-images')
    assert (work / 'prepared').read_text() == 'daily-private'
    profile = work / 'Profile'
    cfg = profile / 'Config'
    (cfg / 'SpaceTome').mkdir(parents=True, exist_ok=True)
    (cfg / 'SpaceTome/theme.json').write_text(json.dumps(dict(Version=1, Theme='Glass')), 'utf8')
    (cfg / 'SpaceClip.json').write_text(json.dumps(dict(recording=True, hotkeys=False,
                                                       ui_size=20, reading_size=22)), 'utf8')
    migrate(profile, [work / 'Modules/SpaceData/SpaceData.exe', '--daily'])
    db = profile / 'Data/SpaceData/SpaceData.Clipboard.db'
    (work / 'frames').mkdir()
    os.environ['SPACE_TEST_THEME_FRAMES'] = '1'
    os.environ['SPACE_TEST_MONITOR'] = 'synthetic'
    _api(u, 'SetThreadDpiAwarenessContext', w.HANDLE, w.HANDLE)(-4)
    samples = {}
    for line in Path(__file__).with_name('clip_images.txt').read_text('utf8').splitlines():
        if line and not line.startswith('#'):
            key, data = line.split()
            samples[key] = base64.b64decode(data, validate=True)
    originals = {
        '猫猫摇头.webp': samples['animated.webp'], '风景.png': samples['png'],
        '火车.gif': samples['animated.gif'], '透明.apng': samples['apng'],
        '轨道.avif': samples['animated.avif'], '图标.ico': samples['ico'],
        '春日风景.jpg': samples['jpeg'], '山.tif': samples['tif'], '蓝色.bmp': samples['bmp'],
        '秋日.avif': samples['avif'], '图案.gif': samples['gif'], '雾.webp': samples['webp'],
    }
    for i in range(18):
        originals[f'图{i}.png'] = png(24, 16, (b'\0' + bytes([17, 81, i])*24)*16)
    files = [work / name for name in originals]
    for path, data in zip(files, originals.values()):
        path.write_bytes(data)
    drop = struct.pack('<5I', 20, 0, 0, 0, 1) + (''.join(f'{p}\0' for p in files)+'\0').encode('utf-16-le')

    def fetch(sql):
        if not db.exists():
            return []
        with closing(sqlite3.connect(db.as_uri()+'?mode=ro', uri=True)) as con:
            return con.execute(sql).fetchall()

    def receipt():
        rows = fetch('SELECT details FROM attachments')
        return next((r['Files'] for x, in rows if 'Files' in (r := json.loads(x))), None)

    board = Source()
    main = Child(work / 'SpaceTome.exe')
    host = None
    try:
        hwnd = wait(lambda: find('SpaceTome.Host', None), 'host')
        pid = w.DWORD()
        get_pid(hwnd, c.byref(pid))
        assert pid.value == main.pid
        host = hwnd
        wait(lambda: (profile / 'Runtime/activity.json').exists(), 'SpaceData')
        _check(post(host, 0x8001, 423, 0))
        view = wait(lambda: find('SpaceTome.Clip', None), 'clipboard')
        wait(lambda: visible(view) and metric(view, 23), 'visible history')
        wait(lambda: fetch("SELECT name FROM sqlite_schema WHERE name='attachments'"), 'ready library')
        assert fetch('SELECT count(*) FROM items WHERE recent>0') == [(0,)]
        seq = board.publish({15: drop, 'Preferred DropEffect': struct.pack('<I', 1)})
        report = wait(receipt, '30 file capture receipt', 18)
        assert report == dict(saved=20, skipped=10, unavailable=0, unsupported=0, too_large=0), report
        wait(lambda: metric(view, 8) == 21 and metric(view, 0), 'file list and 20 images')
        rows = fetch("""SELECT i.id, a.details, f.bytes FROM items i
                       JOIN attachments a ON i.id=a.item JOIN formats f ON f.item=i.id
                       WHERE kind=3 ORDER BY recent DESC""")
        assert len(rows) == 20
        for (item, meta, raw), name in zip(rows, originals):
            info = json.loads(meta)['Image']
            assert info['name'] == name and raw == originals[name], name
            assert info['size'] == len(raw) and bytes(info['checksum']) == hashlib.sha256(raw).digest()
        assert metric(view, 0) == rows[0][0] and board.seq() == seq
        for path in files:
            path.unlink()
        print('PASS 30 paths, 20 originals in order and byte-identical file data in the library')

        kernel = c.WinDLL('kernel32', use_last_error=True)

        def decoders():
            names = []
            ready = input_workers(kernel, main, lambda name, handle: names.append(name))
            return names.count('clip-preview') if ready is not None else None

        def playback():
            return metric(view, 101) and not metric(view, 104)

        def select_next(row):
            post_key(view, 0x28)
            wait(lambda: metric(view, 0) == rows[row][0], ('next image', row))
            assert not metric(view, 101)

        assert not metric(view, 101)
        wait(lambda: decoders() == 0, 'no decoder in the list')
        send(view, 0x200, 0, point_for(view, 20))
        peek = wait(lambda: find('SpaceTome.Clip.Preview', None), 'hover preview')
        wait(lambda: visible(peek) and playback(), 'hover starts animation')
        wait(lambda: decoders() == 1, 'only the active preview has a decoder')
        send(view, 0x2a3, 0, 0)
        wait(lambda: not visible(peek) and not metric(view, 101), 'leaving stops animation')
        wait(lambda: decoders() == 0, 'decoder exited after leaving')
        post_key(view, 0x20)
        wait(playback, 'Space starts animation')
        select_next(1)
        post_key(view, 0x72)
        wait(lambda: visible(peek) and metric(view, 88) == rows[1][0], 'switch from WebP to PNG')
        time.sleep(.42)
        assert not metric(view, 101) and not metric(view, 104)
        wait(lambda: decoders() == 0, 'no late worker after switching to a still')
        for row in (2, 3):
            select_next(row)
            post_key(view, 0x72)
            wait(playback, 'finite animation started')
            wait(lambda: visible(peek) and not metric(view, 101), 'finite animation completes')
            assert not metric(view, 104)
        select_next(4)
        post_key(view, 0x72)
        wait(lambda: visible(peek) and metric(view, 88) == rows[4][0], 'AVIF cover only')
        assert not metric(view, 101)
        wait(lambda: decoders() == 0, 'no background thread after natural completion')
        snapshot(peek, work, 2, 'clip-avif-cover.png')
        post_key(view, 27)
        assert board.seq() == seq
        post_key(view, 67, ctrl=True)
        wait(lambda: board.seq() != seq, 'AVIF copy after originals were removed')
        assert board.read('AVIF').startswith(samples['animated.avif'])
        print('PASS hover, Space, fast switching, GIF/APNG finite loops and original AVIF replay')

        card_click(view, 32, 3)
        wait(lambda: metric(view, 8) == 1 and metric(view, 0), 'file paths only')
        post_key(view, 0x72)
        wait(lambda: visible(peek), 'file receipt')
        snapshot(peek, work, 2, 'clip-image-receipt.png')
        post_key(view, 27)
        card_click(view, 23)
        card_click(view, 105)
        # Real client resizes exercise the minimum logical width at the
        # effective scales attainable on this station. Do not change OS DPI.
        resize = _api(u, 'SetWindowPos', w.BOOL, w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT)
        for scale in (1, 1.25, 1.5):
            _check(resize(view, 0, 0, 0, round(680*scale), round(574*scale), 0x16))
            active = metric(view, 7) / 10000
            snapshot(view, work, 1, f'clip-glass-images-{round(active*100)}.png')
            post_key(view, 0x23)
            narrow_limit = metric(view, 102)
            assert narrow_limit > 0
            # Growing a scrolled page must clamp the stored position as well
            # as the painted one. A single wheel notch must work immediately.
            def grow(height):
                _check(resize(view, 0, 0, 0, round(680*scale), round(574*scale) + height, 0x16))
            grow(round(min(narrow_limit / 2, 128) * active))
            grown_limit = metric(view, 102)
            assert 0 < grown_limit < narrow_limit, (narrow_limit, grown_limit, active)
            send(view, 0x20a, 120 << 16, 0)
            assert metric(view, 102) == max(0, grown_limit - 88)
            grow(0)
            post_key(view, 0x24)
            assert metric(view, 102) == 0 and metric(view, 106)
            print('PASS Glass information layout', scale, 'effective scale', active)
        card_click(view, 106)
        wait(lambda: metric(view, 103) and metric(view, 107), 'storage page read')
        snapshot(view, work, 1, 'clip-glass-storage.png')
        post_key(view, 0x23)
        assert metric(view, 102) > 0
        snapshot(view, work, 1, 'clip-glass-privacy.png')
        print('PASS image receipt and narrow Glass settings')

        # The same file may later come from a screenshot tool, which offers
        # a path plus a differently encoded still. Exercise the actual capture,
        # history merge, attachment and storage paths in one transaction.
        for index, key, ext in [(0, 'animated.webp', 'webp'), (1, 'png', 'png')]:
            original_id, meta, raw = rows[index]
            old = json.loads(meta)['Image']
            shot = work / f'PixPin_2027-01-02_15-32-18.{ext}'
            shot.write_bytes(samples[key])
            paths = struct.pack('<5I', 20, 0, 0, 0, 1) + (str(shot)+'\0\0').encode('utf-16-le')
            board.publish({15: paths, 'image/png': samples['png']})

            def merged():
                latest = fetch("""SELECT i.id, i.title, a.details, i.bytes FROM items i
                                   JOIN attachments a ON i.id=a.item ORDER BY recent DESC LIMIT 1""")
                if latest and latest[0][1] == shot.name:
                    return latest[0]

            same, title, new, used = wait(merged, 'repeat screenshot with a file and a still')
            shot.unlink()
            current = json.loads(new)['Image']
            assert same == original_id and current == dict(old, name=title)
            assert fetch('SELECT count(*) FROM items WHERE recent>0') == [(21,)]
            parts = fetch(f'SELECT bytes FROM formats WHERE item={same} ORDER BY position')
            assert len(parts) == (2 if index == 0 else 1) and parts[0][0] == raw, (key, [len(b) for b, in parts])
            if index == 0:
                assert parts[1][0].startswith(samples['png'])
            assert used == sum(len(b) for b, in parts)
        assert fetch('PRAGMA quick_check') == [('ok',)]
        print('PASS file + screenshot deduplication, names, initial times, alternate bytes and storage')
    finally:
        if host and main.poll() is None:
            post(host, 0x8001, 108, 0)
        assert main.wait(18) == 0


if __name__ == '__main__':
    if not __debug__ or editions.EDITION != 'Desktop':
        raise RuntimeError('Desktop build and assertions required')
    if len(sys.argv) > 1:
        exercise()
    else:
        work = ARTIFACTS / ('pairs-clip-images-' + uuid.uuid4().hex)
        work.mkdir()
        prepare(work)
        try:
            _launch(sys.executable, ['-B', str(Path(__file__).resolve()), str(work)], timeout=90)
        finally:
            log = work / 'result.log'
            if log.is_file():
                print(log.read_text('utf8'), flush=True)
        assert 'PASS image receipt and narrow Glass settings' in log.read_text('utf8')
