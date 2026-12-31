"""Lose and restore the web listener without restarting a synthetic daily installation."""
import ctypes as c
from ctypes import wintypes as w
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from datetime import date
import hashlib
import json
import msvcrt
import os
from pathlib import Path
import socket
import sqlite3
import sys
import time
from urllib.error import HTTPError
from urllib.parse import urlsplit
from uuid import uuid4

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from daily_station import EXES, prepare, server
from desktop import Child, find, get_child, get_pid, get_rect, post, text, u, visible
from pairs_station import ARTIFACTS, _api, _check, _launch, begin, editions


def run():
    # Never run against a release, migration snapshot or supplied profile.
    assert editions.EDITION == "Desktop" and server.BIN.is_relative_to(editions.TARGET)
    work = ARTIFACTS / ("pairs-http-" + uuid4().hex)
    work.mkdir(parents=True)
    prepare(work)
    result = work / "result.log"
    try:
        # Two outages, including the real 60-second playback checkpoint.
        _launch(sys.executable, ["-B", str(Path(__file__).resolve()), str(work)], timeout=180)
    finally:
        if result.is_file():
            print(result.read_text("utf8"), flush=True)
    assert "PASS HTTP recovery" in result.read_text("utf8")


def tab_handoff(original, section='monitor-apps'):
    # Reuse the original page's client and Origin after a same-port restart.
    with ThreadPoolExecutor(max_workers=2) as pool:
        page = pool.submit(original.get, "/api/tab/wait", {})
        search = pool.submit(original.get, "/api/tab/find?opening=1", {})
        ticket = page.result(3)
        tab = ticket["tab"]
        route = pool.submit(original.get, f"/api/tab/ready?probe={ticket['probe']}&tab={tab}", {})
        assert search.result(3) == tab
        assert original.get(f"/api/tab/finish?tab={tab}&section={section}", {}) is True
        assert route.result(3) == section


