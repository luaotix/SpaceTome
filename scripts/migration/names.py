"""One-time conversion of pre-0.9 application identities. No runtime aliases."""
from collections import Counter, defaultdict
from datetime import date
from hashlib import sha256
from pathlib import Path
import json
import math
import re

from profile_io import ROOT, MAIN, WORDS, SESSION, require


def catalogue():
    # Read one versioned, non-executable data block. Previous product names
    # belong to release history, never the live schema or the application.
    text = (ROOT / "CHANGELOG.md").read_text("utf-8")
    blocks = re.findall(r"<!-- space-profile-v1 -->\n```json\n(.*?)\n```", text, re.S)
    require(len(blocks) == 1, "Missing or ambiguous upgrade table")
    data = json.loads(blocks[0])
    for section in ("directories", "files"):
        for key, name in data[section].items():
            for component in (key, name):
                require(re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", component)
                        and not component.endswith("."), "Invalid path component")
    require(set(data["directories"]) == {"SpaceKeys", "SpaceInput", "SpaceLayout", "SpaceNotes", "SpaceData"}
            and set(data["files"]) == {MAIN.name, WORDS.name, "SpaceNotes.lock", "SpaceNotes.txt",
                                       "SpaceLayout.ini", "SpaceMonitor.pending"},
            "Unexpected profile format")
    return data


OLD = catalogue()
ALIASES = {v.casefold(): brand for brand, names in OLD["applications"].items() for v in names + [brand]}
AMBIGUOUS = {key.casefold() for key in OLD["ambiguous"]}


OLD_DIR = OLD["directories"]
FILES = OLD["files"]
MAIN_FILE = MAIN.name
WORD_FILE = WORDS.name
LAYOUT = Path("Config/SpaceLayout/SpaceLayout.ini")


def target_name(path):
    parts = list(path.parts)
    offset = 2 if parts[:2] == ["Backups", "BeforeRust"] else 0
    if len(parts) >= offset + 2 and parts[offset] in ("Config", "Data"):
        group, old = parts[offset:offset+2]
        dirs = ("SpaceInput", "SpaceNotes", "SpaceData") if group == "Data" else (
            "SpaceKeys", "SpaceLayout", "SpaceNotes", "SpaceData")
        for name in dirs:
            if old == OLD_DIR[name]:
                parts[offset+1] = name
                break
    path = Path(*parts)
    if path.parent == SESSION.parent and path.name == FILES["SpaceNotes.lock"]:
        return path.with_name("SpaceNotes.lock")
    for folder, name in ((LAYOUT.parent, LAYOUT.name), (Path("Data/SpaceNotes"), "SpaceNotes.txt")):
        if path.parent == folder and path.name in (FILES[name], FILES[name] + ".bak"):
            return path.with_name(name + path.name[len(FILES[name]):])
    backup = len(parts) >= 3 and parts[0] == "Backups" and parts[1] != "BeforeRust"
    for folder, file in ((MAIN.parent, MAIN_FILE), (WORDS.parent, WORD_FILE)):
        expected = Path(*parts[:2]) / folder.relative_to(MAIN.parent) if backup else folder
        if path.parent == expected:
            for ext in ("", "-wal", "-shm", "-journal"):
                if path.name == FILES[file] + ext:
                    return path.with_name(file + ext)
    return path


def alias_periods(path):
    """Only explicit, per-conversion evidence can disambiguate generic program names."""
    if path is None:
        return {}

    def parse(pairs):
        periods = {}
        for name, span in pairs:
            key = name.casefold()
            require(key in AMBIGUOUS and key not in periods, "Unknown or duplicate legacy alias")
            require(isinstance(span, list) and len(span) == 2 and all(
                isinstance(d, str) and date.fromisoformat(d).isoformat() == d for d in span
            ) and span[0] <= span[1], "Expected an ordered pair of ISO dates")
            periods[key] = tuple(span)
        return periods

    periods = json.loads(path.read_text("utf-8-sig"), object_pairs_hook=parse)
    require(isinstance(periods, dict), "Expected a legacy alias map")
    return periods


def brand(app, day, periods):
    key = app.casefold()
    if key in AMBIGUOUS:
        span = periods.get(key)
        if not span or not span[0] <= day <= span[1]:
            return None
    return ALIASES.get(key)


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)


def add_fields(result, value):
    for k, v in value.items():
        if k in ("AppName", "DisplayName"):
            continue
        if isinstance(v, dict):
            add_fields(result.setdefault(k, {}), v)
        else:
            require(type(v) in (int, float) and math.isfinite(v), "Unrecognized application metric")
            result[k] = result.get(k, 0) + v


