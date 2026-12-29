"""Local comparison only. Never log app identifiers, dictionary words or note contents."""
import argparse
import hashlib
import importlib.util
import json
import shutil
import sqlite3
import time
import urllib.parse
from contextlib import closing
from pathlib import Path
from statistics import median
from uuid import uuid4

from maintenance import (assert_tables_match, historical_copy, open_readonly,
                         reference_project, run_maintenance)
from server import ROOT, server

MAIN = Path('Data/SpaceData/SpaceData.db')
WORD = Path('Data/SpaceData/WindInput/SpaceData.Words.db')

def sha(path):
    with path.open('rb') as f:return hashlib.file_digest(f,'sha256').digest()

def capture(source):
    source = historical_copy(source)
    base=ROOT/'private'/('compare-'+uuid4().hex)
    base.mkdir(parents=True)
    snapshot=base/'snapshot'
    assert base.resolve()==base and snapshot.resolve()==snapshot
    for name in (MAIN,WORD):
        src=source/name
        assert src.resolve()==src and src.is_file()
        dest=snapshot/name
        dest.parent.mkdir(exist_ok=True,parents=True)
        with open_readonly(src) as inp,closing(sqlite3.connect(dest)) as out:
            inp.backup(out,pages=256)
            assert out.execute("PRAGMA integrity_check").fetchall()==[("ok",)]
            assert not out.execute("PRAGMA foreign_key_check").fetchall()
            out.execute("PRAGMA journal_mode=delete")
    for sub in ['Data/SpaceNotes','Config/SpaceNotes','Config/SpaceLayout','Config/SpaceKeys']:
        for src in (source/sub).rglob('*'):
            assert src.resolve()==src
            if not src.is_file():continue
            dest=snapshot/src.relative_to(source)
            dest.parent.mkdir(parents=True,exist_ok=True)
            shutil.copy2(src,dest)
            assert sha(src)==sha(dest)
    return base

def service_project(folder):
    project = reference_project(folder)
    entry = project / 'tests/Integration/server.py'
    if not entry.is_file() or entry.resolve() != entry:
        raise FileNotFoundError('Expected the legacy integration server in the supplied project')
    return project


def legacy(project):
    spec=importlib.util.spec_from_file_location("nextservice",project/'tests/Integration/server.py')
    module=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

def normalized(obj):
    if isinstance(obj,dict):
        return {k:normalized(v) for k,v in obj.items() if k!='generated'}
    if isinstance(obj,list):return [normalized(v) for v in obj]
    return obj

def compare(a,b,path='root'):
    if a==b:return
    if isinstance(a,dict) and isinstance(b,dict):
        if set(a)!=set(b):raise AssertionError(f'keys differ at {path} {len(a)} {len(b)}')
        for index,k in enumerate(a):
            label=k if k in {'sources','days','space','keystats','windinput','writing','actionLabels','storage','appStats','actions','summary','meta','source','triggerLetters'} else str(index)
            compare(a[k],b[k],path+'.'+label)
    elif isinstance(a,list) and isinstance(b,list) and len(a)==len(b):
        for index,(x,y) in enumerate(zip(a,b)):compare(x,y,path+'['+str(index)+']')
    else:raise AssertionError(f'results differ at {path}, types {type(a)} {type(b)}')

def rehearse(base, project):
    base = historical_copy(base)
    snapshot = historical_copy(base / 'snapshot')
    profile=base/('new-'+uuid4().hex)
    other=project/'private'/('rust-compare-'+uuid4().hex)
    for dst in [profile,other]:
        assert not dst.exists() and dst.resolve()==dst
        shutil.copytree(snapshot/'Data/SpaceData',dst/'Data/SpaceData')
    run_maintenance(profile,'--verify')
    info={'notes':len(list((snapshot/'Data/SpaceNotes').rglob('*.md')))}
    with open_readonly(snapshot/MAIN) as c,open_readonly(snapshot/WORD) as w:
        for table in ('activity_days','application_days','space_days','space_action_counts','shortcut_bindings','writing_days','writing_weeks','app_icons','raw_objects'):
            info[table]=c.execute('select count(*) from '+table).fetchone()[0]
        info['wordRows']=w.execute('select count(*) from daily_words').fetchone()[0]
        day=w.execute('select max(day) from daily_words').fetchone()[0]
        first,last=c.execute("select min(day),max(day) from activity_days where source='keystats'").fetchone()
        apps=[a for a, in c.execute('select distinct app from application_days order by app')]
    print('copied and checked',base.name,info,flush=True)
    tests=['/api/activity','/api/activity?icons=0','/api/stats','/api/icons','/api/activity/source/keystats',
           '/api/activity/source/keystats?detail=1','/api/activity/source/windinput','/api/activity/source/keystats?since=1',
           '/api/activity/keyboard/detail/'+first+'/'+last]+['/api/words/'+day+s for s in ('','/7','/30','/all')]
    tests+=[f'/api/activity/keyboard/app/{first}/{last}?'+urllib.parse.urlencode({'app':apps[k:k+30]},doseq=True) for k in range(0,len(apps),30)]
    with legacy(project).server(other) as a,server(profile) as b:
        for i,path in enumerate(tests):
            compare(normalized(a.get(path)),normalized(b.get(path)),f'API{i}')
        info['routes']=len(tests)
        info['apps']=len(apps)
        for label,client in (('cs',a),('rust',b)):
            assert len(client.get('/saved',raw=True))>5000
        for path in ['/api/activity/source/keystats','/api/activity/keyboard/detail/'+last+'/'+last,'/api/activity?icons=0']:
            readings=[[],[]]
            for i in range(14):
                for k in ((0,1) if i%2 else (1,0)):
                    start=time.perf_counter()
                    (a,b)[k].get(path,raw=True)
                    if i>2:readings[k].append((time.perf_counter()-start)*1e3)
            info['ms'+str(len(info))]=[round(median(t),3) for t in readings]
    backup=Path(run_maintenance(profile,'--backup'))
    restored=base/('restore-'+uuid4().hex)
    run_maintenance(restored,'--restore',backup)
    run_maintenance(restored,'--verify')
    for target in (profile,restored):
        for rel in [MAIN,WORD]:
            with open_readonly(snapshot/rel) as a,open_readonly(target/rel) as b:assert_tables_match(a,b)
    report={'counts':info,'service':profile.name,'restored':restored.name,'previous':other.name}
    (base/'parity.json').write_text(json.dumps(report,indent=2))
    print('PASS old vs Rust every table, app, day, action, icon, words, saved page availability, backup and restore',info,flush=True)

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--reference', required=True, type=Path, help='Trusted offline workspace containing Next/')
    g=parser.add_mutually_exclusive_group(required=True)
    g.add_argument('--capture',type=Path,help='Offline profile copy under private/')
    g.add_argument('--copy',type=Path)
    args=parser.parse_args()
    project = service_project(args.reference)
    rehearse(capture(args.capture) if args.capture else args.copy, project)
