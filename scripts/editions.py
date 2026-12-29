"""Resolve isolated development outputs, then verify the contents before use."""
from pathlib import Path
import hashlib
import os
import re
import struct
import sys

ROOT = Path(__file__).resolve().parents[1]
EDITIONS = ("Desktop",)
EDITION = os.environ.get("SPACE_EDITION", "Desktop")
if EDITION not in EDITIONS:
    raise ValueError(f"Unknown edition {EDITION}")
TARGET = ROOT / "target" / EDITION
SYMBOLS = os.environ.get("SPACE_SYMBOLS") == "1"
BIN = TARGET / ("stripped" if SYMBOLS else "release")
WEB = ROOT / "web/dist" / EDITION
BUILD_EXES = ("SpaceTome.exe", "SpaceNotes.exe", "SpaceLayout.exe", "SpaceData.exe",
        "SpaceWindLink.exe", "SpaceTransfer.exe", "SpaceMonitor.exe")
EXES = BUILD_EXES


def layout_name(exe):
    digest = pe_section(exe, b".layout")
    if len(digest) != 64 or any(x not in b"0123456789abcdef" for x in digest):
        raise ValueError("Expected a paired SpaceMonitor build")
    return f"SpaceMonitor.Layout-{digest.decode('ascii')}.dll"


def layout_file(folder, worker="SpaceMonitor.exe"):
    path = folder / layout_name(folder / worker)
    if path.resolve() != path or hashlib.sha256(path.read_bytes()).hexdigest() != path.stem.split("-")[-1]:
        raise ValueError("Wrong SpaceMonitor layout component")
    return path


def components(folder):
    return [layout_file(folder)]


def stage_layout(worker=BIN / "SpaceMonitor.exe"):
    if TARGET not in worker.parents or worker.resolve() != worker:
        raise ValueError("Unexpected build target")
    target = worker.parent / layout_name(worker)
    if not target.exists():
        candidate = (BIN / target.name if SYMBOLS else
                     TARGET / "layout/release/space_monitor_layout.dll")
        if candidate.resolve(strict=True) != candidate:
            raise ValueError("Unexpected layout build path")
        data = candidate.read_bytes()
        if hashlib.sha256(data).hexdigest() != target.stem.split("-")[-1]:
            raise ValueError("Rebuild SpaceMonitor with the current layout component")
        with target.open("xb") as out:
            out.write(data)
    print("PASS verified SpaceMonitor layout", layout_file(worker.parent, worker.name).name)


def pe_section(path, section):
    image = path.read_bytes()
    pe, = struct.unpack_from("<I", image, 0x3c)
    if image[pe:pe+4] != b"PE\0\0":
        raise ValueError(f"Expected PE file {path}")
    count, = struct.unpack_from("<H", image, pe+6)
    optional, = struct.unpack_from("<H", image, pe+20)
    first = pe + 24 + optional
    sections = []
    for offset in range(first, first+40*count, 40):
        name, size, _, raw_size, start = struct.unpack_from("<8sIIII", image, offset)
        if name == section.ljust(8, b"\0") and 0 < size <= raw_size and start+size <= len(image):
            sections.append(image[start:start+size])
    if len(sections) != 1:
        raise ValueError(f"Expected one {section!r} section in {path}")
    return sections[0]


def require_native(path, edition=EDITION):
    expected = f"SpaceTome:Edition={edition}\0".encode("ascii")
    if pe_section(path, b".space") != expected:
        raise ValueError(f"Expected {edition} binary, rebuild before testing: {path}")


def require_web(web, edition=EDITION):
    shell = (web / "index.html").read_text("utf8")
    renderer = (web / "src/shared/edition.js").read_text("utf8")
    markers = re.findall(r'<html\b[^>]*\bdata-edition="([^"]+)"', shell)
    flags = re.findall(r"export const PRODUCT_NAME\s*=\s*'([^']+)';", renderer)
    if edition != 'Desktop' or markers != [edition] or flags != ['迹录']:
        raise ValueError(f"Expected {edition} web and renderer, rebuild before testing: {web}")


def verify(names=EXES, binaries=BIN, web=WEB):
    for name in names:
        require_native(binaries / name)
    require_web(web)


if __name__ == "__main__":
    if sys.argv[1:]==["--stage-layout"]:
        stage_layout()
        sys.exit(0)
    names = sys.argv[1:] or EXES
    verify(names)
    print(f"PASS edition {EDITION}: {len(names)} native images, web and saved renderer")
