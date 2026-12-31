"""Opt-in Desktop regression: event-driven idle cleanup, 1.25 GiB synthetic WAL database."""
from contextlib import closing
import shutil
import sqlite3
import time

from server import ROOT, SERVER, editions, server, temp
from packed import migrate
from inventory import run

MIB = 1024 * 1024
BLOCK = 16 * MIB


def prepare(profile):
    with server(profile) as client:
        assert client.get('/health')['engine'] == 'rust'
    cfg = profile / 'Config/SpaceKeys'
    cfg.mkdir(parents=True, exist_ok=True)
    (cfg / 'modes.json').write_bytes(b'{"word":true,"third":false}')
    migrate(profile, [SERVER, '--profile', profile])
    return seed(profile, 80, BLOCK, protected=True)


def seed(profile, count, size, *, protected):
    assert profile.resolve() == profile and profile.is_relative_to((ROOT / '.artifacts').resolve())
    file = profile / 'Data/SpaceData/SpaceData.Clipboard.db'
    file.parent.mkdir(parents=True, exist_ok=True)
    assert file.resolve() == file and not file.exists()
    with closing(sqlite3.connect(file)) as db:
        # Populating a disposable fixture. Restore the production mode before starting SpaceData.
        db.execute('PRAGMA journal_mode=OFF')
        db.execute('PRAGMA synchronous=OFF')
        for schema in ['clip.sql', 'clip/collection.sql']:
            db.executescript((ROOT / 'apps/space-data' / schema).read_text('utf8'))
        db.execute("INSERT INTO collection_origin VALUES('SpaceNotes',0,0)")
        for i in range(1, count + 1):
            db.execute("""INSERT INTO items
                (id,digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent,starred)
                VALUES(?,randomblob(32),1234,'test',3,?,'',1024,1024,?,x'',?,?)""",
                       (i, f'token{i:03}', size, i, int(protected and i == 1)))
            db.execute("INSERT INTO formats VALUES(?,0,'PNG',zeroblob(?))", (i, size))
        db.execute('INSERT INTO finder(rowid,body) SELECT id,title FROM items')
        if protected:
            db.execute('INSERT INTO favorite_meta VALUES(1,0,1,9)')
            db.execute('INSERT INTO slots VALUES(1,2),(2,3),(3,4)')
            db.execute("INSERT INTO tags VALUES(1,'group')")
            db.execute('INSERT INTO members VALUES(5,1)')
        db.commit()
        assert db.execute('PRAGMA journal_mode=WAL').fetchone() == ('wal',)
    return file


def read(file):
    return closing(sqlite3.connect(file.as_uri() + '?mode=ro', uri=True, timeout=1))


def main():
    assert editions.EDITION == 'Desktop'
    profile = temp()
    assert profile.resolve().is_relative_to((ROOT / '.artifacts').resolve())
    assert shutil.disk_usage(profile).free >= 5 * 1024 * MIB, 'Need 5 GiB for disposable volumes'
    file = prepare(profile)
    before = file.stat().st_size
    print('Generated 80 items (1200 MiB ordinary, 80 MiB protected), file bytes', before, flush=True)
    started = time.monotonic()
    with server(profile) as client:
        with read(file) as db:
            assert db.execute('SELECT count(*) FROM items').fetchone() == (80,)
        previous = 80
        while True:
            elapsed = time.monotonic() - started
            assert elapsed < 180, ('The idle sweep did not complete', previous)
            assert client.get('/health')['engine'] == 'rust'
            # Release each read snapshot before the next check or WAL truncation.
            if elapsed > 3:
                with read(file) as db:
                    count = db.execute('SELECT count(*) FROM items').fetchone()[0]
                assert 68 <= count <= previous
                if previous != count:
                    print('Elapsed seconds', round(elapsed, 1), 'remaining entries', count, flush=True)
                    previous = count
                if count == 68 and file.stat().st_size < before - 150 * MIB:
                    break
            time.sleep(1)
        # The file still exceeds 1 GiB because of protected rows. Verify a
        # second idle interval does not delete by physical size alone.
        assert file.stat().st_size > 1024 * MIB
        next_check = elapsed + 6
        while time.monotonic() - started < next_check:
            assert client.get('/health')['engine'] == 'rust'
            time.sleep(1)
        with read(file) as db:
            assert db.execute('SELECT count(*) FROM items').fetchone() == (68,)
        print('PASS idle queue kept all entries despite physical size above 1 GiB')
        inventory = client.get('/api/activity/inventory')['personal']
        assert inventory['versions']['wenxia'] == 1
        assert not any(inventory['versions'].get(k) for k in ['slots', 'history'])
    with read(file) as db:
        expected = [*range(1, 6), *range(18, 81)]
        for query in ['SELECT id FROM items', 'SELECT item FROM formats', 'SELECT rowid FROM finder']:
            assert [r[0] for r in db.execute(query + ' ORDER BY 1')] == expected
        assert list(db.execute('SELECT * FROM slots ORDER BY position')) == [(1, 2), (2, 3), (3, 4)]
        assert db.execute('SELECT * FROM favorite_meta WHERE item=1').fetchone() == (1, 0, 1, 9)
        assert db.execute('SELECT item,manual,important FROM favorite_meta ORDER BY item').fetchall() == [(1, 0, 1), (5, 0, 0)]
        assert db.execute('SELECT id FROM items WHERE starred=1 ORDER BY id').fetchall() == [(1,), (5,)]
        assert db.execute('SELECT * FROM members').fetchall() == []
        assert db.execute('SELECT * FROM tags').fetchall() == []
        assert db.execute('SELECT item,name FROM favorite_links JOIN favorite_labels ON label=id').fetchall() == [(5, 'group')]
        assert db.execute("SELECT rowid FROM finder WHERE body MATCH 'token006'").fetchall() == []
        assert db.execute("SELECT rowid FROM finder WHERE body MATCH 'token018'").fetchall() == [(18,)]
        assert db.execute('SELECT sum(length(bytes)) FROM formats WHERE item>5').fetchone() == (1008 * MIB,)
        assert db.execute('PRAGMA quick_check').fetchall() == [('ok',)]
        assert db.execute('PRAGMA foreign_key_check').fetchall() == []
    print('PASS automatic cleanup 1200 -> 1008 MiB, 12 oldest deleted, 5 protected, search and health intact')
    print('PASS compaction bytes', before, '->', file.stat().st_size, 'elapsed seconds', round(elapsed, 1))
    # Once the v2 archive has opened, the previously tagged row is part of
    # the protected collection. Check the actual backup, not just its count.
    run(profile, '--backup-personal')
    run(profile, '--extract-version', 'wenxia', 'latest')
    recovered, = (profile / 'Backups').glob('Recovered-wenxia-*/Data/SpaceData/SpaceData.Clipboard.db')
    with read(recovered) as db:
        assert db.execute('SELECT id FROM items ORDER BY id').fetchall() == [(1,), (5,)]
        assert db.execute('SELECT item,name FROM favorite_links JOIN favorite_labels ON label=id').fetchall() == [(5, 'group')]
        assert db.execute('SELECT sum(length(bytes)) FROM formats').fetchone() == (2 * BLOCK,)
        assert not db.execute('SELECT 1 FROM slots').fetchall()
        assert db.execute('PRAGMA foreign_key_check').fetchall() == []
    print('PASS legacy group retained in collection-only backup with formats and no other history or slots')


if __name__ == '__main__':
    main()