def normalize(apps, day, periods):
    """Re-key one day, preserving every counter when two names coincide."""
    if not isinstance(apps, dict):
        return apps
    out = {}
    for key, entry in apps.items():
        name = brand(key, day, periods)
        if name is None:
            out[key] = entry
            continue
        require(isinstance(entry, dict), "Invalid application record")
        result = out.setdefault(name.lower(), {"AppName": name.lower(), "DisplayName": name})
        add_fields(result, entry)
    return out


def daily(doc, day, periods):
    if not isinstance(doc, dict) or not isinstance(doc.get("appStats"), dict):
        return doc
    return {**doc, "appStats": normalize(doc["appStats"], day, periods)}


def update_json(text, day, periods):
    if not text:
        return text
    doc = json.loads(text)
    out = daily(doc, day, periods)
    return text if out == doc else canonical(out)


def source_snapshot(db, counts, periods):
    # Historical imports are read-only after takeover. Change only the embedded
    # daily keyboard dictionaries in this detached copy and re-link the hashes.
    links = {}
    for name, key, raw in db.execute("""SELECT name,r.sha256,content FROM raw_current r
          JOIN raw_objects USING(sha256) WHERE source='keystats' AND name='history.json'""").fetchall():
        require(sha256(raw).hexdigest() == key.lower(), "Invalid original source hash")
        source = json.loads(raw)
        require(isinstance(source, dict), "Unknown keyboard history format")
        out = {day: daily(doc, day, periods) for day, doc in source.items()}
        if source == out:
            continue
        require(not db.execute("SELECT 1 FROM raw_versions WHERE sha256=?", (key,)).fetchone()
                and db.execute("SELECT count(*) FROM raw_current WHERE sha256=?", (key,)).fetchone() == (1,),
                "Source history has other owners")
        content = canonical(out).encode()
        digest = sha256(content).hexdigest()
        if key.isupper():
            digest = digest.upper()
        db.execute("INSERT INTO raw_objects(sha256,content,byte_count) VALUES(?,?,?)", (digest, content, len(content)))
        db.execute("UPDATE raw_current SET sha256=? WHERE sha256=?", (digest, key))
        db.execute("DELETE FROM raw_objects WHERE sha256=?", (key,))
        links[(name, key.lower())] = digest
        counts["source_objects"] += 1

    for src, text in db.execute("SELECT source,snapshot_json FROM source_state").fetchall():
        data = json.loads(text)
        for item in data.get("files", []):
            path = item.get("backupPath", "")
            before = OLD["files"][MAIN.name] + " / raw_current / "
            if path.startswith(before):
                item["backupPath"] = MAIN.name + path[len(OLD["files"][MAIN.name]):]
            if src == "keystats":
                link = (item.get("name"), item.get("sha256", "").lower())
                if link in links:
                    item["sha256"] = links.pop(link)
        if data != json.loads(text):
            db.execute("UPDATE source_state SET snapshot_json=? WHERE source=?", (canonical(data), src))
    require(not links, "Source metadata is incomplete")


def history(db, tables, counts, periods):
    if "device_rows" not in tables:
        return
    for row, day, body, summary, key, anchor, base, ancestors in db.execute("""
        SELECT id, day, body, summary, digest, owner=(SELECT anchor FROM device_workspace), base, ancestors
        FROM device_rows WHERE kind='keystats'""").fetchall():
        counts["frozen_days"] += 1
        changed, small = update_json(body, day, periods), update_json(summary, day, periods)
        if (changed, small) == (body, summary):
            continue
        # Foreign revisions carry external digest references; never rewrite
        # them as local history. Only the initial, unbranched anchor can move.
        require(anchor and not base and ancestors in ("", "[]")
                and not db.execute("SELECT 1 FROM device_sent WHERE kind='keystats' AND day=?", (day,)).fetchone()
                and sha256(body.encode()).hexdigest() == key, "Cannot safely update this historical chain")
        require(not db.execute("SELECT 1 FROM device_rows WHERE base=? OR instr(ancestors,?)", (key, key)).fetchone(),
                "Another version depends on this anchor")
        digest = sha256(changed.encode()).hexdigest()
        db.execute("UPDATE device_rows SET body=?,summary=?,digest=? WHERE id=?", (changed, small, digest, row))
        counts["frozen_updated"] += 1


