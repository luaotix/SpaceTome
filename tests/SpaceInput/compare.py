"""Run real hook removal tests or an opt-in KeyStats 1.57 comparison.
Only generated test data is accepted, on a private noninteractive Windows station.
"""
from contextlib import closing, contextmanager, nullcontext
from pathlib import Path
import argparse
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import os
import shutil
import sqlite3
import statistics
import subprocess
import sys
import threading
import time
import uuid

HERE = Path(__file__).resolve().parent
TESTS = HERE.parent
PROBE = HERE / "KeyStatsProbe.cs"
FIXTURE = HERE / "FixtureWindow.cs"
sys.path[:0] = [str(TESTS), str(TESTS / "SpaceData")]
from pairs_station import editions, ROOT, ARTIFACTS, _api, _check, _launch, begin
import server

LEGACY = "44e97e8dcc1e4db9be4ae0222451b5cc041a6bb9a4d3796ab9b4c26191f937a0"
RUST = ["SpaceTome.exe", "--ignored", "--exact", "hooks::health::replay::capture",
        "--nocapture", "--test-threads=1"]


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def build():
    command = ["cargo", "test", "-p", "space-tome", "--bin", "SpaceTome", "--target-dir", str(editions.TARGET), "--no-run", "--release",
               "--offline", "--locked", "--message-format=json"]
    result = subprocess.run(command, stdout=subprocess.PIPE, encoding="utf-8", cwd=ROOT)
    binaries = []
    for line in result.stdout.splitlines():
        item = json.loads(line)
        if item["reason"] == "compiler-message":
            print(item["message"]["rendered"])
        if item.get("executable") and item["target"]["name"] == "SpaceTome":
            binaries.append(Path(item["executable"]).resolve(strict=True))
    result.check_returncode()
    assert len(binaries) == 1 and binaries[0].is_relative_to(editions.TARGET)
    editions.require_native(binaries[0])
    return binaries[0]


def stage(binary, legacy=None, panels=False):
    work = ARTIFACTS / ("pairs-input-" + uuid.uuid4().hex)
    work.mkdir(parents=True)
    assert work.resolve() == work
    shutil.copyfile(binary, work/"SpaceTome.exe")
    shutil.copyfile(server.SERVER, work/"SpaceData.exe")
    shutil.copyfile(ROOT/"vendor/sqlite/e_sqlite3.dll", work/"e_sqlite3.dll")
    (work/"web").mkdir()
    (work/"web/index.html").write_text("<title>test</title>", encoding="ascii")
    if legacy:
        assert digest(legacy/"KeyStats.exe") == LEGACY
        for p in [legacy/"KeyStats.exe", *legacy.glob("*.dll")]:
            shutil.copyfile(p, work/p.name)
        assert digest(work/"KeyStats.exe") == LEGACY
        shutil.copyfile(legacy/"KeyStats.exe.config", work/"Probe.exe.config")
        csc = Path(os.environ["SystemRoot"])/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
        subprocess.run([csc, "/nologo", "/platform:x64", "/optimize+", "/target:exe",
                        "/out:Probe.exe", "/r:KeyStats.exe", PROBE],
                       cwd=work, check=True, timeout=30)
        if panels:
            subprocess.run([csc, "/nologo", "/platform:x64", "/target:exe",
                            "/out:TestPanelOne.exe", "/r:System.Windows.Forms.dll",
                            FIXTURE],cwd=work,check=True,timeout=30)
            shutil.copyfile(work/"TestPanelOne.exe", work/"TestPanelTwo.exe")
    return work


def rust_totals(folder):
    db = folder/"RustData/Data/SpaceData/SpaceData.db"
    assert not list((folder/"RustData/Data/SpaceInput/Pending").glob("*"))
    with closing(sqlite3.connect(db.as_uri()+"?mode=ro", uri=True)) as conn:
        assert conn.execute("PRAGMA quick_check").fetchone()[0] == "ok"
        rows = conn.execute("SELECT body FROM activity_days WHERE source='keystats'").fetchall()
        assert len(rows) == 1
        data = json.loads(rows[0][0])
        data["appStats"] = {k:json.loads(v) for k,v in conn.execute(
            "SELECT app,metrics FROM application_days")}
        data["bindings"] = list(conn.execute(
            "SELECT action,side,binding,presses FROM shortcut_bindings ORDER BY action,side"))
        data["batches"] = conn.execute("SELECT count(*) FROM input_batches").fetchone()[0]
        assert sum(data["hourlyKeyPresses"]) == data["keyPresses"]
        assert sum(data["physicalKeyCounts"].values()) == data["keyPresses"]
        return data


