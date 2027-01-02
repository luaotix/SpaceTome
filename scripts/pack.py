"""Package the tested Win64 native tools, local-only web assets, notices and documentation."""
from pathlib import Path
import hashlib
import json
import shutil
import struct
import os
import re
import subprocess
import sys
import tempfile
import source_bundle
from portable import STAGE_PREFIX, distribute, private_path
from editions import EDITION, BIN, WEB, EXES, SYMBOLS, verify, components

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT/".tools/sdk/share/doc"
PROJECT_NOTICES = ("LICENSE", "EXCEPTIONS.md", "THIRD_PARTY.md", "BRAND.md")

def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream,"sha256").hexdigest()

def dlls(file):
    image=file.read_bytes()
    u32=lambda offset:struct.unpack_from("<I", image, offset)[0]
    u16=lambda offset:struct.unpack_from("<H", image, offset)[0]
    pe=u32(0x3c)
    if image[pe:pe+4]!=b'PE\0\0' or u16(pe+4)!=0x8664 or u16(pe+24)!=0x20b or u16(pe+24+68)!=2:
        raise ValueError(f"Expected Windows x64 GUI binary {file.name}")
    sections=pe+24+u16(pe+20)
    def position(address):
        for i in range(u16(pe+6)):
            offset=sections+40*i
            relative=address-u32(offset+12)
            if 0<=relative<u32(offset+16):
                return u32(offset+20)+relative
        raise ValueError("Bad PE section")
    d=position(u32(pe+24+120))
    while u32(d+12):
        name=position(u32(d+12))
        yield image[name:image.index(b'\0',name)].decode('ascii').lower()
        d+=20

def project_notices(target):
    project = target / "SpaceTome"
    project.mkdir(parents=True)
    for name in PROJECT_NOTICES:
        shutil.copyfile(ROOT / name, project / name)

def notices(target, packages):
    project_notices(target)
    packages=list(packages)
    for item, source, _, _ in packages:
        key = item["name"]
        slug = source.name
        folder=target/slug
        folder.mkdir(parents=True)
        files=[p for p in source.iterdir() if p.name.lower().startswith(("license","copying","unlicense","notice")) and p.is_file()]
        if not files and key == "clipboard-win":
            files=[ROOT/"vendor/clipboard-win/LICENSE"]
        # atomig-macro lives under atomig at the same revision and uses
        # its root license files, omitted from the helper crate archive.
        if not files and key == "atomig-macro":
            parent=next(d for p, d, _, _ in packages if p["name"] == "atomig")
            if json.loads((parent/".cargo_vcs_info.json").read_bytes())["git"] != json.loads((source/".cargo_vcs_info.json").read_bytes())["git"]:
                raise RuntimeError("Review atomig-macro license at new revision")
            files=[p for p in parent.iterdir() if p.name.lower().startswith("license") and p.is_file()]
        if not files: raise RuntimeError(f"Missing license for {key}")
        for file in files:
            shutil.copyfile(file,folder/file.name)
    shutil.copyfile(ROOT/"crates/platform/picker/LICENSE-MIT",target/"JFLib-MIT.txt")
    (target/"avif-decode-3.0.0").mkdir()
    for name in ("LICENSE", "ORIGIN.md"):
        shutil.copyfile(source_bundle.regular(ROOT/"vendor/avif-decode"/name), target/"avif-decode-3.0.0"/name)
    (target/"QcClip").mkdir()
    for name in ("LICENSE", "ORIGIN.md", "PICKER.md", "TWEMOJI-LICENSE.txt", "UNICODE-LICENSE.txt"):
        shutil.copyfile(source_bundle.regular(ROOT/"vendor/qcclip"/name), target/"QcClip"/name)
    shutil.copyfile(ROOT/"vendor/zstd/LICENSE",target/"Zstandard.txt")
    shutil.copyfile(ROOT/"apps/space-tome/view/picker/editor/NOTICE.txt",target/"SpaceColor-NOTICE.txt")
    for name in ("sourcegear.sqlite3-LICENSE.txt", "sourcegear.sqlite3.nuspec"):
        shutil.copyfile(source_bundle.regular(ROOT/"vendor/sqlite"/name), target/name)
    shutil.copytree(DOCS/"rust/licenses",target/"rust/licenses")
    shutil.copyfile(DOCS/"rust/COPYRIGHT-library.html",target/"rust/COPYRIGHT-library.html")
    for name in ("COPYING3","COPYING.RUNTIME","README.txt"):
        shutil.copyfile(DOCS/name,target/"rust"/name)

