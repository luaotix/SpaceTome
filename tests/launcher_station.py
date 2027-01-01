"""Exercise the installed-mode native launcher with synthetic settings only.
The worker is guarded by pairs_station.begin and only posts to its own child.
No SendInput, desktop hotkeys, real application launches or user profiles.
"""
import datetime
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import time
import uuid
from contextlib import closing, contextmanager, nullcontext

from pairs_station import _launch, _api, _check, begin, ARTIFACTS, ROOT
from daily_station import prepare, convert_profile
from desktop import edit_font, Child, u, w, c, get_pid, get_style, get_rect, get_child, post, send, find, visible, text

CONFIG = Path("Profile/Config/SpaceKeys/launcher.json")
INSTANCE = "SpaceTomePanelFixture"
# Independent render expectations: stable diagnostic index, paper, header, toolbar, material.
APPEARANCES = {
    "Nord": (1, 0x142d43, 0x101e30, 0x101e30, 1),
    "Glass": (3, 0xeaf1fc, 0xe1eafa, 0xf6f9ff, 2),
    "Senyu": (5, 0xeff8f1, 0xf8f8f2, 0xf8f8f2, 1),
    "NordLight": (6, 0xd2deea, 0xbfcfe0, 0xbfcfe0, 1),
    "Desk": (7, 0xf8edda, 0xfff5df, 0xfff5df, 1),
}
ROTATION = (*list(APPEARANCES)[1:], "Nord")


def wait(check, name="condition", timeout=6):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = check()
        if value:
            return value
        time.sleep(.025)
    raise AssertionError(name)


def dims(hwnd):
    r = w.RECT()
    _check(get_rect(hwnd, c.byref(r)))
    return r.right, r.bottom


