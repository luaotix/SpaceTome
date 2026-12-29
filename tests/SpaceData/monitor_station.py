"""Exercise taskbar display and the private worker only inside a private window station."""
from pathlib import Path
import os
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pairs_station import begin, isolated, editions, worker

if len(sys.argv) == 1:
    os.environ['SPACE_TEST_APPEARANCE'] = worker(appearance=True)
    isolated(__file__, 'side')
else:
    work = begin('side')
    appearance = Path(os.environ.pop('SPACE_TEST_APPEARANCE')).resolve(strict=True)
    if editions.TARGET not in appearance.parents or not appearance.name.startswith('space_monitor_win-'):
        raise RuntimeError('Unexpected appearance test runner')
    test = 'appearance::tests::taskbar_events'
    run = subprocess.run([appearance, '--ignored', '--exact', test, '--nocapture'],
                         cwd=work, capture_output=True, timeout=20)
    print(run.stdout.decode(errors='replace'), run.stderr.decode(errors='replace'))
    run.check_returncode()
    assert b'1 passed' in run.stdout
    binary = Path(sys.argv[2]).resolve(strict=True)
    if editions.TARGET not in binary.parents or not binary.name.startswith('SpaceMonitor-'):
        raise RuntimeError('Unexpected test runner location')
    # The opt-in live_space probe uses this same Cargo runner, which no
    # longer unpacks a library at runtime. Stage its own verified build.
    editions.stage_layout(binary)
    (work / 'station-ok').touch(exist_ok=False)
    result = subprocess.run([binary, '--ignored', '--nocapture', '--exact', 'layout::tests::popup_and_overlay'],
                            cwd=work, capture_output=True, timeout=30)
    print(result.stdout.decode('utf-8', errors='replace'), result.stderr.decode('utf-8', errors='replace'))
    result.check_returncode()
    assert b'1 passed' in result.stdout
    assert b'PASS WinEvent global, owner thread, detach and reattach' in result.stdout
    print('PASS synthetic taskbar without a SpaceMonitor tray owner', work)

    # Exercise the actual installed binary names and inherited pipes with a
    # fixed synthetic delta. The worker never opens sensors on this station.
    from monitor import legacy, run_maintenance
    from server import server, temp, ROOT
    from datetime import date
    import shutil, time
    from urllib.error import HTTPError
    trial=temp()
    with server(trial): pass
    legacy(trial,date.today())
    run_maintenance(trial,'--import-monitor')
    install=work/'Kit'
    profile=install/'Profile'
    shutil.copytree(trial,profile)
    (profile/'.space-rust-daily-v1').write_bytes(b'SpaceTome / installed Rust workspace v1\n')
    for source,target in [('SpaceData.exe','SpaceData/SpaceData.exe'),
                          ('SpaceMonitor.exe','SpaceMonitor/SpaceMonitor.exe'),
                          ('e_sqlite3.dll','SpaceData/e_sqlite3.dll')]:
        dst=install/'Modules'/target
        dst.parent.mkdir(parents=True,exist_ok=True)
        shutil.copyfile((editions.BIN if source.endswith('.exe') else ROOT/'vendor/sqlite')/source,dst)
    layout=editions.layout_file(editions.BIN)
    folder=install/'Modules/SpaceMonitor'
    for part in editions.components(editions.BIN):
        shutil.copyfile(part,folder/part.name)
    editions.components(folder)
    assert editions.layout_file(folder,'SpaceMonitor.exe').name==layout.name
    mismatched=work/'mismatched'
    mismatched.mkdir()
    shutil.copyfile(editions.BIN/'SpaceMonitor.exe',mismatched/'SpaceMonitor.exe')
    name = editions.layout_name(mismatched/'SpaceMonitor.exe')
    (mismatched/name).write_bytes(b'incorrect content')
    try:
        editions.layout_file(mismatched)
    except ValueError:
        pass
    else:
        raise AssertionError('Accepted mismatched Layout DLL')
    print('PASS separate verified layout in isolated installation')
    import json, sqlite3
    from contextlib import closing
    from desktop import find, text
    with closing(sqlite3.connect(profile/'Data/SpaceData/SpaceData.db')) as data:
        data.execute("UPDATE monitor_meta SET value=? WHERE key='settings'",(json.dumps({"order":[0,13,14,15]}),))
        day=date.today().isoformat()
        row=json.dumps({"date":day,"keyPresses":28651})
        data.execute("INSERT INTO activity_days VALUES('keystats',?,1,?,?)",(day,row,row))
        data.commit()
    stats=profile/'Sources/WindInput/data/stats'
    stats.mkdir(parents=True)
    def write_month(n, atomic=False):
        (stats/'meta.toml').write_text(f'total_chars={n}\n', encoding='utf8')
        report = stats/(day[:7]+'.toml')
        target = stats/'writing.tmp' if atomic else report
        target.write_text(
            f"version=1\n[days.{day}]\nchinese={n-3}\nenglish=1\npunct=1\nother=1\n"
            f"hours={[n]+[0]*23}\ncommit_count=10\n", encoding='utf8')
        if atomic:
            target.replace(report)
    write_month(8632)
    os.environ['SPACE_TEST_MONITOR']='synthetic'
    with server(profile,installed=True) as c:
        pid=c.get('/health')['pid']
        try:
            c.get('/',raw=True)
            raise AssertionError('missing site should return 503')
        except HTTPError as e:
            assert e.code==503
        for _ in range(100):
            state=c.get('/api/activity/monitor?since=1')
            if state['status']['running']: break
            time.sleep(.1)
        assert state['status']['running'] and state['status']['pid']!=pid and state['revision']==2,state['status']
        day=date.today().isoformat()
        apps=c.get('/api/activity/monitor/apps?start='+day+'&end='+day)
        assert apps['local'] and len(apps['items']) in (1,2)
        assert sum(x['up'] for x in apps['items'])==7 and sum(x['down'] for x in apps['items'])==13
        assert all(x['name']=='Sample' and not x['relay'] for x in apps['items'])
        print('PASS application totals through the worker, journal and local API')
        def wait_reading(expected, attempts=160):
            for _ in range(attempts):
                handle=find("SpaceMonitor.Readings",None)
                if handle and text(handle)==expected:
                    return
                time.sleep(.1)
            raise AssertionError((expected,text(handle) if handle else None))
        wait_reading("28,651 8,632 D47")
        # The first change should redraw before the next 3s idle heartbeat.
        # A second save in the same burst is intentionally rate-limited.
        started = time.monotonic()
        write_month(10001)
        wait_reading("28,651 10,001 D47", 25)
        print(f'PASS first file update in {time.monotonic()-started:.2f}s')
        started = time.monotonic()
        write_month(10321, atomic=True)
        wait_reading("28,651 10,321 D47", 130)
        elapsed = time.monotonic() - started
        assert 7 < elapsed < 13, elapsed
        print(f'PASS coalesced replacement in {elapsed:.2f}s')
        print("PASS three activity readings through the private pipe without Jilu open")
        site=install/'Modules/Jilu'
        site.mkdir()
        for page in [b'first',b'second']:
            (site/'index.html').write_bytes(page)
            assert c.get('/',raw=True)==page and c.get('/health')['pid']==pid
        print('PASS SpaceMonitor private child, SpaceData commit without web and independent Jilu refresh')
