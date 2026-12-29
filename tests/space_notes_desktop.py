"""Win32 smoke test on an invisible window station. All input is sent directly
to windows created by our child process. No keyboard hooks or clipboard."""
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import shutil
import subprocess
import sys
import time
import uuid

from pairs_station import editions, _launch, _api, _check, begin, ARTIFACTS, ROOT, StartupInfo, ProcessInfo


class Child:
    def __init__(self, exe, *arguments):
        user = c.WinDLL("user32", use_last_error=True)
        kernel = c.WinDLL("kernel32", use_last_error=True)
        get_name = _api(user, "GetUserObjectInformationW", w.BOOL, w.HANDLE, c.c_int,
                        w.LPVOID, w.DWORD, c.POINTER(w.DWORD))

        def name(handle):
            buf = c.create_unicode_buffer(256)
            _check(get_name(handle, 2, buf, c.sizeof(buf), None))
            return buf.value

        desk = name(_api(user, "GetThreadDesktop", w.HANDLE, w.DWORD)(kernel.GetCurrentThreadId()))
        station = name(_api(user, "GetProcessWindowStation", w.HANDLE)())
        assert desk.startswith("SpacePairs-") and station.casefold() != 'winsta0'
        create_process = _api(kernel, "CreateProcessW", w.BOOL, w.LPCWSTR, w.LPWSTR,
                              w.LPVOID, w.LPVOID, w.BOOL, w.DWORD, w.LPVOID, w.LPCWSTR,
                              c.POINTER(StartupInfo), c.POINTER(ProcessInfo))
        startup = StartupInfo()
        startup.cb = c.sizeof(startup)
        startup.lpDesktop = station + "\\" + desk
        proc = ProcessInfo()
        args = c.create_unicode_buffer(subprocess.list2cmdline([str(exe), *arguments]))
        _check(create_process(str(exe), args, None, None, False, 0x08000000, None,
                              str(exe.parent), c.byref(startup), c.byref(proc)))
        self.pid = proc.dwProcessId
        self.handle = proc.hProcess
        self.exit = _api(kernel, "GetExitCodeProcess", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))
        self.join = _api(kernel, "WaitForSingleObject", w.DWORD, w.HANDLE, w.DWORD)
        self.stop = _api(kernel, "TerminateProcess", w.BOOL, w.HANDLE, w.DWORD)

    def poll(self):
        result = w.DWORD()
        _check(self.exit(self.handle, c.byref(result)))
        return result.value if result.value != 259 else None

    def wait(self, timeout):
        self.join(self.handle, timeout * 1000)
        return self.poll()

    def kill(self):
        self.stop(self.handle, 124)


