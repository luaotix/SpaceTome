"""Differential replay *after* restore. Submit only synthetic day totals to throwaway copies."""
import argparse
import json
import shutil
import struct
import time
import urllib.parse
from pathlib import Path
from uuid import uuid4

from maintenance import historical_copy, open_readonly, run_maintenance
from parity import MAIN, compare, legacy, normalized, service_project
from server import ROOT, server


def send(instance, prefix, data):
    token=instance.get('/health')['profile']
    name='\\\\.\\pipe\\'+prefix+'.v1.'+token
    for attempt in range(150):
        try:
            stream=open(name,'r+b',buffering=0)
            break
        except OSError:
            if attempt==149:raise
            time.sleep(.012)
    with stream:
        stream.write(struct.pack('<I',len(data))+data)
        return stream.read(1)


def test(base, reference):
    base = historical_copy(base)
    project = service_project(reference)
    assert base.parent==ROOT/'private' and base.name.startswith("compare-")
    src = historical_copy(base/'snapshot')
    out=base/('mutate-'+uuid4().hex)
    prev=project/'private'/('rust-mutate-'+uuid4().hex)
    for path in [out,prev]:
        assert not path.exists() and path.resolve()==path
        shutil.copytree(src/'Data/SpaceData',path/'Data/SpaceData')
    with open_readonly(src/MAIN) as conn:
        last=conn.execute("select max(day) from activity_days where source='keystats'").fetchone()[0]
        app=conn.execute("select app from application_days where day=? order by app limit 1",(last,)).fetchone()[0]
        initial=conn.execute("select count(*) from input_batches").fetchone()[0]
    rules=json.loads((ROOT/'crates/core/shortcut-actions.json').read_text("utf8"))
    sid=uuid4().hex
    batches=[]
    for sequence in range(1,5):
        word=sequence%2==0
        keys={}
        side=1 if sequence<=2 else 2
        space='Space' if side==1 else 'F13'
        actions=[dict(id=0,binding=space,count=49,side=side)]
        keys[space]=49
        for rule in rules[1:50]:  # legacy binary accepts only IDs 1–49
            combo=(rule['runtime'].get('wordKey',rule['key']) if word else rule['key']).replace('＋','+')
            actions.append(dict(id=rule['id'],side=side,binding=combo,count=1))
            for k in combo.split('+'): keys[k]=keys.get(k,0)+1
        first=dict(keys=keys,physical=keys,clicks=[1,2,3,4,5],scroll=4.75)
        second=dict(keys={"Ctrl+C":1,"LCtrl":1},physical={"C":1,"LCtrl":1},clicks=[2,0,0,0,0],scroll=1.5)
        def merged(name):
            return {k:first[name].get(k,0)+second[name].get(k,0) for k in first[name].keys()|second[name].keys()}
        data=dict(session=sid,sequence=sequence,day=last,actions=actions,keys=merged("keys"),physical=merged("physical"),
                  clicks=[3,2,3,4,5],scroll=6.25,distance=45.5,repeats=11,injected=7,peakKps=20,peakCps=7,
                  apps={app:first,"aggregate-compat-test":second},hourKeys=[0]*23+[sum(keys.values())+2],
                  hourClicks=[0,17]+[0]*22)
        batches.append(json.dumps(data,separators=(',',':')).encode())
    with legacy(project).server(prev) as a,server(out) as b:
        for buf in batches:
            for client,prefix in ((a,"Desktop.Next.Input"),(b,"SpaceInput")):
                assert send(client,prefix,buf)==b"\x01"
                assert send(client,prefix,buf)==b"\x01"
        for path in ['/api/stats','/api/activity/source/keystats','/api/activity/source/keystats?detail=1',
                     '/api/activity/keyboard/detail/'+last+'/'+last,
                     '/api/activity/keyboard/app/'+last+'/'+last+'?'+urllib.parse.urlencode({'app':[app,'aggregate-compat-test']},doseq=True)]:
            old,new=normalized(a.get(path)),normalized(b.get(path))
            old.pop('lastSuccessAt',None)
            new.pop('lastSuccessAt',None)
            if 'source' in new:
                old['source'].pop('lastSuccessAt',None)
                new['source'].pop('lastSuccessAt',None)
            compare(old,new)
        with open_readonly(prev/MAIN) as a1,open_readonly(out/MAIN) as b1:
            for table in ['input_batches','space_days','space_action_counts','space_versions','shortcut_bindings','action_totals','source_revisions']:
                assert set(a1.execute("select * from "+table))==set(b1.execute("select * from "+table)),table
            assert b1.execute("select count(*) from input_batches").fetchone()==(initial+4,)
    run_maintenance(out,"--verify")
    print("PASS C# and Rust same-day append, 196 gestures, existing/new apps, mouse, hourly, peaks, repeats, ID dedup",out.name,prev.name)

if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("base",type=Path)
    parser.add_argument("--reference", type=Path, required=True, help="Trusted offline workspace containing Next/")
    args = parser.parse_args()
    test(args.base, args.reference)
