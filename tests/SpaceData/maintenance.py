"""Run maintenance only in isolated profiles and compare SQLite snapshots."""
import sqlite3
import subprocess
from collections import Counter
from contextlib import closing

from server import ROOT, SERVER


def historical_copy(path):
    """Historical comparisons consume an explicit offline copy in this checkout."""
    candidate = path.absolute()
    if (candidate == ROOT / "private" or not candidate.is_relative_to(ROOT / "private")
            or candidate.resolve(strict=True) != candidate or not candidate.is_dir()):
        raise ValueError("Expected an isolated historical copy under private/")
    return candidate


def reference_project(folder):
    """The separately supplied historical workspace contains the C# project."""
    project = folder.resolve(strict=True) / "Next"
    if not project.is_dir() or project.resolve(strict=True) != project:
        raise ValueError("Expected the Next project in the supplied reference workspace")
    return project


def open_readonly(path):
    return closing(sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True))


def run_maintenance(profile, *args, success=True):
    path = profile.resolve()
    if not any(path != root and path.is_relative_to(root)
               for root in (ROOT / ".artifacts", ROOT / "private")):
        raise ValueError("Expected an isolated profile")
    result = subprocess.run(
        [SERVER, "--profile", path, *args],
        capture_output=True,
        creationflags=subprocess.CREATE_NO_WINDOW,
        timeout=60,
    )
    if (result.returncode == 0) != success:
        raise RuntimeError(f"maintenance failed {args[0]} {result.returncode}")
    return result.stdout.decode("utf-8").strip()


def assert_tables_match(before, after):
    """Compare shared tables, allowing new tables added by a later schema."""
    for (table,) in before.execute(
        "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'"
    ):
        assert table.replace("_", "").isalnum()
        query = f'SELECT * FROM "{table}"'
        if Counter(before.execute(query)) != Counter(after.execute(query)):
            raise AssertionError("table mismatch " + table)
