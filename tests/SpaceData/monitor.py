"""Only synthetic traffic, public daily counters and an isolated SpaceData.exe."""
from datetime import date, timedelta, datetime
from contextlib import closing
import json
import sqlite3
import subprocess
from uuid import uuid4
from urllib.error import HTTPError

from maintenance import run_maintenance, open_readonly, assert_tables_match
from navigation import pipe
from server import ROOT, simulation as server, temp

API = '/api/activity/monitor'


def legacy(p, day):
    base = p / 'Sources/SideMonitor'
    (base / 'Import').mkdir(parents=True)
    sample = []
    for n in range(1170):
        if n > 90 and n % 11 == 0:
            continue
        d = day - timedelta(days=n)
        up, down = (n * 134561 + 98523) % 3456123, (n * 3571231 + 3958124) % 29485216
        if n % 13 == 1:
            down *= 7
        if n == 5:
            up, down = 0, 0
        sample.append((d.isoformat(), up, down))
    lines = [f'lines: "{len(sample)}"'] + [f'{d.replace("-", "/")} {u}/{v}' for d, u, v in sample]
    (base / 'Import/history_traffic.dat').write_text('\n'.join(lines), encoding='ascii')
    with closing(sqlite3.connect(base / 'traffic.sqlite3')) as c:
        c.executescript('''
        CREATE TABLE meta(k TEXT PRIMARY KEY, v TEXT);
        CREATE TABLE baseline(day TEXT PRIMARY KEY, up INTEGER, down INTEGER);
        CREATE TABLE daily(day TEXT PRIMARY KEY, up INTEGER, down INTEGER);
        ''')
        c.executemany('INSERT INTO baseline VALUES(?,?,?)', [(d, u * 1024, v * 1024) for d, u, v in sample])
        c.execute('INSERT INTO daily VALUES(?,?,?)', (day.isoformat(), 35000, 70000))
        c.executemany('INSERT INTO meta VALUES(?,?)', [('settings', '{"size":12}'),
                     ('import', day.isoformat() + 'T00:05:00+08:00')])
        c.commit()
    return sample


