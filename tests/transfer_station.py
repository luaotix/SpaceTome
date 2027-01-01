"""End-to-end test of the two portable entry points, only on a private station."""
from pathlib import Path
import ctypes as c
import hashlib
import sqlite3
import struct
import json, os, shutil, subprocess, sys, time, uuid
from ctypes import wintypes as w
from desktop import u, find, get_pid, get_child, get_rect, post, text, send, visible
from pairs_station import editions, ROOT, ARTIFACTS, _api, _check, _launch, begin
sys.path.insert(0, str(ROOT/'tests/SpaceData'))
from server import Client, server
from sources import PREV, month, write
from devices import op, emit, write_day, writing, MAIN


TRANSFER_TITLE = "迹录数据迁移 · SpaceTransfer"
SETUP_TITLE = "清风关联 · SpaceWindLink"


def desk_frame(path):
    # The generic header probe is at y=5, inside the wood at higher DPI.
    # Inspect the actual paper and the two edges of the same private frame.
    bmp = path.read_bytes()
    offset, = struct.unpack_from("<I", bmp, 10)
    width, height = struct.unpack_from("<ii", bmp, 18)
    assert height < -22 and width > 0
    def pixel(y):
        return struct.unpack_from("<I", bmp, offset + (y * width + width // 2) * 4)[0] & 0xffffff
    paper = pixel(10)
    top = next(index for index in range(11) if pixel(index) == paper)
    bottom = next((index for index in range(11) if pixel(-height - index - 1) == paper), None)
    return paper, top, bottom


def wait(predicate, label, timeout=10):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if result := predicate():
            return result
        time.sleep(.06)
    raise RuntimeError(label)


def isolated_host_available():
    # The incomplete-install probe needs a fresh host. A concurrent clipboard
    # station shares this session-wide lock and would mask the missing module
    # with the legitimate "already running" warning. Never touch the daily lock.
    kernel = c.WinDLL('kernel32', use_last_error=True)
    lookup = _api(kernel, 'OpenMutexW', w.HANDLE, w.DWORD, w.BOOL, w.LPCWSTR)
    handle = lookup(0x00100000, False, r'Local\SpaceTome.Isolated.Desktop.Owner')
    if handle:
        _check(_api(kernel, 'CloseHandle', w.BOOL, w.HANDLE)(handle))
        return False
    if c.get_last_error() != 2:  # ERROR_FILE_NOT_FOUND
        raise c.WinError(c.get_last_error())
    return True


def contain_test_processes():
    """Called only after begin() verifies the private station and test path.

    The wizard may open a modal before we ever acquire its HWND. Bind the
    worker and its entire process tree to one non-inheritable Windows job.
    The OS closes the handle on worker exit, including timeout and assertion
    failures. The normal test still verifies orderly shutdown separately.
    """
    class Limits(c.Structure):
        _fields_ = [
            ('process_time', c.c_int64), ('job_time', c.c_int64), ('flags', w.DWORD),
            ('min_working_set', c.c_size_t), ('max_working_set', c.c_size_t),
            ('process_limit', w.DWORD), ('affinity', c.c_size_t),
            ('priority', w.DWORD), ('scheduling', w.DWORD),
            ('io_counters', c.c_uint64 * 6), ('memory_limits', c.c_size_t * 4),
        ]
    kernel = c.WinDLL("kernel32", use_last_error=True)
    job = _check(_api(kernel, "CreateJobObjectW", w.HANDLE, w.LPVOID, w.LPCWSTR)(None, None))
    limits = Limits(flags=0x2000)  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    configure = _api(kernel, "SetInformationJobObject", w.BOOL, w.HANDLE, w.DWORD, w.LPVOID, w.DWORD)
    _check(configure(job, 9, c.byref(limits), c.sizeof(limits)))  # JobObjectExtendedLimitInformation
    attach = _api(kernel, "AssignProcessToJobObject", w.BOOL, w.HANDLE, w.HANDLE)
    _check(attach(job, _api(kernel, "GetCurrentProcess", w.HANDLE)()))
    # Keep this one raw handle open until this dedicated worker exits.


def exercise():
    work = begin("transfer")
    contain_test_processes()
    folder = work/"桌面 工具"
    daily = folder/"Profile"
    config = daily/"Config/SpaceData/Sources.json"
    base=work/'run-main'
    with server(base) as app:
        write_day(app,100)
    marker=b'SpaceTome / installed Rust workspace v1\n'
    op(base,'init-host')
    editions.verify()
    shutil.copytree(base,daily)
    sender=work/'run-peer'
    op(base,'seed',sender)
    op(sender,'activate')
    with server(sender) as app:
        write_day(app,101,writing(app))
    migration,_=emit(sender,work)
    (daily/'.space-rust-daily-v1').write_bytes(marker)
    config.parent.mkdir(parents=True,exist_ok=True)
    config.write_bytes(b'{}')
    def configuration():
        return config.read_bytes() if config.is_file() else None
    host_dir = folder/"Modules"
    setup=folder/'SpaceWindLink.exe'
    program=folder/'SpaceTome.exe'
    tool=folder/'SpaceTransfer.exe'
    host_dir.mkdir(parents=True)
    binaries = editions.BIN
    install={'SpaceData.exe':'SpaceData/SpaceData.exe',
             'SpaceNotes.exe':'SpaceNotes/SpaceNotes.exe','SpaceLayout.exe':'SpaceLayout/SpaceLayout.exe'}
    install['SpaceMonitor.exe']='SpaceMonitor/SpaceMonitor.exe'
    for exe,target in install.items():
        (host_dir/target).parent.mkdir()
        shutil.copyfile(binaries/exe, host_dir/target)
    for layout in editions.components(binaries):
        shutil.copyfile(layout,host_dir/'SpaceMonitor'/layout.name)
    shutil.copyfile(ROOT/'vendor/sqlite/e_sqlite3.dll', host_dir/'SpaceData/e_sqlite3.dll')
    shutil.copytree(editions.WEB, host_dir/'Jilu')
    shutil.copyfile(binaries/'SpaceWindLink.exe', setup)
    shutil.copyfile(binaries/'SpaceTome.exe', program)
    shutil.copyfile(binaries/'SpaceTransfer.exe',tool)
    wind = work/'清风 用户资料'
    install = work/'清风 安装'
    write(wind/'data/stats/2026-12.toml', month())
    write(wind/'data/stats/meta.toml','total_chars=18\nfirst_day="2026-12-08"\nstreak_current=2\nmax_speed=18.1\n')
    write(install/'data/config.toml','[stats]\nspeed_factor=1.25')
    write(install/'data/schemas/demo.schema.toml','[schema]\nid="demo"\nname="测试"')
    os.environ["PATH"]=str(Path(os.environ["SystemRoot"])/"System32")
    os.environ['SPACE_TEST_THEME_FRAMES']='1'
    frames=folder/'frames'
    frames.mkdir()
    def verify_appearance(hwnd,kind,first):
        preference=daily/'Config/SpaceTome/theme.json'
        preference.parent.mkdir(exist_ok=True,parents=True)
        original=preference.read_bytes() if preference.exists() else None
        try:
            papers={"Nord":0x101e30, "Glass":0xeaf1fc, "Senyu":0xf8f8f2, "NordLight":0xbfcfe0,
                    "Desk":0xf8edda}
            cases=[("Glass",False),("Senyu",False),("NordLight",False),
                   ("NordLight",True),("NordLight",False),("Desk",False),("Nord",False)]
            for seq,(theme,fixed) in enumerate(cases,first):
                modules={'Tools':{'Mode':'Fixed','Theme':'Glass'}} if fixed else {}
                pending=frames/'test.pending'
                pending.write_text(json.dumps(dict(Version=1,Theme=theme,Modules=modules)),encoding='utf8')
                pending.replace(preference)
                expected=papers["Glass" if fixed else theme]
                # Keep the bounded fixture slot for the next window.
                seq=min(seq,first+5)
                path=frames/f"{seq:02}-Tools.bmp"
                for attempt in range(6):
                    time.sleep(.06*(attempt+1))
                    actual=send(hwnd,0x8000+620,seq,0)
                    assert actual and path.is_file(),(kind,seq,'private paint failed')
                    if theme=="Desk":
                        paper,top,bottom=desk_frame(path)
                    else:
                        paper=actual-1
                    if paper==expected:
                        break
                    path.rename(frames/f"{seq:02}-{theme}-retry-{attempt}.bmp")
                assert paper==expected,(kind,theme,fixed,hex(paper))
                assert visible(hwnd) and path.read_bytes()[:2]==b'BM'
                if theme=="Desk":
                    assert top==bottom and top in (5,8,10),(kind,'asymmetric wood',top,bottom)
                    path.rename(frames/f"desk-{kind}.bmp")
                print("LIVE_TOOL",kind,hwnd,theme,"fixed" if fixed else "follow",hex(expected))
        finally:
            if original is None:
                preference.unlink(missing_ok=True)
            else:
                preference.write_bytes(original)
        print('PASS tool follows, pins and rejoins without reopening',kind)

    def pid(hwnd):
        value=w.DWORD()
        get_pid(hwnd,c.byref(value))
        return value.value
    def set_text(h,value):
        buf=c.create_unicode_buffer(str(value))
        assert send(h,0xC,0,c.addressof(buf))
    def run_setup(first):
        handle=0
        config_before=configuration()
        proc=subprocess.Popen([setup],cwd=work,creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            handle=wait(lambda: find("SpaceWindLink.Window",SETUP_TITLE),"setup window")
            assert pid(handle)==proc.pid
            edit, directory, save, status = [wait(lambda:get_child(handle,i),str(i)) for i in [101,102,1,301]]
            assert visible(handle) and visible(edit) and visible(directory) and visible(save)
            assert get_child(handle,201) and get_child(handle,202)
            if first:
                verify_appearance(handle,'link',1)
                set_text(edit,work/'不存在')
                previous=text(status)
                _check(post(save,0xF5,0,0))
                wait(lambda:text(status)!=previous,"invalid path feedback",4)
                assert configuration()==config_before
                set_text(edit,wind/'data/stats')
                _check(post(get_child(handle,203),0xF5,0,0))
                wait(lambda:'2026年12月8日' in text(status) or '未完成' in text(status),'check monthly report')
                assert '未找到词频库' in text(status),text(status)
                assert configuration()==config_before
                set_text(directory,install)
                _check(post(save,0xF5,0,0))
                wait(lambda:configuration()!=config_before,'save valid pair')
                result=json.loads(config.read_text('utf-8-sig'))
                assert Path(result['windInputDir'])==wind and Path(result['windInputInstallDir'])==install
            else:
                wait(lambda:text(edit)==str(wind) and text(directory)==str(install),'restore form fields')
                set_text(edit,work/'取消')
            _check(post(handle,0x10,0,0))
            assert proc.wait(8)==0
            if not first:
                assert configuration()==config_before
        finally:
            if proc.poll() is None:
                if handle:post(handle,0x10,0,0)
                try: proc.wait(3)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
    host=0
    last=daily/'Runtime/activity.json'
    try:
        # The root executable must reject a partial installation instead of
        # registering input with a missing peer.
        peer=host_dir/'SpaceNotes/SpaceNotes.exe'
        held=peer.with_suffix('.held')
        assert peer.resolve().is_relative_to(work) and not held.exists()
        peer.rename(held)
        try:
            failed=subprocess.Popen([program],cwd=work,creationflags=subprocess.CREATE_NO_WINDOW)
            # FindWindow can see a dialog before WM_INITDIALOG has built its labels.
            def ready_warning():
                dialog=find('#32770','SpaceTome')
                return dialog if dialog and visible(dialog) and get_child(dialog,65535) else None
            dialog=wait(ready_warning,'incomplete installation warning')
            assert pid(dialog)==failed.pid, "warning from a different process"
            warning=text(get_child(dialog,65535))
            assert 'SpaceNotes' in warning, warning
            _check(post(dialog,0x10,0,0))
            assert failed.wait(8)!=0 and not find("SpaceTome.Host",None)
            assert not (folder/'Trial').exists()
        finally:
            held.rename(peer)
        print("PASS missing module refused before creating the host")
        launch=subprocess.Popen([program],cwd=work,creationflags=subprocess.CREATE_NO_WINDOW)
        # Creating the window precedes Host::listen setting the desktop
        # marker. Require both for every launch, including maintenance restarts.
        prop=_api(u,'GetPropW',w.HANDLE,w.HWND,w.LPCWSTR)
        def active_host():
            hwnd=find("SpaceTome.Host",None)
            return hwnd if hwnd and prop(hwnd,"SpaceTome.Desktop.Enabled") else None
        host=wait(active_host,"host with desktop marker")
        assert launch.poll() is None and launch.pid == pid(host)
        assert not (folder/'Trial').exists()
        wait(last.exists,'service endpoint')
        endpoint=json.loads(last.read_text(encoding='utf8'))
        assert endpoint['url'].startswith('http://127.0.0.1:')
        client=Client(endpoint['url'])
        assert client.get('/health')['pid']==endpoint['pid']
        print("PASS root executable runs the host directly from other directory, Chinese path with spaces, standard system PATH")
        run_setup(True)
        run_setup(False)
        print("PASS setup window, invalid input leaves file untouched, save & reopen, close without saving")
        client.get('/api/activity/refresh?parts=1',{})
        data=client.get('/api/activity/source/windinput')['source']
        assert data['status']=='ok' and len(data['days'])==2
        assert data['displaySettings']['speedFactor']==1.25 and data['displaySettings']['schemaNames']['demo']=='测试'
        print("PASS running Jilu read new data and install paths on refresh without restart")
        initial_host=pid(host)
        proc=subprocess.Popen([tool],cwd=work,creationflags=subprocess.CREATE_NO_WINDOW)
        window=wait(lambda:find("SpaceTransfer.Window",TRANSFER_TITLE),'transfer window')
        wait(lambda:visible(window) and get_child(window,211),"touch bar")
        verify_appearance(window,'transfer',7)
        enabled=_api(u,"IsWindowEnabled",w.BOOL,w.HWND)
        ping=_api(u,"SendMessageTimeoutW",w.LPARAM,w.HWND,w.UINT,w.WPARAM,w.LPARAM,
                  w.UINT,w.UINT,c.POINTER(c.c_size_t))
        def click(id):
            control=get_child(window,id)
            assert control and visible(control),id
            wait(lambda:enabled(control),f"enabled control {id}")
            _check(post(control,0xF5,0,0))
        def hint():
            return text(get_child(window,107))
        def confirmed():
            dialog=wait(lambda:find('#32770',TRANSFER_TITLE),'confirmation dialog')
            assert pid(dialog)==pid(window)
            yes=wait(lambda:visible(dialog) and get_child(dialog,6),'confirmation control ready')
            _check(post(yes,0xF5,0,0))
            wait(lambda:not find('#32770',TRANSFER_TITLE),'confirmation sent')
        def restarted(previous):
            def ready():
                h=active_host()
                if not h or pid(h)==previous or not last.exists():return None
                try:
                    ep=json.loads(last.read_text(encoding='utf8'))
                    app=Client(ep['url'])
                    return (h,app) if app.get('/health')['pid']==ep['pid'] else None
                except (ValueError,OSError):return None
            return wait(ready,"host and service restart",17)
        try:
            click(213)
            wind_window=wait(lambda:find("SpaceWindLink.Window",None),'touch settings shortcut')
            wait(lambda:visible(wind_window),'touch settings visible')
            assert text(get_child(wind_window,101))==str(wind)
            _check(post(wind_window,0x10,0,0))
            wait(lambda:not find("SpaceWindLink.Window",None),'touch settings closed')
            click(205)
            wait(lambda:'生成新资料' in text(get_child(window,208)) and
                 enabled(get_child(window,104)),'second computer mode')
            assert '原始词频' in text(get_child(window,106))
            starter=work/'新电脑 资料'
            starter.mkdir()
            set_text(get_child(window,104),starter)
            click(208)
            confirmed()
            wait(lambda:'已生成 Profile' in hint() or '未完成' in hint(),'secondary profile',24)
            assert '已生成 Profile' in hint(),hint()
            seed=starter/'Profile'
            assert (seed/MAIN).is_file() and (seed/'.space-rust-daily-v1').read_bytes()==marker
            assert not list(seed.rglob('*.exe')) and not list(seed.rglob('*.dll'))
            assert not (seed/'Config').exists() and not list((seed/'Data/SpaceNotes').iterdir())
            with sqlite3.connect((seed/MAIN).as_uri()+'?mode=ro',uri=True) as conn:
                assert conn.execute("SELECT count(*) FROM app_state WHERE key in ('device_first_use','device_replica')").fetchone()==(2,)
                assert conn.execute("SELECT 1 FROM app_state WHERE key='device_installation'").fetchone() is None
            conn.close()
            host,client=restarted(initial_host)
            initial_host=pid(host)
            print('PASS new desktop profile, fresh settings and no original machine identity')
            if '确认合并' not in text(get_child(window,208)):
                click(202)
            wait(lambda:'确认合并' in text(get_child(window,208)) and enabled(get_child(window,104)),'import mode')
            set_text(get_child(window,104),migration)
            click(207)
            wait(lambda:'请核对日期' in hint() or '未完成' in hint(),'import preview')
            assert '请核对日期' in hint(),hint()
            assert writing(client)['words']==100
            # Hold a real write lock after preview. The worker must wait for it,
            # while the private window still answers messages and rejects commands.
            blocker=sqlite3.connect(daily/MAIN)
            try:
                blocker.execute("BEGIN IMMEDIATE")
                click(208)
                confirmed()
                wait(lambda:'常驻服务已暂停' in hint(),'import worker reached the locked database')
                assert not active_host() and not last.exists()
                assert all(not enabled(get_child(window,i)) for i in [104,201,207,208,210,213])
                _check(post(window,0x111,208,0))
                _check(post(window,0x100,27,0))
                _check(post(window,0x10,0,0))
                time.sleep(.15)
                _check(ping(window,0,0,0,2,500,c.byref(c.c_size_t())))
                assert visible(window) and '常驻服务已暂停' in hint()
                assert not find('#32770',TRANSFER_TITLE)
                print("PASS locked DB: responsive window, busy controls, duplicate apply, Esc and close ignored")
            finally:
                blocker.rollback()
                blocker.close()
            wait(lambda:'已核对' in hint() or '未完成' in hint(),'import finished',20)
            assert '已核对' in hint(),hint()
            host,client=restarted(initial_host)
            assert writing(client)['words']==101,writing(client)
            click(203)
            wait(lambda:'撤销' in text(get_child(window,208)),'log/undo')
            # Selecting the most recent import must not undo local edits.
            send(get_child(window,105),0x186,0,0)
            _check(post(window,0x111,105 | (1<<16),get_child(window,105)))
            previous=pid(host)
            click(208)
            confirmed()
            wait(lambda:'撤销完成' in hint() or '未完成' in hint(),'undo finished',20)
            assert '撤销完成' in hint(),hint()
            host,client=restarted(previous)
            assert writing(client)['words']==100
            assert write_day(client,117,writing(client))['mode']=='saved'
            previous=pid(host)
            click(201)
            wait(lambda:'导出本机' in text(get_child(window,208)),'export mode')
            wait(lambda:enabled(get_child(window,104)),'export preview completed')
            # A failed precondition after shutdown must release the service lease
            # and restore both the service and the original paused state.
            _check(post(host,0x8001,103,0))
            wait(lambda:prop(host,"SpaceTome.KeyControl.Paused"),"control paused before failed export")
            assert not prop(host,"SpaceTome.Recorder.Paused")
            _check(post(host,0x8001,119,0))
            wait(lambda:prop(host,"SpaceTome.Recorder.Paused"),"recorder paused separately")
            pending=daily/'Data/SpaceInput/Pending/fixture.json.pending'
            pending.parent.mkdir(exist_ok=True,parents=True)
            with pending.open('xb') as f:f.write(b'{')
            refused=work/'未完成.jilu'
            set_text(get_child(window,104),refused)
            click(208)
            wait(lambda:'未完成' in hint(),'pending batch rejected',20)
            assert '统计尚未完成提交' in hint() and not refused.exists(),hint()
            assert '「运行状态」，点击「保存统计」' in hint(),hint()
            assert '「SpaceTome.exe」' in hint() and '从托盘保存' not in hint(),hint()
            host,client=restarted(previous)
            assert prop(host,"SpaceTome.KeyControl.Paused") and pending.read_bytes()==b'{'
            assert prop(host,"SpaceTome.Recorder.Paused")
            assert writing(client)['words']==117 and enabled(get_child(window,208))
            assert enabled(window) and not find('#32770',TRANSFER_TITLE), 'pending batch must allow direct retry'
            pending.unlink()
            _check(post(host,0x8001,103,0))
            wait(lambda:not prop(host,"SpaceTome.KeyControl.Paused"),"resumed control after failed export")
            assert prop(host,"SpaceTome.Recorder.Paused")
            _check(post(host,0x8001,119,0))
            wait(lambda:not prop(host,"SpaceTome.Recorder.Paused"),"resumed recorder after failed export")
            previous=pid(host)
            print("PASS blocked export kept pending bytes, released lease and restored paused host and service")
            transfer=work/'测试 设备.jilu'
            set_text(get_child(window,104),transfer)
            # Prevent publication on the next launch, without blocking the
            # independent service lease, writer or keyboard pipe.
            block_web = True
            if block_web:
                last.unlink()
                last.mkdir()
            try:
                click(208)
                wait(lambda:'已导出并校验' in hint(),'verified export after rejected attempt',20)
                if block_web:
                    restored = active_host()
                    assert restored and pid(restored) != previous and last.is_dir()
                    restored_pid = pid(restored)
            finally:
                if block_web:
                    last.rmdir()
            host,client=restarted(previous)
            if block_web:
                assert pid(host) == restored_pid
                print('PASS transfer restored recording before web publication')
            assert transfer.is_file() and '已导出并校验' in hint(),hint()
            assert writing(client)['words']==117
            print('PASS transfer: preview / confirm / undo / export / automatic host restart')
            before=client.get('/api/activity/devices')
            previous=pid(host)
            click(209)
            wait(lambda:'设备编号' in hint(),'select device name')
            send(get_child(window,105),0x186,1,0)
            _check(post(window,0x111,105 | (1<<16),get_child(window,105)))
            identity=wait(lambda:next((d['id'] for d in before['devices']
                     if d['id']!=before['local'] and d['id'] in hint()),None),'choose imported device')
            set_text(get_child(window,108),'我的另一台电脑')
            click(208)
            wait(lambda:'已更新显示名称' in hint(),'rename remote device',18)
            host,client=restarted(previous)
            after=client.get('/api/activity/devices')
            assert after['local']==before['local'] and writing(client)['words']==117
            assert any(d['label']=='我的另一台电脑' and d['id']==identity for d in after['devices'])
            print('PASS touch entry and renaming an imported device without changing the ID')
            # The operation can commit even if the local executable later fails
            # to launch. Make only our private copy unavailable during restore.
            click(201)
            wait(lambda:'导出本机' in text(get_child(window,208)) and
                 enabled(get_child(window,104)),'second export ready')
            saved=work/'已导出未恢复.jilu'
            set_text(get_child(window,104),saved)
            held=program.with_suffix('.held')
            assert program.resolve().is_relative_to(work) and not held.exists()
            blocker=sqlite3.connect(daily/MAIN)
            try:
                try:
                    blocker.execute("BEGIN IMMEDIATE")
                    click(208)
                    wait(lambda:'常驻服务已暂停' in hint(),'export worker reached locked database')
                    assert not active_host() and not last.exists()
                    program.rename(held)
                finally:
                    blocker.rollback()
                    blocker.close()
                wait(lambda:'恢复未确认' in hint() or '操作未完成' in hint(),'restart failure reported',20)
                assert '资料操作已完成' in hint() and '勿重复' in hint(),hint()
                assert '「SpaceTome.exe」' in hint(),hint()
                assert saved.is_file() and not active_host()
            finally:
                if held.exists():held.rename(program)
            details=find('#32770',TRANSFER_TITLE)
            if details:
                assert pid(details)==pid(window)
                _check(post(details,0x10,0,0))
                wait(lambda:not find('#32770',TRANSFER_TITLE),'restart error details closed')
            subprocess.Popen([program,'--daily'],cwd=program.parent,creationflags=subprocess.CREATE_NO_WINDOW)
            host,client=restarted(0)
            assert writing(client)['words']==117
            print('PASS completed export distinguished from failed host restart; manual relaunch verified')
            # Use the actual migration tool command with the verified host.
            # Test after the empty-profile and export checks so the synthetic
            # note does not change their independent input fixtures.
            click(212)
            notes=wait(lambda:find("SpaceNotes.Window",None),"companion via transfer")
            wait(lambda:visible(notes) and prop(notes,"SpaceTome.Test.RevealReply"),
                 "host validated notes opened by the transfer command")
            assert active_host()==host and pid(notes)!=pid(window)
            click(212)
            wait(lambda:not find("SpaceNotes.Window",None),"close notes via transfer")
            print("PASS transfer toolbar opens and closes the paired notes through the same host")
        finally:
            post(window,0x10,0,0)
            assert proc.wait(8)==0

        # Add an identifiable write after a known snapshot of the closed synthetic profile.
        _check(post(host,0x8001,108,0))
        wait(lambda:not last.exists() and not find("SpaceTome.Host",None),"stop before changing test identity")
        assert (daily/MAIN).resolve().is_relative_to(work)
        # Restore through the real window while the synthetic recorder is active.
        service=host_dir/'SpaceData/SpaceData.exe'
        def snapshots():
            return {p.parent.name for p in (daily/'Backups').glob('????????-??????-?????????/manifest.json')}
        earlier=snapshots()
        subprocess.run([service,'--daily','--backup'],cwd=service.parent,check=True,timeout=15)
        selected,=snapshots()-earlier
        with sqlite3.connect(daily/MAIN) as db:
            db.execute("INSERT INTO app_state VALUES('recovery_probe','after')")
        db.close()
        subprocess.Popen([program,'--daily'],cwd=program.parent,creationflags=subprocess.CREATE_NO_WINDOW)
        host,client=restarted(0)
        previous=pid(host)
        # A foreign process cannot use the headless worker, even if it can
        # name the executable and supply a correctly framed read request.
        req=json.dumps(dict(scope="Stats",action=dict(Browse=None))).encode()
        rejected=subprocess.run([service,'--daily','--recovery-worker'],cwd=service.parent,
            input=len(req).to_bytes(4,'little')+req,capture_output=True,timeout=8)
        assert rejected.returncode==2 and not rejected.stdout
        def panel_value(name):
            return prop(panel,"SpaceTome.Fixture."+name) or 0
        def press(x,y,width=896):
            box=w.RECT()
            _check(get_rect(panel,c.byref(box)))
            pos=round(x*box.right/width)+(round(y*box.right/width)<<16)
            _check(post(panel,0x201,1,pos))
            _check(post(panel,0x202,0,pos))
            time.sleep(.12)
        def open_launcher():
            _check(post(host,0x8001,190,0))
            launcher=wait(lambda:find("SpaceTome.Launcher",None),"launcher created")
            wait(lambda:visible(launcher) and prop(launcher,"SpaceTome.Fixture.Generation"),"launcher visible")
            assert pid(launcher)==pid(host)
            return launcher
        def open_backups():
            width=wait(lambda:panel_value('LogicalWidth'),'launcher layout ready')
            press(width-46,44,width)
            wait(lambda:panel_value('Dashboard'),'settings from header')
            press(91,645)
            press(508,108)
            wait(lambda:panel_value('RecoveryScope')==1,'embedded backup options')
        def backup_ready(scope,index):
            def ready():
                phase=panel_value("RecoveryPhase")
                assert phase!=6,("backup request failed",scope,index)
                return (phase==2 and panel_value("RecoveryScope")==scope and
                        panel_value("RecoveryVersion")==index and panel_value("RecoveryValid"))
            wait(ready,"selected backup in settings")
        # Read actual pixels, including at 125%, 150% or 200% display scale.
        _api(u, "SetThreadDpiAwarenessContext", w.HANDLE, w.HANDLE)(-4)
        panel=open_launcher()
        open_backups()
        press(795,156)
        backup_ready(4,1)
        index=sorted(snapshots(),reverse=True).index(selected)
        for group in range(index//3):
            press(463,204)
            backup_ready(4,(group+1)*3+1)
        if index%3:
            press(340+212*(index%3),245)
            backup_ready(4,index+1)
        press(801,562)
        wait(lambda:panel_value('RecoveryPhase')==3,'review in same settings panel')
        assert pid(panel)==previous and not find('SpaceTome.Recovery',None)
        assert not find('#32770','备份与恢复 · SpaceTome')
        press(781,481)
        host,client=restarted(previous)
        panel=wait(lambda:find("SpaceTome.Launcher",None),"reopened settings")
        wait(lambda:visible(panel) and panel_value('RecoveryPhase')==5,'receipt in settings')
        assert panel_value('RecoveryScope')==4 and pid(panel)==pid(host)
        assert writing(client)['words']==117
        saved,=(folder/'Recovery').glob('BeforeRestore-*/Profile')
        assert (saved/'.space-rust-daily-v1').read_bytes()==marker
        for root,count in [(daily,0),(saved,1)]:
            assert not (root/'Runtime/RecoveryResult.json').exists()
            with sqlite3.connect((root/MAIN).as_uri()+'?mode=ro',uri=True) as db:
                assert db.execute("SELECT count(*) FROM app_state WHERE key='recovery_probe'").fetchone()==(count,)
            db.close()
        print("PASS isolated worker, in-panel statistics recovery, pre-restore copy, writer restart and receipt")
        _check(post(host,0x8001,108,0))
        wait(lambda:not last.exists() and not find("SpaceTome.Host",None),"stop after recovery")
        fixture="other-installation-fixture"
        db=sqlite3.connect(daily/MAIN)
        try:
            db.execute("INSERT OR REPLACE INTO app_state VALUES('device_installation',?)",(fixture,))
            db.commit()
        finally:
            db.close()

        def identity_prompt():
            p=subprocess.Popen([host_dir/'SpaceData/SpaceData.exe','--daily','--transfer-ui'],
                               cwd=host_dir/'SpaceData',creationflags=subprocess.CREATE_NO_WINDOW)
            d=wait(lambda:find('#32770',TRANSFER_TITLE),'moved installation prompt')
            wait(lambda:visible(d) and get_child(d,6),'identity choice ready')
            h=find('SpaceTransfer.Window',None)
            assert pid(h)==pid(d)==p.pid and '资料复制' in text(get_child(d,65535))
            return p,h,d

        def identity_error(p,expected):
            def error_dialog():
                d=find('#32770',TRANSFER_TITLE)
                return d if d and visible(d) and expected in text(get_child(d,65535)) else None
            d=wait(error_dialog,'identity error after window destruction',18)
            assert pid(d)==p.pid
            assert not find('SpaceTransfer.Window',None),'stale migration window behind the error'
            error=text(get_child(d,65535))
            _check(post(d,0x10,0,0))
            assert p.wait(8)==2
            return error

        proc,window,dialog=identity_prompt()
        _check(post(get_child(dialog,2),0xF5,0,0))
        assert proc.wait(8)==3 and not find('SpaceTransfer.Window',None)
        with pending.open('xb') as f:f.write(b'{')
        proc,window,dialog=identity_prompt()
        _check(post(get_child(dialog,6),0xF5,0,0))
        failure=identity_error(proc,'统计尚未完成提交')
        assert '「SpaceTome.exe」' in failure,failure
        assert '资料操作已完成' not in failure and pending.read_bytes()==b'{'
        pending.unlink()
        print('PASS moved installation cancel and pending failure leave no migration window')

        subprocess.Popen([program,'--daily'],cwd=program.parent,creationflags=subprocess.CREATE_NO_WINDOW)
        host,client=restarted(0)
        proc,window,dialog=identity_prompt()
        blocker=sqlite3.connect(daily/MAIN)
        try:
            try:
                blocker.execute("BEGIN IMMEDIATE")
                _check(post(get_child(dialog,6),0xF5,0,0))
                wait(lambda:'常驻服务已暂停' in hint(),'identity worker reached locked database')
                assert not active_host() and not last.exists()
                program.rename(held)
            finally:
                blocker.rollback()
                blocker.close()
            error=identity_error(proc,'资料操作已完成')
            assert '「SpaceTome.exe」' in error,error
            assert '恢复未确认' in error and '未能打开迁移工具' not in error,error
        finally:
            if held.exists():held.rename(program)
        db=sqlite3.connect((daily/MAIN).as_uri()+'?mode=ro',uri=True)
        try:
            assert db.execute("SELECT value FROM app_state WHERE key='device_installation'").fetchone()[0]!=fixture
        finally:
            db.close()
        print('PASS moved installation committed, failed restart reported without startup error or stale window')

        # Exercise a genuinely selective write in the synthetic installation.
        # No automated input is sent to any interactive station.
        from SpaceData.packed import migrate
        if not (daily/'Settings/SpaceTome.settings').exists():
            migrate(daily,[service,'--daily'])
        documents=daily/'Data/SpaceNotes'
        documents.mkdir(parents=True,exist_ok=True)
        chosen=documents/'摘录甲.md'
        other=documents/'摘录乙.md'
        chosen.write_text('春季草稿',encoding='utf8')
        other.write_text('旧版本',encoding='utf8')
        subprocess.run([service,'--daily','--backup-personal'],cwd=service.parent,check=True,timeout=15)
        subprocess.Popen([program,'--daily'],cwd=program.parent,creationflags=subprocess.CREATE_NO_WINDOW)
        host,client=restarted(0)
        previous=pid(host)
        layout=host_dir/'SpaceLayout/SpaceLayout.exe'
        editor=subprocess.Popen([layout,'--daily'],cwd=layout.parent,creationflags=subprocess.CREATE_NO_WINDOW)
        window=wait(lambda:find("SpaceLayout.Window",None),"layout before preferences restore")
        assert pid(window)==editor.pid
        panel=open_launcher()
        open_backups()
        press(630,156)
        backup_ready(3,1)
        press(801,562)
        wait(lambda:panel_value('RecoveryPhase')==3,'review preferences with layout open')
        press(781,481)
        wait(lambda:panel_value('RecoveryPhase')==6,'running layout refused before shutdown')
        assert pid(active_host())==previous and editor.poll() is None
        _check(post(window,0x10,0,0))
        assert editor.wait(8)==0
        print("PASS settings recovery refuses an open layout before host shutdown")
        press(465,156)
        backup_ready(2,1)
        def review_one():
            buf=c.create_unicode_buffer('摘录甲')
            assert send(get_child(panel,701),12,0,c.addressof(buf))
            wait(lambda:panel_value('RecoveryItems')==1,'filtered note')
            press(332,343)
            assert panel_value('RecoverySelected')==1
            press(803,625)
            wait(lambda:panel_value('RecoveryPhase')==3,'review a single note')
        review_one()
        prior=set((folder/'Recovery').glob('BeforeRestore-*/Profile'))
        # A changed conflict must require confirmation again.
        hidden=chosen.with_suffix('.held')
        chosen.rename(hidden)
        try:
            press(782,531)
            wait(lambda:panel_value('RecoveryPhase')==6,'stale overwrite refused')
            assert pid(active_host())==previous and not chosen.exists()
            assert set((folder/'Recovery').glob('BeforeRestore-*/Profile'))==prior
        finally:
            hidden.rename(chosen)
        chosen.write_text('夏季修订',encoding='utf8')
        other.write_text('保留此版本',encoding='utf8')
        press(795,157)
        backup_ready(4,1)
        press(465,156)
        backup_ready(2,1)
        review_one()
        press(782,531)
        host,client=restarted(previous)
        panel=wait(lambda:find("SpaceTome.Launcher",None),"reopened note settings")
        wait(lambda:visible(panel) and panel_value('RecoveryPhase')==5,'note receipt')
        assert panel_value('RecoveryScope')==2 and pid(panel)==pid(host)
        assert chosen.read_text(encoding='utf8')=='春季草稿'
        assert other.read_text(encoding='utf8')=='保留此版本'
        saved,=set((folder/'Recovery').glob('BeforeRestore-*/Profile'))-prior
        assert (saved/chosen.relative_to(daily)).read_text(encoding='utf8')=='夏季修订'
        assert not (daily/'Runtime/RecoveryResult.json').exists()
        print("PASS selective note recovery, stale overwrite refused, current copy and unselected note preserved")
    finally:
        host=find('SpaceTome.Host',None)
        if host:
            post(host,0x8001,108,0)
            wait(lambda:not last.exists() and not find("SpaceTome.Host",None),"shutdown")

    # Put the transferred profile next to the complete desktop package.
    # Launching twice must keep the transferred device and consume setup once.
    from daily_station import stage_programs
    from first_run_station import identity, launch
    from portable import REQUEST, TICKET
    os.environ["SPACE_TEST_MONITOR"] = "synthetic"
    stage_programs(starter)
    for file in (setup, tool):
        shutil.copyfile(file, starter/file.name)
    (starter/REQUEST).write_bytes(TICKET)
    master = identity(daily)
    staged = identity(seed)
    assert staged[0] == master[0] and staged[1] != master[1]
    with launch(starter,False,'--daily') as (_,client):
        assert writing(client)['words'] == 100
        active = client.get('/api/activity/devices')['local']
        assert active not in (staged[1],master[1])
    assert identity(seed) == (master[0], active)
    with launch(starter,False,'--daily') as (_,client):
        assert client.get('/api/activity/devices')['local'] == active
        assert writing(client)['words'] == 100
    assert identity(daily) == master
    print('PASS new desktop activation, one identity across launches, original host unchanged')


if __name__=="__main__":
    if not __debug__: raise RuntimeError("Unoptimized Python required")
    if len(sys.argv)==2:
        exercise()
    else:
        wait(isolated_host_available, 'another isolated host is still running', timeout=200)
        work=ARTIFACTS/('pairs-transfer-'+uuid.uuid4().hex)
        work.mkdir(parents=True)
        log=work/"result.log"
        try:_launch(sys.executable,['-B',str(Path(__file__).resolve()),str(work)],timeout=130)
        finally:
            if log.is_file():print(log.read_text(encoding='utf8'))
        assert 'PASS running Jilu' in log.read_text(encoding='utf8')
