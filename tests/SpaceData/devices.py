"""Only synthetic, isolated daily contributions. Drive the same transactions as the Win32 UI."""
from contextlib import closing
from pathlib import Path
from uuid import uuid4
import json
import hashlib
import gzip
import sys
import os
import shutil
import sqlite3
import subprocess
import tempfile

from server import output, BIN, ROOT, SERVER, simulation as server, fixture_host
from sources import DAY, PREV, month, refresh_words, write

LATER = '2026-12-10'
FIRST = '0001-01-01'
LAST = '9999-12-31'
MAIN = 'Data/SpaceData/SpaceData.db'


def command(p, *args, error=False):
    p = Path(p).resolve()
    assert p.is_relative_to(ROOT / '.artifacts')
    r = subprocess.run([SERVER, '--profile', p, '--devices', *map(str,args)],
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60, cwd=ROOT,
                       creationflags=subprocess.CREATE_NO_WINDOW)
    why = r.stderr.decode('utf8','replace')
    if error:
        assert r.returncode == 2, (args[0], r.returncode, why)
        return why
    if r.returncode:
        raise AssertionError((args[0], r.returncode, why))
    return json.loads(r.stdout)


def op(p, *args):
    return command(p, *args)['result']


def simulate(p, dates):
    request = [dict(date=day, keys=keys) for day in dates for keys in (['Space','I'],['Space'])]
    out = subprocess.check_output([fixture_host(), p], input=json.dumps(request).encode(),
                                  timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    assert len(json.loads(out)['decisions']) == len(dates)


def emit(p, folder, lo=FIRST, hi=LAST):
    file = folder / (uuid4().hex + '.jilu')
    result = op(p,'export',file,lo,hi)
    assert file.is_file()
    return file, result


def merge(p, file):
    req = command(p,'preview',file)
    result = op(p,'import',file,req['preview'])
    assert result == req['result']
    return result


def at(rows, day=DAY):
    return next(r for r in rows if r['date']==day)


def readings(c, expected, scope='', day=DAY):
    suffix = '?device='+scope if scope else ''
    snapshot = c.get('/api/activity'+suffix)['sources']
    compact = c.get('/api/activity/source/keystats'+suffix)['source']
    detail = c.get(f'/api/activity/keyboard/app/{day}/{day}?app=navigation-test'
                   + ('&device='+scope if scope else ''))
    for item in (snapshot['keystats'], compact, detail, snapshot['space']):
        assert sum(1 for r in item['days'] if r['date']==day) == int(expected>0), (scope,day,expected,item)
    if not expected:
        return
    full = at(snapshot['keystats']['days'],day)
    brief = at(compact['days'],day)
    space = at(snapshot['space']['days'],day)
    for item in (full, brief):
        assert item['keyPresses']==expected*3, (scope,item,expected)
    assert full['hourlyKeyPresses'][23]==expected*3
    assert full['physicalKeyCounts']==dict(I=expected,Space=expected*2)
    assert detail['days'][0]['appStats']['navigation-test']['KeyPresses']==expected*3
    assert space['left']==expected*2 and space['leftCombo']==expected, space
    assert space['actions']==[dict(id=4,left=expected,right=0)]
    assert space['triggerLetters']==dict(I=expected)


def check_deltas(c):
    # Stable views return no changed dates but still expose complete action
    # totals. The caller compares before and after a real committed batch.
    info=c.get('/api/activity/devices')
    views=['']+[d['id'] for d in info['devices']]
    versions={}
    for source in views:
        data=c.get('/api/activity?device='+source)['sources']
        versions[source]=(data['space']['revision'],data['keystats']['revision'])
    def verify(changed=False):
        for device,(sv,kv) in versions.items():
            actual=c.get('/api/activity?device='+device)['sources']
            frame=c.get(f'/api/activity/refresh?parts=1&device={device}&space={sv}',{})
            diff=frame['sources']['space']
            assert diff['delta'], (device,sv,diff['revision'])
            assert diff['actions']==actual['space']['actions'],(device,diff['actions'],actual['space']['actions'])
            kb=c.get(f'/api/activity/source/keystats?device={device}&since={kv}')['source']
            assert kb['delta']
            expected=[DAY] if changed and device in ('',info['local']) else []
            for data in [diff,kb]:
                assert [day['date'] for day in data['days']]==expected,(expected,data)
            if expected:
                assert at(diff['days'])['actions']==at(actual['space']['days'])['actions']
                assert at(kb['days'])['keyPresses']==at(actual['keystats']['days'])['keyPresses']
    verify()
    return verify


def wind_sources(p, n, hits):
    root = p/'local-wind'
    write(root/'data/stats/2026-12.toml',month(n))
    write(root/'data/stats/meta.toml',f'total_chars={n+7}\nmax_speed={n*4}.0\n')
    file = root/'extension-data/daily-wordcloud/words.sqlite3'
    file.parent.mkdir(parents=True,exist_ok=True)
    with closing(sqlite3.connect(file)) as con, con:
        con.execute('CREATE TABLE IF NOT EXISTS daily_words(day TEXT,word TEXT,hits INTEGER,PRIMARY KEY(day,word))')
        con.execute('INSERT OR REPLACE INTO daily_words VALUES(?,?,?)',(DAY,'三个字',hits))
    settings=p/'Settings/SpaceTome.settings'
    value=json.dumps(dict(windInputDir=str(root)))
    if settings.exists():
        # An initialized desktop uses the settings bundle. Exercise the real
        # reader instead of leaving a conflicting legacy configuration.
        from packed import decode
        import base64
        sections=decode(p)
        sections['SpaceData/Sources.json']=value.encode()
        encoded={k:base64.b64encode(v).decode() for k,v in sections.items()}
        digest=hashlib.sha256(json.dumps(encoded,sort_keys=True,separators=(',',':')).encode()).hexdigest()
        settings.write_bytes(json.dumps(dict(version=1,sections=encoded,sha256=digest)).encode())
        assert decode(p)==sections
    else:
        write(p/'Config/SpaceData/Sources.json',value)


def write_day(c, n, expected=None):
    body=dict(version=1,date=DAY,words=n,durationMinutes=None,expected=expected)
    return c.get('/api/writing/day',body)


def writing(c, scope=''):
    src = c.get('/api/activity'+('?device='+scope if scope else ''))['sources']['writing']
    return at(src['days'])


def original(p):
    wind_sources(p, 11, 2)
    with server(p) as c:
        c.get('/api/activity/refresh',{})
        refresh_words(c)
        simulate(p,[PREV,DAY])
        write_day(c, 100)
        readings(c,1)
    return p


def blank(folder):
    # Leave room for the nested legacy SQLite path in a deep checkout.
    return Path(tempfile.mkdtemp(dir=folder, prefix='run-'))


def seed(host, folder):
    other = folder / ('run-'+uuid4().hex)
    info = op(host,'seed',other)
    op(other,'activate')
    assert op(other,'verify')['local']!=info['local']
    return other


def test_new_desktop(t):
    from device_snapshot import initialize,rows
    closed=original(blank(t))
    host=blank(t)
    before=rows(closed)
    result=initialize(SERVER,closed,host)
    assert result['rows']==before
    write(host/'Config/SpaceKeys/keyboard.json','fixture-private-board')
    write(host/'Data/SpaceNotes/main.md','fixture-private-note')
    other=t/'run-unbound'
    info=op(host,'seed',other)
    assert info['rows']==sum(before.values())
    assert all(d['edition']=='Desktop' for d in info['devices'])
    assert not (other/'Config').exists()
    assert not list((other/'Data/SpaceNotes').iterdir())
    assert not (other/'Data/SpaceClip').exists()
    assert not list(other.rglob('*.exe'))
    assert not list(other.rglob('*.dll'))
    assert not any(b'fixture-private-' in p.read_bytes() for p in other.rglob('*') if p.is_file())
    assert command(host,'seed',other,error=True)
    twin=shutil.copytree(other,t/'run-twin')
    for member in (other,twin):
        op(member,'activate')
        with closing(sqlite3.connect(member/MAIN)) as db:
            keys={row[0] for row in db.execute("SELECT key FROM app_state")}
            assert 'device_replica' in keys and 'device_first_use' not in keys
        assert command(member,'seed',t/'run-forbidden',error=True)
    assert len({info['local'],op(other,'verify')['local'],op(twin,'verify')['local']})==3
    assert command(other,'export',t/'initial.jilu',FIRST,LAST,error=True)
    with server(other) as c:
        readings(c,1)
        assert writing(c)['words']==100
        assert c.get('/api/words/'+DAY)['terms']==[['三个字',2]]
        assert c.get('/api/activity')['sources']['windinput']['meta']['max_speed']==44
    assert rows(closed)==before


def test_clipboard(t):
    import clipboard_activity as clips
    host = original(blank(t))
    with server(host) as c:
        clips.check(c, DAY, 0)
        clips.submit(c, DAY)
        clips.check(c, DAY, 1)
        readings(c, 1)
    info = op(host,'init-host')
    anchor = next(d['id'] for d in info['devices'] if d['origin']=='history')
    other = seed(host,t)
    peer = op(other,'report')['local']
    with server(other) as c:
        clips.check(c,DAY,1,anchor)
        clips.check(c,DAY,0,peer)
        clips.submit(c,DAY,2)
        clips.submit(c,LATER,1)
        clips.check(c,DAY,3)
        clips.check(c,DAY,2,peer)
        readings(c,1)
    with server(host) as c:
        clips.submit(c,DAY,3)
        clips.check(c,DAY,4)
        clips.check(c,DAY,3,info['local'])
    first,stats = emit(other,t)
    assert stats['counts']=={'剪贴板统计':2} and stats['keys']==0
    packed = json.loads(gzip.decompress(first.read_bytes()[39:]))
    assert all(row['kind']=='clipboard' for stream in packed['streams'] for row in stream['rows'])
    batch = merge(host,first)
    assert merge(host,first)['duplicate']
    with server(host) as c:
        clips.check(c,DAY,6)
        clips.check(c,DAY,1,anchor)
        clips.check(c,DAY,2,peer)
        clips.check(c,LATER,1)
        readings(c,1)
        check=c.get('/api/activity/devices')['days'][DAY]['clipboard']
        assert check['total']['copies']==132 and check['total']['pastes']==84
        assert len(check['parts'])==3
    with server(other) as c:
        clips.submit(c,DAY,1)
    updated,_ = emit(other,t,DAY,DAY)
    delta = merge(host,updated)
    with server(host) as c:
        clips.check(c,DAY,7)
    op(host,'undo',delta['batch'])
    assert merge(host,updated)['undone']
    with server(host) as c:
        clips.check(c,DAY,6)
    op(host,'undo',batch['batch'])
    assert merge(host,first)['undone']
    with server(host) as c:
        clips.check(c,DAY,4)
        clips.check(c,LATER,0)
    op(host,'verify')


def test_roundtrip(t):
    host=original(blank(t))
    original_info=op(host,'init-host')
    anchor=next(x['id'] for x in original_info['devices'] if x['origin']=='history')
    desktop=original_info['local']
    other=seed(host,t)
    peer=op(other,'report')['local']
    assert desktop!=peer
    with server(host) as c:
        readings(c,1)
        readings(c,1,anchor)
        readings(c,0,desktop)
        simulate(host,[DAY])
        readings(c,2)
        readings(c,1,desktop)
    with server(other) as c:
        readings(c,1,anchor)
        readings(c,0,peer)
        assert c.get('/api/words/'+DAY)['terms']==[['三个字',2]]
        assert writing(c)['words']==100
        simulate(other,[DAY,LATER,LATER])
        readings(c,2)
        readings(c,1,peer)
    first,stats=emit(other,t)
    assert stats['keys']==9 and stats['actions']==3 and stats['counts']=={'键鼠':2,'空格':2},stats
    assert command(other,'preview',first,error=True)
    assert command(blank_initialized(t),'preview',first,error=True)
    broken=t/'corrupt.jilu'
    broken.write_bytes(first.read_bytes()[:-1])
    assert command(host,'preview',broken,error=True)
    req=command(host,'preview',first)
    assert req['result']['keys']==9
    assert DAY in req['result']['overlap']
    assert LATER in req['result']['newDays']
    assert command(host,'import',first,'not-a-preview',error=True)
    with server(host) as c:
        readings(c,2)
        readings(c,0,day=LATER)
    batch=merge(host,first)
    assert merge(host,first)['duplicate']
    again, _=emit(other,t,DAY,DAY)
    assert merge(host,again)['applied']==0
    with server(host) as c:
        readings(c,3)
        readings(c,2,peer,LATER)
        readings(c,1,peer)
        readings(c,1,desktop)
        readings(c,1,anchor)
        d=c.get('/api/activity/devices')
        assert d['otherThrough']==LATER and d['lastImport']
        assert d['days'][DAY]['keystats']['total']['keys']==9
        assert set(d['days'][DAY]['keystats']['parts'])=={anchor,desktop,peer}
    with server(other) as c:
        simulate(other,[DAY])
    second, _=emit(other,t,DAY,DAY)
    rev=merge(host,second)
    assert rev['keys']==3 and DAY in rev['revised'], rev
    assert merge(host,again)['applied']==0
    with server(host) as c:
        readings(c,4)
        delta=check_deltas(c)
        simulate(host,[DAY])
        readings(c,5)
        delta(True)
    op(host,'undo',rev['batch'])
    assert merge(host,second)['undone']
    with server(host) as c:
        readings(c,4)
    op(host,'undo',batch['batch'])
    assert merge(host,first)['undone']
    with server(host) as c:
        readings(c,3)
        readings(c,0,day=LATER)
    op(host,'verify')
    return host,other


def blank_initialized(t):
    p=blank(t)
    (p/'Data/SpaceData').mkdir(parents=True)
    op(p,'init-host')
    return p


def resolve(p, issue, use, **extra):
    req=dict(issue,decision=dict(use=use,**extra))
    return op(p,'resolve',json.dumps(req,ensure_ascii=False))


def test_conflicts(t):
    host=original(blank(t))
    init=op(host,'init-host')
    other=seed(host,t)
    owner=op(other,'verify')['local']
    wind_sources(other,11,2)
    with server(other) as c:
        c.get('/api/activity/refresh',{})
        refresh_words(c)
        assert c.get('/api/activity/devices')['days'][DAY]['words']['shared']
        assert write_day(c,120,writing(c))['mode']=='saved'
    one,stats=emit(other,t)
    assert stats['counts']=={'写作日记录':1} and stats['sharedReferences']>=2, stats
    packed=json.loads(gzip.decompress(one.read_bytes()[39:]))
    for row in packed['streams'][0]['rows']:
        if row['kind'] in ('words','windinput'):
            assert row['base']==row['digest'] and row['value'] is None
    with server(host) as c:
        assert writing(c)['words']==100
    baseline=merge(host,one)
    assert not baseline['conflicts']
    with server(host) as c:
        assert writing(c)['words']==120
        shared=c.get('/api/activity/devices')['days'][DAY]
        assert shared['words']['shared'] and shared['windinput']['shared']
        assert c.get('/api/words/'+DAY)['terms']==[['三个字',2]]
    op(host,'undo',baseline['batch'])
    for p,n,hits,written in [(host,14,5,130),(other,15,6,125)]:
        wind_sources(p,n,hits)
        with server(p) as c:
            c.get('/api/activity/refresh',{})
            refresh_words(c)
            write_day(c,written,writing(c))
            assert writing(c)['words']==written
    two,_=emit(other,t)
    incoming=merge(host,two)
    issues={issue['kind']:issue for issue in incoming['conflicts']}
    assert set(issues)=={'words','windinput','days'},issues
    assert all(len(issue['options'])==3 for issue in issues.values())
    assert op(host,'report')['conflicts']==incoming['conflicts']
    with server(host) as c:
        assert writing(c)['words']==130
        assert writing(c,owner)['words']==125
        assert c.get('/api/words/'+DAY)['terms']==[['三个字',5]]
        assert c.get('/api/words/'+DAY+'?device='+owner)['terms']==[['三个字',6]]
        assert at(c.get('/api/activity')['sources']['windinput']['days'])['totalChars']==19
    chosen=resolve(host,issues['days'],'custom',entry=dict(words=150,durationMinutes=7.5))
    resolve(host,issues['words'],'net')
    resolve(host,issues['windinput'],'sum')
    assert op(host,'report')['conflicts']==[]
    with server(host) as c:
        assert writing(c)['words']==150
        assert c.get('/api/words/'+DAY)['terms']==[['三个字',9]]
        total=at(c.get('/api/activity')['sources']['windinput']['days'])
        assert total['totalChars']==39 and total['activeMillis'] is None,total
        assert c.get('/api/activity')['sources']['windinput']['meta']['max_speed']==60
    op(host,'undo',chosen['batch'])
    resolve(host,issues['days'],owner)
    with server(host) as c:
        assert writing(c)['words']==125
        assert write_day(c,140,writing(c))['mode']=='saved'
        assert writing(c)['words']==140
    # Local data can return to an identical baseline after a cloud sync.
    # A reference supersedes the earlier growth without sending history again.
    wind_sources(other,11,2)
    with server(other) as c:
        c.get('/api/activity/refresh',{})
        refresh_words(c)
    again,stats=emit(other,t)
    assert stats['sharedReferences']>=2
    revision=merge(host,again)
    assert DAY in revision['revised']
    with server(host) as c:
        assert c.get('/api/words/'+DAY)['terms']==[['三个字',5]]
        assert c.get('/api/words/'+DAY+'?device='+owner)['terms']==[['三个字',2]]
    op(host,'undo',revision['batch'])
    with server(host) as c:
        assert c.get('/api/words/'+DAY)['terms']==[['三个字',9]]
    op(host,'verify')


def test_reports(t):
    # The legacy format accepts an aggregate with a known duration but
    # unknown character count. Keep it distinct from an aggregate of zero.
    host=blank_initialized(t)
    other=t/("run-"+uuid4().hex)
    op(host,'seed',other)
    op(other,'activate')
    for p,n in ((host,100),(other,120)):
        with closing(sqlite3.connect(p/MAIN)) as db,db:
            blob=b'synthetic'
            token=hashlib.sha256(blob).hexdigest().upper()
            db.execute("INSERT INTO writing_evidence VALUES(?,?,?,?,?,?,?,?)",
                (token,'example.png',DAY,'history-summary','fixture','image/png',blob,len(blob)))
            db.execute("INSERT INTO writing_history_snapshots VALUES(?,?,?,?,?,?,?,?,?)",
                (DAY,'2020-01-01',n,5,20,n*2,6,0.5,token))
            db.execute("INSERT INTO writing_summaries(as_of,total_words,total_minutes,highest_day_words) VALUES(?,?,?,?)",
                (DAY,n*1000,n*100,1500))
            if p==other:
                db.execute("INSERT INTO writing_summaries(as_of,total_minutes) VALUES(?,?)",(PREV,60))
    data,summary=emit(other,t)
    assert summary['counts']=={'写作累计':2,'写作历史':1}
    received=merge(host,data)
    conflicts={it['kind']:it for it in received['conflicts']}
    assert set(conflicts)=={'summaries','historySnapshots'}
    invalid=dict(conflicts['historySnapshots'],decision=dict(use='custom',entry=dict(writingDays=5,totalHours=60)))
    assert command(host,'resolve',json.dumps(invalid),error=True)
    resolve(host,conflicts['summaries'],'custom',entry=dict(totalWords=130000,totalMinutes=13000))
    history=resolve(host,conflicts['historySnapshots'],'custom',entry=dict(writingDays=130,totalHours=260))
    status=op(host,'report')
    assert not status['conflicts']
    audit=status['journal'][0]['info']
    assert audit['action']=='手动填写' and len(audit['before'])==2
    assert {i['data']['writingDays'] for i in audit['before']}=={100,120}
    assert audit['result']==dict(writingDays=130,totalHours=260)
    with server(host) as c:
        stats=c.get('/api/activity')['sources']['writing']
        assert not stats['days'] and not stats['weeklyReports']
        assert [v['totalWords'] for v in stats['summaries']]==[None,130000]
        assert stats['historySnapshots'][0]['writingDays']==130
        assert 'evidenceId' not in stats['historySnapshots'][0]
        assert c.get('/api/activity/devices')['days'][DAY]['summaries']['manual']
    op(host,'undo',history['batch'])
    assert len(op(host,'report')['conflicts'])==1
    op(host,'undo',received['batch'])
    with server(host) as c:
        stats=c.get('/api/activity')['sources']['writing']
        assert [v['totalWords'] for v in stats['summaries']]==[100000]
        assert stats['historySnapshots'][0]['writingDays']==100


def test_restore(t):
    host=blank_initialized(t)
    other=t/("run-"+uuid4().hex)
    op(host,'seed',other)
    op(other,'activate')
    with server(other) as c:
        simulate(other,[DAY])
    old=shutil.copytree(other,t/'run-fork')
    a,_=emit(other,t)
    merge(host,a)
    with server(old) as c:
        simulate(old,[DAY,DAY])
    b,_=emit(old,t)
    quarantined=merge(host,b)
    assert quarantined['quarantined']==2 and not quarantined['applied'],quarantined
    with server(host) as c:
        readings(c,1)
    for record in quarantined['conflicts']:
        resolve(host,record,'ignore')
    assert not op(host,'report')['conflicts']
    assert merge(host,emit(old,t)[0])['applied']==0
    assert not op(host,'report')['conflicts']
    op(old,'fork')
    owner=op(old,'verify')['local']
    with server(old) as c:
        readings(c,3)
        readings(c,0,owner)
        delta=check_deltas(c)
        simulate(old,[DAY])
        readings(c,4)
        delta(True)
        readings(c,1,owner)
    fork,info=emit(old,t)
    assert info['keys']==3 and info['actions']==1
    merge(host,fork)
    with server(host) as c:
        readings(c,2)
    (old/'Data/SpaceInput/Pending').mkdir(parents=True,exist_ok=True)
    (old/'Data/SpaceInput/Pending/unfinished').write_bytes(b'pending')
    assert command(old,'export',t/'not-ready.jilu',FIRST,LAST,error=True)


def test_damaged(t):
    # Integrity errors must fail on preview, leaving both the database
    # and all device counts usable. Also simulate a committed WAL backup.
    host=blank_initialized(t)
    other=t/("run-"+uuid4().hex)
    op(host,'seed',other)
    op(other,'activate')
    with server(other) as c:
        simulate(other,[DAY])
    file,_=emit(other,t)
    raw=file.read_bytes()
    magic=b'JILU\x01\r\n'
    assert raw[:len(magic)]==magic
    def unpack():
        return json.loads(gzip.decompress(raw[len(magic)+32:]))
    def rewrite(payload):
        temp=t/(uuid4().hex+'.jilu')
        blob=gzip.compress(json.dumps(payload,ensure_ascii=False).encode())
        temp.write_bytes(magic+hashlib.sha256(blob).digest()+blob)
        return temp
    def checksum(value):
        return hashlib.sha256(json.dumps(value,ensure_ascii=False,sort_keys=True,separators=(',',':')).encode()).hexdigest()
    base=unpack()
    assert {row['zone'] for row in base['streams'][0]['rows']}=={base['zone']}
    for broken in ('format','family','negative','overlap','day','identity','words'):
        x=unpack()
        stream=x['streams'][0]
        k=next(a for a in stream['rows'] if a['kind']=='keystats')
        if broken=='format':x['format']=65535
        if broken=='family':x['family']='0'*32
        if broken=='negative':k['value']['leftClicks']=-1
        if broken=='overlap':stream['rows'].append(k)
        if broken=='day':k['day']='2026-02-30'
        if broken=='identity':stream['device']['id']=op(host,'verify')['local']
        if broken=='words':
            k['kind']='words'
            k['value']={'test':0}
        k['digest']=checksum(k['value'])
        assert command(host,'preview',rewrite(x),error=True),broken
    assert op(host,'report')['journal']==[]
    future=unpack()
    day='2099-04-06'
    for item in future['streams'][0]['rows']:
        item['day']=item['value']['date']=day
        item['digest']=checksum(item['value'])
        item['zone']='+03:00' if base['zone']!='+03:00' else '+04:00'
    f=rewrite(future)
    result=merge(host,f)
    assert result['quarantined']==2 and result['warnings'] and not result['applied']
    assert len(result['conflicts'])==2
    with server(host) as c:
        info=c.get('/api/activity/devices')
        row=info['days'][day]['keystats']
        assert row['pending'] and 'total' not in row and len(row['held'])==1
        held=row['held'][0]
        assert held['reason']=='未来日期' and held['owner']==base['streams'][0]['device']['id']
        assert held['data']['keys']==3 and info['otherThrough']!=day
    for problem in result['conflicts']:
        resolve(host,problem,'accept')
    with server(host) as c:
        readings(c,1,day=day)
        simulate(host,[DAY])
    op(host,'undo',result['batch'])
    with server(host) as c:
        readings(c,0,day=day)
        readings(c,1)
    assert merge(host,f)['undone']
    # A received batch that never commits must leave no visible changes.
    crash='''import os,sqlite3,sys
db=sqlite3.connect(sys.argv[1])
db.execute('PRAGMA journal_mode=WAL')
db.execute('PRAGMA cache_size=10')
db.execute('BEGIN IMMEDIATE')
db.execute("UPDATE device_batches SET undone=NULL")
db.execute("UPDATE device_rows SET quarantine=''")
db.execute("INSERT INTO app_state VALUES('power_loss',hex(zeroblob(600000)))")
os._exit(17)
'''
    assert subprocess.run([sys.executable,'-B','-c',crash,str(host/MAIN)],
        creationflags=subprocess.CREATE_NO_WINDOW,timeout=12).returncode==17
    with closing(sqlite3.connect(host/MAIN)) as db:
        assert not db.execute("SELECT value FROM app_state WHERE key='power_loss'").fetchall()
        assert db.execute('PRAGMA integrity_check').fetchall()==[('ok',)]
        assert db.execute('SELECT count(*) FROM device_current').fetchone()[0]==0
        with db:db.execute("INSERT INTO app_state VALUES('last_committed','preserved')")
        assert Path(str(host/MAIN)+'-wal').stat().st_size>0
        from device_snapshot import snapshot
        copy=t/'wal-backup.sqlite'
        snapshot(host/MAIN,copy)
        with closing(sqlite3.connect(copy)) as saved:
            assert saved.execute("SELECT value FROM app_state WHERE key='last_committed'").fetchone()==('preserved',)
    op(host,'verify')


def main():
    sys.path.insert(0,str(ROOT/'scripts'))
    with tempfile.TemporaryDirectory(dir=output(),prefix='dual-') as folder:
        t=Path(folder)
        for test in [test_new_desktop,test_conflicts,test_reports,test_restore,test_clipboard,test_roundtrip,test_damaged]:
            if os.environ.get('ONLY_DEVICES') not in (None,test.__name__):
                continue
            test(t)
            print(test.__name__,flush=True)
        print('devices: offline transfer, integrity, revision, scopes, same-day merge and undo passed')


if __name__=='__main__':
    main()
