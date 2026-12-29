"""Optional historical v3 audit using an explicit reference and snapshot."""
import argparse
import hashlib
import json
import shutil
import sys
from pathlib import Path
from uuid import uuid4

from maintenance import (assert_tables_match, historical_copy, open_readonly,
                         reference_project, run_maintenance)
from server import ROOT, server


def legacy_reference(reference):
    """Load the previous implementation before creating any rehearsal profiles."""
    project = reference_project(reference)
    writing = project / "src/ActivityHost/writing-snapshot.sql"
    audit = project / "scripts/legacy.py"
    collector = project.parent / "Modules/Stats/Collector"
    if not (writing.is_file() and audit.is_file() and collector.is_dir()
            and all(p.resolve() == p for p in (writing, audit, collector))):
        raise FileNotFoundError("Historical audit requires Next and Modules/Stats/Collector in --reference")
    sys.path.insert(0, str(project))
    from scripts.legacy import audit_history
    return writing.read_text(encoding="utf-8-sig"), audit_history


def verify(p, snap, writing_sql):
    path=p/'Data/SpaceData'
    run_maintenance(p,'--verify')
    counts={}
    with open_readonly(snap/'v3.db') as old,open_readonly(path/'SpaceData.db') as new:
        assert_tables_match(old,new)
        apps=0
        for source,day,record,summary in old.execute('select source,day,record_json,home_json from source_days'):
            b,s=new.execute('select body,summary from activity_days where source=? and day=?',(source,day)).fetchone()
            body=json.loads(b)
            if source=='keystats' and isinstance(body.get('appStats'),dict):
                entries={name:json.loads(raw) for name,raw in new.execute('select app,metrics from application_days where day=?',(day,))}
                apps+=len(entries)
                body['appStats']=entries
            assert json.loads(record)==body and json.loads(summary)==json.loads(s)
            counts[source]=counts.get(source,0)+1
        assert apps==new.execute('select count(*) from application_days').fetchone()[0]
        assert new.execute('select count(*) from shortcut_bindings').fetchone()==(0,)
        assert new.execute('select count(*) from space_versions where known<>0').fetchone()==(0,)
        counts['applicationDays']=apps
        for table in ['writing_days','writing_weeks','writing_imports','writing_evidence','app_icons','space_days','space_action_counts']:
            counts[table]=new.execute('select count(*) from '+table).fetchone()[0]
        writing=json.loads(old.execute(writing_sql).fetchone()[0])
        with server(p) as c:
            snapshot=c.get('/api/activity')['sources']
            assert snapshot['writing'].pop('revision')==1 and snapshot['writing']==writing
            for name in ['keystats','windinput']:
                days=snapshot[name]['days']
                for r in days:r.pop('revision')
                assert days==[json.loads(row[0]) for row in old.execute('select record_json from source_days where source=? order by day',(name,))]
            actual=[]
            for day in snapshot['space']['days']:
                assert 'triggerLetters' not in day
                actual.extend((day['date'],v['id'],v['left'],v['right']) for v in day['actions'])
            assert actual==list(old.execute('select * from space_action_counts order by day,action_id'))
            assert len(c.get('/api/icons'))==counts['app_icons']
    with open_readonly(snap/'words.sqlite3') as a,open_readonly(path/'WindInput/SpaceData.Words.db') as b:
        assert_tables_match(a,b)
        counts['wordRows']=b.execute('select count(*) from daily_words').fetchone()[0]
    return counts

def main(snap, reference):
    snap = historical_copy(snap)
    if not (snap/'complete.json').is_file():
        raise ValueError('Expected a complete v3 snapshot')
    writing_sql, audit_history = legacy_reference(reference)
    def hashes():return [hashlib.sha256((snap/name).read_bytes()).digest() for name in ['v3.db','words.sqlite3']]
    print('historical parity',audit_history(snap/'v3.db'))
    prior=hashes()
    p=ROOT/'private'/('rehearsal-'+uuid4().hex)
    run_maintenance(p,'--import-v3',snap)
    run_maintenance(p,'--import-v3',snap,success=False)
    counts = verify(p, snap, writing_sql)
    # Exercise both applications against the same isolated root. The app uses
    # its own second copy in the non-interactive RichEdit fixture.
    original=snap/'original'
    notes=[f for f in original.rglob('*') if f.is_file()]
    for f in notes:
        assert not f.is_symlink() and f.resolve().is_relative_to(original.resolve())
        rel=f.relative_to(original)
        assert rel.parts[:2] in [('Data','SpaceNotes'),('Config','SpaceNotes')]
        dst=p/rel
        dst.parent.mkdir(parents=True,exist_ok=True)
        assert not dst.exists()
        shutil.copyfile(f,dst)
        assert f.read_bytes()==dst.read_bytes()
    note_count=sum(f.suffix.lower()=='.md' for f in notes)
    assert (p/'Data/SpaceNotes').is_dir()

    backup=Path(run_maintenance(p,'--backup'))
    restored=p/'restore'
    run_maintenance(restored,'--restore',backup)
    run_maintenance(restored,'--rebuild')
    assert verify(restored, snap, writing_sql) == counts
    assert prior==hashes()
    counts['savedNotes']=note_count
    print('v3 -> v4 -> backup -> restored, all table/HTTP checks match',json.dumps(counts))
    (p/'report.json').write_text(json.dumps(counts))
    print('profile',p.name)
if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--snapshot',type=Path,required=True)
    parser.add_argument("--reference", type=Path, required=True, help="Trusted offline workspace containing Next/ and Modules/")
    args = parser.parse_args()
    main(args.snapshot, args.reference)
