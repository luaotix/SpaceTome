"""Run the Rust selection fixture in a separate, noninteractive Windows window station."""

import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
import subprocess
import sys
import uuid
import json
import os


class StartupInfo(c.Structure):
    _fields_ = [
        ("cb", w.DWORD), ("lpReserved", w.LPWSTR), ("lpDesktop", w.LPWSTR),
        ("lpTitle", w.LPWSTR),
        *((name, w.DWORD) for name in ("dwX", "dwY", "dwXSize", "dwYSize",
                                       "dwXCountChars", "dwYCountChars",
                                       "dwFillAttribute", "dwFlags")),
        ("wShowWindow", w.WORD), ("cbReserved2", w.WORD), ("lpReserved2", w.LPVOID),
        ("hStdInput", w.HANDLE), ("hStdOutput", w.HANDLE), ("hStdError", w.HANDLE),
    ]


class JobLimits(c.Structure):
    # JOBOBJECT_EXTENDED_LIMIT_INFORMATION
    _fields_ = [
        ("times", c.c_int64 * 2), ("flags", w.DWORD),
        ("working_set", c.c_size_t * 2), ("active", w.DWORD),
        ("affinity", c.c_size_t), ("priority", w.DWORD), ("scheduling", w.DWORD),
        ("io", c.c_uint64 * 6), ("memory", c.c_size_t * 4),
    ]


class ProcessInfo(c.Structure):
    _fields_ = [("hProcess", w.HANDLE), ("hThread", w.HANDLE),
                ("dwProcessId", w.DWORD), ("dwThreadId", w.DWORD)]


def _api(dll, name, result, *params):
    fn = getattr(dll, name)
    fn.restype = result
    fn.argtypes = params
    return fn


def _check(value):
    if not value:
        raise c.WinError(c.get_last_error())
    return value


def _launch(exe, args, *, timeout=90):
    user = c.WinDLL("user32", use_last_error=True)
    kernel = c.WinDLL("kernel32", use_last_error=True)
    desktop_name = "SpacePairs-" + uuid.uuid4().hex
    create_station = _api(user, "CreateWindowStationW", w.HANDLE,
                          w.LPCWSTR, w.DWORD, w.DWORD, w.LPVOID)
    create_desktop = _api(user, "CreateDesktopW", w.HANDLE,
                          w.LPCWSTR, w.LPWSTR, w.LPVOID, w.DWORD, w.DWORD, w.LPVOID)
    set_station = _api(user, "SetProcessWindowStation", w.BOOL, w.HANDLE)
    get_station = _api(user, "GetProcessWindowStation", w.HANDLE)
    info = _api(user, "GetUserObjectInformationW", w.BOOL,
                w.HANDLE, c.c_int, w.LPVOID, w.DWORD, c.POINTER(w.DWORD))
    # A standard user can open the system-named station for their logon session.
    # Check its flags before creating anything inside it.
    original = _check(get_station())
    station = _check(create_station(None, 0, 0x37F, None))
    flags = (w.DWORD * 3)()
    needed = w.DWORD()
    _check(info(station, 1, c.byref(flags), c.sizeof(flags), c.byref(needed)))
    if flags[2] & 1:  # USEROBJECTFLAGS.dwFlags / WSF_VISIBLE
        raise RuntimeError("Windows returned an interactive window station")
    station_name = c.create_unicode_buffer(256)
    _check(info(station, 2, station_name, c.sizeof(station_name), c.byref(needed)))
    if not station_name.value or station_name.value.casefold() == "winsta0":
        raise RuntimeError("A dedicated noninteractive window station is required")
    _check(set_station(station))
    try:
        # Keep both object handles open in this short-lived helper until the worker exits.
        desktop = _check(create_desktop(desktop_name, None, None, 0, 0x1FF, None))
    finally:
        _check(set_station(original))

    create_process = _api(kernel, "CreateProcessW", w.BOOL, w.LPCWSTR, w.LPWSTR,
                          w.LPVOID, w.LPVOID, w.BOOL, w.DWORD, w.LPVOID, w.LPCWSTR,
                          c.POINTER(StartupInfo), c.POINTER(ProcessInfo))
    startup = StartupInfo()
    startup.cb = c.sizeof(startup)
    startup.lpDesktop = station_name.value + "\\" + desktop_name
    startup.dwFlags = 1  # STARTF_USESHOWWINDOW, SW_HIDE
    process = ProcessInfo()
    argv = [exe, *args]
    command = c.create_unicode_buffer(subprocess.list2cmdline(argv))
    # Start suspended: a fast worker must not create children before joining
    # its private, non-inheritable job. Closing the last handle also covers
    # interrupted runs where the worker never gets to its own finally block.
    create_job = _api(kernel, "CreateJobObjectW", w.HANDLE, w.LPVOID, w.LPCWSTR)
    set_job = _api(kernel, "SetInformationJobObject", w.BOOL, w.HANDLE, c.c_int, w.LPVOID, w.DWORD)
    assign = _api(kernel, "AssignProcessToJobObject", w.BOOL, w.HANDLE, w.HANDLE)
    resume = _api(kernel, "ResumeThread", w.DWORD, w.HANDLE)
    close = _api(kernel, "CloseHandle", w.BOOL, w.HANDLE)
    wait = _api(kernel, "WaitForSingleObject", w.DWORD, w.HANDLE, w.DWORD)
    terminate = _api(kernel, "TerminateProcess", w.BOOL, w.HANDLE, w.UINT)
    exit_code = _api(kernel, "GetExitCodeProcess", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))
    job = _check(create_job(None, None))
    try:
        limits = JobLimits()
        limits.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        _check(set_job(job, 9, c.byref(limits), c.sizeof(limits)))
        _check(create_process(exe, command, None, None, False, 0x08000004, None, None,
                              c.byref(startup), c.byref(process)))
        try:
            _check(assign(job, process.hProcess))
            if resume(process.hThread) == 0xffffffff:
                raise c.WinError(c.get_last_error())
        except BaseException:
            terminate(process.hProcess, 124)
            raise
        result = wait(process.hProcess, timeout * 1000)
        if result == 258:
            raise TimeoutError(f"Isolated fixture exceeded {timeout} seconds")
        if result:
            raise c.WinError(c.get_last_error())
        code = w.DWORD()
        _check(exit_code(process.hProcess, c.byref(code)))
        if code.value:
            raise subprocess.CalledProcessError(code.value, argv)
    finally:
        close(job)
        if process.hThread:
            close(process.hThread)
        if process.hProcess:
            wait(process.hProcess, 5000)
            close(process.hProcess)
        _api(user, "CloseDesktop", w.BOOL, w.HANDLE)(desktop)
        _api(user, "CloseWindowStation", w.BOOL, w.HANDLE)(station)



ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import editions
from test_runs import output

