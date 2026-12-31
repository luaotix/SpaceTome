"""Opt-in desktop regression for copies that arrive during storage reclamation."""
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import time
import uuid

from clip_station import (ARTIFACTS, Child, Source, _launch, begin, c, editions, find,
                          card_click, card_text, get_pid, metric, migrate, post, prepare, snapshot, w, wait)
from SpaceData.clip_retention import MIB, seed


def exercise():
    work = begin('clip')
    assert (work / 'prepared').read_text() == 'daily-private'
    profile = work / 'Profile'
    assert profile.resolve() == profile and profile.is_relative_to(ARTIFACTS)
    assert shutil.disk_usage(profile).free > 2 * 1024 * MIB
    cfg = profile / 'Config'
    (cfg / 'SpaceTome').mkdir(parents=True, exist_ok=True)
    policy = dict(cleanup=dict(enabled=True, limit_mib=256, amount_mib=128),
                  text_cleanup=dict(enabled=True, limit_mib=2, amount_mib=1))
    (cfg / 'SpaceTome/backup.json').write_text(json.dumps(policy), 'utf8')
    (cfg / 'SpaceTome/theme.json').write_text(json.dumps(dict(Version=1, Theme='Nord')), 'utf8')
    (cfg / 'SpaceClip.json').write_text(json.dumps(dict(recording=True, hotkeys=False)), 'utf8')
    migrate(profile, [work / 'Modules/SpaceData/SpaceData.exe', '--daily'])
    file = seed(profile, 10, 32 * MIB, protected=False)
    (work / 'frames').mkdir()
    os.environ['SPACE_TEST_THEME_FRAMES'] = '1'
    os.environ['SPACE_TEST_MONITOR'] = 'synthetic'
    board = Source()
    started = time.monotonic()
    host = None
    main = Child(work / 'SpaceTome.exe')

    def scalar(sql, *params):
        with closing(sqlite3.connect(file.as_uri() + '?mode=ro', uri=True, timeout=2)) as db:
            return db.execute(sql, params).fetchone()[0]

    def capture(text):
        t = time.monotonic()
        board.publish({13: (text + '\0').encode('utf-16-le')})
        wait(lambda: scalar("SELECT count(*) FROM items WHERE title=?", text) == 1,
             'capture ' + text, 12)
        print(text, 'elapsed', round(t - started, 2), 'latency', round(time.monotonic() - t, 3), flush=True)

    try:
        window = wait(lambda: find('SpaceTome.Host', None), 'host')
        pid = w.DWORD()
        get_pid(window, c.byref(pid))
        assert pid.value == main.pid
        host = window
        wait(lambda: (profile / 'Runtime/activity.json').exists(), 'service')
        time.sleep(1)
        capture('baseline-copy')
        time.sleep(3)
        capture('refresh-idle')
        time.sleep(2.5)
        # The initial idle deadline passed. A new copy must have deferred it.
        assert scalar('SELECT count(*) FROM items WHERE id<=10') == 10
        # Only the oldest four large items fit in the allowance. Interrupt
        # deletion with a foreground write, then check the remaining allowance.
        wait(lambda: scalar('SELECT count(*) FROM items WHERE id<=10') < 10, 'first batch', 28)
        capture('during-deletion')
        wait(lambda: scalar('SELECT count(*) FROM items WHERE id<=10') == 6, 'resume sweep', 85)
        time.sleep(.2)
        capture('after-deletion')
        capture('another-copy')
        assert scalar('SELECT count(*) FROM items WHERE id>10') == 5
        assert scalar('SELECT min(id) FROM items') == 5
        for term in ('baseline-copy', 'refresh-idle', 'during-deletion', 'after-deletion', 'another-copy'):
            assert scalar("""SELECT count(*) FROM finder JOIN items ON items.id = finder.rowid
                              WHERE finder.body MATCH ? AND items.title = ?""",
                          f'"{term}"', term) == 1, term
        assert scalar('PRAGMA quick_check') == 'ok'
        print('PASS foreground captures, volume limit, index and database check', flush=True)

        # A short Unicode alternative can carry megabytes of HTML. The first
        # sweep may take the smaller, older captures, never the newer oversize
        # entry. Only a future copy makes that entry eligible on its own.
        html = b'<html>long-block<!--' + b'x' * (2 * MIB) + b'--></html>\0'
        seq = board.publish({13: 'long-block\0'.encode('utf-16-le'), 'HTML Format': html})
        wait(lambda: scalar("SELECT count(*) FROM items WHERE title='long-block' AND kind=1 AND bytes>?", 2 * MIB),
             'oversized rich text', 12)
        row = scalar("SELECT id FROM items WHERE title='long-block'")
        wait(lambda: scalar('SELECT count(*) FROM items WHERE kind<>3') == 1, 'old text prefix', 25)
        time.sleep(5.5)
        assert scalar('SELECT count(*) FROM items WHERE id=?', row) == 1
        assert board.seq() == seq and board.read('HTML Format').startswith(html)
        capture('newest-copy')
        seq = board.seq()
        wait(lambda: not scalar('SELECT count(*) FROM items WHERE id=?', row), 'standalone large text', 25)
        assert scalar('SELECT count(*) FROM formats WHERE item=?', row) == 0
        assert scalar('SELECT count(*) FROM finder WHERE rowid=?', row) == 0
        assert scalar("SELECT count(*) FROM items WHERE title='newest-copy'") == 1
        assert scalar('SELECT count(*) FROM items WHERE kind=3') == 6
        assert board.seq() == seq and board.read(13).startswith('newest-copy\0'.encode('utf-16-le'))
        assert scalar('PRAGMA quick_check') == 'ok'
        print('PASS tiny text budget kept the newest oversize item until the next copy and preserved images', flush=True)
        # Reopen after cleanup and verify the filtered list on the dark rail.
        assert post(host, 0x8001, 423, 0)
        view = wait(lambda: find('SpaceTome.Clip', None), 'clip after cleanup')
        wait(lambda: metric(view, 8) == 7, 'remaining history')
        card_click(view, 32, 0)
        wait(lambda: metric(view, 8) == 1 and card_text(view, profile) == 'newest-copy', 'remaining text')
        assert snapshot(view, work, 1, 'clip-dark.png') == 0x182f45
        assert board.seq() == seq
        print('PASS dark sidebar and one remaining text card after cleanup', flush=True)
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
        work = ARTIFACTS / ('pairs-clip-' + uuid.uuid4().hex)
        work.mkdir()
        prepare(work)
        try:
            _launch(sys.executable, ['-B', str(Path(__file__).resolve()), str(work)], timeout=190)
        finally:
            log = work / 'result.log'
            if log.is_file():
                print(log.read_text('utf8'), flush=True)
