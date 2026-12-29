"""Pair SpaceTome delivery binaries with private DWARF archives, or look up a crash."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import tomllib
from zipfile import BadZipFile, ZIP_DEFLATED, ZipFile

import editions
from debug_image import Image, dump_locations, require, verify_split
from finish_release import checked, digest

ROOT = editions.ROOT
FULL = editions.TARGET / 'diagnostic'
ARCHIVES = ROOT / '.artifacts/symbols'
TOOL = ROOT / 'scripts/symbolize/Cargo.toml'


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def encoded(info):
    return json.dumps(info, sort_keys=True, ensure_ascii=False, indent=2).encode('utf8')


def origin():
    """Record an honest base revision even for a dirty tree or an exported source copy."""
    def git(*args):
        return subprocess.check_output(['git', *args], cwd=ROOT).decode().strip()

    commit = dirty = None
    if (ROOT/'.git').exists():
        commit = git('rev-parse', 'HEAD')
        dirty = bool(git('status', '--porcelain'))
    sources = hashlib.sha256()
    files = [ROOT/name for name in ('Cargo.toml', 'Cargo.lock', 'env.ps1', 'scripts/dlltool.rs')]
    for folder in ('apps', 'crates'):
        files.extend(p for p in (ROOT/folder).rglob('*') if p.is_file())
    for file in sorted(files):
        sources.update(file.relative_to(ROOT).as_posix().encode()+b'\0'+bytes.fromhex(digest(file)))
    version = tomllib.loads((ROOT/'Cargo.toml').read_text('utf8'))['workspace']['package']['version']
    compiler = subprocess.check_output(['rustc', '-vV'], text=True).strip()
    return dict(format=1, version=version, edition=editions.EDITION, git_commit=commit,
                git_dirty=dirty, source_sha256=sources.hexdigest(), rustc=compiler)


def cargo(*args):
    subprocess.run(['cargo', 'build', '--offline', '--locked', '--target-dir', editions.TARGET,
                    '--profile', 'diagnostic', *args], cwd=ROOT, check=True)


def build_reader(examples=False):
    extra = ['--examples'] if examples else []
    cargo('--manifest-path', TOOL, '--bin', 'space-symbolize', *extra)
    return FULL/'space-symbolize.exe'


def archive_name(info):
    require(info['edition'] in editions.EDITIONS and re.fullmatch(r'[\w.+-]+', info['version']),
            'Unexpected archive label')
    return f"SpaceTome-{info['edition']}-{info['version']}-{sha(encoded(info))[:24]}.symbols.zip"


def manifest(z):
    entry = z.getinfo('manifest.json')
    require(entry.file_size < 1024*1024, 'Oversized manifest')
    info = json.loads(z.read(entry))
    names = info['modules']
    require(info['format'] == 1 and info['edition'] in editions.EDITIONS
            and isinstance(names, dict) and 0 < len(names) <= 32
            and all(re.fullmatch(r'(?:[\w-]+\.(?:exe|dll)|SpaceMonitor\.(?:Glass|Layout)-[0-9a-f]{64}\.dll)',
                                 name) for name in names),
            'Invalid symbol manifest')
    expected = {'manifest.json'} | {name+'.dbg' for name in names}
    require(len(z.infolist()) == len(expected) and set(z.namelist()) == expected,
            'Unexpected or duplicate archive members')
    require(len({r['rsds'] for r in names.values()}) == len(names), 'Ambiguous RSDS')
    return info


def debug_data(z, name, record):
    entry = z.getinfo(name+'.dbg')
    require(0 < entry.file_size <= 256*1024*1024, 'Invalid debug image size')
    raw = z.read(entry)
    require(sha(raw) == record['symbol_sha256'] and Image(raw).id == record['rsds'],
            'Symbol hash or RSDS mismatch')
    return raw


def check_pairs(archive, folder, expected):
    with ZipFile(archive) as z:
        require(manifest(z) == expected, 'Archive manifest changed')
        for name, record in expected['modules'].items():
            raw = (folder/name).read_bytes()
            image = Image(raw)
            require(sha(raw) == record['sha256'] and image.id == record['rsds']
                    and image.size == record['image_size'], f'Wrong delivery binary {name}')
            debug_data(z, name, record)


def split(linked, output, archives, metadata, names, simulate=False, components=None):
    """Build both halves from one link. Validate them before publishing an index."""
    for path in (output, archives):
        path.mkdir(parents=True, exist_ok=True)
        checked(ROOT, path)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        records = {}
        pending = work/'pending.zip'
        with ZipFile(pending, 'x', compression=ZIP_DEFLATED, compresslevel=6) as z:
            for name in names:
                original = (components or {}).get(name, linked/name)
                small, debug = work/name, work/(name+'.dbg')
                subprocess.run(['rust-objcopy', '--strip-all', original, small], check=True)
                subprocess.run(['rust-objcopy', '--only-keep-debug', original, debug], check=True)
                image = Image(small.read_bytes())
                verify_split(Image(original.read_bytes()), image, Image(debug.read_bytes()))
                if components and name in components:
                    require(digest(small) == small.stem.split('-')[-1], 'Component digest mismatch')
                records[name] = dict(sha256=digest(small), symbol_sha256=digest(debug),
                                     rsds=image.id, image_size=image.size)
                z.write(debug, debug.name)
            info = dict(metadata, modules=records)
            z.writestr('manifest.json', encoded(info))
        archive = archives/archive_name(info)
        check_pairs(pending, work, info)
        if not archive.exists():
            # Both staging directories are inside the checkout, on the same volume.
            pending.rename(archive)
        checked(ROOT, archive)
        check_pairs(archive, work, info)
        publish = list(names)
        if simulate:
            subprocess.run(['rust-objcopy', '--strip-all', linked/'simulate.exe',
                            work/'simulate.exe'], check=True)
            publish.append('simulate.exe')
        (work/'symbols.json').write_bytes(encoded(info))
        for name in [*publish, 'symbols.json']:
            path = output/name
            if path.exists():
                checked(ROOT, path)
            (work/name).replace(path)
    return archive


def verify_stage(folder=editions.BIN):
    info = json.loads((editions.BIN/'symbols.json').read_bytes())
    expected = set(editions.EXES)
    if editions.EDITION == 'Desktop':
        expected.update(p.name for p in editions.components(folder))
    require(editions.SYMBOLS and info['edition'] == editions.EDITION
            and set(info['modules']) == expected, 'Wrong diagnostic delivery set')
    require({k:v for k,v in info.items() if k != 'modules'} == origin(),
            'Sources or revision changed during the build')
    archive = ARCHIVES/archive_name(info)
    checked(ROOT, archive)
    check_pairs(archive, folder, info)
    web = editions.WEB if folder == editions.BIN else folder/'web'
    editions.verify(binaries=folder, web=web)
    print('PASS paired stripped binaries', editions.EDITION, len(expected),
          archive.name, archive.stat().st_size, digest(archive), flush=True)
    return archive


def build(simulate):
    require(editions.SYMBOLS and editions.BIN == editions.TARGET/'stripped', 'Use build.ps1 -Symbols')
    info = origin()
    cargo('--workspace', '--bins')
    if simulate:
        cargo('-p', 'space-tome', '--bin', 'simulate', '--features', 'synthetic')
    for name in editions.EXES:
        editions.require_native(FULL/name)
    require(info == origin(), 'Sources changed while linking')
    components = {}
    name = editions.layout_name(FULL/'SpaceMonitor.exe')
    original = editions.TARGET / 'layout/diagnostic/space_monitor_layout.dll'
    checked(ROOT, original)
    components[name] = original
    split(FULL, editions.BIN, ARCHIVES, info, (*editions.EXES, *components), simulate, components)
    verify_stage()


def resolve(archive, reader, *, image=None, rvas=(), dump=None, returns=()):
    """A dump identifies its modules by RSDS. Raw offsets require the exact shipped file."""
    require(bool(dump) != bool(image), 'Provide a dump or a stripped image')
    require((dump and not rvas) or (image and rvas and not returns), 'Wrong address mode')
    with ZipFile(archive) as z:
        info = manifest(z)
        records = info['modules']
        if dump:
            exception, locations = dump_locations(dump, returns)
        else:
            data = Path(image).read_bytes()
            pe = Image(data)
            checksum = sha(data)
            require(any(r['sha256'] == checksum and r['rsds'] == pe.id for r in records.values()),
                    'Image hash or RSDS does not match archive')
            locations = [dict(rva=rva, image_size=pe.size, rsds=pe.id) for rva in rvas]
            exception = None
        by_id = {r['rsds']:name for name,r in records.items()}
        for location in locations:
            name = by_id.get(location['rsds'])
            require(name and records[name]['image_size'] == location['image_size'],
                    'No matching RSDS and image size in this archive')
            location['module'] = name
        for name in dict.fromkeys(loc['module'] for loc in locations):
            group = [loc for loc in locations if loc['module'] == name]
            raw = debug_data(z, name, records[name])
            debug = Image(raw)
            require(all(debug.contains_code(loc['rva']) for loc in group), 'Address outside .text')
            # Never load the module or extract an archive-controlled path.
            with tempfile.TemporaryDirectory(dir=ROOT/'.artifacts') as tmp:
                path = Path(tmp)/'image.dbg'
                path.write_bytes(raw)
                rows = json.loads(subprocess.check_output(
                    [reader, path, *(str(loc['rva']) for loc in group)]))
            for loc, row in zip(group, rows, strict=True):
                require(loc['rva'] == row['rva'] and any(f['line'] for f in row['frames']),
                        f"No source position for {name}+{loc['rva']:#x}")
                loc['frames'] = row['frames']
    return dict(edition=info['edition'], version=info['version'], git_commit=info['git_commit'],
                git_dirty=info['git_dirty'], exception=exception, locations=locations)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='action', required=True)
    commands.add_parser('build').add_argument('--simulate', action='store_true')
    commands.add_parser('verify')
    lookup = commands.add_parser('resolve')
    lookup.add_argument('archive', type=Path)
    mode = lookup.add_mutually_exclusive_group(required=True)
    mode.add_argument('--image', type=Path, help='Exact stripped executable')
    mode.add_argument('--dump', type=Path, help='AMD64 .dmp with exception and CodeView records')
    lookup.add_argument('--rva', type=lambda x:int(x, 0), nargs='+', default=(),
                        help='Instruction offsets within the specified executable')
    lookup.add_argument('--return-va', type=lambda x:int(x, 0), nargs='+', default=(),
                        help='Optional return addresses captured in the same run as the dump')
    args = parser.parse_args()
    if args.action == 'build':
        build_reader(examples=True)
        build(args.simulate)
    elif args.action == 'verify':
        verify_stage()
    else:
        (ROOT/'.artifacts').mkdir(exist_ok=True)
        result = resolve(args.archive, build_reader(), image=args.image, dump=args.dump,
                         rvas=args.rva, returns=args.return_va)
        print(json.dumps(result, indent=2, ensure_ascii=False))


if __name__ == '__main__':
    try:
        main()
    except (ValueError, KeyError, OSError, BadZipFile, struct.error, subprocess.CalledProcessError) as error:
        raise SystemExit(f'Symbols: {error}') from error