class Memory(c.Structure):
    _fields_ = [("cb",w.DWORD), ("faults",w.DWORD)] + [
        (name,c.c_size_t) for name in ("peak","working","pp","p","np","n","file","max","private")]


kernel = c.WinDLL("kernel32",use_last_error=True)
_open = _api(kernel,"OpenProcess",w.HANDLE,w.DWORD,w.BOOL,w.DWORD)
_close = _api(kernel,"CloseHandle",w.BOOL,w.HANDLE)
_memory = _api(kernel,"K32GetProcessMemoryInfo",w.BOOL,w.HANDLE,c.POINTER(Memory),w.DWORD)
counter = c.c_ulonglong
_times = _api(kernel,"GetProcessTimes",w.BOOL,w.HANDLE,*[c.POINTER(counter)]*4)
_cycles = _api(kernel,"QueryProcessCycleTime",w.BOOL,w.HANDLE,c.POINTER(counter))
_io = _api(kernel,"GetProcessIoCounters",w.BOOL,w.HANDLE,c.POINTER(counter))


def counters(handle):
    mem = Memory(cb=c.sizeof(Memory))
    _check(_memory(handle,c.byref(mem),mem.cb))
    a,b,user,system,cycles = [counter() for _ in range(5)]
    _check(_times(handle,c.byref(a),c.byref(b),c.byref(system),c.byref(user)))
    _check(_cycles(handle,c.byref(cycles)))
    io = (counter * 6)()
    _check(_io(handle,io))
    return ((user.value+system.value)/10_000, cycles.value, mem.private/1048576,
            mem.working/1048576, io[1], io[4])


class FileWrites:
    """Sample the application's own file, independent of process I/O (pipes etc.)."""
    def __init__(self, folder, rust):
        self.rust = rust
        self.file = folder/("RustData/Data/SpaceData/SpaceData.db-wal" if rust else
                            "LegacyData/daily_stats.json")
        self.updates = self.bytes = 0
        # Both writers must have persisted the same starting totals before t=0.
        if rust:
            initial = rust_totals(folder)
        else:
            initial = json.loads(self.file.read_bytes())
        assert initial["keyPresses"] == (2800 if (folder/"populated").exists() else 200)
        if (folder/"populated").exists():
            assert len(initial["appStats"]) == 101
        self.previous = self.file.stat()

    def sample(self):
        try:
            current = self.file.stat()
        except (FileNotFoundError, PermissionError):
            return  # the atomic replacement may still be in flight
        prev = self.previous
        if self.rust:
            # Short runs, well below the auto-checkpoint threshold.
            assert current.st_ino == prev.st_ino and current.st_size >= prev.st_size
            if current.st_size > prev.st_size:
                self.updates += 1
                self.bytes += current.st_size - prev.st_size
        elif (current.st_ino,current.st_mtime_ns) != (prev.st_ino,prev.st_mtime_ns):
            self.updates += 1
            self.bytes += current.st_size
        self.previous = current

    def summary(self):
        return dict(file_metric="wal_growth" if self.rust else "daily_json_replacements",
                    file_updates=self.updates, file_bytes=self.bytes)


@contextmanager
def panels(folder):
    user = c.WinDLL("user32",use_last_error=True)
    owner = _api(user,"GetWindowThreadProcessId",w.DWORD,w.HWND,c.POINTER(w.DWORD))
    close = _api(user,"PostMessageW",w.BOOL,w.HWND,w.UINT,w.WPARAM,w.LPARAM)
    children = []
    windows = []

    try:
        for name in ("TestPanelOne.exe","TestPanelTwo.exe"):
            child = subprocess.Popen([folder/name],cwd=folder,stdout=subprocess.PIPE,
                                     creationflags=subprocess.CREATE_NO_WINDOW)
            children.append(child)
            windows.append(int(child.stdout.readline()))
            pid = w.DWORD()
            _check(owner(windows[-1],c.byref(pid)))
            assert child.pid == pid.value and child.poll() is None
        # A noninteractive desktop may have no foreground. Hand both workers
        # the same two *real* test HWNDs, without switching desktop focus.
        (folder/"panels.txt").write_text("\n".join(map(str,windows)),encoding="ascii")
        yield
    finally:
        (folder/"panels.txt").unlink(missing_ok=True)
        for i,child in enumerate(children):
            if child.poll() is None:
                pid = w.DWORD()
                if i<len(windows) and owner(windows[i],c.byref(pid)) and child.pid==pid.value:
                    close(windows[i],16,0,0)
                try:
                    child.wait(2)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=5)
            child.stdout.close()


