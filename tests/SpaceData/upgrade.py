"""No live inputs. Exercise the real v4 schema, device anchor and backup reader."""
from contextlib import closing
import hashlib
import json
from pathlib import Path
import shutil
import sqlite3
import sys

from devices import blank, original, op, DAY, PREV
from inventory import run
from server import ROOT, SERVER, output

sys.path.insert(0, str(ROOT / "scripts/migration"))
from space_profile import (MAIN, WORDS, MARKER, STAMP, OLD, FILES, OLD_DIR, LAYOUT, SESSION,
                           canonical, digest, target_name, upgrade)


def seed(folder):
    p = folder / "run-seed"
    p.mkdir()
    original(p)
    first, second = OLD["applications"]["SpaceNotes"][0], OLD["applications"]["SpaceNotes"][-2].lower()
    foreign = next(name for name in OLD["ambiguous"] if name != first)
    apps = {}
    for i, name in enumerate([first, second, foreign]):
        apps[name] = dict(AppName=name, DisplayName=name, KeyPresses=1, KeyPressCounts={"A": 1},
                          PhysicalKeyCounts={str(i): 1}, LeftClicks=i+1, ScrollDistance=float(i))
    with closing(sqlite3.connect(p / MAIN)) as db, db:
        db.execute("DELETE FROM application_days WHERE day=?", (DAY,))
        for name, value in apps.items():
            db.execute("INSERT INTO application_days VALUES(?,?,?)", (name, DAY, canonical(value)))
        text = db.execute("SELECT summary FROM activity_days WHERE source='keystats' AND day=?", (DAY,)).fetchone()[0]
        home = json.loads(text)
        home["appStats"] = {app: {k:v for k,v in entry.items() if not isinstance(v, dict)} for app, entry in apps.items()}
        db.execute("UPDATE activity_days SET summary=? WHERE source='keystats' AND day=?", (canonical(home), DAY))
        detail = canonical({**home, "appStats":apps})
        # Older backups can still carry the complete dictionary in the day body.
        db.execute("UPDATE activity_days SET body=? WHERE source='keystats' AND day=?", (detail, DAY))
        db.execute("INSERT OR REPLACE INTO source_days VALUES('keystats',?,?,?,?,?)",
                   (DAY, detail, "direct-v1:sealed:fixture", detail, canonical(home)))
        db.execute("INSERT OR IGNORE INTO backspace_observed VALUES(?,'t')", (DAY,))
        for app in (first, second):
            db.execute("INSERT INTO backspace_presses VALUES(?,?,?,2)", (DAY,app,"BackspaceLeft"))
        # Older installations retain the backspace revision triggers. Insert,
        # merge-on-conflict and delete must all leave the original stamp intact.
        db.execute("INSERT OR REPLACE INTO app_state VALUES('content_revision','37')")
        for action in ("INSERT", "UPDATE", "DELETE"):
            db.execute(f"""CREATE TRIGGER IF NOT EXISTS dirty_backspace_presses_{action}
                AFTER {action} ON backspace_presses BEGIN
                INSERT INTO app_state(key,value) VALUES('content_revision','1')
                ON CONFLICT(key) DO UPDATE SET value=CAST(value AS INTEGER)+1; END""")
        blob = canonical({DAY:json.loads(detail)}).encode()
        key = hashlib.sha256(blob).hexdigest()
        db.execute("INSERT INTO raw_objects VALUES(?,?,?)", (key,blob,len(blob)))
        db.execute("INSERT INTO raw_current VALUES('keystats','history.json',?,'t','m')", (key,))
        meta = dict(files=[dict(name="history.json",sha256=key,backupPath=FILES[MAIN.name]+" / raw_current / keystats / history.json")])
        db.execute("INSERT OR REPLACE INTO source_state VALUES('keystats',?)", (canonical(meta),))
        db.execute("INSERT OR REPLACE INTO app_icons(app_id,status,data_uri) VALUES(?,'ready','icon')", (first.lower(),))
        if db.execute("SELECT 1 FROM sqlite_schema WHERE name='monitor_meta'").fetchone():
            db.execute("INSERT INTO monitor_meta VALUES(?,?)", (OLD["receipt"], '"ok"'))
    op(p,"init-host")
    run(p,"--backup")
    return p, foreign


