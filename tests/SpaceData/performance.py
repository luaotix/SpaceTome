"""Run from Rust after a Release build: python -B tests/SpaceData/performance.py

Only synthetic databases under .artifacts. The local comparison uses the same
Python SQLite runtime and decodes both projections to equivalent objects. It
does not time AHK or a legacy HTTP server. The Rust HTTP service is timed independently.
"""
import argparse
import ctypes
import json
import math
import re
import sqlite3
import statistics
import time
from contextlib import closing, contextmanager
from datetime import date, timedelta
from http.client import HTTPConnection
from urllib.parse import urlencode, urlsplit

from maintenance import open_readonly, run_maintenance
from server import ROOT, server, temp

FIXTURES = ROOT / 'tests/SpaceData/fixtures'
HOST = ROOT / 'apps/space-data'
BEGIN, END = date(2023, 1, 1), date(2025, 12, 31)
DAYS = (END - BEGIN).days + 1
NAMES = ('Writer.exe', 'writer.exe')
STAMP = '2025-12-31T23:59:59+08:00'
WARMUPS = 3


def read(path):
    return path.read_text(encoding='utf-8-sig')


def queries():
    # Freeze the v3 baseline, but always measure the SQL used by the current service.
    def current_sql(file, prefix):
        match = re.search(r'"(' + re.escape(prefix) + r'[^"]+)"', read(HOST / file))
        if not match:
            raise ValueError(f'Review benchmark against changed {file}: {prefix}')
        return re.sub(r'\?\d+', '?', match[1])

    return (read(FIXTURES / 'v3-keyboard-app.sql'),
            read(FIXTURES / 'v3-last-success.sql'),
            current_sql('queries.rs', "SELECT day,json_type(body,'$.appStats')"),
            current_sql('queries.rs', 'SELECT day,app,metrics FROM application_days'),
            current_sql('db.rs', 'SELECT revision FROM source_revisions'),
            current_sql('facts.rs', 'SELECT snapshot_json FROM source_state'))


def encoded(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':'))


def fixture(path):
    """Create v3 from original DDL, collecting independent expected projections."""
    expected, entries = [], 0
    with closing(sqlite3.connect(path)) as conn, conn:
        conn.executescript(read(FIXTURES / 'v3-schema.sql'))
        conn.execute("INSERT INTO source_state VALUES('keystats',?)", (encoded({'lastSuccessAt': STAMP}),))
        for i in range(DAYS):
            day = (BEGIN + timedelta(days=i)).isoformat()
            row, answer = {'date': day}, {'date': day}
            # No field, explicit null, empty map, other apps only, exact zero,
            # two spellings together, and either spelling alone.
            mode = i % 23
            if mode == 1:
                row['appStats'] = answer['appStats'] = None
            elif mode >= 2:
                apps = row['appStats'] = {}
                answer['appStats'] = {}
                names = [f'App{j:02d}.exe' for j in range(32)] if mode != 2 else []
                if mode >= 4:
                    names.extend(NAMES if mode == 5 else [NAMES[i % 2]])
                for j, name in enumerate(names):
                    keys = {chr(65 + k): 0 if mode == 4 and name in NAMES else
                            (i * 7 + j * 3 + k) % 43 for k in range(26)}
                    metrics = {'KeyPresses': sum(keys.values()), 'KeyPressCounts': keys,
                               'PhysicalKeyCounts': keys, 'LeftClicks': (i + j) % 11}
                    apps[name] = metrics
                    if name in NAMES:
                        answer['appStats'][name] = metrics
                entries += len(apps)
                row['keyPresses'] = sum(app['KeyPresses'] for app in apps.values())
                row['leftClicks'] = sum(app['LeftClicks'] for app in apps.values())
            home = dict(row)
            if isinstance(row.get('appStats'), dict):
                home['appStats'] = {name: {k: v for k, v in values.items() if isinstance(v, int)}
                                    for name, values in row['appStats'].items()}
            conn.execute("INSERT INTO source_days VALUES('keystats',?,?,'synthetic',?,?)",
                         (day, encoded({'date': day}), encoded(row), encoded(home)))
            expected.append(answer)
    return expected, entries


