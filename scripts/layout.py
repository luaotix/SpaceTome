"""Build and verify the shared taskbar component before SpaceMonitor."""
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

from editions import ROOT, SYMBOLS, TARGET

SOURCE = ROOT / "crates/monitor-win"


def test_manifest(source, output, env):
    def header(size, kind, index):
        return struct.pack("<IIHHHHIHHII", size, 32, 65535, kind, 65535, index, 0, 0, 0, 0, 0)

    data = (source / "tests.manifest").read_bytes()
    res = output / "tests.res"
    res.write_bytes(header(0, 0, 0) + header(len(data), 24, 1) + data + bytes(-len(data) % 4))
    flags = "CARGO_ENCODED_RUSTFLAGS"
    env[flags] = "\x1f".join([env[flags], "-C", "link-arg=" + str(res)])


def component(test):
    part = "layout"
    source = SOURCE / "xaml"
    output = TARGET / part
    inputs = [source / name for name in ("tap.rs", part + ".rs", "contract.rs")]
    inputs.extend([SOURCE / "xaml/recovery.rs", SOURCE / "xaml/tap_core.rs"])
    inputs.extend([SOURCE / "glass/contract.rs", SOURCE / "glass/glass.rs"])
    digest = hashlib.sha256()
    for path in inputs:
        digest.update(path.read_text("utf8").encode("utf8"))
    revision = digest.hexdigest()[:15]
    env = dict(os.environ)
    env["SPACE_" + part.upper() + "_REV"] = revision
    manifest = source / "Cargo.toml"
    args = ["--manifest-path", manifest, "--locked", "--offline", "--target-dir", output]
    profile = "diagnostic" if SYMBOLS else "release"

    def run(*cmd):
        subprocess.run(cmd, check=True, env=env, stdout=sys.stderr)

    run("cargo", "build", "--profile", profile, *args)
    if test:
        run("cargo", "fmt", "--manifest-path", manifest, "--", "--check")
        run("rustfmt", "--edition", "2021", "--check", SOURCE / "xaml/tap_core.rs")
        test_manifest(SOURCE / "glass", output, env)
        run("cargo", "test", *args, "--", "--test-threads=1")
    dll = output / profile / f"space_monitor_{part}.dll"
    if dll.resolve(strict=True) != dll:
        raise ValueError("Unexpected component build path")
    if SYMBOLS:
        # Embed the digest of the deliverable, never the unstripped image.
        with tempfile.TemporaryDirectory(dir=output) as tmp:
            small = Path(tmp) / dll.name
            run("rust-objcopy", "--strip-all", dll, small)
            data = small.read_bytes()
    else:
        data = dll.read_bytes()
    return revision, hashlib.sha256(data).hexdigest()


def prepare(test):
    print(*component(test))


if __name__ == "__main__":
    prepare("--test" in sys.argv)
