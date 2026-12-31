"""Stage the whole product in an invisible station, with its own profile and locks.
The worker never sends system input. Only the verified synthetic child may be stopped.
"""
import argparse, hashlib, subprocess
from desktop import *
from pairs_station import _launch, _api, _check, editions
sys.path.insert(0,str(ROOT/'scripts/migration'))
sys.path.insert(0,str(ROOT/'tests/SpaceData'))
import convert_profile
import server
from contextlib import closing
import sqlite3
import urllib.parse
import urllib.request

MODULE=Path("Modules")
PROFILE=Path("Profile")
EXES={"SpaceData.exe":"SpaceData/SpaceData.exe",
      "SpaceNotes.exe":"SpaceNotes/SpaceNotes.exe","SpaceLayout.exe":"SpaceLayout/SpaceLayout.exe",
      "e_sqlite3.dll":"SpaceData/e_sqlite3.dll"}
EXES["SpaceMonitor.exe"]="SpaceMonitor/SpaceMonitor.exe"
CHECK=Path("Config/SpaceLayout/SpaceLayout.ini")

class ThreadEntry(c.Structure):
    _fields_=[("size",w.DWORD),("usage",w.DWORD),("tid",w.DWORD),("owner",w.DWORD),
              ("base",w.LONG),("delta",w.LONG),("flags",w.DWORD)]

def input_workers(kernel,proc,inspect_thread=None):
    # Toolhelp lists IDs system-wide. Open only our private child’s threads
    # for limited queries, then recheck the owner before reading any name.
    assert proc.poll() is None
    snapshot=_api(kernel,"CreateToolhelp32Snapshot",w.HANDLE,w.DWORD,w.DWORD)
    first=_api(kernel,"Thread32First",w.BOOL,w.HANDLE,c.POINTER(ThreadEntry))
    advance=_api(kernel,"Thread32Next",w.BOOL,w.HANDLE,c.POINTER(ThreadEntry))
    open_thread=_api(kernel,"OpenThread",w.HANDLE,w.DWORD,w.BOOL,w.DWORD)
    owner=_api(kernel,"GetProcessIdOfThread",w.DWORD,w.HANDLE)
    describe=_api(kernel,"GetThreadDescription",c.c_long,w.HANDLE,c.POINTER(w.LPWSTR))
    free=_api(kernel,"LocalFree",w.LPVOID,w.LPVOID)
    close=_api(kernel,"CloseHandle",w.BOOL,w.HANDLE)
    snap=snapshot(0x4,0)  # TH32CS_SNAPTHREAD
    if snap==c.c_void_p(-1).value: raise c.WinError(c.get_last_error())
    try:
        entry=ThreadEntry(c.sizeof(ThreadEntry))
        names=[]
        _check(first(snap,c.byref(entry)))
        while True:
            if entry.owner==proc.pid:
                handle=open_thread(0x0800,False,entry.tid)  # THREAD_QUERY_LIMITED_INFORMATION
                if not handle and c.get_last_error()==87: return None  # exited, retry snapshot
                _check(handle)
                try:
                    if _check(owner(handle))!=proc.pid: return None
                    name=w.LPWSTR()
                    hr=describe(handle,c.byref(name))
                    if hr<0: raise c.WinError(hr)
                    try:
                        names.append(name.value)
                        if inspect_thread: inspect_thread(name.value, handle)
                    finally: free(name)
                finally: close(handle)
            entry.size=c.sizeof(entry)
            if not advance(snap,c.byref(entry)):
                if c.get_last_error()!=18: raise c.WinError(c.get_last_error())  # ERROR_NO_MORE_FILES
                break
        assert names and proc.poll() is None
        return names.count("shortcut-dispatch"),names.count("statistics-checkpoint")
    finally: close(snap)

def stage_programs(work, release=None):
    editions.verify(["SpaceTome.exe"]+[name for name in EXES if name.endswith(".exe")],
                    release or editions.BIN, release/"web" if release else editions.WEB)
    program=work/MODULE
    program.mkdir(parents=True)
    host=(release or editions.BIN)/"SpaceTome.exe"
    shutil.copyfile(host,work/"SpaceTome.exe")
    assert host.resolve()==host and hashlib.sha256(host.read_bytes()).hexdigest()==convert_profile.digest(work/"SpaceTome.exe")
    for name in EXES:
        path=(release or editions.BIN)/name
        if not release and name.endswith(".dll"):
            path=ROOT/"vendor/sqlite"/name
        (program/EXES[name]).parent.mkdir(exist_ok=True)
        shutil.copyfile(path,program/EXES[name])
        # Cargo may hard-link its target and deps installations. Only the
        # detached copies are executable under the installed-mode policy.
        assert path.resolve()==path and hashlib.sha256(path.read_bytes()).hexdigest()==convert_profile.digest(program/EXES[name])
    if "SpaceMonitor.exe" in EXES:
        for layout in editions.components(release or editions.BIN):
            shutil.copyfile(layout,program/"SpaceMonitor"/layout.name)
    shutil.copytree(release/"web" if release else editions.WEB,program/"Jilu")


def prepare(work, release=None, snapshot=None):
    stage_programs(work, release)
    program=work/MODULE
    profile=work/PROFILE
    if snapshot:
        report=convert_profile.stage(snapshot, profile)
        print("migrated",report,flush=True)
        assert report["docs"] and report["activity_days"]
    else:
        with server.server(profile): pass
        from monitor import legacy,run_maintenance
        from datetime import date
        legacy(profile,date.today())
        run_maintenance(profile,"--import-monitor")
        (profile/"Sources").rename(work/"synthetic-import")
        (profile/convert_profile.MARKER).write_bytes(convert_profile.STAMP)
        folder=profile/"Config/SpaceKeys"
        folder.mkdir(parents=True,exist_ok=True)
        (folder/"modes.json").write_text('{"third":false,"word":true}')
        note=profile/"Data/SpaceNotes/main.md"
        note.parent.mkdir(parents=True,exist_ok=True)
        note.write_text("隔离合成正文",encoding="utf-8")
    assert not (profile/"Config/SpaceData/Sources.json").exists()
    assert not (profile/"Sources").exists()
    assert not list((profile/"Data/SpaceInput/Pending").glob("*"))
    subprocess.run([program/"SpaceData/SpaceData.exe","--daily","--verify"],cwd=program/"SpaceData",timeout=15,check=True)
    (work/"prepared").write_text("daily-private")
    return profile

