"""Only a service started by this harness, only a loopback URL verified against its live PID."""
import sys, os, json, subprocess, time, urllib.request, urllib.error, urllib.parse
from pathlib import Path
from contextlib import contextmanager
from functools import cache
import shutil
from uuid import uuid4
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import editions
from test_runs import output
BIN=Path(os.environ.get("RUST_TEST_BIN",editions.BIN)).resolve()
SERVER=BIN/'SpaceData.exe'
assert BIN.is_relative_to(editions.TARGET) or BIN.is_relative_to(ROOT/'.artifacts/packages') or BIN.is_relative_to(ROOT/'.artifacts')
def temp():
    p=output()/('run-'+uuid4().hex)
    p.mkdir(parents=True)
    return p
class Client:
    def __init__(self,url): self.url=url
    def get(self,path,body=None,raw=False,headers=None):
        req=urllib.request.Request(self.url+path,data=json.dumps(body).encode() if body is not None else None,
            headers={'Origin':self.url,'Content-Type':'application/json',**(headers or {})})
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(req,timeout=12) as response:
            return response.read() if raw else json.load(response)
@cache
def fixture_host():
    # Flat trial structure in this run's scratch only. Production always
    # authenticates both peers. No switches or extra clients on its allowlist.
    folder=output()/('input-fixture-'+uuid4().hex)
    folder.mkdir()
    assert folder.resolve()==folder and folder.is_relative_to(ROOT/'.artifacts')
    shutil.copyfile(SERVER,folder/'SpaceData.exe')
    shutil.copyfile(ROOT/'vendor/sqlite/e_sqlite3.dll',folder/'e_sqlite3.dll')
    shutil.copyfile(BIN/'simulate.exe',folder/'SpaceTome.exe')
    return folder/'SpaceTome.exe'

@contextmanager
def simulation(profile,*args):
    with server(profile,*args,fixture=True) as client:
        yield client

@contextmanager
def server(profile,*args,installed=False,fixture=False):
    # The test owns this subprocess. Never discover a daily service by port or title.
    profile=Path(profile).resolve()
    assert profile.is_relative_to(ROOT/'.artifacts') or profile.is_relative_to(ROOT/'private')
    endpoint=profile/'Runtime/activity.json'
    exe=fixture_host().with_name("SpaceData.exe") if fixture else SERVER
    command=[exe,'--profile',profile]
    if installed:
        binary=profile.parent/'Modules/SpaceData/SpaceData.exe'
        assert profile.name=='Profile' and binary.resolve()==binary and binary.is_relative_to(ROOT/'.artifacts')
        command=[binary,'--daily']
    proc=subprocess.Popen([*command,'--parent',str(os.getpid()),*args],cwd=ROOT,
        creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL)
    try:
        for _ in range(180):
            if proc.poll() is not None: raise RuntimeError('server exited '+str(proc.returncode))
            if endpoint.is_file():
                info=json.loads(endpoint.read_text())
                if info['pid']==proc.pid:
                    url=urllib.parse.urlsplit(info['url'])
                    assert url.hostname=='127.0.0.1' and url.scheme=='http' and url.port
                    client=Client(info['url'])
                    client.profile=profile
                    health = client.get('/health')
                    assert health['pid'] == proc.pid and health['edition'] == editions.EDITION, health
                    yield client
                    return
            time.sleep(.1)
        raise TimeoutError('test endpoint startup')
    finally:
        if proc.poll() is None:
            (profile/'Runtime'/f'activity-stop-{proc.pid}').touch()
            try: proc.wait(timeout=12)
            except subprocess.TimeoutExpired:
                proc.terminate()
                raise
        proc.wait(timeout=10)
if __name__=='__main__':
    with server(temp()) as c:
        print('isolated startup',c.get('/health')['sqlite'])
