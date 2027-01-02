"""Cross-window shortcut routing on a fresh noninteractive station.

No keyboard hooks or SendInput. Use the launcher's private reducer, the host
message loop and the station clipboard with a single new, synthetic profile.
"""
import json
import sqlite3
from contextlib import closing
import os
from pathlib import Path
import sys
import time
import uuid

from clip_station import card_text, Source, post_key, wait, double_click, metric, card_click
from daily_station import prepare
from desktop import Child, c, w, u, find, visible, text, get_pid, get_rect, get_child, send, post
from pairs_station import _launch, _api, _check, begin, ARTIFACTS, editions
from SpaceData.packed import migrate


def exercise():
    work = begin("shortcuts")
    assert (work / "prepared").read_text() == "daily-private"
    _api(u, "SetThreadDpiAwarenessContext", w.HANDLE, w.HANDLE)(-4)
    profile = work / "Profile"
    settings = dict(recording=True, panels=[dict(mods=1, vk=74), dict(mods=1, vk=75)])
    (profile / "Config" / "SpaceClip.json").write_text(json.dumps(settings), encoding="utf8")
    library = profile / "Data/SpaceNotes/Snippets.json"
    library.parent.mkdir(parents=True, exist_ok=True)
    library.write_text(json.dumps(dict(
        rows=[dict(text="sample snippet", tags=[], star=True)], tags=[], tag_ids=[],
        paper=None, text_px=22)), encoding="utf8")
    migrate(profile, [work / "Modules/SpaceData/SpaceData.exe", "--daily"])
    prop = _api(u, "GetPropW", w.HANDLE, w.HWND, w.LPCWSTR)
    board = Source()
    os.environ["SPACE_TEST_MONITOR"] = "synthetic"
    main = Child(work / "SpaceTome.exe")
    host = None

    def window(name):
        h = find(name, None)
        if h:
            pid = w.DWORD()
            get_pid(h, c.byref(pid))
            assert pid.value == main.pid
        return h

    def edit_value(edit, value):
        buf = c.create_unicode_buffer(value)
        _check(send(edit, 12, 0, c.addressof(buf)))

    def focused(h):
        # Read only the new host's input queue inside this private station.
        attach = _api(u, "AttachThreadInput", w.BOOL, w.DWORD, w.DWORD, w.BOOL)
        tid = c.WinDLL("kernel32").GetCurrentThreadId()
        thread = get_pid(h, None)
        _check(attach(tid, thread, True))
        try:
            return _api(u, "GetFocus", w.HWND)() == h
        finally:
            _check(attach(tid, thread, False))

    try:
        host = wait(lambda: window("SpaceTome.Host"), "host")
        panel = wait(lambda: window("SpaceTome.Launcher"), "launcher")
        wait(lambda: (profile / "Runtime/activity.json").exists(), "SpaceData")
        _check(post(host, 0x8001, 423, 0))
        view = wait(lambda: window("SpaceTome.Clip"), "clipboard")
        wait(lambda: visible(view), "clipboard shown")

        def key(vk, **kwargs):
            post_key(view, vk, **kwargs)

        def ready(tab, mode):
            # The picker probe is enabled only on the isolated station.
            code = {"emoji": 10, "symbols": 20, "kaomoji": 30}[tab] + {"category": 5, "search": 6}[mode]
            wait(lambda: visible(view) and send(view, 0x8000 + 621, 0, 0) == code, (tab, mode))

        def reveal(source):
            key(86, alt=True, target=source, repeat=True)
            wait(lambda: visible(view) and card_text(view, profile) == "#247ACE",
                 "Alt+V opens history once even when held")

        def close_history():
            key(86, alt=True)
            wait(lambda: not visible(view), "same chord dismisses history")

        def snippets():
            # Use physical edges in the reducer, including auto-repeat.
            for vk, down in [(32, 1), (114, 1), (114, 1), (114, 0), (32, 0)]:
                assert send(panel, 0x8000 + 622, vk, down) == 1

        stamp = board.publish({13: "#247ACE\0".encode("utf-16-le")})
        wait(lambda: card_text(view, profile) == "#247ACE", "synthetic color captured")
        key(27)
        wait(lambda: not visible(view), "hide history")
        _check(post(host, 0x8001, 422, 0))
        studio = wait(lambda: window("SpaceTome.ColorStudio"), "hosted color studio")
        child = _api(u, "FindWindowExW", w.HWND, w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR)
        edit = wait(lambda: child(studio, None, "Edit", None), "studio child")
        wait(lambda: visible(studio) and prop(studio, "SpaceTome.Color.Sample"), "studio ready")
        box = w.RECT()
        _check(get_rect(studio, c.byref(box)))
        pos = round(675 * box.right / 912) | (round(255 * box.bottom / 584) << 16)
        _check(post(studio, 0x201, 1, pos))
        _check(post(studio, 0x202, 0, pos))
        wait(lambda: visible(edit) and focused(edit), "HEX control focused")
        assert len(text(edit).lstrip("#")) == 6, "HEX field content"
        edit_value(edit, "#ABCDEF")
        send(edit, 0xb1, 2, 5)
        assert focused(edit) and send(edit, 0xb0, 0, 0) == (5 << 16) | 2
        reveal(edit)
        assert visible(studio) and visible(edit), "choosing from history closed the editor"
        key(27)
        wait(lambda: not visible(view) and focused(edit), "Escape returns to color edit")
        assert send(edit, 0xb0, 0, 0) == (5 << 16) | 2 and text(edit) == "#ABCDEF"
        print("PASS Alt+V from HEX, held key, Escape, unchanged value and selection")

        send(edit, 0xb1, 0, -1)
        snippets()
        wait(lambda: visible(view) and card_text(view, profile) == "sample snippet",
             "held Space+F3 opens collection once")
        assert visible(edit)
        reveal(view)
        key(27)
        wait(lambda: not visible(view) and focused(edit), "F3 and Alt+V keep return target")
        reveal(edit)
        key(13)
        wait(lambda: not visible(view) and focused(edit) and text(edit) == "#247ACE",
             "return history selection to HEX edit")
        assert board.seq() == stamp, "internal insert changed clipboard"
        key(13, target=edit)
        wait(lambda: prop(studio, "SpaceTome.Color.Sample") == 0x247ace + 1, "HEX accepted")
        print("PASS Space+F3, Alt+V, direct insert, original clipboard and applied color")

        key(74, ctrl=True, target=studio)
        ready("emoji", "category")
        key(75, ctrl=True)
        ready("symbols", "category")
        reveal(view)
        close_history()
        print("PASS remapped emoji and symbols, local history toggle")

        for command, cls in [(190, "SpaceTome.Launcher"), (51, "SpaceSound.Panel"),
                             (53, "SpaceMonitor.Network"), (3, "SpaceTome.Help"),
                             (422, "SpaceTome.ColorStudio")]:
            _check(post(host, 0x8001, command, 0))
            origin = wait(lambda: window(cls), "create " + cls)
            wait(lambda: visible(origin), "activate " + cls)
            time.sleep(.15)
            reveal(origin)
            if cls != "SpaceTome.Launcher":
                key(13)
                assert visible(view) and board.seq() == stamp, "reused a paste destination"
            close_history()
            if visible(origin):
                _check(post(origin, 0x10, 0, 0))
                wait(lambda: not visible(origin), "close " + cls)
            print("PASS history from", cls)

        query = get_child(panel, 700)
        _check(post(panel, 0x312, 1, 0x200004))
        wait(lambda: visible(query) and focused(query), "query before history")
        edit_value(query, "abc")
        send(query, 0xb1, 1, 2)
        send(query, 0x10d, 0, 0)  # WM_IME_STARTCOMPOSITION
        key(86, alt=True, target=query)
        snippets()
        time.sleep(.1)
        send(query, 0x10e, 0, 0)
        assert not visible(view) and visible(panel) and text(query) == "abc"
        _check(post(host, 0x8001, 103, 0))
        wait(lambda: prop(host, "SpaceTome.KeyControl.Paused"), "pause keyboard control")
        key(86, alt=True, target=query)
        assert not visible(view) and visible(panel)
        _check(post(host, 0x8001, 103, 0))
        wait(lambda: not prop(host, "SpaceTome.KeyControl.Paused"), "resume keyboard control")
        print("PASS composition and keyboard control pause")

        # EM_GETSEL and EM_SETSEL count UTF-16 units. Replace the entire
        # supplementary character and keep both unselected neighbors.
        edit_value(query, "a\U0001f680c")
        send(query, 0xb1, 1, 3)
        reveal(query)
        key(13)
        wait(lambda: focused(query) and text(query) == "a#247ACEc", "replace search selection")
        assert board.seq() == stamp and not visible(view)
        send(query, 0xb1, 0, -1)
        key(75, ctrl=True, target=query)
        ready("symbols", "category")
        edit_value(get_child(view, 501), "小于等于")
        ready("symbols", "search")
        key(13)
        wait(lambda: focused(query) and text(query) == "≤", "symbol returns to original editor")
        assert board.seq() == stamp and not visible(view)
        key(75, ctrl=True, target=query)
        ready("symbols", "search")
        assert text(get_child(view, 501)) == "小于等于"
        key(75, ctrl=True)
        wait(lambda: not visible(view) and focused(query), "same binding closes the symbol view")
        print("PASS launcher UTF-16 selection, direct symbol handoff and same-page resume")

        send(query, 0xb1, 0, -1)
        key(86, alt=True, target=query, repeat=True)
        ready("symbols", "search")
        assert text(get_child(view, 501)) == "小于等于" and board.seq() == stamp
        # A pinned chooser must remain above its receiver without stealing
        # typing focus or becoming a system-wide always-on-top window.
        previous = _api(u, 'GetWindow', w.HWND, w.HWND, w.UINT)
        style = _api(u, 'GetWindowLongW', c.c_long, w.HWND, c.c_int)

        def above_receiver():
            h = panel
            while h:
                h = previous(h, 3)  # GW_HWNDPREV
                if h == view:
                    return True
            return False

        _check(get_rect(view, c.byref(box)))
        original = (box.right, box.bottom)
        scale = _api(u, 'GetDpiForWindow', w.UINT, w.HWND)(view)/96
        resize = _api(u, 'SetWindowPos', w.BOOL, w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT)
        _check(resize(view, 0, 0, 0, round(564 * scale), round(480 * scale), 0x16))
        key(68, ctrl=True, repeat=True)
        def rail():
            return metric(view, 1), metric(view, 7), metric(view, 35) & 0xffff
        pinned_rail = rail()
        expected = ""
        for tab, index, term, value in (("symbols", 1, "小于等于", "≤"),
                                         ("emoji", 0, "U+1F600", "😀"),
                                         ("kaomoji", 2, "微笑", "(^_^)")):
            if tab != "symbols":
                card_click(view, 31, index)
                ready(tab, "category")
                edit_value(get_child(view, 501), term)
                ready(tab, "search")
            for _ in range(2):
                card_click(view, 45)
                expected += value
                wait(lambda: focused(query) and text(query) == expected, ("repeat input", tab, text(query)))
                ready(tab, "search")
                assert visible(view) and above_receiver() and board.seq() == stamp
                assert rail() == pinned_rail
                assert style(view, -20) & 0x40008 == 0x40000  # APPWINDOW, no TOPMOST
            if tab == "kaomoji":
                send(query, 0xb1, 0, -1)
            key(86, alt=True, target=query, repeat=True)
            ready(tab, "search")
            assert focused(view) and text(get_child(view, 501)) == term
        print("PASS repeated pinned symbol, emoji and kaomoji clicks, Z order, caret and background recall")
        # A foreground Alt+V still goes to history.
        reveal(view)
        assert rail() == pinned_rail
        _check(resize(view, 0, 0, 0, *original, 0x16))
        key(13)
        wait(lambda: focused(query) and text(query) == "#247ACE", "insert from pinned history")
        assert visible(view) and board.seq() == stamp
        print("PASS pinned history remains open after returning the selection")

        # Recall a pinned chooser from the editor. A single-line destination
        # must reject an incompatible item, and a changed field invalidates
        # the original selection even while both windows remain open.
        reveal(query)
        wait(lambda: focused(view), "refocus pinned history")
        # A real EDIT notification followed by an immediate Enter, before
        # the search timer ticks, must not deliver the previously selected row.
        search = get_child(view, 501)
        wait(lambda: card_text(view, profile) == "#247ACE", "selection before rapid search")
        edit_value(search, "absent-query")
        key(13, target=search)
        wait(lambda: not metric(view, 8), "empty result after rapid Enter")
        assert visible(view) and focused(view) and text(query) == "#247ACE" and board.seq() == stamp
        print("PASS immediate Enter cannot paste an old result into a paired field")
        stamp = board.publish({13: "two lines\r\nsecond line\0".encode("utf-16-le")})
        edit_value(search, "two lines")
        wait(lambda: card_text(view, profile) == "two lines\nsecond line", "multiline selection")
        key(13)
        assert visible(view) and focused(view) and text(query) == "#247ACE" and board.seq() == stamp
        edit_value(search, "247ACE")
        wait(lambda: card_text(view, profile) == "#247ACE", "single-line selection")
        # Change the value without changing the UTF-16 length. A length-only
        # guard would now overwrite the wrong part of the user's new text.
        edit_value(query, "#FAFBFC")
        key(13)
        assert visible(view) and focused(view) and text(query) == "#FAFBFC" and board.seq() == stamp
        print("PASS no multiline insertion or return after same-length field edit")
        key(68, ctrl=True)
        key(86, alt=True)
        wait(lambda: not visible(view), "close pinned history")
        # The preceding case invalidated the paired field, so no focus
        # should be restored to it. Start a fresh pair for the next gesture.
        if visible(panel):
            _check(post(panel, 0x10, 0, 0))
            wait(lambda: not visible(panel), "leave invalidated editor")
        _check(post(panel, 0x312, 1, 0x200004))
        wait(lambda: visible(query) and focused(query), "return to query")
        edit_value(query, "A-B")
        send(query, 0xb1, 1, 2)
        key(86, alt=True, target=query)
        wait(lambda: visible(view) and text(search) == "247ACE"
             and card_text(view, profile) == "#247ACE", "resume filter without reusing the invalidated destination")
        card_click(view, 30)
        wait(lambda: not text(search) and card_text(view, profile) == "two lines\nsecond line", "return to all history")
        print("PASS Alt+V resumes symbol and history searches with the new destination")
        stamp = board.publish({13: "front\0".encode("utf-16-le")})
        wait(lambda: card_text(view, profile) == "front", "new single-line clip")
        before = wait(lambda: metric(view, 11) if metric(view, 11)>0 else 0, "prior direct inserts")
        double_click(view, 0)
        wait(lambda: focused(query) and text(query)=="AfrontB","single double-click paste")
        assert not visible(view) and board.seq() == stamp
        send(query, 0xb1, 1, 6)
        key(86, alt=True, target=query)
        wait(lambda: card_text(view,profile) == "front", "reopen for multiple selection")
        wait(lambda: metric(view,11)==before+1, 'one direct paste')
        card_click(view, 20)
        card_click(view, 20, 2, flags=8)
        assert metric(view, 3) == 2
        double_click(view, 2)
        wait(lambda: focused(query) and text(query) == "Afront #247ACEB", "selected rows double-click paste")
        assert not visible(view) and board.seq() == stamp
        print("PASS double-click pastes one or multiple rows, including first button-up, to paired editor")
    finally:
        if host and main.poll() is None:
            post(host, 0x8001, 108, 0)
        if main.wait(6) is None:
            main.kill()
            main.wait(3)
            raise AssertionError("synthetic host did not exit")
    assert main.poll() == 0
    db=profile / "Data/SpaceData/SpaceData.db"
    with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as conn:
        d=json.loads(conn.execute("SELECT body FROM clipboard_days ORDER BY day DESC LIMIT 1").fetchone()[0])
    # One confirmed insertion into the HEX editor, the rest into the launcher.
    assert sum(d["pasteHours"]) == before+2
    assert d["apps"]["调色"]["pastes"][0] == 1
    assert d["apps"]["spacetome.panel|主面板"]["pastes"][0] == before+1
    assert "spacetome" not in d["apps"]
    assert d["batches"] == 1 and d["taken"] == before+3 and not d["inferred"]
    print("PASS one paste per completed insertion, two selected rows accounted for, no invalidated destination")
    print("PASS shortcut station")


if __name__ == "__main__":
    if not __debug__ or editions.EDITION != "Desktop":
        raise RuntimeError("Desktop build and assertions required")
    if len(sys.argv) > 1:
        exercise()
    else:
        work = ARTIFACTS / ("pairs-shortcuts-" + uuid.uuid4().hex)
        work.mkdir()
        prepare(work)
        try:
            _launch(sys.executable, ["-B", str(Path(__file__).resolve()), str(work)], timeout=90)
        finally:
            log = work / "result.log"
            if log.is_file():
                print(log.read_text("utf8"), flush=True)
        assert "PASS shortcut station" in log.read_text("utf8")
