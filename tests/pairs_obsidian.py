"""Opt-in test. A new, noninteractive station owns both the test vault and clipboard."""
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import time
import urllib.request as http
import pairs_station as station

import websocket

if not __debug__:
    raise SystemExit("Unoptimized Python required")


def wait_for(condition):
    for _ in range(150):
        if condition():
            return
        time.sleep(.08)
    raise TimeoutError('Isolated Obsidian did not reach the required state')


def inspect_editor(process, config, vault, user):
    port_file = config / 'DevToolsActivePort'
    wait_for(port_file.exists)
    assert process.poll() is None
    port = int(port_file.read_text().splitlines()[0])
    origin = '127.0.0.1:' + str(port)
    opener = http.build_opener(http.ProxyHandler({}))

    def pages():
        with opener.open('http://' + origin + '/json/list', timeout=3) as response:
            return [x for x in json.load(response) if x['type'] == 'page'
                    and x['url'].startswith('app://obsidian.md/')]

    wait_for(pages)
    page, = pages()
    url = page['webSocketDebuggerUrl']
    assert url.startswith('ws://' + origin + '/')
    connection = websocket.create_connection(url, suppress_origin=True, timeout=12,
                                             http_no_proxy=['127.0.0.1'])
    counter = 0

    def call(method, **params):
        nonlocal counter
        counter += 1
        connection.send(json.dumps(dict(id=counter, method=method, params=params)))
        while True:
            msg = json.loads(connection.recv())
            if msg.get('id') == counter:
                return msg['result']

    def js(expression):
        return call('Runtime.evaluate', expression=expression, returnByValue=True,
                    awaitPromise=True, userGesture=True)['result'].get('value')

    try:
        wait_for(lambda: js('window.app?.workspace?.layoutReady === true'))
        assert js('app.vault.adapter.basePath') == str(vault)
        wait_for(lambda: js('!!app.vault.getAbstractFileByPath("Fixture.md")'))
        assert js("""(async () => {
          const leaf=app.workspace.getLeaf(false);
          await leaf.openFile(app.vault.getAbstractFileByPath("Fixture.md"));
          const e=leaf.view.editor;
          e.focus();
          e.setSelection({line:0,ch:6},{line:0,ch:10});
          return e.getSelection()==="beta";
        })()""")
        hwnds = []

        @c.WINFUNCTYPE(c.c_bool, c.c_void_p, c.c_void_p)
        def capture(hwnd, param):
            pid, name = c.c_uint32(), c.create_unicode_buffer(256)
            user.GetWindowThreadProcessId(c.c_void_p(hwnd), c.byref(pid))
            if pid.value == process.pid:
                user.GetClassNameW(c.c_void_p(hwnd), name, 256)
                if name.value == 'Chrome_WidgetWin_1':
                    hwnds.append(hwnd)
            return True

        user.EnumWindows(capture, 0)
        hwnd, = hwnds
        user.ShowWindow(hwnd, 5)
        user.SetForegroundWindow(hwnd)
        call('Page.bringToFront')
        js('app.workspace.activeEditor.editor.focus()')
        wait_for(lambda: js('app.workspace.activeEditor?.editor?.hasFocus()'))
        check_space_code(process, hwnd, vault, js, user)
        # Initialise Chromium's private clipboard before timing the input operation.
        assert js('document.execCommand("copy")')
        cases(hwnd, process.pid, js, call)
    finally:
        connection.close()


