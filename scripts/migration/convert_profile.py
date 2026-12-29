"""Offline conversion. Accept only a verified copy, never a running profile.
The old database, note bodies, source objects and layout bytes are not rewritten.
"""
import argparse
import tempfile
import configparser
import hashlib
import json
from pathlib import Path
import shutil
import sqlite3
from contextlib import closing

from names import target_name
from profile_io import MAIN, MARKER, ROOT, SESSION, STAMP, WORDS, digest, emit, encode, normal, require

FIXED = ("main.md", "dual-left.md", "dual-right.md")
PAPERS = ("snow", "frost", "blue", "sage", "paper")


def config(path):
    data = normal(path).read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    ini = configparser.ConfigParser(interpolation=None)
    ini.read_string(data.decode(encoding))
    return dict(third=ini.getboolean("RightSpace", "ThirdCandidate"),
                word=ini.getboolean("MoveMode", "DefaultWordMove"))


def fnv(value):
    state = 14695981039346656037
    for byte in value.encode("utf-8"):
        state = (state ^ byte) * 1099511628211 & 0xffffffffffffffff
    return state


def units(value):
    return len(value.encode("utf-16-le")) // 2


def bounds(obj):
    return [int(obj[k]) for k in ("x", "y", "width", "height")] if obj else [0]*4


def pane(files, focus=0, left=.5, middle=.5):
    count = len(files)
    require(1 <= count <= 3 and len(set(files)) == count and 0 <= focus < count, "Invalid pane")
    edges = [] if count == 1 else [round(left * 1000)]
    if count == 3:
        edges.append(round((left + (1-left)*middle)*1000))
    points = [0, *edges, 1000]
    require(all(b - a >= 70 for a, b in zip(points, points[1:])), "Unsupported pane ratio")
    return dict(files=files, active=focus, edges=edges)


def session(source):
    old = json.loads(normal(source/SESSION).read_text("utf-8-sig"))
    require(old["version"] == 1 and not old.get("legacyFixedFiles") and not old.get("triplePanes"),
            "Expected a current v1 note session. Complete the legacy import first.")
    directory = normal(source/"Data/SpaceNotes")
    available = {p.name.casefold():p.name for p in directory.glob("*.md") if normal(p).is_file()}
    require(all(file in available for file in FIXED), "Missing fixed notes")
    docs = {}
    for file in available.values():
        text = (directory/file).read_text("utf-8-sig")
        require("\x00" not in text, "A note has embedded nulls")
        size = old["fontSizes"].get(file, 16)
        gap = old["paragraphSpacingPoints"].get(file, 12.5) * 2
        require(12 <= size <= 30 and 0 <= gap <= 60 and gap == int(gap), "Unsupported note spacing")
        pos = old["positions"].get(file, {})
        start = pos.get("caret", 0)
        end = start + pos.get("selectionLength", 0)
        top = pos.get("topCharacter", 0)
        require(0 <= start <= end <= units(text) and 0 <= top <= units(text), "Invalid note coordinates")
        marks = old["paragraphMarks"].get(file)
        rows = []
        if marks:
            require(marks["sourceHash"].lower() == hashlib.sha256(text.encode()).hexdigest(),
                    "Paragraph marks refer to a different text revision")
            offsets = {}
            offset = 0
            for index, line in enumerate(text.split("\n")):
                offsets[offset] = index
                offset += units(line)+1
            require(all(x in offsets for x in marks["starts"]), "Invalid paragraph anchors")
            rows = [offsets[x] for x in marks["starts"]]
        docs[file] = dict(size=size, paper=PAPERS.index(old["backgrounds"].get(file, "snow")),
                          numbers=old["paragraphNumbers"].get(file, False), gap=int(gap),
                          marks=rows, start=start, end=end, scroll=0, top_character=top,
                          top_offset=pos.get("topOffset", 0), fingerprint=fnv(text))

    dual = old["dualPane"]
    names = list(FIXED[1:])
    if dual.get("swapped"):
        names.reverse()
    tabs = [pane([FIXED[0]]), pane(names, names.index(FIXED[2 if dual.get("activeRight") else 1]),
                                  dual.get("ratio", .5))]
    active = 1 if dual.get("selected") or old.get("activeView")=="@fixed-dual" else 0
    for w in old.get("workspaces", []):
        if not w.get("open", True):
            continue
        require(sorted(w["order"]) == list(range(len(w["files"]))), "Unknown workspace order")
        files = [available[w["files"][i].casefold()] for i in w["order"]]
        require(all(file not in FIXED for file in files), "Fixed file in free workspace")
        focus = w["order"].index(w["activeIndex"])
        if (old.get("activeView") and old["activeView"] == w["id"]) or (
                not old.get("activeView") and old.get("activeTab") == files[focus] and not dual.get("selected")):
            active = len(tabs)
        tabs.append(pane(files, focus, w["leftRatio"], w["rightRatio"]))
    for file in old.get("openTabs", []):
        if file not in FIXED and all(file not in t["files"] for t in tabs):
            if old.get("activeTab") == file and not old.get("activeView"):
                active = len(tabs)
            tabs.append(pane([available[file.casefold()]]))
    presets = {p["name"]:bounds(p) for p in old.get("windowPresets", [])}
    require(len(presets) == len(old.get("windowPresets", [])), "Duplicate window preset")
    return dict(format="SpaceNotes.Window.1", tabs=tabs, active=active, docs=docs,
                bounds=bounds(old.get("window")), presets=presets)


