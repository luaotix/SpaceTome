"""Install a pinned Rust GNU toolchain in this checkout. No changes to the system."""
import concurrent.futures, hashlib, json, shutil, subprocess, tarfile
from pathlib import Path
import runtime_inputs

base = Path(__file__).resolve().parents[1]
tools = base/'.tools'
tools.mkdir(exist_ok=True)
lock = json.loads((base/'scripts/sdk.json').read_text(encoding="utf-8"))
def sha(p):
    with p.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()
def download(entry):
    file = tools/entry['url'].rsplit('/',1)[1]
    if not file.is_file() or sha(file)!=entry['sha256']:
        subprocess.run(['curl.exe','-fLsS','--retry','3','--connect-timeout','15',
                        '--max-time','360',entry['url'],'-o',str(file)],check=True)
    if sha(file)!=entry['sha256']:
        raise ValueError(file.name+' digest mismatch')
    print('verified',file.name,flush=True)
    return file
with concurrent.futures.ThreadPoolExecutor(5) as executor:
    for package in executor.map(download,lock):
        with tarfile.open(package,'r:xz') as archive:
            for member in archive:
                if not member.isfile(): continue
                fields=member.name.split('/')[2:]
                if len(fields)<2 or fields[0] not in ('bin','lib','libexec','share','etc'): continue
                target=tools/'sdk'/Path(*fields)
                if not target.resolve().is_relative_to((tools/'sdk').resolve()): raise ValueError(target)
                target.parent.mkdir(parents=True,exist_ok=True)
                with archive.extractfile(member) as src, target.open('wb') as dst:
                    shutil.copyfileobj(src,dst)
# Static MinGW build. No additional runtime DLL or system installation.
package=download(dict(url="https://mirror.msys2.org/mingw/mingw64/mingw-w64-x86_64-zstd-1.6.0-1-any.pkg.tar.zst",
                      sha256="a923bc374cafd840cc05d7a35cafe84b3a8623469afe47c847ebc77509f82d7d"))
library=tools/"zstd/libzstd.a"
library.parent.mkdir(exist_ok=True)
data=subprocess.check_output(["tar.exe","-xOf",package,"mingw64/lib/libzstd.a"])
if hashlib.sha256(data).hexdigest()!="6929b1b399b4083b8d425f9d835b5ae7cf109f1aed51bb003ad5aa2339c28737":
    raise ValueError("unexpected Zstandard archive")
library.write_bytes(data)
runtime_inputs.prepare(fetch=True)
print('SDK ready',flush=True)