ARTIFACTS = output()


def worker(paper=False, monitor=False, appearance=False, clip=False):
    env = dict(os.environ, CARGO_HOME=str(ROOT / '.tools/cargo'))
    sdk = ROOT / '.tools/sdk'
    env['PATH'] = os.pathsep.join([str(sdk / 'bin'),
        str(sdk / 'lib/rustlib/x86_64-pc-windows-gnu/bin'), env['PATH']])
    target = ['-p','space-notes','--bin','SpaceNotes'] if paper else ['-p','space-keys','--lib']
    if monitor:
        target = ['-p','space-monitor','--bin','SpaceMonitor']
    if appearance:
        target = ['-p','space-monitor-win','--lib']
    if clip:
        target = ['-p','space-tome','--bin','SpaceTome','--release']
    target += ['--target-dir', str(editions.TARGET)]
    command = [sdk / 'bin/cargo.exe', 'test', '--locked', '--offline', *target,
               '--no-run', '--message-format=json']
    build = subprocess.run(command, env=env, cwd=ROOT, stdout=subprocess.PIPE, encoding='utf-8')
    binary = None
    for line in build.stdout.splitlines():
        data = json.loads(line)
        if data['reason'] == 'compiler-message':
            print(data['message']['rendered'])
        elif data['reason'] == 'compiler-artifact' and data['profile']['test']:
            binary = data.get('executable') or binary
    build.check_returncode()
    if not binary:
        raise RuntimeError('Rust unit test binary not found')
    file = Path(binary).resolve(strict=True)
    if editions.TARGET not in file.parents:
        raise RuntimeError('Unexpected test runner location')
    editions.require_native(file)
    return binary


def isolated(script, mode):
    if not __debug__:
        raise RuntimeError('Unoptimized Python required')
    work = ARTIFACTS / ('pairs-' + mode + '-' + uuid.uuid4().hex)
    work.mkdir(parents=True)
    binary = worker(paper=(mode == 'grid'), monitor=(mode == 'side'))
    result = work / 'result.log'
    try:
        _launch(sys.executable, ['-B', str(Path(script).resolve()), str(work), binary])
    finally:
        if result.exists():
            print(result.read_text(encoding='utf-8'))
    if not result.exists() or 'PASS ' not in result.read_text(encoding='utf-8'):
        raise RuntimeError('Missing result')


def arguments(binary, test):
    file = Path(binary).resolve(strict=True)
    if editions.TARGET not in file.parents or not file.name.startswith('space_keys-'):
        raise RuntimeError('Unexpected worker location')
    return [file, '--ignored', '--nocapture', '--exact', 'pairs::tests::' + test, '--test-threads=1']


def begin(mode):
    work = Path(sys.argv[1]).resolve(strict=True)
    if work.parent != ARTIFACTS or not work.name.startswith('pairs-' + mode + '-'):
        raise RuntimeError('Expected a new fixture profile')
    sys.stdout = sys.stderr = (work / 'result.log').open('x', buffering=1, encoding='utf-8')
    user = c.WinDLL('user32', use_last_error=True)
    station = _api(user, 'GetProcessWindowStation', w.HANDLE)()
    info = _api(user, 'GetUserObjectInformationW', w.BOOL,
                w.HANDLE, c.c_int, w.LPVOID, w.DWORD, c.POINTER(w.DWORD))
    flags = (w.DWORD * 3)()
    _check(info(station, 1, c.byref(flags), c.sizeof(flags), None))
    name = c.create_unicode_buffer(256)
    _check(info(station, 2, name, c.sizeof(name), None))
    if flags[2] & 1 or not name.value or name.value.casefold() == 'winsta0':
        raise RuntimeError('Interactive or unrecognised station')
    return work


if __name__ == '__main__':
    if len(sys.argv) == 1:
        isolated(__file__, 'native')
    else:
        directory = begin('native')
        result = subprocess.run(arguments(sys.argv[2], 'private'), cwd=directory,
                                stdout=sys.stdout, stderr=sys.stderr, timeout=30)
        result.check_returncode()
