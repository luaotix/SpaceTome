"""Collect the reviewed working tree and pinned source archives for one build."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib
import urllib.request
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED, ZIP_STORED

from editions import ROOT, EDITION, SYMBOLS

CACHE = ROOT / ".tools/source-cache"
TARGET = "x86_64-pc-windows-gnu"
TOP = {"Cargo.toml", "Cargo.lock", "README.md", "AGENTS.md", "LICENSE", "EXCEPTIONS.md",
       "THIRD_PARTY.md", "BRAND.md", "build.ps1", "env.ps1", "CHANGELOG.md", ".gitattributes", ".gitignore"}
TREES = {"apps", "crates", "web", "scripts", "tests", "vendor", "docs"}
# Required build and guide inputs can be checked before their first commit.
REQUIRED = TOP | {"scripts/source_bundle.py", "scripts/source-inputs.json",
                  "scripts/device_snapshot.py", "scripts/guide/example.json"}
EXTENSIONS = set("rs toml lock ps1 py js cjs mjs ts json yaml md txt ahk cs css html sql "
                 "svg webp ico manifest nuspec tsv".split())
BINARY = {"apps/space-tome/clip/catalog/glyphs.bin"}
# Configuration, dictionary and statistical exports may have ordinary source
# extensions. Require review even if someone forcibly stages an ignored file.
DATA_INPUTS = {"crates/core/shortcut-actions.json", "scripts/guide/example.json",
               "scripts/sdk.json", "scripts/source-inputs.json", "docs/examples/alice.json",
               "web/package.json", "web/tests/WritingStats.template.json", "web/tsconfig.json",
               "web/pnpm-lock.yaml", "apps/space-tome/clip/catalog/emoji.tsv",
               "apps/space-tome/clip/catalog/symbols.tsv", "apps/space-tome/clip/catalog/kaomoji.tsv",
               "apps/space-tome/view/picker/editor/colors.tsv"}


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def regular(path):
    if path.resolve() != path or not path.is_file():
        raise ValueError(f"Expected an ordinary source file: {path.name}")
    return path


def project_files(root):
    def names(*args):
        data = subprocess.check_output(["git", "ls-files", "-z", *args], cwd=root)
        return set(data.decode("utf8").split("\0")) - {""}

    if not (root / ".git").exists():
        raise ValueError("Package from a Git checkout so source paths can be verified")
    unknown = names("--others", "--exclude-standard", "--", *sorted(TREES)) - REQUIRED
    if unknown:
        raise ValueError("Review untracked source files before packaging: " + ", ".join(sorted(unknown)))
    tracked = names("--cached", "--", *sorted(TREES)) - names("--deleted")
    for name in sorted(tracked | REQUIRED):
        path = root / name
        if (any(part.casefold() in {"profile", "profiles", "firstrun", "backups", ".git", "node_modules",
                                   "target", "dist", ".tools", ".artifacts", "private", "trial", "archive",
                                   "desktop", "settings", "config", "modules", "deploy", "trialbrowser",
                                   "trialcolorview", "data", "logs", "backup", "experiments"}
                for part in path.relative_to(root).parts)
                or path.name.casefold().startswith(".env")
                or (path.suffix.casefold() in {".json", ".yaml", ".tsv"} and name not in DATA_INPUTS)
                or (path.suffix[1:] not in EXTENSIONS and name not in TOP | BINARY
                    and path.name not in {"LICENSE", "LICENSE-MIT", ".gitignore"})):
            raise ValueError(f"Review unexpected source path: {name}")
        yield name, regular(path)


def snapshot(root):
    return {name: sha(path) for name, path in project_files(root)}


def fingerprint(files):
    return hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()


def inputs(fetch=False):
    lock = json.loads((ROOT / "scripts/source-inputs.json").read_text("utf8"))
    for name, item in lock.items():
        path = CACHE / name
        if not path.resolve().is_relative_to(CACHE) or path.resolve() != path:
            raise ValueError(f"Invalid source cache path: {name}")
        if not path.exists() and fetch:
            path.parent.mkdir(exist_ok=True, parents=True)
            with urllib.request.urlopen(item["url"], timeout=60) as response:
                data = response.read(64 * 1024 * 1024)
            if hashlib.sha256(data).hexdigest() != item["sha256"]:
                raise ValueError(f"Upstream source changed: {name}")
            with path.open("xb") as output:
                output.write(data)
        if not path.is_file():
            raise FileNotFoundError(f"{name} missing. Run python -B scripts/source_bundle.py prepare --fetch")
        yield "upstream/" + name, regular(path), item["sha256"]


def crates():
    # Cargo also resolves optional packages not shown by "cargo tree" (e.g. zlib-rs).
    # A clean cache needs their archives even when no code is linked from them.
    registry = ROOT / ".tools/cargo/registry"
    workspaces = [ROOT]
    if SYMBOLS:
        workspaces.append(ROOT / "scripts/symbolize")
    seen = {}
    for folder in workspaces:
        args = ["cargo", "metadata", "--format-version=1", "--locked", "--offline",
                "--filter-platform", TARGET]
        packages = json.loads(subprocess.check_output(args, cwd=folder))["packages"]
        lock = tomllib.loads((folder / "Cargo.lock").read_text("utf8"))
        locked = {(p["name"], p["version"]): p for p in lock["package"]}
        for meta in packages:
            if not meta["source"]:
                continue
            key = meta["name"], meta["version"]
            entry = locked[key]
            if (entry["source"] != "registry+https://github.com/rust-lang/crates.io-index"
                    or entry["source"] != meta["source"] or not meta["license"]):
                raise ValueError(f"Review source and license for {key}")
            if key in seen:
                if seen[key] != entry["checksum"]:
                    raise ValueError(f"Inconsistent lockfiles for {key}")
                continue
            seen[key] = entry["checksum"]
            source = regular(Path(meta["manifest_path"])).parent
            if source.parent.parent != registry / "src" or source.name != "-".join(key):
                raise ValueError(f"Unexpected registry location for {key}")
            archive = registry / "cache" / source.parent.name / (source.name + ".crate")
            yield entry, source, regular(archive), meta["license"]


def dependencies(packages, fetch=False):
    for entry, _, archive, _ in packages:
        yield "crates/" + archive.name, archive, entry["checksum"]
    yield from inputs(fetch)


def inventory(packages):
    rows = ["名称\t版本\t上游许可表达式\t许可目录\t源码 SHA-256\t上游\t源码下载"]
    for entry, folder, _, license_id in packages:
        name, version = entry["name"], entry["version"]
        rows.append("\t".join([name, version, license_id, folder.name, entry["checksum"],
                               f"https://crates.io/crates/{name}/{version}",
                               f"https://static.crates.io/crates/{name}/{folder.name}.crate"]))
    return ("\n".join(rows) + "\n").encode("utf8")


def write_archive(destination, entries, metadata):
    # Stable timestamps make repeated builds of identical inputs share a source ZIP.
    with ZipFile(destination, "w") as bundle:
        for name, file, checksum in entries:
            data = regular(file).read_bytes()
            if hashlib.sha256(data).hexdigest() != checksum:
                raise ValueError(f"Source checksum mismatch: {name}")
            mode = ZIP_DEFLATED if name.startswith("Development/") else ZIP_STORED
            bundle.writestr(ZipInfo(name), data, compress_type=mode)
        for name, data in metadata.items():
            bundle.writestr(ZipInfo(name), data)
    with ZipFile(destination) as bundle:
        if bundle.testzip() or len(bundle.namelist()) != len(set(bundle.namelist())):
            raise ValueError("Invalid source archive")


def release_commit(version, files):
    """Only advertise a release when its tag exports these exact build inputs."""
    tag = f"refs/tags/v{version}^{{commit}}"
    ref = subprocess.run(["git", "rev-parse", "--verify", "--quiet", tag], cwd=ROOT,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if ref.returncode:
        return None
    commit = ref.stdout.decode("ascii").strip()
    archive = subprocess.check_output(["git", "archive", "--format=zip", commit], cwd=ROOT)
    with ZipFile(io.BytesIO(archive)) as z:
        exported = {p.filename: hashlib.sha256(z.read(p)).hexdigest()
                    for p in z.infolist() if not p.is_dir()}
    return commit if exported == files else None


def source_notice(version, commit, expected):
    header = (f"SpaceTome {version} · Windows x64\n"
              f"工程内容 SHA-256  {expected}\n\n")
    if not commit:
        return header + "本地构建，未匹配发行标签。请向提供程序的人索取对应源码和构建说明。\n"
    repo = "https://github.com/luaotix/SpaceTome"
    return (header + f"对应源码（免费获取）\n{repo}/archive/{commit}.zip\n\n"
            f"构建说明\n{repo}/blob/{commit}/docs/development.md#对应源码交付\n\n"
            "Rust 依赖的下载地址和 SHA-256 见同目录 RUST-DEPENDENCIES.tsv。\n"
            "其他第三方源码和素材的下载地址与 SHA-256 见以下清单。\n"
            f"{repo}/blob/{commit}/scripts/source-inputs.json\n")


def deliver(base, project, expected, packages):
    files = snapshot(ROOT)
    if fingerprint(files) != expected:
        raise ValueError("Source changed during build. Rebuild before packaging.")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf8"))["workspace"]["package"]["version"]
    entries = [("Development/" + name, ROOT / name, digest) for name, digest in files.items()]
    entries.extend(dependencies(packages))
    command = "./build.ps1 -Setup" + (" -Symbols" if SYMBOLS else "")
    table = inventory(packages)
    info = (f"SpaceTome {version} · {EDITION} · {TARGET}\n工程内容 SHA-256  {expected}\n"
            f"在 Development 目录中运行 {command}\n"
            "环境要求和依赖还原见 Development/README.md 和 Development/docs/development.md。\n"
            "crates 目录保存本次构建的 Rust 依赖原包，upstream 保存第三方源码和表情输入。\n"
            "文件校验值见 SHA256SUMS.txt。首次安装工具链和构建依赖需要联网。\n")
    metadata = {"BUILD.txt": info.encode(), "RUST-DEPENDENCIES.tsv": table}
    hashes = [f"{value}  {name}\n" for name, _, value in entries]
    hashes.extend(f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in metadata.items())
    metadata["SHA256SUMS.txt"] = "".join(hashes).encode()
    with tempfile.TemporaryDirectory(dir=base) as temp:
        candidate = Path(temp) / "source.zip"
        write_archive(candidate, entries, metadata)
        digest = sha(candidate)
        target = base / f"SpaceTome-Source-{version}-{digest[:16]}.zip"
        if target.exists():
            if sha(regular(target)) != digest:
                raise ValueError("Existing source ZIP has different contents")
        else:
            candidate.rename(target)
    pointer = source_notice(version, release_commit(version, files), expected)
    (project / "SOURCE.txt").write_bytes(pointer.encode())
    (project / "RUST-DEPENDENCIES.tsv").write_bytes(table)
    print("Verified local source archive", target, digest)
    return target


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["prepare"])
    parser.add_argument("--fetch", action="store_true", help="download missing pinned source inputs")
    options = parser.parse_args()
    for name, path, expected in dependencies(crates(), options.fetch):
        if sha(path) != expected:
            raise ValueError(f"Incorrect source archive: {name}")
    print(fingerprint(snapshot(ROOT)))
