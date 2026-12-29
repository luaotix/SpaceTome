"""Exercise a configured, installed Stats server with a synthetic extension only."""
from contextlib import closing
import json
from pathlib import Path
import shutil
import sqlite3
import tempfile
import time
import venv

from server import output, BIN, ROOT, server, editions
from sources import refresh_words


PROCESSOR = """
from pathlib import Path
import sqlite3, sys, time
assert Path.cwd() == Path(__file__).resolve().parent and sys.argv[1:] == ['process']
with open('calls', 'a') as f:
    f.write('1')
if Path('fail').exists():
    sys.exit(1)
if Path('noop').exists():
    sys.exit(0)
db=sqlite3.connect('../../extension-data/daily-wordcloud/words.sqlite3')
cutoff,=db.execute('SELECT max(generation) FROM pending_segments').fetchone()
Path('ready').touch()
for _ in range(100):
    if not Path('pause').exists():
        break
    time.sleep(.03)
with db:
    db.execute('''INSERT INTO daily_words SELECT day,'合成',sum(hits) FROM pending_segments
                  WHERE generation<=? GROUP BY day
                  ON CONFLICT(day,word) DO UPDATE SET hits=hits+excluded.hits''',(cutoff,))
    db.execute('DELETE FROM pending_segments WHERE generation<=?',(cutoff,))
db.close()
"""


def stage(folder):
    assert folder.resolve().is_relative_to(ROOT / '.artifacts')
    profile = folder / 'Profile'
    binary = folder / 'Modules/SpaceData'
    binary.mkdir(parents=True)
    (folder / 'Modules/Jilu').mkdir()
    shutil.copyfile(BIN / 'SpaceData.exe', binary / 'SpaceData.exe')
    shutil.copyfile(ROOT / 'vendor/sqlite/e_sqlite3.dll', binary / 'e_sqlite3.dll')
    shutil.copyfile(editions.WEB / 'index.html', folder / 'Modules/Jilu/index.html')
    with server(profile):
        pass
    (profile / '.space-rust-daily-v1').write_bytes(b'SpaceTome / installed Rust workspace v1\n')
    wind = folder / '合成 清风'
    config = profile / 'Config/SpaceData/Sources.json'
    config.parent.mkdir(parents=True, exist_ok=True)
    config.write_text(json.dumps({'windInputDir': str(wind)}), encoding='utf8')
    source = wind / 'extension-data/daily-wordcloud/words.sqlite3'
    source.parent.mkdir(parents=True)
    ext = wind / 'extensions/daily-wordcloud'
    return profile, source, ext


def run():
    with tempfile.TemporaryDirectory(dir=output(), prefix='words-') as name:
        profile, source, ext = stage(Path(name))
        venv.EnvBuilder(with_pip=False, symlinks=False).create(ext)
        (ext/'runtime').mkdir()
        shutil.copyfile(ext/'Scripts/python.exe', ext/'runtime/python.exe')
        (ext/'main.py').write_text(PROCESSOR, encoding='utf8')
        (ext/'extension.toml').write_text('exe="runtime/python.exe"\nargs=["main.py"]\n')
        with closing(sqlite3.connect(source)) as db:
            db.executescript("""
                PRAGMA journal_mode=WAL;
                CREATE TABLE daily_words(day TEXT,word TEXT,hits INTEGER,PRIMARY KEY(day,word));
                INSERT INTO daily_words VALUES('2026-12-12','合成',1);
                CREATE TABLE pending_segments(generation INTEGER,day TEXT,segment TEXT,hits INTEGER);
                INSERT INTO pending_segments VALUES(5,'2026-12-12','原句样本',2),
                    (5,'2026-12-13','原句样本',3),(5,'2026-12-14','原句样本',4);
            """)
            calls = ext/'calls'
            with server(profile) as client:
                refresh_words(client)
                assert not calls.exists(), 'a trial started the extension'
            with server(profile, installed=True) as client:
                url = '/api/words/2026-12-'
                client.get('/api/activity/refresh', {})
                assert client.get(url+'13')['terms'] == [] and not calls.exists()
                for error in ('fail', 'noop'):
                    (ext/error).touch()
                    refresh_words(client, failed=True)
                    assert client.get(url+'13')['segmentationFailed']
                    assert client.get(url+'12')['terms'] == [['合成',1]]
                    (ext/error).unlink()
                (ext/'pause').touch()
                client.get('/api/words/refresh', {})
                for _ in range(100):
                    if (ext/'ready').exists():
                        break
                    time.sleep(.03)
                assert (ext/'ready').exists() and client.get(url+'14')['collecting']
                client.get('/api/words/refresh', {})
                with db:
                    db.execute("INSERT INTO pending_segments VALUES(6,'2026-12-14','后续样本',2)")
                (ext/'pause').unlink()
                for _ in range(100):
                    if not client.get('/api/words/status')['collecting']:
                        break
                    time.sleep(.04)
                assert [client.get(url+str(i))['terms'] for i in (12,13,14)] == [
                    [['合成',3]], [['合成',3]], [['合成',4]]]
                assert calls.read_text() == '111'
                refresh_words(client)
                refresh_words(client)
                assert client.get(url+'14')['terms'] == [['合成',6]]
                assert calls.read_text() == '1111' and not db.execute('SELECT 1 FROM pending_segments').fetchone()
                assert '原句样本'.encode() not in (profile/'Data/SpaceData/WindInput/SpaceData.Words.db').read_bytes()
    print('PASS installed word processing, three dates, retry, in-flight input, no double count, no trial execution')


if __name__ == '__main__':
    run()
