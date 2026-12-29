"""Exercise the stripped self-test pair and the actual delivery images on Windows x64."""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/'scripts'))
import editions
import symbols
from debug_image import dump_locations

HERE = Path(__file__).resolve().parent
PROBE = 'trace_probe.exe'
BRIDGE = 'trace_bridge.dll'


def rejected(operation):
    try:
        operation()
    except ValueError:
        return
    raise AssertionError('Unexpectedly accepted mismatched diagnostic data')


def expect(row, module, checks):
    source = HERE/('bridge.rs' if module == BRIDGE else 'probe.rs')
    lines = source.read_text('utf8').splitlines()
    assert row['module'] == module and row['rva'] > 0
    assert len(row['frames']) == len(checks), row
    for frame, (name, marker) in zip(row['frames'], checks, strict=True):
        assert frame['function'].split('::')[-1] == name, frame
        assert Path(frame['file']).resolve() == source, frame
        assert 0 < frame['line'] <= len(lines)
        assert marker in lines[frame['line']-1], frame


def probe(work, reader, product):
    folder = work/'stripped'
    archive = symbols.split(symbols.FULL/'examples', folder, work/'private', symbols.origin(),
                            [PROBE, BRIDGE])
    # No user arguments, secrets, user profiles or out-of-process targets.
    env = {k:v for k,v in os.environ.items() if k.upper() in ('SYSTEMROOT','WINDIR','SYSTEMDRIVE')}
    env.update(TEMP=str(work), TMP=str(work), PATH=str(Path(env['SYSTEMROOT'])/'System32'))
    result = subprocess.run([folder/PROBE, '--self-test'], cwd=folder, env=env, timeout=40,
                            stdout=subprocess.PIPE, check=True, creationflags=subprocess.CREATE_NO_WINDOW)
    pcs = [int(s,16) for s in result.stdout.splitlines()]
    assert len(pcs) == 3
    dump = folder/'probe.dmp'
    detail = symbols.resolve(archive, reader, dump=dump, returns=pcs)
    assert detail['exception'] == 0x80000003
    fault, leaf, bridge, caller = detail['locations']
    expect(fault, PROBE, [('inline_site','CHECK_EXCEPTION'), ('probe_leaf','CHECK_INLINE')])
    expect(leaf, PROBE, [('inline_site','RtlCaptureStackBackTrace('), ('probe_leaf','CHECK_INLINE')])
    expect(bridge, BRIDGE, [('trace_bridge_call','CHECK_BRIDGE')])
    expect(caller, PROBE, [('probe_caller','CHECK_CALLER')])
    assert fault['rva'] != leaf['rva'] and fault['base'] == leaf['base'] != bridge['base']
    for pc, item in zip(pcs, (leaf, bridge, caller)):
        assert pc == item['base'] + item['rva'] + 1
    raw = symbols.resolve(archive, reader, image=folder/PROBE, rvas=[fault['rva'],leaf['rva']])
    assert [x['frames'] for x in raw['locations']] == [fault['frames'],leaf['frames']]
    for item in detail['locations']:
        chain = ' <- '.join(f"{f['function']} {Path(f['file']).name}:{f['line']}" for f in item['frames'])
        print(f"{item['module']}+{item['rva']:#x} {item['rsds']} {chain}")
    print('PASS stripped x64 MiniDumpWriteDump exception, inline chain and live EXE/DLL/EXE stack')

    # Correct file name and RSDS, wrong bytes. Reject before trying to look up the offset.
    with (folder/PROBE).open('ab') as stream:
        stream.write(b'changed')
    rejected(lambda: symbols.resolve(archive, reader, image=folder/PROBE, rvas=[fault['rva']]))
    rejected(lambda: symbols.resolve(product, reader, dump=dump))
    rejected(lambda: symbols.resolve(archive, reader, image=folder/BRIDGE, rvas=[0]))
    rejected(lambda: symbols.resolve(archive, reader, dump=dump, returns=[0]))
    broken = work/'bad.zip'
    with ZipFile(archive) as source, ZipFile(broken,'x',compression=ZIP_DEFLATED) as target:
        for member in source.namelist():
            data = source.read(member)
            target.writestr(member, data + b'changed' if member == PROBE+'.dbg' else data)
    rejected(lambda: symbols.resolve(broken, reader, dump=dump))
    invalid = work/'bad.dmp'
    invalid.write_bytes(b'MDMP' + bytes(28))
    rejected(lambda: dump_locations(invalid))
    print('PASS rejected changed EXE, mismatched archive, invalid PC, damaged symbols and missing streams')


