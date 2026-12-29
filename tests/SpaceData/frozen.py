"""Keep all WAL state and personal data out of this synthetic fixture."""
from pathlib import Path
from contextlib import closing
import json
import shutil
import sqlite3
import sys
import uuid

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/migration"))
import convert_profile
sys.path.insert(0, str(ROOT / "scripts"))
from test_runs import output


def fixture(before):
    for file in convert_profile.FIXED:
        note=before/"Data/SpaceNotes"/file
        note.parent.mkdir(parents=True,exist_ok=True)
        note.write_bytes("新建便笺\r\n📖".encode("utf-8-sig"))
    ini=before/"Config/SpaceKeys/Settings.ini"
    ini.parent.mkdir(parents=True)
    ini.write_text("[MoveMode]\nDefaultWordMove=0\n[RightSpace]\nThirdCandidate=1", encoding="utf-16")
    session=before/convert_profile.SESSION
    session.parent.mkdir(parents=True)
    session.write_bytes(convert_profile.encode(dict(version=1, fontSizes={},paragraphSpacingPoints={},positions={},
        paragraphMarks={}, backgrounds={},paragraphNumbers={},dualPane={"swapped":True,"activeRight":True})))
    for name,tables in ((convert_profile.MAIN,("activity_days", "application_days", "space_days", "input_batches",
            "space_action_counts", "shortcut_bindings", "writing_days", "app_icons")), (convert_profile.WORDS,("daily_words",))):
        file=before/name
        file.parent.mkdir(parents=True,exist_ok=True)
        with closing(sqlite3.connect(file)) as db:
            db.execute("pragma journal_mode=wal")
            db.execute("pragma wal_autocheckpoint=0")
            db.execute("pragma cache_size=16")
            for table in tables:
                db.execute("create table "+table+" (id integer primary key, value blob)")
            db.commit()
            db.execute("pragma wal_checkpoint(truncate)")
            for table in tables:
                db.execute("insert into "+table+" values(1,?)",(b"\x00\xffA",))
            db.commit()
            # A transaction not yet committed may spill into the log. It must
            # never show up in either restored database.
            db.execute("insert into "+tables[0]+" values(2, zeroblob(131072))")
            yield file


def main():
    if not __debug__:raise RuntimeError("Enable assertions")
    base=output()/("frozen-"+uuid.uuid4().hex)
    before,source,target=base/"writer",base/"archive",base/"staged"
    for db in fixture(before):
        dst=source/db.relative_to(before)
        dst.parent.mkdir(parents=True,exist_ok=True)
        for suffix in ("","-wal"):
            shutil.copyfile(str(db)+suffix,str(dst)+suffix)
        Path(str(dst)+"-shm").write_bytes(b"stale metadata")
    for sub in ("Data/SpaceNotes","Config"):
        shutil.copytree(before/sub,source/sub)
    def hashes():
        return {f:convert_profile.digest(f) for f in source.rglob("*") if f.is_file()}
    original=hashes()
    result=convert_profile.stage(source,target)
    assert hashes()==original
    assert result["checkpointed"]==2 and result["docs"]==3
    assert all(n==1 for n in convert_profile.check_databases(target).values())
    assert json.loads((target/convert_profile.SESSION).read_bytes())["tabs"][1]["active"]==0
    assert json.loads((target/"Config/SpaceKeys/modes.json").read_bytes())==dict(third=True,word=False)
    for dst in (target,base/"truncated"):
        if dst!=target:
            wal=source/(str(convert_profile.MAIN)+"-wal")
            wal.write_bytes(wal.read_bytes()[:-1])
        try:convert_profile.stage(source,dst)
        except ValueError as e:
            assert ("overlay" if dst==target else "Incomplete WAL") in str(e)
        else:raise AssertionError("Bad migration accepted")
    assert not (base/"truncated"/convert_profile.MARKER).exists()
    print("PASS frozen dual WAL, committed rows only, immutable archive, re-install and truncation rejected")

if __name__=="__main__":main()