def measure(args, folder, service=None):
    ready,done = threading.Event(),threading.Event()
    lines = []
    def collect():
        for line in proc.stdout:
            line = line.strip()
            lines.append(line)
            if line == "READY": ready.set()
            if line == "DONE": done.set()

    def advance():
        proc.stdin.write("go\n")
        proc.stdin.flush()

    def sample():
        return [sum(col) for col in zip(*(counters(h) for h in handles))]

    proc = subprocess.Popen(args,cwd=folder,stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT,text=True,encoding="utf-8",errors="replace",
                            creationflags=subprocess.CREATE_NO_WINDOW)
    reader = threading.Thread(target=collect,daemon=True)
    reader.start()
    handles = []
    try:
        for pid in ([proc.pid, service] if service else [proc.pid]):
            handles.append(_check(_open(0x410,False,pid)))
        until = time.monotonic()+10
        while not ready.wait(.02):
            assert proc.poll() is None and time.monotonic()<until,"waiting for warm-up"
        # Keep KeyStats' initial two-second timer out of low-rate samples.
        paced = (folder/"paced").exists()
        time.sleep(2.4 if paced else .25)
        files = FileWrites(folder, bool(service)) if paced else None
        readings=[sample()]
        start=time.perf_counter()
        advance()
        while not done.wait(.025):
            assert proc.poll() is None and time.perf_counter()-start<30,"waiting for callback drain"
            readings.append(sample())
            if files: files.sample()
        readings.append(sample())
        wall=time.perf_counter()-start
        if files: files.sample()
        advance()
        assert proc.wait(timeout=10)==0
        reader.join(2)
        t=next(x for x in lines if x.startswith("TIMING "))
        elapsed,n,p50,p95,p99=map(int,t.split()[1:])
        return dict(wall_ms=round(wall*1000,3),replay_us=elapsed,events=n,
                    cpu_ms=readings[-1][0]-readings[0][0],cycles=readings[-1][1]-readings[0][1],
                    private_mib=round(statistics.mean(x[2] for x in readings),3),
                    peak_private_mib=round(max(x[2] for x in readings),3),
                    working_mib=round(statistics.mean(x[3] for x in readings),3),
                    write_ops=readings[-1][4]-readings[0][4],
                    write_bytes=readings[-1][5]-readings[0][5],
                    p50_ns=p50,p95_ns=p95,p99_ns=p99,**(files.summary() if files else {}))
    except BaseException:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)
        reader.join(2)
        print("\n".join(lines[-20:]))
        raise
    finally:
        for h in handles: _close(h)
        proc.stdin.close()
        proc.stdout.close()


def check_save_exit(rust, work):
    from desktop import find, get_child, get_pid, post, text, visible
    # Only the test executable in this private window station may own the alert.
    child = subprocess.Popen(rust, cwd=work, stdout=sys.stdout, stderr=sys.stderr)
    try:
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline and child.poll() is None:
            if (work/"flush-confirmed").exists() and not (work/"commit-checked").exists():
                db = work/"RustData/Data/SpaceData/SpaceData.db"
                with closing(sqlite3.connect(db.as_uri()+"?mode=ro", uri=True, timeout=1)) as conn:
                    batches = conn.execute("SELECT count(*) FROM input_batches").fetchone()[0]
                    assert batches == 2, ("Flush acknowledged before both batches committed", batches)
                (work/"commit-checked").touch(exist_ok=False)
            dialog = find("#32770", "SpaceTome")
            if dialog and visible(dialog):
                assert (work/"commit-checked").exists()
                assert (work/"ordinary-exit").exists(), "a live or suspended host waited on a modal dialog"
                pid = w.DWORD()
                get_pid(dialog, c.byref(pid))
                assert pid.value == child.pid
                assert "最后一批统计未能写入" in text(get_child(dialog, 65535))
                _check(post(dialog, 0x10, 0, 0))
                assert child.wait(5) == 0
                print("PASS final write failure displayed in a visible host warning dialog")
                return
            time.sleep(.03)
        raise AssertionError(("missing final write warning", child.poll()))
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(5)