def stage(source_id, out):
    """Collect trusted inputs in a private, short-lived staging directory."""
    verify()
    if (WEB/"color").exists(): raise RuntimeError("Unexpected legacy color editor")
    if out.resolve() != out:
        raise RuntimeError("Expected normal staging directory")
    print("Staging", out, flush=True)
    for name in EXES:
        src=BIN/name
        modules=set(dlls(src))
        if name=="SpaceData.exe" and "e_sqlite3.dll" not in modules: raise RuntimeError("Wrong SQLite")
        for dll in modules:
            if name=="SpaceData.exe" and dll=="e_sqlite3.dll": continue
            if not dll.startswith(("api-ms-win-","ext-ms-win-")) and not (Path(sysroot())/dll).is_file():
                raise RuntimeError(f"{name} has a non-system import: {dll}")
        print(name,src.stat().st_size," ".join(sorted(modules)),flush=True)
        shutil.copyfile(src,out/name)
    for layout in components(BIN):
        shutil.copyfile(layout,out/layout.name)
    sqlite=ROOT/"vendor/sqlite/e_sqlite3.dll"
    if digest(sqlite)!="6ad8e149f8ce3ed3716402b4b3a2268ebbdc7b64391b5fafed747e03bb1b9418":
        raise RuntimeError("SQLite mismatch")
    shutil.copyfile(sqlite,out/sqlite.name)
    web=WEB
    if digest(web/"Render/qjs.exe")!="79aa85a8208596dc04333e99726c254d43b9e814803f2100ea593341f2c95b0e":
        raise RuntimeError("QuickJS mismatch")
    for file in web.rglob("*"):
        rel=file.relative_to(web)
        if file.resolve()!=file or file.is_symlink():raise RuntimeError("A web link was found")
        if file.is_dir():continue
        if rel != Path("index.html") and rel != Path("Render/qjs.exe"):
            accepted={"src":[".js",".ts"],"assets":[".js",".css",".webp",".txt",".md"],"Render":[".mjs",".txt"]}
            if file.suffix not in accepted.get(rel.parts[0],[]):raise RuntimeError("Unexpected web asset")
        (out/"web"/rel).parent.mkdir(exist_ok=True,parents=True)
        shutil.copyfile(file,out/"web"/rel)
    if SYMBOLS:
        from symbols import verify_stage
        verify_stage(out)
    packages = list(source_bundle.crates())
    notices(out/"licenses", packages)
    for folder, names in (("assets", ("Chart.js-LICENSE.md", "Three.js-LICENSE.txt",
                                      "wordcloud2-LICENSE.txt", "KeyStats-LICENSE.txt")),
                          ("Render", ("QuickJS-LICENSE.txt", "LinkeDOM-LICENSE.txt",
                                      "LinkeDOM-dependencies-LICENSE.txt"))):
        for name in names:
            original = ROOT / "web" / ("src" if folder == "assets" else folder) / name
            if digest(out / "web" / folder / name) != digest(original):
                raise RuntimeError(f"Outdated web license: {name}")
    source_bundle.deliver(out.parent, out/"licenses/SpaceTome", source_id, packages)
    files=sorted(f for f in out.rglob("*") if f.is_file())
    if any(private_path(f.relative_to(out).as_posix()) for f in files):
        raise RuntimeError("Unexpected private file in package")
    manifest=out/"SHA256SUMS.txt"
    manifest.write_bytes("".join(f"{digest(f)}  {f.relative_to(out).as_posix()}\n" for f in files).encode())
    return manifest


def pack(source_id):
    base = ROOT / ".artifacts/packages"
    base.mkdir(parents=True, exist_ok=True)
    if base.resolve() != base:
        raise RuntimeError("Expected normal package directory")
    with tempfile.TemporaryDirectory(dir=base, prefix=STAGE_PREFIX) as temp:
        out = Path(temp)
        manifest = stage(source_id, out)
        verified = manifest.read_bytes()
        files = {f for f in out.rglob("*") if f.is_file()}
        subprocess.run([sys.executable, "-B", str(ROOT/"tests/daily_station.py"),
                        "--release", str(out)], cwd=ROOT, check=True)
        if manifest.read_bytes() != verified or files != {f for f in out.rglob("*") if f.is_file()}:
            raise RuntimeError("Staged files or manifest changed")
        # The allowlist and every staged hash are checked again during packaging.
        archive = distribute(out, EDITION)
        subprocess.run([sys.executable, "-B", str(ROOT/"tests/first_run_station.py"),
                        "--packages", str(out), str(archive)], cwd=ROOT, check=True)


def sysroot():
    import os
    return Path(os.environ["SystemRoot"])/"System32"

if __name__=="__main__":
    if len(sys.argv) != 2 or not re.fullmatch(r"[0-9a-f]{64}", sys.argv[1]):
        raise SystemExit("Use ./build.ps1 -Package to capture the source before compilation")
    pack(sys.argv[1])