def test():
    work = begin("paper")
    exe = work / "SpaceNotes.exe"
    directory = work / "Trial" / "Data" / "SpaceNotes"
    session = work / "Trial" / "Config" / "SpaceNotes" / "Session.json"
    u = c.WinDLL("user32", use_last_error=True)
    _api(u, "SetThreadDpiAwarenessContext", w.HANDLE, w.HANDLE)(-4)
    post = _api(u, "PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
    send = _api(u, "SendMessageW", w.LPARAM, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
    find = _api(u, "FindWindowW", w.HWND, w.LPCWSTR, w.LPCWSTR)
    child = _api(u, "FindWindowExW", w.HWND, w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR)
    pid = _api(u, "GetWindowThreadProcessId", w.DWORD, w.HWND, c.POINTER(w.DWORD))
    def visible(h): return bool(getstyle(h, -16) & 0x10000000)
    owner = _api(u, "GetWindow", w.HWND, w.HWND, w.UINT)
    locator = _api(u, "WindowFromPoint", w.HWND, w.POINT)
    root = _api(u, "GetAncestor", w.HWND, w.HWND, w.UINT)
    bounds = _api(u, "GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
    button = _api(u, "GetDlgItem", w.HWND, w.HWND, c.c_int)
    dpi = _api(u, "GetDpiForWindow", w.UINT, w.HWND)
    alpha = _api(u, "GetLayeredWindowAttributes", w.BOOL, w.HWND, c.c_void_p, c.POINTER(c.c_ubyte), c.c_void_p)
    getstyle = _api(u, "GetWindowLongW", w.LONG, w.HWND, c.c_int)
    enabled = _api(u, "IsWindowEnabled", w.BOOL, w.HWND)
    p = None

    def wait(predicate, label, seconds=4):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            val = predicate()
            if val:
                return val
            time.sleep(.04)
        dialog = find("#32770", None)
        window = find("SpaceNotes.Window", None)
        print("window", window, "visible", visible(window), "style", hex(getstyle(window, -16)),
              "pid", p.pid, "own", own(window), "title", find(None, "便笺 · SpaceTome 隔离调试"))
        callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def report(h, extra):
            buf = c.create_unicode_buffer(200)
            i = w.DWORD()
            pid(h, c.byref(i))
            u.GetClassNameW(h, buf, 200)
            print("top", h, buf.value, i.value, visible(h))
            return True
        u.EnumWindows(callback(report), 0)
        raise RuntimeError(label, p.poll(), "modal" if dialog else "-")

    def own(h):
        i = w.DWORD()
        return h if h and pid(h, c.byref(i)) and i.value == p.pid and visible(h) else 0

    def text(h):
        buf = c.create_unicode_buffer(send(h, 14, 0, 0) + 1)
        send(h, 13, len(buf), c.addressof(buf))
        return buf.value.replace("\r\n", "\n").replace("\r", "\n")

    def rich():
        rows = []
        h = None
        while True:
            h = child(main, h, "RICHEDIT50W", None)
            if not h:
                return rows
            if own(h):
                rows.append(h)

    def start():
        nonlocal p, main
        p = Child(exe)
        main = wait(lambda: own(find("SpaceNotes.Window", None)), "launch")
        wait(rich, "visible editor")
        assert getstyle(main, -20) & 8, "Notes must start topmost"
        time.sleep(.27)
        wait(rich, "style pass finished")

    def click(x, y):
        scale = dpi(main) / 96
        lp = (int(y * scale) << 16) | int(x * scale)
        post(main, 0x201, 1, lp)
        post(main, 0x202, 0, lp)
        time.sleep(.12)

    def save_left():
        # Select the left editor by position even if z order has changed.
        def left(editor):
            rect = w.RECT()
            _check(bounds(editor, c.byref(rect)))
            return rect.left
        editor = min(rich(), key=left)
        assert own(editor) and own(main)
        post(main, 0x7B, editor, -1)
        menu = wait(lambda: own(find("#32768", None)), "editor context menu")
        post(menu, 0x100, 0x28, 0)
        post(menu, 0x100, 0x0D, 0)
        wait(lambda: not own(menu), "menu command")

    def check_toolbar_menus():
        frame = w.RECT()
        _check(u.GetClientRect(main, c.byref(frame)))
        width = frame.right * 96 / dpi(main)
        assert width >= 608
        # First launch has no free tabs. The file menu follows the two
        # pinned views, the other three stay aligned to the right edge.
        for x, label in ((91, "files"), (width-266, "font"),
                         (width-134, "background"), (width-106, "more")):
            click(x, 17)
            menu = wait(lambda: own(find("#32768", None)), label + " menu")
            post(menu, 0x100, 0x1B, 0)
            wait(lambda: not own(menu), "dismiss " + label)
        print("PASS file, font, paper and more menus")

    def dialog():
        dlg = wait(lambda: own(find("#32770", None)), "expected an owned modal")
        assert owner(dlg, 4) == main
        assert getstyle(dlg, -20) & 8 == getstyle(main, -20) & 8
        assert not enabled(main)
        order = []
        callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        u.EnumWindows(callback(lambda h, _: order.append(h) or True), 0)
        assert order.index(dlg) < order.index(main), ("Modal below parent", order)
        return dlg

    def answer(dlg, which):
        b = button(dlg, which)
        assert b and visible(b)
        expected = {1: ("重命名",), 2: ("取消",), 6: ("保存并关闭", "覆盖磁盘文件", "恢复到编辑器"),
                    7: ("取消", "不保存")}
        assert text(b) in expected[which], "incorrect button or modal"
        r = w.RECT()
        assert bounds(b, c.byref(r))
        frame = w.RECT()
        assert bounds(dlg, c.byref(frame))
        assert frame.left <= r.left < r.right <= frame.right
        assert frame.top <= r.top < r.bottom <= frame.bottom
        point = w.POINT((r.left + r.right) // 2, (r.top + r.bottom) // 2)
        # Noninteractive stations may return a null handle from WindowFromPoint.
        target = locator(point)
        print("owned modal above editor, button", which, "inside frame")
        if target:
            assert target == b or root(target, 2) == dlg
        post(b, 0xF5, 0, 0)

    def add(h, value):
        send(h, 0xB1, -1, -1)
        data = c.create_unicode_buffer(value.replace("\n", "\r"))
        send(h, 0xC2, 1, c.addressof(data))
        time.sleep(.28)

    main = 0
    try:
        start()
        h = rich()[0]
        assert text(h) == ""
        check_toolbar_menus()
        sample = "| 第一列 | 第二列 |\n| --- | --- |\n| **表格** | `abc` |\n\n# 试验\n第一行🙂\n**加粗**\n\n结束"
        add(h, sample)
        assert text(h) == sample
        assert send(h, 0xC6, 0, 0), "undo missing"
        send(h, 0x304, 0, 0)
        time.sleep(.25)
        assert not text(h), "undo changed formatting instead"
        send(h, 0x454, 0, 0)
        time.sleep(.25)
        assert text(h) == sample
        send(h, 0xB1, len(sample), len(sample))
        post(h, 0x101, 0x27, 0)
        time.sleep(.24)
        send(h, 0xB6, 0, -1000)
        post(h, 0x201, 1, (12 << 16) | 20)
        time.sleep(.18)
        post(h, 0x202, 0, (12 << 16) | 20)
        time.sleep(.22)
        selected = send(h, 0xB0, 0, 0) & 65535
        print("table source offset after first cell click", selected)
        assert selected == 2
        assert text(h) == sample
        send(h, 0xB1, -1, -1)
        post(h, 0x101, 0x27, 0)
        post(h, 0x100, 0x70, 0)
        wait(lambda: not rich() and own(main), "F1 hides the editors")
        post(main,0x20b,1<<16,0)
        post(main,0x20c,1<<16,0)
        wait(lambda:h in rich(),"side back from notes guide")
        assert text(h)==sample and send(h,0xc6,0,0), "same RichEdit with undo"
        post(h,0x319,h,2<<16)
        wait(lambda:not rich() and own(main),"browser forward from RichEdit to guide")
        post(main, 0x100, 0x1B, 0)
        wait(lambda: h in rich(), "Esc returns from F1")
        post(h,0x20c,1<<16,0)
        time.sleep(.12)
        assert h in rich() and text(h)==sample
        print("PASS notes guide back/forward, Esc, no accidental close and native undo retained")
        level = c.c_ubyte()
        for delta in (-90, 0, -30):
            post(main, 0x8021, delta, 0)
        time.sleep(.1)
        assert alpha(main, None, c.byref(level), None) and level.value == 255
        post(main, 0x8021, -90, 0)
        time.sleep(.1)
        assert alpha(main, None, c.byref(level), None) and level.value == 242
        post(main, 0x8021, 0, 0)
        post(main, 0x801F, 0, 0)
        dlg = dialog()
        # Exercise the nested modal loop without ending this Windows session.
        assert send(main, 0x11, 0, 0) == 1
        assert (directory / "Drafts" / "main.md").read_text("utf-8") == sample
        assert session.exists() and json.loads(session.read_text("utf-8"))["docs"]
        send(main, 0x16, 0, 0)
        post(main, 0x801F, 0, 0)
        time.sleep(.12)
        assert dialog() == dlg
        answer(dlg, 2)
        wait(lambda: enabled(main), "close cancellation")
        assert text(h) == sample
        wait(lambda: (directory / "Drafts" / "main.md").exists(), "recoverable draft")
        assert not (directory / "main.md").exists()
        frame = w.RECT()
        assert u.GetClientRect(main, c.byref(frame))
        click(frame.right * 96 / dpi(main) - 42, 18)
        assert not getstyle(main, -20) & 8, "pin toggle"
        post(main, 0x10, 0, 0)
        answer(dialog(), 6)
        assert p.wait(timeout=4) == 0
        assert (directory / "main.md").read_text("utf-8") == sample
        print("PASS undo, redo, help, opacity, pinned and normal close modals, cancel, recovery draft, save")
        start()
        assert text(rich()[0]) == sample
        click(51, 18)
        wait(lambda: len(rich()) == 2, "dual panes")
        for i, editor in enumerate(rich()):
            add(editor, "\n".join(f"{i} line {j}" for j in range(100)))
        originals={e:text(e) for e in rich()}
        post(next(iter(originals)),0x20c,1<<16,0)
        wait(lambda:len(rich())==1 and text(rich()[0])==sample,"side back from two panes")
        post(main,0x20c,2<<16,0)
        wait(lambda:set(rich())==set(originals),"side forward to both original editors")
        assert all(text(e)==value and send(e,0xc6,0,0) for e,value in originals.items())
        print("PASS notes side buttons preserve both RichEdit windows, drafts and undo stacks")
        post(main, 0x8020, -1, 0)
        time.sleep(.15)
        before = [send(editor, 0xCE, 0, 0) for editor in rich()]
        post(main, 0x8020, 1, 0)
        time.sleep(.15)
        after = [send(editor, 0xCE, 0, 0) for editor in rich()]
        print("page", before, after)
        assert all(a > b for a, b in zip(after, before))
        save_left()
        wait(lambda: (directory / "dual-left.md").is_file(), "context menu save")
        assert not (directory / "dual-right.md").exists(), "save only the current pane"
        post(main, 0x10, 0, 0)
        answer(dialog(), 6)
        assert p.wait(timeout=4) == 0
        assert (directory / "dual-right.md").is_file()
        assert json.loads(session.read_text("utf-8"))["active"] == 1
        print("PASS dual panes, page message, async active-only save, close save and session")
        start()
        assert len(rich()) == 2
        click(17, 18)
        wait(lambda: len(rich()) == 1, "main pane")
        add(rich()[0], "\n冲突")
        (directory / "main.md").write_text("外部", encoding="utf-8")
        save_left()
        answer(dialog(), 7)
        wait(lambda: enabled(main), "reject conflict")
        assert (directory / "main.md").read_text("utf-8") == "外部"
        save_left()
        answer(dialog(), 6)
        wait(lambda: (directory / "main.md").read_text("utf-8").endswith("冲突"), "save despite conflict")
        assert (directory / "main.md.bak").read_text("utf-8") == "外部"
        post(main, 0x10, 0, 0)
        assert p.wait(timeout=4) == 0
        print("PASS external conflict, rejection and confirmed replacement with backup")
        # Simulate a crash only after the recovery file has been published.
        previous = json.loads(session.read_text("utf-8"))["docs"]["main.md"]
        start()
        add(rich()[0], "重启恢复")
        draft = directory / "Drafts" / "main.md"
        wait(lambda: draft.exists(), "waiting for draft")
        original = (directory / "main.md").read_bytes()
        assert draft.read_text("utf-8").endswith("重启恢复")
        p.kill()
        p.wait(3)
        p = Child(exe)
        dlg = wait(lambda: own(find("#32770", None)), "draft prompt")
        answer(dlg, 6)
        main = wait(lambda: own(find("SpaceNotes.Window", None)), "restored editor")
        wait(rich, "recovered editor")
        assert text(rich()[0]).endswith("重启恢复")
        assert (directory / "main.md").read_bytes() == original
        post(main, 0x10, 0, 0)
        answer(dialog(), 7)
        assert p.wait(4) == 0 and not draft.exists()
        assert json.loads(session.read_text("utf-8"))["docs"]["main.md"] == previous
        print("PASS interruption, draft recovery, discard and retained reading position")
        data = json.loads(session.read_text("utf-8"))
        files = [f"test-{i:03d}.md" for i in range(100)]
        data["tabs"] = data["tabs"][:2] + [{"files": files[:3]}]
        data["tabs"].extend({"files": [name]} for name in files[3:])
        data["active"] = 2
        content = ("春夏秋冬" * 10 + "山川日月\n") * 6666 + "春" * 30
        assert len(content) == 300000
        for index, name in enumerate(files):
            (directory / name).write_bytes((content if index == 0 else str(index)).encode())
        session.write_text(json.dumps(data), encoding="utf-8")
        start()
        wait(lambda: len(rich()) == 3, "triple panes")
        editors = rich()
        assert len(editors) == 3
        long = max(editors, key=lambda h: send(h, 14, 0, 0))
        assert text(long) == content
        add(long, "完")
        assert text(long) == content + "完"
        send(long, 0x304, 0, 0)
        wait(lambda: own(long) and enabled(main) and text(long) == content,
             "long editor ready after undo")
        _check(post(long, 0x100, 0x71, 1))
        _check(post(long, 0x101, 0x71, 0xC0000001))
        edit_name = dialog()
        assert owner(edit_name, 4) == main and not enabled(main)
        title = c.create_unicode_buffer("长文演练")
        send(button(edit_name, 3), 12, 0, c.addressof(title))
        answer(edit_name, 1)
        new = directory / "长文演练.md"
        wait(new.exists, "rename")
        post(main, 0x10, 0, 0)
        assert p.wait(6) == 0
        assert len(json.loads(session.read_text("utf-8"))["tabs"]) == 100
        assert new.read_bytes() == content.encode() and not (directory / files[0]).exists()
        print("PASS 100 documents, lazy triple pane, 300000-character edit, undo and rename")
        data = json.loads(session.read_text("utf-8"))
        data["tabs"] = data["tabs"][:2] + [{"files":[name]} for name in files[3:5]]
        data["active"] = 0
        session.write_text(json.dumps(data), encoding="utf-8")
        start()
        click(51,18)
        wait(lambda:len(rich())==2,"dual before free tab")
        click(98,18)
        wait(lambda:len(rich())==1 and text(rich()[0])=="3","first free tab")
        click(16,18)
        wait(lambda:len(rich())==1 and text(rich()[0]).endswith("冲突"),"back at main tab")
        scale=dpi(main)/96
        post(main,0x208,0,(int(18*scale)<<16)|int(98*scale))
        time.sleep(.15)
        post(main,0x20c,1<<16,0)
        wait(lambda:len(rich())==2,"skip closed free tab without opening its neighbor")
        post(main,0x20c,2<<16,0)
        wait(lambda:len(rich())==1 and text(rich()[0]).endswith("冲突"),"forward after closing a tab")
        post(main,0x10,0,0)
        assert p.wait(5)==0
        tabs=json.loads(session.read_text("utf-8"))["tabs"]
        assert len(tabs)==3 and tabs[2]["files"]==[files[4]] and all("id" not in t for t in tabs)
        print("PASS side navigation skips closed tabs and does not persist runtime identities")
    finally:
        if p and p.poll() is None:
            p.kill()
            p.wait(timeout=3)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Unoptimized Python required")
    if len(sys.argv) > 1 and sys.argv[1] != "--release":
        test()
    else:
        work = ARTIFACTS / ("pairs-paper-" + uuid.uuid4().hex)
        work.mkdir(parents=True)
        binary = (editions.BIN if "--release" in sys.argv else editions.TARGET / "debug") / "SpaceNotes.exe"
        editions.require_native(binary)
        shutil.copyfile(binary, work / "SpaceNotes.exe")
        try:
            _launch(sys.executable, ["-B", str(Path(__file__).resolve()), str(work)])
        finally:
            result = work / "result.log"
            if result.is_file():
                print(result.read_text("utf-8"))
        assert "PASS 100 documents" in result.read_text("utf-8")
        (work / "SpaceNotes.exe").unlink()
