"""Upgrade a stopped, backed up profile to a new directory. Never install in place."""
import argparse
from collections import Counter, defaultdict
from contextlib import closing
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess

from convert_profile import check_databases, pending_databases
from profile_io import MAIN, MARKER, ROOT, SESSION, STAMP, WORDS, digest, emit, normal, require
from names import (ALIASES, FILES, LAYOUT, MAIN_FILE, OLD, OLD_DIR, WORD_FILE,
                   alias_periods, canonical, convert_database, target_name)


def notes(raw):
    text = raw.decode("utf-8-sig")
    data = json.loads(text)
    require(data["format"] == OLD["noteFormat"], "Unexpected note session format")
    # Preserve byte-level spelling, whitespace, BOM and the user's own words.
    match = re.search(r'"format"\s*:\s*"([^"]+)"', text)
    require(match and match[1] == data["format"], "Missing note format header")
    updated = text[:match.start(1)] + "SpaceNotes.Window.1" + text[match.end(1):]
    require(json.loads(updated) == {**data, "format": "SpaceNotes.Window.1"}, "Session content changed")
    return updated.encode("utf-8-sig" if raw.startswith(b"\xef\xbb\xbf") else "utf-8")


def layout(raw, install):
    require(raw.startswith(b"\xff\xfe"), "Expected UTF-16LE layout")
    lines = raw.decode("utf-16-le").splitlines(keepends=True)
    starts = [i for i, line in enumerate(lines) if line.lstrip("\ufeff ").startswith("[")] + [len(lines)]
    for start, end in zip(starts, starts[1:]):
        fields = {}
        for i in range(start + 1, end):
            key, sep, data = lines[i].partition("=")
            if sep and key in ("Class", "Path", "Exe"):
                fields[key] = (i, bytes.fromhex(data).decode("utf-8"))
        if not fields:
            continue
        require({"Class", "Path", "Exe"} <= fields.keys(), "Incomplete window identity in layout section")
        identity = fields["Class"][1]
        file = Path(fields["Path"][1])
        previous = identity == OLD["noteClass"] or (
            identity.startswith("WindowsForms10.Window.") and len(file.parts) >= 3
            and file.parts[-3].lower() == "modules" and file.parts[-2].lower() in ("desktopnext", OLD_DIR["SpaceNotes"].lower()))
        if not previous or ALIASES.get(file.stem.casefold()) != "SpaceNotes":
            continue
        for key, val in {"Class": "SpaceNotes.Window", "Path": str(install/"Modules/SpaceNotes/SpaceNotes.exe"),
                         "Exe": "SpaceNotes.exe"}.items():
            i = fields[key][0]
            line = lines[i]
            lines[i] = key + "=" + val.encode().hex().upper() + line[len(line.rstrip("\r\n")):]
    return "".join(lines).encode("utf-16-le")


def files(folder):
    for path in normal(folder).iterdir():
        if normal(path).is_dir():
            yield path
            yield from files(path)
        else:
            yield path


def copy_profile(source, target, install):
    require(normal(source/MARKER).read_bytes() == OLD["stamp"].encode(), "Unexpected profile version")
    require(not (source/"Runtime"/FILES["SpaceMonitor.pending"]).exists(), "Uncommitted monitor journal")
    for root in ("Data", "Config"):
        require(not any((source/root/name).exists() for name in OLD_DIR), "Mixed profile formats")
    pending = source/"Data"/OLD_DIR["SpaceInput"]/"Pending"
    require(not pending.exists() or not any(normal(pending).iterdir()), "Unsubmitted input")
    require(target.is_absolute() and target == target.resolve() and not target.exists()
            and source != target and source not in target.parents, "A separate, empty destination is required")
    normal(target.parent)
    target.mkdir()
    originals = {}
    for path in files(source):
        rel = path.relative_to(source)
        dest = target_name(rel)
        if path.is_dir():
            (target/dest).mkdir()
            continue
        originals[rel] = digest(path)
        if rel == Path(MARKER) or dest == Path("Runtime/activity.json"):
            continue
        if dest.name in (MAIN_FILE+"-shm", WORD_FILE+"-shm") and (dest.parts[0] in ("Data", "Backups")):
            continue
        if dest in (SESSION, SESSION.with_name(SESSION.name + ".bak")):
            emit(target/dest, notes(path.read_bytes()))
        elif dest in (LAYOUT, LAYOUT.with_name(LAYOUT.name + ".bak")):
            emit(target/dest, layout(path.read_bytes(), install))
        else:
            require(not (target/dest).exists(), "Two files have the same destination")
            shutil.copy2(path, target/dest)
            require(digest(target/dest) == originals[rel], "Profile copy changed")
    return originals