def pending_databases(source):
    dirty = []
    for path in (MAIN, WORDS):
        db = normal(source/path)
        journal = db.with_name(db.name+"-journal")
        require(not journal.exists() or normal(journal).stat().st_size == 0, "Hot rollback journal")
        wal = db.with_name(db.name+"-wal")
        if wal.exists() and normal(wal).stat().st_size:
            with wal.open("rb") as file:
                header = file.read(32)
            require(len(header) == 32 and int.from_bytes(header[:4], "big") in (0x377F0682, 0x377F0683),
                    "Invalid WAL header")
            size = int.from_bytes(header[8:12], "big")
            require(512 <= size <= 65536 and size & (size-1) == 0 and
                    (wal.stat().st_size-32) % (size+24) == 0, "Incomplete WAL frame")
            dirty.append(path)
    return dirty


def logical_digest(db):
    # Check all columns, including icons, deduplication keys and source bytes.
    require(db.execute("pragma integrity_check").fetchall() == [("ok",)], "Bad WAL snapshot")
    require(not db.execute("pragma foreign_key_check").fetchall(), "Broken foreign keys")
    h = hashlib.sha256()
    for name, sql in db.execute("select name,sql from sqlite_schema where type='table' order by name"):
        h.update(repr((name, sql)).encode())
        table = '"' + name.replace('"','""') + '"'
        for row in db.execute('select * from '+table+' not indexed'):
            h.update(repr(row).encode())
            h.update(b"\n")
    return h.digest()


def merge_frozen_wal(source, target, path):
    # Only SQLite on the detached install candidate may recover the WAL. Neither
    # the previous profile nor the archive is ever opened for writing.
    dbfile = normal(target/path)
    for ext in ("", "-wal"):
        require(digest(source/(str(path)+ext)) == digest(target/(str(path)+ext)), "Frozen file changed")
    with closing(sqlite3.connect(dbfile.as_uri()+"?mode=rw", uri=True)) as db:
        require(db.execute("pragma journal_mode").fetchone() == ("wal",), "Expected a WAL database")
        before = logical_digest(db)
        checkpoint = db.execute("pragma wal_checkpoint(truncate)").fetchone()
        require(checkpoint == (0,0,0), "Cannot checkpoint staged database")
    with closing(sqlite3.connect(dbfile.as_uri()+"?mode=ro&immutable=1", uri=True)) as db:
        require(logical_digest(db) == before, "WAL content changed")


