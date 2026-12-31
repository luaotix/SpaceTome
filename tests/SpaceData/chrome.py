"""Use only a new synthetic profile, with actual Rust host and anonymous browser."""
import json
import subprocess
from datetime import date
from uuid import uuid4

from navigation import pipe
import clipboard_activity
from server import ROOT, simulation as server, temp

def main():
    p=temp()
    with server(p) as c:
        today=date.today().isoformat()
        fixture=json.loads(json.dumps(dict(session=uuid4().hex,sequence=1,day=today,
            keys={'Space':5,'J':5,'D':10},physical={'Space':5,'J':5,'D':10},
            actions=[dict(id=0,side=1,count=5,binding='Space'),dict(id=11,side=1,count=5,binding='J')],
            hourKeys=[20]+[0]*23)))
        fixture['apps']={'navigation-test':dict(keys=fixture['keys'],physical=fixture['physical'])}
        assert pipe(c,json.dumps(fixture).encode())==b'\1'
        c.get('/api/writing/day',dict(version=1,date=today,words=200,durationMinutes=15,expected=None))
        clipboard_activity.submit(c,today)
        clipboard_activity.check(c,today,1)
        subprocess.run(['node','tests/chrome.mjs','--profile',p],cwd=ROOT/'web',check=True,timeout=180)
if __name__=='__main__':main()