def audit(db):
    # Exclude exactly the columns whose representations change, but compare
    # every untouched table and all numeric application counters by day.
    require(db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
            and not db.execute("PRAGMA foreign_key_check").fetchone(), "Database check failed")
    state = {}
    def record(name, rows):
        h = sha256()
        for row in rows:
            h.update(repr(row).encode())
            h.update(b"\n")
        state[name] = h.digest()
    queries = {
        "application_days": None, "backspace_presses": None, "app_icons": None,
        "source_state": "SELECT source FROM source_state",
        "raw_objects": "SELECT count(*) FROM raw_objects",
        "raw_current": "SELECT source,name,captured_at,modified_at FROM raw_current",
        "source_days": "SELECT source,day,context FROM source_days",
        "activity_days": "SELECT source,day,revision FROM activity_days",
        "device_rows": "SELECT id,batch,owner,kind,day,zone,ancestors,base,quarantine FROM device_rows",
        "monitor_meta": "SELECT value FROM monitor_meta ORDER BY value"
    }
    for name, in db.execute("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name"):
        sql = queries.get(name, 'SELECT * FROM "' + name.replace('"', '""') + '"')
        if sql:
            record(name, db.execute(sql))
    for table, columns in (("source_days", "input_json,record_json,home_json"), ("activity_days", "body,summary"),
                           ("device_rows", "body,summary")):
        if table not in state:
            continue
        kind = "kind" if table == "device_rows" else "source"
        sql = f"SELECT day,{columns} FROM {table} WHERE {kind}!='keystats' ORDER BY day"
        record(table+"-other", db.execute(sql))
    record("backspace", db.execute("SELECT day,label,sum(presses) FROM backspace_presses GROUP BY day,label ORDER BY day,label"))
    return state


def counters(rows):
    # Keep the physical, logical and raw key maps separate. Unknown third-party
    # metadata is not a count, so it is never rewritten or added.
    result = defaultdict(Counter)
    def accumulate(dst, prefix, entry):
        for k, v in entry.items():
            if isinstance(v, dict):
                accumulate(dst, prefix+(k,), v)
            elif type(v) in (float, int):
                dst[prefix+(k,)] += v
    for day, item in rows:
        accumulate(result[day], (), item)
    return result


def copy_state(db):
    state = audit(db)
    def snapshot(name, rows):
        result = counters(rows)
        state[name] = sha256(repr(sorted((d, sorted(c.items())) for d, c in result.items())).encode()).digest()
    snapshot("app-days", ((d, json.loads(v)) for d, v in db.execute("SELECT day,metrics FROM application_days")))
    for table, columns in (("source_days", ["input_json", "record_json", "home_json"]), ("activity_days", ["body", "summary"]),
                           ("device_rows", ["body", "summary"])):
        if table not in state:
            continue
        kind = "kind" if table == "device_rows" else "source"
        for col in columns:
            h = sha256()
            def entries():
                for day, text in db.execute(f"SELECT day,{col} FROM {table} WHERE {kind}='keystats' ORDER BY day"):
                    doc = json.loads(text) if text else {}
                    apps = doc.pop("appStats", {}) or {}
                    h.update(canonical([day, doc]).encode())
                    for entry in apps.values():
                        if isinstance(entry, dict):
                            yield day, entry
            snapshot(table + "-" + col, entries())
            state[table + "-totals-" + col] = h.digest()
    return state


