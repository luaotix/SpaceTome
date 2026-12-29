"""Prepare only the installation stamp and launcher references in a fresh staging folder.

The caller owns shutdown, backup, activation, startup and rollback. This converter
never edits the supplied profile, visits a database or opens a user document.
"""
import argparse
import codecs
import json
import re
from pathlib import Path

from names import OLD
from profile_io import MARKER, STAMP, digest, emit, normal, require

LAUNCHER = Path("Config/SpaceKeys/launcher.json")
FROM = OLD["previousProduct"]
TO = STAMP.split(b" ", 1)[0].decode("ascii")
PREVIOUS = FROM.encode("ascii") + STAMP[STAMP.index(b" "):]


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "Duplicate key or colliding project IDs")
        result[key] = value
    return result


def convert(data):
    """Replace references in typed positions. Preserve every unrelated byte."""
    raw = data.decode("utf-8-sig")
    before = json.loads(raw, object_pairs_hook=unique)
    require(isinstance(before, dict), "Invalid launcher configuration")
    old, new = FROM.lower() + ":", TO.lower() + ":"

    def project(value):
        require(isinstance(value, str), "Invalid launcher reference")
        if value.startswith(old):
            require(re.fullmatch("[a-z][a-z0-9.-]*", value[len(old):]), "Invalid project ID")
            return new + value[len(old):]
        return value

    after = before.copy()
    for field in ("Featured", "Pins", "Recent"):
        if field in before:
            values = before[field]
            require(isinstance(values, list), "Invalid launcher list")
            after[field] = [project(v) for v in values]
            require(len(set(after[field])) == len(set(values)), "Colliding launcher references")
    for field in ("Aliases", "Uses", "Choices"):
        if field in before:
            values = before[field]
            require(isinstance(values, dict), "Invalid launcher map")
            if field == "Choices":
                after[field] = {k: project(v) for k, v in values.items()}
            else:
                after[field] = unique((project(k), v) for k, v in values.items())

    def strings(value):
        if isinstance(value, dict):
            for k, v in value.items():
                yield k
                yield from strings(v)
        elif isinstance(value, list):
            for v in value:
                yield from strings(v)
        elif isinstance(value, str):
            yield value

    parts = []
    offset = count = 0
    tokens = re.finditer(r'"(?:[^"\\]|\\.)*"', raw)
    for token, original, changed in zip(tokens, strings(before), strings(after), strict=True):
        if original != changed:
            require(json.loads(token.group()) == original, "JSON string position mismatch")
            parts.extend([raw[offset:token.start()], json.dumps(changed)])
            offset = token.end()
            count += 1
    parts.append(raw[offset:])
    result = "".join(parts)
    require(json.loads(result, object_pairs_hook=unique) == after, "Migration verification failed")
    encoding = "utf-8-sig" if data.startswith(codecs.BOM_UTF8) else "utf-8"
    return result.encode(encoding), count


def stage(profile, output):
    normal(profile)
    require(not output.exists() and output.resolve() == output and
            not output.is_relative_to(profile), "Use a fresh staging directory outside the profile")
    normal(output.parent)
    marker = normal(profile / MARKER)
    require(marker.read_bytes() == PREVIOUS, "Unexpected installation stamp")
    launcher = profile / LAUNCHER
    files = {Path(MARKER): STAMP}
    changes = 0
    if launcher.exists():
        require(normal(launcher).stat().st_size <= 4 * 1024 * 1024, "Launcher file too large")
        files[LAUNCHER], changes = convert(launcher.read_bytes())
    output.mkdir()
    for name, data in files.items():
        path = output / name
        path.parent.mkdir(parents=True, exist_ok=True)
        emit(path, data)
        require(normal(path).read_bytes() == data, "Staged file verification failed")
    return {"references": changes, "files": {str(p): digest(output / p) for p in files}}


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("profile", type=Path)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    print(json.dumps(stage(args.profile.absolute(), args.output.absolute())))
