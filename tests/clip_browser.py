"""Opt-in real browser test on a disposable desktop. Uses the Windows UI
Automation Invoke pattern on menu items owned by a fresh browser process.
No SendInput, system profile, external page, old prototype or extension.
"""
import base64
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import threading
import time
import urllib.parse
import uuid
from contextlib import closing
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from clip_station import wait, png, snapshot, Source, card_text, metric, card_click, post_key
from SpaceData.packed import migrate
from desktop import Child, c, u, w, get_pid, find, post, send, visible, get_rect, get_child, text
from daily_station import prepare, server as service
from pairs_station import ARTIFACTS, _api, _check, begin, _launch, editions

# A small UI Automation client. It sees only the supplied synthetic browser
# windows and verifies the process again before invoking the menu action.
AUTOMATION = r"""
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$addresses=[System.Windows.Automation.ControlType]::Edit
$menu=[System.Windows.Automation.ControlType]::MenuItem
$kind=if($action -eq 'position'){$addresses}else{$menu}
$condition=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,$kind)
foreach($handle in $handles){
    $window=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$handle)
    if($window.Current.ProcessId -ne $expected){throw 'foreign window'}
    $items=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
    foreach($item in $items){
        if($item.Current.ProcessId -ne $expected){continue}
        $label=$item.Current.Name.Replace('&','').Split([char]9)[0].Trim()
        if($action -eq 'position' -and ($label -match 'Address|地址')){
            $r=$item.Current.BoundingRectangle
            Write-Output "$([int]($r.X+$r.Width/2)),$([int]($r.Y+$r.Height/2))"
            exit 0
        }
        if(($action -eq 'image' -and $label -in @('Copy image','复制图片','复制图像')) -or
           ($action -eq 'link' -and $label -in @('Copy','Copy Ctrl+C','复制','复制 Ctrl+C'))){
            $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
            Write-Output $label
            exit 0
        }
    }
}
throw "no matching browser menu item for $action"
"""