def hours(path, d):
    with closing(sqlite3.connect(path)) as c:
        c.execute("UPDATE monitor_meta SET value='2' WHERE key='revision'")
        c.execute("INSERT INTO monitor_meta VALUES('updated',?)", (datetime.now().astimezone().isoformat(),))
        for h in range(6, 22):
            up = (h * 13 % 97 + 7) * 1024**2
            down = (h * 419 % 872 + 38) * 1024**2
            ms = 1200000 if h == 6 else 3600000
            c.execute('INSERT INTO monitor_hours VALUES(?,?,?,?,?,?,2)', (d, h, up, down, ms, ms))
            c.execute('INSERT INTO monitor_app_coverage VALUES(?,?,?)', (d, h, ms))
            for i, name in enumerate(['流光浏览器', '云笔记', '邮件客户端', '资料同步', '音乐播放器', '游戏中心', '示例代理']):
                c.execute('INSERT INTO monitor_apps VALUES(?,?,?,?,?,?,?)',
                          (d, h, f'{i + 1:016X}', name, int(i == 6), up * (i + 1) // 17,
                           down if i == 6 else down * (9 - i) // 19))
            for kind, avg, peak in [('upload', up * 1000 / ms, 1973562), ('download', down * 1000 / ms, 9812012),
                                    ('cpu', 15 + h % 8 * 3, 77), ('memory', 30 + h, 58),
                                    ('gpu', h * 3, 84), ('used', (15 + h % 6) * 1024**3, 27 * 1024**3),
                                    ('gpuTemp', 37 + h % 6 * 3, 63), ('diskTemp', 32 + h % 5, 39)]:
                c.execute('INSERT INTO monitor_metrics VALUES(?,?,?,?,?,?)', (d, h, kind, ms, avg * ms, peak))
        c.commit()


def test():
    p = temp()
    day = date.today()
    d = day.isoformat()
    path = p / 'Data/SpaceData/SpaceData.db'
    with server(p) as client:
        assert client.get(API)['days'] == []
        counts = [0] * 7 + [125, 834, 536, 1827, 310, 92, 231, 878, 983, 625, 555, 3, 1287, 561, 83] + [0] * 2
        keys = {'D': sum(counts)}
        fixture = dict(session=uuid4().hex, sequence=1, day=d, keys=keys, physical=keys, hourKeys=counts,
                       apps={'test': dict(keys=keys, physical=keys)})
        assert pipe(client, json.dumps(fixture).encode()) == bytes([1])
        for i in range(1, 62):
            n = (i * 713) % 8500 + 6
            keys = {'D': n}
            batch = dict(session=fixture['session'], sequence=i + 1, day=(day - timedelta(days=i)).isoformat(),
                         keys=keys, physical=keys, hourKeys=[n] + [0] * 23,
                         apps={'test': dict(keys=keys, physical=keys)})
            assert pipe(client, json.dumps(batch).encode()) == bytes([1])
    sample = legacy(p, day)
    run_maintenance(p, '--import-monitor')
    run_maintenance(p, '--import-monitor')
    with open_readonly(path) as db:
        result = db.execute('SELECT sum(up),sum(down),count(*) FROM monitor_days').fetchone()
        assert result == (sum(r[1] for r in sample) * 1024 + 35000,
                          sum(r[2] for r in sample) * 1024 + 70000, len(sample))
    hours(path, d)
    run_maintenance(p, '--verify')
    run_maintenance(p, '--backup')
    copy = temp()
    run_maintenance(copy, '--restore', next((p / 'Backups').iterdir()))
    with open_readonly(path) as a, open_readonly(copy / 'Data/SpaceData/SpaceData.db') as b:
        assert_tables_match(a, b)
    with server(copy) as client:
        result = client.get(API)
        assert result['history']['count'] == len(sample) and result['revision'] == 2
        assert result['keys']['hours'] == counts and not result['status']['running']
        try:
            client.get(API + '/settings', {})
            raise AssertionError('browser still controls native settings')
        except HTTPError as error:
            assert error.code == 404
        assert len(client.get(API + '?since=1')['days']) == 1
        assert client.get(API + '?since=2')['days'] == []
        assert client.get(API + '?since=100')['days'] == result['days']
        assert client.get(API + '?device=' + '1' * 32) == {'local': False}
        assert all(h is None for h in client.get(API + '?day=' + sample[1][0])['hours'])
        assert result['hours'][10]['metrics']['gpuTemp']['avg'] == 49
        app_url = API + '/apps?start=' + d + '&end=' + d
        apps = client.get(app_url)
        assert len(apps['items']) == 16 * 7 and len(apps['coverage']) == 16
        assert apps['first'] == d and apps['items'][0]['bucket'] == '06'
        annual = client.get(API + '/apps?bucket=month&start=' + d[:4] + '-01-01&end=' + d[:4] + '-12-31')
        assert annual['coverage'] == [[d[:7], sum(ms for _, ms in apps['coverage'])]]
        assert len(annual['items']) == 7 and all(x['bucket'] == d[:7] for x in annual['items'])
        for row in annual['items']:
            hours_for_app = [x for x in apps['items'] if x['id'] == row['id']]
            assert all(row[k] == sum(x[k] for x in hours_for_app) for k in ('up', 'down'))
        assert not apps['items'][0]['relay'] and apps['items'][6]['relay']
        assert client.get(app_url + '&device=' + '1'*32) == {'local':False}
        assert client.get(API + '/apps?start=2024-01-01&end=2024-12-31')['coverage'] == []
        for invalid in ['bucket=unknown&start=2026-01-01&end=2026-01-02','start=2026-02-30&end=2026-03-01','start=2024-01-01&end=2025-01-01','start=2025-01-01&end=2024-12-31']:
            try:
                client.get(API + '/apps?' + invalid)
                raise AssertionError('invalid period')
            except HTTPError as error:
                assert error.code == 400
        matches = client.get(API + '/compare')
        assert len(matches) == 61 and all(row['date'] < d for row in matches)
        assert matches[-1]['keys'] == 719 and matches[-1]['chars'] is None
        assert client.get(API + '/compare?device=' + '1' * 32) == []
        assert 'cpuTemp' not in result['hours'][10]['metrics']
        try:
            client.get(API + '?day=2025-02-31')
            raise AssertionError('accepted invalid date')
        except HTTPError as error:
            assert error.code == 400
        print('PASS monitor import, backup, restore, cursor, device and hourly counts', flush=True)
        subprocess.run(['node', 'tests/monitor.mjs', str(copy)], cwd=ROOT / 'web', check=True, timeout=130)


if __name__ == '__main__':
    test()