def compare(legacy, current, statements, dates):
    old, stamp, calendar, metrics, revision, metadata = statements

    def v3():
        legacy.execute('BEGIN')
        raw = legacy.execute(old, (*NAMES, *dates)).fetchone()[0]
        updated = legacy.execute(stamp).fetchone()[0]
        legacy.commit()
        return {'projection': 'app', 'days': json.loads(raw), 'lastSuccessAt': json.loads(updated)}

    def v4():
        current.execute('BEGIN')
        days, chosen = [], {}
        for day, kind in current.execute(calendar, dates):
            row = {'date': day}
            if kind == 'object':
                chosen[day] = row['appStats'] = {}
            elif kind == 'null':
                row['appStats'] = None
            days.append(row)
        for day, name, data in current.execute(metrics, (encoded(NAMES), *dates)):
            chosen[day][name] = json.loads(data)
        rev = current.execute(revision, ('keystats',)).fetchone()[0]
        meta = json.loads(current.execute(metadata, ('keystats',)).fetchone()[0])
        current.commit()
        return {'projection': 'app', 'days': days, 'lastSuccessAt': meta['lastSuccessAt'], 'revision': rev}

    return v3, v4


@contextmanager
def process_clock(pid):
    """Read user + kernel time of the PID already checked by server()."""
    api = ctypes.WinDLL('kernel32', use_last_error=True)
    api.OpenProcess.restype = ctypes.c_void_p
    handle = ctypes.c_void_p(api.OpenProcess(0x1000, False, pid))
    if not handle.value:
        raise ctypes.WinError(ctypes.get_last_error())

    def cpu_ns():
        times = [ctypes.c_ulonglong() for _ in range(4)]
        if not api.GetProcessTimes(handle, *(ctypes.byref(t) for t in times)):
            raise ctypes.WinError(ctypes.get_last_error())
        return (times[2].value + times[3].value) * 100

    try:
        yield cpu_ns
    finally:
        api.CloseHandle(handle)


@contextmanager
def keep_alive(client):
    # New TCP connections can dominate a loopback benchmark. Reuse just the
    # PID-checked server's HTTP/1.1 connection, as a browser would normally do.
    url = urlsplit(client.url)
    with closing(HTTPConnection(url.hostname, url.port, timeout=12)) as connection:
        def get(path, raw=False):
            connection.request('GET', path, headers={'Origin': client.url})
            with connection.getresponse() as response:
                if response.status != 200:
                    raise RuntimeError('Unexpected HTTP status ' + str(response.status))
                return response.read() if raw else json.load(response)
        yield get


def latency(samples):
    return {'median_ms': round(statistics.median(samples), 4),
            'p95_ms': round(sorted(samples)[math.ceil(len(samples) * .95) - 1], 4)}


def timings(fn, samples, clock):
    # A separate batch reduces the effect of ~15.6 ms Windows CPU time ticks
    # on submillisecond queries. HTTP CPU excludes the harness and JSON client.
    start = clock()
    count = 0
    while True:
        fn()
        count += 1
        elapsed = clock() - start
        if (elapsed >= 250_000_000 and count >= 5) or count >= 10000:
            break
    return {**latency(samples), 'cpu_mean_ms': round(elapsed / 1e6 / count, 4), 'cpu_queries': count}


