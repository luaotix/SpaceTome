"""Replay synthetic physical gestures against the Rust host and both web heatmaps."""
from contextlib import closing
import json
import sqlite3
import struct
import subprocess
import time
from uuid import uuid4

from fixtures.navigation_cases import cases
from server import BIN, ROOT, simulation as server, temp, fixture_host


def equal(actual, expected, where):
    if actual != expected:
        raise AssertionError(f"{where}\n  expected {expected!r}\n  received {actual!r}")

def pipe(c,payload,cut=False,ignore_ack=False):
    cmd=[fixture_host(),c.profile]
    if not ignore_ack:
        return subprocess.check_output(cmd+['--cut' if cut else '--submit'],input=payload,
            creationflags=subprocess.CREATE_NO_WINDOW,timeout=15)
    with subprocess.Popen(cmd+['--unread'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                          creationflags=subprocess.CREATE_NO_WINDOW) as proc:
        try:
            proc.stdin.write(payload+b'\n')
            proc.stdin.flush()
            until=time.monotonic()+4
            expected=json.loads(payload)['day']
            while time.monotonic()<until:
                if any(row["date"]==expected for row in c.get("/api/stats")["days"]):return
                if proc.poll() is not None:break
                time.sleep(.02)
            raise AssertionError("unacknowledged batch was not committed")
        finally:
            proc.stdin.close()
            assert proc.wait(timeout=5)==0

def reject_foreign(c, payload):
    address=r'\\.\pipe\SpaceInput.v1.'+c.get('/health')['profile']
    with open(address,'r+b',buffering=0) as channel:
        try:
            channel.write(struct.pack('<I',len(payload))+payload)
            assert channel.read(1)!=b'\1'
        except OSError as e:
            if e.winerror not in {109,232,233} and not isinstance(e,BrokenPipeError):raise
    assert not c.get('/api/stats')['days']

def replay(p,matrix):
    data=json.dumps([dict(keys=t.keys,word=t.mode=='word',date=t.day) for t in matrix]).encode()
    out=json.loads(subprocess.check_output([fixture_host(),p],input=data,creationflags=subprocess.CREATE_NO_WINDOW,timeout=60))
    decisions=out['decisions']
    equal(len(decisions),80,'actions')
    for t,d in zip(matrix,decisions):
        equal((d['handled'],d['action'],d['output'],d['side'],d['binding']),
              (True,t.action,t.chord,1 if t.side=='L' else 2,'+'.join(t.keys[1:])),t.label)
    return [b.encode() for b in out['batches']]

def verify_v4_indexes(profile, case, actions):
    database = profile / 'Data/SpaceData/SpaceData.db'
    url = f'/api/activity/keyboard/app/{case.day}/{case.day}?app=navigation-test'
    def schema():
        with closing(sqlite3.connect(database)) as db:
            assert db.execute('PRAGMA user_version').fetchone() == (4,)
            return (db.execute('PRAGMA schema_version').fetchone(),
                    db.execute('SELECT * FROM action_totals ORDER BY action_id').fetchall(),
                    dict(db.execute("SELECT name, tbl_name FROM sqlite_schema WHERE type='index'")))
    _, totals, indexes = schema()
    assert totals and indexes['keyboard_maps'] == 'activity_days' and indexes['space_changes'] == 'space_versions'
    for missing in [('keyboard_maps',), ('space_changes',), ('keyboard_maps', 'space_changes'),
                    ('action_totals',), ('action_totals', 'keyboard_maps', 'space_changes'), ()]:
        with closing(sqlite3.connect(database)) as db:
            for name in missing:
                if name == 'action_totals':
                    db.executescript('''
                        DROP TRIGGER action_insert;
                        DROP TRIGGER action_update;
                        DROP TRIGGER action_delete;
                        DROP TABLE action_totals;
                    ''')
                else:
                    db.execute('DROP INDEX ' + name)
            version = db.execute('PRAGMA schema_version').fetchone()
        with server(profile) as c:
            row = c.get(url)['days'][0]
            equal(row['appStats']['navigation-test']['PhysicalKeyCounts'], dict.fromkeys(case.keys, 1), 'v4 keyboard')
            equal(c.get('/api/stats')['actions'], actions, 'v4 actions')
        current, after, restored = schema()
        equal(restored, indexes, 'v4 indexes')
        equal(after, totals, 'v4 totals')
        if not missing:
            equal(current, version, 'healthy v4 schema must not be rebuilt')
    print('PASS v4 startup repairs missing indexes independently, backfills absent totals and preserves existing totals')


def main():
    p=temp()
    matrix=cases()
    with server(p) as c:
        batches=replay(p,matrix)
        assert len(batches)==80
        assert b'html' in c.get('/',raw=True)
        snap=c.get('/api/activity')
        sources=snap['sources']
        compact=c.get('/api/activity/source/keystats')['source']
        assert not c.get('/api/activity/source/keystats?since='+str(compact['revision']))['source']['days']
        assert len(sources['space']['days'])==len(compact['days'])==len(sources['keystats']['days'])==80
        delta=c.get('/api/activity/refresh?space=80&writing=1',{})
        assert 'writing' not in delta['sources'] and len(delta['sources']['space']['days'])==1
        assert delta['sources']['space']['actions']==sources['space']['actions']
        caps=[]
        for t,d,s,a in zip(matrix,sources['keystats']['days'],compact['days'],sources['space']['days']):
            keys=dict.fromkeys(t.keys,1)
            equal((d['date'],a['date'],s['date']),(t.day,)*3,t.label)
            equal(a['actions'],[dict(id=t.action,left=int(t.side=='L'),right=int(t.side=='R'))],t.label)
            equal(a['triggerLetters'],{k:1 for k in t.keys if len(k)==1 and k.isalpha()},t.label)
            for field,val in dict(keyPressCounts=keys,physicalKeyCounts=keys,keyPresses=len(keys),
                       repeatKeyDowns=0,injectedKeyDowns=t.chord.count('+')+1,directVersion=1).items():
                equal(d[field],val,t.label+' '+field)
            assert d['hourlyKeyPresses'][23]==len(keys)
            row=c.get('/api/activity/keyboard/app/'+t.day+'/'+t.day+'?app=navigation-test')['days'][0]
            equal(row['appStats']['navigation-test']['PhysicalKeyCounts'],keys,t.label)
            caps.append(dict(id=t.label,actions=a,detail=d,summary=s,physicalKeys=t.keys))
        bundle=p/'caps.json'
        bundle.write_text(json.dumps(caps))
        subprocess.run(['node',ROOT/'tests/SpaceData/heatmaps.cjs',bundle],check=True)
        assert len(c.get('/saved',raw=True))>5000
        pipe(c,batches[0],True)
    with server(p) as c:
        for b in batches:
            equal(pipe(c,b),b'\1','retry')
        collision=json.loads(batches[0])
        collision['injected']+=1
        equal(pipe(c,json.dumps(collision).encode()),b'\0','collision')
        invalid=json.loads(batches[0])
        invalid['session']=uuid4().hex
        invalid['apps']['navigation-test']['keys']={'A':2}
        equal(pipe(c,json.dumps(invalid).encode()),b'\0','per-key mismatch')
        equal(c.get('/api/stats')['days'],sources['space']['days'],'restart')
        equal(c.get('/api/activity')['sources']['keystats']['days'],sources['keystats']['days'],'restart totals')
    verify_v4_indexes(p, matrix[0], sources['space']['actions'])
    # A later sequence can be committed before an earlier one. A retry
    # after losing the reply must not change its original day or recount it.
    unordered=temp()
    with server(unordered) as c:
        reject_foreign(c,batches[2])
        pipe(c,batches[2],ignore_ack=True)
        for batch in (batches[0],batches[2],batches[1],batches[2]):
            equal(pipe(c,batch),b'\1','out of order acknowledgement')
        def expected_order(source):
            # Revisions are a commit clock, independent of calendar order.
            days=source['days'][:3]
            return [dict(day,revision=days[rev]['revision']) if 'revision' in day else day
                    for day,rev in zip(days,[1,2,0])]
        expected=expected_order(sources['space'])
        equal(c.get('/api/stats')['days'],expected,'out of order days')
        equal(c.get('/api/activity')['sources']['keystats']['days'],
              expected_order(sources['keystats']),'unacknowledged days')
        change=c.get('/api/activity/refresh?space='+str(expected[2]['revision']),{})
        equal(change['sources']['space']['days'],expected[:2],'late days in incremental refresh')
    print('PASS committed before disconnect, unread ACK, out-of-order replay, actual day preserved')
    # Durable offline staging, torn file, healthy staged file before rename.
    q=temp()
    data=json.dumps([dict(keys=t.keys,word=t.mode=='word',date=t.day) for t in matrix[:3]]).encode()
    subprocess.run([fixture_host(),q,'--offline'],input=data,stdout=subprocess.DEVNULL,check=True)
    paths=sorted((q/'Data/SpaceInput/Pending').glob('*.json'))
    assert len(paths)==3
    paths[0].rename(str(paths[0])+'.pending')
    corrupt=paths[1].parent/('0'*32+'-0000000000000001.json.pending')
    corrupt.write_bytes(b'{"session":')
    with server(q) as c:
        result=subprocess.run([fixture_host(),q],input=b'[]',capture_output=True)
        assert result.returncode != 0 and corrupt.read_bytes()==b'{"session":'
        assert len(list(corrupt.parent.iterdir()))==1
        assert c.get('/api/stats')['days']==sources['space']['days'][:3]
    print('PASS service offline, durable checkpoint, rename recovery, partial file retained, later days committed')
    print('80 scenarios passed, including per-app lookup, restart, truncated frame, duplicate ACK and collision')
if __name__=='__main__': main()