def check_databases(base):
    result = {}
    for path, tables in ((MAIN, ("activity_days", "application_days", "space_days", "input_batches",
                                 "space_action_counts", "shortcut_bindings", "writing_days", "app_icons")),
                         (WORDS, ("daily_words",))):
        file = normal(base/path)
        require(file.stat().st_size > 0, "Empty database")
        for ext in ("-wal", "-journal"):
            side = file.with_name(file.name+ext)
            require(not side.exists() or normal(side).stat().st_size == 0,
                    "Pending transactions in the copy. Close writers or snapshot again.")
        with closing(sqlite3.connect(file.as_uri()+"?mode=ro&immutable=1", uri=True)) as db:
            require(db.execute("pragma integrity_check").fetchall() == [("ok",)], "Database check failed")
            require(not db.execute("pragma foreign_key_check").fetchall(), "Foreign key check failed")
            for table in tables:
                result[table] = db.execute("select count(*) from "+table).fetchone()[0]
    return result


def stage(source, target):
    source = normal(source)
    require(target.is_absolute() and target == target.resolve() and not target.exists()
            and source not in target.parents, "Refusing to overlay a profile")
    for item in (source, target):
        require(item.is_relative_to(ROOT/"private") or item.is_relative_to(ROOT/".artifacts"),
                "Only isolated copies allowed")
    if (source/MAIN).exists():
        return convert(source, target)
    # Preserve v3 fixtures in their original layout. Only a detached,
    # short-lived copy is projected onto the current directory structure.
    with tempfile.TemporaryDirectory(dir=source.parent, prefix="frozen-") as directory:
        detached = normal(Path(directory))
        for path in source.rglob("*"):
            out = detached / target_name(path.relative_to(source))
            if normal(path).is_dir():
                out.mkdir()
            else:
                require(not out.exists(), "Destination conflict")
                shutil.copy2(path, out)
                require(digest(path) == digest(out), "Frozen file changed")
        return convert(detached, target)


def convert(source, target):
    require(not (source/"Config/SpaceData/Sources.json").exists(), "Unexpected external source preferences")
    for sub in ("Config", "Data"):
        normal(source/sub)
    dirty = pending_databases(source)
    original = None if dirty else check_databases(source)
    paper = session(source)
    settings = config(source/"Config/SpaceKeys/Settings.ini")
    target.mkdir(parents=True)
    normal(target)
    count = 0
    for sub in ["Config", "Data", "Backups"]:
        tree = source/sub
        if not tree.exists():
            continue
        for file in normal(tree).rglob("*"):
            name = file.relative_to(source)
            dst = target/name
            if normal(file).is_dir():
                dst.mkdir(parents=True, exist_ok=True)
                continue
            # WAL bytes are durable. SHM contains process-local locks and
            # SQLite reconstructs it from WAL if a checkpoint is needed.
            if name in (Path(str(MAIN)+"-shm"), Path(str(WORDS)+"-shm")):
                continue
            if name == SESSION or file.name in ("SpaceNotes.lock", "activity.lock"):
                continue
            dst.parent.mkdir(parents=True, exist_ok=True)
            require(not dst.exists(), "Duplicate file")
            shutil.copy2(file, dst)
            require(digest(dst) == digest(file), "Profile verification failed")
            count += 1
    for path in dirty:
        merge_frozen_wal(source, target, path)
    result = check_databases(target)
    require(original is None or result == original, "Counts changed")
    result["checkpointed"] = len(dirty)
    # Preserve the original session and its .bak, including fields unknown to Rust.
    for name in (SESSION, Path(str(SESSION)+".bak")):
        if (source/name).is_file():
            preserved = target/"Backups/BeforeRust"/name
            preserved.parent.mkdir(parents=True, exist_ok=True)
            emit(preserved, (source/name).read_bytes())
            require(digest(preserved) == digest(source/name), "Session backup mismatch")
    emit(target/SESSION, encode(paper))
    emit(target/"Config/SpaceKeys/modes.json", encode(settings))
    require(json.loads((target/SESSION).read_text("utf-8")) == paper, "Session did not roundtrip")
    require(json.loads((target/"Config/SpaceKeys/modes.json").read_text("utf-8")) == settings, "Bad modes")
    result.update(files=count, docs=len(paper["docs"]), tabs=len(paper["tabs"]),
                  marks=sum(len(p["marks"]) for p in paper["docs"].values()), presets=len(paper["presets"]))
    emit(target/MARKER, STAMP)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    print(json.dumps(stage(args.source.absolute(), args.destination.absolute())))