def application_rows(db, counts, periods):
    changed = {}
    seen = defaultdict(set)
    # Leave unrecognized executable names and their original JSON bytes alone.
    rows = defaultdict(dict)
    for day, key, text in db.execute("SELECT day,app,metrics FROM application_days"):
        tag = brand(key, day, periods)
        if tag:
            rows[day][key] = json.loads(text)
        if key.casefold() in ALIASES:
            seen[key.casefold()].add(tag)
    for day, apps in rows.items():
        out = normalize(apps, day, periods)
        if out == apps:
            continue
        db.executemany("DELETE FROM application_days WHERE day=? AND app=?", ((day, key) for key in apps))
        db.executemany("INSERT INTO application_days(day,app,metrics) VALUES(?,?,?)",
                       ((day, key, canonical(value)) for key, value in out.items()))
        counts["merged"] += len(apps) - len(out)
        counts["days"] += 1
        changed[day] = out
    for day, body, summary in db.execute(
            "SELECT day,body,summary FROM activity_days WHERE source='keystats'").fetchall():
        full, small = update_json(body, day, periods), update_json(summary, day, periods)
        if day in changed:
            home = json.loads(small)["appStats"]
            for app, entry in changed[day].items():
                require(home.get(app) == {k: v for k, v in entry.items() if not isinstance(v, (dict, list))},
                        "Application detail and overview disagree")
        if (body, summary) != (full, small):
            db.execute("UPDATE activity_days SET body=?,summary=? WHERE source='keystats' AND day=?",
                       (full, small, day))
    for day, *texts in db.execute(
            "SELECT day,input_json,record_json,home_json FROM source_days WHERE source='keystats'").fetchall():
        out = [update_json(text, day, periods) for text in texts]
        if texts != out:
            db.execute("UPDATE source_days SET input_json=?,record_json=?,home_json=? WHERE source='keystats' AND day=?",
                       (*out, day))
    return seen


def backspace_rows(db, periods):
    # Some v4 installations inherited revision triggers from the first schema.
    # A key replacement is two writes but does not add a single key press.
    stamp = "SELECT value FROM app_state WHERE key='content_revision'"
    previous = db.execute(stamp).fetchone()
    moved = 0
    for day, key, label, n in db.execute("SELECT day,app,label,presses FROM backspace_presses").fetchall():
        name = brand(key, day, periods)
        if not name or key == name.lower():
            continue
        db.execute("""INSERT INTO backspace_presses(day,app,label,presses) VALUES(?,?,?,?)
            ON CONFLICT(day,app,label) DO UPDATE SET presses=presses+excluded.presses""", (day, name.lower(), label, n))
        db.execute("DELETE FROM backspace_presses WHERE day=? AND app=? AND label=?", (day, key, label))
        moved += 1
    current = db.execute(stamp).fetchone()
    if current == previous:
        return
    triggers = {row[0] for row in db.execute(
        "SELECT name FROM sqlite_schema WHERE type='trigger' AND tbl_name='backspace_presses'")}
    expected = {"dirty_backspace_presses_" + op for op in ("INSERT", "UPDATE", "DELETE")}
    require(triggers == expected and moved and previous and previous[0].isdigit()
            and current == (str(int(previous[0]) + 2 * moved),), "Unexpected change to input revision")
    db.execute("UPDATE app_state SET value=? WHERE key='content_revision'", previous)


def icons(db, seen, install):
    for key, status in db.execute("SELECT app_id,status FROM app_icons ORDER BY app_id").fetchall():
        app = key.casefold()
        if app not in ALIASES or (app in AMBIGUOUS and seen[app] != {ALIASES[app]}):
            continue
        name = ALIASES[app]
        if key == name.lower():
            continue
        target = db.execute("SELECT status FROM app_icons WHERE app_id=?", (name.lower(),)).fetchone()
        if target and (target[0] == "ready" or status != "ready"):
            db.execute("DELETE FROM app_icons WHERE app_id=?", (key,))
        else:
            if target:
                db.execute("DELETE FROM app_icons WHERE app_id=?", (name.lower(),))
            folder = install if name in ("SpaceTome", "SpaceTransfer", "SpaceWindLink") else install / "Modules" / name
            db.execute("UPDATE app_icons SET app_id=?,source_path=? WHERE app_id=?",
                       (name.lower(), str(folder / (name + ".exe")) if status == "ready" else "", key))


def convert_database(db, install, periods):
    tables = {r[0] for r in db.execute("SELECT name FROM sqlite_schema WHERE type='table'")}
    counts = Counter()
    if "monitor_meta" in tables:
        db.execute("UPDATE monitor_meta SET key='space_monitor_receipt' WHERE key=?", (OLD["receipt"],))
    source_snapshot(db, counts, periods)
    history(db, tables, counts, periods)
    seen = application_rows(db, counts, periods)
    backspace_rows(db, periods)
    icons(db, seen, install)
    return counts
