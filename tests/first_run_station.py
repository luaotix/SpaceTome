"""First launch and program-only upgrade. No existing profile or desktop input."""
from contextlib import closing, contextmanager
from pathlib import Path
from zipfile import ZipFile
import hashlib
import json
import os
import shutil
import sqlite3
import sys
import time
import urllib.parse
import uuid

from desktop import Child, c, w, find, get_child, get_pid, post, text, u, visible
from pairs_station import ARTIFACTS, ROOT, _api, _check, _launch, begin, editions
from daily_station import server, stage_programs
from SpaceData.packed import decode
from devices import MAIN, write_day, writing
from portable import APP, MARKER, REQUEST, programs
from transfer_station import contain_test_processes

HOST, PANEL = "SpaceTome.Host", "SpaceTome.Launcher"
OLD, NEW = "第一次 使用 #1", "升级到 新目录"
MODE = "SpaceKeys/modes.json"


def stage(work, packages):
    assert work.resolve().parent == ARTIFACTS
    if packages:
        release = Path(packages[0])
        assert release.resolve() == release and release.parent == ROOT / ".artifacts/packages"
        editions.verify()
        for name in editions.EXES:
            assert (release / name).read_bytes() == (editions.BIN / name).read_bytes()
        required = {APP + name: path for name, path in programs(release, "Desktop").items()}
    for name, fresh in [(OLD, True), (NEW, False)]:
        target = work / name
        if packages:
            archive = Path(packages[1 if fresh else 2])
            assert archive.resolve() == archive and archive.parent == ROOT / ".artifacts/packages"
            with ZipFile(archive) as z:
                paths = set(z.namelist())
                extras = {APP + "使用说明.txt", APP + REQUEST} if fresh else {APP + "程序更新说明.txt"}
                assert paths == required.keys() | extras | {APP + "Modules/SHA256SUMS.txt"}
                assert len({p.casefold() for p in paths}) == len(z.namelist())
                for member in paths:
                    assert member.startswith(APP) and ":" not in member and "\\" not in member
                    assert (target / member).resolve().is_relative_to(target / "SpaceTome")
                    parts = member.casefold().split("/")
                    assert not {"profile", "config", "backups", "trial", "settings", "runtime"} & set(parts)
                    assert not member.lower().endswith((".db", ".settings", ".jilu", ".sqlite", ".dmp"))
                for member, path in required.items():
                    assert z.read(member) == path.read_bytes()
                if fresh:
                    assert z.read(APP + REQUEST) == MARKER
                    guide = z.read(APP + "使用说明.txt").decode("utf-8-sig")
                    assert "Shift＋空格" in guide and "Ctrl＋空格" not in guide
                z.extractall(target)
        else:
            root = target / "SpaceTome"
            stage_programs(root)
            if fresh:
                (root / REQUEST).parent.mkdir()
                (root / REQUEST).write_bytes(MARKER)


def wait(test, label, timeout=16):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        result = test()
        if result:
            return result
        time.sleep(.05)
    raise AssertionError(label)


def owned(cls, process):
    handle = find(cls, "SpaceTome" if cls == "#32770" else None)
    if handle:
        pid = w.DWORD()
        get_pid(handle, c.byref(pid))
        if pid.value == process.pid:
            return handle
    return 0


def warning(proc):
    dialog = owned("#32770", proc)
    if dialog and visible(dialog) and get_child(dialog, 65535):
        return dialog, text(get_child(dialog, 65535))


def reject(root, expected, *flags):
    proc = Child(root / "SpaceTome.exe", *flags)
    dialog, message = wait(lambda: warning(proc), "missing startup warning")
    _check(post(dialog, 0x10, 0, 0))
    assert proc.wait(8) not in (0, None) and expected in message, message
    assert not (root / "Trial").exists() and not find(HOST, None)


