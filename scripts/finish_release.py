"""Record disposable test runs; remove them only at release acceptance."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[1]
RUN = re.compile(
    r'(?:(?:pairs-(?:appearance|daily|grid|host|input|native|paper|transfer|obsidian|side|launcher)|'
    r'run|frozen|wind|settings|install|monitor)-)?[a-f0-9]{32}|isolated-\d+-\d+|'
    r'web-(?:sources|input-fixture)-[a-z0-9_]{8}|web-chrome/run-[a-zA-Z0-9_-]{6}|'
    r'pairs-launcher-[a-f0-9]{32} \(1\) 色\+#%|'
    r'screens/(?:studio(?:-edited)?|palace|traditional|spring|nippon)\.png|'
    r'screens/(?:(?:jflib-picker|coords-small)-(?:96|120|144|168|192)|grid-(?:mixed|light|gray|dark|rgb))\.bmp|'
    r'screens/(?:panel(?:-100|-125|-150|-small|-midnight|-late|-dusk|-style|-body|-font|-digits|-items|-detail|-layout|-network|-alerts|-fallback|-controls|-on|-paused|-am|-pm|-night|-hour|-morning|-history|-focus)?|layouts(?:-empty|-compact)?|main|help(?:-narrow|-on|-word)?|notice-(?:message|one|stack|two))\.bmp'
)
PACKAGE = re.compile(r'(?:(?:SpaceTome|SpaceTome-Trial)-Desktop-\d+\.\d+\.\d+-win64|'
                     r'SpaceTome-Desktop-Win10-x64-\d+\.\d+\.\d+-首次使用|'
                     r'SpaceTome-Desktop-Win10-x64-\d+\.\d+\.\d+-仅更新程序)(?:-\d+)?\.zip')
RECEIPT = 'passed-tests.json'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def reject_link(info):
    if stat.S_ISLNK(info.st_mode) or getattr(info, 'st_file_attributes', 0) & 0x400:
        raise ValueError('Refusing to follow a link or junction during cleanup')


def checked(root, path):
    """Reject absolute escapes, links and junctions, including ancestors."""
    if path == root or not path.is_relative_to(root) or '..' in path.parts:
        raise ValueError('Untrusted cleanup path')
    for part in (path, *path.parents):
        if part == root:
            break
        reject_link(part.lstat())
    if path.resolve(strict=True) != path:
        raise ValueError('Unexpected resolved path')


def tree(root, path):
    """Check ancestors once, then walk only normal entries under this path."""
    checked(root, path)
    yield path
    pending = [path] if path.is_dir() else []
    while pending:
        with os.scandir(pending.pop()) as entries:
            for entry in entries:
                reject_link(entry.stat(follow_symlinks=False))
                child = Path(entry.path)
                yield child
                if entry.is_dir(follow_symlinks=False):
                    pending.append(child)


def fingerprint(root, path):
    h = hashlib.sha256()
    for p in sorted(tree(root, path)):
        h.update(p.relative_to(root).as_posix().encode() + b'\0')
        h.update(b'D' if p.is_dir() else b'F' + bytes.fromhex(digest(p)))
    return h.hexdigest()


def runs(root):
    work = root / '.artifacts'
    found = {}
    for parent in (work, work / 'web-chrome', work / 'screens'):
        if parent.exists():
            checked(root, parent)
            for path in parent.iterdir():
                key = path.relative_to(work).as_posix()
                if RUN.fullmatch(key):
                    checked(root, path)
                    found[key] = path.stat().st_mtime_ns
    return found


def receipts(root):
    record = root / '.artifacts' / RECEIPT
    if not record.exists():
        return {}
    checked(root, record)
    return json.loads(record.read_text(encoding='utf-8'))


def record_pass(root, before):
    work = root / '.artifacts'
    passed = receipts(root)
    for key, stamp in runs(root).items():
        if key in before and (not key.startswith('screens/') or before[key] == stamp):
            continue
        path = work / key
        if path.is_dir() and (path / 'failed.png').is_file():
            continue
        passed[key] = fingerprint(root, path)
    if passed:
        temp = work / (RECEIPT + '.tmp')
        with temp.open('x', encoding='utf-8') as stream:
            json.dump(passed, stream, sort_keys=True)
        temp.replace(work / RECEIPT)


def archived_packages(root, archive):
    # Never infer a release or backup location from the checkout's parent.
    if archive is None:
        return
    if (not archive.is_absolute() or not archive.is_dir() or archive.is_relative_to(root)
            or root.is_relative_to(archive)):
        raise ValueError('Choose a separate release archive outside the checkout')
    checked(Path(archive.anchor), archive)
    stage = root / '.artifacts/packages'
    if not stage.is_dir():
        return
    checked(root, stage)
    # Check the actual archived bytes, even if a version was renamed on release.
    manifest = archive / 'SHA256SUMS.txt'
    index = None
    if manifest.is_file():
        checked(archive, manifest)
        index = set(manifest.read_text(encoding='utf-8-sig').splitlines())
    saved = {}
    for p in archive.glob('*.zip'):
        if PACKAGE.fullmatch(p.name):
            checked(archive, p)
            saved.setdefault(p.stat().st_size, []).append(p)
    for p in stage.glob('*.zip'):
        if not PACKAGE.fullmatch(p.name):
            continue
        checked(root, p)
        sha = digest(p)
        if not any((index is None or f'{sha}  {copy.name}' in index) and digest(copy) == sha
                   for copy in saved.get(p.stat().st_size, [])):
            print(f'Keeping unarchived package: {p.name}')
            continue
        folder = p.with_suffix('')
        with zipfile.ZipFile(p) as z:
            if z.testzip() is not None:
                raise ValueError(f'Invalid ZIP: {p.name}')
            if folder.exists():
                entries = list(tree(root, folder))
                local = {f.relative_to(stage).as_posix(): f for f in entries if f.is_file()}
                parents = {p for f in local.values() for p in f.parents}
                if (len(z.namelist()) != len(local) or set(z.namelist()) != set(local)
                        or any(d not in parents for d in entries if d.is_dir())
                        or any(z.read(k) != f.read_bytes() for k, f in local.items())):
                    print(f'Keeping modified staging directory and ZIP: {p.name}')
                    continue
                yield folder
        yield p


EDITIONS = ('Desktop',)


def build_cache(root, path, names, *, legacy):
    checked(root, path)
    entries = []
    for entry in path.iterdir():
        checked(root, entry)
        if legacy and entry.name in EDITIONS and entry.is_dir():
            continue
        entries.append(entry)
    if {p.name for p in entries} <= names and not any(
        p.name.lower() in {'trial', 'trialbrowser', 'trialcolorview', 'profile', 'profiles', 'private', 'backups'}
        or p.suffix.lower() in {'.jilu', '.db', '.sqlite', '.dmp', '.mdmp', '.hdmp', '.dbg', '.zip'}
        for entry in entries for p in tree(root, entry)
    ):
        # Never recursively remove a shared parent. Keep the legacy marker until last.
        if legacy:
            yield from sorted(entries, key=lambda p: p.name in {'CACHEDIR.TAG', 'index.html'})
        else:
            yield path
    else:
        print(f'Keeping build directory with unexpected content: {path.relative_to(root)}')


def plan(root, archive=None):
    for edition in (*EDITIONS, ''):
        target = root / 'target' / edition
        tag = target / 'CACHEDIR.TAG'
        if tag.is_file():
            checked(root, tag)
            if tag.read_bytes().startswith(b'Signature: 8a477f597d28d172789f06886806bc55'):
                names = {'debug', 'release', 'tmp', 'CACHEDIR.TAG', '.rustc_info.json'}
                if edition:
                    # Rebuildable outputs only. Persistent .artifacts/symbols
                    # archives are outside both target and the test-run allowlist.
                    names.update(('diagnostic', 'stripped'))
                    if edition == 'Desktop':
                        for part in ('layout', 'glass'):
                            child = target / part
                            if not child.is_dir():
                                continue
                            checked(root, child)
                            marker = child / 'CACHEDIR.TAG'
                            if marker.is_file():
                                checked(root, marker)
                                if marker.read_bytes().startswith(b'Signature: 8a477f597d28d172789f06886806bc55'):
                                    names.add(part)
                yield from build_cache(root, target, names, legacy=not edition)
        web = root / 'web/dist' / edition
        if (web / 'index.html').is_file():
            yield from build_cache(root, web, {'index.html', 'assets', 'Render', 'src', 'color'}, legacy=not edition)
    work = root / '.artifacts'
    present = runs(root)
    for key, expected in receipts(root).items():
        if key in present:
            if fingerprint(root, work / key) == expected:
                yield work / key
            else:
                print(f'Keeping changed test output: {key}')
    yield from archived_packages(root, archive)


def footprint(root):
    """Report what is left, without making any new path eligible for removal."""
    totals = {}
    for folder in ('target', '.artifacts', 'web/dist'):
        base = root / folder
        if not base.exists():
            continue
        checked(root, base)
        for item in base.iterdir():
            try:
                size = sum(p.stat().st_size for p in tree(root, item) if p.is_file())
            except (ValueError, OSError):
                print(f'Not measured: {item.relative_to(root)}')
                continue
            totals[item.relative_to(root).as_posix()] = size
    return totals


def finish(root, apply, archive=None):
    candidates = list(plan(root, archive))
    summary = {}
    for path in candidates:
        name = path.relative_to(root).parts[0]
        if name == '.artifacts' and path.parent.name == 'packages':
            name = 'archived packages'
        size = sum(p.stat().st_size for p in tree(root, path) if p.is_file())
        summary[name] = summary.get(name, 0) + size
    print('Cleanup' if apply else 'Preview', len(candidates), 'items', f'{sum(summary.values()) / 2**20:.2f} MiB')
    for name, size in summary.items():
        print(f'  {name}  {size / 2**20:.2f} MiB')
    if not apply:
        totals = footprint(root)
        print(f"Current target, .artifacts and web/dist (before cleanup): {sum(totals.values()) / 2**20:.2f} MiB")
        for key, size in sorted(totals.items(), key=lambda pair: -pair[1])[:12]:
            if size >= 2**20:
                print(f"  {key}  {size / 2**20:.2f} MiB")
        return
    for path in candidates:
        checked(root, path)
        if path.is_dir():
            shutil.rmtree(path)
        else:
            path.unlink()
    for p in (root / 'target', root / 'web/dist',
              root / '.artifacts/screens', root / '.artifacts/web-chrome', root / '.artifacts/packages'):
        if p.is_dir():
            checked(root, p)
            if not any(p.iterdir()):
                p.rmdir()
    record = root / '.artifacts' / RECEIPT
    if record.exists():
        checked(root, record)
        record.unlink()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['snapshot', 'passed', 'preview', 'finish'])
    parser.add_argument('--archive', type=Path, help='Explicit, read-only release directory for ZIP comparison')
    args = parser.parse_args()
    action = args.action
    if action == 'snapshot':
        print(json.dumps(runs(ROOT)))
    elif action == 'passed':
        record_pass(ROOT, json.load(sys.stdin))
    else:
        finish(ROOT, action == 'finish', args.archive)
