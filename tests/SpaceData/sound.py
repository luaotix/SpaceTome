"""Exercise local sound history against a disposable, non-recording service."""
from datetime import date, timedelta
import json
import sqlite3
import subprocess
from urllib.error import HTTPError

from server import ROOT, server, temp


def main():
    profile = temp()
    url = '/api/activity/sound'
    with server(profile) as c:
        data = c.get(url + '?archive=1')
        assert data['info']['status'] == 'off' and not data['tracks']
        assert data['first'] is None and data['firstSecond'] is None
        assert (data['sampleSeconds'],data['mergeSeconds']) == (10,30)
        assert 'qq' in data['info']['settings']['exclude']
        for path, body in [(url+'?day=bad', None), (url, dict(enabled=True, exclude=['a/b']))]:
            try:
                c.get(path, body)
            except HTTPError as e:
                assert e.code == 400
            else:
                raise AssertionError('invalid request accepted')
    today = date.today()
    yesterday = (today - timedelta(days=1)).isoformat()
    d = today.isoformat()
    with sqlite3.connect(profile/'Data/SpaceData/SpaceData.db') as db:
        db.executemany('INSERT INTO sound_spans VALUES(?,?,?,?)', [
            (yesterday, '', 3278, 7200), (yesterday, 'chrome', 3600, 4500),
            (d, '', 25200, 46800), (d, '', 50400, 75600),
            (d, 'cloudmusic', 27000, 38700), (d, 'cloudmusic', 54000, 62100),
            (d, 'chrome', 34200, 43200), (d, 'chrome', 57600, 59400),
            (d, 'potplayermini64', 64800, 73800), (d, 'msedge', 52200, 55300)])
        for source, key, total in [('keystats','hourlyKeyPresses','keyPresses'), ('windinput','hours','totalChars')]:
            bins = [0]*7+[125,751,422,891,642,10,0,742,388,327,19,28,0,75,0,0,0]
            if source == 'windinput':
                bins = [n//3 for n in bins]
            db.execute('UPDATE source_revisions SET revision=1 WHERE source=?',[source])
            db.execute('INSERT INTO activity_days VALUES(?,?,1,?,?)',
                       [source,d,json.dumps(dict(date=d)),json.dumps({'date':d,key:bins,total:sum(bins)})])
    db.close()
    with server(profile) as c:
        data = c.get(url+'?archive=1')
        assert data['first'] == yesterday and data['firstSecond'] == 3278
        assert data['archive'][0]['total'] == 900
        assert data['keys']['hours'][9] == 422 and data['chars']['hours'][9] == 140
        assert data['tracks']['chrome'][1] == [57600,59400]
        subprocess.run(['node', 'tests/sound-chrome.mjs', profile], cwd=ROOT/'web', check=True, timeout=90)
    with server(profile) as c:
        assert c.get(url)['info']['settings'] == dict(enabled=False,exclude=['testapp'])
        assert len(c.get(url)['tracks']) == 5
    print('PASS local history, hourly input, archive, exclusion and settings across restarts')


if __name__ == '__main__':
    main()