def exercise(work, case):
    server.SERVER = work/"SpaceData.exe"
    rust = [work/RUST[0], *RUST[1:]]
    if case in ("save-retry", "faults"):
        (work/"fixture.bin").write_bytes(b"")
        (work/case).touch()
        with server.server(work/"RustData"):
            if case == "save-retry":
                check_save_exit(rust, work)
            else:
                subprocess.run(rust, cwd=work, stdout=sys.stdout, stderr=sys.stderr,
                               timeout=35, check=True)
        data = rust_totals(work)
        if case == "save-retry":
            assert data["physicalKeyCounts"] == {"A": 1, "B": 1}
            assert data["keyPresses"] == 2 and data["batches"] == 2
            print("PASS failed staging, manual Flush after recovery, two batches exactly once")
            return
        assert data["physicalKeyCounts"] == {"A": 2, "B": 3}
        assert data["repeatKeyDowns"] == 0 and data["mouseDistance"] == 10
        print("PASS keyboard-only, mouse-only and dual unhook, no idle repair, valid new "
              "handles, no stuck keys, no phantom motion, committed counts retained")
        if (work/"Probe.exe").is_file():
            assert digest(work/"KeyStats.exe") == LEGACY
            subprocess.run([work/"Probe.exe","--faults"],cwd=work,stdout=sys.stdout,
                           stderr=sys.stderr,timeout=20,check=True)
        return
    from workloads import fixture
    payload, expected = fixture(case)
    (work/"fixture.bin").write_bytes(payload)
    if case=="populated":
        (work/"populated").touch()
    if case in ("idle","typing","populated","motion","clock"):
        (work/"paced").touch()
    with panels(work) if case=="switch" else nullcontext():
        results = replay_pair(work,case,expected,rust)
    assert results["rust"]["events"] == results["keystats"]["events"]
    (work/"metrics.json").write_text(json.dumps(dict(case=case,expected=expected,
        sha256=hashlib.sha256(payload).hexdigest(),results=results),indent=2),encoding="utf-8")
    print("PASS",case,"physical expectation",expected["physical"],"observed",
          {name:row["observed"]["keys"] for name,row in results.items()})


def replay_pair(work,case,expected,rust):
    from workloads import verify
    results = {}
    for name in (["rust","keystats"] if sys.argv[3] == "rust" else ["keystats","rust"]):
        if name == "rust":
            with server.server(work/"RustData") as client:
                sample = measure(rust, work, client.get("/health")["pid"])
            data = rust_totals(work)
        else:
            assert digest(work/"KeyStats.exe") == LEGACY
            cmd = [work/"Probe.exe",str(expected["legacy"]),str(expected["legacy_clicks"])]
            sample = measure(cmd, work)
            data = json.loads((work/"LegacyData/daily_stats.json").read_text("utf-8-sig"))
        sample["observed"] = verify(name, case, expected, data)
        results[name] = sample
    return results


def run(binary, case, legacy=None, first="rust"):
    work = stage(binary, legacy, case=="switch")
    try:
        _launch(sys.executable, ["-B",str(Path(__file__).resolve()),str(work),case,first])
    finally:
        if (work/"result.log").is_file():
            print((work/"result.log").read_text("utf-8").strip(), flush=True)
    assert "PASS" in (work/"result.log").read_text("utf-8")
    if legacy:
        result = None if case=="faults" else json.loads((work/"metrics.json").read_text("utf-8"))
        # Keep the small audit log and results, not dozens of duplicate DLLs.
        assert work.resolve()==work and work.parent==ARTIFACTS and work.name.startswith("pairs-input-")
        for path in work.iterdir():
            if path.suffix in {".exe",".dll",".config",".bin"}:
                path.unlink()
        return result


def main():
    if not __debug__:
        raise RuntimeError("Assertions required")
    if len(sys.argv)>1 and not sys.argv[1].startswith("-"):
        exercise(begin("input"),sys.argv[2])
        return
    parser = argparse.ArgumentParser()
    parser.add_argument("--keystats",type=Path)
    parser.add_argument("--rounds",type=int,default=3,choices=range(1,11))
    args = parser.parse_args()
    # Check optional inputs even on machines without the reference installation.
    for source in (PROBE, FIXTURE):
        if not source.is_file():
            raise FileNotFoundError(source)
    binary = build()
    base = args.keystats.resolve(strict=True) if args.keystats else None
    run(binary,"save-retry")
    run(binary,"faults",base)
    if base:
        from workloads import CASES
        report = ARTIFACTS / ("input-comparison-" + uuid.uuid4().hex + ".json")
        print("Comparison report",report,flush=True)
        rows = []
        for r in range(args.rounds):
            for i,case in enumerate(CASES):
                first = ("rust","keystats")[(r+i)%2]
                row = run(binary,case,base,first)
                rows.append(dict(round=r+1,first=first,**row))
                report.write_text(json.dumps(dict(edition=os.environ["SPACE_EDITION"],
                    legacy=LEGACY, rust=digest(binary), stats=digest(server.SERVER),
                    cpuCount=os.cpu_count(),rows=rows),indent=2),encoding="utf-8")


if __name__ == "__main__":
    main()
