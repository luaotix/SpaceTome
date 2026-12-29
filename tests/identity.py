"""All active product sources, generated website and shipped PE images."""
from pathlib import Path
import os
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT/"scripts"), str(ROOT/"scripts/migration")]
import editions
from names import OLD


def sources():
    for root, dirs, files in os.walk(ROOT):
        folder = Path(root)
        if folder == ROOT:
            # Local prototypes can contain trial profiles and screenshots.
            # Check only the source roots used by a standalone build.
            dirs[:] = [d for d in dirs if d in ("apps","crates","docs","scripts","tests","web","vendor")]
        if folder == ROOT/"web":
            dirs[:] = [d for d in dirs if d not in ("dist","node_modules")]
        dirs[:] = [d for d in dirs if d != "__pycache__"]
        for file in files:
            if file != "CHANGELOG.md" and not file.endswith(".pyc"):
                yield folder/file


def retired(include_product=True):
    values = set(OLD["retired"])
    values.add(OLD["stamp"].split()[0])
    values.update(OLD["files"].values())
    values.update(Path(OLD["files"][name]).stem for name in ("SpaceData.db", "SpaceData.Words.db"))
    for group in OLD["applications"].values():
        for old in group:
            if not old.isascii():
                values.add(old + ".exe")
            elif old not in OLD["ambiguous"] or len(old) > 8:
                values.add(old)
    if not include_product:
        values.discard(OLD["previousProduct"])
    words = set()
    for value in values:
        tokens = re.sub(r"([a-z])([A-Z])", r"\1 \2",value.replace("-", " ")).split()
        words.update(joiner.join(tokens).lower() for joiner in ("", "-", "_"))
    return tuple(w.encode(enc).lower() for w in words for enc in ("utf8", "utf-16-le", "utf-16-be"))


def check(paths):
    count = 0
    all_names = retired()
    # Historical documentation can name a previous product.
    historic = retired(include_product=False)
    for p in paths:
        patterns = historic if p.suffix.lower() == ".md" else all_names
        data = p.relative_to(ROOT).as_posix().encode().lower() + b"\0" + p.read_bytes().lower()
        if any(key in data for key in patterns):
            raise AssertionError(f"Retired module name in {p}")
        count += 1
    return count


def links(files):
    for doc in files:
        if doc.suffix.lower() != ".md":
            continue
        for ref in re.findall(r"\]\(([^)\s]+)\)", doc.read_text("utf-8-sig")):
            if ref.startswith(("#","https:", "http:", "mailto:")):
                continue
            path = doc.parent / ref.split("#")[0]
            assert path.exists(), (doc, ref)


def migration():
    import json
    import tempfile
    from product_identity import LAUNCHER, MARKER, PREVIOUS, STAMP, FROM, TO, convert, stage
    old, new = FROM.lower()+":notes", TO.lower()+":notes"
    cfg = {"Featured":[old], "Pins":[old, "wenxia:7"], "Recent":["site:1", old],
           "Choices":{old:old}, "Aliases":{old:old}, "Uses":{old:2}, "History":[old],
           "Sites":[{"Name":old, "Url":"https://example.com/"+old}], "Extra":[old],
           "User":{"unknown":[old, '字词 "引号"']}, "ModuleKeys":{"50":{"KeyCode":114,"Mods":16}}}
    raw = json.dumps(cfg, ensure_ascii=False, indent=2).replace("\n","\r\n").encode("utf-8-sig")
    migrated, edits = convert(raw)
    assert edits == 6 and migrated.count(b"\r\n") == raw.count(b"\r\n")
    assert migrated.startswith(b"\xef\xbb\xbf") and convert(migrated) == (migrated,0)
    expected = {**cfg, "Featured":[new], "Pins":[new,"wenxia:7"], "Recent":["site:1",new],
                "Choices":{old:new}, "Aliases":{new:old}, "Uses":{new:2}}
    assert json.loads(migrated) == expected
    for bad in (b'{"Name":1,"Name":2}', b'{', b'{"Pins":"x"}',
                json.dumps({"Uses":{old:1,new:2}}).encode(),
                json.dumps({"Pins":[old,new]}).encode()):
        try:
            convert(bad)
            raise AssertionError("Invalid configuration accepted")
        except ValueError:
            pass
    with tempfile.TemporaryDirectory(prefix="identity-", dir=ROOT/".artifacts") as temp:
        p, result = Path(temp)/"fixture", Path(temp)/"output"
        (p/LAUNCHER).parent.mkdir(parents=True)
        (p/LAUNCHER).write_bytes(raw)
        (p/MARKER).write_bytes(PREVIOUS)
        assert stage(p,result)["references"] == edits
        assert (result/LAUNCHER).read_bytes()==migrated and (result/MARKER).read_bytes()==STAMP
        assert (p/LAUNCHER).read_bytes()==raw and (p/MARKER).read_bytes()==PREVIOUS
        for forbidden in (p/"child", result):
            try:
                stage(p,forbidden)
                raise AssertionError("Invalid output accepted")
            except ValueError:
                pass
    print("PASS offline identity staging, collisions, byte preservation and user content")


if __name__ == "__main__":
    migration()
    files = list(sources())
    links(files + [ROOT/"CHANGELOG.md"])
    assert all(name.startswith("Space") for name in editions.EXES)
    product = [editions.BIN/name for name in editions.EXES]
    if editions.EDITION == "Desktop":
        product.extend(editions.components(editions.BIN))
    product += [file for file in editions.WEB.rglob("*") if file.is_file()]
    print("PASS product names and document links", check(files), "source files,", check(product), "outputs")
