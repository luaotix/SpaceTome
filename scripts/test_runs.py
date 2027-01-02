"""Owned, short-lived outputs of one test invocation. No filesystem-wide sweep."""
import argparse
import atexit
import ctypes
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import shutil
import sys
import time
import uuid
import zipfile

from finish_release import ROOT, checked, digest, tree

ENV = "SPACE_TEST_RUN"
ID = re.compile("[0-9a-f]{12}")
RECORD = re.compile(r"\d{8}T\d{12}-[0-9a-f]{12}\.zip")
LIMIT = 64 * 2**20
COUNT = 20
MAX_REPORT = 2**20
STAMP = 'SpaceTome test run v1'


def _dir(root, relative):
    here = root
    for part in Path(relative).parts:
        here = here / part
        here.mkdir(exist_ok=True)
        checked(root, here)
    return here


def owned(root, key):
    if not ID.fullmatch(key):
        raise ValueError('Expected a test run ID')
    d = root / '.artifacts/runs' / key
    checked(root, d / 'owner.json')
    meta = json.loads((d / 'owner.json').read_text('utf8'))
    if (meta['format'], meta['key'], meta['workspace']) != (STAMP, key, str(root)):
        raise ValueError('Unknown test output owner')
    return d, meta


def _alive(pid):
    if not isinstance(pid, int) or pid <= 0:
        return True
    if os.name == 'nt':
        kernel = ctypes.WinDLL('kernel32', use_last_error=True)
        kernel.OpenProcess.restype = ctypes.c_void_p
        handle = kernel.OpenProcess(0x100000, 0, pid)  # SYNCHRONIZE
        if not handle:
            return ctypes.get_last_error() != 87  # access denied means keep
        try:
            return kernel.WaitForSingleObject(ctypes.c_void_p(handle), 0) != 0
        finally:
            kernel.CloseHandle(ctypes.c_void_p(handle))
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def begin(root, pid, label):
    area = _dir(root, '.artifacts/runs')
    for previous in area.iterdir():
        if not ID.fullmatch(previous.name) or not (previous / 'owner.json').is_file():
            continue
        try:
            _, info = owned(root, previous.name)
            if not _alive(info['pid']):
                finish(root, previous.name, 'interrupted')
        except (ValueError, KeyError, OSError) as e:
            print(f'Protected test output {previous.name}: {e}', file=sys.stderr)
    key = uuid.uuid4().hex[:12]
    d = area / key
    d.mkdir()
    checked(root, d)
    meta = dict(format=STAMP, key=key, workspace=str(root), pid=pid, label=label,
                started=datetime.now(timezone.utc).isoformat())
    with (d / 'owner.json').open('x', encoding='utf8') as f:
        json.dump(meta, f)
    # Keep the exact .artifacts parent required by the private window station.
    (d / '.artifacts').mkdir()
    return key


def output():
    """Direct Python test entry points share one root with their workers."""
    key = os.getenv(ENV)
    if not key:
        key = begin(ROOT, os.getpid(), Path(sys.argv[0]).name)
        os.environ[ENV] = key
        atexit.register(finish, ROOT, key, 'standalone')
    d, _ = owned(ROOT, key)
    path = d / '.artifacts'
    checked(ROOT, path)
    return path


def _rotate(root, folder):
    # Only retire receipts written by this module. A report is not a path list.
    used = count = 0
    for p in sorted(folder.iterdir(), reverse=True):
        if not RECORD.fullmatch(p.name):
            continue
        try:
            checked(root, p)
            with zipfile.ZipFile(p) as z:
                if z.comment != STAMP.encode():
                    continue
            used += p.stat().st_size
            count += 1
            if count > COUNT or used > LIMIT:
                p.unlink()
        except (OSError, ValueError, zipfile.BadZipFile):
            continue