def legacy(folder, seed):
    previous = folder / "before"
    previous.mkdir()
    for file in seed.rglob("*"):
        if not file.is_file():
            continue
        path = file.relative_to(seed)
        if path.parts[0] not in ("Backups", "Data", "Config"):
            continue
        parts = list(path.parts)
        if parts[0] in ("Data", "Config"):
            parts[1] = OLD_DIR.get(parts[1], parts[1])
        parts[-1] = FILES.get(parts[-1], parts[-1])
        assert target_name(Path(*parts)) == path
        dest = previous.joinpath(*parts)
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(file, dest)
    (previous/MARKER).write_bytes(OLD["stamp"].encode())
    notes = previous/"Config"/OLD_DIR["SpaceNotes"]
    notes.mkdir(parents=True, exist_ok=True)
    note = canonical({"format":OLD["noteFormat"],"private":OLD["noteFormat"]}).encode()
    for ext in ("", ".bak"):
        (notes/(SESSION.name+ext)).write_bytes(note)
    (notes/FILES["SpaceNotes.lock"]).touch()
    old = OLD["applications"]["SpaceNotes"][-2]+".exe"
    fields = {"Class":OLD["noteClass"], "Path":str(folder/old), "Exe":old, "Title":old}
    path = previous/"Config"/OLD_DIR["SpaceLayout"]/FILES[LAYOUT.name]
    path.parent.mkdir(parents=True, exist_ok=True)
    content = "[Entry]\r\n" + "".join(k+"="+v.encode().hex()+"\r\n" for k,v in fields.items())
    path.write_bytes(content.encode("utf-16"))
    return previous


def reject(source, target):
    try:
        upgrade(source, target, target.parent, SERVER)
    except ValueError:
        assert not (target/MARKER).exists()
    else:
        raise AssertionError("An incomplete source or an occupied destination was accepted")


def check_aliases(src, t, foreign):
    # No external profile or dates: only the unmistakable alias changes.
    first = OLD["applications"]["SpaceNotes"][0]
    plain = t / "without-ranges"
    upgrade(src, plain, t, SERVER)
    for data in (plain / MAIN, next((plain / "Backups").glob("*/manifest.json")).parent / MAIN.name):
        with closing(sqlite3.connect(data)) as db:
            saved = dict(db.execute("SELECT app,metrics FROM application_days WHERE day=?", (DAY,)))
            assert set(saved) == {first, "spacenotes", foreign}
            assert [json.loads(saved[key])["KeyPressCounts"]["A"] for key in (first, "spacenotes")] == [1, 1]
            assert dict(db.execute("SELECT app,presses FROM backspace_presses WHERE day=?", (DAY,))) == {
                first: 2, "spacenotes": 2}
            assert db.execute("SELECT data_uri FROM app_icons WHERE app_id=?", (first.lower(),)).fetchone() == ("icon",)
            for table in ("activity_days", "device_rows"):
                kind = "source" if table == "activity_days" else "kind"
                row = db.execute(f"SELECT body FROM {table} WHERE day=? AND {kind}='keystats'", (DAY,)).fetchone()
                assert set(json.loads(row[0])["appStats"]) == set(saved)

    policy = t / "ranges.json"
    bad = t / "invalid-range"
    for raw in (canonical({"unknown": [DAY, DAY]}), canonical({first: [DAY, PREV]}),
                canonical({first: ["2020-02-30", DAY]}), canonical({first: DAY}), "[]",
                '{"%s":["%s","%s"],"%s":["%s","%s"]}' % (first, DAY, DAY, first.lower(), DAY, DAY)):
        policy.write_text(raw, encoding="utf-8")
        try:
            upgrade(src, bad, t, SERVER, periods_file=policy)
        except ValueError:
            assert not bad.exists()
        else:
            raise AssertionError("An invalid or ambiguous period assignment was accepted")
    # Same source, explicit one-day interval. The other name is out of range.
    policy.write_text(canonical({first.lower(): [DAY, DAY], foreign: [PREV, PREV]}), encoding="utf-8")
    print("PASS generic aliases preserved without ranges, invalid ranges rejected before staging")
    return policy