def browser_copy(exe, url, root, source, after):
    path = root / ('user-' + exe.stem)
    assert not path.exists()
    args = [str(exe), f'--user-data-dir={path}', '--no-first-run', '--no-default-browser-check',
            '--disable-background-networking', '--disable-sync', '--disable-component-update',
            '--disable-default-apps', '--disable-extensions', '--disable-gpu',
            '--disable-background-mode', '--new-window',
            '--force-renderer-accessibility=complete', '--window-position=4,4', '--window-size=900,630',
            '--disable-features=Translate,MediaRouter', '--proxy-server=http://127.0.0.1:9',
            '--proxy-bypass-list=127.0.0.1', '--lang=en-US',url]
    assert root.parent == ARTIFACTS and root.name.startswith('pairs-clip-browser-')
    browser = subprocess.Popen(args, cwd=root, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    pid = browser.pid
    fixture = 'ClipFixture-' + root.name[-12:]
    callback=c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
    enum=_api(u,"EnumWindows",w.BOOL,callback,w.LPARAM)
    cls=_api(u,"GetClassNameW",c.c_int,w.HWND,w.LPWSTR,c.c_int)

    def windows(own=True):
        out=[]
        @callback
        def visit(h,_):
            owner=w.DWORD()
            get_pid(h,c.byref(owner))
            buf=c.create_unicode_buffer(256)
            if ((not own or owner.value==pid) and visible(h) and cls(h,buf,len(buf))
                    and buf.value.startswith('Chrome_WidgetWin_')):
                out.append(h)
            return True
        enum(visit,0)
        return out

    def in_fixture_job(owner):
        # Some browser versions relaunch with a new PID. Accept only a
        # process in the same private test job and at the exact executable.
        k = c.WinDLL("kernel32", use_last_error=True)
        query = _api(k, "QueryInformationJobObject", w.BOOL, w.HANDLE, c.c_int,
                     w.LPVOID, w.DWORD, c.POINTER(w.DWORD))
        processes = (c.c_size_t * 256)()
        _check(query(None, 3, processes, c.sizeof(processes), None))
        total = c.cast(processes, c.POINTER(w.DWORD))[1]
        assert c.sizeof(c.c_size_t) == 8 and total <= 255
        if owner not in processes[1:1+total]:
            return False
        handle = _check(_api(k, "OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)(0x1000, False, owner))
        try:
            buf = c.create_unicode_buffer(32768)
            n = w.DWORD(len(buf))
            _check(_api(k, "QueryFullProcessImageNameW", w.BOOL, w.HANDLE, w.DWORD,
                        w.LPWSTR, c.POINTER(w.DWORD))(handle, 0, buf, c.byref(n)))
            return Path(buf.value) == exe
        finally:
            _api(k, "CloseHandle", w.BOOL, w.HANDLE)(handle)

    def frame():
        nonlocal pid
        status = browser.poll()
        assert status in (None, 0), (exe.name, 'browser startup', status)
        for hwnd in windows(own=status is None):
            if fixture not in text(hwnd):
                continue
            owner = w.DWORD()
            get_pid(hwnd, c.byref(owner))
            if owner.value != pid:
                assert status == 0 and (path/'Default').is_dir() and in_fixture_job(owner.value)
                pid = owner.value
                print('Verified private browser relaunch', exe.name)
            return hwnd
        return None

    def live():
        return hwnd in windows() and (browser.poll() is None if pid == browser.pid else in_fixture_job(pid))

    def event(msg,key=0,point=0):
        assert live()
        _check(post(hwnd,msg,key,point))

    def invoke(action):
        ps=Path(os.environ['SystemRoot'])/'System32/WindowsPowerShell/v1.0/powershell.exe'
        handles = [hwnd] if action=='position' else [h for h in windows() if h!=hwnd]+[hwnd]
        assert live()
        code = f"$action='{action}';$expected={pid};$handles=@({','.join(map(str,handles))});"+AUTOMATION
        r = subprocess.run([ps,'-NoLogo','-NoProfile','-NonInteractive','-STA','-Command',code],
                           cwd=root,timeout=10,capture_output=True,encoding='utf8',errors='replace',
                           creationflags=subprocess.CREATE_NO_WINDOW)
        if r.returncode:
            raise RuntimeError(action, r.stderr[:400])
        return r.stdout.strip()

    def menu(x,y,action):
        point=x+(y<<16)
        for msg,key in [(0x200,0),(0x204,2),(0x205,0)]:
            event(msg,key,point)
        time.sleep(.72)
        # Invoke can return before the browser publishes the data. Start the
        # storage deadline only after the private clipboard actually changes.
        previous=source.seq()
        print(exe.name,action,invoke('image' if action=='webp' else action))
        wait(lambda:source.seq()!=previous,exe.stem+" "+action+" clipboard publication",10)
        after(exe.stem,action)

    hwnd=None
    try:
        hwnd=wait(frame,'new browser page',18)
        time.sleep(1.15)
        rect=w.RECT()
        _check(get_rect(hwnd,c.byref(rect)))
        menu(rect.right//4,round(rect.bottom*.55),'webp')
        menu(rect.right*3//4,round(rect.bottom*.55),'image')
        event(0x100,0x75,1)
        event(0x101,0x75,0)
        time.sleep(.35)
        x,y=map(int,invoke('position').split(','))
        p=w.POINT(x,y)
        _check(_api(u,'ScreenToClient',w.BOOL,w.HWND,c.POINTER(w.POINT))(hwnd,c.byref(p)))
        menu(p.x,p.y,'link')
    finally:
        if hwnd and live():
            event(0x10)
        try:
            browser.wait(timeout=5)
        except subprocess.TimeoutExpired:
            browser.terminate()
            browser.wait(timeout=5)


def clip_fields(root,db,view,profile):
    # Real Win32 EDIT controls, including a surrogate pair and a line break.
    def select_copy(control, value):
        edit = get_child(view,control)
        wait(lambda:visible(edit),'visible editor')
        buf = c.create_unicode_buffer(value)
        _check(send(edit,12,0,c.addressof(buf)))
        send(edit,0xb1,1,2)
        post_key(view,65,ctrl=True,target=edit)
        assert send(edit,0xb0,0,0)==(len(value.encode('utf-16-le'))//2)<<16
        assert not metric(view,3) and text(edit)==value.replace('\r\n','\n')
        post_key(view,67,ctrl=True,target=edit)
        def recorded():
            with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as conn:
                row=conn.execute('SELECT f.body,i.source FROM items i JOIN finder f ON f.rowid=i.id ORDER BY i.recent DESC LIMIT 1').fetchone()
                return row[1] if row and row[0].replace('\r\n','\n')==value.replace('\r\n','\n') else None
        actual=wait(recorded,'Ctrl+C from native edit '+str(control))
        assert actual=='SpaceTome.Clip|剪藏',actual
        assert text(edit)==value.replace('\r\n','\n')
        return edit

    post_key(view,70,ctrl=True)
    search=select_copy(501,'试读手记 😀')
    _check(send(search,12,0,c.addressof(c.create_unicode_buffer(''))))
    wait(lambda:metric(view,8)>1,'clear query')
    post_key(view,78,ctrl=True)
    editor=select_copy(503,'正文选段\r\n第二行 😀')
    post_key(view,27,target=editor)
    wait(lambda:not visible(editor),'dismiss draft')
    card_click(view,30)
    wait(lambda:card_text(view,profile).startswith('正文选段'),'copied draft appears')
    card_click(view,36)
    wait(lambda:metric(view,12) and metric(view,8)==2,'filter both clip controls')
    # Same publisher PID, different owning window. Copy from the launcher's
    # own EDIT while the clipboard window remains the active surface.
    panel=wait(lambda:find("SpaceTome.Launcher",None),'same process launcher')
    assert get_pid(panel,None)==get_pid(view,None)
    field=wait(lambda:get_child(panel,700),'panel query')
    term=c.create_unicode_buffer('同进程主面板测试')
    _check(send(field,12,0,c.addressof(term)))
    send(field,0xb1,0,-1)
    send(field,0x301,0,0)
    def from_panel():
        with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as conn:
            return conn.execute('SELECT title,source FROM items ORDER BY recent DESC LIMIT 1').fetchone()
    wait(lambda:from_panel()==(term.value,'SpaceTome.Panel|主面板'),'owner beats foreground within one PID')
    assert metric(view,12) and metric(view,8)==2
    print('PASS clipboard owner distinguishes main panel from active clipboard window')
    snapshot(view,root,2,'clip-module.png')
    print('PASS Ctrl+A and Ctrl+C in search and phrase editors, separate module filter')


def embedded_sources(root,db,view,profile):
    """Two different hosts with the same description. Test only the window and
    process topology, with a disposable clipboard writer in the private station."""
    compiler=Path(os.environ['SystemRoot'])/'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    code=r"""
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;
[assembly:System.Reflection.AssemblyTitle("合成排版助手")]
class Frame {
    [DllImport("user32.dll")] static extern IntPtr SetParent(IntPtr child,IntPtr parent);
    [STAThread] static int Main(string[] args){
        if(Environment.UserInteractive || !new DirectoryInfo(".").Name.StartsWith("pairs-clip-browser-"))return 31;
        using(var f=new Form()){
            IntPtr hwnd=f.Handle;
            var until=DateTime.UtcNow.AddSeconds(10);
            if(args.Length==1){
                var start=new ProcessStartInfo(Path.GetFullPath("msedgewebview2.exe"),
                    (args[0]=="detached"?"0":hwnd.ToInt64().ToString())+" "+args[0]);
                start.UseShellExecute=false;
                using(var writer=Process.Start(start)){
                    while(!writer.WaitForExit(10) && DateTime.UtcNow<until) Application.DoEvents();
                    return writer.HasExited ? writer.ExitCode : 32;
                }
            }
            if(args[0]!="0")SetParent(hwnd,new IntPtr(long.Parse(args[0])));
            var data=new DataObject();
            data.SetText(args[1]);
            Clipboard.SetDataObject(data,false);
            while(!File.Exists(args[1]+".ack") && DateTime.UtcNow<until){
                Application.DoEvents();
                System.Threading.Thread.Sleep(10);
            }
            return File.Exists(args[1]+".ack") ? 0 : 33;
        }
    }
}"""
    fixture=root/'frame.cs'
    fixture.write_text(code,encoding='utf-8-sig')
    subprocess.run([compiler,'/nologo','/target:winexe','/out:PageDesk.exe','/r:System.Windows.Forms.dll',
                    fixture.name],check=True,cwd=root,timeout=20,creationflags=subprocess.CREATE_NO_WINDOW)
    for role in ('TileViewer','msedgewebview2'):
        (root/(role+'.exe')).write_bytes((root/'PageDesk.exe').read_bytes())
    for exe,text,expected in [
        ('PageDesk','alpha-embedded','PageDesk|合成排版助手'),
        ('TileViewer','beta-embedded','TileViewer|合成排版助手'),
        ('PageDesk','detached','msedgewebview2')]:
        proc=subprocess.Popen([root/(exe+'.exe'),text],cwd=root,creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            def current():
                with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as conn:
                    row=conn.execute('SELECT title,source FROM items ORDER BY recent DESC LIMIT 1').fetchone()
                return row[1] if row and row[0]==text else None
            actual=wait(current,'embedded writer '+exe)
            assert actual==expected,(actual,expected)
            if text=='beta-embedded':
                wait(lambda:card_text(view,profile)==text,'new host card')
                snapshot(view,root,2,'clip-host.png')
                card_click(view,36)
                wait(lambda:metric(view,12) and metric(view,8)==1 and card_text(view,profile)==text,
                     'same label does not merge executables')
                card_click(view,39)
                wait(lambda:not metric(view,12) and metric(view,8)>1,'clear embedded source filter')
        finally:
            (root/(text+'.ack')).touch()
            assert proc.wait(timeout=12)==0
    print('PASS two embedded hosts with the same display name and detached runtime fallback')


def external_files(root,db):
    # A separate application and delayed OLE rendering, with no Preferred
    # DropEffect. Only this disposable directory and station are allowed.
    photo=root/'fixture.png'
    photo.write_bytes(png(23,19,(b'\0'+b'\x41\x80\x74'*23)*19))
    ps=Path(os.environ['SystemRoot'])/'System32/WindowsPowerShell/v1.0/powershell.exe'
    source=r"""
$ErrorActionPreference='Stop'
$root=[IO.DirectoryInfo]::new([Environment]::CurrentDirectory)
if ([Environment]::UserInteractive -or $root.Name -notmatch '^pairs-clip-browser-[a-f0-9]{32}$' -or $root.Parent.Name -ne '.artifacts') { exit 19 }
Add-Type -AssemblyName System.Windows.Forms
$files=[Collections.Specialized.StringCollection]::new()
foreach ($name in 'fixture.png','prepared'){
    $path=Join-Path $root.FullName $name
    if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw 'Missing fixture' }
    $null=$files.Add($path)
}
$data=[Windows.Forms.DataObject]::new()
$data.SetFileDropList($files)
$data.SetText('fallback text')
[Windows.Forms.Clipboard]::SetDataObject($data,$false)
[IO.File]::WriteAllText((Join-Path $root.FullName 'sent'),[string]$PID)
$limit=[DateTime]::UtcNow.AddSeconds(20)
while (!(Test-Path -LiteralPath (Join-Path $root.FullName 'done')) -and [DateTime]::UtcNow -lt $limit){
    [Windows.Forms.Application]::DoEvents()
    Start-Sleep -Milliseconds 8
}
$actual=[Windows.Forms.Clipboard]::GetFileDropList()
if($actual.Count -ne 2 -or $actual[0] -ne $files[0] -or $actual[1] -ne $files[1]) {exit 3}
"""
    board=Source()
    process=subprocess.Popen([ps,'-NoLogo','-NoProfile','-NonInteractive','-STA','-Command',source],
                             cwd=root,creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        wait((root/'sent').exists,'external OLE owner')
        assert int((root/'sent').read_text())==process.pid
        hwnd=board.owner()
        pid=w.DWORD()
        get_pid(hwnd,c.byref(pid))
        assert pid.value==process.pid
        def match():
            with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as conn:
                item=conn.execute("select source,kind,width,height from items order by recent desc limit 1").fetchone()
            return item and item[0].lower()=='powershell' and item[1:]==(3,23,19)
        wait(match,'mixed files from external process')
        assert board.owner()==hwnd and str(photo).encode('utf-16-le') in board.read(15)
    finally:
        (root/'done').touch()
        assert process.wait(timeout=5)==0
    print('PASS external OLE file list, no preferred effect, fallback text, exact source, original both files intact')


def exercise():
    root=begin('clip-browser')
    assert (root/'prepared').read_text()=='daily-private'
    _api(u,"SetThreadDpiAwarenessContext",w.HANDLE,w.HANDLE)(-4)
    profile=root/'Profile'
    db=profile/'Data/SpaceData/SpaceData.Clipboard.db'
    # Start with a broken synthetic clipboard store. The statistics process
    # must remain healthy, and must never replace the damaged file itself.
    db.parent.mkdir(exist_ok=True,parents=True)
    assert not db.exists() and db.parent.resolve()==db.parent
    broken=b'broken private clipboard fixture!'*128
    db.write_bytes(broken)
    (profile/'Config/SpaceClip.json').write_text('{"recording":true,"hotkeys":false}')
    (profile/'Config/SpaceTome').mkdir(exist_ok=True)
    (profile/'Config/SpaceTome/theme.json').write_text('{"Version":1,"Theme":"Senyu"}')
    migrate(profile,[root/'Modules/SpaceData/SpaceData.exe','--daily'])
    os.environ['SPACE_TEST_MONITOR']='synthetic'
    os.environ['SPACE_TEST_THEME_FRAMES']='1'
    (root/'frames').mkdir()
    image=png(671,390,b''.join(b'\0'+bytes([40+y//3,127+y//4,127+y//4])*671 for y in range(390)))
    samples = Path(__file__).with_name('clip_images.txt').read_text('utf8').splitlines()
    webp = base64.b64decode(next(line.split()[1] for line in samples
                                 if line.startswith('animated.webp ')), validate=True)
    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            page=(b'<title>ClipFixture-'+root.name[-12:].encode('ascii')+b'</title><style>body{margin:0;display:flex}img{height:100vh;width:50vw}</style>'
                  b'<img src="/motion.webp"><img src="/picture.png">')
            kind,body={'/motion.webp': ('image/webp', webp),
                       '/picture.png': ('image/png', image)}.get(self.path, ('text/html', page))
            self.send_response(200)
            self.send_header('Content-Type',kind)
            self.send_header('Content-Length',str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        def log_message(self,*args):
            pass

    main=Child(root/'SpaceTome.exe')
    host=None
    server=ThreadingHTTPServer(('127.0.0.1',0),Page)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    url=f'http://127.0.0.1:{server.server_port}/sample?test=copy'
    try:
        host=wait(lambda:find("SpaceTome.Host",None),"host")
        def own(h):
            owner=w.DWORD()
            get_pid(h,c.byref(owner))
            assert owner.value==main.pid
        own(host)
        wait(lambda:(profile/'Runtime/activity.json').is_file(),"SpaceData")
        _check(post(host,0x8001,423,0))
        view=wait(lambda:find('SpaceTome.Clip',None),'clip history')
        own(view)
        wait(lambda:visible(view),'open clip during database fault')
        time.sleep(.65)
        snapshot(view,root,2,'clip-fault.png')
        ident=hashlib.sha256(str(profile).upper().encode()).hexdigest().upper()[:16]
        endpoint=profile/'Runtime/activity.json'
        original=json.loads(endpoint.read_text())
        url_parts=urllib.parse.urlsplit(original['url'])
        assert original['profile']==ident and url_parts.hostname=='127.0.0.1'
        assert url_parts.scheme=='http' and url_parts.port
        client=service.Client(original['url'])
        assert client.get('/health')['pid']==original['pid']
        assert client.get('/api/activity/monitor')['status']['running']
        # The failed shelf must not block versions for the remaining categories.
        def settings_saved():
            data=client.get('/api/activity/inventory')['personal']
            versions=data.get('versions') or {}
            return versions if versions.get('settings') else None
        versions=wait(settings_saved,'independent settings backup during clipboard fault')
        assert versions['wenxia']==versions['history']==versions['slots']==0
        assert not (profile/'Config').exists()
        print('PASS independent settings version despite unavailable clipboard')
        assert client.get('/api/activity/checkpoint',{})['confirmed'] is True
        assert db.read_bytes()==broken
        rect=w.RECT()
        _check(get_rect(view,c.byref(rect)))
        dpi=_api(u,'GetDpiForWindow',w.UINT,w.HWND)(view)
        scale=metric(view,7)/10000
        width,height=round(rect.right/scale),round(rect.bottom/scale)
        sidebar=metric(view,1)
        def click(x,y):
            current=metric(view,7)/10000
            point=round(x*current)+(round(y*current)<<16)
            send(view,0x201,1,point)
            send(view,0x202,0,point)
        # Tool data is packaged with the host. A broken history database
        # must not disable manual Unicode copy or the light-theme picker.
        source=Source()
        for i,glyph,filename in [(0,'😀','clip-emoji.png'),(1,'，','clip-symbols.png')]:
            card_click(view,31,i)
            time.sleep(.18)
            snapshot(view,root,3+i,filename)
            seq=source.seq()
            current=metric(view,7)/10000
            click(rect.right/current-175,rect.bottom/current-76)
            wait(lambda:source.seq()!=seq,'manual Unicode copy with unavailable history')
            assert source.read(13).startswith((glyph+'\0').encode('utf-16-le'))
        assert db.read_bytes()==broken
        card_click(view,30)
        time.sleep(.55)
        assert db.read_bytes()==broken
        print('PASS local emoji and symbols with unavailable history and light theme')
        card_click(view,23)
        card_click(view,106)
        wait(lambda:metric(view,109), 'storage request completed with unavailable database')
        assert not metric(view,103)
        snapshot(view,root,2,'clip-storage-fault.png')
        click(72,36)
        time.sleep(.25)
        assert db.read_bytes()==broken
        print("PASS unavailable storage overview reports no invented quotas or usage")
        db.rename(root/'corrupt.fixture')
        click((sidebar+width)/2,height/2+60)
        wait(lambda:visible(view) and db.exists() and db.stat().st_size>0,'retry after database fault')
        assert json.loads(endpoint.read_text())['pid']==original['pid']
        print('PASS clipboard corruption isolated, monitor running, checkpoint confirmed and same service recovered')
        def after(app,action):
            def actual():
                with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as cdb:
                    return cdb.execute("SELECT kind, source, width, height, link FROM items ORDER BY recent DESC LIMIT 1").fetchone()
            def match():
                row=actual()
                if not row or row[1].lower()!=app.lower():return False
                if action == 'link':
                    return row[0] == 2 and row[4] == url
                return row[0] == 3 and row[2:4] == ((32, 24) if action == 'webp' else (671, 390))
            try:
                wait(match,app+" "+action,5)
            finally:
                print('Rust clipboard entry',actual())
            if action == 'webp':
                # Check only the browser's actual formats in this station.
                # Some versions expose PNG pixels for an animated web image.
                available = _api(u, 'IsClipboardFormatAvailable', w.BOOL, w.UINT)
                keys = ['WEBP', 'image/webp', 'PNG', 'image/png', 'GIF', 'image/gif']
                offered = {k: source.read(k) for k in keys if available(source.fmt(k))}
                with closing(sqlite3.connect(db.as_uri()+'?mode=ro', uri=True)) as con:
                    row = con.execute("""SELECT i.id, a.details FROM items i JOIN attachments a ON i.id=a.item
                                         ORDER BY i.recent DESC LIMIT 1""").fetchone()
                    info = json.loads(row[1])['Image']
                    parts = con.execute('SELECT name,bytes FROM formats WHERE item=? ORDER BY position',
                                        (row[0],)).fetchall()
                primary = parts[info['position']][1]
                assert hashlib.sha256(primary).digest() == bytes(info['checksum'])
                for key, data in offered.items():
                    assert (key.lower(), data) in [(k.lower(), b) for k, b in parts], key
                if any(data.startswith(webp) for data in offered.values()):
                    assert info['animated'] and primary.startswith(webp)
                if not info['animated'] and info['format'] == 'PNG':
                    assert primary in offered.values()
                print('PASS', app, 'animated WebP page, offered', list(offered),
                      'archived', info['format'], 'animated', info['animated'])
        for exe in [Path(os.environ['ProgramFiles'])/'Google/Chrome/Application/chrome.exe',
                    Path(os.environ['ProgramFiles(x86)'])/'Microsoft/Edge/Application/msedge.exe']:
            assert exe.is_file()
            browser_copy(exe,url,root,source,after)
        time.sleep(.75)
        with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as conn:
            last=conn.execute("SELECT kind,source,link FROM items ORDER BY recent DESC LIMIT 1").fetchone()
            assert last==(2,"msedge",url),last
        external_files(root,db)
        wait(lambda: metric(view,0) and metric(view,17)==3, 'local image replaces address preview')
        card_click(view,32,2)
        wait(lambda: card_text(view,profile)==url, 'address bar in link category')
        # This fixture follows the global Senyu theme, including after recovery.
        card = snapshot(view,root,1,'clip.png')
        assert card == 0xf7fbf5, ("global Senyu card", hex(card))
        print("PASS recovered clipboard follows the Senyu theme")
        card_click(view,20,right=True)
        snapshot(view,root,5,'clip-light.png')
        _check(post(view,0x100,27,0))
        wait(lambda:card_text(view,profile)==url,'close actions without losing selected link')
        card_click(view,23)
        snapshot(view,root,6,'clip-apps.png')
        card_click(view,105)
        snapshot(view,root,6,'clip-light-images.png')
        card_click(view,106)
        wait(lambda:metric(view,103),'storage summary after database recovery')
        snapshot(view,root,6,'clip-light-storage.png')
        click(72,36)
        wait(lambda:card_text(view,profile)==url,'back to link after light settings')
        print("PASS light settings, in-window link actions and preserved preview")
        # Exercise the wider permanent layout as well as the compact transient one.
        position=_api(u,"SetWindowPos",w.BOOL,w.HWND,w.HWND,c.c_int,c.c_int,c.c_int,c.c_int,w.UINT)
        _check(position(view,0,0,0,round(1184*dpi/96),round(752*dpi/96),0x16))
        _check(get_rect(view,c.byref(rect)))
        scale=metric(view,7)/10000
        width,height=round(rect.right/scale),round(rect.bottom/scale)
        assert width>=1010 and height>=650, (width,height,dpi)
        click(width-44,37)
        style=_api(u,'GetWindowLongW',c.c_long,w.HWND,c.c_int)
        wait(lambda:style(view,-20)&0x40000,'pinned window')
        card_click(view,30)
        wait(lambda: metric(view,0) and metric(view,17)==3,'first image in full history')
        card_click(view,20,2)
        wait(lambda: card_text(view,profile)==url,'browser address after the local image and file list')
        snapshot(view,root,7,'clip-wide.png')
        card_click(view,20,right=True)
        wait(lambda:metric(view,6),'in-window actions for the first image')
        snapshot(view,root,8,'clip-image-menu.png')
        _check(post(view,0x100,27,0))
        time.sleep(.2)
        card_click(view,23)
        card_click(view,73)
        snapshot(view,root,9,'clip-light-keys.png')
        click(75,36)
        card_click(view,20,2)
        wait(lambda:card_text(view,profile)==url,'wide return from keys')
        print("PASS pinned wide link, image menu and settings on the same window",width,height,dpi)
        print("PASS link filter after another process copied an image")
        # A readable light-theme reference at the default size, with real
        # formatted and plain entries, a photo, and no fixture paths in view.
        _check(position(view,0,0,0,round(760*scale),round(720*scale),0x16))
        card_click(view,30)
        wait(lambda:metric(view,17)==3,'top after returning to history')
        for label in ['https://example.org/library', '去码头的末班车改到下午五点。']:
            source.publish({13:(label+'\0').encode('utf-16-le')})
            wait(lambda:card_text(view,profile)==label,'next synthetic card')
        source.publish({'PNG':image})
        wait(lambda:metric(view,17)==3,'standalone picture')
        passage='第二章　渡口\r\n雨停了。船还没有来，旧茶馆的门先开了。'
        html=('<html><body><strong style="color:#00735b">第二章　渡口</strong><br>'
              '雨停了。船还没有来，<span style="background-color:#f6daa4">旧茶馆</span>的门先开了。</body></html>\0')
        source.publish({13:(passage+'\0').encode('utf-16-le'),'HTML Format':html.encode()})
        wait(lambda:metric(view,15) and card_text(view,profile).startswith('第二章'),'formatted top card')
        wait(lambda:metric(view,13)>=3,'visible image, link and rich cards ready')
        snapshot(view,root,2,'clip-cards.png')
        embedded_sources(root,db,view,profile)
        clip_fields(root,db,view,profile)
        print("PASS Chrome and Edge copied image and address bar into SpaceData")
    finally:
        server.shutdown()
        server.server_close()
        if host and main.poll() is None:
            post(host,0x8001,108,0)
        if main.wait(8) is None:
            main.kill()
            main.wait(4)
            raise AssertionError("Private host did not exit")


if __name__=='__main__':
    if not __debug__ or editions.EDITION!='Desktop':
        raise RuntimeError("Desktop build and assertions required")
    if len(sys.argv)>1:
        exercise()
    else:
        work=ARTIFACTS/('pairs-clip-browser-'+uuid.uuid4().hex)
        work.mkdir()
        prepare(work)
        log=work/'result.log'
        try:
            _launch(sys.executable,['-B',str(Path(__file__).resolve()),str(work)],timeout=115)
        finally:
            if log.is_file():
                print(log.read_text('utf8'),flush=True)
        assert 'PASS Chrome and Edge' in log.read_text('utf8')
