"""Exercise writing conflicts, concurrent requests, backup and restore on synthetic data."""
import concurrent.futures
import json
import sqlite3
import urllib.error
from contextlib import closing
from pathlib import Path

from maintenance import assert_tables_match, open_readonly, run_maintenance
from server import server, temp

def http(c,path,body,code,headers=None):
    try: c.get(path,body,headers=headers)
    except urllib.error.HTTPError as ex:
        assert ex.code==code,(ex.code,code)
        return json.load(ex) if ex.headers.get_content_type()=='application/json' else None
    raise AssertionError(code)

def main():
    p=temp()
    path='/api/writing/day'
    edit=dict(version=1,date='2025-05-01',words=3,durationMinutes=None,expected=None)
    week=dict(version=1,kind='week',report=dict(start='2025-05-05',end='2025-05-11',words=37,durationMinutes=40.5,
        latestWriting=dict(weekday=2,period='',time='23:00'),trends=dict(words='up')),expected=None)
    with server(p) as c:
        for mod in [dict(date='2025-02-29'),dict(date='9999-01-01'),dict(words=-1),dict(words=True),dict(words=0.5),
                    dict(durationMinutes=-1),dict(words='0'),dict(extra=0)]:
            http(c,path,{**edit,**mod},400)
        http(c,path,edit,403,{'Origin':'http://invalid.test'})
        http(c,path,edit,403,{'Host':'invalid.test'})
        for obj in [edit,week]:
            assert c.get(path,obj)['mode']=='saved'
            assert c.get(path,obj)['mode']=='unchanged'
        http(c,path,{**week,'report':{**week['report'],'highestDayWords':38}},400)
        original=http(c,path,{**edit,'words':4},409)['current']
        assert original['durationMinutes'] is None
        def save(value):
            try:return c.get(path,{**edit,'expected':original,'durationMinutes':0,'words':value})['mode']
            except urllib.error.HTTPError as ex:return ex.code
        with concurrent.futures.ThreadPoolExecutor() as pool:
            assert set(pool.map(save,[4,5]))=={409,'saved'}
        with closing(sqlite3.connect(p/'Data/SpaceData/SpaceData.db')) as writer:
            writer.execute('begin immediate')
            http(c,path,edit,503)
            assert c.get('/api/activity')['sources']['writing']['days'][0]['durationMinutes']==0
            writer.rollback()
        prior=c.get('/api/activity')['sources']['writing']
    with server(p) as c:
        assert prior==c.get('/api/activity')['sources']['writing']
    backup=Path(run_maintenance(p,'--backup'))
    restored=temp()
    run_maintenance(restored,'--restore',backup)
    with open_readonly(p/'Data/SpaceData/SpaceData.db') as original,open_readonly(restored/'Data/SpaceData/SpaceData.db') as other:
        assert_tables_match(original,other)
        assert original.execute('select count(*) from writing_revisions').fetchone()==(3,)
    with (backup/'SpaceData.db').open('ab') as f:f.write(b'invalid')
    failed=temp()
    run_maintenance(failed,'--restore',backup,success=False)
    assert not (failed/'Data/SpaceData').exists()
    print('PASS manual daily + weekly, stale form, racing writers, busy read/write, restart and corrupt backup')
if __name__=='__main__':main()
