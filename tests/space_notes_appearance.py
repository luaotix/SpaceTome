"""Compare synthetic notes on an isolated station. No desktop input or clipboard."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import uuid

from pairs_station import editions, ARTIFACTS, ROOT, _launch, begin, worker
sys.path.insert(0, str(ROOT / "scripts/migration"))


def reference_binary():
    from names import OLD
    return (ROOT / ".artifacts" / "paper-parity/legacy/Modules" / OLD["directories"]["SpaceNotes"]
            / (OLD["applications"]["SpaceNotes"][0]+".exe"))


def seed(work, legacy):
    data = work / "Trial" / "Data" / "SpaceNotes"
    config = work / "Trial" / "Config" / "SpaceNotes"
    data.mkdir(parents=True)
    if not legacy:
        (work / "Trial/.spacetome-trial-v1").write_bytes(b"SpaceTome / isolated Rust workspace v1\n")
    config.mkdir(parents=True)
    text = ("窗外的雨停了，屋檐下还在滴水。\n# 雨后\n"
            "摊开地图，**标出**明天的路线。\n"
            "石桥边的车站，首班车 06:30。\n\n"
            "## 备忘\n- 带上雨伞\n- 在车站旁买一张车票\n"
            "沿街走到路口，看见一块写着 \x60Market\x60 的木牌。\n")
    files = [["main.md"], ["dual-left.md", "dual-right.md"], ["随记.md"],
             ["清单.md"], ["上午.md", "午后.md", "傍晚.md"], ["周末的旅行计划.md"]]
    colors = ("snow", "frost", "blue", "sage", "paper")
    paper = {}
    for i, group in enumerate(files):
        for j, name in enumerate(group):
            lines = [f"第 {k} 站，下一班车开往山城。" for k in range(1, 65 + i + j)]
            fixture = text
            if i == 2:
                fixture = ("# 城市漫步\n在 `Metro` 换乘，前往河边。\n"
                           "```txt\nStation 1   East Gate\nStation 2   Lake Park\n```\n"
                           "1. 车票\n1. 地图\n  - 备用路线\n3. 雨伞\n")
            elif i == 3:
                fixture = ("出行计划\n| 时间 | 行程 | 里程 |\n| --- | :---: | ---: |\n"
                           "| 上午 | **车站**到码头 | `3 km` |\n"
                           "| 下午 | 湖畔散步 | 2 km |\n| 傍晚 | 返程 | 5 km |\n\n### 随手记\n")
            elif i == 5:
                fixture = "## 清单\n带水\n\n### 行李\n- 车票\n- 地图"
                lines = []
            (data / name).write_bytes((fixture + "\n".join(lines)).encode())
            paper[name] = ((3, 4, 0, 1, 2, 3)[i] + j) % 5
    if legacy:
        session = dict(version=1, activeView="", activeTab="main.md",
                       backgrounds={k: colors[v] for k, v in paper.items()},
                       paragraphNumbers={k: True for k in paper},
                       workspaces=[dict(id=f"view-{i}", files=g, order=list(range(len(g))),
                                        open=True, leftRatio=1/len(g) if len(g) > 1 else .5)
                                   for i, g in enumerate(files[2:])])
    else:
        session = dict(tabs=[dict(files=g) for g in files], active=0, bounds=[0, 0, 0, 0],
                       docs={k: dict(paper=v, numbers=True) for k, v in paper.items()}, presets={})
    (config / "Session.json").write_text(json.dumps(session), encoding="utf-8")
    return data, config


def exercise(work, legacy):
    root = work / ("old" if legacy else "new")
    data, config = seed(root, legacy)
    exe = root / (reference_binary().name if legacy else "SpaceNotes.exe")
    if legacy:
        reference = reference_binary().parent
        for name, digest in [
            (exe.name, "cff95e0bba3e4e0bb592a2b2f5989021d19a8a9a32e17747ef01fb28c646c251"),
            ("HtmlAgilityPack.dll", "f46f70c229bfac5219547aab428f51a702a64a02fef9e568cc9db62c51faae59"),
        ]:
            shutil.copyfile(reference / name, root / name)
            assert hashlib.sha256((root / name).read_bytes()).hexdigest() == digest
        compiler = Path(r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe")
        helper = root / "reference.exe"
        source = root / "reference.cs"
        source.write_text("using " + exe.stem + ";\n" + (ROOT / "tests/space_notes_reference.cs").read_text("utf-8-sig"), "utf-8-sig")
        for command in ([compiler, "/nologo", "/r:" + str(exe), "/out:" + str(helper),
                         source], [helper, data, config]):
            subprocess.run(command, cwd=root, stdout=sys.stdout, stderr=sys.stderr,
                           creationflags=subprocess.CREATE_NO_WINDOW, check=True, timeout=24)
        return
    runner = Path(sys.argv[2]).resolve(strict=True)
    if editions.TARGET not in runner.parents or not runner.name.startswith("SpaceNotes-"):
        raise RuntimeError("Unexpected test runner")
    shutil.copyfile(runner, exe)
    try:
        subprocess.run([exe, "--ignored", "--exact", "appearance::private", "--nocapture"],
                       cwd=root, stdout=sys.stdout, stderr=sys.stderr,
                       creationflags=subprocess.CREATE_NO_WINDOW, check=True, timeout=35)
    finally:
        exe.unlink(missing_ok=True)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Unoptimized Python required")
    if len(sys.argv) > 1 and sys.argv[1] != "--compare":
        directory = begin("appearance")
        if "--compare" in sys.argv:
            old = directory / "old"
            try:
                exercise(directory, True)
                exercise(directory, False)
                subprocess.run([old / "reference.exe", "--compare", directory / "new"],
                               cwd=old, stdout=sys.stdout, stderr=sys.stderr,
                               creationflags=subprocess.CREATE_NO_WINDOW, check=True, timeout=24)
            finally:
                for name in (reference_binary().name, "HtmlAgilityPack.dll", "reference.exe"):
                    (old / name).unlink(missing_ok=True)
        else:
            exercise(directory, False)
        print("PASS paper appearance")
    else:
        work = ARTIFACTS / ("pairs-appearance-" + uuid.uuid4().hex)
        work.mkdir(parents=True)
        print(work)
        try:
            _launch(sys.executable, ["-B", str(Path(__file__).resolve()), str(work), worker(paper=True), *sys.argv[1:]])
        finally:
            result = work / "result.log"
            if result.is_file():
                print(result.read_text("utf-8"))
        assert "PASS paper appearance" in result.read_text("utf-8")
