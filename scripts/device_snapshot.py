"""Offline helpers for detached device stores and synthetic migration tests.

There is no installation discovery, private archive layout or CLI here.
"""
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import subprocess

from portable import ROOT, digest

STATS=Path('Data/SpaceData')
MAIN=STATS/'SpaceData.db'
WORDS=STATS/'WindInput/SpaceData.Words.db'
SUFFIXES=('-wal','-shm','-journal')


def checked(db):
    if db.execute('PRAGMA integrity_check').fetchall()!=[('ok',)] or db.execute('PRAGMA foreign_key_check').fetchone():
        raise ValueError('资料完整性检查失败')


def read(path):
    if not path.is_file() or path.resolve()!=path:
        raise ValueError('缺少必需的统计文件，或路径不是普通文件')
    if any(Path(str(path)+s).exists() and Path(str(path)+s).stat().st_size for s in ('-wal','-journal')):
        # On an archived copy, allow recovery by SQLite and keep committed WAL.
        return sqlite3.connect(path.as_uri()+'?mode=ro',uri=True)
    return sqlite3.connect(path.as_uri()+'?mode=ro&immutable=1',uri=True)


def snapshot(source,target):
    if target.exists():
        raise FileExistsError(target)
    target.parent.mkdir(parents=True,exist_ok=True)
    with closing(read(source)) as src, closing(sqlite3.connect(target)) as dst:
        checked(src)
        src.backup(dst)
        checked(dst)
        dst.execute('PRAGMA journal_mode=DELETE')


def finish(path):
    if not path.is_file():
        raise FileNotFoundError(path)
    with closing(sqlite3.connect(path)) as db:
        if db.execute('PRAGMA wal_checkpoint(TRUNCATE)').fetchone()[0]:
            raise ValueError('资料仍被占用')
        if db.execute('PRAGMA journal_mode=DELETE').fetchone()[0]!='delete':
            raise ValueError('未能封存统计文件')
        checked(db)
    if any(Path(str(path)+s).exists() for s in SUFFIXES):
        raise ValueError('存在未封存的辅助文件')


def staged(path):
    path=path.resolve()
    if ROOT/'.artifacts' not in path.parents:
        raise ValueError('只允许在 .artifacts 内制作临时副本')
    return path


def operate(exe,profile,*args):
    out=subprocess.run([exe,'--profile',staged(profile),'--devices',*args],
                       cwd=exe.parent,creationflags=subprocess.CREATE_NO_WINDOW,
                       stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=180)
    if out.returncode:
        raise ValueError('设备资料处理失败 '+str(args[0])+' '+out.stderr.decode('utf8','replace')[:280])
    return json.loads(out.stdout)['result']


def rows(profile):
    with closing(read(profile/MAIN)) as db:
        checked(db)
        results=dict(db.execute("SELECT source,count(*) FROM activity_days GROUP BY source"))
        for name,table in [('days','writing_days'),('weeklyReports','writing_weeks'),
                           ('summaries','writing_summaries'),('historySnapshots','writing_history_snapshots'),
                           ('space','space_days')]:
            results[name]=db.execute('SELECT count(*) FROM '+table).fetchone()[0]
    if (profile/WORDS).exists():
        with closing(read(profile/WORDS)) as db:
            checked(db)
            results['words']=db.execute('SELECT count(DISTINCT day) FROM daily_words').fetchone()[0]
    return {k:n for k,n in results.items() if n}


def initialize(exe,closed,store):
    """Create an installation candidate, validating that only additive device
    metadata, revisions and the captured baseline changed."""
    staged(store)
    before=rows(closed)
    snapshot(closed/MAIN,store/MAIN)
    if (closed/WORDS).is_file(): snapshot(closed/WORDS,store/WORDS)
    result=operate(exe,store,'init-host')
    if rows(store)!=before:raise ValueError('初始化后原统计类别或日期数发生变化')
    with closing(read(closed/MAIN)) as src, closing(read(store/MAIN)) as dst:
        for table, in src.execute("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'"):
            if table in ('source_revisions','app_state') or table.startswith('device_'):continue
            if not table.replace('_','').isalnum():raise ValueError('统计表名异常')
            # Preserve exact values for every original row. Sort by the actual
            # primary key, including tables with only one key column.
            cols=list(src.execute('PRAGMA table_info("'+table+'")'))
            key=[str(c[0]+1) for c in sorted(cols,key=lambda v:v[5]) if c[5]]
            query='SELECT * FROM "'+table+'" ORDER BY '+(','.join(key) or 'rowid')
            from itertools import zip_longest
            if any(a!=b for a,b in zip_longest(src.execute(query),dst.execute(query))):
                raise ValueError('初始化改变了原统计表 '+table)
        for key,value in src.execute("SELECT key,value FROM app_state"):
            if dst.execute('SELECT value FROM app_state WHERE key=?',(key,)).fetchone()!=(value,):
                raise ValueError('初始化改变了既有状态')
        if 'rows' in result and dict(dst.execute("SELECT kind,count(*) FROM device_current GROUP BY kind"))!=before:
            raise ValueError('既有历史内容不完整')
    verified=operate(exe,store,'verify')
    finish(store/MAIN)
    return dict(rows=before,days=verified['days'],db=digest(store/MAIN))
