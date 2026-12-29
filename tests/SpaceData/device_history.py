"""Check long-range device projections against the original v3 reference.

Both profiles are synthetic. This exercises a real first-use snapshot with
missing, null and empty legacy app maps, and a current contribution outside
the old range. Report HTTP timings separately from JavaScript scoring tests.
"""
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter
from urllib.parse import urlencode
import json

from devices import op, simulate, emit, merge, MAIN
from maintenance import run_maintenance
from performance import fixture, NAMES, DAYS, keep_alive
from server import output, ROOT, simulation as server


def measure(client, path, count=3):
    samples = []
    with keep_alive(client) as get:
        for run in range(count+1):
            tick = perf_counter()
            payload = get(path, raw=True)
            elapsed = (perf_counter()-tick)*1000
            if run:
                samples.append(elapsed)
    return round(median(samples), 2), json.loads(payload)


def check_apps(client, expected, label, device=''):
    results = {}
    for n in (1, 30, 365, DAYS):
        path = '/api/activity/keyboard/app/{}/{}?'.format(expected[-n]['date'], expected[-1]['date'])
        path += urlencode({'app': (*NAMES, NAMES[0], 'missing.exe')}, doseq=True)
        if device:
            path += '&device='+device
        ms, data = measure(client, path)
        assert data['projection'] == 'app'
        if data['days'] != expected[-n:]:
            mismatches = [(old['date'], list(old), list(new)) for old,new in
                          zip(expected[-n:],data['days']) if old != new]
            raise AssertionError((label, n, len(data['days']), 'app projection changed', mismatches[:3]))
        results[n] = ms
    print(label, 'app HTTP median milliseconds', results, flush=True)


def check_days(client, anchor, count):
    elapsed, info = measure(client, '/api/activity/devices')
    assert not info['unavailable'] and not info['pending']
    assert len(info['days']) == count, len(info['days'])
    for day, groups in info['days'].items():
        if day < '2026-01-01':
            assert list(groups['keystats']['parts']) == [anchor], ('unexpected source',day)
    print('source panel', count, 'days HTTP median milliseconds', elapsed, flush=True)


def run():
    with TemporaryDirectory(dir=output(), prefix='device-history-') as t:
        root = Path(t)
        source, host, peer = root/'source', root/'run-host', root/'run-peer'
        source.mkdir()
        expected, apps = fixture(source/'v3.db')
        run_maintenance(host, '--import-v3', source)
        print('Synthetic history', DAYS, 'days', apps, 'application-days', flush=True)
        origin = op(host, 'init-host')
        anchor = next(d['id'] for d in origin['devices'] if d['origin'] == 'history')
        with server(host) as client:
            check_days(client, anchor, DAYS)
            check_apps(client, expected, 'native')
        op(host, 'seed', peer)
        op(peer, 'activate')
        with server(peer) as client:
            check_days(client, anchor, DAYS)
            check_apps(client, expected, 'peer')
            simulate(peer, ['2026-01-01'])
        package, summary = emit(peer, root)
        assert summary['keys'] == 3 and summary['days'] == ['2026-01-01'], summary
        report = merge(host, package)
        assert report['keys'] == 3
        with server(host) as client:
            check_days(client, anchor, DAYS+1)
            check_apps(client, expected, 'combined')
            check_apps(client, expected, 'history', anchor)
        for p in [host, peer]:
            op(p, 'verify')
        print('Long-range device projection passed, host / second desktop database bytes',
              (host/MAIN).stat().st_size, (peer/MAIN).stat().st_size, flush=True)


if __name__ == '__main__':
    run()
