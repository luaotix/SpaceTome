"""Exercise Windows clipboard I/O exclusively in a fresh noninteractive station.

No system input, copied user settings, network access or ordinary desktop handles.
The two deployed-mode binaries communicate over the authenticated local pipe.
"""
from contextlib import closing
import base64
import os
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import struct
import sys
import time
import uuid
import zlib

from pairs_station import _launch, _api, _check, begin, ARTIFACTS, editions, worker
from daily_station import prepare, input_workers
from SpaceData.packed import Section, migrate
from desktop import edit_font, Child, c, w, u, find, visible, text, get_pid, get_rect, get_child, send, post


def wait(test, label, seconds=8):
    limit = time.monotonic() + seconds
    while time.monotonic() < limit:
        ok = test()
        if ok:
            return ok
        time.sleep(.04)
    raise AssertionError(label)


def metric(view, index, item=0):
    return send(view, 0x8000 + 623, index, item)


def card_text(view, profile):
    """Resolve only against the disposable station fixture, never the user's data."""
    row = metric(view, 0)
    if not row or not visible(view):
        return ""
    path = profile / "Data/SpaceData/SpaceData.Clipboard.db"
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as con:
        result = con.execute("SELECT body FROM finder WHERE rowid=?", (row,)).fetchone()
    return result[0].replace("\r\n", "\n") if result else ""


def point_for(view, action, item=0):
    return wait(lambda: metric(view, action, item), ("hit area", action, item))


def card_click(view, action, item=0, flags=0, right=False):
    point = point_for(view, action, item)
    if right:
        send(view, 0x205, flags, point)
    else:
        send(view, 0x201, flags | 1, point)
        send(view, 0x202, flags, point)
    time.sleep(.12)


def post_key(view, vk, *, ctrl=False, target=None, shift=False, repeat=False, alt=False):
    """Only for the host queue inside a verified noninteractive station."""
    attach = _api(u, "AttachThreadInput", w.BOOL, w.DWORD, w.DWORD, w.BOOL)
    thread = get_pid(view, None)
    assert thread and get_pid(target or view, None) == thread
    tid = c.WinDLL("kernel32").GetCurrentThreadId()
    modified = ctrl or alt or shift
    if modified:
        _check(attach(tid, thread, True))
    try:
        if modified:
            keys = (c.c_ubyte * 256)()
            if ctrl:
                keys[17] = keys[162] = 128
            if alt:
                keys[18] = keys[164] = 128
            if shift:
                keys[16] = keys[160] = 128
            _check(u.SetKeyboardState(keys))
        message, flags = (0x104, 1 << 29) if alt else (0x100, 0)
        _check(post(target or view, message, vk, flags | 1))
        if repeat:
            _check(post(target or view, message, vk, flags | (1 << 30) | 1))
        _check(post(target or view, message + 1, vk, flags | 0xc0000001))
        time.sleep(.14)
    finally:
        if modified:
            try:
                _check(u.SetKeyboardState((c.c_ubyte * 256)()))
            finally:
                _check(attach(tid, thread, False))


def preview_wheel(view, step, *, switch=False, alt_first=False):
    """Ctrl+wheel for the noninteractive host. Never inject system input."""
    attach = _api(u, "AttachThreadInput", w.BOOL, w.DWORD, w.DWORD, w.BOOL)
    tid = c.WinDLL("kernel32").GetCurrentThreadId()
    thread = get_pid(view, None)
    _check(attach(tid, thread, True))
    try:
        keys = (c.c_ubyte * 256)()
        if switch:
            keys[18] = keys[164] = 128
        if alt_first:
            assert switch
            _check(u.SetKeyboardState(keys))
            _check(post(view, 0x104, 18, 0x20000001))
            time.sleep(.1)
        keys[17] = keys[162] = 128
        _check(u.SetKeyboardState(keys))
        send(view, 0x20a, ((round(120 * step) & 0xffff) << 16) | 8, 0)
        if alt_first:
            # Release Ctrl before Alt. A tap armed on Alt down must be
            # cancelled by the wheel, even with no modifiers left on Alt up.
            _check(u.SetKeyboardState((c.c_ubyte * 256)()))
            _check(post(view, 0x105, 18, 0xe0000001))
            time.sleep(.14)
    finally:
        _check(u.SetKeyboardState((c.c_ubyte * 256)()))
        _check(attach(tid, thread, False))


def double_click(view, row):
    p = point_for(view, 20, row)
    for msg, flags in ((0x201, 1), (0x202, 0), (0x203, 1), (0x202, 0)):
        send(view, msg, flags, p)


def png(width, height, scanlines, *, alpha=False):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return (b"\x89PNG\r\n\x1a\n" +
            chunk(b"IHDR", struct.pack(">2I5B", width, height, 8, 6 if alpha else 2, 0, 0, 0)) +
            chunk(b"IDAT", zlib.compress(scanlines)) + chunk(b"IEND", b""))


def snapshot(hwnd, work, seq, name, module="Clip", *, inspect=None):
    # Only SpaceTome may paint its own child controls on the invisible station.
    time.sleep(.12)
    header = send(hwnd, 0x8000+620, seq, 0)
    assert header
    assert module in ("Clip","Host")
    bmp = (work / "frames" / f"{seq:02}-{module}.bmp").read_bytes()
    offset, = struct.unpack_from("<I",bmp,10)
    width,height = struct.unpack_from("<ii",bmp,18)
    size = abs(height) * width
    raw = bmp[offset:offset+size*4]
    assert len(raw)==size*4
    rgb = bytearray(size*3)
    rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
    assert len(set(rgb))>20
    lines = [b'\0' + rgb[i:i+width*3] for i in range(0, len(rgb), width*3)]
    if height>0:
        lines.reverse()
    if inspect:
        inspect(width,lines)
    dest = ARTIFACTS / 'screens'
    dest.mkdir(exist_ok=True)
    (dest/name).write_bytes(png(width,abs(height),b''.join(lines)))
    # Reuse the bounded capture slot after preserving this frame as a PNG.
    (work / "frames" / f"{seq:02}-{module}.bmp").unlink()
    # Each scenario owns its palette. The screenshot name is shared.
    return header - 1


class Source:
    def __init__(self):
        k = c.WinDLL("kernel32", use_last_error=True)
        h = w.HANDLE
        self.create = _api(u, 'CreateWindowExW', h, w.DWORD, w.LPCWSTR, w.LPCWSTR,
                           w.DWORD, c.c_int, c.c_int, c.c_int, c.c_int, h, h, h, h)
        self.h = _check(self.create(0, "STATIC", "Fixture", 0, 0, 0, 200, 120, 0, 0, 0, 0))
        self.open = _api(u, 'OpenClipboard', w.BOOL, h)
        self.close = _api(u, 'CloseClipboard', w.BOOL)
        self.empty = _api(u, 'EmptyClipboard', w.BOOL)
        self.get = _api(u, 'GetClipboardData', h, w.UINT)
        self.set = _api(u, 'SetClipboardData', h, w.UINT, h)
        self.register = _api(u, 'RegisterClipboardFormatW', w.UINT, w.LPCWSTR)
        self.seq = _api(u, 'GetClipboardSequenceNumber', w.DWORD)
        self.owner = _api(u, 'GetClipboardOwner', h)
        self.alloc = _api(k, 'GlobalAlloc', h, w.UINT, c.c_size_t)
        self.lock = _api(k, 'GlobalLock', h, h)
        self.size = _api(k, 'GlobalSize', c.c_size_t, h)
        self.unlock = _api(k, 'GlobalUnlock', w.BOOL, h)

    def fmt(self, name):
        return name if isinstance(name, int) else _check(self.register(name))

    def publish(self, formats, *, delayed_private=False):
        wait(lambda: self.open(self.h), "open private clipboard")
        try:
            _check(self.empty())
            if delayed_private:
                # CF_PRIVATEFIRST belongs to this owner. The reader must leave
                # it unrendered while checking the text and any exclusion flag.
                self.set(0x200, None)
                _check(_api(u, 'IsClipboardFormatAvailable', w.BOOL, w.UINT)(0x200))
            for key, data in formats.items():
                block = _check(self.alloc(66, len(data)))
                c.memmove(_check(self.lock(block)), data, len(data))
                self.unlock(block)
                _check(self.set(self.fmt(key), block))
        finally:
            _check(self.close())
        return self.seq()

    def read(self, fmt):
        wait(lambda: self.open(self.h), 'read clipboard')
        try:
            h = _check(self.get(self.fmt(fmt)))
            b = c.string_at(_check(self.lock(h)), self.size(h))
            self.unlock(h)
            return b
        finally:
            _check(self.close())


def clip_runner(binary):
    # worker(clip=True) always uses cargo test --release. With -Symbols only
    # the installed programs move to stripped/, never the Rust test harness.
    runner = Path(binary).resolve(strict=True)
    if (editions.TARGET / 'release' not in runner.parents or not runner.is_file()
            or not re.fullmatch(r'SpaceTome-[0-9a-f]+\.exe', runner.name)):
        raise RuntimeError('Unexpected test binary')
    editions.require_native(runner)
    return runner