@contextmanager
def launch(root, fresh, *flags):
    profile = root / "Profile"
    ident = hashlib.sha256(str(profile).upper().encode()).hexdigest().upper()[:16]
    proc = Child(root / "SpaceTome.exe", *flags)
    prop = _api(u, "GetPropW", w.HANDLE, w.HWND, w.LPCWSTR)

    def ready():
        if msg := warning(proc):
            raise AssertionError(msg[1])
        assert proc.poll() is None, proc.poll()
        host, panel = owned(HOST, proc), owned(PANEL, proc)
        # The isolated station intentionally never registers system hotkeys.
        if not (host and panel and prop(panel, "SpaceTome.Launcher.ThemePaper")):
            return
        if fresh and not visible(panel):
            return
        try:
            info = json.loads((profile / "Runtime/activity.json").read_bytes())
            url = urllib.parse.urlsplit(info["url"])
            assert info["profile"] == ident and url.hostname == "127.0.0.1" and url.scheme == "http"
            client = server.Client(info["url"])
            health = client.get("/health")
            assert health["profile"] == ident and health["pid"] == info["pid"]
            if client.get("/api/activity/monitor?since=1")["status"]["running"]:
                return host, panel, client
        except (OSError, ValueError):
            return

    try:
        host, panel, client = wait(ready, "daily host, panel, statistics and monitor")
        assert bool(visible(panel)) == fresh
        assert not (root / "FirstRun").exists() and not (root / "Trial").exists()
        assert not (profile / "Config").exists()
        assert (profile / ".space-rust-daily-v1").read_bytes() == MARKER
        yield host, client
    finally:
        if host := owned(HOST, proc):
            _check(post(host, 0x8001, 108, 0))
            assert proc.wait(18) == 0


def identity(profile):
    with closing(sqlite3.connect((profile / MAIN).as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("PRAGMA quick_check").fetchall() == [("ok",)]
        assert db.execute("PRAGMA foreign_key_check").fetchall() == []
        return db.execute("SELECT family,local FROM device_workspace").fetchone()


def exercise():
    work = begin("first")
    contain_test_processes()
    os.environ["SPACE_TEST_MONITOR"] = "synthetic"
    os.environ["PATH"] = str(Path(os.environ["SystemRoot"]) / "System32")
    old, new = (work / n / "SpaceTome" for n in (OLD, NEW))
    original, updated = old / "Profile", new / "Profile"
    reject(old, "首次使用", "--daily")
    reject(new, "缺少 Profile")
    assert not original.exists() and not updated.exists()
    assert (old / REQUEST).read_bytes() == MARKER
    print("PASS no initialization by --daily or an update package")
    with launch(old, True) as (host, client):
        initial = decode(original)
        assert MODE not in initial and "SpaceData/Sources.json" not in initial
        assert not json.loads(initial.get("SpaceClip.json", b"{}")).get("recording", False)
        assert not client.get("/api/activity")["sources"]["writing"]["days"]
        write_day(client, 271)
        assert writing(client)["words"] == 271
        _check(post(host, 0x8001, 47, 0))
        modes = wait(lambda: decode(original).get(MODE), "consolidated setting was not saved")
    print("PASS first manual launch opens the panel, records activity and saves a preference")
    device = identity(original)
    assert device and all(len(s) == 32 for s in device)
    note = Path("Data/SpaceNotes/保留这篇.md")
    (original / note).write_bytes(b"synthetic document\n")
    with launch(old, False) as (_, client):
        assert writing(client)["words"] == 271
    assert identity(original) == device
    assert decode(original)[MODE] == modes

    # Reproduce the documented offline upgrade, including hidden files.
    shutil.copytree(original, updated)
    def contents(folder):
        return {p.relative_to(folder): hashlib.sha256(p.read_bytes()).digest()
                for p in folder.rglob("*") if p.is_file()}
    before = contents(original)
    assert contents(updated) == before
    with launch(new, False, "--daily") as (_, client):
        assert writing(client)["words"] == 271
        assert decode(updated)[MODE] == modes
        assert (updated / note).read_bytes() == b"synthetic document\n"
    assert identity(updated) == device and contents(original) == before
    print("PASS program-only upgrade preserves identity, activity, settings and notes")

    (old / REQUEST).parent.mkdir()
    (old / REQUEST).write_bytes(MARKER)
    reject(old, "已有 Profile")
    assert contents(original) == before
    (updated / MAIN).rename(updated / "saved.db")
    reject(new, "迹录主库")
    assert not (updated / MAIN).exists() and (updated / "saved.db").is_file()
    updated.rename(new / "saved")
    reject(new, "缺少 Profile")
    assert not updated.exists()
    print("PASS mixed package and missing data cannot silently start over")


if __name__ == "__main__":
    if not __debug__ or editions.EDITION != "Desktop":
        raise RuntimeError("Desktop build and assertions required")
    if len(sys.argv) == 2:
        exercise()
    else:
        assert len(sys.argv) == 1 or (len(sys.argv) == 5 and sys.argv[1] == "--packages")
        work = ARTIFACTS / ("pairs-first-" + uuid.uuid4().hex)
        work.mkdir()
        stage(work, sys.argv[2:])
        log = work / "result.log"
        try:
            _launch(sys.executable, ["-B", str(Path(__file__).resolve()), str(work)], timeout=145)
        finally:
            if log.is_file():
                print(log.read_text("utf8"), flush=True)
        assert "PASS mixed package" in log.read_text("utf8")
