"""Package the tested Win64 native tools, local-only web assets, notices and documentation."""
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import hashlib
import shutil
import struct
import os
import re
import subprocess
import sys
import tomllib
import source_bundle
from portable import private_path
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
    for item, source, _, _ in packages:
        key = item["name"]
        slug = source.name
        folder=target/slug
        folder.mkdir(parents=True)
        files=[p for p in source.iterdir() if p.name.lower().startswith(("license","copying","unlicense","notice")) and p.is_file()]
        if not files and key in {"webview2-com","webview2-com-sys","webview2-com-macros"}:
            files=[ROOT/"vendor/webview2/webview2-rs-LICENSE.txt"]
        if not files and key == "clipboard-win":
            files=[ROOT/"vendor/clipboard-win/LICENSE"]
        if not files: raise RuntimeError(f"Missing license for {key}")
        for file in files:
            shutil.copyfile(file,folder/file.name)
    shutil.copyfile(ROOT/"crates/platform/picker/LICENSE-MIT",target/"JFLib-MIT.txt")
    (target/"QcClip").mkdir()
    for name in ("LICENSE", "ORIGIN.md", "PICKER.md", "TWEMOJI-LICENSE.txt", "UNICODE-LICENSE.txt"):
        shutil.copyfile(source_bundle.regular(ROOT/"vendor/qcclip"/name), target/"QcClip"/name)
    shutil.copyfile(ROOT/"vendor/zstd/LICENSE",target/"Zstandard.txt")
    for file in ("LICENSE.txt", "NOTICE.txt"):
        shutil.copyfile(ROOT/"vendor/webview2"/file,target/("WebView2-"+file))
    for name in ("sourcegear.sqlite3-LICENSE.txt", "sourcegear.sqlite3.nuspec"):
        shutil.copyfile(source_bundle.regular(ROOT/"vendor/sqlite"/name), target/name)
    shutil.copytree(DOCS/"rust/licenses",target/"rust/licenses")
    shutil.copyfile(DOCS/"rust/COPYRIGHT-library.html",target/"rust/COPYRIGHT-library.html")
    for name in ("COPYING3","COPYING.RUNTIME","README.txt"):
        shutil.copyfile(DOCS/name,target/"rust"/name)

def verify_color_assets(web):
    expected={"index.html","studio.js","traditional.js","studio.css","iro.min.js","chroma.min.js",
              "NOTICE.txt","iro-LICENSE.txt","chroma-LICENSE.txt"}
    folder=web/"color"
    if not folder.is_dir() or {p.name for p in folder.iterdir()}!=expected:
        raise RuntimeError("Rebuild the offline color editor before packaging")
    for name in expected:
        path=folder/name
        if path.resolve()!=path or not path.is_file() or digest(path)!=digest(ROOT/"web/color"/name):
            raise RuntimeError(f"Unexpected or outdated color editor asset: {name}")

def portable_guide(out, file, guides):
    """Keep links within the unpacked guide and point credits to shipped notices."""
    def link(match):
        label, href = match.groups()
        if href.startswith(("#", "https://", "http://", "mailto:")):
            return match[0]
        path, sep, anchor = href.partition("#")
        target = (file.parent / path).resolve()
        if target.parent == out and target.name in PROJECT_NOTICES:
            target = out / "licenses/SpaceTome" / target.name
        elif target.parent == out / "vendor/qcclip":
            target = out / "licenses/QcClip" / target.name
        if target.is_relative_to(out / "licenses"):
            href = Path(os.path.relpath(target, file.parent)).as_posix() + sep + anchor
        if not target.is_relative_to(out) or (target not in guides and not target.is_file()):
            return label
        return f"[{label}]({href})"
    return re.sub(r"\[([^\]\n]+)\]\(([^)\s]+)\)", link, guides[file])


