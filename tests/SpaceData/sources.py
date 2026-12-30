"""Exercise source jobs against generated files, never a running IME or the daily profile."""
from contextlib import closing
from concurrent.futures import ThreadPoolExecutor
import base64
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import struct
import subprocess
import tempfile
import time
import urllib.error
import zlib

from server import ROOT, server, output

DAY = '2026-12-09'
PREV = '2026-12-08'


def month(chinese=11):
    return f"""version = 1
[days.{PREV}]
chinese = 1
english = 0
punct = 0
other = 1
hours = {[2] + [0] * 23}
commit_count = 2
[days.{DAY}]
chinese = {chinese}
english = 2
punct = 1
other = 2
hours = {[0] * 23 + [chinese + 5]}
commit_count = 7
code_len_sum = 24
code_len_count = 8
speed_v2 = true
speed_chars = 12
active_millis = 5000
by_source = [1, 3]
cand_pos_dist = [3, 1, 2, 1, 0]
code_len_dist = [1, 1, 1, 1, 1, 1]
[days.{DAY}.by_schema.demo]
total_chars = 10
cand_pos_dist = [1, 0, 0, 0, 0]
"""


def png(width=1):
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))

    return (b'\x89PNG\r\n\x1a\n'
            + chunk(b'IHDR', struct.pack('>IIBBBBB', width, 1, 8, 6, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(b'\0' + b'\x91\x72\x10\xff' * width))
            + chunk(b'IEND', b''))


def write(file, value):
    file.parent.mkdir(exist_ok=True, parents=True)
    file.write_text(value, encoding='utf-8-sig')


def expect_bad(client, path):
    try:
        client.get(path)
    except urllib.error.HTTPError as ex:
        assert ex.code in {400, 404, 405}, ex
    else:
        raise AssertionError(path)


def refresh_words(client, failed=False):
    client.get('/api/words/refresh', {})
    for _ in range(100):
        status = client.get('/api/words/status')
        if not status['collecting']:
            assert status['failed'] == failed, status
            return
        time.sleep(.04)
    raise TimeoutError('word copy')


def prepare(profile, state):
    # Seed simulated historical input only while the test server is stopped.
    with server(profile) as c:
        assert c.get('/api/words/' + DAY)['meta']['status'] == 'missing'
    with closing(sqlite3.connect(state)) as db, db:
        db.execute("INSERT INTO activity_days VALUES('keystats',?,1,?,?)",
                   (DAY, *[json.dumps(dict(date=DAY, appStats={}))] * 2))
        for app in ['Editor.EXE', 'missing', 'oversize', 'unknown', '../forbidden', 'draw', 'badexe', 'unmapped']:
            db.execute("INSERT INTO application_days VALUES(?,?,'{}')", (app, DAY))
        for source, name, current in [('keystats', 'keep', True), ('windinput', 'obsolete', False)]:
            data = name.encode()
            sha = hashlib.sha256(data).hexdigest()
            db.execute('INSERT INTO raw_objects VALUES(?,?,?)', (sha, data, len(data)))
            db.execute("INSERT INTO raw_versions VALUES(?,?,'2001-01-01',?,'t','m')", (source, name, sha))
            if current:
                db.execute("INSERT INTO raw_current VALUES(?,?,?,'t','m')", (source, name, sha))


def verify_ime(client, wind, state):
    source = '/api/activity/source/windinput'
    assert not client.get(source)['source']['days']
    stats = wind / 'data/stats'
    monthly = stats / '2026-12.toml'
    write(monthly, month())
    write(stats / 'meta.toml', 'total_chars=18\nfirst_day="2026-12-08"\nstreak_current=2\nmax_speed=18.1\n')
    write(wind / 'config.toml', 'private_setting="SECRET"\n[stats]\nspeed_factor=1.25')
    write(wind / 'schemas/demo.schema.toml', '[schema]\nid="demo"\nname="测试"')
    assert not client.get(source)['source']['days'], 'ordinary GET initiated source collection'

    def refresh():
        client.get('/api/activity/refresh?parts=1', {})
        return client.get(source)['source']

    first = refresh()
    assert first['status'] == 'ok', first
    assert first['meta']['total_chars'] == 18 and first['meta']['max_speed'] == 18.1
    assert first['displaySettings'] == {'speedFactor': 1.25, 'schemaNames': {'demo': '测试'}}
    assert 'SECRET' not in json.dumps(first)
    assert first['days'][0]['speedV2'] is None and first['days'][0]['bySource'] is None
    day = first['days'][1]
    assert day['date'] == DAY and day['totalChars'] == 16 and day['hours'][-1] == 16
    assert day['bySchema']['demo']['candidateDist'] == [1, 0, 0, 0, 0]
    assert day['speedV2'] and day['activeMillis'] == 5000 and day['codeLenCount'] == 8
    delta = source + '?since=' + str(first['revision'])
    assert client.get(delta)['delta'] and not client.get(delta)['source']['days']
    assert refresh()['revision'] == first['revision']
    with closing(sqlite3.connect(state)) as db:
        assert db.execute('SELECT count(*) FROM raw_versions').fetchone()[0] == 2
        assert db.execute('SELECT count(*) FROM raw_current').fetchone()[0] == 3
        for sha, data in db.execute('SELECT sha256,content FROM raw_objects'):
            assert hashlib.sha256(data).hexdigest() == sha
            assert data not in [b'obsolete'] and b'SECRET' not in data
    write(monthly, month(17))
    changed = refresh()
    assert changed['revision'] > first['revision']
    assert client.get(delta)['source']['days'] == [changed['days'][1]]
    assert changed['days'][1]['totalChars'] == 22 and changed['days'][0] == first['days'][0]
    for text in [month(-1), month().replace('version = 1', 'version = 9'),
                 month().replace(DAY, '2026-11-09'), month().replace('true', '9'),
                 month().replace('3, 1, 2, 1, 0', '3, 1'), 'invalid = [']:
        write(monthly, text)
        bad = refresh()
        assert bad['status'] == 'stale' and bad['lastSuccessAt'] == changed['lastSuccessAt']
        assert bad['days'] == changed['days'] and bad['revision'] == changed['revision']
        assert client.get('/api/activity/status')['collectionError']
    write(monthly, month(18))
    with ThreadPoolExecutor(max_workers=4) as pool:
        results = list(pool.map(lambda _: refresh(), range(4)))
    assert all(r['status'] == 'ok' and r['revision'] == changed['revision'] + 1 for r in results)
    assert not client.get('/api/activity/status')['collectionError']
    print('PASS IME corrections, stale recovery, independent revision and raw retention')


def verify_icons(client, root):
    files = root / 'Icons'
    files.mkdir()
    valid = png()
    (files / 'editor.exe.png').write_bytes(valid)
    (files / 'oversize.png').write_bytes(png(65))
    (files / 'missing.png').write_bytes(valid[:-1] + b'\x00')
    (root / 'forbidden.png').write_bytes(valid)
    client.get('/api/activity/refresh', {})
    assert not client.get('/api/icons')
    client.get('/api/activity/icons', {})
    rows = client.get('/api/icons')
    assert base64.b64decode(rows['editor.exe']['dataUri'].split(',')[1]) == valid
    assert all(row['status'] == 'missing' for key, row in rows.items() if key != 'editor.exe')
    (files / 'editor.exe.png').write_bytes(b'bad')
    (files / 'missing.png').write_bytes(valid)
    client.get('/api/activity/icons', {})
    fresh = client.get('/api/icons')
    assert fresh['editor.exe'] == rows['editor.exe'] and fresh['missing']['status'] == 'ready'
    print('PASS explicit PNG refresh, no discovery on GET or ordinary refresh, preserved successful cache')


def verify_filter_recovery(client, dictionary, choices, url):
    # A selected link is unsafe. Hiding every term remains mandatory until
    # the actual dictionary is readable, even across repeated requests.
    link = dictionary.with_name('alias.dict.yaml')
    link.hardlink_to(dictionary)
    try:
        refresh_words(client)
        assert client.get(choices)['missing'] == 1
        for _ in range(2):
            hidden = client.get(url)
            assert hidden['terms'] == [] and hidden['filterUnavailable']
    finally:
        link.unlink()
    assert client.get(url)['terms'] == [['清风',9]]
    # On Windows a writer conflicts with the reader's FILE_SHARE_READ.
    with dictionary.open('r+b'):
        refresh_words(client)
        hidden = client.get(url)
        assert hidden['terms'] == [] and hidden['filterUnavailable']
    recovered = client.get(url)
    assert recovered['terms'] == [['清风',9]] and recovered['filterCount'] == 1
    assert 'filterUnavailable' not in recovered
    print('PASS dictionary isolation, selected-link protection and retry after a sharing violation')


def verify_words(client, wind, state):
    source = wind / 'extension-data/daily-wordcloud/words.sqlite3'
    source.parent.mkdir(parents=True)
    backup = state.parent / 'WindInput/SpaceData.Words.db'
    dictionary = wind / 'data/pinyin/dicts/样本甲.dict.yaml'
    write(dictionary, '---\ncolumns: [code, text]\n...\nx\t试验\ny\t未收录\n')
    second = dictionary.with_name('样本乙.dict.yaml')
    write(second, '---\n...\n清风\tqf\n')
    write(dictionary.with_name('未选中.dict.yaml'), 'invalid header')
    # Unrelated malformed files, directories and hard links must not poison the catalog.
    write(wind / 'data/unrelated/dicts', 'not a directory')
    (wind / 'data/unrelated/user.dict.yaml').mkdir()
    dictionary.with_name('folder.dict.yaml').mkdir()
    unrelated = wind / 'data/unrelated/not-a-dictionary.txt'
    write(unrelated, 'not a dictionary')
    dictionary.with_name('linked.dict.yaml').hardlink_to(unrelated)
    choices = '/api/words/dictionaries'
    url = '/api/words/' + DAY
    with closing(sqlite3.connect(source)) as db:
        db.executescript("""
            PRAGMA journal_mode=WAL;
            CREATE TABLE daily_words(day TEXT,word TEXT,hits INTEGER,PRIMARY KEY(day,word));
            CREATE TABLE pending_segments(private TEXT);
            INSERT INTO pending_segments VALUES ('不能读取的原文');
            INSERT INTO daily_words VALUES ('2026-11-01','试验',1), ('2026-11-21','试验',2),
                ('2026-12-08','试验',4), ('2026-12-09','试验',8), ('2026-12-09','清风',9),
                ('2026-12-10','应排除',50);
        """)
        client.get('/api/activity/refresh', {})
        assert client.get(url)['terms'] == [] and not backup.exists()
        expect_bad(client, '/api/words/2026-02-30')
        expect_bad(client, url + '/100')
        refresh_words(client)
        initial = client.get(url)
        assert initial['terms'] == [['清风', 9], ['试验', 8]] and 'path' not in initial['meta']
        assert set(initial['meta']) == {'status', 'updated'}
        catalog = client.get(choices)
        assert not catalog['unavailable'] and catalog['missing'] == 0
        items = catalog['items']
        assert len(items) == 3 and not any(x['checked'] for x in items)
        ids = {x['name'].split(' · ')[1]: x['id'] for x in items}
        for invalid in [['../x'], ['a'*64], [ids['未选中']], [ids['样本甲']]*2]:
            try:
                client.get(choices, invalid)
            except urllib.error.HTTPError as ex:
                assert ex.code == 400, ex
            else:
                raise AssertionError("invalid filter was accepted")
        assert client.get(url) == initial
        client.get(choices, [ids['样本甲'], ids['样本乙']])
        both = client.get(url)
        assert both['terms'] == [] and both['totals'] == {'hits':17,'charKinds':4,'kinds':2}
        assert both['filterCount'] == 2 and sum(x['checked'] for x in client.get(choices)['items']) == 2
        assert '样本甲' not in json.dumps(both, ensure_ascii=False)
        client.get(choices, [ids['样本甲']])
        assert client.get(url + '/all')['terms'] == [['清风',9]]

        client.get(choices, [])
        assert client.get(url) == initial
        client.get(choices, [ids['样本甲']])
        verify_filter_recovery(client, dictionary, choices, url)
        client.get(choices, [])
        # A refresh advances the sync timestamp even when all counts match.
        refreshed = client.get(url)
        assert refreshed['terms'] == initial['terms']
        for scope, hits in [('7', 12), ('30', 14), ('all', 15)]:
            assert dict(client.get(url + '/' + scope)['terms']) == {'清风': 9, '试验': hits}
        db.executescript("""
            DELETE FROM daily_words WHERE day<'2026-12-09' OR word='清风';
            UPDATE daily_words SET hits=3 WHERE word='试验';
        """)
        assert client.get(url) == refreshed, 'GET read the extension database'
        client.get(choices, [ids['样本甲']])
        write(dictionary, 'invalid header')
        refresh_words(client)
        blocked = client.get(url)
        assert blocked['terms'] == [] and blocked['filterUnavailable']
        client.get(choices, [])
        updated = client.get(url)
        assert updated['terms'] == [['试验', 3]]
        assert client.get(url + '/all')['terms'] == [['试验', 10]]
        db.execute("UPDATE daily_words SET hits=-1")
        db.commit()
        refresh_words(client, failed=True)
        failed = client.get(url)
        assert failed['failed'] and failed['terms'] == updated['terms'] and failed['meta'] == updated['meta']
        assert db.execute('SELECT private FROM pending_segments').fetchone() == ('不能读取的原文',)
    with closing(sqlite3.connect(backup)) as db:
        assert db.execute('PRAGMA application_id').fetchone()[0] == 0x4A4C5743
        assert db.execute('PRAGMA user_version').fetchone()[0] == 1
    with closing(sqlite3.connect(state)) as db:
        assert db.execute("SELECT name FROM sqlite_schema WHERE name='daily_words'").fetchone() is None
    for text in ['不能读取的原文', '样本甲', '未收录', ids['样本甲']]:
        assert text.encode() not in backup.read_bytes()
    print('PASS separate word copy, WAL, range filtering, opt-in multi-dictionary filtering, invalid import rollback')


def make_icon_fixture(root):
    """Build an inert test binary with a known icon. Never run it."""
    files = root / '资源样本'
    files.mkdir()
    # 32x32 32-bit DIB, BGRA pixels and a zero (opaque) AND mask.
    pixels = b'\x32\x6b\xf0\xff' * 32 * 32
    bitmap = struct.pack('<IiiHHIIIIII', 40, 32, 64, 1, 32, 0, len(pixels), 0, 0, 0, 0)
    data = bitmap + pixels + b'\0' * 128
    # This test builds its own harmless Rust marker program from scratch.
    # Its icon is a standard Win32 RT_ICON / RT_GROUP_ICON resource pair.
    import ctypes as c
    from ctypes import wintypes as w
    write(files/'fixture.rs', 'fn main(){let f=std::env::current_exe().unwrap().with_file_name("unexpected-run");std::fs::write(f,"1").unwrap();}')
    output=files/"IconSample.exe"
    # Direct rustc calls otherwise miss the checkout's private linker and SDK.
    flags = os.environ.get("CARGO_ENCODED_RUSTFLAGS")
    args = flags.split("\x1f") if flags else []
    subprocess.run([ROOT/".tools/sdk/bin/rustc.exe", "--edition=2021", *args, "fixture.rs", "-o", output],
                   cwd=files,check=True,creationflags=subprocess.CREATE_NO_WINDOW,timeout=90)
    assert output.resolve()==output and output.is_relative_to(ROOT/".artifacts")
    kernel=c.WinDLL("kernel32",use_last_error=True)
    start=kernel.BeginUpdateResourceW
    start.argtypes=[w.LPCWSTR,w.BOOL]
    start.restype=w.HANDLE
    update=kernel.UpdateResourceW
    update.argtypes=[w.HANDLE,w.LPVOID,w.LPVOID,w.WORD,w.LPVOID,w.DWORD]
    end=kernel.EndUpdateResourceW
    end.argtypes=[w.HANDLE,w.BOOL]
    group=struct.pack('<HHHBBBBHHIH',0,1,1,32,32,0,0,1,32,len(data),1)
    handle=start(str(output),True)
    assert handle
    success=False
    try:
        for kind,blob in [(3,data),(14,group)]:
            assert update(handle,kind,1,0,blob,len(blob))
        success=True
    finally:
        assert end(handle,not success)
    assert output.is_file() and output.resolve().is_relative_to(ROOT / '.artifacts')
    return output


def verify_settings(client, profile, external):
    assert profile.resolve().is_relative_to(ROOT / '.artifacts')
    assert external.resolve().is_relative_to(ROOT / '.artifacts')
    wind = external / '隔离 清风'
    install = external / '模拟程序'
    config = profile / 'Config/SpaceData/Sources.json'
    write(wind / 'data/stats/2026-12.toml', month(50))
    write(wind / 'data/stats/meta.toml', 'total_chars=57\n')
    write(install / 'data/config.toml', '[stats]\nspeed_factor=2.5\n')
    write(install / 'data/schemas/test.schema.toml', '[schema]\nid="demo"\nname="外部名称"')
    source = wind / 'extension-data/daily-wordcloud/words.sqlite3'
    source.parent.mkdir(parents=True)
    with closing(sqlite3.connect(source)) as db:
        db.executescript("""
            PRAGMA journal_mode=WAL;
            CREATE TABLE daily_words(day TEXT,word TEXT,hits INTEGER,PRIMARY KEY(day,word));
            INSERT INTO daily_words VALUES('2026-12-09','外部',2);
        """)
    binary = make_icon_fixture(external)
    malformed = external / 'broken.exe'
    malformed.write_bytes(b'bad fixture')
    options = {'windInputDir': str(wind), 'windInputInstallDir': str(install),
               'appIcons': {'DRAW': str(binary), 'badexe': str(malformed), 'editor.exe': str(binary)}}
    write(config, json.dumps(options, ensure_ascii=False))

    def inventory():
        return {p: (p.stat().st_mtime_ns, hashlib.sha256(p.read_bytes()).digest())
                for p in external.rglob('*') if p.is_file()}

    before = inventory()
    client.get('/api/activity/refresh', {})
    latest = client.get('/api/activity/source/windinput')['source']
    assert latest['days'][1]['totalChars'] == 55, latest
    assert latest['displaySettings'] == {'speedFactor': 2.5, 'schemaNames': {'demo': '外部名称'}}
    assert str(external) not in json.dumps(latest, ensure_ascii=False).replace('\\\\', '\\')
    assert client.get('/api/words/' + DAY)['terms'] == [['试验', 3]]
    refresh_words(client)
    assert client.get('/api/words/' + DAY)['terms'] == [['外部', 2]]
    old = client.get('/api/icons')
    assert old['draw']['status'] == 'missing', 'ordinary refresh unexpectedly collected icons'
    client.get('/api/activity/icons', {})
    icons = client.get('/api/icons')
    assert icons['editor.exe'] == old['editor.exe'] and icons['badexe']['status'] == 'missing'
    assert icons['unmapped']['status'] == 'missing' and 'sourcePath' not in icons['draw']
    assert icons['draw']['status'] == 'ready', icons['draw']
    raw = base64.b64decode(icons['draw']['dataUri'].split(',')[1])
    assert struct.unpack('>II', raw[16:24]) == (32, 32)
    offset = raw.index(b'IDAT') + 4
    assert zlib.decompress(raw[offset:])[1:5] == b'\xf0\x6b\x32\xff'
    assert not (binary.parent / 'unexpected-run').exists()
    after = inventory()
    assert before == after, [p for p in before.keys() | after.keys() if before.get(p) != after.get(p)]
    # An active WAL has an existing shared-memory lock index. Both the source
    # database and its log must remain byte-identical during the read.
    with closing(sqlite3.connect(source)) as db:
        db.execute("UPDATE daily_words SET hits=11")
        db.commit()
        before = inventory()
        refresh_words(client)
        assert client.get('/api/words/' + DAY)['terms'] == [['外部', 11]]
        after = inventory()
        assert all(before[p] == after[p] for p in before if not p.name.endswith('-shm'))
    for bad in ('relative', str(wind / '..' / 'child'), str(external / 'missing')):
        write(config, json.dumps({'windInputDir': bad}))
        client.get('/api/activity/refresh', {})
        stale = client.get('/api/activity/source/windinput')['source']
        assert stale['status'] == 'stale' and stale['days'] == latest['days']
    write(config, json.dumps({'windInputDir': str(wind)}))
    write(wind / 'config.toml', '[stats]\nspeed_factor=1.2\n')
    client.get('/api/activity/refresh', {})
    assert client.get('/api/activity/source/windinput')['source']['displaySettings']['speedFactor'] == 1.2
    print('PASS opt-in external roots, data-only icon extraction, no file writes or program launch')


def run():
    profile = Path(tempfile.mkdtemp(prefix='web-sources-', dir=output()))
    state = profile / 'Data/SpaceData/SpaceData.db'
    wind = profile / 'Sources/WindInput'
    prepare(profile, state)
    with server(profile) as client:
        verify_ime(client, wind, state)
        verify_icons(client, profile / 'Sources')
        verify_words(client, wind, state)
    with server(profile) as client:
        assert client.get('/api/words/' + DAY)['terms'] == [['试验', 3]]
        assert client.get('/api/activity/source/windinput')['source']['days'][1]['totalChars'] == 23
        external = Path(tempfile.mkdtemp(prefix='web-input-fixture-', dir=output()))
        verify_settings(client, profile, external)


if __name__ == '__main__':
    run()