def exercise():
    work=begin("daily")
    assert (work/"prepared").read_text()=="daily-private"
    program=work/MODULE
    profile=work/PROFILE
    assert profile.resolve()==profile and program.resolve()==program
    endpoint=profile/"Runtime/activity.json"
    ident=hashlib.sha256(str(profile).upper().encode()).hexdigest().upper()[:16]
    pipe=r'\\.\pipe\SpaceTome.Flush.v1.'+ident
    initial=json.loads((profile/convert_profile.SESSION).read_text("utf-8")) if (profile/convert_profile.SESSION).exists() else None
    layout=convert_profile.digest(profile/CHECK) if (profile/CHECK).exists() else None
    notes={n:convert_profile.digest(n) for n in (profile/"Data/SpaceNotes").rglob("*.md")}
    settings=convert_profile.digest(profile/"Config/SpaceKeys/modes.json")
    _api(u,"SetThreadDpiAwarenessContext",w.HANDLE,w.HANDLE)(-4)
    prop=_api(u,"GetPropW",w.HANDLE,w.HWND,w.LPCWSTR)
    kernel=c.WinDLL("kernel32",use_last_error=True)
    os.environ["PATH"]=str(Path(os.environ["SystemRoot"])/"System32")
    openproc=_api(kernel,"OpenProcess",w.HANDLE,w.DWORD,w.BOOL,w.DWORD)
    image=_api(kernel,"QueryFullProcessImageNameW",w.BOOL,w.HANDLE,w.DWORD,w.LPWSTR,c.POINTER(w.DWORD))
    terminate=_api(kernel,"TerminateProcess",w.BOOL,w.HANDLE,w.DWORD)
    close=_api(kernel,"CloseHandle",w.BOOL,w.HANDLE)
    join=_api(kernel,"WaitForSingleObject",w.DWORD,w.HANDLE,w.DWORD)
    def verify(pid,exe,stop=False):
        h=_check(openproc(0x101000 | int(stop),False,pid))
        try:
            buf=c.create_unicode_buffer(32768)
            n=w.DWORD(len(buf))
            _check(image(h,0,buf,c.byref(n)))
            assert Path(buf.value)==program/EXES[exe]
            if stop:
                assert exe=="SpaceData.exe" and program.is_relative_to(ARTIFACTS)
                _check(terminate(h,124))
                assert join(h,3000)==0
        finally:close(h)
    def browser(page="迹录"):
        # Only the private desktop can be enumerated here. Check the image and
        # Chrome's isolated user directory before closing our synthetic window.
        local=profile.with_name("TrialBrowser")/"Local State"
        if not local.is_file():return False
        title=_api(u,"GetWindowTextW",c.c_int,w.HWND,w.LPWSTR,c.c_int)
        h=0
        while (h:=child(0,h,"Chrome_WidgetWin_1",None)):
            buf=c.create_unicode_buffer(256)
            if visible(h) and title(h,buf,len(buf)) and "迹录" in buf.value and page in buf.value:
                pid=w.DWORD()
                get_pid(h,c.byref(pid))
                proc=_check(openproc(0x101000,False,pid.value))
                try:
                    name=c.create_unicode_buffer(32768)
                    n=w.DWORD(len(name))
                    _check(image(proc,0,name,c.byref(n)))
                    assert Path(name.value).name.lower()=="chrome.exe"
                finally:close(proc)
                return h
        return False
    def window(name):
        h=find(name,None)
        if h:
            pid=w.DWORD()
            get_pid(h,c.byref(pid))
            if name in ("SpaceTome.Host","SpaceTome.Help"):
                assert pid.value==p.pid
            else:
                verify(pid.value,"SpaceNotes.exe" if name=="SpaceNotes.Window" else "SpaceLayout.exe")
        return h
    def wait(fn,label,seconds=6):
        until=time.monotonic()+seconds
        while time.monotonic()<until:
            if (val:=fn()):return val
            time.sleep(.04)
        dialog=find("#32770",None)
        raise RuntimeError(label,p.poll(),bool(dialog),text(child(dialog,0,"Static",None))[:60] if dialog and not initial else "-")
    def command(code):
        _check(post(host,0x8001,code,0))
    def check_workers(control,recording):
        expected=(int(control or recording),int(recording))
        # Confirm two successive snapshots. A restart can briefly show zero
        # workers, and a closed flush pipe alone does not imply thread exit.
        samples=[]
        def stable():
            samples.append(input_workers(kernel,p))
            return samples[-2:]==[expected,expected]
        wait(stable,("dispatch/checkpoint threads",expected,samples))
    def state(prev=None):
        try:
            info=json.loads(endpoint.read_text())
            if prev==info["pid"]:return False
            verify(info["pid"],"SpaceData.exe")
            url=urllib.parse.urlsplit(info["url"])
            assert url.hostname=="127.0.0.1" and url.scheme=="http" and url.port
            client=server.Client(info["url"])
            health=client.get("/health")
            assert health["engine"]=="rust" and health["pid"]==info["pid"] and health["profile"]==info["profile"]==ident
            return client,info["pid"]
        except (OSError,ValueError): return False
    def flush():
        # Only SpaceData can request a durable checkpoint from the recorder.
        try:return client.get("/api/activity/checkpoint",{})["confirmed"] is True
        except OSError:return False
    def absent():
        try:
            with open(pipe,"r+b",buffering=0) as f:f.write(b"\x00")
        except FileNotFoundError:return True
        except OSError:pass
        return False
    def toggle():
        command(3)
        h=wait(lambda:window("SpaceTome.Help") if visible(window("SpaceTome.Help")) else False,"F1")
        command(3)
        wait(lambda:not visible(h),"F1 close")
    def check_companion_event():
        # A real hidden top-level window on this private station. No script
        # runs and no keys are sent. This also covers the legacy check with no global hook.
        class Class(c.Structure):
            _fields_ = [('style', w.UINT), ('proc', c.c_void_p),
                        ('class_extra', c.c_int), ('window_extra', c.c_int),
                        ('instance', w.HANDLE), ('icon', w.HANDLE), ('cursor', w.HANDLE),
                        ('brush', w.HANDLE), ('menu', w.LPCWSTR), ('name', w.LPCWSTR)]
        wc = Class()
        wc.name = 'AutoHotkey'
        wc.proc = c.cast(u.DefWindowProcW, c.c_void_p)
        wc.instance = _api(c.windll.kernel32, 'GetModuleHandleW', w.HANDLE, w.LPCWSTR)(None)
        register = _api(u, 'RegisterClassW', w.WORD, c.POINTER(Class))
        create = _api(u, 'CreateWindowExW', w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD,
                      c.c_int, c.c_int, c.c_int, c.c_int, w.HWND, w.HANDLE, w.HANDLE, c.c_void_p)
        _check(register(c.byref(wc)))
        try:
            h = _check(create(0, wc.name, r'C:\Test\SpaceHotkeys.ahk - AutoHotkey', 0,
                              0, 0, 0, 0, None, None, wc.instance, None))
            try:
                assert not visible(h)
                wait(lambda:prop(host,"SpaceTome.KeyControl.Paused") and flush(),
                     "hidden shortcut conflict", 4)
            finally:
                _check(_api(u,'DestroyWindow',w.BOOL,w.HWND)(h))
        finally:
            _check(_api(u,'UnregisterClassW',w.BOOL,w.LPCWSTR,w.HANDLE)(wc.name,wc.instance))
        command(103)
        wait(lambda:not prop(host,"SpaceTome.KeyControl.Paused") and flush(),"resume after conflict")
        print("PASS hidden legacy shortcut window detected on bounded maintenance")
    def check_menu(paused,recording_paused=False,activate=False):
        # Tray callback -> native popup while the resident window is hidden.
        _check(post(host,0x8002,1,0x208))  # middle button up
        popup=wait(lambda:find("#32768",None),"tray popup",3)
        owner=w.DWORD()
        _check(get_pid(popup,c.byref(owner)))
        assert owner.value==p.pid
        try:
            menu=wait(lambda:send(popup,0x01e1,0,0),"track popup")
            get_text=_api(u,"GetMenuStringW",c.c_int,w.HMENU,w.UINT,w.LPWSTR,c.c_int,w.UINT)
            count=_api(u,"GetMenuItemCount",c.c_int,w.HMENU)
            item=_api(u,"GetMenuItemID",w.UINT,w.HMENU,c.c_int)
            state=_api(u,"GetMenuState",w.UINT,w.HMENU,w.UINT,w.UINT)
            bounds=_api(u,"GetMenuItemRect",w.BOOL,w.HWND,w.HMENU,w.UINT,c.POINTER(w.RECT))
            assert [item(menu,i) for i in range(count(menu))]==[103,119,104,108]
            assert not state(menu,119,0)&3
            labels=[(103,"恢复键控" if paused else "暂停键控"),
                    (119,("恢复键迹记录" if recording_paused else "暂停键迹记录"))]
            if state(menu,103,0)&0x100:  # MFT_OWNERDRAW
                rows=[w.RECT() for _ in range(4)]
                for i,r in enumerate(rows):
                    _check(bounds(None,menu,i,c.byref(r)))
                assert rows[0].bottom-rows[0].top>=35
                assert rows[2].bottom-rows[2].top>rows[0].bottom-rows[0].top
                print("PASS native four-row menu, keyboard and recorder states",paused,recording_paused)
            for code,label in labels+[(104,"重载快捷键和设置"),(108,"退出 SpaceTome")]:
                buf=c.create_unicode_buffer(96)
                assert get_text(menu,code,buf,len(buf),0)>0 and label in buf.value,(code,buf.value)
            if activate:
                # Let the isolated native menu dispatch the actual first command.
                _check(post(popup,0x100,0x28,0x1500001))  # Down
                wait(lambda:state(menu,103,0)&0x80,"shortcut row highlighted")
                _check(post(popup,0x100,13,0x1c0001))  # Enter
                wait(lambda:not find("#32768",None),"invoke first row")
                print("PASS native tray menu Down and Enter",paused)
        finally:
            if find("#32768",None):
                _check(post(host,0x1f,0,0))
                wait(lambda:not find("#32768",None),"dismiss popup")
    def publish():
        folder=profile/"Data/SpaceInput/Pending"
        folder.mkdir(parents=True,exist_ok=True)
        target=folder/(batch["session"]+"-0000000000000001.json")
        pending=target.with_suffix(".stage")
        pending.write_bytes(json.dumps(batch).encode())
        pending.rename(target)
        return target
    def count():
        with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
            return db.execute("select count(*) from input_batches").fetchone()[0]
    if not initial:
        os.environ["SPACE_TEST_MONITOR"]="synthetic"
    p=Child(work/"SpaceTome.exe")
    private_browser=None
    host=0
    try:
        host=wait(lambda:window("SpaceTome.Host"),"daily host")
        wait(lambda:prop(host,"SpaceTome.Desktop.Enabled"),"enabled")
        client,pid=wait(state,"activity startup",10)
        assert not visible(host) and not list(work.rglob("Trial"))
        wait(flush,"input flush")
        check_workers(True,True)
        if ps:=os.getenv("SPACE_TEST_PWSH"):
            exe=Path(ps)
            assert exe.is_absolute() and exe.name.lower()=="pwsh.exe"
            verify_ps=subprocess.run([exe,"-NoProfile","-NonInteractive","-File",ROOT/"tests/verify_daily.ps1",
                                      work,str(p.pid)],stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                                     stderr=subprocess.STDOUT,timeout=35,creationflags=subprocess.CREATE_NO_WINDOW)
            print(verify_ps.stdout.decode("utf-8","replace"),flush=True)
            verify_ps.check_returncode()
        assert b"html" in client.get("/",raw=True)
        if not initial:
            main=wait(lambda:find("SpaceTome.Launcher",None),"shared panel")
            assert not find("SpaceTome.TrayPanel",None)
            panel=wait(lambda:child(main,0,"SpaceTome.SettingsPage",None),"embedded controls")
            def press(hwnd,x,y,width):
                box=w.RECT()
                _check(get_rect(hwnd,c.byref(box)))
                pos=round(x*box.right/width)+(round(y*box.right/width)<<16)
                _check(post(hwnd,0x201,1,pos))
                _check(post(hwnd,0x202,0,pos))
            def overview(x,y):
                press(main,x,y,828)
            def back():
                press(main,35,37,896)
            def status():
                overview(87,610)
            assert not visible(panel)
            space_sound=wait(lambda:find("SpaceSound.Panel",None),"space_sound popup")
            assert not visible(space_sound)
            for event in (0x205,0x7b):
                _check(post(host,0x8002,1,event))
            wait(lambda:visible(space_sound),"right click opens space_sound")
            assert not visible(panel) and not find("#32768",None)
            _check(post(space_sound,0x6,0,0))  # WM_ACTIVATE / WA_INACTIVE
            wait(lambda:not visible(space_sound),"space_sound blur")
            time.sleep(.25)
            for event in (0x205,0x7b):
                _check(post(host,0x8002,1,event))
            wait(lambda:visible(space_sound),"right click reopens after blur")
            _check(post(space_sound,0x100,27,0))
            wait(lambda:not visible(space_sound),"space_sound Esc")
            print("PASS right click opens only the space_sound, duplicate callback, blur, quick reopen and Esc")
            def tray_click():
                for event in (0x201,0x202,0x203,0x202):
                    _check(post(host,0x8002,1,event))
            tray_click()
            wait(lambda:visible(main),"tray release opens panel")
            time.sleep(.18)
            assert visible(main) and not visible(panel) and not visible(window("SpaceTome.Help"))
            r=w.RECT()
            def tap(x,y):
                press(panel,x,y,396)
            overview(697,523)
            wait(lambda:visible(window("SpaceTome.Help")) and not visible(main),"panel F1")
            command(3)
            wait(lambda:not visible(window("SpaceTome.Help")),"F1 close")
            subprocess.run([work/"SpaceTome.exe","--daily"],
                           cwd=work,check=True,timeout=6)
            wait(lambda:visible(main),"repeat start opens panel")
            for name in ("collapse","dismiss"):
                _check(post(main,0x100,27,0))
                _check(post(main,0x101,27,0))
            wait(lambda:not visible(main),"panel Esc")
            assert not visible(window("SpaceTome.Help"))
            command(190)
            wait(lambda:visible(main),"settings panel")
            status()
            def value(key):
                return prop(main,"SpaceTome.Fixture."+key) or 0
            def dashboard():
                return visible(main) and not visible(panel) and value("Dashboard")
            def monitor():
                press(main,84,411,896)
                wait(lambda:visible(panel) and "显示项目" in text(panel),"embedded monitor")
            wait(dashboard,"status opens dashboard")
            press(main,793,190,896)
            wait(lambda:"键鼠统计已保存" in text(find("SpaceTome.Notice",None)),"dashboard save receipt")
            press(main,82,371,896)
            press(main,610,238,896)
            wait(lambda:"键鼠统计已保存" in text(find("SpaceTome.Notice",None)),"manual save receipt")
            assert visible(main) and not visible(panel)
            print("PASS manual save via input page with receipt")
            monitor()
            wait(lambda:value("Readout")==1 and value("ReadoutStatus"),"session display status")
            def readout_status(expected):
                result=subprocess.run([work/"SpaceTome.exe","--readout-status"],cwd=work,
                        stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                        timeout=8,creationflags=subprocess.CREATE_NO_WINDOW,check=True)
                report=json.loads(result.stdout)
                assert set(report)=={"hidden","mode","spacing","contrast"}, sorted(report)
                assert report["hidden"] is expected and report["mode"] in {
                    "Starting","NoBar","Measuring","NoRoom","WindowUnavailable",
                    "Fullscreen","Visible","Rotating"
                }, report
                assert window("SpaceTome.Host")==host and visible(panel) and visible(main)
                assert value("Readout")==1+int(expected)
            readout_status(False)
            press(main,780,170,896)
            wait(lambda:value("Readout")==2,"hide taskbar readings")
            readout_status(True)
            back()
            wait(lambda:visible(main) and not visible(panel),"leave monitor")
            status()
            wait(dashboard,"reopen dashboard")
            monitor()
            wait(lambda:value("Readout")==2,"re-read session display status")
            assert client.get("/api/activity/monitor?since=1")["status"]["running"]
            press(main,780,170,896)
            wait(lambda:value("Readout")==1,"restore taskbar readings")
            readout_status(False)
            print("PASS read-only monitor diagnostics and unchanged host, page and visibility")
            print("PASS taskbar visibility roundtrip independent of sampling")
            press(main,80,140,896)
            wait(dashboard,"return to dashboard")
            press(main,790,240,896)
            wait(lambda:visible(main) and not dashboard(),"switch from dashboard to key control")
            press(main,790,188,896)
            wait(lambda:prop(host,"SpaceTome.KeyControl.Paused") and flush(),"pause control, keep recording")
            assert visible(main) and not dashboard()
            press(main,790,188,896)
            wait(lambda:not prop(host,"SpaceTome.KeyControl.Paused") and flush(),"resume from panel")
            back()
            wait(lambda:visible(main) and not visible(panel) and value("View") in (2,3,4),"back from dashboard")
            status()
            wait(dashboard,"reopen shortcut controls")
            _check(post(main,0x10,0,0))
            wait(lambda:not visible(main) and not visible(panel),"dismiss shortcut controls")
            command(190)
            wait(lambda:visible(main) and not visible(panel),"reopen on home")
            print("PASS in-panel quick controls, immediate pause/resume and reset on dismiss")
            options=profile/"Config/SpaceKeys/panel.json"
            def typography():
                command(117)
                wait(lambda:visible(main) and value("Appearance")==1 and not visible(panel),"appearance overview")
                press(main,617,646,896)
                wait(lambda:value("Appearance")==2 and visible(panel) and "面板外观" in text(panel),"typography opened in place")
            def leave_appearance():
                wait(lambda:visible(main) and value("Appearance")==1 and not visible(panel),"save returns to appearance")
                back()
                wait(lambda:not visible(main),"close external appearance")
            typography()
            wait(lambda:value("Zoom")==100,"new scale baseline")
            tap(248,462)
            wait(lambda:value("Zoom")==95,"preview zoom")
            tap(191,534)
            wait(lambda:value("Zoom")==100,"undo preview zoom")
            tap(342,271)
            # Preserve an appearance draft across explicit SpaceMonitor destinations.
            _check(post(main,0x10,0,0))
            wait(lambda:not visible(panel),"dismiss appearance")
            command(116)
            wait(lambda:visible(panel) and "显示项目" in text(panel),"appearance to monitor")
            _check(post(main,0x10,0,0))
            wait(lambda:not visible(panel),"dismiss monitor")
            command(120)
            wait(lambda:visible(panel) and "机况提醒" in text(panel),"monitor to alerts")
            tap(88,461)
            wait(lambda:"测试通知已发送" in text(panel),"host acknowledged SpaceMonitor alert")
            wait(lambda:"机况测试通知" in text(find("SpaceTome.Notice",None)),"SpaceTome notification fallback")
            tap(195,82)
            tap(293,453)
            wait(lambda:"流量 CSV 已导出" in text(panel),"host CSV export")
            exported,=(profile/"Data/SpaceData/Exports").glob("*.csv")
            lines=exported.read_text("utf-8-sig").splitlines()
            assert lines[0]=="日期,上传字节,下载字节,合计字节" and len(lines)>1000
            with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
                assert lines[1:]==[f"{d},{up},{down},{up+down}" for d,up,down in db.execute(
                    "select day, up, down from monitor_days where up is not null order by day")]
            print("PASS host received SpaceMonitor test notification and exported full daily CSV",len(lines)-1)
            _check(post(panel,0x100,27,0))
            wait(lambda:not visible(main),"exit monitor")
            typography()
            assert visible(panel) and not options.exists()
            # Save without repeating the increase. This proves the draft survived.
            tap(318,534)
            wait(options.is_file,"style persisted")
            saved=json.loads(options.read_text("utf8"))
            assert saved["body"]==21 and saved["zoom"]==130 and saved["zoom_base"]==130
            leave_appearance()
            typography()
            tap(70,534)  # Restore default style in the preview only.
            tap(191,534)  # Undo must restore the last saved style, including non-default values.
            tap(318,534)
            leave_appearance()
            assert json.loads(options.read_text("utf8"))==saved
            print("PASS separate reset-to-default and undo for appearance drafts")
            wait(lambda:client.get("/api/activity/monitor?since=1")["status"]["running"],"synthetic SpaceMonitor")
            def field():
                return child(panel,0,"Edit",None)
            def enter(value):
                edit=wait(lambda:field() if visible(field()) else None,"visible native input")
                buf=c.create_unicode_buffer(value)
                _check(send(edit,12,0,c.addressof(buf)))
                wait(lambda:field()==edit and read_field()==value,"draft in the same native input")
            def read_field():
                edit=field()
                if not edit:return None
                buf=c.create_unicode_buffer(64)
                send(edit,13,len(buf),c.addressof(buf))
                return buf.value
            def monitor_page(title, stage, expected=None):
                # Posted pointer messages are not a completion barrier. Wait for
                # the new route and its visible native control (or its removal).
                observed=[]
                def arrived():
                    edit=field()
                    state=(bool(visible(main)), bool(visible(panel)), text(panel),
                           bool(edit), bool(visible(edit)), read_field() if edit else None)
                    if not observed or observed[-1]!=state:
                        observed.append(state)
                    shown, page, caption, exists, active, actual=state
                    if not (shown and page and title in caption):
                        return False
                    if expected is None:
                        return not exists
                    return active and actual==expected
                try:
                    wait(arrived,stage)
                except RuntimeError as exc:
                    raise RuntimeError(stage, "expected",title,expected,
                                       "main, page, title, edit, visible, value",observed[-10:]) from exc
            command(116)
            def read_size():
                with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
                    return json.loads(db.execute("select value from monitor_meta where key='settings'").fetchone()[0])["size"]
            assert read_size()==12
            monitor_page("显示项目","editor read acknowledged")
            for x,y in [(260,253),(65,295),(250,295),(65,337)]:
                tap(x,y)
            command(120)
            monitor_page("机况提醒","switch with eight entries")
            tap(55,226)
            tap(92,83)
            tap(343,183)
            tap(317,535)
            wait(lambda:read_size()==13,"in-panel SpaceMonitor save")
            with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
                edited=json.loads(db.execute("select value from monitor_meta where key='settings'").fetchone()[0])
            assert edited["order"]==[0,1,2,3,5,6,7,8] and edited["enabled"][2]
            assert edited["auto_space"] and edited["place"]==0
            print("PASS appearance draft, explicit monitor and alert routes, eight items and thresholds")
            assert not find("SpaceMonitor.Readings.Settings",None)
            wait(lambda:not visible(main),"save from external shortcut closes panel")
            command(116)
            monitor_page("显示项目","tray opens same editor")
            def route(alarms):
                command(120 if alarms else 116)
                title="机况提醒" if alarms else "显示项目"
                monitor_page(title,"park input on "+title)
            def move_item(x,y,tx,ty):
                _check(get_rect(panel,c.byref(r)))
                def point(a,b):
                    return round(a*r.right/396)+(round(b*r.bottom/568)<<16)
                _check(post(panel,0x201,1,point(x,y)))
                _check(post(panel,0x200,1,point(tx,ty)))
                _check(post(panel,0x202,0,point(tx,ty)))
            # A cancelled drag and an inline edit must not open a detail view.
            move_item(60,170,50,460)
            tap(145,170)
            monitor_page("显示项目","cancelled drag kept first item",edited["labels"][0])
            enter("丢弃")
            original_field=field()
            _check(post(main,0x10,0,0))
            wait(lambda:not visible(main) and not visible(panel),"dismiss nested monitor field")
            _check(post(main,0x312,1,0x200004))
            wait(lambda:visible(main) and visible(panel) and field()==original_field
                 and read_field()=="丢弃","reopen uncommitted native field")
            print("PASS resumed native editor with the same uncommitted field")
            tap(52,533)
            wait(lambda:not field(),"reset closes tag in place")
            move_item(60,170,260,210)
            tap(330,210)
            monitor_page("显示项目","dragged item follows pointer",edited["labels"][0])
            enter("发")
            tap(318,534)
            wait(lambda:not visible(main),"save while inline label active")
            with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
                dragged=json.loads(db.execute("select value from monitor_meta where key='settings'").fetchone()[0])
            assert dragged["order"]==[1,2,3,0,5,6,7,8] and dragged["labels"][0]=="发"
            command(116)
            monitor_page("显示项目","reopen ordered items")
            tap(330,210)
            monitor_page("显示项目","saved inline tag","发")
            enter(edited["labels"][0])
            route(True)
            tap(58,83)
            monitor_page("显示项目","items after leaving alerts")
            tap(365,210)
            tap(318,534)
            wait(lambda:not visible(main),"remove after inline tag")
            command(116)
            monitor_page("显示项目","reopen after removal")
            tap(260,295)
            for confirm in [False,True]:
                phase = "confirm" if confirm else "cancel"
                tap(304,83)
                monitor_page("机况提醒",phase+" / show alerts before editing")
                tap(253,226)
                monitor_page("机况提醒",phase+" / open third threshold",str(edited["threshold"][2]))
                enter("87")
                route(False)
                tap(318,534)
                monitor_page("机况提醒",phase+" / recover parked threshold","87")
                tap(290 if confirm else 60,307)
                monitor_page("机况提醒",phase+" / close threshold")
                if not confirm:
                    tap(55,83)
                    monitor_page("显示项目","cancel / return to items")
                print("PASS threshold editor",phase,"open, park, restore, close")
            tap(318,534)
            wait(lambda:not visible(main),"save after completing threshold")
            with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
                saved=json.loads(db.execute("select value from monitor_meta where key='settings'").fetchone()[0])
            assert saved["order"]==edited["order"][1:]+[0] and saved["labels"]==edited["labels"]
            assert saved["threshold"][2]==87
            print("PASS inline tag, reset, drag, cancel drag, save, remove, re-add and parked threshold")
            command(116)
            monitor_page("显示项目","reopen for layout cancellation")
            tap(92,83)
            tap(343,183)
            back()
            wait(lambda:not visible(main),"back from editor without save")
            assert read_size()==13
            command(116)
            wait(lambda:visible(panel) and "显示项目" in text(panel),"parked taskbar draft")
            tap(52,533)
            back()
            wait(lambda:not visible(main),"discard the parked draft")
            print("PASS in-panel typography and SpaceMonitor persistence through SpaceData")
            command(116)
            wait(lambda:visible(panel) and "显示项目" in text(panel),"monitor quick access")
            for enabled in [False, True]:
                tap(195,82)
                wait(lambda:"网络设置" in text(panel),"application recording settings")
                tap(265,83)
                wait(lambda:"应用流量" in text(panel),"application settings tab")
                tap(340,142)
                tap(195,82)
                wait(lambda:"网络设置" in text(panel),"network link updates")
                if not enabled:
                    time.sleep(3.0)  # Background link refresh must keep the unsaved toggle.
                tap(318,534)
                wait(lambda:not visible(main),"save application recording setting")
                with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
                    config=json.loads(db.execute("select value from monitor_meta where key='settings'").fetchone()[0])
                assert config["app_network"] is enabled and config["size"]==13
                command(116)
                wait(lambda:visible(panel) and "显示项目" in text(panel),"reopen after application recording save")
            print("PASS application recording pause, live link refresh preserves draft, resume")
            for enabled in [False, True]:
                tap(352,83)
                wait(lambda:"硬件采集" in text(panel),"hardware history")
                for y in [170,261,352]:
                    tap(342,y)
                tap(304,83)
                wait(lambda:"机况提醒" in text(panel),"alerts independent of history")
                tap(318,534)
                wait(lambda:not visible(main),"save sensor history")
                with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
                    hardware=json.loads(db.execute("select value from monitor_meta where key='settings'").fetchone()[0])
                assert hardware["sensor_history"]==[enabled]*3
                assert hardware["enabled"]==config["enabled"] and hardware["order"]==config["order"]
                command(116)
                wait(lambda:visible(panel) and "显示项目" in text(panel),"reopen after hardware history save")
            print("PASS hardware history off and on, thresholds and taskbar items unchanged")
            for x,y in [(270,421),(80,463),(270,463)]:
                tap(x,y)
            tap(318,534)
            wait(lambda:not visible(main),"save today's readouts")
            with closing(sqlite3.connect((profile/convert_profile.MAIN).as_uri()+"?mode=ro",uri=True)) as db:
                current=json.loads(db.execute("select value from monitor_meta where key='settings'").fetchone()[0])
            assert current["order"]==saved["order"]+[13,14,15] and current["labels"][13:]==["键","字","综"]
            command(116)
            wait(lambda:"显示项目" in text(panel),"reopen activity readouts")
            tap(143,379)
            wait(lambda:read_field()=="综","activity label")
            back()
            wait(lambda:not field() and "显示项目" in text(panel),"cancel inline activity label")
            print("PASS select, persist and reopen three taskbar activity readings")
            press(main,741,429,896)
            network=wait(lambda:find("SpaceMonitor.Network",None),"app network window")
            wait(lambda:visible(network) and "今日 1 项" in text(network),"application snapshot through authenticated pipe")
            _check(post(network,0x100,27,0))
            wait(lambda:not visible(network),"Esc from application network")
            print("PASS native app network, synthetic live pipe, Esc")
            readout=wait(lambda:find("SpaceMonitor.Readings",None),"synthetic taskbar readout")
            def reading_click(right=False, release=35):
                _check(post(readout,0x204 if right else 0x201,2 if right else 1,35+(48<<16)))
                _check(post(readout,0x205 if right else 0x202,0,release+(48<<16)))
            reading_click(release=112)
            time.sleep(.25)
            assert not visible(network),"drag outside opened application network"
            reading_click()
            wait(lambda:visible(network) and "今日 1 项" in text(network),"readout opens application network")
            reading_click()
            wait(lambda:not visible(network),"readout hides application network")
            reading_click(right=True)
            wait(lambda:visible(panel) and "显示项目" in text(panel),"readout right click opens settings")
            back()
            wait(lambda:not visible(main) and not visible(network),"back after direct readout settings closes")
            assert not find("SpaceTome.TrayPanel",None)
            print("PASS readout left toggle, drag cancellation, right settings over verified pipe")
            # This station has one synthetic app with totals but no live speed.
            pins=profile/"Config/SpaceKeys/network-pins.json"
            def network_click(x,y):
                _check(get_rect(network,c.byref(r)))
                pos=round(x*r.right/396)+(round(y*r.bottom/568)<<16)
                _check(post(network,0x201,1,pos))
                _check(post(network,0x202,0,pos))
            reading_click()
            wait(lambda:visible(network) and "今日 1 项" in text(network),"open network before pin")
            network_click(192,186)
            network_click(340,232)
            wait(lambda:"总计 1 项" in text(network),"read history via local service and merge live day")
            network_click(53,232)
            network_click(91,322)
            wait(lambda:pins.exists() and len(json.loads(pins.read_text()))==1,"save app pin")
            info_pin=json.loads(pins.read_text())[0]
            assert set(info_pin)=={"id","name","relay"} and info_pin["id"]=="1122334455667788"
            reading_click()
            wait(lambda:not visible(network),"close after pin")
            reading_click()
            wait(lambda:visible(network) and "今日 1 项" in text(network),"reload pins in real time")
            network_click(90,262)
            network_click(283,22)
            wait(lambda:not visible(network) and visible(main) and visible(panel) and "应用流量" in text(panel),"gear opens application settings directly")
            tap(196,330)
            opts=profile/"Config/SpaceKeys/network-view.json"
            wait(lambda:opts.exists() and json.loads(opts.read_text())["refresh_ms"]==5000,"save popup interval")
            assert json.loads(pins.read_text())==[info_pin]
            back()
            wait(lambda:visible(network) and not visible(main),"back restores live network view")
            network_click(158,262)
            wait(lambda:json.loads(pins.read_text())==[],"unpin idle application from live list")
            network_click(192,186)
            network_click(340,232)
            wait(lambda:"总计 1 项" in text(network),"history before opening settings")
            network_click(283,22)
            wait(lambda:not visible(network) and visible(panel) and "应用流量" in text(panel),"history opens unified settings")
            tap(195,82)
            wait(lambda:"网络设置" in text(panel),"switch to network tab")
            _check(post(panel,0x100,27,0))
            wait(lambda:not visible(main) and visible(network) and "总计 1 项" in text(network),"Esc returns to exact period")
            assert not find("SpaceTome.TrayPanel",None)
            network_click(283,22)
            wait(lambda:not visible(network) and visible(panel) and "应用流量" in text(panel),"network opens application settings again")
            press(main,857,38,896)
            wait(lambda:not visible(main) and not visible(network),"close dismisses both views")
            print("PASS application settings Back, Esc and close honor original source")
            print("PASS historical traffic, refresh preference, row protection and popup settings")
            print("PASS persist app pin from daily view, reopen idle app in live view, unpin")
            command(119)
            wait(absent,"SpaceInput pause")
            check_workers(True,False)
            check_menu(False,True)
            command(119)
            wait(flush,"SpaceInput resume")
            print("PASS SpaceInput pause and resume without disabling shortcuts")
            print("PASS daily single/double tray click, F1 tool, repeat launch, Esc")
        toggle()
        print("PASS installed mode, private desktop hooks, separate service, actual flush pipe, F1")
        check_menu(False,activate=True)
        wait(lambda:prop(host,"SpaceTome.KeyControl.Paused") and flush(),"control off, recorder on")
        check_workers(False,True)
        command(119)
        wait(lambda:prop(host,"SpaceTome.Recorder.Paused") and absent(),"both paused")
        check_workers(False,False)
        check_menu(True,True)
        command(119)
        wait(lambda:not prop(host,"SpaceTome.Recorder.Paused") and flush(),"recorder on, control still off")
        assert prop(host,"SpaceTome.KeyControl.Paused")
        check_workers(False,True)
        print("PASS independent key control and recording, all four states")
        check_menu(True)
        toggle()
        check_menu(True,activate=True)
        wait(lambda:not prop(host,"SpaceTome.KeyControl.Paused") and flush(),"enable")
        check_workers(True,True)
        print("PASS input dispatch and statistics worker lifetimes across pause and resume")
        print("PASS tray popup from hidden resident, disable and restore")
        command(104)
        popup=wait(lambda:find("SpaceTome.Notice",None),"popup window")
        wait(lambda:visible(popup) and "重载" in text(popup),"reload notice")
        command(114)
        wait(lambda:visible(popup) and "重载" in text(popup) and "统计已保存" in text(popup),"stacked tray notices")
        assert not visible(host) and send(popup,0x84,0,0)==-1
        print("PASS hidden resident, reload and save stacked without shell notifications")
        wait(flush,"reload")
        for flag in [1,2]:
            _check(post(host,0x8006,flag,1))
            wait(absent,"suspend")
            assert not visible(popup) and not text(popup)
            _check(post(host,0x8006,flag,0))
            wait(flush,"resume")
        print("PASS disable, enable, reload, simulated lock and power suspend")
        check_companion_event()
        if not initial:
            assert not profile.with_name("TrialBrowser").exists()
            private = profile.with_name("TrialBrowser")
            exe = next(Path(os.environ[base])/"Google/Chrome/Application/chrome.exe"
                       for base in ("ProgramFiles","ProgramFiles(x86)","LOCALAPPDATA")
                       if (Path(os.environ[base])/"Google/Chrome/Application/chrome.exe").is_file())
            args = [exe, f"--user-data-dir={private}", "--no-first-run", "--no-default-browser-check",
                    "--disable-background-networking", "--disable-sync", "--disable-background-mode"]
            # Only this synthetic browser advertises a local test port.
            private_browser = subprocess.Popen([*args, "--remote-debugging-port=0", "about:blank"])
            port_file = private/"DevToolsActivePort"
            wait(lambda:port_file.exists() and port_file.stat().st_size, "private Chrome port")
            port = int(port_file.read_text().splitlines()[0])
            http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
            def pages():
                with http.open(f"http://127.0.0.1:{port}/json/list", timeout=2) as r:
                    return [t for t in json.load(r) if t["type"]=="page" and t["url"].startswith(client.url+"/")]
            command(42)
            command(42)
            chrome=wait(browser,"F6 browser",15)
            wait(lambda:browser("活动总览"),"initial overview")
            original, = pages()
            command(115)
            monitor_window=wait(lambda:browser("机况"),"monitor dashboard in private Chrome",15)
            assert monitor_window == chrome
            assert [t["id"] for t in pages()] == [original["id"]], [t["title"] for t in pages()]
            subprocess.Popen([*args, "--new-tab", "about:blank"])
            wait(lambda:not browser(), "other tab active")
            _api(u,"ShowWindowAsync",w.BOOL,w.HWND,c.c_int)(chrome,6)
            iconic = _api(u,"IsIconic",w.BOOL,w.HWND)
            wait(lambda:iconic(chrome), "minimized browser")
            subprocess.Popen([*args, "--new-window", "about:blank"])
            def other_window():
                h=0
                while (h:=child(0,h,"Chrome_WidgetWin_1",None)):
                    if h!=chrome and visible(h) and "Google Chrome" in text(h):
                        return h
            other=wait(other_window,"second browser window")
            command(42)
            wait(lambda:browser("机况")==chrome and not iconic(chrome), "restore background monitor tab",10)
            _check(post(other,0x10,0,0))
            command(118)
            wait(lambda:browser("键迹")==chrome, "keyboard tab")
            command(122)
            wait(lambda:any(t["url"].endswith("#monitor-apps") for t in pages()),"application history route")
            assert [t["id"] for t in pages()] == [original["id"]], [t["title"] for t in pages()]
            # The clipboard footer and the launcher's search result must
            # land on the same real tab, including with recording disabled.
            from clip_station import card_click, metric
            command(423)
            clip=wait(lambda:find("SpaceTome.Clip",None),"clipboard for statistics")
            owner=w.DWORD()
            get_pid(clip,c.byref(owner))
            assert owner.value==p.pid
            wait(lambda:visible(clip) and metric(clip,34),"clipboard statistics footer")
            card_click(clip,34)
            wait(lambda:browser("剪贴板统计")==chrome,"clipboard footer to Jilu",12)
            assert any(t["url"].endswith("#clipboard-overview") for t in pages())
            if visible(clip): _check(post(clip,0x10,0,0))
            wait(lambda:not visible(clip),"close clipboard before launcher search")
            command(118)
            wait(lambda:browser("键迹")==chrome,"leave clipboard statistics")
            # The hotkey restores the last nested settings page. The tray
            # and Back give the same clean search field as a fresh launch.
            tray_click()
            main=wait(lambda:find("SpaceTome.Launcher",None),"launcher after reload")
            wait(lambda:visible(main) and value("View")==2,"tray overview before statistics")
            _check(post(main,0x319,main,0x80010000))
            query=wait(lambda:get_child(main,700),"launcher search")
            wait(lambda:visible(query) and value("Generation") and value("Focus") and value("View")==1,"launcher home")
            generation=value("Generation")
            term=c.create_unicode_buffer("剪贴板统计")
            _check(send(query,12,0,c.addressof(term)))
            wait(lambda:value("Generation") not in (0,generation) and value("View")==0 and value("Selected")==1 and value("Matches"),"statistics search result")
            _check(post(query,0x100,13,0))
            _check(post(query,0x101,13,0xc0000001))
            wait(lambda:browser("剪贴板统计")==chrome,"launcher to clipboard statistics",12)
            assert [t["id"] for t in pages()]==[original["id"]]
            print("PASS one Jilu tab through double click, minimize, two windows, background, F6, monitor, keyboard, clipboard footer and launcher")
            _check(post(chrome,0x10,0,0))
            wait(lambda:not browser(),"browser close")
            private_browser.wait(6)
            print("PASS F6 launched the actual browser on the isolated station")
            command(116)
            wait(lambda:visible(panel) and "显示项目" in text(panel),"return to monitor settings")
            press(main,741,429,896)
            wait(lambda:visible(network) and "今日 1 项" in text(network),"return to application network")
            _check(post(network,0x100,13,0))
            wait(lambda:not visible(network),"dismiss popup when opening history")
            history=wait(lambda:browser("机况"),"open application history in private Chrome",15)
            _check(post(history,0x10,0,0))
            wait(lambda:not browser(),"history browser close")
            print("PASS native application window to Jilu via Enter in private Chrome")
        count0=count()
        batch=dict(session=uuid.uuid4().hex,sequence=1,day="2025-01-05",hourKeys=[2]+[0]*23,
                   actions=[dict(id=0,side=1,binding="Space",count=1),
                            dict(id=5,side=1,binding="D＋J",count=1)],
                   keys=dict(D=1,J=1), physical=dict(D=1,J=1),
                   apps={"test":{"keys":dict(D=1,J=1),"physical":dict(D=1,J=1)}})
        previous=client.url
        verify(pid,"SpaceData.exe",True)
        path=publish()
        toggle()
        client,second=wait(lambda:state(pid),"supervisor restart",10)
        assert p.poll() is None and client.url==previous and second!=pid
        wait(lambda:flush() and not path.exists(),"retry through authenticated refresh")
        assert not path.exists() and count()==count0+1
        path=publish()
        command(114)
        wait(lambda:not path.exists(),"save request")
        assert count()==count0+1
        print("PASS service crash, live shortcut host, automatic restart, offline batch, duplicate")
        class GuiInfo(c.Structure):
            _fields_=[("cb",w.DWORD),("flags",w.DWORD),("active",w.HWND),("focus",w.HWND),
                      ("capture",w.HWND),("menu",w.HWND),("move",w.HWND),("caret",w.HWND),("bounds",w.RECT)]
        gui=_api(u,"GetGUIThreadInfo",w.BOOL,w.DWORD,c.POINTER(GuiInfo))
        is_iconic=_api(u,"IsIconic",w.BOOL,w.HWND)
        def focus_of(h):
            info=GuiInfo()
            info.cb=c.sizeof(info)
            thread=get_pid(h,None)
            return info.focus if thread and gui(thread,c.byref(info)) else None
        def receipt(h,last=0):
            def received():
                v=prop(h,"SpaceTome.Test.RevealReply")
                return v if v and v!=last else None
            v=wait(received,"host validated companion reply")
            # This station has no global foreground. Inspect the receiving
            # thread's exact focus independently of its activation report.
            assert v>>8 and (v&255) in (2,5),v
            return v
        def stale_toggle(h):
            # An intentionally wrong origin must neither close nor restore.
            _check(post(h,0x801f,0,host))
            time.sleep(.08)
            assert visible(h) and not is_iconic(h)
        def open_only(h):
            # A direct navigation request must not close the frontmost window.
            _check(post(h,0x8000+129,0,0))
            time.sleep(.08)
            assert visible(h) and not is_iconic(h)
        def close_notes(window_handle):
            owner=w.DWORD()
            _check(get_pid(window_handle,c.byref(owner)))
            proc=_check(openproc(0x101000,False,owner.value))
            try:
                command(40)
                wait(lambda:not find("SpaceNotes.Window",None),"F2 close")
                assert join(proc,3000)==0
            finally:close(proc)
        command(40)
        paper=wait(lambda:window("SpaceNotes.Window"),"F2")
        wait(lambda:visible(paper),"paper visible")
        assert text(paper)=="便笺" and get_style(paper,-20)&8
        time.sleep(.35)
        editors=[]
        h=0
        while (h:=child(paper,h,"RICHEDIT50W",None)):
            if visible(h): editors.append(h)
        active=initial["tabs"][initial["active"]]["files"] if initial else ["main.md"]
        def body(h):
            buf=c.create_unicode_buffer(send(h,14,0,0)+8)
            send(h,13,len(buf),c.addressof(buf))
            return buf.value.replace("\r\n","\n").replace("\r","\n")
        assert sorted(body(h) for h in editors)==sorted((profile/"Data/SpaceNotes"/name).read_text("utf-8-sig") for name in active)
        previous=receipt(paper)
        wait(lambda:focus_of(paper) in editors,"notes initial focus in the document")
        stale_toggle(paper)
        open_only(paper)
        _check(post(paper,0x112,0xF020,0))
        wait(lambda:is_iconic(paper),"minimize notes")
        command(40)
        wait(lambda:window("SpaceNotes.Window")==paper and visible(paper) and not is_iconic(paper),"restore same paper")
        receipt(paper,previous)
        wait(lambda:focus_of(paper) in editors,"notes restored the document focus")
        print("PASS verified F2 cold and minimized receipts, exact RichEdit focus and stale request")
        command(41)
        layouts=wait(lambda:window("SpaceLayout.Window"),"F7")
        wait(lambda:visible(layouts),"layout visible")
        schemes=wait(lambda:prop(layouts,"SpaceLayout.Schemes"), "layout render")-1
        assert schemes>=0
        if layout: assert schemes>0
        previous=receipt(layouts)
        stale_toggle(layouts)
        open_only(layouts)
        assert get_style(layouts,-20)&0x40088==0x80
        def layout_pin(on):
            box=w.RECT()
            _check(get_rect(layouts,c.byref(box)))
            dpi=min(max(96,_api(u, "GetDpiForWindow",w.UINT,w.HWND)(layouts)), max(48,box.right*96//648), max(48,box.bottom*96//507))
            pt=(box.right-round((28 if on else 145)*dpi/96)) | (round(26*dpi/96)<<16)
            _check(post(layouts,0x201,1,pt))
            _check(post(layouts,0x202,0,pt))
            wait(lambda:visible(layouts) and get_style(layouts,-20)&0x40088==(0x40000 if on else 0x80), "layout pin")
        layout_pin(True)
        _check(post(layouts,0x112,0xF020,0))
        wait(lambda:is_iconic(layouts),"minimize layout")
        command(41)
        wait(lambda:window("SpaceLayout.Window")==layouts and visible(layouts) and not is_iconic(layouts),"restore minimized layout")
        receipt(layouts,previous)
        wait(lambda:focus_of(layouts)==layouts,"layout keyboard focus restored")
        assert get_style(layouts,-20)&0x40088==0x40000
        layout_pin(False)
        print("PASS F7 restores pinned layout, verified taskbar styles, receipts and focus")
        rename_layout(layouts, 2)
        # A direct second launch uses the layout process's own lookup path.
        duplicate = [program / EXES["SpaceLayout.exe"], "--daily"]
        mark = "SpaceLayout.Window.Mode"
        remove = _api(u, "RemovePropW", w.HANDLE, w.HWND, w.LPCWSTR)
        set_prop = _api(u, "SetPropW", w.BOOL, w.HWND, w.LPCWSTR, w.HANDLE)
        assert remove(layouts, mark) == 2
        try:
            for mode in (None, 1, 99):
                if mode is not None:
                    _check(set_prop(layouts, mark, mode))
                subprocess.run(duplicate, cwd=duplicate[0].parent, check=True, timeout=5)
                time.sleep(.1)
                assert window("SpaceLayout.Window") == layouts and visible(layouts)
        finally:
            _check(set_prop(layouts, mark, 2))
        owner = w.DWORD()
        get_pid(layouts, c.byref(owner))
        proc = _check(openproc(0x101000, False, owner.value))
        try:
            subprocess.run(duplicate, cwd=duplicate[0].parent, check=True, timeout=5)
            assert join(proc, 3000) == 0
            assert not find("SpaceLayout.Window", None)
        finally:
            close(proc)
        print("PASS daily layout relaunch checks mode and ignores title")
        command(41)
        layouts = wait(lambda:window("SpaceLayout.Window"), "F7 after direct toggle")
        wait(lambda:visible(layouts), "reopened layout visible")
        rename_layout(layouts, 2)
        command(41)
        wait(lambda:not find("SpaceLayout.Window",None),"F7 close")
        if not layout and not initial and not (profile/CHECK).exists():
            from layout_station import check_placement
            check_placement(profile/CHECK,command,window,wait)
        close_notes(paper)
        if initial:
            final=json.loads((profile/convert_profile.SESSION).read_text("utf8"))
            for key in ("tabs","active","presets"):
                assert final[key]==initial[key],key
            for name,doc in initial["docs"].items():
                for key in ("fingerprint","marks","paper","numbers","gap","size","start","end"):
                    assert doc[key]==final["docs"][name][key], key
            # Re-open each workspace and every otherwise lazy document, in
            # a temporary session. No user text or file names enter the log.
            import copy
            appearance=copy.deepcopy(initial)
            seen={name for tab in appearance["tabs"] for name in tab["files"]}
            for name in appearance["docs"]:
                if name not in seen:appearance["tabs"].append(convert_profile.pane([name]))
            verified=set()
            anchors=[]
            for pos,tab in enumerate(appearance["tabs"]):
                appearance["active"]=pos
                (profile/convert_profile.SESSION).write_bytes(convert_profile.encode(appearance))
                command(40)
                h=wait(lambda:window("SpaceNotes.Window"),"F2 reopen")
                wait(lambda:visible(h),"paper reopen visible")
                time.sleep(.26)
                fields=[]
                f=0
                while (f:=child(h,f,"RICHEDIT50W",None)):
                    if visible(f):
                        r=w.RECT()
                        _check(_api(u,"GetWindowRect",w.BOOL,w.HWND,c.POINTER(w.RECT))(f,c.byref(r)))
                        fields.append((r.left,f))
                assert len(fields)==len(tab["files"]),"Missing editor"
                for name,(_,f) in zip(tab["files"],sorted(fields)):
                    assert body(f)==(profile/"Data/SpaceNotes"/name).read_text("utf-8-sig"),"Text mismatch"
                    a=initial["docs"][name]["top_character"]
                    if a:
                        line=send(f,0xc9,a,0)
                        first=send(f,0xce,0,0)
                        anchors.append(line-first)
                        assert line>=0 and first>=0 and abs(line-first)<=1, (pos,line,first)
                    verified.add(name)
                close_notes(h)
                written=json.loads((profile/convert_profile.SESSION).read_bytes())
                assert written["tabs"]==appearance["tabs"] and written["active"]==pos
                for name in tab["files"]:
                    for key in ("fingerprint","marks","paper","numbers","gap","size","start","end"):
                        assert written["docs"][name][key]==initial["docs"][name][key], (pos,key)
            assert len(verified)==len(initial["docs"])
            (profile/convert_profile.SESSION).write_bytes(convert_profile.encode(final))
            print("PASS all note bodies, positions and original pane order",len(verified),"nonzero anchor line offsets",anchors)
        if layout: assert convert_profile.digest(profile/CHECK)==layout
        assert all(convert_profile.digest(n)==sig for n,sig in notes.items())
        assert settings==convert_profile.digest(profile/"Config/SpaceKeys/modes.json")
        print("PASS notes body, cursor, marks, tabs, settings and layout bytes; schemes",schemes)
        command(108)
        assert p.wait(7)==0
        wait(lambda:not endpoint.exists(),"child exit")
        wait(absent,"final flush endpoint removal")
        assert count()==count0+1
        print("PASS daily station, orderly shutdown, final database",work.name)
    finally:
        # A failed assertion may leave the private station running. Only use
        # the original child handle, never a browser discovered by title.
        if private_browser is not None and private_browser.poll() is None:
            private_browser.terminate()
            private_browser.wait(5)
        for name in ["SpaceNotes.Window","SpaceLayout.Window"]:
            if h:=window(name):post(h,0x10,0,0)
        if p.poll() is None:
            if host:post(host,0x8001,108,0)
            if p.wait(5) is None:
                p.kill()
                p.wait(3)

if __name__=="__main__":
    if not __debug__:raise RuntimeError("Run with asserts enabled")
    if len(sys.argv)>1 and not sys.argv[1].startswith("--"):
        exercise()
    else:
        options=argparse.ArgumentParser()
        options.add_argument("--release",type=Path)
        options.add_argument("--snapshot",type=Path)
        args=options.parse_args()
        origin=args.release.resolve(strict=True) if args.release else None
        if origin: assert origin.parent==ROOT/".artifacts/packages"
        work=ARTIFACTS/("pairs-daily-"+uuid.uuid4().hex)
        work.mkdir(parents=True)
        prepare(work,origin,args.snapshot.absolute() if args.snapshot else None)
        result=work/"result.log"
        try:
            _launch(sys.executable,["-B",str(Path(__file__).resolve()),str(work)])
        finally:
            if result.is_file():print(result.read_text("utf-8"),flush=True)
        assert "PASS daily station" in result.read_text("utf-8")
        if not origin and not args.snapshot and server.BIN.is_relative_to(editions.TARGET):
            import http_recovery
            http_recovery.run()
