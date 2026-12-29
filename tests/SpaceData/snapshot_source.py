"""Replay only the archived TOML blobs into an empty profile. No source discovery."""
import argparse, hashlib, json, sqlite3, re
from contextlib import closing
from server import ROOT, server, uuid4, Path
from parity import compare, MAIN

def test(snapshot):
    snapshot = snapshot.resolve(strict=True)
    assert snapshot.is_relative_to(ROOT/'private') and snapshot.name == 'snapshot'
    scratch=snapshot.parent/('wind-'+uuid4().hex)
    base=scratch/'Sources/WindInput/data/stats'
    base.mkdir(parents=True)
    with closing(sqlite3.connect((snapshot/MAIN).as_uri()+'?immutable=1&mode=ro',uri=True)) as db:
        rows=db.execute("select name,sha256,content from raw_current join raw_objects using(sha256) where source='windinput'").fetchall()
        for name,key,content in rows:
            assert re.fullmatch(r'(?:[0-9]{4}-[0-9]{2}|meta)\.toml',name)
            assert hashlib.sha256(content).hexdigest()==key.lower()
            (base/name).write_bytes(content)
        expected={key:json.loads(body) for key,body in db.execute("select day,body from activity_days where source='windinput'")}
    assert rows and expected
    with server(scratch) as client:
        for i in range(2):
            client.get('/api/activity/refresh',{})
            reply=client.get('/api/activity/source/windinput?detail=1')['source']
            status=client.get('/api/activity/status')
            assert not status['collectionError'] and not status['collecting'],status
            actual={d['date']:d for d in reply['days']}
            assert len(actual)==len(expected),[len(actual),len(expected)]
            revisions=[d.pop("revision") for d in actual.values()]
            assert len(set(revisions))==1 and revisions[0]>0
            compare(actual, expected)
            if not i: revision=reply.get('revision')
            else: assert revision==reply.get('revision')
    with closing(sqlite3.connect((scratch/MAIN).as_uri()+'?mode=ro',uri=True)) as db:
        compare({key:json.loads(body) for key,body in db.execute("select day,body from activity_days where source='windinput'")}, expected)
    print('PASS independent TOML replay, all fields, repeat refresh',len(rows),'objects',len(expected),'days')

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('snapshot',type=Path)
    test(parser.parse_args().snapshot)