def exercise():
    work = begin("http")
    profile = work / "Profile"
    assert profile.resolve() == profile and (work / "prepared").read_text() == "daily-private"
    ident = hashlib.sha256(str(profile).upper().encode()).hexdigest().upper()[:16]
    database = profile / "Data/SpaceData/SpaceData.db"
    pending = profile / "Data/SpaceInput/Pending"
    pending.mkdir(exist_ok=True, parents=True)
    disabled = profile / "Runtime/http-disabled"
    advert = profile / "Runtime/activity.json"
    disabled.touch(exist_ok=False)
    assert not advert.exists()

    kernel = c.WinDLL("kernel32", use_last_error=True)
    pipe_pid = _api(kernel, "GetNamedPipeServerProcessId", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))
    open_proc = _api(kernel, "OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)
    image = _api(kernel, "QueryFullProcessImageNameW", w.BOOL, w.HANDLE, w.DWORD, w.LPWSTR, c.POINTER(w.DWORD))
    join = _api(kernel, "WaitForSingleObject", w.DWORD, w.HANDLE, w.DWORD)
    close = _api(kernel, "CloseHandle", w.BOOL, w.HANDLE)
    code = _api(kernel, "GetExitCodeProcess", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))
    prop = _api(u, "GetPropW", w.HANDLE, w.HWND, w.LPCWSTR)
    _api(u, "SetThreadDpiAwarenessContext", w.HANDLE, w.HANDLE)(-4)
    handles = {}

    def keep(pid, exe):
        path = work / "Modules" / EXES[exe]
        assert path.resolve() == path
        handle = _check(open_proc(0x101000, False, pid))
        handles[exe] = handle
        buf = c.create_unicode_buffer(32768)
        size = w.DWORD(len(buf))
        _check(image(handle, 0, buf, c.byref(size)))
        assert Path(buf.value) == path
        return pid

    def window_pid(hwnd):
        pid = w.DWORD()
        _check(get_pid(hwnd, c.byref(pid)))
        return pid.value

    def rejected_probe(name, request, pid=None):
        try:
            channel = open(rf"\\.\pipe\{name}.v1.{ident}", "r+b", buffering=0)
        except OSError:
            return None
        with channel:
            owner = w.DWORD()
            if not pipe_pid(msvcrt.get_osfhandle(channel.fileno()), c.byref(owner)):
                return None
            if pid is None:
                keep(owner.value, "SpaceData.exe")
            else:
                assert owner.value == pid
            try:
                channel.write(request)
                assert channel.read(1) != b"\x01", (name, "accepted an unrelated process")
            except OSError:
                pass
            return owner.value

    def connect():
        return closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True))

    def traffic(db):
        return db.execute("select sum(up),sum(down) from monitor_days").fetchone()

    with connect() as db:
        initial = traffic(db)
    monitor_session = None

    def receipt():
        nonlocal monitor_session
        with connect() as db:
            db.execute("begin")
            row = db.execute("select value from monitor_meta where key='space_monitor_receipt'").fetchone()
            if not row:
                return None
            version, owner, seq, digest = row[0].split("-")
            assert version == "v2" and len(digest) == 64 and owner
            if monitor_session is None:
                monitor_session = owner
            assert owner == monitor_session
            n = int(seq)
            assert traffic(db) == (initial[0] + n*11, initial[1] + n*22)
            return n

    session = uuid4().hex
    batches = 0

    def batch(replay=False):
        nonlocal batches
        if not replay:
            batches += 1
        keys = {"D": 2}
        clicks = [1, 0, 0, 0, 0]
        data = dict(session=session, sequence=batches, day=date.today().isoformat(),
                    keys=keys, physical=keys, clicks=clicks, hourKeys=[2]+[0]*23, hourClicks=[1]+[0]*23,
                    apps={"fixture": dict(keys=keys, physical=keys, clicks=clicks)})
        path = pending / f"{session}-{batches:016}.json"
        tmp = path.with_suffix(".stage")
        tmp.write_text(json.dumps(data), encoding="utf8")
        tmp.rename(path)
        wait(lambda: rejected_probe("SpaceTome.Flush", b"\x01", proc.pid), "protected flush pipe")
        _check(post(host, 0x8001, 114, 0))
        wait(lambda: not path.exists(), "host checkpoint receipt")
        assert not path.exists()
        with connect() as db:
            rows = db.execute("select sequence from input_batches where session=? order by sequence", (session,))
            assert [seq for seq, in rows] == list(range(1, batches+1))
            keys, clicks = db.execute("""select sum(json_extract(body,'$.keyPresses')),
                sum(json_extract(body,'$.leftClicks')) from activity_days where source='keystats'""").fetchone()
            assert (keys, clicks) == (2*batches, batches)

    def alive():
        assert proc.poll() is None
        for exe, handle in handles.items():
            assert join(handle, 0) == 258, (exe, "unexpected restart")

    def wait(test, label, timeout=7):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            alive()
            if result := test():
                return result
            time.sleep(.05)
        raise TimeoutError(label)

    def outage(label):
        # Request a real host checkpoint every five seconds. No system input.
        start = time.monotonic()
        before = receipt()
        for i in range(7):
            while time.monotonic() < start + i*5:
                alive()
                assert not advert.exists()
                time.sleep(.1)
            assert not advert.exists()
            wait(lambda: rejected_probe("SpaceInput", b"RDY1", data), "data readiness")
            assert window_pid(find("SpaceMonitor.Readings", None)) == monitor
            batch()
        wait(lambda: not advert.exists() and receipt() >= before + 2, "two monitor commits", 10)
        batch(replay=True)
        print("PASS", label, "input receipts", batches, "monitor receipts", receipt())

    generations = set()

    def resume():
        disabled.unlink()
        def online():
            if not advert.exists():
                return None
            info = json.loads(advert.read_bytes())
            assert info["pid"] == data and info["profile"] == ident
            url = urlsplit(info["url"])
            assert url.hostname == "127.0.0.1" and url.scheme == "http" and url.port
            client = server.Client(info["url"])
            health = client.get("/health")
            assert all(health[k] == info[k] for k in ("profile", "pid", "generation"))
            generation = info["generation"]
            assert isinstance(generation, str) and generation and generation not in generations
            generations.add(generation)
            return client
        return wait(online, "HTTP rebind", 13)

    def disable():
        disabled.touch(exist_ok=False)
        wait(lambda: not advert.exists(), "withdraw stale endpoint")

    def show_panel(refresh=False, *, restored=False):
        main = wait(lambda: find("SpaceTome.Launcher", None), "panel")
        assert window_pid(main) == proc.pid
        _check(post(main, 0x312, 1, 0x200004))
        wait(lambda: visible(main), "panel open")
        if refresh:
            # The short same-port outage returns to the stale overview.
            # Sending F4 a second time would leave it before the refresh click.
            if not restored:
                wait(lambda: prop(main, "SpaceTome.Fixture.View") == 1, "fresh home")
                query = get_child(main, 700)
                assert query and window_pid(query) == proc.pid
                _check(post(query, 0x100, 0x73, 1))
                _check(post(query, 0x101, 0x73, 0xC0000001))
            wait(lambda: prop(main, "SpaceTome.Fixture.View") == 2,
                 "restored overview" if restored else "overview")
            box = w.RECT()
            _check(get_rect(main, c.byref(box)))
            point = round(196 * box.right / 828) + (round(611 * box.bottom / 640) << 16)
            _check(post(main, 0x201, 1, point))
            _check(post(main, 0x202, 0, point))
        return main

    def counts(main):
        return tuple(prop(main, "SpaceTome.Fixture." + name) for name in ("Keys", "Clicks"))

    def close_panel(main):
        _check(post(main, 0x10, 0, 0))
        wait(lambda: not visible(main), "close panel")

    def recovered(client, manual=False):
        alive()
        state = client.get("/api/activity/monitor")
        assert state["status"]["running"] and state["status"]["pid"] == monitor
        totals = [sum(row[key] or 0 for row in state["days"]) for key in ("up", "down")]
        assert totals[0] > initial[0] and (totals[0]-initial[0])*2 == totals[1]-initial[1]
        panel = client.get("/api/activity/panel", {})
        assert (panel["keys"], panel["clicks"][1]) == (batches*2, batches)
        # Re-query via the actual host's cached endpoint, not just our HTTP client.
        main = show_panel(refresh=manual, restored=manual)
        expected = (panel["todayKeys"], panel["clicks"][0])
        # A quick reopen retains the existing 30-second refresh interval.
        started = time.monotonic()
        try:
            wait(lambda: visible(main) and counts(main) == expected,
                 "refreshed panel", 8 if manual else 38)
        except TimeoutError:
            print("panel", visible(main), counts(main), "expected", expected)
            raise
        print("PASS panel", "manual" if manual else "scheduled", expected,
              round(time.monotonic() - started, 1), "s")
        close_panel(main)
        _check(post(host, 0x8001, 53, 0))
        net = wait(lambda: find("SpaceMonitor.Network", None), "network window")
        assert window_pid(net) == proc.pid
        wait(lambda: visible(net) and "今日 1 项" in text(net), "live network")
        for x, y in [(192, 186), (340, 232)]:
            box = w.RECT()
            _check(get_rect(net, c.byref(box)))
            point = round(x * box.right / 396) + (round(y * box.bottom / 568) << 16)
            _check(post(net, 0x201, 1, point))
            _check(post(net, 0x202, 0, point))
        wait(lambda: "总计 1 项" in text(net), "HTTP traffic history", 12)
        _check(post(net, 0x100, 27, 0))
        wait(lambda: not visible(net), "close app network")

    os.environ.update(SPACE_TEST_HTTP="recovery", SPACE_TEST_MONITOR="synthetic",
                      PATH=str(Path(os.environ["SystemRoot"]) / "System32"))
    proc = Child(work / "SpaceTome.exe")
    host = 0
    try:
        host = wait(lambda: find("SpaceTome.Host", None), "installed host")
        assert window_pid(host) == proc.pid
        data = wait(lambda: rejected_probe("SpaceInput", b"RDY1"), "pipe-only service readiness", 12)
        readout = wait(lambda: find("SpaceMonitor.Readings", None), "independent monitor")
        monitor = keep(window_pid(readout), "SpaceMonitor.exe")
        wait(receipt, "initial monitor commit")
        outage("initial bind failure")
        first = resume()
        recovered(first)
        disable()
        outage("listener lost while running")
        with connect() as db:
            duration = db.execute("select sum(end-start) from sound_spans where app='http-fixture'").fetchone()[0]
            assert duration and duration >= 40, ("missing 60s playback checkpoint", duration)
            assert db.execute("select value from app_state where key='sound_update'").fetchone()
        stale = show_panel(refresh=True)
        time.sleep(.4)
        assert counts(stale) == (14, 7) and not advert.exists()
        close_panel(stale)
        second = resume()
        assert second.url == first.url
        tab_handoff(first)
        tab_handoff(first, 'clipboard-overview')
        recovered(second, manual=True)
        print("PASS same port, fresh generation and original page protocol, playback seconds", duration)
        disable()
        with socket.socket() as occupied:
            occupied.bind(("127.0.0.1", urlsplit(second.url).port))
            occupied.listen()
            batch()
            third = resume()
            assert third.url != second.url
            try:
                third.get("/api/tab/find", {}, headers={"Origin": second.url})
                raise AssertionError("stale origin accepted")
            except HTTPError as ex:
                assert ex.code == 403
            recovered(third)
        edit = dict(version=1, date="2025-05-01", words=573, durationMinutes=None, expected=None)
        assert third.get("/api/writing/day", edit)["mode"] == "saved"
        assert third.get("/api/activity")["sources"]["writing"]["days"][0]["words"] == 573
        disable()
        batch()
        alive()
        _check(post(host, 0x8001, 108, 0))
        assert proc.wait(12) == 0
        for exe, handle in handles.items():
            result = w.DWORD()
            assert join(handle, 3000) == 0, exe
            _check(code(handle, c.byref(result)))
            assert result.value == 0, (exe, result.value)
        assert not advert.exists() and not list(pending.glob("*"))
        assert receipt() and not (database.parent / "SpaceMonitor.pending").exists()
        print("PASS HTTP recovery, port change, stale-origin rejection, writing save and offline shutdown")
    finally:
        if proc.poll() is None:
            if host:
                post(host, 0x8001, 108, 0)
            if proc.wait(8) is None:
                proc.kill()
                proc.wait(3)
        for handle in handles.values():
            close(handle)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run with asserts enabled")
    exercise() if len(sys.argv) > 1 else run()