def check_space_code(process, hwnd, vault, js, user):
    """Observe how Electron translates two WM_KEY pairs. CDP only observes the DOM."""
    # begin('obsidian') already rejected interactive stations. Restrict each
    # message to the synthetic vault's own Chrome_WidgetWin_1 on this desktop.
    assert js('app.vault.adapter.basePath') == str(vault)
    post = station._api(user, 'PostMessageW', w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)

    def send(message, flags):
        pid, name = c.c_uint32(), c.create_unicode_buffer(256)
        assert process.poll() is None
        assert user.GetWindowThreadProcessId(c.c_void_p(hwnd), c.byref(pid))
        assert pid.value == process.pid
        assert user.GetClassNameW(c.c_void_p(hwnd), name, len(name))
        assert name.value == 'Chrome_WidgetWin_1'
        station._check(post(hwnd, message, 0x20, flags))

    assert js("""(() => {
      const editor = app.workspace.activeEditor.editor;
      if (!editor.hasFocus() || editor.getSelection() !== "beta" || window.__spaceTomeProbe) return false;
      const state = () => JSON.stringify([editor.getValue(), editor.listSelections()]);
      const original = state();
      const controller = new AbortController();
      const events = [];
      function capture(event) {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (event.type === "keydown" || event.type === "keyup") {
          events.push([event.type, event.key, event.code]);
        }
      }
      window.__spaceTomeProbe = {
        events,
        unchanged: () => editor.hasFocus() && state() === original,
        close: () => { controller.abort(); delete window.__spaceTomeProbe; }
      };
      for (const type of ["keydown", "keypress", "keyup", "beforeinput"]) {
        window.addEventListener(type, capture, {capture:true, signal:controller.signal});
      }
      return true;
    })()""")
    try:
        for scan in (0, 0x39):
            # Keep VK_SPACE and repeat count fixed. Only bits 16..23 differ.
            flags = 1 | (scan << 16)
            send(0x100, flags)
            send(0x101, flags | 0xc0000000)
            deadline = time.monotonic() + 2
            while time.monotonic() < deadline:
                if js('window.__spaceTomeProbe.events.some(e => e[0] === "keyup")'):
                    break
                time.sleep(.02)
            events = js('window.__spaceTomeProbe.events.splice(0)')
            print(f'Obsidian VK_SPACE scan=0x{scan:02x} count={len(events)} type/key/code={events!r}')
            assert js('window.__spaceTomeProbe.unchanged()'), 'Space probe disturbed the editor'
            if scan == 0x39:
                assert events == [['keydown', ' ', 'Space'], ['keyup', ' ', 'Space']], events
    finally:
        js('window.__spaceTomeProbe.close()')
    print('PASS Obsidian DOM space code with standard scan, editor and selection unchanged')


def cases(hwnd, pid, js, call):
    worker = sp.Popen(station.arguments(sys.argv[2], "obsidian"), stdin=sp.PIPE,
                      stdout=sp.PIPE, stderr=sp.PIPE, encoding="utf8",
                      env=dict(os.environ, PAIR_HWND=str(hwnd), PAIR_PID=str(pid)))

    def send(command):
        worker.stdin.write(command + '\n')
        worker.stdin.flush()

    def stroke(code, key, virtual, modifiers=0):
        for event in ['rawKeyDown', 'keyUp']:
            call('Input.dispatchKeyEvent', type=event, modifiers=modifiers, code=code,
                 key=key, windowsVirtualKeyCode=virtual)

    plain = ('alpha beta gamma', 6, 10)
    try:
        for pair, sample in ([(p, plain) for p in ['“”', '（）', '【】', '『』', '「」', '‘’', '``']] + [
            ('``', ('提交反馈时保留中文', 2, 4)), ('``', ('空位置', 1, 1)),
            ('“”', ('甲**加粗**乙\n丙丁', 1, 10)), ('（）', ('前文中文后文', 2, 4)),
            ('『』', ('甲**加粗**乙', 1, 7)), ('【】', ('倒选一段中文', 2, 5)),
            ('「」', ('空位置', 1, 1)), ('!!', plain)
        ]):
            doc, start, end = sample
            assert js("""(() => {
                const [s,a,b]=""" + json.dumps(sample) + """;
                const e=app.workspace.activeEditor.editor;
                e.setValue(s); e.focus();
                if (s.startsWith('倒选')) e.setSelection(e.offsetToPos(b),e.offsetToPos(a));
                else e.setSelection(e.offsetToPos(a),e.offsetToPos(b));
                return e.getSelection()===s.slice(a,b);
            })()""")
            time.sleep(.15)
            send(pair)
            while True:
                line = worker.stdout.readline()
                if not line:
                    raise RuntimeError(f"case {pair} at {start}..{end} "+worker.stderr.read()[:1200])
                if not line.startswith("PAIR "):
                    continue
                msg = line[5:].strip()
                if msg == 'done':
                    break
                if msg == 'move':
                    js('app.workspace.activeEditor.editor.setSelection({line:0,ch:11},{line:0,ch:16})')
                    time.sleep(.15)
                elif msg == 'empty':
                    assert start == end
                    call('Input.insertText', text=pair)
                    stroke('ArrowLeft', 'ArrowLeft', 37)
                else:
                    assert msg in ('copy', 'paste') and start != end
                    key = 'C' if msg == 'copy' else 'V'
                    stroke('Key' + key, key.lower(), ord(key), 2)
                send('ok')
            wanted = doc if pair == '!!' else doc[:start]+pair[0]+doc[start:end]+pair[1]+doc[end:]
            wait_for(lambda: js('app.workspace.activeEditor.editor.getValue()') == wanted)
            if start == end:
                assert js('app.workspace.activeEditor.editor.getCursor().ch') == start+1
        worker.stdin.close()
        assert worker.wait(timeout=4) == 0, worker.stderr.read()[:1200]
        print('PASS Obsidian 7 pairs, backtick selection and caret, multiline and inline Markdown, Chinese, reversed range, selection change, clipboard')
    finally:
        worker.stdin.close()
        try:
            worker.wait(timeout=4)
        except sp.TimeoutExpired:
            worker.terminate()
            worker.wait(timeout=4)


