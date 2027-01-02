"""Check each member on its own, including build and test dependencies."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import editions

APPS = {"space-notes", "space-layout", "space-launchers", "space-tome", "space-data", "space-monitor"}
LIBS = {"space-theme", "space-keys", "space-layout-core", "space-core", "space-protocol", "space-platform", "space-storage", "space-transport", "space-monitor-core", "space-monitor-win"}
LOCK = ["--offline", "--locked"]
# Approved direct crates include optional, target-specific, build and test edges.
# Keep the transitive checks below as well, including Windows through an alias.
PURE = {
    # Only the launcher and layout viewer request the optional embedded WebP decoder.
    "space-theme": {"serde", "serde_json", "image-webp"},
    "space-core": {"anyhow", "chrono", "serde", "serde_json", "sha2"},
    "space-protocol": {"space-core", "sha2"},
    "space-monitor-core": {"anyhow", "chrono", "serde", "serde_json"},
}


def cargo(*args, cwd=ROOT):
    return subprocess.check_output(["cargo", *args, *LOCK], cwd=cwd, encoding="utf-8")


def check_pure(name, direct, resolved):
    added = direct - PURE[name]
    assert not added, (name, "unreviewed direct dependencies", sorted(added))
    system = {d for d in resolved if d.startswith("windows") or d in {"space-platform", "space-storage"}}
    assert not system, (name, "system dependencies", sorted(system))


def check_pure_examples():
    check_pure("space-theme", {"image-webp"}, {"image-webp", "quick-error", "byteorder-lite"})
    check_pure("space-core", {"serde"}, {"serde", "serde_core"})
    for direct, resolved in [({"new-crate"}, set()), ({"serde"}, {"windows-sys"}),
                             ({"serde"}, {"space-platform"})]:
        try:
            check_pure("space-core", direct, resolved)
        except AssertionError:
            continue
        raise AssertionError(("accepted forbidden dependency", direct, resolved))


def boundaries():
    # Cargo unifies features when querying the entire workspace. Ask for each
    # package separately to see what a standalone build actually requires.
    meta = json.loads(cargo("metadata", "--format-version=1", "--no-deps"))
    assert {p["name"] for p in meta["packages"]} == APPS | LIBS
    for manifest in ("crates/monitor-win/xaml", "scripts/symbolize", "tests/boundaries"):
        standalone = json.loads(cargo("metadata", "--format-version=1", "--no-deps",
                                      "--manifest-path", manifest + "/Cargo.toml"))
        assert len(standalone["packages"]) == 1
        assert standalone["packages"][0]["license"] == "GPL-3.0-only", manifest
    for p in meta["packages"]:
        name = p["name"]
        assert p["license"] == "GPL-3.0-only", name
        rows = cargo("tree", "-p", name, "--prefix", "none", "--format", "{p}", "--all-features")
        deps = {row.split()[0] for row in rows.splitlines()} - {name}
        forbidden = set(APPS)
        if name != "space-data":
            forbidden.update(["axum", "rusqlite", "libsqlite3-sys"])
        if name not in ("space-data", "space-monitor", "space-tome", "space-transport"):
            forbidden.update(["tokio", "space-transport"])
        if name in PURE:
            check_pure(name, {d["name"] for d in p["dependencies"]}, deps)
            lib = next(t for t in p["targets"] if t["kind"] == ["lib"])
            assert Path(lib["src_path"]) == ROOT / "crates" / name.removeprefix("space-") / "lib.rs", name
        if name not in {"space-monitor", "space-monitor-win", "space-data", "space-tome"}:
            forbidden.add("space-monitor-core")
        if name not in {"space-tome", "space-layout"}:
            forbidden.add("space-layout-core")
        if name == "space-platform":
            forbidden.update(LIBS | {"sha2"})
        if name not in {"space-monitor", "space-monitor-win"}:
            forbidden.add("space-monitor-win")
        if name not in {"space-tome", "space-layout", "space-theme", "space-data"}:
            forbidden.add("image-webp")
        if name == "space-monitor":
            forbidden.update(["png", "flate2"])
        if name in ("space-core", "space-storage"):
            forbidden.add("space-protocol")
        assert not deps & forbidden, (name, sorted(deps & forbidden))
        folder = Path(p["manifest_path"]).parent
        # Direct source inclusions bypass cargo tree. Keep test fixtures in
        # tests/, but prohibit e.g. compiling stats modules inside tools.
        def check_source(source):
            source = source.resolve()
            assert source.is_relative_to(folder) or source.is_relative_to(ROOT / "tests"), source

        for file in folder.rglob("*.rs"):
            for raw in re.findall(r'(?:#\[path\s*=|include(?:_str|_bytes)?!\()\s*"([^"]+)"', file.read_text("utf8")):
                if file == folder / "build.rs" and (
                        (name in {"space-notes", "space-launchers"} and raw == "../product_info.rs")
                        or (name == "space-launchers" and raw == "../app_icon.rs")):
                    continue  # shared Win32 version resources, build scripts only
                check_source(file.parent / raw)
        for target in p["targets"]:
            # The two shell windows share a build-only resource generator.
            if (name in {"space-tome", "space-layout"} and target["kind"] == ["custom-build"]
                    and Path(target["src_path"]).resolve() == ROOT / "apps/window_resources.rs"):
                continue
            if (name in {"space-data", "space-monitor"} and target["kind"] == ["custom-build"]
                    and Path(target["src_path"]).resolve() == ROOT / "apps/monitor_resources.rs"):
                continue
            check_source(Path(target["src_path"]))
        print("PASS dependencies", name, sorted(deps & (LIBS | {"tokio", "axum", "rusqlite"})))


def architecture():
    check_pure_examples()
    boundaries()
    # No GUI, product build or previous binaries required. Share the offline
    # parser versions already fetched for the workspace's procedural macros.
    subprocess.run(["cargo", "test", *LOCK, "--manifest-path", "tests/boundaries/Cargo.toml",
                    "--target-dir", "target/boundaries"], cwd=ROOT, check=True)


def platform_ownership():
    # Keep raw resource transfer, COM tables and destruction inside the
    # platform library. This is a regression check for direct call sites.
    functions = (
        "CloseHandle DeleteObject LocalFree GlobalFree GlobalLock GlobalUnlock GlobalAlloc "
        "OpenClipboard CloseClipboard SetClipboardData GetClipboardData "
        "DeleteDC ReleaseDC EndPaint DestroyIcon DestroyMenu RegisterClassW UnregisterClassW "
        "GdipDeletePath GdipDeleteGraphics GdipDeleteBrush GdipDeletePen GdiplusShutdown "
        "CoInitializeEx CoUninitialize OleInitialize OleUninitialize VariantClear SysFreeString "
        "LoadLibraryW LoadLibraryExW FreeLibrary transmute"
    ).split()
    raw = re.compile(r"\b(?:" + "|".join(functions) + r")\s*(?:\(|::)")
    for folder in ("apps", "tests"):
        for path in (ROOT / folder).rglob("*.rs"):
            hit = raw.search(path.read_text("utf8"))
            assert not hit, (path, hit.group(0))
            if folder == "apps":
                # The isolated input test deliberately removes its own hooks
                # to simulate loss. Production releases them through RAII.
                assert not re.search(r"\bUnhook(?:WindowsHookEx|WinEvent)\s*\(", path.read_text("utf8")), path
    print("PASS platform owns Win32 resource releases and COM entry points")


def single_tray_owner():
    owner = ROOT / "apps/space-tome/frame.rs"
    # Registration, recreation and system notification delivery stay in Frame.
    for folder in ("apps", "crates"):
        for src in (ROOT / folder).rglob("*.rs"):
            if src != owner:
                assert not re.search(r"\b(?:Shell_NotifyIcon[AW]?|NIM_ADD|TaskbarCreated)\b",
                                     src.read_text("utf8")), src
    assert "Shell_NotifyIconW" in owner.read_text("utf8")
    for name in editions.EXES:
        image = (editions.BIN / name).read_bytes()
        assert (b"Shell_NotifyIcon" in image) == (name == "SpaceTome.exe"), name
    print("PASS only SpaceTome owns tray registration and Explorer restart handling")


def reject_other_edition():
    other = "Unknown"
    for check, path in [(editions.require_native, editions.BIN / "SpaceData.exe"),
                        (editions.require_web, editions.WEB)]:
        check(path)
        try:
            check(path, other)
        except ValueError:
            continue
        raise AssertionError(f"Accepted a mismatched {other} artifact: {path}")
    print("PASS rejected mismatched native and web package markers")


def incremental():
    """Use an isolated source copy. Never edit the checkout or existing outputs."""
    work = ROOT / ".artifacts"
    work.mkdir(exist_ok=True)
    assert work.resolve() == work
    with tempfile.TemporaryDirectory(dir=work, prefix="workspace-") as temp:
        root = Path(temp)
        for folder in ("apps", "crates", "vendor/avif-decode"):
            shutil.copytree(ROOT / folder, root / folder)
        for name in ("Cargo.toml", "Cargo.lock", "tests/shortcuts.rs", "tests/isolation.rs",
                     "tests/SpaceData/simulate.rs"):
            path = root / name
            path.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(ROOT / name, path)

        # This build intentionally exercises the component-free path, even
        # when invoked from a shell previously used for the release build.
        for suffix in ("ID", "REV"):
            os.environ.pop(f"SPACE_LAYOUT_{suffix}", None)

        def build():
            output = cargo("build", "--workspace", "--bins", "--release",
                           "--target-dir", str(root / "target"), "--message-format=json", cwd=root)
            messages = [json.loads(row) for row in output.splitlines()]
            return {m["target"]["name"]: m["fresh"] for m in messages
                    if m["reason"] == "compiler-artifact" and m["executable"]}

        first = build()
        assert set(first) == {Path(n).stem for n in editions.BUILD_EXES} and not any(first.values()), first
        stats = root / "target/release/SpaceData.exe"
        stamp = stats.stat().st_mtime_ns
        worker = root / "target/release/SpaceMonitor.exe"
        assert editions.pe_section(worker, b".layout") == bytes(64)
        try:
            editions.layout_name(worker)
        except ValueError:
            pass
        else:
            raise AssertionError("Unpaired Layout build accepted for packaging")
        print("PASS basic worker builds without shell component, packaging refuses it")
        for path, changed in [("apps/space-notes/main.rs", "SpaceNotes"), ("apps/space-notes/SpaceNotes.manifest", "SpaceNotes"),
                              ("crates/monitor-win/buttons.rs", "SpaceMonitor")]:
            with (root / path).open("ab") as out:
                out.write(b"\n")
            fresh = build()
            assert fresh == {name: name != changed for name in first}, (path, fresh)
            assert stats.stat().st_mtime_ns == stamp
            print("PASS isolated rebuild", path, "Cargo fresh flags", fresh)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Unoptimized Python required")
    if sys.argv[1:] == ["--incremental"]:
        incremental()
    elif sys.argv[1:] == ["--boundaries"]:
        architecture()
    elif len(sys.argv) == 1:
        architecture()
        platform_ownership()
        single_tray_owner()
        reject_other_edition()
    else:
        raise SystemExit("Expected no arguments, --boundaries or --incremental")
