"""File boundaries shared by both offline converters."""
import hashlib
import json
import os
from pathlib import Path
import stat

ROOT = Path(__file__).resolve().parents[2]
MAIN = Path("Data/SpaceData/SpaceData.db")
WORDS = Path("Data/SpaceData/WindInput/SpaceData.Words.db")
SESSION = Path("Config/SpaceNotes/Session.json")
MARKER = ".space-rust-daily-v1"
STAMP = b"SpaceTome / installed Rust workspace v1\n"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def normal(path):
    require(path.is_absolute() and path.resolve() == path, "Path contains a link")
    meta = path.lstat()
    require(not meta.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT and
            (stat.S_ISDIR(meta.st_mode) or (stat.S_ISREG(meta.st_mode) and meta.st_nlink == 1)),
            "A regular file or directory is required")
    return path


def digest(file):
    with normal(file).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def emit(path, data):
    with path.open("xb") as file:
        file.write(data)
        file.flush()
        os.fsync(file.fileno())


def encode(obj):
    return json.dumps(obj, ensure_ascii=False, indent=2, allow_nan=False).encode("utf-8")