def _save(root, folder, meta, work, files):
    stamp = datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S%f')
    path = folder / f"{stamp}-{meta['key']}.zip"
    tmp = path.with_suffix('.tmp')
    with zipfile.ZipFile(tmp, 'x', compression=zipfile.ZIP_DEFLATED, compresslevel=2) as z:
        z.comment = STAMP.encode()
        programs, images = {}, []
        reports = 0
        for f in files:
            rel = f.relative_to(work).as_posix()
            # Never copy the test profile, a browser cache or an arbitrary file.
            if (rel == 'steps.jsonl' or re.fullmatch(r'pairs-[^/]+/result\.log', rel) or
                    re.fullmatch(r'pairs-appearance-[0-9a-f]{32}/comparison\.csv', rel) or
                    re.fullmatch(r'(run-[0-9a-f]{32}/performance|input-comparison-[0-9a-f]{32}|web-chrome/run-[^/]+/report)\.json', rel)):
                if rel == 'steps.jsonl' or reports < 2 * MAX_REPORT:
                    with f.open('rb') as handle:
                        handle.seek(max(0, f.stat().st_size - MAX_REPORT))
                        content = handle.read(MAX_REPORT)
                    z.writestr(rel, content)
                    reports += len(content)
            elif (re.fullmatch(r'pairs-launcher-[^/]+/(?:Modules/(?:Space\w+|Jilu/color)/)?(?:Space\w+\.exe|studio\.(?:css|js))', rel)
                  or re.fullmatch(r'pairs-clip-(?:(?:browser|images)-)?[0-9a-f]{32}/(?:SpaceTome\.exe|Modules/SpaceData/SpaceData\.exe)', rel)
                  or re.fullmatch(r'pairs-transfer-[0-9a-f]{32}/桌面 工具/(?:SpaceTome\.exe|Modules/SpaceData/SpaceData\.exe)', rel)):
                programs[rel] = digest(f)
            elif (re.fullmatch(r'screens/(?:launch-nord|panel-network|layouts|panel|studio|main|clip|clip-keys|clip-fault|clip-emoji|clip-symbols|clip-tones|clip-phrases|clip-collection|clip-batch|clip-editor|clip-pinned|clip-popup|clip-confirm|clip-general|clip-scope|clip-large|clip-context|clip-reserved|clip-conflict|clip-prefix|clip-slots|clip-light|clip-capture|clip-registered|clip-more|clip-positions|clip-multiple|clip-apps|clip-wide|clip-image-menu|clip-light-keys|clip-files|clip-default|clip-cards|clip-image-preview|clip-long-preview|clip-icons|clip-rich|clip-custom|clip-display|clip-narrow|clip-zoom|wake-diagnostics|profile-backups|profile-budget|profile-text-minimum)\.(?:bmp|png)', rel)
                  or re.fullmatch(r'screens/launch-desk-(?:home-100|pins|recent|search|custom)\.bmp', rel)
                  or re.fullmatch(r'screens/clip-(?:link|host|module|open-(?:link|narrow|menu|folder)|save-to|batch-save-to|compact|emoji-wide|kaomoji(?:-add|-user|-menu)?|alpha(?:-card|-zoom)?)\.png', rel)
                  or re.fullmatch(r'screens/clip-(?:colors|color-preview|color-menu|native-color|rich-tint|slots-extra|slots-4|position-menu|restore-setting|navigation|dark|tools-narrow|tools-icons|badge-editor|label-icons|collection-menu)\.png', rel)
                  or re.fullmatch(r'screens/clip-(?:history-order|move-top|drag-to-group|markdown-(?:card|preview|source))\.png', rel)
                  or re.fullmatch(r'screens/clip-(?:images(?:-narrow|-export)?|storage(?:-narrow|-privacy|-rules|-fault)?|animated-(?:card|preview)|avif-cover|image-receipt|manage-storage)\.png', rel)
                  or re.fullmatch(r'screens/clip-(?:dark-storage-(?:before|after)|dark-images|light-(?:images|storage)|glass-(?:images-\d{2,3}|storage|privacy))\.png', rel)
                  or rel == 'screens/recovery-notes.png'
                  or re.fullmatch(r'web-chrome/run-[^/]+/(?:failed|clipboard|clipboard-mobile|clipboard-source)\.png', rel)):
                images.append(f)
        # A bounded set of representative frames, even on high-DPI displays.
        examples = {'clip-module.png', 'clip-host.png', 'clip-history-order.png', 'clip-drag-to-group.png', 'clip-markdown-preview.png',
                    'clip-colors.png', 'clip-rich-tint.png', 'clip-slots-extra.png', 'clip-restore-setting.png',
                    'clip-compact.png', 'clip-icons.png', 'clip-zoom.png', 'profile-text-minimum.png', 'clip-navigation.png',
                    'clip-tools-narrow.png', 'clip-tools-icons.png', 'clip-label-icons.png', 'clip-badge-editor.png',
                    'clip-animated-preview.png', 'clip-animated-card.png', 'clip-image-receipt.png', 'clip-avif-cover.png',
                    'clip-images-narrow.png', 'clip-storage.png', 'clip-storage-privacy.png', 'clip-manage-storage.png',
                    'clip-open-link.png', 'clip-open-folder.png', 'clip-open-narrow.png', 'clip-open-menu.png',
                    'clip-collection-menu.png', 'clip-dark.png', 'clip-alpha-zoom.png', 'recovery-notes.png'}
        for f in sorted(images, key=lambda p: (p.name != 'failed.png', p.name != 'launch-nord.bmp',
                                                p.name != 'launch-desk-home-100.bmp', p.name not in examples, p)):
            if f.stat().st_size <= 16 * MAX_REPORT and z.fp.tell() < 4 * MAX_REPORT:
                z.write(f, f.relative_to(work).as_posix())
        meta['programs'] = programs
        z.writestr('result.json', json.dumps(meta, ensure_ascii=False, indent=2))
    tmp.rename(path)
    _rotate(root, folder)
    return path


def finish(root, key, status):
    d, meta = owned(root, key)
    work = d / '.artifacts'
    if {p.name for p in d.iterdir()} - {'owner.json', '.artifacts'}:
        raise ValueError('Unexpected entries alongside test output')
    files = [f for f in tree(root, work) if f.is_file()] if work.exists() else []
    meta.update(status=status, ended=datetime.now(timezone.utc).isoformat(),
                files=len(files), bytes=sum(f.stat().st_size for f in files))
    dest = _save(root, _dir(root, '.artifacts/checks'), meta, work, files)
    for delay in (0, .1, .3, 1., 2.):
        time.sleep(delay)
        try:
            if work.exists():
                # Recheck after any retry. Never apply cleanup to arbitrary siblings.
                for _ in tree(root, work):
                    pass
                shutil.rmtree(work)
            (d / 'owner.json').unlink()
            d.rmdir()
            break
        except OSError:
            if delay == 2.:
                raise
    print(f"Test {status}: removed {meta['files']} files, {meta['bytes']/2**20:.1f} MiB; evidence {dest.relative_to(root)}", file=sys.stderr)
    return dest


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('action', choices=('begin', 'finish'))
    p.add_argument('value')
    p.add_argument('label')
    p.add_argument('--cache', action='store_true')
    args = p.parse_args()
    if args.action == 'begin':
        print(begin(ROOT, int(args.value), args.label))
    else:
        finish(ROOT, args.value, args.label)
        if args.cache:
            from build_cache import trim
            trim(ROOT)