def resources(path):
    """Read resources through the OS loader without executing module initialization."""
    kernel = c.WinDLL('kernel32', use_last_error=True)

    def api(name, result, *args):
        fn = getattr(kernel, name)
        fn.argtypes, fn.restype = args, result
        return fn

    ptr = c.c_void_p
    load = api('LoadLibraryExW', ptr, w.LPCWSTR, ptr, w.DWORD)
    release = api('FreeLibrary', w.BOOL, ptr)
    find = api('FindResourceW', ptr, ptr, ptr, ptr)
    size = api('SizeofResource', w.DWORD, ptr, ptr)
    read = api('LoadResource', ptr, ptr, ptr)
    lock = api('LockResource', ptr, ptr)
    module = load(str(path), None, 0x02 | 0x20)  # AS_DATAFILE | AS_IMAGE_RESOURCE
    if not module:
        raise c.WinError(c.get_last_error())

    def resource(kind, number):
        item = find(module, number, kind)
        assert item
        length = size(module, item)
        addr = lock(read(module, item))
        assert addr and length
        return c.string_at(addr, length)

    try:
        files = ROOT/'apps/space-notes'
        assert resource(24, 1) == (files/'SpaceNotes.manifest').read_bytes()
        group = resource(14, 1)
        ico = (files/'SpaceNotes.ico').read_bytes()
        count, = struct.unpack_from('<H', ico, 4)
        assert count and group[:6] == ico[:6] and len(group) == 6+14*count
        for i in range(count):
            index = 6+16*i
            entry = group[6+14*i:6+14*(i+1)]
            assert entry[:12] == ico[index:index+12]
            n, offset = struct.unpack_from('<II', ico, index+8)
            ordinal, = struct.unpack_from('<H', entry, 12)
            assert resource(3, ordinal) == ico[offset:offset+n]
        print('PASS stripped notes Win32 manifest, icon group and', count, 'icon images')
    finally:
        if not release(module):
            raise c.WinError(c.get_last_error())


def component_symbols(archive, reader):
    # Read the export table directly. Do not load a taskbar component or
    # contact Explorer during a diagnostic build.
    for file in editions.components(editions.BIN):
        raw = file.read_bytes()
        pe = symbols.Image(raw)

        def at(rva):
            for key, (start, length, _, _) in pe.layout.items():
                if start <= rva < start + length:
                    return pe.sections[key][rva-start:]
            raise AssertionError("Invalid export RVA")

        coff, = struct.unpack_from('<I', raw, 60)
        directory, = struct.unpack_from('<I', raw, coff + 24 + 112)
        count, code, names, ordinals = struct.unpack_from('<IIII', at(directory), 24)
        i = next(i for i in range(count)
                 if at(struct.unpack_from('<I', at(names), i*4)[0]).startswith(b'DllGetClassObject\0'))
        index, = struct.unpack_from('<H', at(ordinals), i*2)
        address, = struct.unpack_from('<I', at(code), index*4)
        result = symbols.resolve(archive, reader, image=file, rvas=[address])
        row = result['locations'][0]
        assert row['module'] == file.name and any(frame['line'] for frame in row['frames'])
        print('PASS offline component symbols', file.name)


def main():
    if not __debug__ or not editions.SYMBOLS:
        raise RuntimeError('Run build.ps1 -Symbols with unoptimized Python')
    archive = symbols.verify_stage()
    reader = symbols.FULL/'space-symbolize.exe'
    resources(editions.BIN/'SpaceNotes.exe')
    if editions.EDITION == 'Desktop':
        component_symbols(archive, reader)
    with tempfile.TemporaryDirectory(dir=ROOT/'.artifacts') as tmp:
        probe(Path(tmp), reader, archive)


if __name__ == '__main__':
    main()
