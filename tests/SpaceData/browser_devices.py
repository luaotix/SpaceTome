"""Browser contract on two independently recorded, active synthetic profiles."""
from datetime import date, timedelta
import json
import os
from pathlib import Path
import sqlite3
from contextlib import closing
import subprocess
import tempfile
from uuid import uuid4

from devices import blank, op, emit, merge, write_day, wind_sources, MAIN, writing
from server import output, ROOT, simulation as server
from navigation import pipe
from sources import refresh_words


def record(c, d, n, spaces, actions, clicks, peak):
    keys = dict(Space=spaces, J=actions, D=n-spaces-actions)
    stats = dict(keys=keys, physical=keys, clicks=[clicks,0,0,0,0],scroll=float(n/2))
    payload = dict(session=uuid4().hex, sequence=1, day=d, **stats,
           actions=[dict(id=0,side=1,count=spaces,binding='Space'),dict(id=11,side=1,count=actions,binding='J')],
           hourKeys=[n]+[0]*23,hourClicks=[clicks]+[0]*23,distance=float(n),peakKps=peak,
           apps={'demo':stats})
    assert pipe(c,json.dumps(payload).encode())==b'\1'


def check_panel(folder,today):
    from sources import DAY,PREV,month,write
    profile=blank(folder)
    wind_sources(profile,10,4)
    # Keep the previous record and today's record distinct even on the first of a month.
    previous=today-timedelta(days=1)
    root=profile/'local-wind/data/stats'
    (root/'2026-12.toml').unlink()
    raw=month(10).replace(PREV,'PREVIOUS').replace(DAY,today.isoformat()).replace('PREVIOUS',previous.isoformat())
    if previous.month!=today.month:
        earlier,later=raw.split('[days.'+today.isoformat()+']',1)
        write(root/previous.strftime('%Y-%m.toml'),earlier)
        raw='version = 1\n[days.'+today.isoformat()+']'+later
    write(root/today.strftime('%Y-%m.toml'),raw)
    with server(profile) as c:
        record(c,previous.isoformat(),20,2,1,1,1)
        record(c,today.isoformat(),120,5,2,1,1)
        summary=c.get('/api/activity/panel',{})
        assert summary.pop("mean")==[[2]+[0]*23,[20]+[0]*23],summary
        assert summary.pop("hours")==[[[0]*23+[15],[120]+[0]*23],[[2]+[0]*22+[15],[140]+[0]*23]],summary
        assert summary==dict(keys=140,todayKeys=120,day=today.isoformat(),chars=15,totalChars=17,
                             clicks=[1,2],writing=[None,None],stale=False),summary
        c.get('/api/writing/day',dict(version=1,date=today.isoformat(),words=731,
                                      durationMinutes=None,expected=None))
        summary=c.get('/api/activity/panel',{})
        assert summary['writing']==[731,731] and summary['clicks']==[1,2],summary
        print('PASS panel today, lifetime, hourly totals, clicks and writing cache refresh',flush=True)


def main():
    today=date.today()
    day=today.isoformat()
    with tempfile.TemporaryDirectory(dir=output(),prefix='source-web-') as temp:
        folder=Path(temp)
        check_panel(folder,today)
        first,second=blank(folder),folder/'run-peer'
        wind_sources(first, 10, 4)
        with closing(sqlite3.connect(first/'local-wind/extension-data/daily-wordcloud/words.sqlite3')) as db,db:
            db.executemany("INSERT OR REPLACE INTO daily_words VALUES(?,?,?)",[(day,'样本词'+str(i),i+1) for i in range(98)])
        with server(first) as c:
            refresh_words(c)
            record(c,(today-timedelta(days=2)).isoformat(),20,2,1,1,1)
            c.get('/api/activity/refresh?parts=1',{})
            c.get('/api/activity/source/windinput')
            write_day(c,100)
        op(first,'init-host')
        with server(first) as c:
            record(c,day,12000,500,80,600,8)
            subprocess.run(['node','tests/devices.mjs','--profile',first,'--localOnly'],
                           cwd=ROOT/'web',check=True,timeout=90)
        history=first/'Private/keyboard-history.json'
        history.parent.mkdir(parents=True,exist_ok=True)
        policy=dict(weights=[['BackspaceUpper',2],['BackspaceRightB',3]],unassigned='BackspaceRightB')
        with history.open('x',encoding='utf8') as out:
            json.dump(dict(format='SpaceKeys.History.1',changedAt='synthetic-change',
                           layout=json.loads((ROOT/'docs/examples/alice.json').read_bytes()),allocation=policy),out)
        config=first/'Config/SpaceKeys/keyboard.json'
        config.parent.mkdir(parents=True,exist_ok=True)
        with config.open('xb') as out:
            out.write((ROOT/'docs/examples/alice.json').read_bytes())
        with server(first) as c:
            snapshot=c.get('/api/activity')
            assert len(snapshot['keyboardProfile']['keys'])==83
            assert snapshot['keyboardAllocation']['weights']==policy['weights']
            assert 'synthetic-change' not in json.dumps(snapshot)
            subprocess.run(['node','tests/devices.mjs','--profile',first,'--imported'],
                           cwd=ROOT/'web',check=True,timeout=90)
        config.unlink()
        op(first,'seed',second)
        op(second,'activate')
        remote = op(second,'verify')['local']
        with server(second) as c:
            record(c,day,3000,150,20,200,6)
            write_day(c,120,writing(c))
        package,stats=emit(second,folder)
        assert stats['keys']==3000 and stats['clicks']==200 and stats['spaces']==150 and stats['actions']==20
        merge(first,package)
        with server(first) as c:
            devices=c.get('/api/activity/devices')
            # The profile file must not enter remote or combined snapshots.
            config.write_bytes((ROOT/'docs/examples/alice.json').read_bytes())
            assert 'keyboardProfile' not in c.get('/api/activity')
            local = devices['local']
            assert 'keyboardProfile' in c.get('/api/activity?device='+local)
            assert 'keyboardProfile' not in c.get('/api/activity?device='+remote)
            assert 'keyboardAllocation' in c.get('/api/activity?device='+local)
            assert 'keyboardAllocation' not in c.get('/api/activity?device='+remote)
            assert 'keyboardAllocation' not in c.get('/api/activity')
            history.unlink()
            config.unlink()
            panel=c.get('/api/activity/panel',{})
            assert panel['keys']==15020 and panel['clicks']==[800,801],panel
            data=devices['days'][day]
            assert data['keystats']['total']==dict(keys=15000,clicks=800,peak=8),data
            assert data['space']['total']==dict(spaces=650,actions=100)
            subprocess.run(['node','tests/devices.mjs','--profile',first],cwd=ROOT/'web',check=True,timeout=300)

if __name__=='__main__':
    main()