def check_outline(panel, surface, theme):
    """Use real native window masks, including the passive backdrop if DWM supports it."""
    g = c.WinDLL("gdi32", use_last_error=True)
    region = _api(g, "CreateRectRgn", w.HANDLE, c.c_int, c.c_int, c.c_int, c.c_int)
    release = _api(g, "DeleteObject", w.BOOL, w.HANDLE)
    inside = _api(g, "PtInRegion", w.BOOL, w.HANDLE, c.c_int, c.c_int)
    offset = _api(g, "OffsetRgn", c.c_int, w.HANDLE, c.c_int, c.c_int)
    combine = _api(g, "CombineRgn", c.c_int, w.HANDLE, w.HANDLE, w.HANDLE, c.c_int)
    mask = _api(u, "GetWindowRgn", c.c_int, w.HWND, w.HANDLE)
    bounds = _api(u, "GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
    style = _api(u, "GetClassLongW", w.DWORD, w.HWND, c.c_int)
    ex_style = _api(u, "GetWindowLongW", w.LONG, w.HWND, c.c_int)
    foreground, frost = region(0, 0, 0, 0), region(0, 0, 0, 0)
    try:
        assert foreground and frost and mask(panel, foreground) == 3  # COMPLEXREGION
        assert not style(panel, -26) & 0x20000  # CS_DROPSHADOW
        w0, h0 = dims(panel)
        for x in (0, w0 - 1):
            for y in (0, h0 - 1):
                assert not inside(foreground, x, y)
                assert inside(foreground, x, h0 // 2) and inside(foreground, w0 // 2, y)
        assert not ex_style(panel,-20) & 8  # WS_EX_TOPMOST
        layered = bool(ex_style(panel, -20) & 0x80000)
        assert layered == bool(surface and visible(surface))
        if layered:
            assert not ex_style(surface,-20) & 8
            assert theme == "Glass" and mask(surface, frost) == 3
            a, b = w.RECT(), w.RECT()
            _check(bounds(panel, c.byref(a)))
            _check(bounds(surface, c.byref(b)))
            inset = b.left - a.left
            assert 2 <= inset <= 5 and inset == b.top - a.top == a.right - b.right == a.bottom - b.bottom
            assert offset(frost, inset, inset)
            assert combine(frost, frost, foreground, 4) == 1  # RGN_DIFF is empty
        return layered
    finally:
        release(foreground)
        release(frost)


def launch_everything(work):
    # Optional explicit client. No default instance or installed profile.
    exe = work / "Everything.exe"
    if not exe.exists():
        return None
    ini = work / ("Everything-" + INSTANCE + ".ini")
    client = subprocess.Popen([str(exe), "-instance", INSTANCE, "-config", str(ini), "-startup"],
                              cwd=work, creationflags=subprocess.CREATE_NO_WINDOW)
    return client


def desk_preview(work, owner):
    """The uninstalled trial never starts a Host or uses the paired Profile."""
    folder = work / "desk-preview"
    folder.mkdir()
    exe = folder / "SpaceTome.exe"
    shutil.copyfile(work / exe.name, exe)
    path = folder / "Trial/Desk/Config/SpaceKeys/launcher.json"
    direct = work / CONFIG
    before = direct.read_bytes()
    prop = _api(u, "GetPropW", w.HANDLE, w.HWND, w.LPCWSTR)
    for fresh in (True, False):
        app = Child(exe, "--desk-preview")
        try:
            panel = wait(lambda: find("SpaceTome.Launcher", None), "trial panel")
            assert owner(panel) == app.pid

            def value(name):
                return prop(panel, "SpaceTome.Fixture." + name) or 0

            wait(lambda: visible(panel) and value("View") == 1 and value("Focus"), "trial focus")
            assert value("Theme") == APPEARANCES["Desk"][0] and value("QuickItems") == 16
            assert value("Keys") == 6868 and value("Clicks") == 3258
            assert not find("SpaceTome.Host", None)
            edit = get_child(panel, 700)
            assert owner(edit) == app.pid
            scale = dims(panel)[0] / 900

            def point(x, y):
                return round(scale * x) | (round(scale * y) << 16)

            def tap(x, y, drag=None):
                assert owner(panel) == app.pid
                pos = point(x, y)
                _check(post(panel, 0x201, 1, pos))
                if drag:
                    pos = point(*drag)
                    _check(post(panel, 0x200, 1, pos))
                _check(post(panel, 0x202, 0, pos))

            if fresh:
                _check(post(edit, 0x100, 32, 0))
                wait(lambda: value("Numbers") == 1, "trial space prefix")
                _check(post(edit, 0x101, 32, 0))
                wait(lambda: not value("Numbers"), "trial release")
                tap(800, 475)
                wait(lambda: not visible(edit), "arrange in trial")
                tap(84, 168, (52, 160))
                tap(823, 45)
                wait(lambda: visible(edit) and path.is_file(), "trial save")
                assert json.loads(path.read_bytes())["Desk"]["Cup"]["x"] == 15
                _check(post(panel, 0x205, 0, point(830, 44)))
                wait(lambda: value("Theme") == APPEARANCES["Nord"][0], "trial theme stamp")
            else:
                assert prop(panel, "SpaceTome.Launcher.ConfigLoaded") == 1
                tap(800, 475)
                wait(lambda: not visible(edit), "arrange again after restart")
                # The moved cup now covers x=24. A default cup would miss it.
                tap(24, 172, (56, 172))
                tap(823, 45)
                wait(lambda: visible(edit), "second save")
                assert 46 <= json.loads(path.read_bytes())["Desk"]["Cup"]["x"] <= 48
                tap(303, 178)
                wait(lambda: value("Selected") == 9, "trial opens pins")
                generation = value("Generation")
                tap(82, 315)
                wait(lambda: visible(panel) and value("View") == 1 and value("Generation") != generation,
                     "trial returns to the desk after a simulated launch")
                sample = json.loads(path.read_bytes())
                assert sample["Recent"][0] == sample["Pins"][0]
                assert sample["Recent"][0].endswith("charmap.exe")
                query = c.create_unicode_buffer("设置")
                _check(send(edit, 0x0C, 0, c.addressof(query)))
                wait(lambda: value("Matches") and value("View") == 0, "trial searches real tools")
            _check(post(panel, 0x10, 0, 0))
            assert app.wait(6) == 0
        finally:
            if app.poll() is None:
                app.kill()
                app.wait(4)
    assert direct.read_bytes() == before and not (folder / "Profile").exists()
    print("PASS standalone desk trial: prefix, drag, theme, restart, search, no resident host")


def exercise():
    work = begin("launcher")
    assert (work / "prepared").read_text() == "daily-private"
    _api(u, "SetThreadDpiAwarenessContext", w.HANDLE, w.HANDLE)(-4)
    os.environ["PATH"] = str(Path(os.environ["SystemRoot"]) / "System32")
    os.environ["SPACE_TEST_MONITOR"] = "synthetic"
    os.environ["SPACE_TEST_HISTORY_FIRST"] = "1"
    pref = work / CONFIG
    pref.parent.mkdir(parents=True, exist_ok=True)
    legacy = {"3":1,"40":2,"41":7,"42":6,"43":10,"47":9,"50":3,
              "51":5,"52":0,"53":0,"54":0}
    pref.with_name("functions.json").write_text(json.dumps(legacy), encoding="utf-8")

    frames=work/"frames"
    frames.mkdir()
    os.environ["SPACE_TEST_THEME_FRAMES"]="1"
    appearance_path=work/"Profile/Config/SpaceTome/theme.json"
    def replace_appearance(data):
        temp=frames/"settings.pending"
        temp.write_bytes(data)
        for retry in range(20):
            try:
                temp.replace(appearance_path)
                return
            except PermissionError as error:
                if error.winerror not in (5,32) or retry==19:
                    raise
                time.sleep(.01)
    def suite_theme():
        return json.loads(appearance_path.read_text("utf8"))
    def cfg():
        # The host replaces the settings file after a binding commits. Windows
        # can briefly deny an open of the old directory entry during the swap.
        for retry in range(20):
            try:
                return json.loads(pref.read_text("utf-8"))
            except PermissionError as error:
                if error.winerror not in (5,32) or retry==19:
                    raise
                time.sleep(.01)

    def owner(hwnd):
        pid = w.DWORD()
        if hwnd:
            _check(get_pid(hwnd, c.byref(pid)))
        return pid.value

    desk_preview(work, owner)
    host = Child(work / "SpaceTome.exe")
    client = None
    frame = None

    def closed(name):
        # During destruction the handle can vanish between FindWindow and
        # GetWindowThreadProcessId. Absence needs only one lookup. All input
        # still goes through post_to, which checks the actual owning PID.
        return not find("SpaceTome." + name, None)

    def owned(name):
        hwnd = find("SpaceTome." + name, None)
        assert not hwnd or owner(hwnd) == host.pid
        return hwnd
    try:
        frame = wait(lambda: owned("Host"), "host")
        panel = wait(lambda: owned("Launcher"), "native launcher")
        assert not owned("TrayPanel")
        # FindWindow can see the popup before CreateWindowEx has finished
        # constructing its five edits. Wait for completed initialization.
        prop = _api(u, "GetPropW", w.HANDLE, w.HWND, w.LPCWSTR)
        wait(lambda: prop(panel, "SpaceTome.Launcher.ConfigLoaded") == 1, "native preferences and controls")
        query, search, first, second, folder_name = [get_child(panel, i) for i in range(700, 705)]
        assert all(owner(h) == host.pid for h in (query, search, first, second, folder_name))
        editor = get_child(panel,710)
        assert editor and owner(editor)==host.pid and not visible(panel) and not visible(editor)
        wait(lambda: (work / "Profile/Runtime/activity.json").is_file(), "activity service", 12)
        # A stale show command cannot reveal a second window or editor.
        assert not visible(frame) and not get_child(frame,11)
        _check(post(frame,0x8001,111,0))
        _check(post(frame,0x10,0,0))
        time.sleep(.08)
        assert host.poll() is None and owned("Host")==frame and not visible(frame)
        _check(post(frame,0x8001,104,0))
        client = launch_everything(work)

        def post_to(hwnd, msg, wp=0, lp=0):
            assert owner(hwnd) == host.pid
            _check(post(hwnd, msg, wp, lp))

        @contextmanager
        def recording_state(modifier=None):
            # Only share the private worker's input queue with this fixture.
            pid = w.DWORD()
            thread = get_pid(panel,c.byref(pid))
            assert thread and pid.value == host.pid
            tid = c.WinDLL("kernel32").GetCurrentThreadId()
            attach = _api(u,"AttachThreadInput",w.BOOL,w.DWORD,w.DWORD,w.BOOL)
            _check(attach(tid,thread,True))
            try:
                state = (c.c_ubyte*256)()
                if modifier is not None:
                    state[modifier] = state[{16:160,17:162,18:164}[modifier]] = 128
                _check(u.SetKeyboardState(state))
                yield
            finally:
                # Posted key messages do not release synthetic modifiers.
                # Leave the shared private queue neutral before detaching.
                try:
                    _check(u.SetKeyboardState((c.c_ubyte * 256)()))
                finally:
                    _check(attach(tid,thread,False))

        def key(code, target=None, *, modifier=None):
            hwnd = target or query
            # A posted VK does not set the modifier state queried by the
            # launcher. Give both launcher edits an explicit private state,
            # including for an unmodified stroke after restarting the host.
            with recording_state(modifier) if hwnd in (query, search) else nullcontext():
                post_to(hwnd, 0x100, code)
                post_to(hwnd, 0x101, code, 0xC0000001)
                time.sleep(.045)

        def side(button, target=panel, *, command=False, frame=False):
            # Only synthetic input, directly to a window owned by the staged host.
            if command:
                post_to(target, 0x319, target, (0x8000 | button) << 16)
            else:
                down = 0xab if frame else 0x20b
                post_to(target, down, (button << 16) | (2 if frame else 0))
                post_to(target, down+1, (button << 16) | (2 if frame else 0))
            time.sleep(.065)

        def shown(width, height):
            def right_size():
                w0, h0 = dims(panel)
                # ShowWindow changes visibility before focus and the launcher snapshot are ready.
                return visible(panel) and value("Generation") and abs(h0 * width / max(1, w0) - height) < 2.5
            try:
                wait(right_size, (width, height), 5)
            except AssertionError:
                print("unexpected", dims(panel), bool(visible(panel)), host.poll(),
                      "generation", value("Generation"), "view", value("View"), "focus", value("Focus"))
                raise

        def snap(name):
            time.sleep(.09)
            print(name, *dims(panel))

        def set_edit(edit, value):
            assert visible(edit)
            buf = c.create_unicode_buffer(value)
            _check(send(edit, 0x0C, 0, c.addressof(buf)))
            assert text(edit) == value

        def mouse(hwnd, x, y, w0=828, drag=None, *, queued=False):
            ratio = dims(panel)[0] / w0

            def point(x, y):
                return round(x * ratio) + (round(y * ratio) << 16)
            pos = point(x, y)
            post_to(hwnd, 0x201, 1, pos)
            if drag:
                pos = point(*drag)
                post_to(hwnd, 0x200, 1, pos)
            post_to(hwnd, 0x202, 0, pos)
            if not queued:
                time.sleep(.06)

        def tap(x, y):
            mouse(panel, x, y, 896 if visible(search) else value("LogicalWidth") or 828)

        def toggle_launcher(index=1):
            post_to(panel, 0x312, index, 0x200004)

        def invoke(index=1):
            toggle_launcher(index)
            shown(828, 434)
            assert visible(query) and not text(query)

        def reopen_settings(index=1):
            toggle_launcher(index)
            shown(896, 724)
            assert visible(search) and not visible(query)

        def duration(x, seconds):
            # Observing the child EDIT style alone can see the last hidden
            # page. Wait for this dashboard and its actual buttons. Polling
            # launcher.json during replacement can deny the writer a rename.
            try:
                wait(lambda: visible(panel) and visible(search) and value("Dashboard")
                     and value("LogicalWidth") == 896 and value("ResumeSeconds")
                     and prop(panel, "SpaceTome.Launcher.ConfigLoaded"),
                     "visible resume choices")
                assert value("ResumeSeconds") != seconds + 1, "choose a different duration"
                mouse(panel, x, 454, 896, queued=True)
                wait(lambda: value("ResumeSeconds") == seconds + 1, f"apply {seconds} seconds")
                assert cfg().get("ResumeSeconds", 30) == seconds, f"persist {seconds} seconds"
            except AssertionError:
                print("duration state", seconds, "window", bool(visible(panel)), dims(panel),
                      "dashboard", value("Dashboard"), "buttons", value("ResumeSeconds"),
                      "loaded", prop(panel, "SpaceTome.Launcher.ConfigLoaded"),
                      "saved", cfg().get("ResumeSeconds", 30))
                raise

        def tray():
            for event in (0x201, 0x202, 0x203, 0x202):
                post_to(frame, 0x8002, 1, event)

        def close():
            post_to(panel, 0x10)
            wait(lambda: not visible(panel), "hide")

        def options():
            generation = value("Generation")
            width = value("LogicalWidth") or 828
            tap(width - (70 if value("Theme") == APPEARANCES["Desk"][0] else 43), 44)
            shown(896, 724)
            wait(lambda: value("Generation") not in (0, generation) and value("Dashboard")
                 and visible(search) and not visible(query), "new settings page ready")

        def value(key):
            return prop(panel, "SpaceTome.Fixture." + key) or 0

        def hidden():
            return not visible(panel) and not value("Generation")

        def counters():
            return tuple(value(key) for key in ("Keys", "Clicks", "Writing", "Focus"))

        invoke()
        try:
            wait(lambda: counters() == (2, 4, 4321, 1), "shared counters and keyboard focus", 9)
        except AssertionError:
            print("observed keys, clicks, words and focus", counters())
            raise
        print("PASS real service totals, clicks, manual writing and search focus")
        snap("quick")
        # Feed the same physical edges as the resident, only to this
        # private fixture. Verify the actual row committed by the launcher.
        def edge(vk, down):
            assert owner(panel)==host.pid and send(panel,0x8000+622,vk,down)==1
        def mapped(*keys):
            for down,order in ((1,keys),(0,reversed(keys))):
                for vk in order:
                    edge(vk,down)
        def move_on_home(code, expected, name):
            def snapshot():
                return tuple(value(k) for k in ("Generation", "View", "Focus", "QuickItems", "Selected"))
            before = snapshot()
            assert before[-1] == 1 and before[2] and before[1] == 1, before
            key(code)
            try:
                wait(lambda: value("Selected") == expected() and value("Focus"), name)
            except AssertionError:
                print("home selection", name, "before and after", before, snapshot(),
                      "visible", bool(visible(panel)), "host", host.poll(), "edit length", len(text(query)))
                raise

        def first_pin():
            # A cold start can resolve built-in tools before the synthetic
            # applications. Require both a recent row and the full pin count.
            pins = cfg()["Pins"]
            wait(lambda: value("Focus") and value("QuickItems") >= len(pins) + 2,
                 "recent and pinned applications loaded")
            move_on_home(40, lambda: value("QuickItems") - len(pins) + 1, "down to first pin")
            return pins[0]

        def open_selected(item, *, native=False, reopen=invoke):
            before = cfg()
            selected = value("Selected")
            assert selected and value("Focus") and not text(query)
            if native:
                key(32)
            else:
                edge(32,1)
                assert visible(panel) and value("Selected")==selected
                edge(32,0)
            wait(hidden, "space on release opens the selected row")
            after = cfg()
            assert after["Recent"][0] == item
            uses = before["Uses"].copy()
            uses[item] = uses.get(item, 0) + 1
            assert after["Uses"] == uses and before["History"] == after["History"]
            reopen()
            wait(lambda: visible(panel) and value("Selected")==1 and value("Focus"), "fresh home selection")

        wait(lambda: value("Selected")==1 and value("QuickItems")>=8,"default first recent")
        first_two = cfg()["Recent"][:2]
        open_selected(first_two[0])
        # Route actual edit messages while global control is enabled.
        # No hook is installed in this private station.
        open_selected(first_two[0],native=True)
        # Opening the second item moves it to the front. Check identity,
        # counts and history on each reopen, including when pairs swap back.
        for turn in range(5):
            move_on_home(9, lambda: 2, "Tab before space")
            open_selected(first_two[1 - turn % 2])
        print("PASS five consecutive Tab and space launches follow the reordered recents")
        open_selected(first_pin())
        original = cfg()["Uses"]
        edge(32,1)
        wait(lambda:value("Numbers")==1, "plain space previews numbers")
        edge(32,1)
        edge(32,0)
        wait(lambda:not value("Numbers") and value("Focus"), "hold release stays on home")
        with recording_state():
            post_to(query,0x100,32,1)
            wait(lambda:value("Numbers")==1,"native hold shows numbers")
            for _ in range(16):
                post_to(query,0x100,32,0x40000001)
            post_to(query,0x101,32,0xc0000001)
            wait(lambda:not value("Numbers") and value("Focus"),"native hold released")
            # The first down belonged to the window that opened the panel.
            for _ in range(6):
                post_to(query,0x100,32,0x40000001)
            post_to(query,0x101,32,0xc0000001)
            time.sleep(.08)
        send(query,0x102,32,1)
        assert visible(panel) and not text(query) and cfg()["Uses"]==original
        # If the same press is seen through both routes, the native hold
        # still owns its release. The hook cannot confirm it ahead of time.
        with recording_state():
            post_to(query,0x100,32,1)
            wait(lambda:value("Numbers")==1,"hold before overlapping hook delivery")
            mapped(32)
            time.sleep(.06)
            post_to(query,0x101,32,0xc0000001)
            time.sleep(.06)
        assert visible(panel) and not text(query) and cfg()["Uses"]==original
        print("PASS native space repeats, orphan repeats, direct character and overlapping hook")
        mapped(32,27)
        send(panel,0x8000+327,0,value("Generation"))
        time.sleep(.08)
        assert visible(panel) and not text(query) and cfg()["Uses"]==original
        edge(32,1)
        set_edit(query,"ab")
        wait(lambda:value("View")!=1, "typing while space is down")
        edge(32,0)
        send(query,0xb1,0,0)
        key(32)
        wait(lambda:text(query)==" ab", "space at the start of an existing query")
        send(query,0xb1,2,2)
        key(32)
        wait(lambda:text(query)==" a b", "space inside an existing query")
        send(query,0xb1,4,4)
        key(32)
        key(32)
        wait(lambda:text(query)==" a b  ", "trailing spaces in an actual search")
        buf = c.create_unicode_buffer("   ")
        _check(send(query,0x0c,0,c.addressof(buf)))
        wait(lambda: not text(query) and value("View")==1, "ASCII spaces alone return to home")
        set_edit(query,"")
        shown(828,434)
        with recording_state():
            post_to(query,0x100,32,1)
            post_to(query,0x10d)  # WM_IME_STARTCOMPOSITION cancels a pending tap
            post_to(query,0x101,32,0xc0000001)
            time.sleep(.06)
        assert visible(panel) and cfg()["Uses"]==original
        mapped(32)
        send(query,0x102,32,1)
        wait(lambda:text(query)==" ", "IME character bypasses the home guard")
        set_edit(query,"")
        send(query,0x10e,0,0)  # WM_IME_ENDCOMPOSITION
        time.sleep(.08)
        assert visible(panel) and value("Focus") and not text(query) and cfg()["Uses"]==original
        post_to(frame,0x8001,103)
        wait(lambda:prop(frame,"SpaceTome.KeyControl.Paused"), "pause for native tap")
        move_on_home(9, lambda: 2, "Tab during pause")
        open_selected(cfg()["Recent"][1],native=True)
        set_edit(query,"ab")
        send(query,0xb1,1,1)
        key(32)
        wait(lambda:text(query)=="a b","paused native space stays in search")
        set_edit(query,"")
        shown(828,434)
        post_to(frame,0x8001,103)
        wait(lambda:not prop(frame,"SpaceTome.KeyControl.Paused"), "resume after home space")
        print("PASS space confirms once on default, Tab or pinned row, hold, Esc, IME, stale edit, ordinary text and pause")
        generation = value("Generation")
        post_to(panel,0x8000+319,1,generation)
        post_to(panel,0x8000+319,0,generation)
        time.sleep(.21)
        assert not value("Numbers"), "released before hint deadline"
        post_to(panel,0x8000+319,1,generation)
        wait(lambda:value("Numbers")==1 and value("Focus"),"hold for recent shortcuts")
        post_to(panel,0x8000+319,2,generation)
        wait(lambda:value("Numbers")==2 and value("Focus"),"emphasize pinned shortcuts")
        key(27)
        wait(lambda:not value("Numbers") and visible(panel),"Esc cancels hints only")
        pinned=cfg()["Pins"][0]
        post_to(panel,0x8000+302,10,generation)
        wait(hidden,"pinned position 1")
        wait(lambda:cfg()["Recent"][0]==pinned,"open the first pin by position")
        invoke()
        print("PASS cancelled hint timer, Ctrl layer, Esc and immediate pinned dispatch")
        key(115)
        shown(828, 640)
        wait(lambda: value("View")==2,"keyboard expansion opens overview")
        side(1,query)
        shown(828,434)
        side(1)
        assert visible(panel) and value("View")==1, "no visit must never dismiss the launcher"
        side(2,frame=True)
        wait(lambda:value("View")==2,"nonclient forward from home to overview")
        side(2,command=True)
        assert value("View")==2, "no wrap at newest visit"
        snap("overview")
        tap(73,435)
        wait(lambda: value("Cumulative"),"all-time profile")
        tap(61,400)
        wait(lambda: not value("Cumulative"),"today profile")
        for name, x, tab in [("monitor",167,3),("tools",276,4)]:
            tap(x,102)
            shown(828,640)
            wait(lambda: value("View")==tab,name)
            if name=="monitor":
                wait(lambda: value("Monitor") and value("Live"),"live sampling and actual monitor projection")
                tap(743,157)
                shown(896,724)
                wait(lambda: visible(editor) and "显示项目" in text(editor),"embedded monitor")
                key(27,editor)
                shown(828,640)
                wait(lambda: value("View")==3,"back to previous tab")
            snap(name)
        side(1,command=True)
        wait(lambda:value("View")==3,"previous dashboard tab after Esc")
        side(1)
        wait(lambda:value("View")==2,"back across overview visits")
        side(2,query)
        wait(lambda:value("View")==3,"forward in the native query control")
        options()
        side(2,search)
        assert value("Dashboard"), "a new destination drops the former forward branch"
        side(1,search)
        wait(lambda:value("View")==3,"settings back to monitor")
        tap(276,102)
        wait(lambda:value("View")==4,"tools tab restored")
        print("PASS native side buttons, browser commands, no wrap, Esc and forward branch replacement")
        key(34)  # PgDn to the settings and management tools
        key(40)
        key(40)
        key(13)
        wait(lambda: value("Dashboard") and not visible(editor),"keyboard opening dashboard")
        key(27,search)
        wait(lambda: value("View")==4 and not visible(editor),"return to tool page")
        key(33)
        key(37)
        wait(lambda: value("View")==3,"keyboard tab switch")
        key(38)
        key(13)
        wait(lambda: visible(editor) and "机况提醒" in text(editor),"keyboard opening last monitor action")
        key(27,editor)
        wait(lambda: value("View")==3 and not visible(editor),"keyboard return to monitor")
        key(27)
        shown(828,434)
        key(27)
        wait(lambda: not visible(panel),"Esc quick")
        tray()
        shown(828,640)
        wait(lambda: value("View")==2,"tray overview in same window")
        assert not owned("TrayPanel")
        side(1,query)
        shown(828,434)
        wait(lambda:value("View")==1 and not text(query) and value("Focus"),"tray Back to a clean home")
        side(2,panel,command=True)
        wait(lambda:value("View")==2,"forward to tray overview")
        print("PASS tray opens overview with a clean home and forward path")
        toggle_launcher()
        wait(hidden,"hotkey dismisses a foreground overview")
        toggle_launcher()
        shown(828,640)
        wait(lambda:value("View")==2,"restore overview after hotkey dismissal")
        side(1,panel)
        wait(lambda:value("View")==1,"resumed overview retains back path")
        side(2,panel)
        wait(lambda:value("View")==2,"resumed overview retains forward path")
        key(115)
        shown(828,434)
        tap(776,405)
        wait(lambda: value("View")==2,"Expand opens same overview")
        print("PASS Shift+Space, tray, three shared tabs, keyboard navigation, cumulative, settings return and Esc")
        tap(292,610)
        modes = work / "Profile/Config/SpaceKeys/modes.json"
        wait(lambda: not json.loads(modes.read_bytes())["word"], "native word mode")
        tap(292,610)
        wait(lambda: json.loads(modes.read_bytes())["word"], "restore word mode")
        tap(698,525)
        wait(lambda: visible(owned("Help")) and not visible(panel), "F1")
        post_to(frame, 0x8001, 3)
        wait(lambda: not visible(owned("Help")), "dismiss help")
        print("PASS shared host settings and native F1")
        invoke()
        options()
        snap("settings")
        assert cfg().get("ResumeSeconds",30)==30
        duration(805,120)
        duration(556,10)
        duration(474,0)
        tap(98,266)
        close()
        invoke()
        options()
        duration(639,30)
        set_edit(search,"恢复上次页面")
        key(13,search)
        wait(lambda:value("Dashboard") and not text(search),"find resume duration")
        tap(98,266)
        tap(849,201)
        wait(lambda:value("KeyOffset")==3,"scroll before closing settings")
        tap(858,38)
        wait(lambda:not visible(panel),"settings close button")
        reopen_settings()
        wait(lambda:value("KeyOffset")==3,"resume scrolled settings after close")
        print("PASS timeout choices, disabled restore, settings close and resumed key offset")
        tap(98,266)
        def functions():
            return cfg()["ModuleKeys"]

        def plain_key(code):
            with recording_state():
                key(code, panel)

        def record_space(modifier, third=None):
            previous = pref.stat().st_mtime_ns
            with recording_state(modifier):
                msg = 0x104 if modifier == 18 else 0x100
                post_to(panel,msg,32,1)
                time.sleep(.05)
                if third is not None:
                    post_to(panel,msg,third,1)
                    post_to(panel,msg+1,third,0xc0000001)
                post_to(panel,msg+1,32,0xc0000001)
                wait(lambda: pref.stat().st_mtime_ns != previous, "save modified Space binding")

        # The legacy fixture has no PinHotkey. Wait for the first atomic
        # replacement without repeatedly opening its destination during save.
        previous = pref.stat().st_mtime_ns
        tap(761,151)
        tap(675,308)
        # The launcher must reject an existing clipboard reveal key even
        # before history recording is enabled, without ending the recorder.
        with recording_state(18):
            post_to(panel,0x104,86,0x20000001)
            post_to(panel,0x105,86,0xe0000001)
            time.sleep(.12)
        assert visible(panel) and pref.stat().st_mtime_ns == previous, "Alt+V reserved by history"
        side(1)
        plain_key(0x79)
        wait(lambda: pref.stat().st_mtime_ns != previous, "pin remap save")
        assert cfg().get("PinHotkey") == {"Mods": 0, "KeyCode": 121}, "pin remap"
        wait(lambda:prop(frame,"SpaceTome.PinChord")==122,"remapped window pin shortcut")
        tap(836,308)
        wait(lambda:cfg()["PinHotkey"]=={"Mods":2,"KeyCode":68},"pin default")
        wait(lambda:prop(frame,"SpaceTome.PinChord")==((2<<16)+69),"restored window pin shortcut")

        def panel_key(action, default=None):
            # Empty maps are omitted. Until the atomic save is visible the
            # previous file may have no panel bindings, or no entry for this key.
            return cfg().get("PanelKeys", {}).get(str(action), default)

        def prefix(action):
            return panel_key(action, {"Mods":18 if action==67 else 16,"KeyCode":0})

        def expect_prefix(action, mods):
            wait(lambda:prefix(action)=={"Mods":mods,"KeyCode":0}, f"number action {action} prefix {mods}")

        tap(344,151)
        previous = pref.stat().st_mtime_ns
        tap(675,306)
        menu = find("#32768", None)
        assert not (menu and visible(menu) and owner(menu)==host.pid), "native prefix menu"
        tap(326,352)  # Ctrl added to Space. Confirm the exchange in the same row.
        assert pref.stat().st_mtime_ns==previous and visible(search)
        tap(792,352)
        wait(lambda: pref.stat().st_mtime_ns != previous, "number prefix exchange committed")
        expect_prefix(66,18)
        expect_prefix(67,16)
        tap(836,306)  # Reset needs the same explicit exchange.
        expect_prefix(66,18)
        tap(792,352)
        expect_prefix(66,16)
        expect_prefix(67,18)

        previous = pref.stat().st_mtime_ns
        tap(675,404)
        tap(393,450)  # Alt + Space preview.
        tap(702,450)
        tap(675,404)
        tap(535,450)  # Empty selection cannot accidentally disable the row.
        tap(792,450)
        plain_key(13)
        plain_key(27)
        assert visible(search) and pref.stat().st_mtime_ns==previous
        tap(675,404)
        tap(535,450)
        tap(393,450)  # Alt alone cannot be assigned to digits.
        tap(792,450)
        assert pref.stat().st_mtime_ns==previous
        tap(535,450)
        tap(398,404)  # Toggle off/on without losing the new combination.
        tap(398,404)
        tap(792,450)
        expect_prefix(68,17)
        tap(675,404)
        with recording_state(17):
            key(17,panel)
            key(32,panel)
            key(53,panel)
        plain_key(13)
        expect_prefix(68,18)  # Same as Fixed, in another context.
        expect_prefix(67,18)
        tap(675,404)
        plain_key(46)
        plain_key(13)
        expect_prefix(68,0)
        tap(675,404)
        with recording_state(17):
            key(17,panel)
        plain_key(13)
        expect_prefix(68,2)
        tap(836,404)
        expect_prefix(68,16)
        assert cfg()["NumberDelay"]==180
        print("PASS inline number keys, preview without menu, disable, cancel, blocked combinations, exchange, reset and direct typing")
        tap(551,151)
        tap(675,355)
        record_space(17)
        wait(lambda:functions()["54"]=={"Mods":2,"KeyCode":32},"Ctrl+Space")
        tap(675,355)
        record_space(18,75)
        wait(lambda:functions()["54"]=={"Mods":17,"KeyCode":75},"Alt+Space+K")
        tap(836,355)
        wait(lambda:functions()["54"]["KeyCode"]==0,"restore multi-key chord")
        tap(675,355)
        post_to(panel,0x8000+308,17,75)
        wait(lambda:functions()["54"]=={"Mods":17,"KeyCode":75},"hook recording callback")
        tap(836,355)
        wait(lambda:functions()["54"]["KeyCode"]==0,"restore hook chord")
        print("PASS pin remap, Ctrl+Space and Alt+Space+K capture, save and restore")
        tap(540,151)
        tap(675,530)
        plain_key(0x73)
        wait(lambda:functions()["50"]=={"Mods":16,"KeyCode":115}, "assign Space F4")
        assert functions()["51"]=={"Mods":16,"KeyCode":116}
        tap(675,530)
        plain_key(0x71)
        plain_key(27)
        assert functions()["50"]["KeyCode"]==115
        tap(675,530)
        plain_key(0x71)
        tap(726,236)
        wait(lambda:functions()["50"]["KeyCode"]==113 and functions()["40"]["KeyCode"]==115, "swap bindings")
        tap(675,530)
        plain_key(46)
        wait(lambda:functions()["50"]["KeyCode"]==0, "unbind")
        tap(836,530)
        wait(lambda:functions()["50"]["KeyCode"]==114, "restore one")
        assert functions()["51"]["KeyCode"]==116
        tap(551,151)
        tap(675,355)
        plain_key(0x7b)
        wait(lambda:functions()["54"]["KeyCode"]==123, "assign F12")
        tap(535,151)
        tap(849,201)
        tap(849,201)
        # The standard layout has no third-candidate command.
        wait(lambda:value("KeyOffset")==5,"scroll to last standard global actions")
        tap(675,551)
        plain_key(0x77)
        wait(lambda:functions()["55"]=={"Mods":16,"KeyCode":119}, "bind screen picker")
        tap(799,105)
        assert functions()["54"]["KeyCode"]==123
        tap(720,236)
        wait(lambda:functions()["55"]["KeyCode"]==0 and functions()["54"]["KeyCode"]==0 and functions()["51"]["KeyCode"]==0 and
             functions()["40"]["KeyCode"]==113, "restore all")
        assert json.loads(pref.with_name("functions.json").read_bytes())==legacy
        print("PASS function key capture, cancel, exchange, clear and restore")
        tap(344,151)
        tap(788,453)
        wait(lambda:cfg()["NumberDelay"]==200,"increase hint delay")
        tap(840,453)
        wait(lambda:cfg()["NumberDelay"]==180,"reset hint delay")
        tap(849,201)
        tap(849,201)
        wait(lambda:value("KeyOffset")==6,"scroll to panel search actions")
        tap(675,467)
        plain_key(0x74)
        wait(lambda:cfg()["GoogleHotkey"]["KeyCode"]==116,"local search shortcut")
        tap(835,467)
        wait(lambda:cfg()["GoogleHotkey"]=={"Mods":4,"KeyCode":13},"restore local shortcut")
        tap(344,151)
        tap(675,531)
        plain_key(0x77)
        wait(lambda:panel_key(69)=={"Mods":0,"KeyCode":119},"remap Tab")
        tap(360,202)
        close()
        reopen_settings()
        key(27,search)
        shown(828,434)
        key(0x77)
        wait(lambda:value("Selected")==2 and value("Focus"),"use remapped next key")
        options()
        set_edit(search,"F8")
        key(13,search)
        wait(lambda:value("KeyOffset")==2 and not text(search),"search by actual key")
        tap(670,108)
        tap(721,234)
        wait(lambda:panel_key(69)=={"Mods":0,"KeyCode":9},"reset panel group")
        tap(761,151)
        tap(446,461)
        wait(lambda:visible(owned("Help")) and not visible(panel),"open notes guide directly")
        post_to(frame,0x8001,3)
        wait(lambda:not visible(owned("Help")),"close notes guide")
        invoke()
        options()
        tap(98,266)
        tap(551,151)
        tap(670,306)
        plain_key(0x73)
        wait(lambda:cfg()["Hotkey"]=={"Mods":16,"KeyCode":115},"launcher Space F4")
        close()
        reopen_settings(33)
        tap(835,306)
        wait(lambda:cfg()["Hotkey"]=={"Mods":4,"KeyCode":32},"restore launcher")
        close()
        post_to(frame,0x8001,103)
        wait(lambda:prop(frame,"SpaceTome.KeyControl.Paused"),"pause control")
        assert not prop(frame,"SpaceTome.Recorder.Paused")
        reopen_settings()
        post_to(frame,0x8001,103)
        wait(lambda:not prop(frame,"SpaceTome.KeyControl.Paused"),"resume control")
        print("PASS custom hotkey, saved and restored without restart, native route with control paused")
        tap(78,224)

        # Test expectations use persisted field names, independently of the
        # fixture's visual order (history, application and file results).
        def limits():
            saved = cfg()
            return saved["AppRows"], saved["FileRows"], saved["HistoryRows"]

        def click_limit(x, y, expected):
            previous = pref.stat().st_mtime_ns
            tap(x, y)
            wait(lambda: pref.stat().st_mtime_ns != previous, f"save search limits {expected}")
            assert limits() == expected
            close()
            reopen_settings()
            assert limits() == expected

        assert limits() == (9, 8, 5)
        click_limit(832, 381, (9, 8, 6))
        click_limit(832, 432, (10, 8, 6))
        click_limit(832, 483, (10, 9, 6))
        # Windows denies the atomic replacement while the destination is open
        # without delete sharing. Retrying must step from the last saved value.
        before = pref.read_bytes()
        with pref.open("rb"):
            tap(763, 381)
            shown(896, 724 + 42)
            assert pref.read_bytes() == before
        click_limit(763, 381, (10, 9, 5))
        click_limit(832, 483, (10, 10, 5))
        print("PASS reordered search limits, independent saves, reopen and failed-write rollback")
        tap(490, 622)
        wait(lambda: visible(first) and visible(second), "website form")
        wait(lambda: len(cfg()["Sites"])==8 and visible(folder_name), "upgrade keeps existing site plus seven defaults")
        assert [s["Name"] for s in cfg()["Sites"]] == ["知乎","Gemini","ChatGPT","Grok","YouTube","Gmail","维基百科","GitHub"]
        snap("web-defaults")
        tap(395,264)
        tap(304,360)
        wait(lambda: text(first)=="ChatGPT" and text(folder_name)=="AI","filtered index selects ChatGPT")
        tap(683,211)
        tap(748,313)
        wait(lambda:cfg()["Sites"][1]["Name"]=="ChatGPT","reorder within AI")
        tap(809,314)
        assert len(cfg()["Sites"])==8
        tap(809,314)
        wait(lambda:len(cfg()["Sites"])==7 and cfg()["Sites"][1]["Name"]=="Gemini","confirm filtered deletion")
        tap(277,265)
        set_edit(folder_name,"资料")
        set_edit(first, "示例网站")
        set_edit(second, "example.org/docs")
        tap(787, 214)
        wait(lambda: len(cfg()["Sites"]) == 8 and cfg()["Sites"][-1]["Folder"]=="资料", "saved site in new folder")
        snap("sites")
        tap(39, 37)
        tap(450, 676)
        snap("types")
        tap(458, 155)
        snap("folders")
        tap(583, 154)
        snap("filter-keys")
        set_edit(search, "知乎")
        snap("find")
        key(13, search)
        wait(lambda: visible(first) and not text(search),"find website")
        tap(39,37)
        wait(lambda: text(search)=="知乎" and not visible(first),"return to settings results")
        tap(39,37)
        tap(39,37)
        tap(39,37)
        shown(828,434)
        print("PASS settings, steppers, sites and settings search")
        # Posted messages bypass global mappings. The EDIT must never add
        # its own translation of an otherwise unbound function key.
        set_edit(query, "网盘abc")
        send(query, 0xb1, 2, 4)
        for vk in range(124, 136):  # F13 through F24
            key(vk)
        assert text(query) == "网盘abc" and send(query, 0xb0, 0, 0) == 0x00040002
        key(8)
        wait(lambda: text(query) == "网盘c", "native deletion of the selection")
        _check(send(query, 0x304, 0, 0))  # WM_UNDO
        wait(lambda: text(query) == "网盘abc", "native undo")
        send(query, 0xb1, 5, 5)  # EM_SETSEL at the end
        assert send(query, 0xb0, 0, 0) == 0x00050005
        for repeat in [False, True, True]:
            post_to(query, 0x100, 8, 1 | (int(repeat) << 30))
        post_to(query, 0x101, 8, 0xc0000001)
        wait(lambda: text(query) == "网盘" and value("Matches") == 12, "native repeat")
        send(query, 0xb1, 1, 2)
        send(query, 0x102, ord("站"), 1)
        wait(lambda: text(query) == "网站", "native text replacement")
        post_to(frame,0x8001,103)
        wait(lambda:prop(frame,"SpaceTome.KeyControl.Paused"),"pause key control")
        key(8)
        wait(lambda: text(query) == "网", "native backspace while paused")
        post_to(frame,0x8001,103)
        wait(lambda:not prop(frame,"SpaceTome.KeyControl.Paused"),"resume key control")
        key(8)
        wait(lambda:not text(query) and value("View")==1, "native backspace restores home")
        print("PASS launcher native editing, no local remapping, selection, undo, repeats and pause")
        key(9)
        key(9)
        wait(lambda:value("Selected")==3,"third recent")
        key(9, modifier=16)
        wait(lambda:value("Selected")==2 and value("Focus"),"reverse Tab before space")
        open_selected(cfg()["Recent"][1])
        print("PASS Shift+Tab then space confirms second recent")
        set_edit(query, "知乎")
        shown(828, 144)
        snap("site")
        key(13)
        wait(lambda: not visible(panel), "website Enter")
        assert cfg()["Recent"][0] == "site:aa" and cfg()["Uses"]["site:aa"] == 8
        invoke()
        open_selected("site:aa")
        print("PASS space reopens the recent website with no new query")
        set_edit(query, "网盘")
        shown(828, 618)
        snap("matches")
        key(34)
        shown(828, 234)
        key(33)
        shown(828, 618)
        set_edit(query, "")
        key(51)
        key(51)
        wait(lambda: text(query) == "33", "ordinary numbers")
        assert visible(panel)
        mouse(query, 11, 12)
        shown(828, 230)
        snap("history")
        options()
        tap(39,37)
        shown(828,230)
        assert text(query)=="33"
        key(46)
        wait(lambda: len(cfg()["History"]) == 1, "single history deletion")
        key(27)
        assert text(query) == "33"
        set_edit(query, "")
        shown(828, 434)
        print("PASS website priority, recent, history, paging and 33")
        pins = cfg()["Pins"]
        mouse(panel, 65, 307, drag=(346, 310))
        wait(lambda: cfg()["Pins"] != pins, "reordered pins")
        mouse(panel, 263, 307, drag=(30, 310))
        wait(lambda: cfg()["Pins"] == pins, "restored pins")
        print("PASS pinned row drag and restore")
        set_edit(query, "网盘")
        shown(828, 618)
        wait(lambda: value("Matches") == 12, "12 matches")
        key(34)
        key(40)
        wait(lambda:value("Start")==11 and value("Selected")==2, "second page selection")
        side(1)
        wait(lambda:value("Start")==1 and text(query)=="网盘","back to first result page")
        side(2,query)
        wait(lambda:value("Start")==11 and value("Selected")==2 and value("Focus"),"forward restores item and input")
        side(1)
        side(1)
        shown(828,434)
        side(2)
        side(2)
        wait(lambda:value("Start")==11 and value("Selected")==2 and text(query)=="网盘","revisit search from home")
        print("PASS search visits restore term, results page, selected row and focus")
        previous_generation = value("Generation")
        toggle_launcher()
        wait(hidden,"hide app results")
        toggle_launcher()
        shown(828,234)
        wait(lambda:value("Start")==11 and value("Selected")==2 and text(query)=="网盘" and value("Focus"),"restore app page and focus")
        assert value("Generation")!=previous_generation
        key(33)
        shown(828,618)
        print("PASS resumed search term, second page, selected item, foreground input and fresh generation")
        generation = value("Generation")
        set_edit(query, "知乎")
        shown(828, 144)
        post_to(panel, 0x8000 + 302, 0, generation)
        wait(lambda: value("Generation") != generation, "changed generation")
        assert visible(panel)
        set_edit(query, "网盘")
        shown(828, 618)
        wait(lambda: value("Matches") == 12, "12 new matches")
        post_to(panel, 0x8000 + 302, 9, value("Generation"))
        wait(lambda: not visible(panel), "Space+0 selects the tenth entry")
        assert cfg()["Recent"][0].endswith("网盘09.exe")
        assert cfg()["Choices"]["网盘"] == cfg()["Recent"][0]
        invoke()
        set_edit(query, "网盘")
        shown(828, 618)
        key(13)
        wait(lambda: not visible(panel), "Enter on remembered item")
        assert cfg()["Recent"][0].endswith("网盘09.exe")
        print("PASS stale selection rejected, tenth entry and learned priority")
        invoke()
        set_edit(query, "知乎")
        post_to(query, 0x10D)
        side(1,query)
        assert text(query)=="知乎" and visible(query), "side back during IME composition"
        key(13)
        assert visible(panel)
        post_to(query, 0x10E)
        set_edit(query, "")
        tap(699, 42)
        shown(828, 88)
        key(32)
        wait(lambda:text(query)==" ","empty Google search accepts a space")
        set_edit(query, "查询 33")
        key(13)
        wait(lambda: not visible(panel), "Google Enter")
        wait(lambda: cfg()["History"][0] == "查询 33", "Google history committed")
        print("PASS IME priority and explicit Google search")
        # Keep one real layout window open across settings and quick theme switches.
        post_to(frame,0x8001,41)
        layout=wait(lambda:find("SpaceLayout.Window",None),"layout for theme sync")
        def pin_layout():
            assert get_style(layout,-20)&0x40088==0x80
            width,height=dims(layout)
            dpi=min(max(96,_api(u,"GetDpiForWindow",w.UINT,w.HWND)(layout)), max(48,width*96//648), max(48,height*96//507))
            pt=(width-round(28*dpi/96))|(round(26*dpi/96)<<16)
            _check(post(layout,0x201,1,pt))
            _check(post(layout,0x202,0,pt))
            wait(lambda:visible(layout) and get_style(layout,-20)&0x40088==0x40000,"pin layout for theme sync")
        def layout_theme(expected):
            index=APPEARANCES[expected][0]
            wait(lambda: visible(layout) and prop(layout,"SpaceLayout.Theme")==index,
                 "layout follows "+expected, 3)
        initial_theme=cfg()["Theme"]
        layout_theme(initial_theme)
        pin_layout()
        invoke()
        if client is not None:
            e = wait(lambda: find("EVERYTHING_TASKBAR_NOTIFICATION_(" + INSTANCE + ")", None), "Everything", 12)
            assert owner(e) == client.pid
            set_edit(query, "样本")
            shown(828, 757)
            snap("files")
            key(34)
            shown(828,379)
            key(40)
            wait(lambda: value("Start")==11 and value("Selected")==2,"selected file on second page")
            close()
            toggle_launcher()
            shown(828,379)
            wait(lambda:value("FileMode") and value("Start")==11 and value("Selected")==2 and text(query)=="样本","restore refreshed Everything page")
            print("PASS reopened Everything on the matching file and page")
            options()
            tap(39,37)
            shown(828,379)
            wait(lambda: value("Start")==11 and value("Selected")==2 and text(query)=="样本","return to file and page")
            side(2,query)
            shown(896,724)
            assert visible(search) and not visible(query), "forward after the settings Back button"
            side(1,search)
            shown(828,379)
            wait(lambda:value("FileMode") and value("Start")==11 and value("Selected")==2 and text(query)=="样本","back to selected Everything file")
            print("PASS side buttons cross settings and refreshed Everything results")
            tap(100,98)
            snap("places")
            picker_size=dims(panel)
            close()
            toggle_launcher()
            wait(lambda:visible(panel) and value("FileMode") and dims(panel)==picker_size,"restore file location picker")
            key(27)
            set_edit(query, "样本 33")
            # Two hits distinguish a completed reply from the one-line placeholder.
            shown(828, 283)
            key(13)
            wait(lambda: not visible(panel), "file Enter")
            wait(lambda: cfg()["History"][0] == "样本 33", "file history committed")
            print("PASS actual Everything IPC, auto fallback, page 2 and file Enter")
            invoke()
        options()
        tap(83,195)
        def appearance_home():
            wait(lambda:value("Appearance")==1 and not visible(editor),"appearance overview")
        def appearance_card(x,y,kind=4):
            appearance_home()
            tap(x,y)
            wait(lambda:value("Appearance")==kind,"appearance selection")
        def appearance_back():
            tap(795,109)
            appearance_home()
        appearance_home()
        snap("themes")
        def motion(level):
            appearance_home()
            ix=("Off","Subtle","Natural").index(level)
            tap(667+81*ix,106)
            wait(lambda:appearance_path.exists() and suite_theme().get("Motion")==level,"saved "+level)
            assert appearance_path.exists() and value("Appearance")==1
        for level in ("Off","Natural","Subtle"):
            motion(level)
        print("PASS legacy theme preferences, all three motion choices, saved without leaving appearance page")
        def rotate_stamp():
            width = value("LogicalWidth") or 828
            ratio = dims(panel)[0] / width
            x = width - (70 if value("Theme") == APPEARANCES["Desk"][0] else 43)
            post_to(panel, 0x205, 0, round(x * ratio) + (round(44 * ratio) << 16))

        for theme in ROTATION:
            appearance_card(696,283,3)
            wait(lambda:value("ThemeResults")==len(APPEARANCES)+1,"all available themes")
            if theme=="Glass":
                set_edit(search,"晨雾青")
                wait(lambda:value("ThemeResults")==1,"parked theme is absent")
                set_edit(search,"浅色")
                wait(lambda:value("ThemeResults")==5,"four light themes")
                set_edit(search,"浅色 玻璃")
                wait(lambda:value("ThemeResults")==2,"only active light theme matches")
                key(13,search)
            elif theme=="Senyu":
                tap(391,530)  # first column of the second gallery row
            elif theme=="NordLight":
                set_edit(search,"Nord")
                wait(lambda:value("ThemeResults")==3,"both Nord themes")
                set_edit(search,"Nord 浅色")
                wait(lambda:value("ThemeResults")==2,"Nord light only")
                key(13,search)
            elif theme=="Desk":
                set_edit(search,"拟物")
                wait(lambda:value("ThemeResults")==2,"only Desk matches")
                key(13,search)
            else:
                set_edit(search,"Nord 深色")
                wait(lambda:value("ThemeResults")==2,"Nord dark only")
                tap(391,294)
            wait(lambda: appearance_path.is_file() and suite_theme()["Theme"]==theme,"theme applied")
            assert cfg()["Theme"]==initial_theme,"theme leaked into launcher history"
            before_filter = text(search)
            side(1,search)
            appearance_home()
            assert suite_theme()["Theme"]==theme
            side(2,command=True)
            wait(lambda:value("Appearance")==3 and text(search)==before_filter,"restore theme gallery and filter")
            assert suite_theme()["Theme"]==theme
            print("PASS gallery side buttons preserve selection and query without reverting",theme)
            appearance_back()
            assert text(search)==""
            if theme=="Glass":
                appearance_card(310,538)
                tap(471,165)
                wait(lambda: suite_theme()["Modules"].get("SpaceLayout",{}).get("Theme")=="Glass","lock current theme")
                tap(380,310)
                layout_theme("Nord")
                tap(312,166)
                layout_theme("Glass")
                wait(lambda: "SpaceLayout" not in suite_theme()["Modules"],"follow restored")
                appearance_back()
                appearance_card(475,532)
                assert not value("ThemeResults"), "native appearance cannot be overridden by a theme click"
                tap(552,165)
                wait(lambda: suite_theme()["Modules"].get("SpaceNotes",{}).get("Scope")=="Controls","note controls")
                tap(767,165)
                wait(lambda: suite_theme()["Modules"].get("SpaceNotes",{}).get("Scope")=="Whole","whole note")
                tap(784,677)
                wait(lambda: not suite_theme()["Modules"],"module policies reset")
                appearance_back()
                appearance_card(755,647,2)
                wait(lambda:visible(editor),"typography entry")
                tap(39,37)
                appearance_home()
                print("PASS shared theme gallery, name and brightness filters, fixed layout, restore follow, reset paper and typography")
            layout_theme(theme)
            frosted = check_outline(panel, owned("Launcher.Glass"), theme)
            tap(39,37)
            home_size = (900,560) if theme=="Desk" else (828,434)
            shown(*home_size)
            snap(theme)
            assert check_outline(panel, owned("Launcher.Glass"), theme) == frosted
            if theme=="Desk":
                tap(786,180)
            else:
                tap(775,405)
            shown(828,640)
            assert check_outline(panel, owned("Launcher.Glass"), theme) == frosted
            tap(775,105)
            shown(*home_size)
            if theme=="Desk":
                tap(800,475)
                wait(lambda:not visible(query),"decoration shelf owns focus")
                tap(193,45)
                tap(115,165)  # Paper plane on the sticker page.
                tap(393,45)
                mouse(panel,84,168,900,drag=(52,160))
                # An open handle without FILE_SHARE_DELETE blocks this one
                # replacement, leaving the original readable and retryable.
                with pref.open('rb') as held:
                    before=held.read()
                    tap(823,45)
                    shown(900,602)
                    assert not visible(query) and pref.read_bytes()==before
                tap(823,45)
                wait(lambda:visible(query) and "Plane" in cfg().get("Desk",{}),"saved paper plane")
                desk=cfg()["Desk"]
                assert desk["Plane"]["turn"]==15 and desk["Cup"]["x"]==15
                tap(800,475)
                wait(lambda:not visible(query),"reopen arrangement")
                tap(625,45)
                tap(737,45)
                wait(lambda:visible(query),"discard reset")
                assert cfg()["Desk"]==desk
                print("PASS Desk retries the same draft after a failed write, saves rotation and edge snap, cancels reset")
            print("PASS native corners on settings, quick and expanded", theme, "DWM layer", frosted)
            if theme in ("Nord","Senyu","NordLight"):
                # The full-window panorama also underlies the native EDIT.
                # Entering a query must not move or grow the text field.
                home_width = dims(query)[0]
                assert home_width > dims(panel)[0]*.57, "scenic home uses the full search width"
                set_edit(query, theme)
                wait(lambda: text(query)==theme and value("Focus"), "scenic search takes input")
                assert dims(query)[0] == home_width, "search width changed on input"
                set_edit(query, "")
                shown(828, 434)
                wait(lambda: dims(query)[0] == home_width, "search width restored")
            if theme == "Nord":
                for expected in ROTATION * 2:
                    rotate_stamp()
                    # Don't repeatedly open the destination while the host is
                    # replacing it. Check both the live consumer and saved file.
                    layout_theme(expected)
                    assert suite_theme()["Theme"] == expected, ("right-click theme rotation", expected)
                set_edit(query,"网盘")
                wait(lambda:value("Matches")==12 and value("Focus"),"live search before theme")
                key(34)
                key(40)
                wait(lambda:value("Start")==11 and value("Selected")==2,"second page before theme")
                send(query,0xb1,0,1)
                selected=send(query,0xb0,0,0)
                generation=value("Generation")
                for expected in ROTATION:
                    rotate_stamp()
                    layout_theme(expected)
                    assert text(query)=="网盘" and value("Focus") and send(query,0xb0,0,0)==selected
                    assert value("Generation")==generation and value("Matches")==12
                    assert value("Start")==11 and value("Selected")==2
                set_edit(query,"")
                shown(828,434)
                print("PASS query, page, selection, generation and native edit focus persist across a full S rotation")
                print("PASS right-click cycles the active themes")
                print("PASS SpaceLayout follows every saved launcher theme on the same window")
                post_to(frame,0x8001,41)
                wait(lambda: not find("SpaceLayout.Window",None),"close layout after theme sync")
            options()
            tap(83,195)
        tap(80,140)
        wait(lambda: value("Dashboard") and visible(panel) and not visible(editor),"unified dashboard")
        key(27,search)
        shown(828,434)
        assert not visible(editor) and not owned("TrayPanel")
        options()
        def home_settings():
            tap(340,350)
            wait(lambda:not value("Dashboard") and visible(search),"layout subpage")
        def leave_layout():
            tap(39,37)
            wait(lambda:value("Dashboard"),"return from layout")
            tap(39,37)
        home_settings()
        for _ in range(6):
            tap(407,245)
        wait(lambda:cfg()["MaxColumns"]==6,"six columns")
        tap(426,293)
        wait(lambda:cfg()["PinRows"]==1,"one pin row")
        leave_layout()
        shown(630,434)
        wait(lambda:value("QuickItems")==12,"one row of each")
        tap(567,248)
        wait(lambda:value("Matches")==8 and not value("View"),"more shows all pins")
        key(27)
        shown(630,434)
        options()
        home_settings()
        tap(482,293)
        wait(lambda:cfg()["PinRows"]==2,"two pin rows")
        leave_layout()
        shown(630,482)
        wait(lambda:value("QuickItems")==14,"six recents plus eight pins")
        mouse(panel,65,301,630,(190,366))
        wait(lambda:cfg()["Pins"]==pins[1:]+pins[:1],"drag across rows")
        mouse(panel,160,366,630,(30,301))
        wait(lambda:cfg()["Pins"]==pins,"reverse cross-row drag")
        key(40)
        wait(lambda:value("Selected")==7,"first pin row")
        key(40)
        wait(lambda:value("Selected")==13,"second pin row")
        key(9)
        wait(lambda:value("Selected")==14,"last pin")
        key(9)
        wait(lambda:value("Selected")==1 and value("Focus"),"Tab wraps and keeps focus")
        key(9, modifier=16)
        wait(lambda:value("Selected")==14 and value("Focus"),"reverse Tab wraps")
        key(9)
        set_edit(query,"网盘")
        shown(630,618)
        key(9, modifier=16)
        wait(lambda:value("Selected")==10,"reverse Tab through page")
        key(9)
        wait(lambda:value("Selected")==1 and value("Start")==1,"Tab wraps on page")
        set_edit(query,"")
        shown(630,482)
        key(69, modifier=17)
        wait(lambda:value("FileMode"),"Ctrl+E enters Everything")
        key(32)
        wait(lambda:text(query)==" ","empty file search accepts a space")
        set_edit(query,"")
        key(69, modifier=17)
        shown(630,482)
        print("PASS single-row overflow, two-row drag, arrow keys, Tab, Shift+Tab and Ctrl+E")
        # Exercise the same rows through the desk presentation while the
        # launcher is still set to six columns. This station intercepts
        # launches and commits only the synthetic MRU/usage transaction.
        for expected in ROTATION[:-1]:
            rotate_stamp()
            wait(lambda:value("Theme")==APPEARANCES[expected][0],"rotate to "+expected)
        shown(900,560)
        assert value("QuickItems")==14 and cfg()["Desk"]==desk
        tap(302,182)
        wait(lambda:value("Selected")==7 and value("Focus"),"open case on first pin")
        edge(32,1)
        wait(lambda:value("Numbers")==1,"hold over pins to preview recents")
        edge(32,0)
        wait(lambda:not value("Numbers") and visible(panel),"release restores pins")
        mouse(panel,202,270,900,(330,350))
        wait(lambda:cfg()["Pins"]==pins[1:]+pins[:1],"desk drop across rows")
        mouse(panel,301,350,900,(176,270))
        wait(lambda:cfg()["Pins"]==pins and value("Selected")==7,"desk reorder restores selection")
        tap(25,492)
        key(9)
        wait(lambda:value("Selected")==8,"Tab reopens the selected container")
        key(27)
        assert visible(panel) and value("Focus")
        set_edit(query,"知乎")
        wait(lambda:value("Matches") and value("View")==0,"desk Chinese search")
        post_to(query,0x10d)
        key(13)
        assert visible(panel) and text(query)=="知乎"
        post_to(query,0x10e)
        set_edit(query,"")
        shown(900,560)
        for chord, item in [((32,50),cfg()["Recent"][1]),((0xa2,32,49),pins[0])]:
            uses=cfg()["Uses"].get(item,0)
            mapped(*chord)
            wait(hidden,"desk direct launch")
            wait(lambda:cfg()["Recent"][0]==item and cfg()["Uses"].get(item)==uses+1,
                 "desk launches correct application once")
            toggle_launcher()
            shown(900,560)
            wait(lambda:value("Selected")==1 and value("Focus"),"desk ready again")
        open_selected(first_pin(),reopen=toggle_launcher)
        tap(583,175)
        tap(203,338)
        wait(hidden,"launch a recent by clicking its card")
        toggle_launcher()
        shown(900,560)
        rotate_stamp()
        shown(630,482)
        assert cfg()["Pins"]==pins and cfg()["Desk"]==desk
        print("PASS Desk cross-row drag, held prefix restore, Tab, Esc, IME, both digit shortcuts, space and card click")
        options()
        home_settings()
        tap(340,397)
        wait(lambda:not cfg()["ShowRecent"] and cfg()["ShowPins"],"hide recent")
        leave_layout()
        shown(630,338)
        key(39)
        wait(lambda:value("Selected")==2,"select second pin without recent")
        open_selected(pins[1], reopen=toggle_launcher)
        shown(630,338)
        assert cfg()["Pins"]==pins
        options()
        home_settings()
        tap(552,397)
        wait(lambda:not cfg()["ShowPins"],"hide pinned")
        leave_layout()
        shown(630,146)
        key(39)
        key(13)
        shown(630,146)
        empty_home = cfg()["Uses"]
        assert not value("QuickItems")
        mapped(32)
        # An empty grid has no item to open and stays blank on both paths.
        key(32)
        assert visible(panel) and not text(query) and not value("QuickItems")
        set_edit(query, "")
        shown(630,146)
        assert cfg()["Uses"] == empty_home and cfg()["Pins"] == pins
        print("PASS space opens a pin without recents and never opens from an empty grid")
        options()
        home_settings()
        tap(709,495)
        wait(lambda:len(cfg()["Summary"])==4,"four metrics")
        before=cfg()["Summary"]
        mouse(panel,300,614,896,(590,614))
        wait(lambda:cfg()["Summary"][2]==before[0],"reorder summary")
        tap(290,495)
        tap(810,495)
        wait(lambda:len(cfg()["Summary"])==6,"six metrics")
        selected=cfg()["Summary"]
        leave_layout()
        shown(630,146)
        options()
        home_settings()
        tap(763,397)
        wait(lambda:not cfg()["ShowSummary"] and cfg()["Summary"]==selected,"hide summary")
        leave_layout()
        shown(630,88)
        tap(412,44)
        shown(828,640)
        key(115)
        shown(630,88)
        options()
        home_settings()
        tap(763,397)
        wait(lambda:cfg()["ShowSummary"] and cfg()["Summary"]==selected,"summary order retained")
        tap(788,688)
        wait(lambda:cfg()["ShowSummary"] and cfg()["ShowPins"] and cfg()["ShowRecent"] and len(cfg()["Summary"])==3 and cfg()["MaxColumns"]==12,"restore layout")
        tap(39,37)
        before=cfg()["Featured"]
        mouse(panel,300,608,896,(760,608))
        wait(lambda: cfg()["Featured"][-1]==before[0],"reorder tools")
        tap(788,678)
        wait(lambda:cfg()["Featured"]==before,"restore dashboard tools")
        print("PASS six metrics, sorting, hidden sections, toolbar overview and independent resets")
        set_edit(search,"任务栏外观")
        key(13,search)
        wait(lambda: visible(editor) and "任务栏外观" in text(editor),"taskbar appearance page")
        def press_editor(x,y):
            mouse(editor,x*426/396,y*426/396,896)
        press_editor(46,83)
        wait(lambda:"显示项目" in text(editor),"native tab")
        side(1,editor)
        wait(lambda:visible(editor) and "任务栏外观" in text(editor),"native tab back")
        side(1)
        wait(lambda:not visible(editor) and text(search)=="任务栏外观","back from deep link")
        side(2,search)
        wait(lambda:visible(editor) and "任务栏外观" in text(editor),"restore native target")
        side(2,editor,command=True)
        wait(lambda:"显示项目" in text(editor),"native tab forward")
        side(1,editor)
        wait(lambda:"任务栏外观" in text(editor),"native tab revisited")
        print("PASS side buttons across settings search, native child and monitor tabs")
        press_editor(320,139)  # opt in
        for index,mode in enumerate((1,5,2,5,3,3,0)):
            press_editor(302,183+44*index)
            press_editor(133,129+52*(mode if index==6 else mode-1))
        press_editor(303,533)
        wait(lambda:not visible(editor),"save taskbar scenes")
        with closing(sqlite3.connect(work/"Profile"/convert_profile.MAIN)) as verify:
            settings=json.loads(verify.execute("SELECT value FROM monitor_meta WHERE key='settings'").fetchone()[0])
            assert settings["appearance"]=={"enabled":True,"modes":[1,5,2,5,3,3,0]}
        print("PASS taskbar appearance and all seven scene settings")
        set_edit(search,"刷新间隔")
        key(13,search)
        wait(lambda: visible(editor) and "应用流量" in text(editor),"deep link to refresh interval")
        key(27,editor)
        wait(lambda: not visible(editor) and text(search)=="刷新间隔","settings search restored after native tab")
        set_edit(search,"机况")
        key(40,search)
        key(13,search)
        wait(lambda: visible(editor) and "任务栏排版" in text(editor),"select second setting with arrows")
        key(27,editor)
        wait(lambda: not visible(editor) and text(search)=="机况","restore settings results")
        key(13,search)
        wait(lambda: visible(editor) and "任务栏排版" in text(editor),"restore selected setting")
        close()
        reopen_settings()
        wait(lambda:visible(editor) and "任务栏排版" in text(editor),"resume native monitor tab")
        key(27,editor)
        wait(lambda:not visible(editor) and text(search)=="机况","resume settings search return stack")
        tap(85,146)
        key(27,search)
        shown(828,434)
        print("PASS reopened native settings page with original back navigation")
        set_edit(query,"网页直达")
        key(13)
        wait(lambda: visible(first) and visible(second),"open site manager from command")
        set_edit(first,"side-button-draft")
        side(1,first)
        wait(lambda:visible(query) and text(query)=="网页直达","back from unsaved form")
        side(2,query)
        wait(lambda:visible(first) and text(first)=="side-button-draft","restore unsaved form")
        print("PASS side buttons preserve unsaved website draft")
        key(27,first)
        wait(lambda: visible(query) and text(query)=="网页直达","back from command restores query directly")
        close()
        tray()
        shown(828,640)
        wait(lambda: value("View")==2,"legacy TrayExpands=false cannot restore the old home")
        assert not owned("TrayPanel") and not visible(editor)
        key(115)
        shown(828,434)
        close()
        assert cfg()["Choices"]["old"]=="site:aa" and cfg()["Aliases"]["site:aa"]=="问答"
        # Only the installed-mode test profile contains this legacy library.
        folder=work/"Profile/Data/SpaceNotes"
        folder.mkdir(parents=True,exist_ok=True)
        tags=["收件","双语校读"]
        def body(tag):
            return "fixture-"+tag+"\n第二行"
        data={"tags":tags,"tag_ids":[17,91],"rows":[
            {"tags":[tag],"text":body(tag),"star":tag == tags[1]} for tag in tags
        ],"paper":None,"text_px":36}
        library=folder/"Snippets.json"
        library.write_text(json.dumps(data),encoding="utf-8-sig")
        original=library.read_bytes()
        # begin() above requires a private noninteractive station. Sample a
        # synthetic screen, including the one-pixel turquoise target at 101,100.
        def copied():
            kernel = c.WinDLL("kernel32", use_last_error=True)
            if not _api(u, "OpenClipboard", w.BOOL, w.HWND)(0):
                return None
            try:
                handle = _api(u, "GetClipboardData", w.HANDLE, w.UINT)(13)
                if not handle:
                    return None
                ptr = _api(kernel, "GlobalLock", c.c_void_p, w.HANDLE)(handle)
                assert ptr
                try:
                    return c.wstring_at(ptr)
                finally:
                    _api(kernel, "GlobalUnlock", w.BOOL, w.HANDLE)(handle)
            finally:
                _api(u, "CloseClipboard", w.BOOL)()

        def pick(search=False):
            if search:
                invoke()
                set_edit(query, "取色")
                key(13)
            else:
                post_to(frame, 0x8001, 55)
            h = wait(lambda: owned("Picker"), "picker opened")
            wait(lambda: visible(h) and not visible(panel), "only picker visible")
            return h

        # Win32 isolates input by desktop, but the clipboard belongs to
        # the window station. Other private workers may share this station.
        sequence = _api(u, "GetClipboardSequenceNumber", w.DWORD)
        station = _check(_api(u, "GetProcessWindowStation", w.HANDLE)())
        enum_type = c.WINFUNCTYPE(w.BOOL, w.LPWSTR, w.LPARAM)
        enum_desktops = _api(u, "EnumDesktopsW", w.BOOL, w.HANDLE, enum_type, w.LPARAM)
        def desktop_count():
            count = 0
            def found(name, _):
                nonlocal count
                count += 1
                return True
            _check(enum_desktops(station,enum_type(found),0))
            return count

        def clipboard_idle():
            before = sequence()
            time.sleep(.36)
            return before == sequence()

        # Never hold an open clipboard over the action, or retry a failed
        # cancellation. Either would hide a write by the application.
        wait(clipboard_idle, "private clipboard busy before sampling", 20)
        print("PICK_STATION desktops",desktop_count(),flush=True)

        def finish(h, message, wp, lp, expected):
            before = sequence()
            post_to(h, message, wp, lp)
            wait(lambda: closed("Picker"), "picker closed")
            try:
                wait(lambda: copied()==expected, "picker " + expected)
            except AssertionError:
                print("PICK_CHECK",hex(message),before,sequence(),"empty" if copied() is None else "different",
                      "desktops",desktop_count(),flush=True)
                raise
            if os.environ.get("SPACE_TEST_PICKER_STRESS")=="1":
                print("PICK_CHECK",hex(message),before,sequence(),"matched","desktops",desktop_count(),flush=True)

        h = pick(True)
        # Force each queued dirty area to paint before timing the next move.
        # Includes synchronous message round trips, excludes DWM and display latency.
        samples = []
        for i in range(660):
            x = 140 + abs(i % 320 - 160)
            y = 130 + abs(i % 180 - 90)
            t = time.perf_counter_ns()
            send(h, 0x200, 0, x | (y << 16))
            send(h, 0x0f, 0, 0)
            if i >= 60:
                samples.append((time.perf_counter_ns() - t) / 1e6)
        samples.sort()
        print("Picker move+paint (600, ms) median %.3f p95 %.3f max %.3f" %
              (samples[299], samples[569], samples[-1]))
        post_to(h, 0x200, 0, 100 | (100 << 16))
        post_to(h, 0x20a, 120 << 16)
        post_to(h, 0x100, 39)
        finish(h, 0x100, 13, 0, "#00F2B1")
        h = pick()
        post_to(h, 0x100, 9)
        finish(h, 0x201, 1, 0, "236A8E")
        finish(pick(), 0x100, 27, 0, "236A8E")
        def confirm_right_click():
            if desktop_count() > 1:
                wait(clipboard_idle,"another private clipboard writer",20)
            h = pick()
            post_to(h, 0x100, 9)
            post_to(h, 0x100, 9)
            finish(h, 0x201, 1, 101 | (100 << 16), "rgb(0, 242, 177)")
            rgb_sequence = sequence()
            invoke()
            key(115)
            shown(828, 640)
            tap(276, 102)
            wait(lambda: value("View")==4, "tools for picker")
            tap(100, 450)
            h = wait(lambda: owned("Picker"), "picker from tools")
            wait(lambda: visible(h) and not visible(panel), "tools hidden before sampling")
            finish(h, 0x204, 2, 0, "rgb(0, 242, 177)")
            assert sequence()==rgb_sequence, "cancelling the tools picker rewrote the private clipboard"

        confirm_right_click()
        if os.environ.get("SPACE_TEST_PICKER_STRESS")=="1":
            # Exercise consecutive picks in the same suite, including the
            # mist readout. Only the synthetic station has a fixture target.
            saved_frame=appearance_path.read_bytes()
            try:
                for name in ("Senyu","Nord","Senyu"):
                    prefs=json.loads(saved_frame)
                    prefs["Theme"]=name
                    replace_appearance(json.dumps(prefs).encode("utf-8"))
                    wait(lambda:prop(panel,"SpaceTome.Launcher.ThemePaper")==APPEARANCES[name][1]+1,
                         "hidden host receives "+name)
                    for _ in range(5):
                        confirm_right_click()
                    print("PASS repeated right-click cancellation",name,5,flush=True)
            finally:
                replace_appearance(saved_frame)
            wait(lambda:prop(panel,"SpaceTome.Launcher.ThemePaper")==APPEARANCES[json.loads(saved_frame)["Theme"]][1]+1,
                 "restore picker test appearance")
        # Changing resolution or closing from outside must release the frozen
        # frame and allow the next invocation without touching the clipboard.
        finish(pick(), 0x007e, 0, 0, "rgb(0, 242, 177)")
        finish(pick(), 0x0010, 0, 0, "rgb(0, 242, 177)")
        print("PASS screen picker search, pixel nudge, wheel, click, formats, cancel and reopen")

        # The editor is owned by this SpaceTome process. Invoke its actual
        # page button via a fixture-only command, then drive the same grid.
        def rendered(window, rgb):
            return prop(window, "SpaceTome.Color.Sample") == rgb + 1

        def studio_grid(window):
            post_to(window, 0x8000+504, 1)
            grid = wait(lambda: owned("Picker"), "grid from native color editor")
            wait(lambda: visible(grid) and not visible(window), "editor hidden during capture")
            return grid

        h = pick()
        post_to(h, 0x200, 0, 101 | (100 << 16))
        finish(h, 0x100, 0x45, 0, "rgb(0, 242, 177)")
        studio = wait(lambda: owned("ColorStudio"), "native color studio")
        wait(lambda: visible(studio) and rendered(studio, 0x00f2b1), "first color rendered", 22)
        assert not (work / "TrialBrowser").exists()
        def studio_mode(pinned):
            ex = u.GetWindowLongW(studio,-20)
            return ex & 0x40080 == (0x40000 if pinned else 0x80) and not ex & 8
        assert text(studio)=="SpaceColor" and studio_mode(False)
        icon_class = _api(u, "GetClassLongPtrW", w.HANDLE, w.HWND, c.c_int)
        assert icon_class(studio,-14) and icon_class(studio,-14)!=icon_class(frame,-14)
        assert all(send(studio,0x7f,i,0) for i in (0,1))
        zoomed = _api(u, "IsZoomed", w.BOOL, w.HWND)
        iconic = _api(u, "IsIconic", w.BOOL, w.HWND)
        assert not (work / "TrialColorView").exists()
        with recording_state(17):
            key(68,studio)
            time.sleep(.12)
        wait(lambda:studio_mode(True),"Ctrl+D pins color window")
        post_to(studio,0x8000+504,11)
        wait(lambda:zoomed(studio),"maximize pinned studio")
        post_to(studio,0x8000+504,10)
        wait(lambda:studio_mode(False) and not zoomed(studio),"unpin and restore studio")
        assert visible(studio)
        cw,ch = dims(studio)
        assert abs(cw/ch-912/584)<0.01, (cw,ch)
        def page_is(n):
            return prop(studio, "SpaceTome.Color.Page")==n
        print("SpaceColor client", cw,ch)
        def studio_click(x,y):
            pt=round(x*cw/912)|(round(y*ch/584)<<16)
            post_to(studio,0x201,1,pt)
            post_to(studio,0x202,0,pt)
        edit_child=_api(u,"FindWindowExW",w.HWND,w.HWND,w.HWND,w.LPCWSTR,w.LPCWSTR)
        studio_click(675,255)
        field=wait(lambda:edit_child(studio,None,"Edit",None),"native color input")
        wait(lambda:visible(field),"HEX field active")
        set_edit(field,"#ff0000")
        for pinned in (True,False):
            with recording_state(17):
                key(68,field)
                wait(lambda:studio_mode(pinned) and visible(studio),"pin while editing HEX")
            assert visible(field) and text(field)=="#ff0000"
        key(13,field)
        wait(lambda:rendered(studio,0xff0000),"native HEX edit")
        studio_click(278,331)
        wait(lambda:rendered(studio,0xffffff),"wheel center removes saturation")
        studio_click(702,86)
        wait(lambda:rendered(studio,0xff0000),"undo wheel")
        studio_click(702,86)
        wait(lambda:rendered(studio,0x00f2b1),"undo native input")
        post_to(studio,0x8000+504,4)
        wait(lambda: page_is(2),"traditional colors")
        post_to(studio,0x20c,1<<16,0)  # XBUTTON1
        wait(lambda: page_is(1),"back to editor")
        post_to(studio,0x20c,2<<16,0)  # XBUTTON2
        wait(lambda: page_is(2),"forward to traditional colors")
        studio_click(159,264)
        wait(lambda: copied()=="#FFF799" and page_is(2),"single card click copies HEX")
        post_to(studio,0x319,0,1<<16)  # APPCOMMAND_BROWSER_BACKWARD
        wait(lambda: page_is(1),"back after copy")
        saved = work / "Profile/Config/SpaceColor/favorites.txt"
        post_to(studio,0x8000+504,3)
        wait(lambda: saved.is_file() and saved.read_text()=="#00F2B1","profile color saved")
        h = studio_grid(studio)
        assert icon_class(studio,-14)==icon_class(h,-14)
        finish(h, 0x201, 1, 0, "#FFF799")
        wait(lambda: visible(studio) and rendered(studio,0x236a8e), "selected color returned to same editor")
        for message, wp in ((0x100,27),(0x204,2),(0x10,0),(0x7e,0)):
            h = studio_grid(studio)
            post_to(h,0x200,0,101 | (100 << 16))
            finish(h,message,wp,0,"#FFF799")
            wait(lambda: visible(studio) and rendered(studio,0x236a8e), "cancel retains color")
        post_to(studio,0x8000+504,2)
        wait(lambda: rendered(studio,0x00f2b1),"undo after repeated cancellation")
        h = studio_grid(studio)
        finish(h,0x100,13,0,"#FFF799")
        wait(lambda: visible(studio) and rendered(studio,0x236a8e),"Enter samples without copying")
        def launch_editor():
            invoke()
            set_edit(query, "SpaceColor")
            key(13)
            wait(lambda: not visible(panel), "studio search")
            return wait(lambda: owned("ColorStudio"), "host editor opened")
        post_to(studio,0x8000+504,10)
        wait(lambda:studio_mode(True),"pin after sampling")
        post_to(studio,0x8000+504,12)
        wait(lambda:iconic(studio),"minimize pinned studio")
        assert launch_editor()==studio
        wait(lambda:visible(studio) and not iconic(studio) and studio_mode(True),"restore pinned studio")
        # External close while the studio is hidden must cancel its grid.
        studio_grid(studio)
        post_to(studio,0x10)
        wait(lambda: closed("ColorStudio") and closed("Picker"),"studio and grid closed")
        assert copied()=="#FFF799"
        saved.write_text("  #00f2b1  \n\n \t\n", encoding="utf8")
        studio = launch_editor()
        wait(lambda: visible(studio) and rendered(studio,0x236a8e),"reopen with last sample",22)
        assert studio_mode(False)
        send(studio,6,0,0)
        wait(lambda:not visible(studio),"temporary studio dismissed on blur")
        assert launch_editor()==studio
        wait(lambda:visible(studio) and studio_mode(False),"recall temporary studio")
        post_to(studio,0x8000+504,10)
        wait(lambda:studio_mode(True),"retain studio during live comparison")
        post_to(studio,0x8000+504,4)
        wait(lambda: page_is(2),"reopened library responds")
        post_to(studio,0x319,0,1<<16)
        wait(lambda: page_is(1) and rendered(studio,0x236a8e),"back to reopened editor")
        post_to(studio,0x8000+504,3)
        wait(lambda: saved.read_text()=="#236A8E\n#00F2B1","favorites persist across reopening")
        post_to(studio,0x8000+504,3)
        wait(lambda: saved.read_text()=="#00F2B1","unfavorite one color")
        post_to(studio,0x8000+504,4)
        wait(lambda: page_is(2),"traditional colors after reopen")
        # One real switch must update visible, pinned surfaces and a second GUI process.
        post_to(frame,0x8001,41)
        layout=wait(lambda:find("SpaceLayout.Window",None),"layout for live comparison")
        layout_theme("Nord")
        pin_layout()
        def pin_popup(cmd, cls):
            h=wait(lambda:find(cls,None),cls)
            assert owner(h)==host.pid
            post_to(frame,0x8001,cmd)
            wait(lambda:visible(h),cls+" shown")
            with recording_state(17):
                key(68,h)
                time.sleep(.10)
            return h
        sound=pin_popup(51,"SpaceSound.Panel")
        network=pin_popup(53,"SpaceMonitor.Network")
        invoke()
        all_windows=(panel,sound,network,layout,studio)
        snapshots=[]
        def rendered_motion(h):
            return prop(h,"SpaceTome.Motion.Level")
        def check_motion(theme, fixed=False):
            # The station has no visible DC. Compare the effective policy
            # on real print/retained buffers and the native studio.
            # Timer tests run on the separate desktop with a real paint DC.
            if rendered_motion(panel)==4:
                print("System animations unavailable in this station")
                return
            level=1+int(theme in ("Nord", "Senyu", "NordLight"))
            handles=(panel,sound,network,layout)
            want=[level,2 if fixed else level,level,level]
            def levels():
                return [rendered_motion(win) for win in handles]
            wait(lambda:levels()==want,f"motion policies {theme}, fixed={fixed} {levels()} vs {want}")
            wait(lambda:prop(studio,"SpaceTome.Color.Motion")==level,"editor motion")
            print("MOTION_POLICY",theme,fixed,levels(),prop(studio,"SpaceTome.Color.Motion"),flush=True)
        def capture_studio(seq):
            png=frames/f"{seq:02}-Color.png"
            assert not png.exists()
            assert send(studio,0x8000+620,seq,0),"native color preview"
            assert png.read_bytes().endswith(b"IEND\xaeB\x60\x82")
            return png
        def verify_theme(theme, sound_fixed=False):
            seq=len(snapshots)+1
            index,paper,header,_,material=APPEARANCES[theme]
            wait(lambda:suite_theme()["Theme"]==theme and value("Theme")==index,"live host")
            layout_theme(theme)
            assert prop(panel,"SpaceTome.Launcher.ThemePaper")==1+paper
            assert prop(panel,"SpaceTome.Launcher.ThemeMaterial")==material
            wait(lambda:prop(studio,"SpaceTome.Color.Surface")==1+paper,"native palette")
            assert page_is(2) and rendered(studio,0x236a8e)
            assert all(visible(h) for h in all_windows), ("live windows",[(h,visible(h)) for h in all_windows])
            def check_header(h,expected):
                # Headless stations can suppress spontaneous WM_PAINT.
                observed=send(h,0x8000+620,seq,0)
                assert observed==1+expected,(theme,h,hex(expected),hex((observed or 0)-1))
                return hex(observed-1)
            colors=[check_header(sound, APPEARANCES["Nord"][2] if sound_fixed else header),
                    check_header(network,header)]
            for h in (panel,layout):
                assert send(h,0x8000+620,seq,0),"isolated print failed"
            capture_studio(seq)
            check_motion(theme,sound_fixed)
            images={module:f"{seq:02}-{module}."+("png" if module=="Color" else "bmp") for module in ("Host","Sound","Network","Layout","Color")}
            for file in images.values():
                data=(frames/file).read_bytes()
                assert len(data)>2048 and (file.endswith(".png") or data[:2]==b"BM"),(file,len(data))
            snapshots.append(dict(theme=theme,fixed_mixer=sound_fixed,handles=all_windows,
                header=colors,css=hex(prop(studio,"SpaceTome.Color.Surface")-1),files=images))
            (frames/"frames.json").write_text(json.dumps(snapshots,indent=2),encoding="utf8")
            print("LIVE_THEME",theme,"HWND",all_windows,"header RGB",colors,"studio RGB",hex(prop(studio,"SpaceTome.Color.Surface")-1),flush=True)
        verify_theme("Nord")
        for expected in ROTATION:
            rotate_stamp()
            verify_theme(expected)
        # Exclude the already visible sound popup, switch the host and restore
        # its policy while the other windows continue following.
        def module_page():
            options()
            tap(83,195)
            appearance_card(466,436)
        def leave_modules():
            appearance_back()
            tap(39,37)
            shown(828,434)
        module_page()
        tap(466,165)
        wait(lambda:suite_theme()["Modules"].get("SpaceSound",{}).get("Theme")=="Nord","fix sound")
        leave_modules()
        rotate_stamp()
        verify_theme("Glass",sound_fixed=True)
        rotate_stamp()
        verify_theme("Senyu",sound_fixed=True)
        module_page()
        tap(310,165)
        wait(lambda:"SpaceSound" not in suite_theme()["Modules"],"sound follows")
        leave_modules()
        verify_theme("Senyu")
        rotate_stamp()
        wait(lambda:suite_theme()["Theme"]=="NordLight","rotate through winter fjord")
        rotate_stamp()
        verify_theme("Desk")
        rotate_stamp()
        verify_theme("Nord")
        print("PASS same visible mixer freezes its actual header on Nord and rejoins Senyu")
        options()
        tap(83,195)
        appearance_home()
        assert suite_theme()["Motion"]=="Subtle"
        if rendered_motion(panel)!=4:
            # A print synchronizes the animation policy even when WM_PAINT
            # is suppressed. Reuse the last slot after each transient check.
            for level,ix in (("Off",0),("Natural",2),("Subtle",1)):
                motion(level)
                wait(lambda:prop(panel,"SpaceTome.Launcher.ThemeMotion")==ix+1,"live launcher motion")
                wait(lambda:prop(studio,"SpaceTome.Color.Motion")==ix+1,"live picker motion")
                for win, module in ((panel,"Host"),(sound,"Sound"),(network,"Network")):
                    assert send(win,0x8000+620,12,0)
                    (frames/f"12-{module}.bmp").unlink()
                wait(lambda:all(rendered_motion(win)==ix+1 for win in (sound,network,layout)),"live panel motion")
                if not ix:
                    assert all((prop(win,"SpaceTome.Motion.Interval") or 0)<=1 for win in (panel,sound,network,layout))
            print("PASS motion off, natural and subtle policies on five live views without replacement")
        tap(39,37)
        shown(828,434)
        assert all(visible(win) for win in all_windows) and page_is(2) and rendered(studio,0x236a8e)
        assert saved.read_text()=="#00F2B1"
        close()
        wait(lambda:(prop(panel,"SpaceTome.Motion.Interval") or 0)<=1,"hidden panel timer stopped")
        for live_popup in (network,sound):
            post_to(live_popup,0x10)
            wait(lambda:not visible(live_popup),"close pinned popup")
        post_to(frame,0x8001,41)
        wait(lambda:not find("SpaceLayout.Window",None),"close re-themed layout")
        print("PASS five live windows, real panel pixels, fixed handles, studio page, sample and favorites")
        original_appearance=appearance_path.read_bytes()
        def external_palette(name, fixed_color=None):
            prefs=json.loads(original_appearance)
            prefs["Theme"]=name
            if fixed_color:
                prefs.setdefault("Modules",{})["SpaceColor"]={"Mode":"Fixed","Theme":fixed_color}
            replace_appearance(json.dumps(prefs).encode("utf-8"))
            paper=APPEARANCES[name][1]
            wait(lambda:prop(panel,"SpaceTome.Launcher.ThemePaper")==paper+1,"hidden host receives theme")
            color_paper=APPEARANCES[fixed_color or name][1]
            # A hidden native window has no painted frame. While sampling we
            # verify the live grid pixels below, then the editor on return.
            if visible(studio):
                wait(lambda:prop(studio,"SpaceTome.Color.Surface")==color_paper+1,"color window receives theme")
            else:
                assert visible(owned("Picker"))
        try:
            external_palette("Glass",fixed_color="Senyu")
            external_palette("NordLight",fixed_color="Senyu")
            external_palette("NordLight")
            assert page_is(2) and rendered(studio,0x236a8e) and studio_mode(True)
            print("PASS SpaceColor retains its own theme and rejoins the host on the same page")
            post_to(studio,0x8000+504,8)
            wait(lambda:page_is(1),"color wheel displayed")
            seq=len(snapshots)
            for name in APPEARANCES:
                external_palette(name)
                assert page_is(1) and rendered(studio,0x236a8e)
                seq+=1
                shutil.copyfile(capture_studio(seq),frames/f"{name}-wheel.png")
                if name=="Desk":
                    studio_click(44,325)
                    wait(lambda:rendered(studio,0xed7357),"coral paint well")
                    studio_click(702,86)
                    wait(lambda:rendered(studio,0x236a8e),"undo paint well")
                    print("PASS Desk paint well changes the editor sample and supports undo")
            post_to(studio,0x8000+504,9)
            wait(lambda:page_is(3),"color favorites displayed")
            for name in reversed(APPEARANCES):
                external_palette(name)
                assert page_is(3) and rendered(studio,0x236a8e)
                seq+=1
                shutil.copyfile(capture_studio(seq),frames/f"{name}-favorites.png")
            previews=[(frames/f"{name}-{view}.png").read_bytes()
                      for view in ("wheel","favorites") for name in APPEARANCES]
            assert len(set(previews))==len(previews),"stale studio capture"
            print("PASS distinct wheel and favorite frames in each active theme")
            post_to(studio,0x8000+504,4)
            wait(lambda:page_is(2),"return to traditional colors")
            grid=studio_grid(studio)
            send(grid,0x200,0,101 | (100<<16))
            for seq,name in enumerate(APPEARANCES,1):
                external_palette(name)
                assert grid==owned("Picker") and visible(grid)
                assert send(studio,0x8000+620,seq,0)==0x00f2b1+1,"grid pixel altered"
            assert len({(frames/f"{seq:02}-Color.bmp").read_bytes()
                        for seq in range(1,1+len(APPEARANCES))}) == len(APPEARANCES)
            finish(grid,0x100,27,0,"#FFF799")
            wait(lambda:visible(studio) and rendered(studio,0x236a8e) and page_is(2),"preserve color and page")
            assert studio_mode(True)
            wait(lambda:prop(studio,"SpaceTome.Color.Surface")==1+APPEARANCES[name][1],"paint updated theme on return")
            assert saved.read_text()=="#00F2B1"
        finally:
            replace_appearance(original_appearance)
        wait(lambda:prop(studio,"SpaceTome.Color.Surface")==0x142d43+1,"original theme restored")
        print("PASS same color editor and favorites, hidden host, grid readout switches around unchanged #00F2B1 pixel")
        # Check the actual font policy of the current window.
        def probe_fonts():
            post_to(studio,0x8000+504,7)
            return prop(studio,"SpaceTome.Color.Fonts")
        wait(lambda: probe_fonts()==1,"initial SpaceColor faces")
        # Hold an unsaved clip draft while committing the host preference.
        post_to(frame,0x8001,50)
        clip=wait(lambda:owned("Clip"),"open collection for live fonts")
        from clip_station import card_text, metric, snapshot
        clip_text=get_child(clip,503)
        wait(lambda:visible(clip) and card_text(clip,work/'Profile')==body(tags[1]),"initial collection")
        with recording_state(17):
            key(68,clip)
        wait(lambda:u.GetWindowLongW(clip,-20)&0x40000,"clip and studio pinned together")
        assert visible(studio) and studio_mode(True)
        for kind in (0,1):
            icons = {send(h,0x7f,kind,0) for h in (studio,clip)}
            assert len(icons)==2 and 0 not in icons and icon_class(frame,-14) not in icons
        with recording_state(17):
            key(68,clip)
        wait(lambda:u.GetWindowLongW(clip,-20)&0x80,"only the clip returns to transient mode")
        assert visible(clip) and visible(studio) and studio_mode(True)
        print("PASS independent clip and studio icons and pin states")
        key(0x71,clip)
        wait(lambda:visible(clip_text),"editing while host font changes")
        send(clip_text,0xb1,3,8)
        held=send(clip_text,0xb0,0,0)
        face_before=edit_font(clip_text)
        assert face_before[2]==400
        invoke()
        options()
        set_edit(search,"SpaceColor")
        key(13,search)
        wait(lambda: visible(editor) and "面板外观" in text(editor),"host typography settings")
        press_editor(268,183)
        press_editor(147,181)
        press_editor(268,227)
        press_editor(147,93)
        press_editor(335,402)
        # Exercise both former ceilings, then press each disabled '+' again.
        # Neither the committed fonts nor a live editing draft may change yet.
        for y,steps in [(271,11),(315,10)]:
            for _ in range(steps):
                press_editor(343,y)
        assert probe_fonts()==1
        assert edit_font(clip_text)==face_before
        press_editor(303,533)
        wait(lambda: not visible(editor),"save typography")
        wait(lambda: probe_fonts()==2,"live SpaceColor font families and bold")
        assert page_is(2) and rendered(studio,0x236a8e)
        appearance=json.loads((work/"Profile/Config/SpaceKeys/panel.json").read_text("utf-8-sig"))
        assert appearance["bold"] and appearance["font"]!=appearance["digits"]
        assert (appearance["body"], appearance["secondary"]) == (30, 26)
        wait(lambda:edit_font(clip_text)[2]==700,"saved bold on the still-open clip editor")
        face,px,_=edit_font(clip_text)
        assert face==appearance['font'] and px==face_before[1], (face,px,face_before,appearance['font'])
        assert visible(clip_text) and get_child(clip,503)==clip_text
        assert send(clip_text,0xb0,0,0)==held and text(clip_text)==body(tags[1])
        # Reopen the saved style, step down from both limits and restore
        # default sizes before other tests that assert the default geometry.
        wait(lambda:visible(search),"host search after save")
        set_edit(search,"SpaceColor")
        key(13,search)
        wait(lambda:visible(editor) and "面板外观" in text(editor),"reopen large typography")
        for y,steps in [(271,10),(315,9)]:
            for _ in range(steps):
                press_editor(243,y)
        press_editor(303,533)
        wait(lambda:not visible(editor),"restore text sizes")
        restored=json.loads((work/"Profile/Config/SpaceKeys/panel.json").read_text("utf-8-sig"))
        assert restored==dict(appearance,body=20,secondary=17)
        assert probe_fonts()==2 and page_is(2) and rendered(studio,0x236a8e)
        assert send(clip_text,0xb0,0,0)==held and text(clip_text)==body(tags[1])
        print("PASS 30/26 size limits save, reopen and decrease without a font, sample or draft reset")
        # Leave the settings page before returning focus to the held clip
        # draft, so the launcher's restore-last-page option remains testable.
        if visible(panel):
            if visible(search):
                tap(85,146)
                key(27,search)
            close()
        key(27,clip_text)
        wait(lambda:not visible(clip_text),"cancel live font test")
        post_to(clip,0x10)
        wait(lambda:not visible(clip),"dismiss collection")
        print("PASS host font and bold apply live to an open clip edit without losing selection or changing its size")
        print("PASS saved host fonts reach the open SpaceColor window without resetting color or page")
        post_to(studio,0x8000+504,6)
        wait(lambda: closed("ColorStudio"),"Escape from the library")
        # Close immediately and verify a fresh native window.
        post_to(frame,0x8001,422)
        early = wait(lambda:owned("ColorStudio"),"opening studio")
        post_to(early,0x10)
        wait(lambda:closed("ColorStudio"),"close during initialization")
        minimize = _api(u, "ShowWindowAsync", w.BOOL, w.HWND, c.c_int)
        post_to(frame,0x8001,422)
        studio = wait(lambda:owned("ColorStudio"), "fresh studio")
        wait(lambda:prop(studio,"SpaceTome.Test.ColorReady"),"fresh studio painted")
        _check(minimize(studio,7))  # SW_SHOWMINNOACTIVE, private station only
        wait(lambda:iconic(studio), "minimized after first paint")
        post_to(studio,0x8000+504,7)
        time.sleep(.1)
        assert iconic(studio), "a repaint restored the editor"
        assert launch_editor()==studio
        wait(lambda:not iconic(studio) and rendered(studio,0x236a8e),"ready after early close",22)
        print("PASS native redraw leaves the studio minimized until the next explicit launch")
        post_to(studio,0x10)
        wait(lambda:closed("ColorStudio"),"final studio close")
        print("PASS special install path, early close, close during pick and blank lines in favorites")
        print("PASS SpaceColor back and forward, copy without navigation and Escape")
        print("PASS native color studio, grid round trip, cancel, undo, single instance, E, direct launch and last sample")


        # A migrated collection is part of this host. It must not start the
        # former editor or a separate notes window, even through old aliases.
        post_to(frame,0x8001,50)
        h=wait(lambda:owned("Clip"),"F3 opens my collection")
        edit=get_child(h,503)
        wait(lambda:visible(h) and card_text(h,work/'Profile')==body(tags[1]),"first imported phrase")
        assert owner(h)==host.pid and owner(edit)==host.pid
        assert not find("SpaceNotes.Window",None) and not find("SpaceNotes.Snippets",None)
        index=work/"Profile/Config/SpaceClipTags.json"
        wait(index.exists,"publish tag-only index")
        catalog=json.loads(index.read_bytes())
        assert [(e["name"],e["count"]) for e in catalog[:3]]==[("提示词",0),("通用",0),("网址",0)]
        assert [(e["name"],e["id"],e["count"]) for e in catalog[3:]]==[(tags[0],17,1),(tags[1],91,1)]
        assert len({e["id"] for e in catalog if e["id"]})==5
        assert all(set(t)=={"name","id","count"} for t in catalog)
        key(0x71,h)
        wait(lambda:visible(edit) and text(edit)==body(tags[1]),"edit imported phrase in host")
        raw=c.create_unicode_buffer(100)
        send(edit,13,len(raw),c.addressof(raw))
        assert raw.value==body(tags[1]).replace("\n","\r\n") and send(edit,0xba,0,0)==2
        set_edit(edit,"fixture-unsaved")
        send(edit,0xb1,7,7)
        insertion=c.create_unicode_buffer("!")
        send(edit,0xc2,1,c.addressof(insertion))
        draft=text(edit)
        assert draft=="fixture!-unsaved" and send(edit,0xc6,0,0)
        send(edit,0xb1,2,6)
        selected=send(edit,0xb0,0,0)
        original_appearance=appearance_path.read_bytes()
        reading=[]
        try:
            for seq,theme in enumerate(APPEARANCES,1):
                setting=json.loads(original_appearance)
                setting["Theme"]=theme
                setting["Modules"].pop("SpaceClip",None)
                replace_appearance(json.dumps(setting).encode("utf-8"))
                wait(lambda:prop(panel,"SpaceTome.Launcher.ThemePaper")==APPEARANCES[theme][1]+1,"live collection theme")
                time.sleep(.2)
                assert send(h,0x8000+620,seq,0),"collection frame"
                path=frames/f"{seq:02}-Clip.bmp"
                bmp=path.read_bytes()
                width=int.from_bytes(bmp[18:22],"little")
                height=abs(int.from_bytes(bmp[22:26],"little",signed=True))
                offset=54+4*(width*(height//2)+width//2)
                surface=int.from_bytes(bmp[offset:offset+3],"little")
                assert get_child(h,503)==edit and visible(edit)
                assert send(edit,0xb0,0,0)==selected and send(edit,0xc6,0,0)
                assert text(edit)==draft and library.read_bytes()==original
                reading.append(dict(theme=theme,surface=surface,hwnd=h,edit=edit,file=path.name))
            assert len({v['surface'] for v in reading})>=2,reading
            (frames/"snippets.json").write_text(json.dumps(reading,indent=2),encoding="utf-8")
        finally:
            replace_appearance(original_appearance)
        assert send(edit,0x304,0,0) and text(edit)=="fixture-unsaved"
        post_to(h,0x10)
        post_to(frame,0x8001,50)
        time.sleep(.2)
        assert visible(h) and visible(edit) and text(edit)=="fixture-unsaved"
        assert library.read_bytes()==original
        key(27,edit)
        wait(lambda:not visible(edit),"leave phrase editor")
        post_to(h,0x10)
        wait(lambda:not visible(h),"hide collection")
        print("PASS collection migration, live themes, undo, selection, non-destructive close and tag-only index")

        def launch_collection(term):
            invoke()
            set_edit(query,term)
            wait(lambda:value("View")==0 and value("Matches")>0,"find "+term)
            time.sleep(.16)
            key(13)
            wait(lambda:not visible(panel) and visible(h),"launch "+term)
            assert owned("Clip")==h and not find("SpaceNotes.Snippets",None)
        # Use a real independently pinned clipboard with a different host.
        prefs=suite_theme()
        prefs["Modules"]["SpaceClip"]={"Mode":"Fixed","Theme":"Desk"}
        def maple(rgb):
            # Inside the wooden top rail. Its colour varies slightly with DPI.
            red,green,blue = rgb>>16, (rgb>>8)&255, rgb&255
            return red>=210 and red-green>=15 and green-blue>=38 and 82<=blue<=190
        try:
            replace_appearance(json.dumps(prefs).encode("utf-8"))
            launch_collection("文匣")
            wait(lambda:card_text(h,work/'Profile')==body(tags[1]),"Desk collection")
            header=snapshot(h,work,11,"desk-collection.png")
            assert maple(header),hex(header)
            assert prop(panel,"SpaceTome.Launcher.ThemePaper")==APPEARANCES["Nord"][1]+1
            post_to(h,0x10)
            wait(lambda:not visible(h),"hide after Desk collection")
            launch_collection("剪藏")
            header=snapshot(h,work,12,"desk-clip.png")
            assert maple(header),hex(header)
            post_to(h,0x10)
            wait(lambda:not visible(h),"hide after Desk history")
        finally:
            replace_appearance(original_appearance)
        print("PASS independent Desk clip and collection with the host still on Nord")
        for term,expected in [("文匣",tags[1]),(tags[1],tags[1]),("重点收藏",tags[1]),("我的收藏",tags[1])]:
            launch_collection(term)
            wait(lambda:card_text(h,work/'Profile')==body(expected),"first collection entry for "+term)
            if term==tags[1]:
                wait(lambda:cfg()["Recent"][0]=="wenxia:91","stable tag ID")
            post_to(h,0x10)
            wait(lambda:not visible(h),"hide after lookup")
        # An old launcher shortcut may still call the retired SpaceNotes
        # entry directly. Check the actual child, not a fabricated host message.
        relay=Child(work/"Modules/SpaceNotes/SpaceNotes.exe","--snippets","--daily","--tag-id=91")
        assert relay.wait(6)==0,"legacy entry must forward and exit"
        wait(lambda:visible(h) and card_text(h,work/'Profile')==body(tags[1]),"legacy label route")
        assert owned("Clip")==h and not find("SpaceNotes.Snippets",None)
        post_to(h,0x10)
        wait(lambda:not visible(h),"hide after old shortcut")
        print("PASS old SpaceNotes label invocation hands off to the existing host")
        launch_collection("新建短语")
        wait(lambda:visible(edit) and not text(edit),"new phrase empty")
        key(27,edit)
        wait(lambda:not visible(edit),"leave editor")
        post_to(h,0x10)
        wait(lambda:not visible(h),"hide new phrase view")
        launch_collection("剪藏设置")
        wait(lambda:not bool(metric(h,0)) and not visible(edit),"direct settings")
        key(27,h)
        wait(lambda:card_text(h,work/'Profile')==body(tags[1]),"return from settings to the previous collection")
        post_to(h,0x10)
        wait(lambda:not visible(h),"close clip settings")
        def inline_keys():
            wait(lambda:visible(h) and not visible(panel),"open clip key settings")
            assert not bool(metric(h,0)) and not visible(edit)
            key(0x28,h)
            key(13,h)
            key(27,h)
            # In the key list Esc first cancels capture. In General the same
            # sequence would have returned to the underlying collection.
            assert visible(h) and not bool(metric(h,0)) and not visible(edit)
            key(27,h)
            wait(lambda:card_text(h,work/'Profile')==body(tags[1]),"leave key page for the previous collection")
            post_to(h,0x10)
            wait(lambda:not visible(h),"close clip after key page")
        launch_collection("剪藏快捷键")
        inline_keys()
        invoke()
        options()
        tap(85,531)
        tap(610,494)
        inline_keys()
        print("PASS distinct direct clip key page and module entry, in-row capture, Esc twice")
        invoke()
        options()
        tap(85,531)
        tap(610,443)
        wait(lambda:visible(h) and not visible(panel),"open clip settings from module")
        assert not bool(metric(h,0)) and not visible(edit)
        post_to(h,0x10)
        wait(lambda:not visible(h),"close settings")
        assert not find("SpaceNotes.Window",None)
        assert library.read_bytes()==original
        print("PASS F3, aliases, label, favorites, new phrase and settings all share one host window")
        for cmd, cls in ((51,"SpaceSound.Panel"),(53,"SpaceMonitor.Network")):
            h = wait(lambda:find(cls,None),cls)
            assert owner(h)==host.pid
            post_to(frame,0x8001,cmd)
            wait(lambda:visible(h),cls+" opened")
            assert not get_style(h,-20) & 8
            post_to(h,0x10)
            wait(lambda:not visible(h),cls+" closed")
        post_to(frame,0x8001,52)
        wait(lambda:visible(panel) and value("View")==3,"function opens monitor tab")
        close()
        post_to(frame,0x8001,54)
        wait(lambda:visible(search) and value("Dashboard")==1,"function opens dashboard settings")
        close()
        print("PASS mixer, monitor, network and settings commands")
        print("PASS customization, active themes and preferences, embedded controls, single top-level window")
        # Persist changes via the real settings controls and restart only the
        # private host. Readback of the JSON alone cannot prove live routing.
        reopen_settings()
        duration(723,60)
        home_settings()
        for _ in range(3):
            tap(498,196)
        tap(763,397)
        wait(lambda:cfg()["MinColumns"]==9 and not cfg()["ShowSummary"],"persist nine columns")
        tap(98,266)
        tap(675,531)
        plain_key(0x77)
        wait(lambda:panel_key(69)=={"Mods":0,"KeyCode":119},"remember next key")
        tap(675,404)
        tap(393,450)
        tap(792,450)
        expect_prefix(68,17)
        tap(551,151)
        tap(670,306)
        record_space(17)
        tap(675,355)
        record_space(17,84)
        wait(lambda:cfg()["Hotkey"]=={"Mods":2,"KeyCode":32} and
             functions()["54"]=={"Mods":18,"KeyCode":84},"shared launcher and settings prefix")
        close()
        saved = cfg()
        post_to(frame,0x8001,108)
        assert host.wait(10)==0
        host=Child(work / "SpaceTome.exe")
        frame=wait(lambda:owned("Host"),"restart resident")
        panel=wait(lambda:owned("Launcher"),"restart launcher")
        wait(lambda:prop(panel,"SpaceTome.Launcher.ConfigLoaded")==1,"reload settings")
        query,search=[get_child(panel,i) for i in range(700,702)]
        # This is the restarted, private host. An old raw CHORD must not
        # work. Feed each edge to the same reducer used by global mappings.
        assert owner(panel)==host.pid and not visible(panel)
        send(panel,0x8000+317,2,32)
        assert not visible(panel), "unticketed launch accepted"
        def ctrl_space():
            mapped(0xA2,0x20)
        def settings_chord():
            mapped(0xA2,0x20,0x54)
        ctrl_space()
        shown(900,376)
        open_selected(first_pin(),reopen=ctrl_space)
        open_selected(cfg()["Pins"][0],reopen=ctrl_space)
        print("PASS Ctrl+Space, release both keys, space confirms first recent with digit prefix remapped")
        key(0x77)
        wait(lambda:value("Selected")==2,"remapped Tab after restart")
        expect_prefix(68,17)
        assert all(cfg()[k]==saved[k] for k in ("Summary","Pins","History","ModuleKeys","PanelKeys","Hotkey","ResumeSeconds","Desk"))
        assert cfg()["Desk"]==desk, "saved desk survives a resident restart and later writes"
        assert cfg()["ResumeSeconds"]==60
        # Hold the actual shared prefix through its number hint, including a
        # hold longer than the queue timeout. Only the completed gesture ages.
        def hold(first, second):
            edge(first,1)
            edge(second,1)
            wait(lambda:value("Numbers")==2 and value("Focus"),"pinned hints after delay")
            for _ in range(4):
                edge(0x20,1)
            assert visible(panel) and value("Numbers")==2
        assert cfg()["NumberDelay"] == 180
        hold(0xA2,0x20)
        time.sleep(.45)
        edge(0x20,0)
        wait(hidden,"long hold without a digit closes, keeping Ctrl down")
        edge(0x20,1)
        edge(0x20,0)
        wait(lambda:visible(panel) and value("Focus") and value("Selected")==2,"second tap resumes selection")
        edge(0xA2,0)
        hold(0x20,0xA3)
        edge(0xA3,0)
        edge(0x20,0)
        wait(hidden,"space first, release right Ctrl first after hints")
        mapped(0x20,0xA3)
        wait(lambda:visible(panel) and value("Focus"),"reverse order recall")
        hold(0xA2,0x20)
        for key_code in (27,0x20,0xA2):
            if key_code == 27:
                edge(key_code,1)
            edge(key_code,0)
        wait(lambda:visible(panel) and not value("Numbers"),"Esc cancels the held prefix")
        assert value("Selected")==2 and not text(query)
        hold(0x20,0xA2)
        edge(0x54,1)
        edge(0x54,0)
        edge(0x20,0)
        edge(0xA2,0)
        wait(lambda:visible(search) and value("Dashboard"),"Ctrl+Space+T after the hint")
        settings_chord()
        wait(hidden,"same module shortcut dismisses settings")
        print("PASS real 180 ms pinned hints, long hold, repeat, held Ctrl, reverse order, Esc, third key and module toggle")
        settings_chord()
        wait(lambda:visible(search) and value("Dashboard"),"Ctrl+Space+T after restart")
        duration(639,30)
        tap(98,266)
        tap(849,201)
        wait(lambda:value("KeyOffset")==3,"key offset before Ctrl+Space")
        ctrl_space()
        wait(lambda:not visible(panel),"Ctrl+Space dismisses settings")
        ctrl_space()
        wait(lambda:visible(panel) and visible(search) and value("KeyOffset")==3,"Ctrl+Space reopens last settings page")
        ctrl_space()
        wait(lambda:not visible(panel),"close before expiry")
        if os.environ.get("SPACE_TEST_RESUME_TIMEOUT")=="1":
            start = time.monotonic()
            time.sleep(28)
            ctrl_space()
            wait(lambda:visible(panel) and visible(search) and value("KeyOffset")==3,"Ctrl+Space shortly before expiry")
            print("PASS Ctrl+Space settings before real timeout", round(time.monotonic()-start,2), "seconds")
            ctrl_space()
            wait(lambda:not visible(panel),"close and start a new restore interval")
            start = time.monotonic()
            time.sleep(30.15)
            ctrl_space()
            shown(900,376)
            wait(lambda:value("View")==1 and visible(query) and not text(query) and value("Focus"),"Ctrl+Space after expiry")
            side(1,panel)
            side(2,panel)
            assert visible(panel) and value("View")==1 and visible(query), "expired navigation must not reopen a previous session"
            print("PASS Ctrl+Space fresh home after real timeout", round(time.monotonic()-start,2), "seconds")
            close()
        print("PASS Ctrl+Space toggles settings, duration persisted, no cross-restart page")
        print("PASS settings restart, raw CHORD rejected, custom next key, both Ctrl+Space orders and Ctrl+Space+T")
        # A damaged reload must also guard ordinary settings writes. Only
        # a complete, validated reread may advance the stored revision.
        prior = cfg()
        marker = "SpaceTome.Launcher.ConfigLoaded"
        pref.write_bytes(b"{")
        post_to(frame, 0x8001, 104)
        wait(lambda: not prop(panel, marker), "failed live reload blocks saves")
        settings_chord()
        wait(lambda: visible(search) and value("Dashboard"), "old shortcut preserved")
        tap(723, 454)
        close()
        assert pref.read_bytes() == b"{"
        prior["History"] = ["external history"]
        pref.write_text(json.dumps(prior,ensure_ascii=False),encoding="utf-8")
        post_to(frame, 0x8001, 104)
        wait(lambda: prop(panel, marker)==1, "validated live recovery")
        settings_chord()
        wait(lambda: visible(search) and value("Dashboard"), "settings after recovery")
        duration(723,60)
        assert cfg()["History"] == ["external history"]
        close()
        print("PASS damaged live reload, old shortcut, blocked save and full recovery")

        # Wait for the live controls, not a completed disk write or a forced
        # screenshot. A hidden station can suppress ordinary WM_PAINT.
        sample=work/"配列 示例.json"
        original=(ROOT/"docs/examples/alice.json").read_bytes()
        sample.write_bytes(original)
        expected_board=json.loads(original)
        keyboard=pref.with_name("keyboard.json")
        assert not keyboard.exists()
        def saved_mode(expected):
            try:
                return json.loads(modes.read_bytes())["third"] is expected
            except PermissionError as e:
                if e.winerror not in (5,32):
                    raise
                return False

        def keyboard_menu(pos):
            tap(536,393)
            popup=wait(lambda:find("#32768",None),"keyboard profile menu",4)
            assert owner(popup)==host.pid
            try:
                handle=wait(lambda:send(popup,0x1e1,0,0),"menu handle")
                count=_api(u,"GetMenuItemCount",c.c_int,w.HMENU)
                item=_api(u,"GetMenuItemID",w.UINT,w.HMENU,c.c_int)
                assert [item(handle,n) for n in range(count(handle))]==[1,2]
                for _ in range(pos):post_to(popup,0x100,0x28)
                post_to(popup,0x100,0x0D)
                wait(lambda:not find("#32768",None),"keyboard menu dismissed")
            finally:
                if find("#32768",None)==popup:post_to(popup,0x100,27)

        def local_file_edit(dialog):
            enum_type=c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
            children=[]
            enum=_api(u,"EnumChildWindows",w.BOOL,w.HWND,enum_type,w.LPARAM)
            cls=_api(u,"GetClassNameW",c.c_int,w.HWND,w.LPWSTR,c.c_int)
            get_id=_api(u,"GetDlgCtrlID",c.c_int,w.HWND)
            get_parent=_api(u,"GetParent",w.HWND,w.HWND)
            @enum_type
            def collect(handle,_):
                if visible(handle) and owner(handle)==host.pid:
                    typ=c.create_unicode_buffer(100)
                    cls(handle,typ,100)
                    if typ.value=="Edit":
                        children.append((handle,get_id(handle),get_id(get_parent(handle))))
                return True
            enum(dialog,collect,0)
            eligible=[row[0] for row in children if row[1]==0x480 or row[2]==0x47c]
            return eligible[0] if len(eligible)==1 else children[0][0] if len(children)==1 else None

        def select_demo():
            keyboard_menu(1)
            dialog=wait(lambda:find("#32770",None),"native keyboard JSON dialog",8)
            assert owner(dialog)==host.pid
            try:
                # The shell can expose a transient EDIT while constructing the
                # picker. Require the same enabled input on consecutive turns.
                enabled=_api(u,"IsWindowEnabled",w.BOOL,w.HWND)
                previous=None
                def ready_filename():
                    nonlocal previous
                    assert host.poll() is None, ("picker process exited",host.returncode)
                    edit=local_file_edit(dialog) if visible(dialog) and enabled(dialog) else None
                    stable=edit and edit==previous and enabled(edit)
                    previous=edit
                    return edit if stable else None
                edit=wait(ready_filename,"ready filename in native picker")
                assert owner(edit)==host.pid and sample.parent==work
                try:
                    set_edit(edit,str(sample))
                except (OSError,AssertionError):
                    print("filename input",bool(visible(edit)),bool(enabled(edit)),
                          "same control",edit==local_file_edit(dialog),"exit",host.poll())
                    raise
                post_to(dialog,0x111,1,get_child(dialog,1) or 0)
                wait(lambda:not visible(dialog),"keyboard selection confirmed")
            finally:
                if visible(dialog):post_to(dialog,0x10)

        modes=pref.with_name("modes.json")
        settings_chord()
        wait(lambda:visible(search) and value("Dashboard"),"keyboard test settings")
        tap(86,330)
        wait(lambda:value("KeyboardLayout")==1,"ordinary control section")
        select_demo()
        wait(lambda:value("KeyboardLayout")==2,"split controls after file selection")
        board=json.loads(keyboard.read_bytes())
        assert board['name']==expected_board['name'] and [x['id'] for x in board['keys']]==[x['id'] for x in expected_board['keys']]
        assert sample.read_bytes()==original
        print("PASS real native keyboard menu and JSON import",len(board['keys']))
        tap(762,443)
        wait(lambda:saved_mode(True),"turn on split control")
        tap(762,443)
        wait(lambda:saved_mode(False),"restore split control")
        print("PASS split action active without a forced paint")
        keyboard_menu(2)
        wait(lambda:value("KeyboardLayout")==1,"ordinary controls after restore")
        assert json.loads(keyboard.read_bytes()) is None
        assert sample.read_bytes()==original
        close()
        print("PASS standard 108 restored through settings with original sample intact")
    finally:
        # Stop both owned children. A secondary timeout must not hide the failed assertion.
        failure = sys.exception()
        errors = []
        try:
            if frame and host.poll() is None:
                post(frame, 0x8001, 108, 0)
            if host.wait(9) is None:
                host.kill()
                host.wait(3)
            assert host.poll() == 0, "orderly host exit"
        except Exception as error:
            errors.append(error)
        try:
            if client is not None and client.poll() is None:
                client.terminate()
                client.wait(5)
        except Exception as error:
            errors.append(error)
        if errors:
            if failure is None:
                raise ExceptionGroup("launcher station shutdown", errors)
            for error in errors:
                failure.add_note(f"launcher station shutdown: {error!r}")
    print("PASS unified launcher")


def check():
    work = ARTIFACTS / ("pairs-launcher-" + uuid.uuid4().hex + " (1) 色+#%")
    work.mkdir()
    profile = prepare(work)
    day = datetime.date.today().isoformat()
    with closing(sqlite3.connect(profile / convert_profile.MAIN)) as db:
        db.execute("INSERT INTO writing_days(day,words) VALUES(?,?)", (day, 4321))
        db.execute("UPDATE source_revisions SET revision=revision+1 WHERE source='writing'")
        db.commit()
    pending = profile / "Data/SpaceInput/Pending"
    pending.mkdir(parents=True, exist_ok=True)
    app = dict(keys={"D": 1, "J": 1}, physical={"D": 1, "J": 1}, clicks=[3, 1, 0, 0, 0])
    record = dict(session=uuid.uuid4().hex, sequence=1, day=day, hourKeys=[2]+[0]*23, hourClicks=[4]+[0]*23,
                  actions=[dict(id=0, side=1, binding="Space", count=1)], apps={"test": app}, **app)
    (pending / (record["session"] + "-0000000000000001.json")).write_text(json.dumps(record))
    apps = work / "synthetic-apps"
    apps.mkdir()
    extra, refs = [], []
    system = Path(os.environ["SystemRoot"]) / "System32"
    for i, name in enumerate(["记事本", "计算器", "任务管理器", "资源管理器", "终端", "远程桌面",
                              "字符映射表", "磁盘清理", "系统信息", "性能监视器", "音量合成器",
                              "控制面板", "时钟"] + [f"网盘{j:02d}" for j in range(12)]):
        path = apps / (name + ".exe")
        src = system / (["notepad", "calc", "Taskmgr", "mmc", "cmd", "mstsc",
                         "charmap", "cleanmgr", "msinfo32", "perfmon", "sndvol", "control"][i % 12] + ".exe")
        shutil.copyfile(src if src.is_file() else system / "cmd.exe", path)
        extra.append(str(path))
        refs.append(str(path).lower())
    config = dict(Extra=extra, History=["样本"], Sites=[dict(Id="aa", Name="知乎", Url="https://www.zhihu.com/")],
                  Uses={"site:aa": 7}, Choices={"old": "site:aa"}, Aliases={"site:aa": "问答"},
                  Pins=refs[6:13] + ["spacetome:layout"], Recent=refs[:6] + ["spacetome:notes", "spacetome:jilu"],
                  FileRows=8, AppRows=9, HistoryRows=5, TrayExpands=False)
    (work / CONFIG).write_text(json.dumps(config, ensure_ascii=False), encoding="utf-8")
    if source := os.environ.get("SPACE_TEST_EVERYTHING"):
        exe = Path(source)
        assert exe.resolve(strict=True) == exe and exe.name.lower() == "everything.exe"
        shutil.copyfile(exe, work / "Everything.exe")
        corpus = work / "samples"
        corpus.mkdir()
        for i in range(13):
            (corpus / ("样本 %02d.txt" % i if i > 1 else f"样本 33-{i}.txt")).touch()
        ini = ["[Everything]", "app_data=0", "run_as_admin=0", "show_tray_icon=0",
               "check_for_updates_on_startup=0", "auto_include_fixed_volumes=0",
               "auto_include_removable_volumes=0", "auto_include_fixed_refs_volumes=0",
               "auto_include_removable_refs_volumes=0", "ntfs_volume_guids=", "refs_volume_guids=",
               'folders="' + str(corpus).replace("\\", "\\\\") + '"', "folder_monitor_changes=0",
               "folder_update_types=0"]
        (work / ("Everything-" + INSTANCE + ".ini")).write_bytes(("\r\n".join(ini)+"\r\n").encode())
    log = work / "result.log"
    print(work.name, flush=True)
    try:
        _launch(sys.executable, ["-B", str(Path(__file__).resolve()), str(work)],
                timeout=180 if os.environ.get("SPACE_TEST_RESUME_TIMEOUT")=="1" else 120)
    finally:
        if log.is_file():
            print(log.read_text("utf-8"), flush=True)
    assert "PASS unified launcher" in log.read_text("utf-8")



if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Assertions must be enabled")
    if len(sys.argv) == 1:
        check()
    else:
        exercise()