def main():
    t = blank(output())
    seed_dir, foreign = seed(t)
    src = legacy(t, seed_dir)
    texts = src/"Data"/OLD_DIR["SpaceNotes"]
    texts.mkdir(exist_ok=True, parents=True)
    for suffix in ("", ".bak", ".md"):
        (texts/(FILES["SpaceNotes.txt"] + suffix)).write_bytes(("原文" + suffix).encode())
    profile = t / "candidate"
    pending = src/"Runtime"/FILES["SpaceMonitor.pending"]
    pending.parent.mkdir()
    pending.touch()
    reject(src, profile)
    pending.unlink()
    reject(src, seed_dir)
    before = {p.relative_to(src):digest(p) for p in src.rglob("*") if p.is_file()}
    policy = check_aliases(src, t, foreign)
    result = upgrade(src, profile, t, SERVER, periods_file=policy)
    assert before == {p.relative_to(src):digest(p) for p in src.rglob("*") if p.is_file()}
    assert result["backups"] == result["merged"] == result["frozen_updated"] == result["source_objects"] == 1, result
    assert (profile/MARKER).read_bytes() == STAMP
    for suffix in ("", ".bak", ".md"):
        name = FILES["SpaceNotes.txt"] if suffix == ".md" else "SpaceNotes.txt"
        assert (profile/"Data/SpaceNotes"/(name+suffix)).read_bytes() == ("原文"+suffix).encode()
    assert json.loads((profile/SESSION).read_bytes()) == {"format":"SpaceNotes.Window.1","private":OLD["noteFormat"]}
    assert (profile/SESSION).read_bytes() == (profile/(str(SESSION)+".bak")).read_bytes()
    fields = dict(line.split("=", 1) for line in (profile/LAYOUT).read_text("utf-16").splitlines()[1:])
    assert bytes.fromhex(fields["Class"]).decode()=="SpaceNotes.Window"
    assert bytes.fromhex(fields["Path"]).decode()==str(t/"Modules/SpaceNotes/SpaceNotes.exe")
    assert bytes.fromhex(fields["Title"]).decode()==OLD["applications"]["SpaceNotes"][-2]+".exe"
    backup = next((profile/"Backups").glob("*/manifest.json")).parent
    run(t/"restore", "--restore", backup)
    for p in (profile, t/"restore"):
        run(p,"--verify")
        with closing(sqlite3.connect(p/MAIN)) as db:
            entries = dict(db.execute("SELECT app,metrics FROM application_days WHERE day=?",(DAY,)))
            assert set(entries) == {"spacenotes",foreign}
            item = json.loads(entries["spacenotes"])
            assert item["KeyPressCounts"] == {"A":2} and item["LeftClicks"] == 3 and item["DisplayName"] == "SpaceNotes"
            record, context = db.execute("SELECT input_json,context FROM source_days WHERE day=? AND source='keystats'",(DAY,)).fetchone()
            assert context=="direct-v1:sealed:fixture" and json.loads(record)["appStats"]["spacenotes"]==item
            body = db.execute("SELECT body FROM activity_days WHERE source='keystats' AND day=?", (DAY,)).fetchone()[0]
            assert json.loads(body)["appStats"]["spacenotes"] == item
            assert db.execute("SELECT presses FROM backspace_presses WHERE app='spacenotes'").fetchone()==(4,)
            assert db.execute("SELECT value FROM app_state WHERE key='content_revision'").fetchone() == ("37",)
            assert db.execute("SELECT data_uri FROM app_icons WHERE app_id='spacenotes'").fetchone()==("icon",)
            frozen = db.execute("SELECT body FROM device_rows WHERE day=? AND kind='keystats'",(DAY,)).fetchone()[0]
            assert json.loads(frozen)["appStats"]["spacenotes"]==item
    # A different write to the same revision must still abort the conversion.
    original = src/"Data"/OLD_DIR["SpaceData"]/FILES[MAIN.name]
    with closing(sqlite3.connect(original)) as db, db:
        db.execute("""CREATE TRIGGER unrelated_write AFTER DELETE ON backspace_presses BEGIN
            UPDATE app_state SET value='200' WHERE key='content_revision'; END""")
    reject(src, t/"unexpected-revision")
    with closing(sqlite3.connect(original)) as db, db:
        db.execute("DROP TRIGGER unrelated_write")
    broken = next((src/"Backups").glob("*/manifest.json"))
    damaged = json.loads(broken.read_bytes())
    damaged["main"] = "0"*64
    broken.write_text(canonical(damaged), "utf-8")
    reject(src, t/"broken")
    print("PASS identity conversion, collisions, sealed days, device history, unchanged notes, layout and restored backup")


if __name__=="__main__":
    main()
