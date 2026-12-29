"""Exercise the shipped host in a private, non-interactive station, never --desktop."""
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import uuid
from pairs_station import editions, _api, _check, _launch, ROOT, ARTIFACTS, begin
from space_notes_desktop import Child

u = c.WinDLL("user32", use_last_error=True)
post = _api(u, "PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
send = _api(u, "SendMessageW", w.LPARAM, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
find = _api(u, "FindWindowW", w.HWND, w.LPCWSTR, w.LPCWSTR)
child = _api(u, "FindWindowExW", w.HWND, w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR)
get_pid = _api(u, "GetWindowThreadProcessId", w.DWORD, w.HWND, c.POINTER(w.DWORD))
get_style = _api(u, "GetWindowLongW", w.LONG, w.HWND, c.c_int)
get_rect = _api(u, "GetClientRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
get_child = _api(u, "GetDlgItem", w.HWND, w.HWND, c.c_int)
visible = lambda h: h and get_style(h, -16) & 0x10000000

def text(h):
    buf=c.create_unicode_buffer(5000)
    send(h,13,len(buf),c.addressof(buf))
    return buf.value.replace('\r\n','\n').replace('\r','\n')

def edit_font(h):
    """Inspect the selected LOGFONTW of an EDIT in this private window station."""
    data = c.create_string_buffer(92)
    get_object = _api(c.WinDLL("gdi32"), "GetObjectW", c.c_int, w.HANDLE, c.c_int, c.c_void_p)
    handle = send(h, 0x31, 0, 0)
    assert handle and get_object(handle, len(data), data) == len(data), handle
    face = data.raw[28:].decode("utf-16-le").split("\0")[0]
    height = -int.from_bytes(data.raw[:4], "little", signed=True)
    weight = int.from_bytes(data.raw[16:20], "little", signed=True)
    return face, height, weight

def rename_layout(hwnd, mode):
    prop = _api(u, "GetPropW", w.HANDLE, w.HWND, w.LPCWSTR)
    assert prop(hwnd, "SpaceLayout.Window.Mode") == mode
    title = "布局标题已修改 · 独立测试"
    buf = c.create_unicode_buffer(title)
    assert send(hwnd, 0x000C, 0, c.addressof(buf))
    assert text(hwnd) == title

def run():
    work=begin("host")
    _api(u,"SetThreadDpiAwarenessContext",w.HANDLE,w.HANDLE)(-4)
    os.environ['PATH']=str(Path(os.environ['SystemRoot'])/'System32')
    proc=Child(work/"SpaceTome.exe")
    def wait(predicate,label):
        until=time.monotonic()+5
        while time.monotonic()<until:
            if value:=predicate():
                return value
            time.sleep(.03)
        dialog=find("#32770",None)
        raise AssertionError((label,proc.poll(),text(child(dialog,0,"Static",None)) if dialog else ""))
    def lookup(cls):
        h=find(cls,None)
        if h and cls in ('SpaceTome.Host','SpaceTome.Help'):
            pid=w.DWORD()
            get_pid(h,c.byref(pid))
            assert pid.value==proc.pid
        return h
    def click(x,y):
        r=w.RECT()
        _check(get_rect(main,c.byref(r)))
        s=r.right/940
        _check(post(main,0x201,1,round(x*s)+(round(y*s)<<16)))
        _check(post(main,0x202,0,round(x*s)+(round(y*s)<<16)))
        time.sleep(.08)
    def key(vk,down):
        _check(post(edit,0x100 if down else 0x101,vk,1 if down else 0xc0000001))
    def sel():
        v=send(edit,0xb0,0,0)
        return (v&65535,(v>>16)&65535)
    try:
        main=wait(lambda:lookup('SpaceTome.Host'),'window')
        edit=wait(lambda:get_child(main,11),'editor')
        wait(lambda:visible(main) and '这段文字' in text(edit),'init')
        initial=text(edit)
        s,e=sel()
        assert initial[s:e]=='这段文字'
        # Targeted window messages on the private station only. This uses
        # the normal binding and settings path. It never calls SendInput.
        notice=wait(lambda:lookup('SpaceTome.Notice'),'notice surface')
        assert not visible(notice)
        window_rect=_api(u,"GetWindowRect",w.BOOL,w.HWND,c.POINTER(w.RECT))
        def measure():
            r=w.RECT()
            _check(window_rect(notice,c.byref(r)))
            return r.left,r.top,r.right,r.bottom
        def press(prefix,vk,expected):
            start=time.perf_counter()
            if prefix is not None:
                key(prefix,True)
            key(vk,True)
            if prefix is None:
                key(vk,True)  # auto-repeat must not flip the switch again
            key(vk,False)
            if prefix is not None:
                key(prefix,False)
            while time.perf_counter()-start<.45:
                if visible(notice) and text(notice).splitlines()==expected:
                    assert text(edit)==initial and sel()==(s,e)
                    return round(1000*(time.perf_counter()-start),2)
                time.sleep(.002)
            raise AssertionError(('no immediate notice',expected,text(notice)))
        config=work/'Trial/Config/SpaceKeys/keyboard.json'
        assert not config.exists()
        for vk in (124,125,126):
            key(vk, True)
            key(vk, False)
        time.sleep(.1)
        assert text(edit)==initial and sel()==(s,e)
        click(150,120)
        assert text(edit)==initial[:s]+' '+initial[e:]
        click(837,308)
        shutil.copyfile(ROOT/'docs/examples/alice.json',config)
        click(868,120)
        wait(lambda:not visible(notice), 'profile reload')
        print('PASS standard desktop, single space, optional split layout after reload')
        on='右空格第三候选已开启'
        off='右空格第三候选已关闭'
        word='默认按词移动已开启'
        char='默认按词移动已关闭'
        times=[press(32,0x79,[on])]
        r1=measure()
        time.sleep(.06)
        times.append(press(124,0x79,[on,off]))
        r2=measure()
        assert r1[2:]==r2[2:] and r2[1]<r1[1]
        times.append(press(32,0x78,[on,off,word]))
        r3=measure()
        times.append(press(124,0x78,[off,word,char]))
        assert r3==measure() and r3[1]<r2[1]
        assert send(notice,0x84,0,0)==-1
        # A later F10 alert must not inherit earlier dismissal times.
        time.sleep(.48)
        times.append(press(124,0x79,[word,char,on]))
        wait(lambda:visible(notice) and text(notice)==on,"independent deadlines")
        assert measure()==r1
        times.append(press(32,0x79,[on,off]))
        wait(lambda:not visible(notice) and not text(notice),"no deferred notifications")
        assert not visible(notice) and sel()==(s,e)
        print('PASS F10/F9 no queue, each expires separately, latest at bottom, visible state ms',times)
        # Hold each space key across two distinct F10 presses.
        for prefix in (32,124):
            key(prefix,True)
            first=press(None,0x79,[on])
            time.sleep(.06)
            second=press(None,0x79,[on,off])
            key(prefix,False)
            assert measure()==r2
            wait(lambda:not visible(notice) and not text(notice),"held space expiry")
            assert text(edit)==initial and sel()==(s,e)
            print('PASS held prefix, two F10 presses, auto-repeat ignored, visible state ms',prefix,first,second)
        click(844,608)
        wait(lambda:"“这段文字”" in text(edit),"pair")
        assert '“这段文字”' in text(edit),text(edit)
        click(528,511)  # Z
        assert text(edit)==initial,text(edit)
        pairs=('（）','【】','『』','``','‘’','「」','“”')
        for index, pair in enumerate(pairs):
            click(837,308)
            x=145+(2*index+1)*384//len(pairs)
            click(x,608)
            assert text(edit)==initial[:s]+pair[0]+initial[s:e]+pair[1]+initial[e:]
            click(528,511)
            assert text(edit)==initial
            send(edit,0xb1,s,s)
            click(x,608)
            assert text(edit)==initial[:s]+pair+initial[s:]
            assert sel()==(s+1,s+1)
        for prefix in [32,124]:
            click(837,308)
            key(prefix,True)
            key(0xc0,True)  # VK_OEM_3, held for one repeat
            key(0xc0,True)
            key(0xc0,False)
            key(prefix,False)
            wrapped=initial[:s]+'`'+initial[s:e]+'`'+initial[e:]
            wait(lambda:text(edit)==wrapped,'backtick wraps once')
            click(528,511)
            assert text(edit)==initial
        click(837,308)
        click(855,511)
        assert text(edit)==initial[:s]+'：“”'+initial[e:] and sel()==(s+2,s+2)
        print("PASS seven pairs, held backtick, empty caret, literal insertion and single-step undo")
        click(837,308)
        click(575,41)
        card=wait(lambda:lookup("SpaceTome.Help") if visible(lookup("SpaceTome.Help")) else None,'F1')
        click(575,41)
        wait(lambda:not visible(card),'hide help')
        click(200,120)
        config=work/"Trial/Config/SpaceKeys/modes.json"
        click(390,120)
        click(580,120)
        assert json.loads(config.read_text())==dict(word=True,third=True)
        click(417,660)
        assert text(edit)==initial[:s]+' '+initial[e:]
        click(837,308)
        click(567,660)
        click(417,660)
        assert text(edit)==initial[:s]+'3'+initial[e:]
        click(837,308)
        click(95,660)
        assert text(edit)==initial[:s]+initial[e:],(text(edit),sel())
        click(260,660)
        assert text(edit)==initial[:s-1]+initial[e:]
        click(837,308)
        print("PASS F13 simulated candidate visible/hidden and both backspaces")
        click(575,41)
        wait(lambda:visible(card),"reopen help")
        post(card,0x100,27,1)
        wait(lambda:not visible(card),"escape")
        click(765,120)
        click(845,608)
        assert text(edit)==initial
        click(868,120)
        click(845,608)
        assert text(edit)==initial
        click(765,120)
        click(845,608)
        assert '“这段文字”' in text(edit)
        print('PASS F1 status, Esc, modes persisted, disable/reload/enable')
        click(851,308)
        start=initial.index('quick')
        send(edit,0xb1,start,start)
        click(260,365)
        assert sel()==(start-4,start-4),('word left',sel(),start)
        click(390,120)
        click(260,365)
        assert sel()==(start-5,start-5),('char left',sel())
        click(327,461)
        assert sel()==(start-6,start-5),('shift left',sel())
        for word in (False, True):
            if word:click(390,120)
            for prefix in (32,124):
                for leader in ('','D','S','A'):
                    for arrow in 'JL':
                        point=start+2
                        send(edit,0xb1,point,point)
                        sequence=[prefix,*map(ord,leader+arrow)]
                        for vk in sequence:key(vk,True)
                        for vk in reversed(sequence):key(vk,False)
                        by_word = leader=='A' or (leader=='D' and not word) or (leader=='' and word)
                        end=(start if by_word else point-1) if arrow=='J' else (start+6 if by_word else point+1)
                        expected=tuple(sorted((point if leader in ('A','S') else end,end)))
                        wait(lambda:sel()!= (point,point),'RichEdit navigation')
                        assert sel()==expected,(prefix,word,leader,arrow,sel(),expected)
        print('PASS native RichEdit caret and selection cases')
        click(851,308)
        key(prefix,True)
        key(71,True)
        key(prefix,False)
        key(71,False)
        wait(lambda:'“这段文字”' in text(edit),'physical messages')
        print('PASS word, character and selection movements, space prefix + G key messages')
        click(851,308)
        key(32,True)
        key(68,True)
        post(main,0x218,4,0)    # suspend
        post(main,0x218,18,0)   # resume
        time.sleep(.12)
        key(71,True)
        key(71,False)
        wait(lambda:'g' in text(edit)[:e].lower(),'prefix reset on wake')
        click(851,308)
        key(32,True)
        post(main,0x2b1,7,0)    # lock
        post(main,0x2b1,8,0)    # unlock
        time.sleep(.12)
        key(71,True)
        key(71,False)
        wait(lambda:'g' in text(edit)[:e].lower(),'prefix reset on unlock')
        click(851,308)
        print('PASS suspend / wake and session lock / unlock message reset')
        # The station is NOT WinSta0. Test the edit commands there only.
        click(199,511)
        click(309,511)
        assert text(edit)==initial[:s]+initial[e:],(text(edit),sel())
        click(418,511)
        assert text(edit)==initial
        print('PASS isolated clipboard copy, cut and paste')
        click(679,41)
        paper=wait(lambda:lookup("SpaceNotes.Window"),'F2 panel')
        wait(lambda:visible(paper),'paper visible')
        time.sleep(.35)
        click(798,41)
        layout=wait(lambda:lookup("SpaceLayout.Window"),'F7 layout')
        wait(lambda:visible(layout),'layout visible')
        rename_layout(layout, 1)
        subprocess.run([work / 'SpaceLayout.exe'], cwd=work, timeout=5, check=True)
        time.sleep(.3)
        assert lookup("SpaceLayout.Window") == layout and visible(layout)
        print("PASS duplicate practice layout leaves the example windows open")
        click(798,41)
        wait(lambda:not lookup('SpaceLayout.Window'),'F7 toggle')
        click(679,41)
        wait(lambda:not lookup('SpaceNotes.Window'),'F2 toggle')
        print('PASS F2 and F7 companion start and toggle with renamed layout')
        _check(post(main,0x10,0,0))
        assert proc.wait(timeout=4)==0
        assert set(json.loads(config.read_text()).keys())=={'word','third'}
        assert not any(p.suffix.lower() in ('.db','.sqlite','.sqlite3','.ahk','.dll') for p in work.rglob('*'))
        print('PASS release smoke',work.name)
    finally:
        for cls in ('SpaceLayout.Window','SpaceNotes.Window'):
            h=lookup(cls)
            if h:post(h,0x10,0,0)
        if proc.poll() is None:proc.kill()

if __name__=='__main__':
    if not __debug__: raise RuntimeError('Unoptimized Python required')
    if len(sys.argv)==2:
        run()
    else:
        work=ARTIFACTS/('pairs-host-'+uuid.uuid4().hex)
        work.mkdir(parents=True)
        binaries=['SpaceTome.exe','SpaceNotes.exe','SpaceLayout.exe']
        source=editions.BIN
        if len(sys.argv)>2 and sys.argv[1]=='--build':
            assert sys.argv[2] in ('debug','release')
            source=editions.TARGET/sys.argv[2]
        elif len(sys.argv)>2:
            assert sys.argv[1]=='--release'
            source=Path(sys.argv[2]).resolve(strict=True)
            assert source.is_relative_to(ROOT/'.artifacts/packages')
        for file in binaries:
            editions.require_native(source/file)
            shutil.copyfile(source/file,work/file)
        print(work,flush=True)
        try:
            _launch(sys.executable,['-B',str(Path(__file__).resolve()),str(work)])
        finally:
            result=work/'result.log'
            if result.exists():print(result.read_text(encoding='utf-8'))
        assert 'PASS release smoke' in result.read_text(encoding='utf-8')
        for file in binaries:(work/file).unlink()
