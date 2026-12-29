"""Synthetic images, weekly data, snapshot restoration and local data inventory."""
from contextlib import closing
from datetime import date, timedelta
import hashlib
import json
import sqlite3
import subprocess
from server import ROOT, SERVER, server, temp
from packed import migrate


def run(p,*args,ok=True):
    r=subprocess.run([SERVER,'--profile',p,*args],creationflags=subprocess.CREATE_NO_WINDOW,capture_output=True,timeout=20)
    assert (r.returncode==0)==ok, (args,r.stderr.decode(errors='replace'))
    return r.stdout


def main():
    p=temp()
    db=p/'Data/SpaceData/SpaceData.db'
    url='/api/activity/inventory'
    with server(p) as c:
        state=c.get(url)
        assert state['local'] and state['measured'],state
        assert state['main']==sum(x['bytes'] for x in state['items'])
        assert c.get(url+'?device='+'a'*32)=={'local':False}
        assert c.get(url+'?section=sound&device='+'a'*32)=={'local':False}
    ids=[]
    d=date.today()
    with closing(sqlite3.connect(db)) as conn,conn:
        for i in range(5):
            raw=b'\x89PNG\r\n\x1a\n'+bytes([i])*82000
            token=hashlib.sha256(raw).hexdigest()
            ids.append(token)
            conn.execute("INSERT INTO writing_evidence VALUES(?,?,?,?,?,?,?,?)",
                (token,f'example{i}.png',d.isoformat(),'history-summary','example','image/png',raw,len(raw)))
        conn.execute("INSERT INTO writing_history_snapshots VALUES(?,?,?,?,?,?,?,?,?)",
                (d.isoformat(),'2020-01-01',100,5,20,200,6,0.5,ids[0]))
        conn.execute("INSERT INTO writing_summaries(as_of,total_words,highest_day_words) VALUES(?,?,?)",
                (d.isoformat(),100000,6000))
        monday=d-timedelta(days=d.weekday()+7)
        conn.execute("INSERT INTO writing_weeks(start_date,end_date,words,duration_minutes,evidence_id) VALUES(?,?,?,?,?)",
                (monday.isoformat(),(monday+timedelta(days=6)).isoformat(),10200,120,ids[1]))
        for i in range(8):
            day=(d-timedelta(days=i)).isoformat()
            conn.execute('INSERT INTO writing_days VALUES(?,?,?,?)',(day,1500+i,55,'PRIVATE_TEST_NOTE'))
            conn.execute('INSERT INTO sound_spans VALUES(?,?,?,?)',(day,'=2+2' if i==0 else 'browser',3600,5400))
            conn.execute('INSERT INTO sound_spans VALUES(?,?,?,?)',(day,'',3500,5500))
    digest=hashlib.sha256(''.join(sorted(ids)).encode()).hexdigest()
    run(p,'--remove-writing-images','a'*64,ok=False)
    with server(p) as c:
        state=c.get(url)
        assert state['images']==5
        before=next(x for x in state['items'] if x['id']=='writing')['bytes']
    run(p,'--remove-writing-images',digest)
    run(p,'--verify')
    with closing(sqlite3.connect(db)) as conn:
        assert conn.execute('SELECT sum(length(content)) FROM writing_evidence').fetchone()==(0,)
        assert not conn.execute('pragma foreign_key_check').fetchall()
        assert conn.execute('SELECT words FROM writing_weeks').fetchone()==(10200,)
        assert conn.execute('SELECT total_hours FROM writing_history_snapshots').fetchone()==(200,)
        assert conn.execute('SELECT count(*) FROM writing_days').fetchone()==(8,)
    run(p,'--backup')
    snap=next((p/'Backups').iterdir())
    restored=temp()
    run(restored,'--restore',snap)
    run(restored,'--verify')
    config=p/'Config/SpaceKeys'
    config.mkdir(parents=True,exist_ok=True)
    (config/'launcher.json').write_bytes(b'{"History":["PRIVATE_TEST_NOTE"]}')
    notes=p/'Data/SpaceNotes'
    notes.mkdir(parents=True,exist_ok=True)
    (notes/'PRIVATE_TEST_NOTE.md').write_bytes(b'PRIVATE_TEST_NOTE')
    migrate(p,[SERVER,'--profile',p])
    run(p,'--backup-personal')
    with server(p) as c:
        state=c.get(url)
        assert c.get('/api/activity')['sources']['writing']['provider']=='写作软件'
        assert state['images']==0 and state['backups']>0 and len(state['history'])==1
        own=state['personal']
        assert own['versions']==dict(notes=1,settings=1,wenxia=0,slots=0,history=0)
        assert own['documents']==1 and own['notes']==len('PRIVATE_TEST_NOTE')
        assert own['settings']==(p/'Settings/SpaceTome.settings').stat().st_size
        assert 0<own['versionBytes']<state['backups']
        assert state['total']==sum(state[key] for key in ('disk','logs','words','backups'))+sum(own[key] for key in ('settings','notes','clip'))
        assert 'PRIVATE_TEST_NOTE' not in json.dumps(state)
        assert not (p/'Config').exists()
        assert state['main']==sum(x['bytes'] for x in state['items'])
        assert next(x for x in state['items'] if x['id']=='writing')['bytes']+350000<before
        for item in state['items']:
            if item['id']=='other':
                continue
            rows=c.get(url+'?section='+item['id'])
            assert len(rows['rows'])<=5 and 'PRIVATE_TEST_NOTE' not in json.dumps(rows)
        assert len(c.get(url+'?section=sound&export=1')['rows'])==8
        subprocess.run(['node','tests/inventory-chrome.mjs',p],cwd=ROOT/'web',check=True,timeout=100)
    with closing(sqlite3.connect(db)) as conn,conn:
        conn.execute("UPDATE writing_evidence SET content=X'00',byte_count=1 WHERE sha256=?",[ids[1]])
    run(p,'--verify',ok=False)
    print('PASS inventory sizes, guarded image removal, linkage, restore and tamper detection')


if __name__=='__main__':
    main()