def profile_range(length, expected, local, get, server_clock, repeat):
    dates = (expected[-length]['date'], expected[-1]['date'])
    route = '/api/activity/keyboard/app/{}/{}?'.format(*dates)
    path = route + urlencode({'app': NAMES}, doseq=True)
    answer = {'projection': 'app', 'days': expected[-length:], 'lastSuccessAt': STAMP}
    revised = dict(answer, revision=1)
    calls = (*local(dates), lambda: get(path))
    labels = ('v3_sql', 'v4_sql', 'v4_http')
    samples = {name: [] for name in labels}
    for i in range(WARMUPS + repeat):
        for index in ((0, 1, 2) if i % 2 else (1, 0, 2)):
            before = time.perf_counter_ns()
            result = calls[index]()
            duration = (time.perf_counter_ns() - before) / 1e6
            if result != (answer if index == 0 else revised):
                raise AssertionError(f'{labels[index]} disagrees with fixture at {length} days')
            del result
            if i >= WARMUPS:
                samples[labels[index]].append(duration)
    if get(route + urlencode({'app': (*NAMES, NAMES[0], 'missing.exe')}, doseq=True)) != revised:
        raise AssertionError('Duplicate or absent application changed projection')
    output = {name: timings(fn, samples[name], server_clock if name == 'v4_http' else time.process_time_ns)
              for name, fn in zip(labels, calls)}
    output['http_bytes'] = len(get(path, raw=True))
    output['sql_median_speedup'] = round(output['v3_sql']['median_ms'] / output['v4_sql']['median_ms'], 2)
    return output, samples


def explain(conn, sql, *params):
    return [row[3] for row in conn.execute('EXPLAIN QUERY PLAN ' + sql, params)]


def main(repeat):
    statements = queries()
    directory = temp()
    source, profile = directory / 'legacy', directory / 'profile'
    source.mkdir()
    before = source / 'v3.db'
    after = profile / 'Data/SpaceData/SpaceData.db'
    expected, entries = fixture(before)
    run_maintenance(profile, '--import-v3', source)
    report = {'days': DAYS, 'application_days': entries, 'aliases': len(NAMES),
              'v3_bytes': before.stat().st_size, 'v4_bytes': after.stat().st_size,
              'sqlite_local': sqlite3.sqlite_version, 'warmups': WARMUPS, 'repeat': repeat,
              'summary': {}, 'samples_ms': {}}
    with server(profile) as client, open_readonly(before) as legacy, open_readonly(after) as current:
        health = client.get('/health')
        report['sqlite_host'] = health['sqlite']
        for connection in (legacy, current):
            connection.executescript('PRAGMA query_only=ON; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-8192;')
        if current.execute('SELECT count(*) FROM application_days').fetchone()[0] != entries:
            raise AssertionError('Application-day count changed after migration')
        dates = (BEGIN.isoformat(), END.isoformat())
        report['plans'] = {
            'v3': explain(legacy, statements[0], *NAMES, *dates),
            'v4_calendar': explain(current, statements[2], *dates),
            'v4_app': explain(current, statements[3], encoded(NAMES), *dates)}
        with process_clock(health['pid']) as server_clock, keep_alive(client) as get:
            baseline = []
            for i in range(repeat + WARMUPS):
                start = time.perf_counter_ns()
                response = get('/health')
                elapsed = time.perf_counter_ns() - start
                if response != health:
                    raise AssertionError('Isolated server identity changed')
                if i >= WARMUPS:
                    baseline.append(elapsed / 1e6)
            report['health_http'] = latency(baseline)
            report['connection'] = 'HTTP/1.1 keep-alive'
            print(json.dumps(report), flush=True)
            for length in (1, 30, 365, DAYS):
                summary, samples = profile_range(length, expected,
                    lambda span: compare(legacy, current, statements, span), get, server_clock, repeat)
                report['summary'][length] = summary
                report['samples_ms'][length] = samples
                print(length, json.dumps(summary), flush=True)
    output = directory / 'performance.json'
    output.write_text(json.dumps(report, indent=2), encoding='utf-8')
    print('Verified projections and saved measurements to', output)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repeat', type=int, default=31)
    args = parser.parse_args()
    if args.repeat < 20:
        parser.error('Use at least 20 repetitions to report p95')
    main(args.repeat)
