"""Exercise the actual daily editor and host on daily_station's isolated desktop."""
import msvcrt

from desktop import (c, w, u, _api, _check, send, post, get_child, visible, text, find,
                     time, sys, Path, ARTIFACTS)


def read_snapshot(path, encoding):
    # A plain Python reader denies FILE_SHARE_DELETE. While polling after a
    # click it can make the editor's ReplaceFileW fail with ERROR_SHARING_VIOLATION.
    kernel = c.WinDLL("kernel32", use_last_error=True)
    create = _api(kernel, "CreateFileW", w.HANDLE, w.LPCWSTR, w.DWORD, w.DWORD,
                  c.c_void_p, w.DWORD, w.DWORD, w.HANDLE)
    def shared(name, flags):
        handle = create(name, 0x80000000, 7, None, 3, 0, None)  # READ, share R/W/D, OPEN_EXISTING
        if handle == w.HANDLE(-1).value:
            raise c.WinError(c.get_last_error())
        try:
            return msvcrt.open_osfhandle(handle, flags)
        except OSError:
            _api(kernel, "CloseHandle", w.BOOL, w.HANDLE)(handle)
            raise
    with open(path, encoding=encoding, opener=shared) as reader:
        return reader.read()


def check_placement(path, command, window, wait):
    assert path.resolve().is_relative_to(ARTIFACTS) and not path.exists()
    create = _api(u, "CreateWindowExW", w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD,
                  c.c_int, c.c_int, c.c_int, c.c_int, w.HWND, w.HMENU, w.HINSTANCE, c.c_void_p)
    destroy = _api(u, "DestroyWindow", w.BOOL, w.HWND)
    move = _api(u, "MoveWindow", w.BOOL, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.BOOL)
    show = _api(u, "ShowWindow", w.BOOL, w.HWND, c.c_int)
    rect = _api(u, "GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
    peek = _api(u, "PeekMessageW", w.BOOL, c.POINTER(w.MSG), w.HWND, w.UINT, w.UINT, w.UINT)
    dispatch = _api(u, "DispatchMessageW", w.LPARAM, c.POINTER(w.MSG))
    work = w.RECT()
    _check(_api(u, "SystemParametersInfoW", w.BOOL, w.UINT, w.UINT, c.c_void_p, w.UINT)(
        0x30, 0, c.byref(work), 0))
    start = work.left+60, work.top+60, 280, 170
    goal = work.right-400, work.top, 400, work.bottom-work.top
    def pump(seconds):
        msg = w.MSG()
        end = time.monotonic()+seconds
        while time.monotonic() < end:
            while peek(c.byref(msg), 0, 0, 0, 1):
                dispatch(c.byref(msg))
            time.sleep(.012)
    def bounds(h):
        r = w.RECT()
        _check(rect(h, c.byref(r)))
        return r.left, r.top, r.right-r.left, r.bottom-r.top
    def spawn(cls="Static"):
        return _check(create(0, cls, "SpaceLayout fixture", 0x90000000, *start, 0, 0, 0, None))
    def hexstr(v):
        return str(v).encode("utf-8").hex()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(f"""[App]
Version=1
Count=1
Last=A
[Profile1]
ID=A
Name=4142
Front=
Screen=
Count=1
[Profile1Window1]
ID=W
Path={hexstr(Path(sys.executable).resolve())}
Exe={hexstr(Path(sys.executable).name)}
Class={hexstr("Static")}
Title=41
X={start[0]}
Y={start[1]}
W=280
H=170
""",encoding="utf-16")
    client = _api(u,"GetClientRect",w.BOOL,w.HWND,c.POINTER(w.RECT))
    dpi = _api(u,"GetDpiForWindow",w.UINT,w.HWND)
    def click(h, num):
        # Only the dedicated, noninteractive station's window receives messages.
        r=w.RECT()
        _check(client(h,c.byref(r)))
        d=min(max(96,dpi(h)),max(48,r.right*96//648),max(48,r.bottom*96//507))
        width,height=(r.right*96+d//2)//d,(r.bottom*96+d//2)//d
        side,margin=(218,24) if width>=1000 else (185,24) if width>780 else (164,15)
        left,right=side+margin,width-margin
        wide=right-left
        compact=height<770
        top=109 if compact else 127
        end=top+(max(100,height-465) if compact else min(height-570,wide*2//5))
        bar=40 if compact else 52
        body=end+bar
        remaining=height-body
        dense=remaining<300
        row=body+(87 if remaining<315 else 113)
        edge=body+(114 if dense else 145)
        action=height-(23 if dense else 41)
        step=(wide-36-173)//4 if wide<670 else 72
        x,y={301:(right-55,(top+53)//2),302:(right-(84 if wide<670 else 106),edge),
             304:(left+186,end+bar//2),305:(right-63,height-37),123:(left+75,row),
             201:(left+36,action),202:(left+72,end+bar//2),
             1:(right-42,action),2:(right-120,action),
             **{210+j:(left+(36 if wide<670 else 77)+step*j+step//2,edge) for j in range(4)}}[num]
        point=(int(y*d/96)<<16)|int(x*d/96)
        _check(post(h,0x203 if num==123 else 0x201,1,point))
        _check(post(h,0x202,0,point))
    def adjust():
        command(41)
        layout=wait(lambda:window("SpaceLayout.Window"),"layout editor")
        wait(lambda:visible(layout),"layout visible")
        # Obsolete hotkey messages must leave the layout editor open.
        for fn in (8,9,10,12):
            _check(post(layout,0x0312,fn,((111+fn)<<16)|3))
        click(layout,123)
        wait(lambda:visible(get_child(layout,220)),"inline size editor")
        assert not find("SpaceLayout.Dialog",None)
        return layout,layout
    def finish(layout,dlg,save):
        click(layout,1 if save else 2)
        wait(lambda:not visible(get_child(layout,220)),"layout save/cancel")
        if save:
            # Replacement can briefly lock or remove the file during either save.
            def scheme():
                try:
                    data=read_snapshot(path, "utf-16")
                except (FileNotFoundError, PermissionError):
                    return None
                return next((v for v in ("Auto=0","Auto=1") if v in data),None)
            before=wait(scheme,"read saved scheme")
            click(layout,202)
            wait(lambda:scheme()==("Auto=0" if before=="Auto=1" else "Auto=1"),"scheme switch")
        command(41)
        wait(lambda:not window("SpaceLayout.Window"),"layout exit")
        pump(.18)
    def edit(layout,dlg):
        assert not get_child(dlg,202)
        buf=c.create_unicode_buffer("400")
        assert send(get_child(dlg,220),0xc,0,c.addressof(buf))
        for i in [211,212,213]:
            click(dlg,i)
        wait(lambda:text(get_child(dlg,222))==str(goal[0]) and
             text(get_child(dlg,221))==str(goal[3]),"aligned size")
    fixture=spawn()
    try:
        pump(.8)
        assert bounds(fixture)==start
        layout,dlg=adjust()
        edit(layout,dlg)
        click(dlg,201)
        pump(.8)
        assert bounds(fixture)==goal,(bounds(fixture),goal,"inline editor")
        finish(layout,dlg,False)
        assert bounds(fixture)==start, "trial rollback"
        layout,dlg=adjust()
        edit(layout,dlg)
        finish(layout,dlg,True)
        assert "Auto=1" in path.read_text("utf-16")
        assert bounds(fixture)==start
    finally:
        destroy(fixture)
    fixture=spawn()
    other=spawn("Button")
    try:
        pump(.95)
        assert bounds(fixture)==goal,("auto placement",bounds(fixture),goal)
        assert bounds(other)==start
        _check(move(fixture,*start,True))
        show(fixture,0)
        show(fixture,4)
        pump(.85)
        assert bounds(fixture)==start, "duplicate SHOW changed user position"
    finally:
        destroy(fixture)
        destroy(other)
    layout,dlg=adjust()
    assert "Auto=1" in path.read_text("utf-16")
    finish(layout,dlg,True)
    assert "Auto=0" in path.read_text("utf-16")
    fixture=spawn()
    try:
        pump(.85)
        assert bounds(fixture)==start, "disabled rule still active"
    finally:
        destroy(fixture)
    print("PASS visible edges, trial rollback, hot enable, new window only, class filter and hot disable")
    result=path.parents[2]/"Runtime/layout-result"
    def has_setting(field, expected=True):
        try:
            return (field in read_snapshot(path, "utf-16")) == expected
        except (FileNotFoundError, PermissionError):
            return False  # ReplaceFileW has not released the saved file yet.
    def outcome():
        try:
            return read_snapshot(result, "utf-8")
        except (FileNotFoundError, PermissionError):
            return ""
    def panel():
        command(41)
        h=wait(lambda:window("SpaceLayout.Window"),"layout editor")
        wait(lambda:visible(h),"layout visible")
        return h
    def close_editor():
        command(41)
        wait(lambda:not window("SpaceLayout.Window"),"layout exit")
    # No executable outside this private station is started. If matching breaks,
    # the synthetic Python target has an explicit, harmless exit command.
    data=path.read_text("utf-16") + "Args="+hexstr("-B -c pass")+"\n"
    path.write_text(data,"utf-16")
    def launch(h):
        click(h,301)
        pump(.2)
        # Fixture recorded by a prior panel can have an empty screen signature.
        if not screen:
            click(h,305)
        pump(.85)
    screen=next(v for v in data.splitlines() if v.startswith("Screen="))[7:]
    fixture=spawn()
    try:
        h=panel()
        click(h,304)
        pump(.15)
        click(h,305)
        wait(lambda:has_setting("Login=1"),"enable login")
        click(h,304)
        wait(lambda:has_setting("Login=1",False),"disable login")
        launch(h)
        assert bounds(fixture)==goal,("launch",outcome(),bounds(fixture))
        close_editor()
        _check(move(fixture,*start,True))
        pump(2.6)
        assert bounds(fixture)==goal,("late correction",outcome())
        h=panel()
        click(h,123)
        wait(lambda:visible(get_child(h,224)),"startup args")
        assert text(get_child(h,224))=="-B -c pass"
        click(h,302)
        click(h,1)
        wait(lambda:has_setting("Show=min"),"minimize mode")
        launch(h)
        close_editor()
        pump(.6)
        assert _api(u,"IsIconic",w.BOOL,w.HWND)(fixture),outcome()
        assert "待还原" in outcome(),outcome()
        show(fixture,9)
        _check(move(fixture,*start,True))
        pump(1.5)
        assert bounds(fixture)==goal,("restore",outcome(),bounds(fixture))
        second=spawn()
        try:
            h=panel()
            launch(h)
            assert "多个候选" in outcome() and bounds(second)==start,outcome()
            close_editor()
        finally:
            destroy(second)
    finally:
        destroy(fixture)
    print("PASS launch, login switch, arguments, delayed correction, first restore, ambiguous skip")
    # Start a missing application in this station and wait for the final readback.
    helper=path.parents[2]/"Runtime"/"layout child.py"
    helper.write_text("""import ctypes as c, ctypes.wintypes as w, time
u=c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
u.CreateWindowExW.restype=w.HWND
h=w.HWND(u.CreateWindowExW(0,'Static','Layout launch child',0x90000000,10,10,240,100,0,0,0,None))
m=w.MSG()
end=time.monotonic()+26
while time.monotonic()<end and u.IsWindow(h):
    while u.PeekMessageW(c.byref(m),0,0,0,1):
        u.DispatchMessageW(c.byref(m))
    time.sleep(.01)
""","utf-8")
    args=hexstr(f'-B "{helper}"')
    path.write_text(data.replace(hexstr("-B -c pass"),args),"utf-16")
    h=panel()
    launch(h)
    launched=wait(lambda:find("Static","Layout launch child"),"launch missing app")
    try:
        close_editor()
        wait(lambda:"已精确归位" in outcome(),"exact final readback",16)
        assert bounds(launched)==goal,(bounds(launched),goal)
    finally:
        post(launched,0x10,0,0)
        wait(lambda:not find("Static","Layout launch child"),"child exit")
    print("PASS missing executable launched once with quoted arguments and final geometry verified")