def upgrade_db(path, install, periods):
    with closing(sqlite3.connect(normal(path).as_uri()+"?mode=rw", uri=True)) as db:
        db.execute("PRAGMA foreign_keys=ON")
        db.execute("PRAGMA secure_delete=ON")
        require(db.execute("PRAGMA user_version").fetchone() == (4,), "Expected a v4 activity store")
        with db:
            db.execute("BEGIN IMMEDIATE")
            before = copy_state(db)
            result = convert_database(db, install, periods)
            after = copy_state(db)
            changed = sorted(k for k in before.keys() | after.keys() if before.get(k) != after.get(k))
            require(not changed, "Counters or protected tables changed: " + ", ".join(changed))
        require(not db.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchone()[0], "Cannot drain database journal")
    return result


def upgrade_backup(folder, install, periods):
    manifest = normal(folder/"manifest.json")
    data = json.loads(manifest.read_bytes())
    main, words = folder/MAIN_FILE, folder/"WindInput"/WORD_FILE
    require(digest(main).upper() == data["main"].upper(), "Backup checksum failed")
    if data.get("words"):
        require(digest(words).upper() == data["words"].upper(), "Backup word checksum failed")
    else:
        require(not words.exists(), "Unexpected word store")
    require(not any(folder.rglob("*-wal")) and not any(folder.rglob("*-journal")), "Backup still has a journal")
    result = upgrade_db(main, install, periods)
    data["main"] = digest(main).upper()
    manifest.write_text(canonical(data), encoding="utf-8")
    require(json.loads(manifest.read_bytes())["main"] == digest(main).upper(), "Invalid upgraded manifest")
    return result


def upgrade(source, target, install, service, *, periods_file=None):
    periods = alias_periods(periods_file)
    normal(source)
    # Cargo uses hard links for build outputs. Only ordinary data files must
    # have one link. Accept a verifier built or unpacked in this checkout.
    require(service == service.resolve(strict=True) and service.name == "SpaceData.exe"
            and any(service.is_relative_to(ROOT / part) for part in ("target", ".artifacts"))
            and service.is_file(), "An isolated SpaceData executable is required")
    require(install.is_absolute() and install.resolve() == install, "Invalid program location")
    require(any(target.is_relative_to(ROOT / folder) for folder in (".artifacts", "private")),
            "Use isolated staging in this checkout")
    originals = copy_profile(source, target, install)
    result = Counter()
    for file in pending_databases(target):
        with closing(sqlite3.connect((target/file).as_uri()+"?mode=rw", uri=True)) as db:
            require(db.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchone() == (0, 0, 0),
                    "Cannot drain staged journal")
    result.update(upgrade_db(target/MAIN, install, periods))
    if (target/"Backups").is_dir():
        for folder in (target/"Backups").iterdir():
            if folder.name == "BeforeRust" or not folder.is_dir():
                continue
            upgrade_backup(folder, install, periods)
            result["backups"] += 1
    check_databases(target)
    verified = subprocess.run([service, "--profile", target, "--verify"], creationflags=subprocess.CREATE_NO_WINDOW,
                              stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=60)
    require(verified.returncode == 0, "SpaceData rejected the staged store")
    require({p.relative_to(source):digest(p) for p in files(source) if p.is_file()} == originals,
            "Source changed while staging")
    emit(target/MARKER, STAMP)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("source", "target", "install", "service"):
        parser.add_argument("--"+flag, type=Path, required=True)
    parser.add_argument("--alias-periods", dest="periods_file", type=Path,
                        help="Optional JSON date ranges for confirmed ambiguous legacy application names")
    print(canonical(upgrade(**vars(parser.parse_args()))))
