"""Bound generated Rust intermediate objects, leaving deliverables in place."""
import os
import re
import shutil
from contextlib import ExitStack

from finish_release import checked, tree

# Shared by all device, component and boundary-test build directories.
LIMIT = 2 * 1024**3
TARGETS = ('', 'boundaries', 'Desktop', 'Desktop/glass', 'Desktop/layout')
PROTECT = {'trial', 'trialbrowser', 'trialcolorview', 'private', 'profile', 'backups', '.git'}
SUFFIXES = {'.zip', '.jilu', '.db', '.sqlite', '.sqlite3', '.dmp', '.mdmp', '.hdmp',
            '.dbg', '.pdb', '.ps1', '.py', '.patch', '.diff', '.md'}


def artifacts(root, profile):
    # Cargo's private build/<package>/<hash> directory, not the output tree.
    build = profile / 'build'
    if not build.is_dir():
        return
    checked(root, build)
    for crate in build.iterdir():
        checked(root, crate)
        if not crate.is_dir() or not re.fullmatch(r'[\w-]+', crate.name):
            continue
        for unit in crate.iterdir():
            if not re.fullmatch('[0-9a-f]{16}', unit.name):
                continue
            checked(root, unit)
            if not unit.is_dir() or {p.name for p in unit.iterdir()} - {'fingerprint', 'out', 'run'}:
                continue
            entries = list(tree(root, unit))
            stamp = unit / 'fingerprint/invoked.timestamp'
            if not stamp.is_file() or not (unit / 'out').is_dir():
                continue
            if any(p.name.lower() in PROTECT or p.suffix.lower() in SUFFIXES for p in entries):
                continue
            yield stamp.stat().st_mtime_ns, sum(p.stat().st_size for p in entries if p.is_file()), unit


def trim(root, limit=LIMIT):
    # The caller holds build.lock. Also respect direct cargo invocations.
    units = []
    with ExitStack() as stack:
        for target in TARGETS:
            for mode in ('release', 'debug', 'diagnostic'):
                base = root / 'target' / target / mode
                lock = base / '.cargo-build-lock'
                if not lock.is_file():
                    continue
                checked(root, lock)
                if os.name == 'nt':
                    import msvcrt
                    try:
                        f = stack.enter_context(lock.open('r+b'))
                        msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
                    except OSError:
                        print(f'Busy cache: {base.relative_to(root)}')
                        continue
                units.extend(artifacts(root, base))
        total = sum(size for _, size, _ in units)
        current = total
        for _, size, unit in sorted(units):
            if current <= limit:
                break
            for _ in tree(root, unit):
                pass
            try:
                shutil.rmtree(unit)
                current -= size
            except PermissionError:
                print(f'Busy unit: {unit.relative_to(root)}')
        print(f'Rust build cache {current/2**20:.1f} MiB, reclaimed {(total-current)/2**20:.1f} MiB')
