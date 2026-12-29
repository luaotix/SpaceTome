"""Emit a GNU import library for the project's pinned native SQLite build."""
from pathlib import Path
import hashlib
import struct
import subprocess

root = Path(__file__).resolve().parents[1]
binary = root/"vendor/sqlite/e_sqlite3.dll"
digest = "6ad8e149f8ce3ed3716402b4b3a2268ebbdc7b64391b5fafed747e03bb1b9418"
tools = root/".tools/sdk/lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained"
out = root/".tools/sqlite"
image = binary.read_bytes()
if hashlib.sha256(image).hexdigest() != digest:
    raise RuntimeError("Unexpected SQLite binary")
out.mkdir(parents=True, exist_ok=True)
library = out/"libsqlite3.dll.a"
if library.exists() and library.stat().st_size > 0 and library.stat().st_mtime >= max(binary.stat().st_mtime, Path(__file__).stat().st_mtime):
    raise SystemExit(0)

def u32(offset):
    return struct.unpack_from("<I",image,offset)[0]

def u16(offset):
    return struct.unpack_from("<H",image,offset)[0]

pe = u32(0x3c)
sections = pe+24+u16(pe+20)

def offset(address):
    for i in range(u16(pe+6)):
        pos = sections+40*i
        rel = address-u32(pos+12)
        if 0 <= rel < u32(pos+16):
            return u32(pos+20)+rel
    raise ValueError("Invalid section")

d = offset(u32(pe+24+112))
table = offset(u32(d+32))
names = []
for i in range(u32(d+24)):
    p = offset(u32(table+4*i))
    name = image[p:image.index(b"\0", p)].decode("ascii")
    if name.startswith("sqlite3_"):
        names.append(name)
if not {"sqlite3_open_v2","sqlite3_backup_init","sqlite3_threadsafe"} <= set(names):
    raise ValueError("Required SQLite exports missing")
(out/"sqlite3.def").write_bytes(("LIBRARY e_sqlite3.dll\nEXPORTS\n"+"\n".join(names)+"\n").encode("ascii"))
subprocess.run([tools.parent/"rust-lld.exe","-flavor","link","/lib","/def:sqlite3.def","/machine:x64","/out:"+library.name],cwd=out,check=True)
