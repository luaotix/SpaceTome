"""Read-only independent decoder. These helpers accept synthetic profiles only."""
import base64
import hashlib
import json
from pathlib import Path
import subprocess

OUTPUT = Path(__file__).resolve().parents[2] / ".artifacts"


def decode(profile):
    assert profile.resolve().is_relative_to(OUTPUT.resolve())
    doc = json.loads((profile / "Settings/SpaceTome.settings").read_bytes())
    assert doc['version'] == 1
    data = json.dumps(doc['sections'], sort_keys=True, separators=(',', ':')).encode()
    assert hashlib.sha256(data).hexdigest() == doc['sha256']
    return {k: base64.b64decode(v, validate=True) for k, v in doc['sections'].items()}


class Section:
    def __init__(self, profile, key):
        self.profile = profile
        self.key = key

    def exists(self):
        return self.key in decode(self.profile)

    def read_bytes(self):
        return decode(self.profile)[self.key]

    def read_text(self, encoding):
        return self.read_bytes().decode(encoding)


def migrate(profile, cmd):
    root = profile.resolve()
    assert root.is_relative_to(OUTPUT.resolve()) and root == profile and root != OUTPUT.resolve()
    legacy = root / 'Config'
    assert legacy.is_dir() and legacy.resolve() == legacy
    before = {f.relative_to(legacy).as_posix(): f.read_bytes() for f in legacy.rglob("*") if f.is_file()}
    assert before
    args = [*cmd, '--consolidate-settings']
    run = dict(cwd=root.parent, creationflags=subprocess.CREATE_NO_WINDOW, timeout=12, capture_output=True)
    subprocess.run(args, **run, check=True)
    assert subprocess.run(args, **run).returncode != 0
    # A prior visit to the legacy notes window can leave an empty runtime
    # lock. Keep it in the original tree but never treat it as a preference.
    expected=before.copy()
    if expected.get('SpaceNotes/SpaceNotes.lock')==b'':
        del expected['SpaceNotes/SpaceNotes.lock']
    assert decode(root) == expected
    assert all((legacy / key).read_bytes() == value for key, value in before.items())
    saved = root.parent / ('before-' + root.name)
    assert saved.resolve().parent == root.parent and not saved.exists()
    legacy.rename(saved)
    assert not legacy.exists()