def exercise():
    work = begin('clip')
    assert (work / 'prepared').read_text() == 'daily-private'
    runner = clip_runner(sys.argv[2])
    test = "clip::native::tests::private_clipboard"
    check = subprocess.run([runner,'--ignored','--nocapture','--exact',test,'--test-threads=1'],
                           cwd=work,timeout=20,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
    print(check.stdout.decode('utf8','replace'), flush=True)
    check.check_returncode()
    assert b'1 passed' in check.stdout
    _api(u, "SetThreadDpiAwarenessContext", w.HANDLE, w.HANDLE)(-4)
    profile = work / "Profile"
    db = profile / "Data/SpaceData/SpaceData.Clipboard.db"
    config = Section(profile,"SpaceClip.json")
    panel_style = profile / "Config/SpaceKeys/panel.json"
    panel_style.parent.mkdir(parents=True,exist_ok=True)
    # Change the shared font and launcher zoom. The clip body and list must
    # use the shared face but their own sizes, including inside action menus.
    panel_style.write_text(json.dumps(dict(font="Segoe UI",digits="Arial",zoom=142,zoom_base=130)),encoding="utf8")
    # The picker is independent of monitoring. All content, including the
    # saved SpaceNotes file, belongs to this fresh window station.
    library = profile / 'Data/SpaceNotes/Snippets.json'
    recent = Section(profile,'SpaceClipRecent.json')
    rows = [
        {"text": "雾散了，湖边的灯塔渐渐露出轮廓。\r\n船刚靠岸。", "tags": ["写作", "网址"], "star": True},
        {"text": "小满过后，山野变成了深深浅浅的绿。", "tags": ["写作"], "star": False},
        {"text": "稍后联系，祝一切顺利。", "tags": ["通用"], "star": False},
        {"text": "雨夜的车站", "tags": [], "star": False},
    ]
    saved = json.dumps(dict(rows=rows,tags=["写作","通用","网址"],tag_ids=[91,27,63],
                            paper=None,text_px=27),ensure_ascii=False).encode("utf8")
    library.parent.mkdir(parents=True,exist_ok=True)
    library.write_bytes(saved)
    badge_file = Section(profile,"SpaceNotes/SnippetStyle.json")
    badge_path = profile / "Config" / badge_file.key
    badge_path.parent.mkdir(parents=True,exist_ok=True)
    initial_badges = json.dumps(dict(labels=20,body=26,keys={},badges={"91":dict(color=2,icon=5)})).encode()
    badge_path.write_bytes(initial_badges)
    # Exercise the full clipboard workflow with a light module pinned to a
    # dark host, including nested menus, editor selections and confirmations.
    appearance = profile / 'Config/SpaceTome/theme.json'
    appearance.parent.mkdir(parents=True, exist_ok=True)
    clip_theme = os.environ.get("SPACE_TEST_CLIP_THEME", "NordLight")
    assert clip_theme in ("NordLight", "Desk")
    appearance.write_text(json.dumps(dict(Version=1, Theme="Nord", Modules={
        "SpaceClip": dict(Mode="Fixed", Theme=clip_theme)
    })), encoding='utf8')
    migrate(profile,[work/'Modules/SpaceData/SpaceData.exe','--daily'])
    subprocess.run([work/'Modules/SpaceData/SpaceData.exe','--daily','--backup-personal'],check=True,timeout=15)
    (library.parent/'旅行计划.md').write_text('# 旅行计划\n\n第一段预览文字。',encoding='utf8')
    subprocess.run([work/'Modules/SpaceData/SpaceData.exe','--daily','--backup-personal'],check=True,timeout=15)
    print('PASS offline profile conversion, value-by-value check and repeat refusal')
    board = Source()
    utf16 = lambda s: (s+'\0').encode('utf-16-le')
    seed = board.publish({13: utf16('before opt in')})
    (work/'frames').mkdir()
    os.environ["SPACE_TEST_THEME_FRAMES"]="1"
    os.environ['SPACE_TEST_MONITOR'] = 'synthetic'
    main = Child(work / "SpaceTome.exe")
    host = None

    def window(name):
        h = find(name, None)
        if h:
            pid = w.DWORD()
            get_pid(h, c.byref(pid))
            assert pid.value == main.pid
        return h

    def query(sql):
        with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
            return conn.execute(sql).fetchall()

    def count():
        return query("select count(*) from items where recent>0")[0][0]

    start_day = time.strftime("%Y-%m-%d")
    def activity():
        # Check only aggregates in the isolated profile. Opening the view or
        # changing a filter must never cause a new statistics transaction.
        main_db = db.with_name("SpaceData.db")
        with closing(sqlite3.connect(main_db.as_uri() + "?mode=ro", uri=True)) as conn:
            if not conn.execute("SELECT 1 FROM sqlite_schema WHERE name='clipboard_days'").fetchone():
                return {}
            return {day:json.loads(body) for day,body in conn.execute("SELECT day,body FROM clipboard_days")}
    def recorded_copies(days, before=None):
        return sum(sum(d['copyHours']) for date,d in days.items() if before is None or date<before)
    def run_copies():
        # The UI shows only today. If the exercise crossed midnight, add
        # closed days from this fresh station, never today's stored count.
        shown = metric(view,10)
        today = time.strftime("%Y-%m-%d")
        if shown<0 or today==start_day:
            return shown
        return shown + recorded_copies(activity(), before=today)
    def committed_count():
        saved = recorded_copies(activity())
        return saved if saved==run_copies() else None

    def clip_cycles():
        kernel=c.WinDLL("kernel32", use_last_error=True)
        query_cycles=_api(kernel,"QueryThreadCycleTime",w.BOOL,w.HANDLE,c.POINTER(c.c_ulonglong))
        sample={}
        def measure(name, handle):
            if name in ("SpaceClip", "SpaceClip.Listener"):
                n=c.c_ulonglong()
                _check(query_cycles(handle,c.byref(n)))
                sample[name]=n.value
        return sample if input_workers(kernel,main,measure) is not None and len(sample)==2 else None

    def latest():
        return query("select kind,title,width,height from items order by recent desc limit 1")[0]

    try:
        host = wait(lambda: window("SpaceTome.Host"), "host")
        wait(lambda: (profile/"Runtime/activity.json").exists(), 'SpaceData')
        assert not config.exists()
        tag_index=Section(profile,'SpaceClipTags.json')
        wait(tag_index.exists,"first-run label index available before the clipboard opens")
        assert library.read_bytes()==saved and not config.exists()
        print("PASS one-time collection import before first open without recording")
        # Enter via a real search result. Reopening below covers the host menu command.
        panel = wait(lambda: window("SpaceTome.Launcher"), 'launcher')
        query_field = wait(lambda: get_child(panel, 700), 'launcher query')
        prop = _api(u, "GetPropW", w.HANDLE, w.HWND, w.LPCWSTR)

        def launcher(key):
            return prop(panel, "SpaceTome.Fixture." + key) or 0

        def home():
            # ShowWindow can expose the edit before the launcher has focus.
            assert window("SpaceTome.Launcher") == panel
            wait(lambda: not visible(panel) and not launcher("Generation"), "launcher hidden")
            _check(post(panel, 0x312, 1, 0x200004))
            wait(lambda: visible(query_field) and launcher("Generation") and launcher("Focus")
                 and launcher("View") == 1 and not text(query_field), "ready launcher home")

        def open_result(label):
            home()
            generation = launcher("Generation")
            term = c.create_unicode_buffer(label)
            _check(send(query_field, 0x0c, 0, c.addressof(term)))
            wait(lambda: launcher("Generation") not in (0, generation) and launcher("Focus")
                 and launcher("View") == 0 and launcher("Selected") == 1 and launcher("Matches")
                 and text(query_field) == label, "ready search result " + label)
            _check(post(query_field, 0x100, 13, 0))
            _check(post(query_field, 0x101, 13, 0xc0000001))

        open_result("剪藏")
        view = wait(lambda: window("SpaceTome.Clip"), "clip")
        wait(lambda: visible(view), 'window')
        assert not visible(panel)
        print("PASS main panel search and launch")
        wait(db.exists, 'clipboard database')
        time.sleep(.4)
        assert count() == 0 and board.seq() == seed
        r = w.RECT()
        _check(get_rect(view, c.byref(r)))
        dpi = _api(u, 'GetDpiForWindow', w.UINT, w.HWND)(view)
        s = metric(view,7)/10000
        assert not get_child(view,502), "permanent preview was removed"
        assert s > 0, "missing isolated probe"
        snapshot(view,work,1,"clip-default.png")
        initial_width = round(r.right/s)
        expected = min(148, initial_width-412) if initial_width >= 524 else 52
        assert metric(view,1)==expected, (r.right, r.bottom, dpi, s, metric(view,1), expected)
        resize=_api(u,'SetWindowPos',w.BOOL,w.HWND,w.HWND,c.c_int,c.c_int,c.c_int,c.c_int,w.UINT)
        def fit(width,height):
            _check(resize(view,0,0,0,int(width*s),int(height*s),0x16))
            _check(get_rect(view,c.byref(r)))
        s=dpi/96
        fit(960,762)
        s=metric(view,7)/10000
        assert metric(view,1)==148,(r.right, r.bottom, s, metric(view,1))
        width, height = round(r.right/s), round(r.bottom/s)
        a = 176 if width < 1010 else 198
        print('Private window', r.right, r.bottom, s, width, height)
        def click(x, y, *, queued=False):
            point = round(x*s) + (round(y*s)<<16)
            if queued:
                # Deliver both events in queue order, outside nested HWND callbacks.
                _check(post(view, 0x201, 1, point))
                _check(post(view, 0x202, 0, point))
                return
            send(view, 0x201, 1, point)
            send(view, 0x202, 0, point)
            time.sleep(.12)

        def field(control, value):
            buf = c.create_unicode_buffer(value)
            _check(send(get_child(view,control), 12, 0, c.addressof(buf)))

        def snap(name):
            return snapshot(view, work, 1, name)

        def selected(): return card_text(view,profile)
        def hit(action,index=0,**kwargs): card_click(view,action,index,**kwargs)
        def reading(px): assert metric(view,2)==px,(metric(view,2),px)
        left = 148+174

        # Private HWND probe. Nothing is published on a normal desktop.
        modes = ("closed", "loading", "load error", "busy or stale", "empty",
                 "category", "search", "recent", "variants")

        def picker():
            tab, mode = divmod(send(view, 0x8000+621, 0, 0), 10)
            return ("none", "emoji", "symbols", "kaomoji")[tab], modes[mode]

        def ready(tab, mode):
            observed = []
            def matches():
                state = picker()
                if not observed or state != observed[-1]:
                    observed.append(state)
                if state == (tab, "load error"):
                    raise AssertionError(("picker load failed", observed))
                return visible(view) and state == (tab, mode)
            try:
                wait(matches, "picker ready")
            except AssertionError as exc:
                raise AssertionError(("expected picker", tab, mode, "observed", observed)) from exc

        def tool(i, *, recent_tab=False):
            if i == 2:
                hit(27)
                return
            hit(31,i)
            # Select recent immediately, including before the background reply.
            if recent_tab:
                click(a+64,102,queued=True)
            ready(("emoji", "symbols")[i], "recent" if recent_tab else "category")

        def search(value):
            field(501,value)
            time.sleep(.24)

        def glyph_search(tab, term):
            field(501, term)
            ready(tab, "search")

        def copy_tool(value):
            old = board.seq()
            if picker()[0]=='none':
                post_key(view,67,ctrl=True)
            else:
                click(width-175,height-76,queued=True)
            try:
                wait(lambda: board.seq()!=old, 'copy from tools')
            except AssertionError as exc:
                raise AssertionError(('copy not observed',picker(),bool(visible(view)),
                                      'sequence',old,board.seq())) from exc
            got = board.read(13).decode("utf-16-le").split("\0")[0]
            assert got == value, (got,value)

        def key(vk, **kwargs):
            post_key(view, vk, **kwargs)

        def rail_top():
            # User groups can extend past the bottom and opening a new one
            # reveals it. Scroll only the main rail, by screen coordinates.
            p = w.POINT(12,80)
            _check(_api(u,"ClientToScreen",w.BOOL,w.HWND,c.POINTER(w.POINT))(view,c.byref(p)))
            for _ in range(12):
                if metric(view,30):
                    return
                send(view,0x20a,120<<16,(p.x&0xffff)|((p.y&0xffff)<<16))
            raise AssertionError("could not scroll to history")
        def size(h,px):
            actual = edit_font(h)[:2]
            assert actual == ("Segoe UI",int(px*s+.5)), (actual,px,s)
        def right(x,y):
            send(view,0x205,0,round(x*s)+(round(y*s)<<16))
            time.sleep(.15)
        def plain():
            assert not visible(get_child(view,503)) and not visible(get_child(view,501))
            popup=_api(u,"GetLastActivePopup",w.HWND,w.HWND)
            assert (popup(view) or view)==view
        def prefs():
            return json.loads(config.read_text('utf8'))
        size(get_child(view,501),16)
        reading(19)
        snap('clip-popup.png')
        tool(0)
        snap('clip-emoji.png')
        hit(25)
        hit(61,14)
        assert metric(view,50)
        key(27,target=get_child(view,503))
        ready("emoji","category")
        assert badge_file.read_bytes()==initial_badges
        def drag_categories(to):
            origin=point_for(view,43)
            end=round((metric(view,1)+to)*s)+(origin&0xffff0000)
            send(view,0x201,1,origin)
            send(view,0x200,1,end)
            send(view,0x202,0,end)
        tool(1)
        snap('clip-symbols.png')
        assert board.seq()==seed and not recent.exists() and not config.exists()
        glyph_search("symbols", "书名号")
        copy_tool("《")
        wait(recent.exists,"recent file")
        glyph_search("symbols", "u+2192")
        copy_tool("→")
        tool(0)
        glyph_search("emoji", "👍")
        # Right-click expands variants without issuing any input.
        send(view,0x205,0,round((left+22)*s)+(round(156*s)<<16))
        ready('emoji','variants')
        snap('clip-tones.png')
        key(0x27)
        copy_tool("👍🏻")
        key(0x1b)
        glyph_search("emoji", "👩🏽‍💻")
        copy_tool("👩🏽‍💻")
        glyph_search("emoji", "笑哭")
        copy_tool("😂")
        tool(1, recent_tab=True)
        copy_tool("→")
        tool(0, recent_tab=True)
        copy_tool("😂")
        print("PASS ready recent arrow and emoji, exact Unicode clipboard values")
        state = json.loads(recent.read_bytes())
        assert state == {"emoji":["😂","👩🏽‍💻","👍🏻"],"symbols":["→","《"]}, state
        tool(2)
        wait(lambda: selected()==rows[0]['text'].replace('\r\n','\n'),'saved phrase preview')
        snap('clip-phrases.png')
        def no_source():
            assert not metric(view,36) and not metric(view,12)
            hit(20,right=True)
            assert metric(view,6) and not metric(view,60)
            key(27)
        no_source()
        # The old library had two of the built-in groups. Their IDs, contents
        # and the saved artwork of the custom group survive first launch.
        def indexed():
            return json.loads(tag_index.read_bytes())
        def styles():
            return json.loads(badge_file.read_bytes())
        assert [g["name"] for g in indexed()]==["提示词","通用","网址","写作"]
        assert [g["id"] for g in indexed()[1:]]==[27,63,91]
        assert [g["count"] for g in indexed()]==[0,1,1,2]
        for fixed in range(3):
            hit(21,fixed,right=True)
            assert not metric(view,6)
        def edit_group(index):
            hit(21,index,right=True)
            hit(22)
            wait(lambda:metric(view,61,14) and metric(view,62),"choose group icon")
        edit_group(3)
        hit(61,13)
        key(27,target=get_child(view,503))
        assert badge_file.read_bytes()==initial_badges
        print("PASS fixed Wenxia groups adopt matching IDs and links, cancel leaves icon settings intact")
        # Toggling the star changes the sort tier, while the item's stored
        # position within that tier and both memberships must survive.
        def favorite_state():
            return query("SELECT item,position,important FROM favorite_meta ORDER BY position DESC")
        before_fav=favorite_state()
        links=query("SELECT * FROM favorite_links ORDER BY item,label")
        assert before_fav[0][-1]==1
        for enabled in (False,True):
            hit(20,right=True)
            assert not metric(view,60)
            if not enabled:
                snap("clip-collection-menu.png")
            hit(22,4)
            assert metric(view,6) and not metric(view,60)
            if not enabled:
                snap("clip-label-icons.png")
            hit(22,1)
            wait(lambda:favorite_state()[0][-1]==enabled,"toggle star only")
            assert query("SELECT * FROM favorite_links ORDER BY item,label")==links
            assert [r[:2] for r in favorite_state()]==[r[:2] for r in before_fav]
            wait(lambda:selected()==rows[0]["text"].replace("\r\n","\n"),"favorite order")
        assert favorite_state()==before_fav
        print("PASS toggle favorite star without changing stored positions or the two groups")
        copy_tool(rows[0]['text'])
        hit(29)
        wait(lambda: selected()==rows[3]['text'],'untagged phrase')
        no_source()
        hit(28)
        wait(lambda: selected()==rows[0]['text'].replace('\r\n','\n'),'starred phrase')
        no_source()
        # A click still enters the group. Only a real drag moves it, including
        # when it is a built-in label. Fixed navigation rows are never targets.
        hit(21,3)
        wait(lambda:metric(view,99)==91 and metric(view,93,1),"two writing cards")
        initial=[g["id"] for g in indexed()]
        seed=board.seq()
        def label_order(order):
            return ([metric(view,98,i)&0xffffffff for i in range(len(order))]==order
                    and [g["id"] for g in indexed()]==order)
        def lift(start,end):
            send(view,0x200,0,start)
            send(view,0x201,1,start)
            send(view,0x200,1,end)
            assert metric(view,95)
        def release(end):
            send(view,0x202,0,end)
            assert not any(metric(view,n) for n in (89,90,95,96))
        def move_group(i,j,order,frame=None):
            start=point_for(view,21,i)
            end=point_for(view,21,j)
            lift(start,end)
            assert metric(view,96)==(1 if j<i else 2) and not metric(view,89)
            if frame:
                snap(frame)
            release(end)
            wait(lambda:label_order(order),("visible and indexed group order",order))
        for fixed in (28,29):
            end=point_for(view,fixed)
            lift(point_for(view,21,3),end)
            assert not metric(view,96)
            release(end)
        end=point_for(view,21,0)
        lift(point_for(view,21,3),end)
        assert metric(view,96)==1
        send(view,0x1f,0,0)
        release(end)
        assert not query("SELECT * FROM favorite_label_order") and label_order(initial)
        transposed=[91,*initial[:3]]
        move_group(3,0,transposed,"clip-group-drag.png")
        move_group(1,3,[91,27,63,initial[0]])
        move_group(3,1,transposed)
        move_group(0,3,initial)
        assert metric(view,99)==91 and badge_file.read_bytes()==initial_badges
        assert board.seq()==seed and metric(view,97)==0
        # Fit two real labels and keep the pointer at the lower edge. The
        # timer must stop at the last label even before the button is released.
        fit(width,645)
        assert metric(view,21,1) and not metric(view,21,2)
        end=point_for(view,21,1)+(round(s*10)<<16)
        lift(point_for(view,21,0),end)
        assert metric(view,90)
        wait(lambda:metric(view,97)==2 and not metric(view,90),"last label reached")
        assert metric(view,96)==2
        send(view,0x1f,0,0)
        release(end)
        fit(width,height)
        assert not metric(view,97) and label_order(initial) and metric(view,99)==91
        print("PASS fixed views, auto-scroll, cancel and move built-in/custom labels without navigation, clipboard or badge changes")

        # Move the lower card above the starred one by its body, then drag
        # its timestamp down. Neither move can change a star or membership.
        pinned,plain_id=metric(view,93),metric(view,93,1)
        assert pinned==before_fav[0][0] and pinned!=plain_id
        def writing_order(first,second):
            return metric(view,99)==91 and [metric(view,93,i) for i in range(2)]==[first,second]
        end=point_for(view,91,0)
        lift(point_for(view,20,1),end)
        assert metric(view,89)==1 and not metric(view,96)
        snap("clip-wenxia-drag.png")
        release(end)
        wait(lambda:writing_order(plain_id,pinned) and metric(view,0)==plain_id,"drop over starred card")
        hit(27)
        wait(lambda:not metric(view,99) and metric(view,93)==pinned,"independent Wenxia order")
        hit(21,3)
        wait(lambda:writing_order(plain_id,pinned),"manual order on group re-entry")
        end=(point_for(view,91,1)&65535)|(((metric(view,92)>>16)-round(s*32))<<16)
        lift(point_for(view,91,0),end)
        assert metric(view,89)==2
        release(end)
        wait(lambda:writing_order(pinned,plain_id) and metric(view,0)==plain_id,"move by time without a grip")
        assert favorite_state()==before_fav and query("SELECT * FROM favorite_links ORDER BY item,label")==links
        assert board.seq()==seed and not count()
        print("PASS body and timestamp reorder the shared writing cards across a star only inside their own group")
        search('小满 写作')
        wait(lambda:selected()==rows[1]['text'],'label and phrase selection')
        no_source()
        print("PASS no source command or interactive source on all four Wenxia scopes")
        copy_tool(rows[1]['text'])
        assert library.read_bytes()==saved and json.loads(recent.read_bytes())==state
        assert not config.exists() and count()==0
        print('PASS opt-out picker, Chinese and U+ search, Unicode variants, recent separation, imported phrases')
        hit(30)
        seed = board.seq()
        hit(23)
        plain()
        click(a+140,121)
        plain()
        click(width-94,124)
        click(73,36)
        wait(config.exists, 'enable')
        assert json.loads(config.read_text('utf8'))['recording']
        assert board.seq() == seed and count() == 0
        print("PASS explicit opt in; no previous data imported")
        url = 'https://example.org/chapters/12?view=story'
        html = ('Version:1.0\r\n<html><b>第三章</b> · '
                '<span style="color:#117390">港口来信</span></html>\0').encode()
        rich = utf16("第三章 · 港口来信")
        rtf = b'{\\rtf1\\ansi story}\0'
        board.publish({13: rich, 'Rich Text Format': rtf, 'HTML Format':html}, delayed_private=True)
        wait(lambda: count()==1,'rich copy')
        assert latest()[0]==1
        wait(lambda: metric(view,15)==1 and run_copies()==1, "rich card and one copy")
        snap("clip-rich.png")
        key(0x72)
        peek=wait(lambda:window("SpaceTome.Clip.Preview") or None,'F3 rich preview')
        wait(lambda:visible(peek),'format preview')
        preview_wheel(view,1,switch=True)
        assert metric(view,9)
        preview_wheel(view,-1,switch=True)
        assert not metric(view,9)
        key(27)
        hit(36)
        wait(lambda:metric(view,12) and selected()=='第三章 · 港口来信','source filter')
        tool(1)
        glyph_search("symbols", "小于等于")
        key(27)
        ready("symbols", "category")
        assert not text(get_child(view,501))
        hit(30)
        wait(lambda:metric(view,12) and selected()=='第三章 · 港口来信','picker preserves history source')
        print("PASS Escape clears tool search without dropping the history source")
        hit(39)
        wait(lambda:not metric(view,12) and selected()=='第三章 · 港口来信','clear source filter')
        board.publish({13: utf16(url), 'HTML Format':('<html><a href="'+url+'">'+url+'</a></html>\0').encode(), 'UniformResourceLocatorW':utf16(url)})
        wait(lambda: count()==2, 'address')
        assert latest()[:2]==(2,url)
        wait(lambda: selected()==url,'link preview')
        snap('clip-link.png')

        def hover_open(row=0):
            # Use the current card instead of relying on a previous hover.
            send(view, 0x200, 0, point_for(view, 20, row))
            pt = point_for(view, 110)
            send(view, 0x200, 0, pt)
            more = point_for(view, 42)
            assert (pt >> 16) == (more >> 16) and (pt & 0xffff) < (more & 0xffff)
            assert metric(view, 110) == pt and metric(view, 42) == more
            return pt

        def return_to_history(value):
            wait(lambda: not visible(view), 'open dismisses only temporary history')
            _check(post(host, 0x8001, 423, 0))
            wait(lambda: visible(view) and selected() == value, 'resume opened item')

        original_seq = board.seq()
        def usage():
            return query('SELECT id,copies,uses FROM items ORDER BY id')
        before_open = usage()
        hover_open()
        snap('clip-open-link.png')
        fit(470,600)
        hover_open()
        snap('clip-open-narrow.png')
        hit(110)
        return_to_history(url)
        fit(960,762)
        assert board.seq() == original_seq and usage() == before_open
        # The HTML card contains words, not a standalone URL.
        send(view, 0x200, 0, point_for(view, 20, 1))
        assert not metric(view,110)
        hover_open()
        hit(42)
        link_row = wait(lambda: metric(view,111), 'menu has Open for the URL')
        key(0x24)
        for _ in range(link_row - 1):
            key(0x28)
        snap('clip-open-menu.png')
        key(13)
        return_to_history(url)
        assert board.seq() == original_seq and usage() == before_open
        window_style=_api(u,"GetWindowLongW",c.c_long,w.HWND,c.c_int)
        key(68, ctrl=True)
        wait(lambda: window_style(view,-20)&0x40000, 'pin before opening a link')
        key(0x79, shift=True)
        assert wait(lambda: metric(view,111), 'Shift+F10 offers the same action') == link_row
        key(0x24)
        for _ in range(link_row - 1):
            key(0x28)
        key(13)
        wait(lambda: not metric(view,6) and not metric(view,112), 'open from pinned menu')
        assert visible(view) and selected()==url and board.seq()==original_seq and usage()==before_open
        key(68, ctrl=True)
        wait(lambda: window_style(view,-20)&0x80, 'return to transient history')
        print('PASS open link from card and menu, compact hit boxes, pinned Shift+F10, no paste, copy or use')
        hit(32,2)
        wait(lambda: selected()==url,'filtered link')
        search("chapters")
        assert selected()==url
        # The input-thread test checks F14/F15 -> Backspace. Exercise that
        # output in the native edit via the host queue on the private station.
        q=get_child(view,501)
        _check(post(view,0x10,0,0))
        wait(lambda:not visible(view),'hide filtered history')
        _check(post(host,0x8001,423,0))
        wait(lambda:visible(view) and text(q)=='chapters' and metric(view,8)==1,'resumed filter')
        time.sleep(.15)
        def focus_here():
            attach = _api(u,"AttachThreadInput",w.BOOL,w.DWORD,w.DWORD,w.BOOL)
            thread = get_pid(view, None)
            tid = c.WinDLL("kernel32").GetCurrentThreadId()
            _check(attach(tid, thread, True))
            try:
                return _api(u,'GetFocus',w.HWND)()
            finally:
                _check(attach(tid, thread, False))
        f=focus_here()
        assert send(q,0xb0,0,0) == (8 << 16) | 8
        assert f in (view,q)
        key(8,target=f)
        wait(lambda:text(q)=='chapter' and focus_here()==q,'first Backspace edits a resumed search')
        send(q,0xb1,1,6)
        key(8,target=q)
        assert text(q)=='cr','native selection must be deleted once'
        key(70,ctrl=True,target=q)
        search("chaptersx")
        assert not metric(view,8)
        send(q,0xb1,9,9)
        samples=[]
        for i in range(6):
            _check(post(q,0x100,8,1|(int(i>0)<<30)))
            time.sleep(.043)
            samples.append((len(text(q)),metric(view,8)))
        _check(post(q,0x101,8,0xc0000001))
        assert any(n==1 for _,n in samples),('results starved during repeat',samples)
        wait(lambda:text(q)=='cha' and selected()==url,'finish the burst')
        print('PASS first Backspace, native selection and search results during repeat',samples)
        search('chapters')
        assert metric(view,8)==1 and not metric(view,14)
        click(a+102,37)
        focused_search=get_child(view,501)
        wait(lambda:visible(focused_search),'search edit')
        key(0xbc,ctrl=True,target=focused_search)
        plain()
        snap('clip-general.png')
        for _ in range(4): click(width-111,277)
        for _ in range(3): click(width-111,337)
        assert prefs()['ui_size']==20 and prefs()['reading_size']==22
        size(get_child(view,501),20)
        reading(22)
        settings_before=prefs()
        hit(105)
        snap("clip-images.png")
        fit(680,574)
        snap("clip-images-narrow.png")
        key(0x23)
        wait(lambda:metric(view,102)>0,"scroll image information to the end")
        snap("clip-images-export.png")
        hit(106)
        wait(lambda:metric(view,103),"read live SpaceData capacity summary")
        assert metric(view,102)==0
        snap("clip-storage-narrow.png")
        fit(width,height)
        snap("clip-storage.png")
        assert metric(view,107)
        key(0x22)
        wait(lambda:metric(view,102)>0,"page down in storage details")
        snap("clip-storage-rules.png")
        key(0x23)
        snap("clip-storage-privacy.png")
        key(0x24)
        wait(lambda:metric(view,102)==0,"return to storage capacity")
        assert prefs()==settings_before
        print("PASS image limits and storage summary at maximum text size without editing preferences")
        click(74,190)
        card=min(257,(height-172)//2)
        click(width-117,106+card-30)
        app_field=get_child(view,503)
        wait(lambda:visible(app_field),'in-place app editor')
        size(app_field,20)
        initial=prefs()
        field(503,'isolated.exe')
        snap('clip-scope.png')
        key(27,target=app_field)
        assert prefs()==initial and not visible(app_field)
        click(width-119,106+card-29)
        wait(lambda:visible(app_field),"edit number apps again")
        field(503,'sample.exe, demo')
        key(13,target=app_field)
        wait(lambda:not visible(app_field),'inline app list saved')
        assert prefs()['number_apps']=='sample.exe, demo'
        click(width-97,106+26)
        assert prefs()['only']
        click(width-240,106+26)
        assert not prefs()['only']
        click(74,36)
        wait(lambda:bool(metric(view,0)) and selected()==url,'return to filtered link')
        assert text(get_child(view,501))=='chapters'
        focused_id=metric(view,0)
        hit(20,right=True)
        snap('clip-large.png')
        key(27)
        assert visible(view) and bool(metric(view,0)) and selected()==url
        assert text(get_child(view,501))=='chapters' and metric(view,0)==focused_id
        hit(20,right=True)
        snap('clip-more.png')
        click(width-74,31)
        assert bool(metric(view,0)) and selected()==url, "outside click must only close the action list"
        search('')
        hit(23)
        click(width-61,277)
        click(width-61,337)
        assert prefs()['ui_size']==16 and prefs()['reading_size']==19
        key(27)
        reading(19)
        assert bool(metric(view,0)) and selected()==url
        print('PASS global typeface, independent list/body sizes, inline app editor, restore and return to filtered item')
        search("no-such-link-clipboard")
        wait(lambda:not bool(metric(view,0)),'empty link filter')
        hit(24)
        wait(lambda:bool(metric(view,0)) and selected()==url and not text(get_child(view,501)), 'reset empty filters')
        key(ord('Z'))
        wait(lambda:text(focused_search).lower()=='z' and not metric(view,8),'one-key search from list')
        key(8,target=focused_search)
        wait(lambda:not text(focused_search) and selected()==url,'clear single query character')
        print('PASS menu preserves native text and selection, one-click dismissal, reset empty filters')
        hit(30)
        time.sleep(.3)
        for i, label in enumerate(["手边的札记", "春来江水绿如蓝", "归帆 · 湖畔", "山色有无中", "清晨的石板街上，只有面包店的灯亮着。"]):
            board.publish({13:utf16(label)})
            wait(lambda:count()==3+i,'text')
        image = png(480,300,b''.join(b'\0'+bytes((163-y//3,215-y//4,203-y//5))*480 for y in range(300)))
        board.publish({"HTML Format":html, "PNG":image, 13:utf16("test image")})
        wait(lambda: count()==8, 'multi format browser image')
        assert latest()[::2]==(3,480) and latest()[-1]==300
        wait(lambda:metric(view,8)==8 and metric(view,17)==3 and metric(view,13),'visible formatted cards')
        point=point_for(view,20)
        send(view,0x200,0,point)
        time.sleep(.08)
        hit(40)
        snap('clip-save-to.png')
        hit(22)
        wait(lambda:query("select count(*) from items where starred=1 and recent>0")[0][0]==1,'favorite')
        hit(25)
        editor=get_child(view,503)
        field(503,"网址")
        key(13,target=editor)
        assert visible(editor) and len(indexed())==4 and metric(view,67)
        # Model a user edit. WM_SETTEXT on a multiline control skips EN_CHANGE.
        send(editor,0xb1,0,-1)
        replacement=c.create_unicode_buffer("写作素材")
        send(editor,0xc2,1,c.addressof(replacement))
        assert not metric(view,67), "duplicate-name warning should clear while typing"
        hit(61,10)
        snap("clip-badge-editor.png")
        key(13,target=editor)
        wait(lambda:not visible(editor) and len(indexed())==5 and metric(view,21,4),"new group with icon")
        group_key=indexed()[4]["id"]
        custom=json.loads(initial_badges)
        custom["badges"][str(group_key)]=dict(color=8,icon=10)
        assert styles()==custom
        edit_group(4)
        field(503,"临时素材")
        hit(50)
        wait(lambda:not visible(editor) and indexed()[4]["name"]=="临时素材","renamed group")
        assert indexed()[4]["id"]==group_key and styles()==custom
        edit_group(4)
        field(503,"写作素材")
        hit(62)
        key(13,target=editor)
        wait(lambda:not visible(editor) and indexed()[4]["name"]=="写作素材","restore automatic choice")
        assert styles()==json.loads(initial_badges)
        print("PASS group icon picked during creation, retained across rename and reset without affecting other styles")
        hit(30)
        wait(lambda:metric(view,8)==8,"history after group creation")
        before=board.seq()
        send(view,0x201,1,point_for(view,20))
        destination=point_for(view,21,4)
        send(view,0x200,1,destination)
        snap('clip-drag-to-group.png')
        key(27)
        send(view,0x202,0,destination)
        assert visible(view) and query("select count(*) from favorite_links f join favorite_labels l on l.id=f.label where l.name='写作素材'")==[(0,)]
        send(view,0x201,1,point_for(view,20))
        send(view,0x200,1,destination)
        send(view,0x202,0,destination)
        wait(lambda:query("select count(*) from favorite_links f join favorite_labels l on l.id=f.label where l.name='写作素材'")==[(1,)],'internal drop into collection')
        assert before==board.seq()
        owner_focus=focus_here()
        key(0x72)
        peek=wait(lambda:window("SpaceTome.Clip.Preview"),'F3 image preview')
        wait(lambda:visible(peek),'visible image preview')
        snapshot(peek,work,2,'clip-image-preview.png')
        assert window_style(peek,-20)&0x08000000
        assert send(peek,0x84,0,0)==-1 and send(peek,0x21,view,0)==3  # transparent, no activation
        bounds=_api(u,'GetWindowRect',w.BOOL,w.HWND,c.POINTER(w.RECT))
        def preview_bounds():
            box=w.RECT()
            _check(bounds(peek,c.byref(box)))
            return box.left, box.top, box.right-box.left, box.bottom-box.top

        def scroll_and_settle(steps):
            started=time.monotonic()
            for step in steps:
                preview_wheel(view,step)
            frames=[]
            while True:
                moving=metric(view,59)
                frame=preview_bounds()
                if not frames or frame!=frames[-1]:
                    frames.append(frame)
                if not moving:
                    break
                assert time.monotonic()-started<2, 'zoom animation never ended'
                time.sleep(.005)
            return frames,round((time.monotonic()-started)*1000)

        initial=preview_bounds()
        _check(window_style(peek,-20)&0x80000)  # one layered update, no resize-then-paint
        frames,elapsed=scroll_and_settle([1])
        bigger=frames[-1]
        # 480 x 300 image, 48 logical pixels per detent, before DPI.
        assert metric(view,5)==110 and bigger[2]>initial[2] and bigger[3]>initial[3],(initial,bigger,metric(view,5))
        for x,y,wid,ht in frames:
            assert abs((x-initial[0])*2+wid-initial[2])<=1 and abs((y-initial[1])*2+ht-initial[3])<=1, frames
        assert all(a[2]<=b[2] and a[3]<=b[3] for a,b in zip(frames,frames[1:])),frames
        snapshot(peek,work,2,'clip-zoom.png')
        scroll_and_settle([-1])
        assert metric(view,5)==100 and preview_bounds()==initial
        scroll_and_settle([.25]*4)
        assert metric(view,5)==110 and preview_bounds()==bigger,'precision wheel'
        scroll_and_settle([-1/120]*120)
        assert preview_bounds()==initial,'minimum wheel deltas'
        scroll_and_settle([1])
        scroll_and_settle([-.5,-.5,3])
        assert metric(view,5)==130,'several steps in one message'
        scroll_and_settle([-3])
        assert preview_bounds()==initial
        scroll_and_settle([60])
        maximum=preview_bounds()
        scroll_and_settle([1,1,1])
        assert preview_bounds()==maximum
        scroll_and_settle([-1])
        assert preview_bounds()[2]<maximum[2],'reverse from maximum'
        assert owner_focus in (view,q) and focus_here()==owner_focus,'preview took keyboard focus'
        print('PASS layered zoom, fixed center, precision deltas, reverse and bounds',len(frames),'samples in',elapsed,'ms')
        preview_wheel(view,-1)
        key(27)
        wait(lambda:not visible(peek) and not metric(view,59),'Esc cancels zoom and closes only the preview')
        assert visible(view) and board.seq()==before
        send(view,0x2a3,0,0)
        send(view,0x200,0,point_for(view,20))
        time.sleep(.11)
        assert not visible(peek)
        wait(lambda:visible(peek),'delayed image preview')
        # A source chip used to move out from under a stationary pointer,
        # and alternating hits on it and the body restarted this preview.
        image_id=metric(view,0)
        preview_wheel(view,1)
        wait(lambda:metric(view,5)==110 and not metric(view,59),'zoom hover preview')
        chip=point_for(view,36)
        body=point_for(view,20)
        title_point=point_for(view,91)
        action=point_for(view,38)
        for p in [chip]*16+[title_point,action,body,chip]*8:
            send(view,0x200,0,p)
            assert metric(view,36)==chip and metric(view,38)==action and metric(view,91)==title_point
            assert bool(metric(view,94))==(p==chip)
            assert visible(peek) and metric(view,88)==image_id and metric(view,5)==110
        send(view,0x200,0,title_point)
        snap('clip-header-stable.png')
        print('PASS 48 stationary and cross-control moves keep source, timestamp, toolbar and zoomed image stable')
        send(view,0x2a3,0,0)
        wait(lambda:not visible(peek),'leave cancels hover')
        print('PASS in-window group drop, delayed preview, no activation, Escape and mouse leave')
        card = snap('clip.png')
        if clip_theme == "Desk":
            red,green,blue = card>>16,(card>>8)&255,card&255
            assert red>=210 and red-green>=15 and green-blue>=38 and 82<=blue<=190, hex(card)
        else:
            assert card == 0xdce5ef, ("pinned Nord Light card", hex(card))
        print("PASS clipboard keeps its pinned theme", clip_theme)
        def split(to):
            origin=point_for(view,35)
            end=round(to*s)+(origin&0xffff0000)
            send(view,0x201,1,origin)
            send(view,0x200,1,end)
            send(view,0x202,0,end)
        split(112)
        assert metric(view,1)==112
        snap('clip-compact.png')
        split(245)
        assert abs(metric(view,1)-245)<=1 and prefs()['sidebar']==metric(view,1)
        split(74)
        assert metric(view,1)==prefs()['sidebar']==52
        snap('clip-icons.png')
        hit(41)
        assert metric(view,1)==148 and prefs()['sidebar']==148
        split(246)
        send(view,0x203,1,point_for(view,35))
        assert metric(view,1)==148 and prefs()['sidebar']==148
        fit(470,600)
        assert metric(view,1)==52 and prefs()['sidebar']==148
        snap("clip-narrow.png")
        narrow_chip=point_for(view,36)
        send(view,0x200,0,narrow_chip)
        more=point_for(view,42)
        for _ in range(12):
            send(view,0x200,0,narrow_chip)
            assert metric(view,94) and metric(view,36)==narrow_chip and metric(view,42)==more
        snap("clip-narrow-hover.png")
        send(view,0x2a3,0,0)
        print('PASS stationary source and toolbar on a compact image card before and during hover')
        def rail():
            # Compare screen pixels, not just logical width. The old picker
            # fitted the whole window to 760x560, moving both hit targets.
            return metric(view,1), metric(view,7), point_for(view,35)&0xffff
        for tw,th in [(564,480),(524,466),(460,460),(760,480)]:
            fit(tw,th)
            main_rail=rail()
            for i,tab in enumerate(("emoji","symbols","kaomoji")):
                hit(31,i)
                ready(tab,"category")
                assert rail()==main_rail,(tw,th,tab,main_rail,rail())
                assert point_for(view,43)&0xffff < point_for(view,45)&0xffff
                if tw==564 and tab=="emoji":
                    glyph_search(tab,"👍")
                    snap("clip-tools-narrow.png")
                    assert point_for(view,43)&0xffff < point_for(view,64)&0xffff < point_for(view,65)&0xffff
                    hit(64)
                    ready(tab,"variants")
                    key(27)
                if tw==460 and tab=="kaomoji":
                    snap("clip-tools-icons.png")
                    hit(48)
                    wait(lambda:visible(get_child(view,503)), "narrow kaomoji editor")
                    assert (metric(view,1),metric(view,7))==main_rail[:2]
                    key(27,target=get_child(view,503))
                    ready(tab,"category")
            hit(30)
            wait(lambda:metric(view,0),"history after tools")
            assert rail()==main_rail
        fit(960,762)
        print("PASS same physical sidebar and divider across history, emoji, symbols and kaomoji at four widths")
        assert metric(view,1)==148
        print("PASS sidebar dragging, icon snap, double-click reset and automatic narrow mode")
        wait(lambda:run_copies()==8,'one copy per format set')
        previous=board.seq()
        hit(20,right=True)
        assert metric(view,60), "history must still support source filtering"
        snap("clip-context.png")
        key(0x24)
        for _ in range(6): key(0x28)
        key(0x27)
        snap("clip-positions.png")
        key(0x25)
        key(0x23)
        key(0x1b)
        assert count()==8 and board.seq()==previous and visible(view)
        list_generation=metric(view,68)
        assert list_generation>0
        key(0x5d)
        key(0x24)
        key(0x28)
        key(13)
        wait(lambda:board.seq()!=previous,'copy from in-window keyboard menu')
        assert board.read("PNG").startswith(b'\x89PNG')
        print('PASS image actions, keyboard selection, cancel, same-window copy')
        print('PASS history, plain/rich/link/image types, favorite, group and native preview')
        path = work / "本地图片.png"
        path.write_bytes(png(12,7,(b'\0'+b'\x22\x88\x99'*12)*7))
        drop = (struct.pack('<5I',20,0,0,0,1) + utf16(str(path)) +
                utf16(str(work/'prepared')) + b'\0\0')
        seq = board.publish({15:drop, 'Preferred DropEffect':struct.pack('<I',1), 13:utf16('this text is a fallback')})
        wait(lambda:count()==10 and latest()[0]==3,'file list plus independent image')
        assert latest()==(3,path.name,12,7)
        assert seq==board.seq() and board.owner()==board.h and board.read(15).startswith(drop)
        wait(lambda:run_copies()==10,'one file copy including the derived image')
        wait(lambda:metric(view,8)==10,'show the file list and its image')
        assert metric(view,68)==list_generation+1, 'one refresh for the entire file copy'
        path.unlink()
        board.publish({15:drop, 'Preferred DropEffect':struct.pack('<I',2)})
        time.sleep(.45)
        assert count()==10 and board.read(15).startswith(drop)
        # Enter the real Shell picker and cancel it. Never confirm a folder
        # on a real machine. File creation is tested separately on synthetic
        # paths by clip::transfer::tests.
        previous=board.seq()
        popup=_api(u,'GetLastActivePopup',w.HWND,w.HWND)
        def folder_picker():
            h=popup(view)
            if not h or h==view or not visible(h):
                return None
            pid=w.DWORD()
            get_pid(h,c.byref(pid))
            assert pid.value==main.pid
            return h
        hit(20,right=True)
        point=point_for(view,22,2)
        _check(post(view,0x201,1,point))
        _check(post(view,0x202,0,point))
        dialog=wait(folder_picker,'image export directory picker')
        _check(post(dialog,0x10,0,0))
        wait(lambda:not visible(dialog),'dismiss picker')
        time.sleep(.3)
        assert visible(view) and board.seq()==previous
        print('PASS image export opens native folder picker, cancel preserves file clipboard and popup')
        # Explicitly copy the archived image after removal of the source file.
        list_generation=metric(view,68)
        copied_id=metric(view,0)
        def uses():
            return query(f'SELECT uses FROM items WHERE id={copied_id}')[0][0]
        used_before=uses()
        old = board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'copy archived image')
        assert board.read('PNG').startswith(b'\x89PNG') and not _api(u,'IsClipboardFormatAvailable',w.BOOL,w.UINT)(8)
        wait(lambda:uses()==used_before+1,'increment use count without a new listing')
        time.sleep(.48)
        assert count()==10 and metric(view,68)==list_generation
        print('PASS one list request per multi-format file copy and none for reusing the image')
        hit(23)
        hit(70)
        assert prefs()['history']==dict(deduplicate=True,promote_on_copy=True)
        snap('clip-history-order.png')
        hit(72)
        assert prefs()['history']==dict(deduplicate=True,promote_on_copy=False)
        key(27)
        # Native list stays searchable, even if one original has since gone.
        hit(32,3)
        path_text=str(path)+'\r\n'+str(work/'prepared')
        wait(lambda:bool(metric(view,0)) and selected().replace('\r\n','\n')==path_text.replace('\r\n','\n'),'file paths')
        snap('clip-files.png')
        assert query("select count(*),sum(length(bytes)) from formats where name='@file-paths-v1'")==[(1,len(utf16(path_text)))]
        old=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'replay original file list')
        assert board.read(15).startswith(drop) and board.read(13).startswith(utf16(path_text))
        hit(30)
        wait(lambda:metric(view,8)==10 and metric(view,17)==3, "history for file and text copy")
        hit(20,1)
        assert metric(view,17)==4
        hit(20,3,flags=8)
        assert metric(view,3)==2
        old=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old, "merge file paths with text")
        assert board.read(13).startswith(utf16(path_text+"\r\n清晨的石板街上，只有面包店的灯亮着。"))
        assert not _api(u,'IsClipboardFormatAvailable',w.BOOL,w.UINT)(15)
        key(27)
        hit(32,3)
        wait(lambda:metric(view,8)==1 and metric(view,17)==4, "back to file list")
        print("PASS mixed text and file copy publishes paths and text without temporary files")
        hit(20)
        key(0x2e)
        key(13)
        wait(lambda:count()==9,'delete just path list')
        assert (work/'prepared').is_file() and not path.exists()
        hit(30)
        print('PASS mixed files unchanged, same owner and sequence, independent image replay, no self-record')
        field(501, '港口来信')
        wait(lambda:selected()=='第三章 · 港口来信','FTS Chinese search')
        old = board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'copy rich')
        assert board.read(13).startswith(rich)
        assert board.read('HTML Format').startswith(html)
        assert board.read('Rich Text Format').startswith(rtf)
        tool(1)
        glyph_search("symbols", "小于等于")
        copy_tool("≤")
        time.sleep(.35)
        assert count()==9
        hit(30)
        wait(lambda:selected()=='第三章 · 港口来信','restore history after symbol search')
        assert text(get_child(view,501))=='港口来信'
        field(501,'')
        time.sleep(.35)
        board.publish({13:utf16("private"), 'CanIncludeInClipboardHistory':b'\0'*4}, delayed_private=True)
        time.sleep(.55)
        assert count()==9
        print('PASS owner-managed format allows rich text and respects history exclusion')
        # A sorted range and a non-adjacent set survive list repaints.
        search('山色')
        wait(lambda:selected()=='山色有无中','search history after restoring full query')
        search('')
        time.sleep(.3)
        def mark(row,modifier=0):
            p=point_for(view,20,row)
            send(view,0x201,1|modifier,p)
            send(view,0x202,modifier,p)
            time.sleep(.13)
        mark(2)
        mark(4,8)
        snap("clip-batch.png")
        hit(20,2,right=True)
        snap("clip-multiple.png")
        key(27)
        old=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'Ctrl+C merges a non-contiguous selection')
        assert board.read(13).startswith(utf16("清晨的石板街上，只有面包店的灯亮着。\r\n归帆 · 湖畔"))
        hit(33)
        old=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'reverse ordered copy')
        assert board.read(13).startswith(utf16("归帆 · 湖畔\r\n清晨的石板街上，只有面包店的灯亮着。"))
        key(27)
        mark(2)
        mark(4,4)
        old=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'Shift range')
        assert board.read(13).startswith(utf16("清晨的石板街上，只有面包店的灯亮着。\r\n山色有无中\r\n归帆 · 湖畔"))
        key(0x2e)
        snap('clip-confirm.png')
        assert not visible(get_child(view,501))
        key(0x1b)
        assert count()==9
        key(0x2e)
        # The clipboard can change during the in-pane delete confirmation.
        board.publish({13:utf16("确认期间的新复制")})
        wait(lambda:count()==10,'capture during confirmation')
        time.sleep(.2)
        key(13)
        wait(lambda:count()==7,'only selected rows removed')
        assert latest()[1]=='确认期间的新复制'
        assert query('select count(*) from items where recent>0 and title in ("山色有无中","归帆 · 湖畔")')==[(0,)]
        search('确认期间')
        wait(lambda:selected()=='确认期间的新复制','only filtered result')
        mark(0)
        key(65,ctrl=True)
        key(0x2e)
        key(13)
        wait(lambda:count()==6,'only selected filter cleared')
        search('')
        assert query("select count(*) from favorite_meta")==[(5,)]
        print('PASS Ctrl selection, Shift range, ordered single clipboard update, cancel and atomic delete')
        style=_api(u,"GetWindowLongW",c.c_long,w.HWND,c.c_int)
        assert style(view,-20)&0x80 and not style(view,-20)&0x40000
        key(68,ctrl=True,repeat=True)
        wait(lambda:style(view,-20)&0x40000,'shared pin shortcut')
        class_icon = _api(u, "GetClassLongPtrW", w.HANDLE, w.HWND, c.c_int)
        assert class_icon(view,-14) and class_icon(view,-14) != class_icon(host,-14)
        icons = [send(view,0x7f,kind,0) for kind in (0,1)]  # WM_GETICON
        assert all(icons) and class_icon(host,-14) not in icons, icons
        snap("clip-pinned.png")
        assert not style(view,-20)&8
        # A lock we control is an observable failure, unlike a recipient
        # silently ignoring a successful Ctrl+V. Check the suite notice.
        held=board.seq()
        wait(lambda:board.open(board.h),"reserve private clipboard for busy failure")
        try:
            key(67,ctrl=True)
            warning="剪贴板正被其他程序占用"
            notice=wait(lambda:window("SpaceTome.Notice"),"common delivery notice")
            wait(lambda:visible(notice) and warning in text(notice),"specific clipboard busy message")
            assert visible(view) and style(notice,-20)&0x20
        finally:
            _check(board.close())
        assert board.seq()==held
        print("PASS pinned clip uses the shared non-interactive notice on busy clipboard")
        # Move focus only to another program in this noninteractive station.
        show=_api(u,'ShowWindow',w.BOOL,w.HWND,c.c_int)
        activate=_api(u,'SetForegroundWindow',w.BOOL,w.HWND)
        show(board.h,5)
        activate(board.h)
        send(view,6,0,board.h)
        time.sleep(.2)
        assert visible(view)
        activate(view)
        key(68,ctrl=True)
        assert style(view,-20)&0x80
        activate(board.h)
        send(view,6,0,board.h)
        wait(lambda:not visible(view),'auto-dismiss on blur')
        show(board.h,0)
        _check(post(host,0x8001,423,0))
        wait(lambda:visible(view),'return to history')
        assert [send(view,0x7f,kind,0) for kind in (0,1)] == icons
        print('PASS temporary window, shared Ctrl+D, normal window, unpin, outside dismissal')
        original_size=(r.right,r.bottom)
        _check(get_rect(view,c.byref(r)))
        assert (r.right,r.bottom)==original_size,'pin must not shift the client area'
        s=metric(view,7)/10000
        width,height=round(r.right/s),round(r.bottom/s)
        a=176 if width<1010 else 198
        hit(23)
        hit(73)
        line=min(max((height-304)//7,36),58)
        def bind(row):
            click(a+135,218+(row+.5)*line)
            plain()
        bind(1)
        original=prefs()
        snap('clip-capture.png')
        # Registered system keys are delivered as WM_HOTKEY to the launcher.
        _check(post(panel,0x312,1,0x200004))
        time.sleep(.25)
        assert not visible(panel) and visible(view) and prefs()==original
        snap('clip-registered.png')
        key(68,ctrl=True)
        assert prefs()==original and style(view,-20)&0x80
        snap('clip-reserved.png')
        key(86,alt=True)
        assert visible(view) and not bool(metric(view,0)) and prefs()==original, 'recorder owns Alt+V'
        key(27)
        # Key messages are posted. Wait for the saved binding before the
        # next synchronous click, which can otherwise overtake the queue.
        for row,vk in [(1,ord('J')),(2,ord('K'))]:
            bind(row)
            key(vk,ctrl=True)
            wait(lambda:prefs()['panels'][row-1]=={'mods':1,'vk':vk},'save panel binding',2)
        bind(3)
        key(ord("L"),ctrl=True)
        wait(lambda:prefs()['kaomoji_key']=={'mods':1,'vk':76},'save kaomoji binding',2)
        snap('clip-keys.png')
        state=prefs()
        assert state['panels']==[{'mods':1,'vk':74},{'mods':1,'vk':75}]
        assert len(state['keys'])==9
        bind(2)
        key(ord('J'),ctrl=True)
        assert prefs()==state
        snap('clip-conflict.png')
        key(27)
        assert prefs()==state
        bind(2)
        key(ord('J'),ctrl=True)
        key(13)
        wait(lambda:prefs()['panels']==state['panels'][::-1],'save exchanged bindings',2)
        bind(1)
        key(ord('J'),ctrl=True)
        key(13)
        wait(lambda:prefs()==state,'restore exchanged bindings',2)
        bind(1)
        key(0x2e)
        cleared={**state,'panels':[{'mods':0,'vk':0},state['panels'][1]]}
        wait(lambda:prefs()==cleared,'clear only the first panel binding',2)
        bind(1)
        key(ord('J'),ctrl=True)
        wait(lambda:prefs()==state,'restore cleared panel binding',2)
        prefix=254+4*line
        click(a+123,prefix+line/2)
        click(a+214,prefix+1.5*line)
        plain()
        snap('clip-prefix.png')
        assert prefs()==state
        key(13)
        wait(lambda:prefs()['keys'][1]=={'mods':5,'vk':49},'save number prefix',2)
        click(width-55,prefix+line/2)
        wait(lambda:prefs()==state,'reset number prefix',2)
        hit(57)
        snap('clip-slots.png')
        click(width-82,116)
        key(27)
        assert prefs()==state
        print('PASS grouped direct bindings, reserved shortcut, confirmed swap, clear, preview, single reset, legacy keys')
        click(76,144)
        click(a+145,121)
        wait(lambda:not json.loads(config.read_text('utf8'))['recording'],'pause')
        board.publish({13:utf16('after pause')})
        time.sleep(.5)
        assert count()==6
        _check(post(view,0x10,0,0))
        wait(lambda:not visible(view),'hide')
        _check(post(host,0x8001,423,0))
        wait(lambda:visible(view),'reopen')
        key(ord('J'),ctrl=True)
        ready("emoji","category")
        glyph_search("emoji", "U+1F600")
        copy_tool("😀")
        key(ord('K'),ctrl=True)
        ready("symbols","category")
        glyph_search("symbols", "小于等于")
        copy_tool("≤")
        key(ord('L'),ctrl=True)
        ready("kaomoji","category")
        assert count()==6
        print("PASS dedicated panel bindings switch inside clip after pause")
        # A shortcut/search result identifies a group by its persistent ID,
        # even after a move from the sidebar of a different tool.
        baseline=[g["id"] for g in indexed()]
        assert baseline[3]==91
        moved=[91,*baseline[:3],*baseline[4:]]
        move_group(3,0,moved)
        ready("kaomoji","category")
        _check(post(view,0x10,0,0))
        wait(lambda:not visible(view),'hide before reorganized group search')
        open_result("写作")
        wait(lambda:visible(view) and not visible(panel) and metric(view,99)==91 and
             metric(view,8)==2 and metric(view,93)==pinned,"open moved label from main panel")
        move_group(0,3,baseline)
        assert metric(view,99)==91 and metric(view,93)==pinned
        print("PASS launcher search opens the same writing group by ID after a move from another tool")
        # The launcher can also jump directly to each tool while paused.
        for label,glyph,tab in [("表情","😀","emoji"),("颜文字",None,"kaomoji"),("符号","，","symbols")]:
            _check(post(view,0x10,0,0))
            wait(lambda:not visible(view),'hide before search')
            open_result(label)
            wait(lambda:visible(view) and not visible(panel),'direct launch '+label)
            ready(tab, "category")
            # The internal tool is now first in Recents. A real change of
            # window and category must occur on release, without typing Enter.
            _check(post(view, 0x10, 0, 0))
            wait(lambda: not visible(view), "hide tool before home confirmation")
            home()
            assert launcher("QuickItems") and launcher("Selected") == 1
            assert send(panel, 0x8000+622, 32, 1) == 1
            assert visible(panel) and not visible(view)
            assert send(panel, 0x8000+622, 32, 0) == 1
            wait(lambda: visible(view) and not visible(panel), "space reopens " + label)
            ready(tab, "category")
            if glyph is not None:
                copy_tool(glyph)
        print("PASS home space reopens the actual emoji, kaomoji and symbol views after Enter search")
        # Clear only one tab. Cancellation must be a no-op.
        click(a+60,103,queued=True)
        ready("symbols","recent")
        before_clear=recent.read_bytes()
        click(width-69,104)
        key(0x1b)
        assert recent.read_bytes()==before_clear
        click(width-69,104)
        click(width-70,height-77)
        wait(lambda:not json.loads(recent.read_bytes())['symbols'],'clear only symbol history')
        assert json.loads(recent.read_bytes())['emoji']==json.loads(before_clear)['emoji']
        # An old, changed file cannot overwrite the authoritative library.
        library.write_bytes(b'broken synthetic legacy file')
        tool(2)
        search('雾散')
        wait(lambda:selected()==rows[0]['text'].replace('\r\n','\n'),'import is independent of old file')
        library.write_bytes(saved)
        search('')
        hit(26)
        editor=get_child(view,503)
        wait(lambda:visible(editor),'integrated editor')
        phrase="  要保留的空格。\r\n行二 😀  "
        field(503,phrase)
        send(editor,0xb1,1,3)
        key(65,ctrl=True,target=editor)
        assert send(editor,0xb0,0,0)==(len(phrase.encode('utf-16-le'))//2)<<16
        assert not metric(view,3) and text(editor)==phrase.replace('\r\n','\n')
        size(editor,19)
        hit(66,3)
        snap("clip-editor.png")
        key(83,ctrl=True,target=editor)
        wait(lambda:not visible(editor) and selected()==phrase.replace('\r\n','\n'),'new multi-line favorite')
        assert count()==6
        assert query('select count(*) from favorite_links where label=91')==[(3,)]
        phrase_id = metric(view,0)
        search('要保留的空格')
        wait(lambda:metric(view,8)==1 and metric(view,0)==phrase_id,'isolate phrase for dragging')
        key(0x71)
        wait(lambda:visible(editor),'edit saved favorite')
        key(27,target=editor)
        wait(lambda:not visible(editor) and metric(view,0)==phrase_id,'cancel phrase edit')
        send(view,0x201,1,point_for(view,20))
        destination=point_for(view,21,4)
        send(view,0x200,1,destination)
        send(view,0x202,0,destination)
        def phrase_groups():
            return {v[0] for v in query(f"select label from favorite_links where item={phrase_id}")}
        wait(lambda:phrase_groups()=={91,group_key},'second group added after cancel')
        key(0x71)
        wait(lambda:visible(editor),'reopen phrase after group membership changed')
        updated='  修改后的短语\r\n第二行  '
        field(503,updated)
        key(13,ctrl=True,target=editor)
        wait(lambda:not visible(editor) and selected()==updated.replace('\r\n','\n'),'edit favorite')
        assert phrase_groups()=={91,group_key}, "the previous draft must not overwrite newer group membership"
        assert not metric(view,36), "collected application sources are read-only in Wenxia"
        snap('clip-collection.png')
        assert not find("SpaceNotes.Snippets",None)
        assert library.read_bytes()==saved
        assert len(indexed())==5
        # Create a label and a phrase from its page, then remove this phrase.
        # The original library, favorite count and unrelated history must survive.
        key(78,ctrl=True,shift=True)
        wait(lambda:visible(editor),'new label')
        field(503,"例句")
        key(9,target=editor)
        key(13,target=editor)
        wait(lambda:not visible(editor) and len(indexed())==6,'new label indexed')
        saved_group=indexed()[5]["id"]
        assert styles()["badges"][str(saved_group)]==dict(color=9,icon=0)
        key(78,ctrl=True)
        wait(lambda:visible(editor),'new phrase in label')
        field(503,'仅在例句中')
        key(83,ctrl=True,target=editor)
        wait(lambda:not visible(editor) and selected()=='仅在例句中','new label attached')
        snap('clip-navigation.png')
        key(0x2e)
        key(13)
        wait(lambda:query("select count(*) from favorite_links f join favorite_labels l on f.label=l.id where l.name='例句'")==[(0,)],'remove only the selected membership')
        assert query('select count(*) from favorite_meta')==[(7,)]
        hit(29)
        search('仅在例句中')
        wait(lambda:selected()=='仅在例句中','still in ungrouped favorites')
        key(0x2e)
        key(13)
        wait(lambda:query('select count(*) from favorite_meta')==[(6,)],'only new phrase removed')
        assert count()==6 and library.read_bytes()==saved
        print('PASS editable collection, tags, old file only imported once and untouched')
        rail_top()
        hit(30)
        wait(lambda:bool(metric(view,0)) or count()==6,'history after collection')
        hit(23)
        click(a+140,121)
        click(width-94,124)
        wait(lambda:prefs()['recording'],'resume')
        key(27)
        long_text=''.join(f'{n}  山间的雾已经散了。\r\n' for n in range(240))
        board.publish({13:utf16(long_text)})
        wait(lambda:count()==7,'long text')
        search('山间的雾')
        wait(lambda:bool(metric(view,0)) and selected().startswith('0  山间'),'long preview')
        key(0x72)
        wait(lambda:visible(peek) and metric(view,14)>=240,'long preview should scroll')
        snapshot(peek,work,2,'clip-long-preview.png')
        preview_wheel(view,-1)
        assert metric(view,4)==3
        preview_wheel(view,1)
        assert metric(view,4)==0
        key(27)
        assert not visible(peek) and text(get_child(view,501))=='山间的雾'
        hit(37)
        assert metric(view,16)==metric(view,0)
        hit(37)
        assert not metric(view,16), 'close the expanded card in place'
        long_count=wait(committed_count,'committed daily rollup matches footer')
        stats=activity()
        assert sum(d['images'] for d in stats.values())==3
        assert sum(d['files'] for d in stats.values())==6
        assert sum(sum(d['pasteHours']) for d in stats.values())==metric(view,11)==0
        apps=[app for d in stats.values() for app in d['apps'].values()]
        assert sum(sum(app['copies']) for app in apps)==long_count
        assert sum(app['copies'][3] for app in apps)==1
        names={name for d in stats.values() for name in d['apps']}
        assert len(names)>=2 and 'spacetome.clip|剪藏' in names
        # Leave the active view completely idle for a full checkpoint interval.
        # Cycle counts are observations only, Windows can wake either thread.
        time.sleep(.25)
        with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as con:
            version=con.execute('PRAGMA data_version').fetchone()
            first=wait(clip_cycles,'thread baseline')
            time.sleep(5.5)
            last=wait(clip_cycles,'thread sample')
            assert con.execute('PRAGMA data_version').fetchone()==version
        assert activity()==stats
        print("PASS 5.5 s idle, no clipboard writes, unchanged aggregates, thread cycles", {name:last[name]-n for name,n in first.items()})
        assert all(label not in json.dumps(stats,ensure_ascii=False) for label in ('山间','港口','本地图片','private','prepared'))
        hit(23)
        click(65,235)
        snap("clip-display.png")
        click(width-107,113)
        click(width-107,172)
        click(width-107,235)
        click(width-120,337)
        assert prefs()['preview']==2 and prefs()['picture_height']==220
        assert prefs()['lines']==9 and prefs()['hover_ms']==250
        click(width-59,113)
        click(width-59,172)
        click(width-59,235)
        click(width-85,453)
        assert not prefs()['statistics']
        key(27)
        send(view,0x200,0,point_for(view,20))
        time.sleep(.45)
        assert not visible(peek)
        key(0x20)
        assert not visible(peek)
        key(0x72)
        wait(lambda:visible(peek),'F3 enabled while hover off')
        key(27)
        board.publish({13:utf16(long_text)})
        wait(lambda:query("select copies from items order by recent desc limit 1")==[(2,)],
             'history continues with statistics off')
        hit(23)
        click(65,235)
        click(a+106,337)
        click(width-85,453)
        key(27)
        wait(lambda:run_copies()==long_count,'no statistics from disabled interval')
        assert prefs()['preview']==0 and prefs()['statistics']
        assert prefs()['lines']==8 and prefs()['hover_ms']==200 and prefs()['picture_height']==200
        print('PASS card expansion, preview modes, scroll and independent usage toggle')
        hit(23)
        click(width-111,337)
        key(27)
        reading(20)
        assert prefs()['reading_size']==20 and prefs()['ui_size']==16
        print('PASS long preview, search preservation, distinct registered hotkey guard and live body size')
        tool(0)
        drag_categories(214)
        assert abs(prefs()['category_width']-214)<=1 and metric(view,1)==148
        snap('clip-emoji-wide.png')
        send(view,0x203,1,point_for(view,43))
        assert prefs()['category_width']==156
        hit(31,2)
        ready('kaomoji','category')
        snap('clip-kaomoji.png')
        hit(47)
        editor=get_child(view,503)
        wait(lambda:visible(editor),'new kaomoji group')
        field(503,'问好')
        key(13,target=editor)
        ready('kaomoji','empty')
        assert prefs()['kaomoji']['groups'][-1]['name']=='问好'
        key(0x71)
        wait(lambda:visible(editor),'rename kaomoji group')
        field(503,'自定义问好')
        key(13,target=editor)
        ready('kaomoji','empty')
        assert prefs()['kaomoji']['groups'][-1]['name']=='自定义问好'
        hit(48)
        wait(lambda:visible(editor),'add kaomoji')
        face='( ˘ω˘ )っ♡'
        field(503,face)
        snap('clip-kaomoji-add.png')
        key(13,target=editor)
        ready('kaomoji','category')
        assert prefs()['kaomoji']['groups'][-1]['added']==[face]
        snap('clip-kaomoji-user.png')
        hit(45,right=True)
        snap('clip-kaomoji-menu.png')
        key(27)
        key(0x2e)
        key(27)
        ready('kaomoji','category')
        tool(1)
        hit(31,2)
        ready('kaomoji','category')
        glyph_search('kaomoji','自定义问好')
        assert prefs()['kaomoji']['groups'][-1]['added']==[face]
        hit(30)
        wait(lambda:bool(metric(view,0)) and selected().startswith('0  山间'),'return from kaomoji')
        print('PASS adjustable second divider and saved kaomoji addition, rename, search, cancel deletion')
        assert query("pragma quick_check")==[("ok",)]
        print('PASS search, exact HTML/RTF replay, privacy exclusion, paused capture, reopen, quick_check')

        # Leave a non-default order on disk for the next process. Moving the
        # group while reading history must preserve that history selection.
        previous=[g["id"] for g in indexed()]
        changed=[previous[1],previous[0],*previous[2:]]
        focused=metric(view,0)
        move_group(0,1,changed)
        assert metric(view,0)==focused and not metric(view,99)
        # Exercise both bounds and reload from disk in a fresh process. Do
        # not let the client's font cache masquerade as a saved preference.
        key(0xbc,ctrl=True)
        plain()
        for _ in range(3): click(width-223,277)
        for _ in range(13): click(width-111,337)
        persisted=prefs()
        assert persisted['ui_size']==14 and persisted['reading_size']==32
        assert persisted['panels']==state['panels']
        assert persisted['kaomoji_key']==state['kaomoji_key']
        key(27)
        reading(32)
        _check(post(host,0x8001,108,0))
        assert main.wait(10)==0
        host=None
        main=Child(work / 'SpaceTome.exe')
        host=wait(lambda:window('SpaceTome.Host'),'restart after size change')
        wait(lambda:(profile/'Runtime/activity.json').exists(),'restarted service')
        _check(post(host,0x8001,423,0))
        view=wait(lambda:window('SpaceTome.Clip'),'clip after restart')
        wait(lambda:bool(metric(view,0)) and selected().startswith('0  山间'),'same long text after restart')
        _check(get_rect(view,c.byref(r)))
        dpi=_api(u,'GetDpiForWindow',w.UINT,w.HWND)(view)
        s=metric(view,7)/10000
        size(get_child(view,501),14)
        reading(32)
        assert prefs()==persisted and count()==7 and library.read_bytes()==saved
        wait(lambda:run_copies()==long_count,'restore footer from daily aggregates')
        assert activity()==stats
        print('PASS matching footer and daily rollups, no content, no changes on preview, disabled interval or restart')
        assert indexed()[5]["id"]==saved_group and styles()["badges"][str(saved_group)]==dict(color=9,icon=0)
        wait(lambda:label_order(changed),"manual label order survives host and service restart")
        move_group(1,0,previous)
        assert [g["name"] for g in indexed()]==["提示词","通用","网址","写作","写作素材","例句"]
        print('PASS keyboard-selected group icon and stable labels survive restart')
        print('PASS size limits, independent font sizes and shortcuts persist across host restart')
        # Real clipboard listener and pagination. The last two rows of the
        # selection are on different query pages, even at a large font size.
        for n in range(52):
            board.publish({13:utf16(f"远山行记 {n:02d}")})
            time.sleep(.07)
        wait(lambda:count()==59 and run_copies()==long_count+52,'one copy per queued event')
        search('远山行记')
        wait(lambda:metric(view,8)==52 and selected()=='远山行记 51','filtered page one')
        hit(20)
        key(0x23)
        wait(lambda:selected()=='远山行记 04' and metric(view,19)>0,'last card on first page')
        key(0x28,shift=True)
        wait(lambda:metric(view,18)==48 and metric(view,3)==2,'extend selection across pages')
        old=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'copy across pages')
        assert board.read(13).startswith(utf16('远山行记 04\r\n远山行记 03'))
        key(65,ctrl=True)
        wait(lambda:metric(view,3)==52,'all filtered rows across both pages')
        key(27)
        key(0x26)
        wait(lambda:metric(view,18)==0 and selected()=='远山行记 04','go back to previous page')
        key(0x28,shift=True)
        wait(lambda:metric(view,18)==48 and metric(view,3)==2,'select last and first across pages')
        hit(20,0,flags=8)
        wait(lambda:metric(view,3)==0 and metric(view,0)==0,'no invisible single mark on another page')
        key(0x2e)
        assert not metric(view,50) and metric(view,8)==52,'Delete must not target an invisible mark'
        hit(20,1,flags=4)
        wait(lambda:metric(view,3)==1 and selected()=='远山行记 02','Shift starts on the clicked card without an anchor')
        hit(20,0,flags=4)
        wait(lambda:metric(view,3)==2 and selected()=='远山行记 03','next Shift extends from that card')
        key(27)
        hit(20)
        key(0x26)
        wait(lambda:metric(view,18)==0 and selected()=='远山行记 04','return after deselection')
        key(0x26)
        key(0x28,shift=True)
        key(0x28,shift=True)
        wait(lambda:metric(view,18)==48 and metric(view,3)==3,'two marks on the preceding page')
        hit(20,0,flags=8)
        wait(lambda:metric(view,3)==2 and metric(view,0)==0,'only two off-page marks remain')
        hit(69)
        wait(lambda:metric(view,6) and metric(view,22),'batch destination menu without a focused card')
        hit(22)
        wait(lambda:query("select title from items where starred=1 and title like '远山行记 %' order by title")
             ==[('远山行记 04',),('远山行记 05',)],'collect only the two off-page marks')
        assert not metric(view,6)
        if metric(view,3):
            key(27)
        hit(20)
        key(0x26)
        wait(lambda:metric(view,18)==0 and selected()=='远山行记 04','return after off-page batch menu')
        print('PASS 52 copies, cross-page Shift, restart after deselection, off-page batch collection and Ctrl+A')
        hit(31,2)
        ready('kaomoji','category')
        glyph_search('kaomoji','自定义问好')
        hit(45,right=True)
        hit(22)
        wait(lambda:json.loads(recent.read_bytes()).get('kaomoji')==[face],'custom recent')
        assert board.read(13).startswith(utf16(face))
        hit(44)
        ready('kaomoji','recent')
        hit(45,right=True)
        hit(22,3)
        hit(50)
        ready('kaomoji','empty')
        wait(lambda:not json.loads(recent.read_bytes()).get('kaomoji'),'deleted recent')
        assert not prefs()['kaomoji']['groups'][-1].get('added')
        hit(44,2)
        ready('kaomoji','category')
        key(0x2e)
        key(13)
        ready('kaomoji','category')
        assert prefs()['kaomoji']['hidden']==['(^_^)']
        hit(46)
        key(0x23)
        key(13)
        key(13)
        ready('kaomoji','category')
        assert not prefs()['kaomoji']['hidden']
        assert prefs()['kaomoji']['groups'][-1]['name']=='自定义问好'
        hit(44,1,right=True)
        hit(22,3)
        hit(50)
        assert len(prefs()['kaomoji']['groups'])==12
        hit(30)
        persisted=prefs()
        print('PASS kaomoji survives restart, exact Unicode copy, recent deletion, preset restoration')
        # A screenshot owner can offer PNG, HDROP and FileNameW together.
        # Use transparent white at the edge and compare with the actual theme,
        # not a hardcoded white background or the hidden RGB of the PNG.
        search('')
        wait(lambda:metric(view,8)==59,'all history after kaomoji')
        def samples(width,lines):
            line=lines[len(lines)//2][1:]
            def sample(x):return tuple(line[x*3:x*3+3])
            bg=sample(round(7*s))
            edge=sample(width//6)
            half=sample(width*3//10)
            center=sample(width//2)
            assert edge==bg and edge!=(255,255,255),(bg,edge)
            assert center==(35,105,156),center
            assert all(abs((a+b)/2-v)<3 for a,b,v in zip(bg,center,half)),(bg,center,half)
        strip=bytes((255,255,255,0))*300+bytes((35,105,156,128))*240
        center=bytes((35,105,156,255))*360
        tail=bytes((35,105,156,128))*240+bytes((255,255,255,0))*300
        rgba=png(1440,810,(b'\0'+strip+center+tail)*810,alpha=True)
        path=work/'screenshot-pair.png'
        path.write_bytes(image) # Intentionally different dimensions from memory.
        single=struct.pack('<5I',20,0,0,0,1)+utf16(str(path))+b'\0\0'
        before=wait(committed_count,'screenshot baseline matches daily rollup')
        prior_files=query("select count(*) from formats where name='@file-paths-v1'")
        owner_seq=board.publish({15:single,'Preferred DropEffect':struct.pack('<I',1),
            'FileNameW':utf16(str(path)),'PNG':rgba})
        wait(lambda:count()==60 and latest()[2:]==(1440,810) and metric(view,17)==3,'single screenshot from PNG and file')
        wait(lambda:run_copies()==before+1,'dual-format copy counted once')
        assert query("select count(*) from formats where name='@file-paths-v1'")==prior_files
        assert board.seq()==owner_seq and board.read(15).startswith(single)
        key(0x72)
        peek=wait(lambda:window('SpaceTome.Clip.Preview'),'transparent preview')
        wait(lambda:visible(peek),'transparent preview visible')
        start=preview_bounds()
        alpha_frames,alpha_time=scroll_and_settle([6,4])
        assert alpha_frames[-1][2]>start[2] and board.seq()==owner_seq
        snapshot(peek,work,2,'clip-alpha-zoom.png',inspect=samples)
        scroll_and_settle([-100])
        assert preview_bounds()[2]<start[2]
        scroll_and_settle([1])
        assert metric(view,5)>25
        print('PASS transparent zoom, large surface and minimum reversal',len(alpha_frames),'samples in',alpha_time,'ms')
        key(27)
        key(0x72)
        wait(lambda:visible(peek) and metric(view,5)==100,'new preview at baseline')
        snapshot(peek,work,2,'clip-alpha.png',inspect=samples)
        key(27)
        snap('clip-alpha-card.png')
        seq=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=seq,'copy back screenshot')
        assert board.read('PNG').startswith(rgba)
        path.write_bytes(png(16,12,(b'\0'+b'\x22\x88\x99'*16)*12))
        board.publish({15:single})
        wait(lambda:count()==61 and latest()[2:]==(16,12),'single path screenshot')
        wait(lambda:run_copies()==before+3,'one copy for each publication')
        assert query("select count(*) from formats where name='@file-paths-v1'")==prior_files
        board.publish({15:single,'Preferred DropEffect':struct.pack('<I',2),'PNG':rgba})
        time.sleep(.45)
        assert count()==61 and run_copies()==before+3
        print('PASS transparent edges and partial alpha, one card per screenshot, raw PNG replay, cut ignored')
        # Offer the actual animation *and* a flattened browser fallback.
        # The suggested name is carried by FILEDESCRIPTORW, never page text.
        images={name:base64.b64decode(b) for name,b in
                (row.split(" ",1) for row in Path(__file__).with_name("clip_images.txt").read_text("ascii").splitlines()
                 if not row.startswith("#"))}
        original=images["animated.webp"]
        descriptor=struct.pack("<I",1)+bytes(72)+utf16("猫猫摇头.webp").ljust(520,b"\0")
        owner_seq=board.publish({"PNG":images["png"],"image/webp":original,
                                 "FileGroupDescriptorW":descriptor})
        wait(lambda:count()==62 and latest()[1]=="猫猫摇头.webp" and
             metric(view,0)==query("select id from items order by recent desc limit 1")[0][0],"native animated WebP chosen over PNG")
        info=json.loads(query("select details from attachments where item="+str(metric(view,0)))[0][0])["Image"]
        assert info["animated"] and info["format"]=="WebP" and info["name"]=="猫猫摇头.webp",info
        assert query("select count(*) from formats where item="+str(metric(view,0)))==[(2,)]
        assert not metric(view,101)
        snap("clip-animated-card.png")
        key(0x72)
        wait(lambda:visible(peek) and metric(view,101),"F3 starts animated WebP")
        colors=set()
        def sample_center(width,lines):
            x=1+3*(width//2)
            r,g,b=lines[len(lines)//2][x:x+3]
            if abs(r-b)>125: colors.add(r>b)
        for i in range(9):
            snapshot(peek,work,2,'clip-animated-preview.png',inspect=sample_center)
            if len(colors)==2: break
        assert len(colors)==2,("two decoded frames",colors,metric(view,104))
        scroll_and_settle([2])
        assert metric(view,101) and not metric(view,104)
        key(27)
        wait(lambda:not visible(peek) and not metric(view,101),"close cancels preview")
        assert board.seq()==owner_seq
        key(67,ctrl=True)
        wait(lambda:board.seq()!=owner_seq,"copy animation back")
        assert board.read("image/webp").startswith(original)
        available=_api(u,'IsClipboardFormatAvailable',w.BOOL,w.UINT)
        assert not any(available(board.fmt(f)) for f in ("PNG","image/png",8,17,15))
        before+=2
        wait(lambda:run_copies()==before+3,"one observed and one explicit copy")
        print("PASS animated preview pixels, zoom, cancel, original replay without static alternatives")
        # Create a destination and collect BOTH marked cards in one action.
        search('远山行记')
        wait(lambda:metric(view,8)==52 and metric(view,18)==0,'batch group source')
        mark(0)
        mark(1,8)
        hit(20,0,right=True)
        hit(22,4)
        key(0x23)
        snap('clip-batch-save-to.png')
        key(13)
        editor=get_child(view,503)
        wait(lambda:visible(editor),'new group from selection')
        field(503,'旅途摘录')
        hit(61,13)
        key(13,target=editor)
        def collected_travel():
            return query("""select count(distinct f.item) from favorite_labels l
                join favorite_links f on f.label=l.id join items i on i.id=f.item
                where l.name='旅途摘录' and i.starred=1 and i.title in ('远山行记 51','远山行记 50')""")==[(2,)]
        wait(collected_travel,'collect both marked cards into new group')
        wait(lambda:not visible(editor),"wait for icon and collection")
        assert styles()["badges"][str(indexed()[-1]["id"])]==dict(color=7,icon=13)
        print('PASS new group, chosen icon and batch collection from one destination menu')
        # The summary has no write actions. Only applying the cleanup draft
        # may create a setting, never clicking a former backup switch.
        send(view,0x6,0,0)
        _check(post(host,0x8001,190,0))
        panel=wait(lambda:window('SpaceTome.Launcher'),'restarted launcher')
        # ShowWindow precedes publication of the actual layout after restart.
        panel_width=wait(lambda:visible(panel) and launcher('Generation') and launcher('LogicalWidth'),
                         'restarted launcher layout ready')
        def press(x,y,width=896):
            box=w.RECT()
            _check(get_rect(panel,c.byref(box)))
            pos=round(x*box.right/width)+(round(y*box.right/width)<<16)
            _check(post(panel,0x201,1,pos))
            _check(post(panel,0x202,0,pos))
            time.sleep(.12)
        press(panel_width-46,44,panel_width)
        wait(lambda:launcher('Dashboard'),'settings from header')
        press(91,645)
        policy=Section(profile,'SpaceTome/backup.json')
        assert not policy.exists()
        snapshot(panel,work,1,'profile-backups.png','Host')
        def policy_value():
            return json.loads(policy.read_bytes())
        # Backup rows are read-only, including the former switch positions.
        for y in (188,239,290,341,392):
            press(826,y)
        assert not policy.exists()
        press(488,532)
        press(735,532)
        press(488,580)
        assert not policy.exists()
        snapshot(panel,work,2,'profile-budget.png','Host')
        press(692,627)
        assert not policy.exists()
        press(488,532)
        press(735,532)
        press(488,580)
        press(794,627)
        updated=dict(enabled=True,limit_mib=1536,amount_mib=256)
        words=dict(enabled=True,limit_mib=768,amount_mib=128)
        wait(lambda:policy.exists() and policy_value()==dict(cleanup=updated,text_cleanup=words),'save two independent budgets')
        press(811,532)
        assert policy_value()==dict(cleanup=updated,text_cleanup=words)
        press(794,627)
        off=dict(updated,enabled=False)
        wait(lambda:policy_value()==dict(cleanup=off,text_cleanup=words),'unlimited images only')
        press(792,627)
        press(692,627)
        assert policy_value()==dict(cleanup=off,text_cleanup=words)
        press(792,627)
        press(794,627)
        wait(lambda:policy_value()=={},'apply the default capacity with no per-module choices')
        # Text goes down to 2 MiB / 1 MiB, images stop at 256 MiB / 128 MiB.
        for _ in range(9):
            press(349,580)
        for _ in range(4):
            press(349,532)
        press(596,580)
        assert policy_value()=={}
        snapshot(panel,work,5,'profile-text-minimum.png','Host')
        press(794,627)
        minimum=dict(cleanup=dict(enabled=True,limit_mib=256,amount_mib=128),
                     text_cleanup=dict(enabled=True,limit_mib=2,amount_mib=1))
        wait(lambda:policy_value()==minimum,'independent image and text minimum')
        press(488,580)
        press(735,580)
        press(692,627)
        assert policy_value()==minimum
        press(792,627)
        press(794,627)
        wait(lambda:policy_value()=={},'restore default without rewriting backup choices')
        print('PASS independent minimum image 256/128 and text 2/1 MiB, cancel and restore')
        assert prefs()==persisted
        def recovery_ready(scope,version=None):
            def ready():
                assert visible(panel) and window('SpaceTome.Launcher')==panel
                assert not find('SpaceTome.Recovery',None)
                phase=launcher('RecoveryPhase')
                assert phase!=6,('backup read failed',scope,version)
                return (launcher('RecoveryScope')==scope and phase==2 and
                        (version is None or launcher('RecoveryVersion')==version))
            wait(ready,'embedded backup selection')
        press(488,532)
        assert launcher("BudgetDraft")
        press(508,108)
        recovery_ready(1)
        snapshot(panel,work,1,'recovery-wenxia.png','Host')
        backup_search=get_child(panel,701)
        def filter_backup(value):
            buf=c.create_unicode_buffer(value)
            assert send(backup_search,12,0,c.addressof(buf))
        # The shared search edit filters the backup, including its tags.
        # A key routed to that edit must disarm confirmation immediately,
        # even before the queued focus notification has been processed.
        favorites=launcher('RecoveryItems')
        filter_backup('写作')
        wait(lambda:0<launcher('RecoveryItems')<favorites,'filter favorites by tag')
        press(358,343)
        assert launcher('RecoverySelected')==1
        press(801,626)
        wait(lambda:launcher('RecoveryPhase')==3,'review one favorite')
        _check(post(panel,0x100,9,0))
        _check(post(backup_search,0x100,13,0))
        recovery_ready(1)
        assert launcher('RecoverySelected')==1 and text(backup_search)=='写作'
        assert not (work/'Recovery').exists() and window('SpaceTome.Host')==host
        press(467,157)
        recovery_ready(2,1)
        assert not text(backup_search)
        assert launcher('RecoveryVersions')==2 and launcher('RecoveryItems')==2
        assert not launcher('RecoverySelected')
        press(802,626)
        assert launcher('RecoveryPhase')==2
        press(358,343)
        assert launcher('RecoverySelected')==1
        for version_index,note_count in [(1,1),(0,2)]:
            press(342+version_index*212,247)
            recovery_ready(2,version_index+1)
            assert launcher('RecoveryItems')==note_count and not launcher('RecoverySelected')
            press(462,300)
            assert launcher('RecoverySelected')==note_count
        filter_backup('第一段预览')
        wait(lambda:launcher('RecoveryItems')==1,'search within backup body')
        assert launcher('RecoverySelected')==2
        press(460,299)
        assert launcher('RecoverySelected')==1
        _check(post(backup_search,0x100,27,0))
        wait(lambda:launcher('RecoveryItems')==2 and not text(backup_search),'esc clears filter')
        assert launcher('RecoverySelected')==1
        press(460,299)
        assert launcher('RecoverySelected')==2
        _check(post(backup_search,0x100,40,0))
        wait(lambda:launcher('RecoveryCursor')==2,'preview next note without deselecting')
        assert launcher('RecoverySelected')==2
        snapshot(panel,work,2,'recovery-notes.png','Host')
        press(801,626)
        wait(lambda:launcher('RecoveryPhase')==3,'inline review')
        snapshot(panel,work,3,'recovery-confirm.png','Host')
        assert not find('#32770','备份与恢复 · SpaceTome')
        press(801,626)
        assert launcher('RecoveryPhase')==3
        _check(post(panel,0x100,13,0))
        recovery_ready(2,1)
        assert launcher('RecoverySelected')==2
        press(801,626)
        press(625,531)
        recovery_ready(2,1)
        press(628,157)
        recovery_ready(3,1)
        assert launcher('RecoveryValid') and not launcher('RecoverySelected')
        snapshot(panel,work,4,'recovery-settings.png','Host')
        press(800,563)
        assert launcher('RecoveryPhase')==3
        _check(post(panel,0x100,27,0))
        recovery_ready(3,1)
        press(795,157)
        recovery_ready(4)
        press(509,108)
        wait(lambda:not launcher('RecoveryScope'),'back to backup rules')
        assert launcher("BudgetDraft") and policy_value()=={}
        press(693,628)
        assert not launcher('BudgetDraft') and policy_value()=={}
        assert not (work/'Recovery').exists() and window('SpaceTome.Host')==host
        print('PASS same settings panel, version, preview, search, review, cancel and original draft without restart')
        # A reveal aimed at a stale foreground must not focus the clipboard.
        _check(post(host,0x8000+322,423,0))
        press(91,685)
        press(645,182)
        snapshot(panel,work,4,'license-credits.png','Host')
        press(795,106)
        press(788,182)
        snapshot(panel,work,3,'wake-diagnostics.png','Host')
        press(795,136)
        print('PASS read-only backup summary, paired limits, unlimited, Apply and Cancel')

        # A real SpaceColor click writes a value from the host process.
        _check(post(host,0x8001,422,0))
        studio=wait(lambda:window('SpaceTome.ColorStudio'),'color studio')
        wait(lambda:visible(studio),'color studio visible')
        box=w.RECT()
        _check(get_rect(studio,c.byref(box)))
        def copy_color(x,y):
            old=board.seq()
            pos=round(x*box.right/912)|(round(y*box.bottom/584)<<16)
            _check(post(studio,0x201,1,pos))
            _check(post(studio,0x202,0,pos))
            wait(lambda:board.seq()!=old,'native color copied')
            return board.read(13).decode('utf-16-le').split('\0')[0]
        initial=count()
        # The count is pre-aggregated. No new clipboard event is needed to
        # make an otherwise pending aggregate visible.
        wait(lambda:recorded_copies(activity())==before+3,'pre-color baseline')
        def copies():
            return sum(sum(d["apps"]["调色"]["copies"]) for d in activity().values() if "调色" in d["apps"])
        source_before=copies()
        def observed_color():
            return query("SELECT source,copies FROM items WHERE recent>0 ORDER BY recent DESC LIMIT 1")
        color=copy_color(258,85)
        assert re.fullmatch('#[0-9a-fA-F]{6}',color)
        wait(lambda:count()==initial+1 and latest()[1]==color and observed_color()==[('调色',1)],
             'first native color registered with source')
        for _ in range(5):
            assert copy_color(258,85)==color
        wait(lambda:observed_color()==[('调色',6)],'all repeated color clicks')
        time.sleep(.5)
        assert count()==initial+1 and observed_color()==[('调色',6)]
        _check(post(studio,0x10,0,0))
        wait(lambda:not visible(studio),'studio closed')
        print('PASS SpaceColor copies enter history once per click')
        def reopen():
            if visible(view):
                _check(post(view,0x10,0,0))
                wait(lambda:not visible(view),'close clipboard')
            _check(post(host,0x8001,423,0))
            wait(lambda:visible(view),'reopen clipboard')
        reopen()
        hit(30)
        wait(lambda:selected()==color,'new copy first')
        wait(lambda:run_copies()==before+9 and copies()==source_before+6,'six color clicks counted once each')
        fit(960,762)
        s=metric(view,7)/10000
        hit(23)
        # Restore default font sizes before comparing the new badges.
        click(width-61,277)
        click(width-61,337)
        assert prefs()['ui_size']==16 and prefs()['reading_size']==19
        snap('clip-restore-setting.png')
        key(27)
        def count_rgb(lines, rgb):
            return sum(line[1:].count(bytes(rgb)) for line in lines)
        def swatch(w, lines):
            assert count_rgb(lines, bytes.fromhex(color[1:]))>200
        snapshot(view,work,1,'clip-native-color.png',inspect=swatch)
        hit(20,0,right=True)
        assert not metric(view,22,8),'unexpected extra action on a captured text'
        snap('clip-color-menu.png')
        hit(22,6)
        snap('clip-position-menu.png')
        assert prefs()['slot_count']==3
        hit(22,4)
        wait(lambda: prefs()['slot_count']==4 and query('SELECT i.title FROM slots s JOIN items i ON s.item=i.id WHERE s.position=4')==[(color,)],
             'add and store in position four')
        hit(51)
        wait(lambda:metric(view,8)==1 and selected()==color,'fourth position is visible')
        search(color)
        wait(lambda:selected()==color and text(get_child(view,501))==color,'search storage')
        reopen()
        wait(lambda:metric(view,8)==1 and selected()==color and text(get_child(view,501))==color,'one minute storage and search')
        search('')
        wait(lambda:metric(view,8)==1,'stored items only')
        snap('clip-slots-4.png')
        hit(23)
        hit(57)
        hit(53)
        assert prefs()['slot_count']==4,'occupied position must not be removed'
        hit(54)
        hit(56,0)
        key(ord('Q'),ctrl=True,alt=True)
        wait(lambda:prefs().get('extra_keys',{}).get('4',[{}])[0]==dict(mods=3,vk=81),'new paste binding')
        hit(56,1)
        key(ord('W'),ctrl=True,alt=True)
        wait(lambda:prefs()['extra_keys']['4'][1]==dict(mods=3,vk=87),'new store binding')
        snap('clip-slots-extra.png')
        reopen()
        wait(lambda:metric(view,56,0) and not metric(view,56,2),'resume slot settings on the second page')
        hit(52)
        assert prefs()['slot_count']==5
        hit(53)
        assert prefs()['slot_count']==4 and len(prefs()['extra_keys'])==1
        key(27)
        hit(31,2)
        ready('kaomoji','category')
        glyph_search('kaomoji','开心')
        reopen()
        ready('kaomoji','search')
        assert text(get_child(view,501))=='开心'
        hit(23)
        hit(55)
        assert not prefs()['resume']
        reopen()
        wait(lambda:metric(view,8)==initial+1 and selected()==color and not text(get_child(view,501)),'disabled resume returns to history')
        hit(23)
        hit(55)
        assert prefs()['resume']
        key(27)
        search('远山行记')
        wait(lambda:metric(view,8)==52 and selected()=='远山行记 51','filtered list')
        def scroll_drag(hwnd, axis, active, fraction):
            origin=wait(lambda:metric(view,axis),'scrollbar has a thumb')
            rect=w.RECT()
            _check(get_rect(hwnd,c.byref(rect)))
            end=(origin&65535)|(round(rect.bottom*fraction)<<16)
            send(hwnd,0x200,0,origin)
            send(hwnd,0x201,1,origin)
            assert metric(view,active), 'press captured the thumb'
            send(hwnd,0x200,1,end)
            send(hwnd,0x202,0,end)
            assert not metric(view,active), 'release ends drag'
            send(hwnd,0x2a3,0,0)
        unchanged=board.seq()
        wait(lambda:not metric(view,79),'idle history bar hidden')
        origin=metric(view,77)
        send(view,0x200,0,origin)
        assert metric(view,79)
        snap('clip-history-scrollbar.png')
        scroll_drag(view,77,86,1)
        wait(lambda:metric(view,18)==48 and selected().startswith('远山行记 0'),'thumb over last partial page')
        scroll_drag(view,77,86,0)
        wait(lambda:metric(view,18)==0 and metric(view,19)==0 and selected()=='远山行记 51','drag restores the first page')
        # A track click also works when the bar has gone idle.
        wait(lambda:not metric(view,79),'history bar hides after dragging')
        bar=w.RECT()
        _check(get_rect(view,c.byref(bar)))
        point=(metric(view,77)&65535)|((bar.bottom//2)<<16)
        send(view,0x201,1,point)
        assert metric(view,86) and metric(view,19)>0
        send(view,0x1f,0,0)
        assert not metric(view,86)
        scroll_drag(view,77,86,0)
        wait(lambda:metric(view,19)==0 and selected()=='远山行记 51','back at top after interrupted drag')
        assert board.seq()==unchanged and metric(view,3)==0
        print('PASS list auto-hide, hover, thumb capture, last partial page, track seeking and capture cancellation')
        # The drag uses the same press/capture/release path as a drop on
        # the sidebar. Inspect only ids and metadata of the isolated fixture.
        def history_ids():
            return [r[0] for r in query("select id from items where recent>0 and title like '远山行记 %' order by recent desc")]
        def invariants():
            return (board.seq(), activity(),
                    query("select id,stamp,copies,uses,last_use,starred from items order by id"),
                    query("select id,recent from items where title not like '远山行记 %' order by id"))
        saved_order=history_ids()
        assert len(saved_order)==52 and metric(view,93)==saved_order[0]
        stable=invariants()
        def begin_card_drag(action,i):
            origin=point_for(view,action,i)
            send(view,0x200,0,origin)
            send(view,0x201,1,origin)
            send(view,0x200,1,origin+1)
            assert not metric(view,95) and not metric(view,89)
        def reorder_card(action,i,j,after,expected,focus,*,capture=False):
            begin_card_drag(action,i)
            target=point_for(view,20,j)
            step=(point_for(view,20,1)>>16)-(point_for(view,20)>>16)
            y=(target>>16)+round((.75 if after else .25)*step-44*metric(view,7)/10000)
            end=(target&65535)|(y<<16)
            send(view,0x200,1,end)
            assert metric(view,95) and metric(view,89)==(2 if after else 1), (i,j,y,step,metric(view,92)>>16)
            if capture:
                snap('clip-drag-sort.png')
            send(view,0x202,0,end)
            assert not metric(view,95) and not metric(view,89) and not metric(view,90)
            wait(lambda:history_ids()==expected and metric(view,93)==expected[0] and metric(view,0)==focus,
                 ('ordered rows and focus',i,j))
            assert not metric(view,12) and invariants()==stable
        a,b,d=saved_order[:3]
        reorder_card(91,0,1,True,[b,a]+saved_order[2:],a,capture=True)
        reorder_card(36,1,0,False,saved_order,a)
        hit(20,1,flags=8)
        assert metric(view,3)==2
        reorder_card(20,0,2,True,[d,a,b]+saved_order[3:],a)
        assert metric(view,3)==2
        reorder_card(20,1,0,False,saved_order,a)
        hit(20)
        wait(lambda:not metric(view,3),'collapse after a real click')
        print('PASS title, source and multi-card reordering in both directions keeps clipboard, time, stats and hidden rows')
        def hold_bottom():
            begin_card_drag(20,0)
            end=(point_for(view,20)&65535)|(((metric(view,92)>>16)-7)<<16)
            send(view,0x200,1,end)
            assert metric(view,95) and metric(view,90)
            return end
        end=hold_bottom()
        wait(lambda:metric(view,19)>0,'drag at edge scrolls without mouse motion')
        send(view,0x1f,0,0)
        assert not metric(view,90) and not metric(view,95)
        stopped=metric(view,19)
        time.sleep(.4)
        assert metric(view,19)==stopped and history_ids()==saved_order
        scroll_drag(view,77,86,0)
        wait(lambda:metric(view,19)==0 and metric(view,93)==a,'drag cancel then seek')
        end=hold_bottom()
        wait(lambda:metric(view,18)==48 and metric(view,93) and not metric(view,90),'edge follows next page and stops at end',18)
        key(27)
        send(view,0x202,0,end)
        assert not metric(view,95) and not metric(view,90) and history_ids()==saved_order
        scroll_drag(view,77,86,0)
        wait(lambda:metric(view,18)==0 and metric(view,19)==0 and selected()=='远山行记 51','top after drag across pages')
        assert invariants()==stable
        print('PASS drag auto-scroll across pages, edge timer stops on cancellation, last row and Escape')
        # Move the first record to just before the first item of page two.
        # Removing it from page one makes the insertion land on page one.
        # A new selection on page two must not replace the lifted identity.
        begin_card_drag(20,0)
        origin=point_for(view,20)
        x=(origin&65535)+22
        y=origin>>16
        send(view,0x200,1,x|(y<<16))
        assert metric(view,95) and not metric(view,89)
        screen=w.POINT(x,y)
        _check(_api(u,"ClientToScreen",w.BOOL,w.HWND,c.POINTER(w.POINT))(view,c.byref(screen)))
        for _ in range(48):
            if metric(view,18): break
            send(view,0x20a,((-120&65535)<<16)|1,(screen.x&65535)|((screen.y&65535)<<16))
        wait(lambda:metric(view,18)==48 and metric(view,93)==saved_order[48],'drag and wheel inside history')
        assert metric(view,95)
        top=metric(view,92)&65535
        end=x|((top+round(28*metric(view,7)/10000))<<16)
        send(view,0x200,1,end)
        assert metric(view,89)==1 and not metric(view,90)
        snap('clip-drag-page.png')
        send(view,0x202,0,end)
        boundary_order=saved_order[1:48]+[a]+saved_order[48:]
        wait(lambda:history_ids()==boundary_order and metric(view,18)==0 and metric(view,0)==a,
             'follow insertion to previous page')
        def visible_origin():
            return next((i+1 for i in range(48) if metric(view,93,i)==a),0)
        i=wait(visible_origin,'moved identity is visible')-1
        begin_card_drag(20,i)
        end=x|((top+6)<<16)
        send(view,0x200,1,end)
        assert metric(view,95) and metric(view,90)
        wait(lambda:not metric(view,19) and not metric(view,90) and metric(view,89)==1,
             'auto-scroll back to first row',18)
        send(view,0x202,0,end)
        wait(lambda:metric(view,0)==a and metric(view,93)==a and history_ids()==saved_order,
             'reordered rows restored by dragging up')
        assert not metric(view,95) and not metric(view,90) and invariants()==stable
        print('PASS drag and wheel to page two, drop across page boundary, follow focus and drag back to first')
        for _ in range(8):
            key(40)
        anchor=selected(),metric(view,19)
        assert anchor[1]>0
        reopen()
        wait(lambda:(selected(),metric(view,19))==anchor and text(get_child(view,501))=='远山行记','selection and scroll position')
        # Delete every result while on page two. The empty page already
        # carries a final total. Do not requery page one or delete favorites.
        hit(20)
        key(0x23)
        key(0x28)
        wait(lambda:metric(view,18)==48 and selected()=='远山行记 03','last filtered page')
        unchanged=board.seq()
        travel_id=metric(view,0)
        def travel_meta():
            return query(f'SELECT copies,uses,stamp FROM items WHERE id={travel_id}')
        original=travel_meta()
        key(0x24,ctrl=True)
        wait(lambda:metric(view,18)==0 and metric(view,0)==travel_id and latest()[1]=='远山行记 03','Ctrl+Home from page two')
        assert travel_meta()==original and board.seq()==unchanged and metric(view,8)==52
        key(0x23)
        key(0x28)
        wait(lambda:metric(view,18)==48 and selected()=='远山行记 04','next page after manual promotion')
        print('PASS manual promotion from page two preserves clipboard, identity, filter, timestamps and counts')
        key(65,ctrl=True)
        wait(lambda:metric(view,3)==52,'select all from last page')
        key(0x2e)
        wait(lambda:metric(view,50),'confirm removal of filtered history')
        generation=metric(view,68)
        key(13)
        wait(lambda:metric(view,8)==0 and metric(view,18)==0 and not metric(view,50),'empty filtered history')
        assert not metric(view,3) and not metric(view,0)
        assert query("select count(*) from items where recent>0 and title like '远山行记 %'")==[(0,)]
        assert count()==initial+1-52 and collected_travel()
        requests=metric(view,68)-generation
        assert requests==1, ('list requests after deleting all matches',requests)
        print('PASS one refresh after clearing filtered history from page two, both favorites intact')
        hit(30)
        wait(lambda:selected()==color,'back to newest copy')
        print('PASS added independent position, bound keys, occupied protection, list, page and tool resume and opt out')
        # Synthetic low-opacity tint, low-contrast pair and literal CSS colors.
        label='海面泛起了淡淡的晨光。'
        tint=('<html><span style="background-color:rgba(0,0,0,.03);color:rgb(22,28,32)">'+label+'</span></html>\0').encode()
        board.publish({'HTML Format':tint,13:utf16(label)})
        wait(lambda: selected()==label and metric(view,13),'translucent rich text')
        def tint_pixels(w,lines):
            pixels=lines[round(74*s):round(101*s)]
            sample=tuple(pixels[0][1+round(6*s)*3:4+round(6*s)*3])
            shaded=tuple(round(v*247/255) for v in sample)
            assert min(sample)>180 and count_rgb(pixels,shaded)>1000, (sample,shaded)
            assert count_rgb(pixels,(22,28,32))>75
        key(0x72)
        peek=wait(lambda:window('SpaceTome.Clip.Preview'),'rich preview')
        wait(lambda:visible(peek),'tint preview')
        snapshot(peek,work,2,'clip-rich-tint.png',inspect=tint_pixels)
        key(27)
        old=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'copy original rich content')
        assert board.read('HTML Format').startswith(tint)
        assert board.read(13).startswith(utf16(label))
        # Both application and listener copies honor the same persistent
        # policy. Turning merging back on never removes older duplicates.
        assert prefs()['history']==dict(deduplicate=True,promote_on_copy=False)
        baseline=count()
        alpha='AAA'
        beta='BBB'
        def copies_of_alpha():
            return query("select copies from items where title='AAA' and recent>0 order by recent desc")
        board.publish({13:utf16(alpha)})
        wait(lambda:selected()==alpha and count()==baseline+1, 'first plain copy')
        board.publish({13:utf16(beta)})
        wait(lambda:selected()==beta, 'second plain copy')
        board.publish({13:utf16(alpha)})
        wait(lambda:copies_of_alpha()==[(2,)],'merge repeated copy in place')
        assert latest()[1]==beta and count()==baseline+2
        hit(23)
        hit(70)
        hit(72)
        key(27)
        hit(20,1)
        old=board.seq()
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old and latest()[1]==alpha and selected()==alpha and copies_of_alpha()==[(3,)],'re-copy from the list promotes the same record')
        hit(20,1,right=True)
        snap('clip-move-top.png')
        old=board.seq()
        hit(22,3)
        wait(lambda:latest()[1]==beta and selected()==beta,'manual promotion via context menu')
        assert old==board.seq()
        board.publish({13:utf16(alpha)})
        wait(lambda:latest()[1]==alpha and copies_of_alpha()==[(4,)] and selected()==alpha,'listener promotes the same record')
        hit(23)
        hit(70)
        hit(71)
        assert prefs()['history']==dict(deduplicate=False,promote_on_copy=True) and not metric(view,72)
        key(27)
        board.publish({13:utf16(alpha)})
        wait(lambda:copies_of_alpha()==[(1,),(4,)] and metric(view,8)==baseline+3,'keep another occurrence')
        hit(20)
        key(67,ctrl=True)
        wait(lambda:copies_of_alpha()==[(1,),(1,),(4,)] and metric(view,8)==baseline+4,'separate occurrence on list copy')
        hit(23)
        hit(70)
        hit(71)
        key(27)
        board.publish({13:utf16(alpha)})
        wait(lambda:copies_of_alpha()==[(2,),(1,),(4,)],'merge only the latest occurrence')
        for tag in ('b','i','b'):
            html=f'<html><{tag}>AAA</{tag}></html>\0'.encode()
            board.publish({13:utf16(alpha),'HTML Format':html})
            if tag=='i':
                wait(lambda:count()==baseline+6,'matching plain text with italic style')
            else:
                wait(lambda:count()>=baseline+5,'matching plain text with bold style')
        wait(lambda:copies_of_alpha()==[(2,),(1,),(2,),(1,),(4,)],'same HTML merges and different formatting stays separate')
        assert count()==baseline+6
        print('PASS exact content and format identity, copy promotion, stable mode, opt out and re-enable')
        markdown=('# 旅行清单\r\n- 阅读 [海边手册](https://example.org/guide(a))\r\n---\r\n'
                  '- [x] 整理 **相片**\r\n- 打开 `readme.md`\r\n'
                  '> 周末去海边。\r\n\r\n地点 | 时间\r\n--- | ---\r\n海滨 | 周六\r\n'
                  '```text\r\n**照原样保留**\r\n---\r\n[代码](保留)\r\n```\r\n\r\n'
                  +''.join(f'第{i}段 · '+('路过老船厂，记下当天的潮汐。'*3)+'\r\n' for i in range(80)))
        raw=utf16(markdown)
        old=board.publish({13:raw})
        wait(lambda:selected()==markdown.replace('\r\n','\n'),'long Markdown source')
        assert metric(view,84)
        snap('clip-markdown-card.png')
        key(0x72)
        peek=wait(lambda:window('SpaceTome.Clip.Preview'),'Markdown preview')
        wait(lambda:visible(peek) and metric(view,74) and metric(view,75) and metric(view,76),'rendered Markdown headings and code')
        assert metric(view,81)==1 and metric(view,82)==1, 'no rule or link parsing inside code'
        snapshot(peek,work,2,'clip-markdown-preview.png')
        preview_wheel(view,1,switch=True)
        wait(lambda:metric(view,9) and not metric(view,75) and not metric(view,76),'raw Markdown')
        snapshot(peek,work,2,'clip-markdown-source.png')
        preview_wheel(view,-1,switch=True)
        assert metric(view,75) and not metric(view,9)
        send(view,0x2a3,0,0)
        assert visible(peek), 'manual preview can be reached with the mouse'
        scroll_drag(peek,78,87,.48)
        anchor=metric(view,4),metric(view,83)
        assert 12<anchor[0]<metric(view,85) and anchor[1]>15 and metric(view,80)
        snapshot(peek,work,2,'clip-markdown-reading.png')
        key(18,alt=True,repeat=True)
        wait(lambda:metric(view,9) and metric(view,83)==anchor[1],'single Alt keeps reading paragraph')
        key(18,alt=True)
        assert not metric(view,9) and metric(view,4)==anchor[0], 'exact round trip'
        key(18,alt=True,ctrl=True)
        assert not metric(view,9) and metric(view,4)==anchor[0], 'Ctrl+Alt is not a tap'
        preview_wheel(view,1,switch=True,alt_first=True)
        assert metric(view,9) and metric(view,83)==anchor[1]
        preview_wheel(view,-1,switch=True)
        assert not metric(view,9) and metric(view,4)==anchor[0]
        preview_wheel(view,-1)
        assert metric(view,4)==anchor[0]+3
        scroll_drag(peek,78,87,1)
        assert metric(view,4)==metric(view,85)>0
        key(18,alt=True)
        assert metric(view,4)==metric(view,85)>0
        wait(lambda:not metric(view,80),'preview bar auto-hides')
        key(27)
        assert board.seq()==old and board.read(13).startswith(raw)
        key(67,ctrl=True)
        wait(lambda:board.seq()!=old,'copy Markdown source')
        assert board.read(13).startswith(raw)
        print('PASS Markdown styles, raw text switch, long character count and exact source copy')
        palette='#178C79  #ABC  #C6503944  #0000  #FFF'
        board.publish({13:utf16(palette)})
        wait(lambda:selected()==palette,'multiple colors')
        def palette_pixels(w,lines):
            for rgb in [(23,140,121),(170,187,204)]:
                assert count_rgb(lines,rgb)>200, rgb
        snapshot(view,work,1,'clip-colors.png',inspect=palette_pixels)
        key(0x72)
        wait(lambda:visible(peek),'swatches preview')
        snapshot(peek,work,2,'clip-color-preview.png',inspect=palette_pixels)
        key(27)
        assert board.read(13).startswith(utf16(palette))
        print('PASS literal swatches in cards and preview, 3 percent tint and exact HTML replay')
        _check(post(host,0x8001,108,0))
        assert main.wait(10)==0
        host=None
        # Only change synthetic timestamps, between the shutdown and restart.
        # Keep ordering, formats and statistics unchanged.
        from datetime import datetime, timedelta
        assert db.resolve().is_relative_to(work.resolve()) and db.is_file()
        with closing(sqlite3.connect(db.as_uri()+"?mode=rw",uri=True)) as seed_times:
            sample=datetime.now().replace(hour=22,minute=5,second=55,microsecond=0)
            for row in (1,2):
                stamp=int((sample-timedelta(days=row)).timestamp()*1000)
                changed=seed_times.execute("UPDATE items SET stamp=? WHERE id=(SELECT id FROM items WHERE recent>0 ORDER BY recent DESC LIMIT 1 OFFSET ?)",(stamp,row)).rowcount
                assert changed==1
            seed_times.commit()
        main=Child(work/'SpaceTome.exe')
        host=wait(lambda:window('SpaceTome.Host'),'restart with expanded positions')
        wait(lambda:(profile/'Runtime/activity.json').exists(),'storage service up')
        _check(post(host,0x8001,423,0))
        view=wait(lambda:window('SpaceTome.Clip'),'restart view')
        wait(lambda:selected()==palette,'restart opens latest history')
        snap('clip-times.png')
        hit(51)
        wait(lambda:selected()==color and metric(view,8)==1,'stored value survives restart')
        assert prefs()['slot_count']==4 and prefs()['extra_keys']['4'][1]['vk']==87
        assert query("pragma user_version")==[(3,)] and query('pragma quick_check')==[('ok',)]
        print('PASS fourth slot and its independent key pair survive a restart')
        # Use both the native context operation and the editor's Ctrl+C path.
        # Only inspect process roles and known synthetic text in this private station.
        _check(post(view,0x10,0,0))
        wait(lambda:not visible(view),'hide before notes copy')
        _check(post(host,0x8001,55,0))
        quick=wait(lambda:window('SpaceTome.Picker'),'quick picker')
        wait(lambda:visible(quick),'quick picker opens')
        _check(post(quick,0x100,9,0))
        _check(post(quick,0x201,1,0))
        wait(lambda:latest()[1]=='236A8E' and observed_color()==[('取色',1)],'independent quick picker origin')
        child=_api(u,'FindWindowExW',w.HWND,w.HWND,w.HWND,w.LPCWSTR,w.LPCWSTR)
        def open_note():
            _check(post(host,0x8001,40,0))
            paper=wait(lambda:find('SpaceNotes.Window',None),'synthetic notes editor')
            editor=wait(lambda:child(paper,0,'RICHEDIT50W',None),'notes RichEdit')
            wait(lambda:visible(editor) and send(editor,14,0,0)>=6,'synthetic note body')
            pid=w.DWORD()
            get_pid(paper,c.byref(pid))
            assert pid.value and pid.value!=main.pid
            return paper,editor,pid.value
        def close_note(paper):
            _check(post(paper,0x10,0,0))
            wait(lambda:not find('SpaceNotes.Window',None),'exit synthetic notes')
            time.sleep(.85)
        def note_sources():
            return query("SELECT source,copies FROM items WHERE recent>0 AND title IN ('隔离','合成','正文') ORDER BY recent DESC")
        paper,editor,paper_pid=open_note()
        time.sleep(.25)
        for i,word in enumerate(['隔离','合成']):
            send(editor,0xb1,i*2,i*2+2)
            old=board.seq()
            if i:post_key(editor,67,ctrl=True)
            else:send(editor,0x301,0,0)
            wait(lambda:board.seq()!=old,'native notes copy published')
            publisher=w.DWORD()
            get_pid(board.owner(),c.byref(publisher))
            assert publisher.value==paper_pid
            assert board.read(13).startswith(utf16(word))
            wait(lambda:latest()[1]==word,'notes copy visible while editor is open')
            assert note_sources()==[('SpaceNotes',1)]*(i+1)
        close_note(paper)
        assert note_sources()==[('SpaceNotes',1)]*2
        assert board.read(13).startswith(utf16('合成'))
        for i,delay in enumerate([0,.025,.4,0],1):
            paper,editor,_=open_note()
            send(editor,0xb1,4,6)
            send(editor,0x301,0,0)
            if delay:time.sleep(delay)
            close_note(paper)
            assert latest()[1]=='正文' and note_sources()==[('SpaceNotes',i),('SpaceNotes',1),('SpaceNotes',1)], (i,note_sources())
        assert board.read(13).startswith(utf16('正文'))
        assert query("SELECT COUNT(*) FROM formats f JOIN items i ON f.item=i.id WHERE i.title='正文' AND f.name='Rich Text Format'")==[(1,)]
        print('PASS quick picker origin and real RichEdit menu, Ctrl+C, repeated copies, normal and immediate shutdown')
        _check(post(host,0x8001,423,0))
        wait(lambda:visible(view),'clip after notes')
        hit(30)
        most_recent=latest()[1]
        wait(lambda:selected()==most_recent,'latest synthetic note after close')
        snap('clip-notes.png')
        hit(36)
        wait(lambda:metric(view,12) and metric(view,8)==3 and selected()=='正文','notes filter uses the publisher key')
        snap('clip-notes-filter.png')
        hit(39)
        wait(lambda:not metric(view,12) and selected()=='正文','clear notes source')
        for alias in ('便笺','SpaceNotes'):
            search(alias)
            wait(lambda:metric(view,8)==3 and selected()=='正文','search for '+alias)
        search('')
        wait(lambda:metric(view,8)>3 and selected()=='正文','return from notes search')
        # Shell dispatch is stubbed only at the OS boundary on this private
        # station. Exercise actual local path checks against disposable fixtures.
        directory = work / '合成资料 空格.1'
        directory.mkdir()
        single = directory / '单项.txt'
        single.write_text('synthetic', 'utf8')
        def file_set(*paths):
            data = struct.pack('<5I', 20,0,0,0,1) + b''.join(utf16(str(v)) for v in paths) + b'\0\0'
            return {15:data, 'Preferred DropEffect':struct.pack('<I',1)}
        for value, offer in [
            (str(directory), file_set(directory)),
            (str(single), file_set(single)),
            (f'"{directory}"', {13:utf16(f'"{directory}"')}),
            (str(single), {13:utf16(str(single))}),
        ]:
            seq = board.publish(offer)
            wait(lambda: selected()==value, 'standalone path')
            hover_open()
            before_open = usage()
            if value == str(directory):
                snap('clip-open-folder.png')
            hit(110)
            return_to_history(value)
            assert board.seq()==seq and usage()==before_open
        assert single.read_text('utf8')=='synthetic'
        seq = board.publish(file_set(directory,single))
        wait(lambda: selected()==str(directory)+'\n'+str(single), 'mixed file list')
        send(view,0x200,0,point_for(view,20))
        assert not metric(view,110)
        hit(20, right=True)
        assert metric(view,6) and not metric(view,111)
        key(27)
        gone = directory / '已移走的目录'
        seq = board.publish({13:utf16(str(gone))})
        wait(lambda: selected()==str(gone), 'missing path')
        hover_open()
        hit(110)
        def path_warning():
            tip = window('SpaceTome.Notice')
            return tip and visible(tip) and '路径已失效' in text(tip)
        wait(path_warning, 'missing directory uses the common notice')
        assert visible(view) and not metric(view,112) and board.seq()==seq and not gone.exists()
        print('PASS direct local folder, file parent, quoted path, multi-path suppression and missing-path notice')
        board.publish({13:utf16('后续外部复制')})
        wait(lambda:latest()[1]=='后续外部复制' and observed_color()==[('python',1)],'subsequent unrelated owner')
        most_recent=latest()[1]
        hit(23)
        click(368,126)
        wait(lambda:not prefs()['recording'],'pause before direct color copy')
        _check(post(view,0x10,0,0))
        wait(lambda:not visible(view),'hide before paused copy')
        _check(post(host,0x8001,422,0))
        studio=wait(lambda:window('SpaceTome.ColorStudio'),'second color studio')
        wait(lambda:visible(studio),'second color studio visible')
        _check(get_rect(studio,c.byref(box)))
        paused_color=copy_color(258,85)
        assert paused_color.upper()=='#236A8E'
        time.sleep(.6)
        assert latest()[1]==most_recent and query("SELECT copies FROM items WHERE source='调色' AND title='"+color+"'")==[(6,)]
        _check(post(studio,0x10,0,0))
        print('PASS direct color copy still writes clipboard but is not recorded when paused')
        _check(post(host,0x8001,423,0))
        wait(lambda:visible(view) and metric(view,106),"resume preferences after paused copy")
        hit(106)
        wait(lambda:metric(view,103) and metric(view,107),"storage overview after restart")
        hit(107)
        panel=wait(lambda:window('SpaceTome.Launcher'),'launcher after storage shortcut')
        wait(lambda:visible(panel) and launcher('DataSettings'),'open data and backup from clipboard')
        snapshot(panel,work,1,'clip-manage-storage.png','Host')
        print('PASS direct clipboard link to the shared backup and quota settings')
    finally:
        if host and main.poll() is None:
            post(host,0x8001,108,0)
        if main.wait(6) is None:
            main.kill()
            main.wait(3)
            raise AssertionError("synthetic host did not exit")
    assert main.poll()==0
    assert not (profile/"Config").exists()
    print("PASS SpaceClip station")


if __name__ == '__main__':
    if not __debug__ or editions.EDITION!='Desktop':
        raise RuntimeError('Desktop build and assertions required')
    if len(sys.argv)>1:
        exercise()
    else:
        work=ARTIFACTS/('pairs-clip-'+uuid.uuid4().hex)
        work.mkdir()
        runner=worker(clip=True)
        prepare(work)
        from devices import op
        op(work/'Profile','init-host')
        try:
            _launch(sys.executable,['-B',str(Path(__file__).resolve()),str(work), runner],timeout=420)
        finally:
            log=work/'result.log'
            if log.is_file():
                print(log.read_text('utf8'), flush=True)
        assert 'PASS SpaceClip station' in log.read_text('utf8')