def run(work):
    user = c.WinDLL('user32', use_last_error=True)
    config = work / 'appdata/obsidian'
    vault = work / 'Synthetic'
    config.mkdir(parents=True)
    if os.getenv('OBSIDIAN_ASAR'):
        asar = Path(os.environ['OBSIDIAN_ASAR']).resolve(strict=True)
        assert asar.name.startswith('obsidian-') and asar.suffix == '.asar'
        shutil.copyfile(asar, config / asar.name)
    (vault / '.obsidian').mkdir(parents=True)
    (vault / 'Fixture.md').write_text('alpha beta gamma\n')
    (vault / '.obsidian/app.json').write_text('{"defaultViewMode":"source"}')
    entry = dict(path=str(vault), ts=int(time.time()*1000), open=True)
    (config / 'obsidian.json').write_text(json.dumps(dict(vaults={'1111222233334444':entry},autoUpdate=False)))
    env = dict(os.environ, APPDATA=str(config.parent), LOCALAPPDATA=str(work/'local'),
               USERPROFILE=str(work/'home'), TEMP=str(work), TMP=str(work))
    exe = Path(os.environ['OBSIDIAN_BINARY']).resolve(strict=True)
    assert exe.name.lower() == 'obsidian.exe'
    cmd = [exe, '--user-data-dir='+str(config), '--disable-gpu', '--disable-background-networking',
           '--disable-updates', '--disable-extensions', '--no-first-run', '--proxy-server=127.0.0.1:1',
           '--remote-debugging-address=127.0.0.1', '--remote-debugging-port=0']
    with sp.Popen(cmd, env=env, stdout=sp.DEVNULL, stderr=sp.DEVNULL, cwd=work) as process:
        try:
            inspect_editor(process, config, vault, user)
        finally:
            @c.WINFUNCTYPE(c.c_bool, c.c_void_p, c.c_void_p)
            def close(hwnd, param):
                pid = c.c_uint32()
                user.GetWindowThreadProcessId(c.c_void_p(hwnd), c.byref(pid))
                if pid.value == process.pid and user.IsWindowVisible(c.c_void_p(hwnd)):
                    user.PostMessageW(c.c_void_p(hwnd), 16, 0, 0)
                return True
            if process.poll() is None:
                user.EnumWindows(close, 0)
                try:
                    process.wait(timeout=4)
                except sp.TimeoutExpired:
                    process.terminate()


if __name__ == '__main__':
    if len(sys.argv) == 1:
        station.isolated(__file__, 'obsidian')
    else:
        run(station.begin('obsidian'))
