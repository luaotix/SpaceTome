"""Restore the three pinned runtime files. Ordinary builds only verify local files."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
CURL = ("curl.exe", "-q", "--proto", "=https", "--proto-redir", "=https", "-fLsS", "--retry", "3",
        "--connect-timeout", "15", "--max-time", "360")
NUGET = "https://api.nuget.org/v3-flatcontainer/"
QUICKJS = "79aa85a8208596dc04333e99726c254d43b9e814803f2100ea593341f2c95b0e"
# Destination, upstream URL, archive digest, exact member (if any), runtime digest.
FILES = (
    ("vendor/sqlite/e_sqlite3.dll",
     NUGET + "sourcegear.sqlite3/3.53.4/sourcegear.sqlite3.3.53.4.nupkg",
     "3eb2b0fc0901fbe09b783968b1c1b002eac7878053fe47d309e77d2268010d9a",
     "runtimes/win-x64/native/e_sqlite3.dll",
     "6ad8e149f8ce3ed3716402b4b3a2268ebbdc7b64391b5fafed747e03bb1b9418"),
    ("vendor/webview2/WebView2Loader.dll",
     NUGET + "microsoft.web.webview2/1.0.2210.55/microsoft.web.webview2.1.0.2210.55.nupkg",
     "c0945ddfe38272f10f24673a1cb07b54b018f614eec85d3e830628369039ad3d",
     "runtimes/win-x64/native/WebView2Loader.dll",
     "31423e905e29c8a40a483e81dae1491990805fa066634d218b35bb96692bef0d"),
    ("web/Render/qjs.exe",
     "https://github.com/quickjs-ng/quickjs/releases/download/v0.18.0/qjs-windows-x86.exe",
     QUICKJS, None, QUICKJS),
)


def valid(path, expected):
    if path.resolve() != path:
        raise ValueError(f"Unexpected runtime path: {path.name}")
    if not path.is_file():
        return False
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest() == expected


def prepare(fetch=False, root=ROOT, *, web_only=False):
    cache = root / ".tools/runtime-downloads"
    for dest, url, archive_sha, member, expected in FILES:
        if web_only and not dest.startswith("web/"):
            continue
        output = root / dest
        if valid(output, expected):
            continue
        if not fetch:
            raise ValueError(f"Run ./build.ps1 -Setup to restore {dest}")
        source = cache / url.rsplit("/", 1)[1]
        if not valid(source, archive_sha):
            cache.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=cache) as tmp:
                download = Path(tmp) / "download"
                subprocess.run([*CURL, url, "-o", download], check=True)
                if not valid(download, archive_sha):
                    raise ValueError(f"Upstream digest mismatch: {source.name}")
                download.replace(source)
        if member:
            with ZipFile(source) as package:
                data = package.read(member)
        else:
            data = source.read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"Runtime digest mismatch: {dest}")
        with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
            ready = Path(tmp) / output.name
            ready.write_bytes(data)
            ready.replace(output)
        print("Verified", dest, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fetch", action="store_true", help="restore missing or mismatched files from cache or HTTPS")
    parser.add_argument("--web-only", action="store_true", help="only check or restore the QuickJS renderer")
    args = parser.parse_args()
    prepare(args.fetch, web_only=args.web_only)