def stage(source_id):
    """Prepare checked binaries for a local update or a release archive."""
    verify()
    verify_color_assets(WEB)
    version=tomllib.loads((ROOT/"Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    base=ROOT/".artifacts/packages"
    base.mkdir(parents=True,exist_ok=True)
    if base.resolve()!=base: raise RuntimeError("Expected normal staging directory")
    edition = EDITION
    name="SpaceTome-Trial-"+edition+"-"+version+"-win64"
    out=base/name
    number=1
    while out.exists() or (base/(out.name+".zip")).exists():
        number+=1
        out=base/(name+f"-{number}")
    out.mkdir()
    print("Staging",out,flush=True)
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
    loader=ROOT/"vendor/webview2/WebView2Loader.dll"
    if digest(loader)!="31423e905e29c8a40a483e81dae1491990805fa066634d218b35bb96692bef0d":
        raise RuntimeError("WebView2 loader mismatch")
    shutil.copyfile(loader,out/loader.name)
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
            accepted={"color":[".html",".js",".css",".txt"],"src":[".js",".ts"],"assets":[".js",".css",".png",".webp",".txt",".md"],"Render":[".mjs",".txt"]}
            if file.suffix not in accepted.get(rel.parts[0],[]):raise RuntimeError("Unexpected web asset")
        (out/"web"/rel).parent.mkdir(exist_ok=True,parents=True)
        shutil.copyfile(file,out/"web"/rel)
    # Developer links refer to the source tree, which is not shipped.
    usage, marker, _ = (ROOT/"README.md").read_text("utf-8").partition("<!-- source-only -->")
    if not marker or not usage.strip():
        raise RuntimeError("Missing portable README section")
    usage = usage.replace("[迁移资料副本](scripts/migration/README.md)", "按源码 scripts/migration/README.md 迁移资料副本")
    usage = usage.replace("[准备新安装标记和内置项目 ID](scripts/migration/README.md#产品更名)", "按源码 scripts/migration/README.md 准备新安装标记和内置项目 ID")
    guides = {out/"README.md": usage.rstrip()+"\n"}
    (out/"docs").mkdir()
    for file in ("space-keys.md","space-layout.md","pairs.md","space-notes.md","grid.md","jilu.md","devices.md",
                 "space-clip.md","personal-data.md"):
        source=(ROOT/"docs"/file).read_text("utf-8")
        guides[out/"docs"/file] = source.replace("[离线迁移说明](../scripts/migration/README.md)", "源码中的 scripts/migration/README.md")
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
    source_bundle.deliver(base, out/"licenses/SpaceTome", source_id, packages)
    for file in guides:
        file.write_bytes(portable_guide(out, file, guides).encode("utf-8"))
    files=sorted(f for f in out.rglob("*") if f.is_file())
    if any(private_path(f.relative_to(out).as_posix()) for f in files):
        raise RuntimeError("Unexpected private file in package")
    manifest=out/"SHA256SUMS.txt"
    manifest.write_bytes("".join(f"{digest(f)}  {f.relative_to(out).as_posix()}\n" for f in files).encode())
    if (out/"Trial").exists(): raise RuntimeError("Unexpected profile")
    return out


def pack(source_id):
    out = stage(source_id)
    base = out.parent
    edition = EDITION
    manifest = out/"SHA256SUMS.txt"
    files = sorted(f for f in out.rglob("*") if f.is_file())
    subprocess.run([sys.executable,"-B",str(ROOT/"tests/desktop.py"),"--release",str(out)],cwd=ROOT,check=True)
    subprocess.run([sys.executable,"-B",str(ROOT/"tests/daily_station.py"),"--release",str(out)],cwd=ROOT,check=True)
    if set(files)!={f for f in out.rglob("*") if f.is_file()}:raise RuntimeError("Package gained files")
    for line in manifest.read_text("utf-8").splitlines():
        key,rel=line.split("  ",1)
        if digest(out/rel)!=key:raise RuntimeError("Packaged file changed")
    archive=base/(out.name+".zip")
    with ZipFile(archive,mode="x",compression=ZIP_DEFLATED,compresslevel=9) as z:
        for file in files:
            z.write(file, file.relative_to(base))
    with ZipFile(archive) as z:
        if z.testzip() or len(z.namelist())!=len(files): raise RuntimeError("ZIP check failed")
        for path in files:
            if z.read(path.relative_to(base).as_posix())!=path.read_bytes():
                raise RuntimeError("Archive content mismatch")
    print("Verified",archive,digest(archive))
    from portable import distribute
    update = distribute(out, edition)
    fresh = distribute(out, edition, fresh=True)
    subprocess.run([sys.executable, "-B", str(ROOT/"tests/first_run_station.py"),
                    "--packages", str(out), str(fresh), str(update)], cwd=ROOT, check=True)

def sysroot():
    import os
    return Path(os.environ["SystemRoot"])/"System32"

if __name__=="__main__":
    if len(sys.argv) != 2 or not re.fullmatch(r"[0-9a-f]{64}", sys.argv[1]):
        raise SystemExit("Use ./build.ps1 -Package to capture the source before compilation")
    pack(sys.argv[1])
