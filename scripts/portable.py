"""Build one desktop package for both new installations and upgrades.

All paths in the archive are derived from a verified release manifest and an
explicit allowlist. The current installation and its settings are never walked.
"""
from hashlib import file_digest
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import tomllib

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / 'Cargo.toml').read_text('utf-8'))['workspace']['package']['version']
MARKER = b'SpaceTome / installed Rust workspace v1\n'
REQUEST = 'SpaceTome.setup'
TICKET = b'SpaceTome / desktop package v1\n'
RECEIPT = '.spacetome-installed'
STAGE_PREFIX = f'.stage-Desktop-{VERSION}-'

ROOT_EXES = {'SpaceTome.exe', 'SpaceWindLink.exe', 'SpaceTransfer.exe'}
PROGRAM = 'Modules/'
PROJECT_NAME = 'SpaceTome'
APP = PROJECT_NAME + '/'
BINARIES = {'SpaceNotes.exe':'SpaceNotes/SpaceNotes.exe',
            'SpaceLayout.exe':'SpaceLayout/SpaceLayout.exe', 'SpaceData.exe':'SpaceData/SpaceData.exe',
            'e_sqlite3.dll':'SpaceData/e_sqlite3.dll',
            'WebView2Loader.dll':'Shared/WebView2Loader.dll'}


def digest(file):
    with file.open('rb') as f:
        return file_digest(f,'sha256').hexdigest()


def private_path(name):
    parts = name.casefold().split('/')
    reserved = {'', '.', '..', '.git', 'profile', 'profiles', 'firstrun', 'backups', 'trial',
                'runtime', 'settings', 'config', 'trialbrowser', 'trialcolorview', 'private',
                'data', 'deploy', 'logs', 'experiments', 'node_modules', REQUEST.casefold(), RECEIPT}
    return (':' in name or '\\' in name or any(part in reserved for part in parts)
            or parts[-1].startswith('.env')
            or parts[-1].endswith(('.db', '.sqlite', '.sqlite3', '.initial', '.settings', '.jilu',
                                   '.db-wal', '.db-shm', '-wal', '-shm', '.json', '.yaml', '.csv',
                                   '.dmp', '.mdmp', '.hdmp', '.pdb', '.dbg', '.log', '.ini', '.tmp',
                                   '.bak', '.partial', '.pem', '.key', '.pfx', '.p12', '.zip', '.lnk')))


def programs(release,edition):
    if (edition != 'Desktop' or release.resolve() != release
            or release.parent != ROOT/'.artifacts/packages'
            or not release.name.startswith(STAGE_PREFIX)):
        raise ValueError('需要本版本已验证的程序包')
    result={}
    binaries=dict(BINARIES)
    from editions import components
    binaries['SpaceMonitor.exe']='SpaceMonitor/SpaceMonitor.exe'
    for layout in components(release):
        binaries[layout.name]='SpaceMonitor/'+layout.name
    manifest = release / 'SHA256SUMS.txt'
    if manifest.resolve() != manifest:
        raise ValueError('程序清单不可指向其他目录')
    for line in manifest.read_text('utf-8').splitlines():
        expected,name=line.split('  ',1)
        if private_path(name):
            raise ValueError('程序清单包含无效路径或个人资料')
        file=release/name
        if not file.is_relative_to(release) or file.resolve()!=file or digest(file)!=expected:
            raise ValueError('程序文件校验未通过')
        if name in ROOT_EXES:
            result[name]=file
        elif name in binaries:
            result[PROGRAM+binaries[name]]=file
        elif name.startswith('web/'):
            result[PROGRAM+'Jilu/'+name[4:]]=file
        elif name.startswith('licenses/'):
            result[PROGRAM+'Shared/'+name]=file
    required=ROOT_EXES|{PROGRAM+n for n in binaries.values()}|{
        PROGRAM+'Jilu/index.html', PROGRAM+'Jilu/Render/qjs.exe', PROGRAM+'Jilu/color/index.html'}
    if not required.issubset(result) or not all(
        PROGRAM + "Shared/licenses/SpaceTome/" + name in result
        for name in ("LICENSE", "EXCEPTIONS.md", "THIRD_PARTY.md", "BRAND.md", "SOURCE.txt", "RUST-DEPENDENCIES.tsv")
    ):
        raise ValueError('程序清单不完整')
    shell=result[PROGRAM+'Jilu/index.html'].read_text('utf-8')
    if 'data-edition="Desktop"' not in shell:
        raise ValueError('程序与网页版本不一致')
    return result


def textfile(text):
    return (text.strip().replace('\r\n','\n')+'\n').replace('\n','\r\n').encode('utf-8-sig')


def guide():
    return textfile(f"""SpaceTome · 方寸之书 {VERSION}    Windows 10 / 11 x64

安装与更新共用这一个压缩包。请把完整的 SpaceTome 文件夹解压到新的本地可写目录，勿覆盖解压。

第一次使用
双击 SpaceTome.exe。程序会在同一目录建立空白 Profile 并打开主面板。
日用时会启用全局快捷键、本机活动统计和任务栏读数。程序不会自动设置开机启动。

已有资料
首次启动新目录中的程序前，请保存便笺和文稿，退出正在运行的 SpaceTome，备份原目录。
将原目录的完整 Profile（包括隐藏文件）复制到新目录，与 Modules 并列，再双击 SpaceTome.exe。
若在另一台电脑使用，请先通过 SpaceTransfer.exe 为新电脑准备独立 Profile。
不要只复制数据库，也不要复制原程序或安装标记，也不要合并两台电脑的 Profile。
核对历史、设备、便笺和设置。如果已设置开机启动，请更新快捷方式的目标和工作目录，保留 --daily。
安装中断或资料异常时请保留现场和原目录。不要自行补标记或用空资料覆盖原件。

开始使用
默认按 Shift＋空格唤出主面板，按空格＋F1 查看操作表，空格＋F2 打开便笺，空格＋F6 查看迹录。
左键点击托盘 S 图标查看概览。未安装清风也可以使用。SpaceWindLink.exe 可关联本机可信的清风目录。
剪藏历史默认关闭。在「设置 → 剪藏」开启后，可能保存原文、图片和文件路径。
个人资料和备份保存在本机 Profile，未加密，请妥善保管。

许可和第三方清单见 Modules/Shared/licenses/SpaceTome，源码包名称和校验值见其中的 SOURCE.txt。""")


def installed_files(release, edition):
    """Select the verified program tree and its installed checksum list."""
    items = programs(release, edition)
    manifest = ''.join(f'{digest(file)}  {name[len(PROGRAM):]}\n'
                       for name, file in sorted(items.items()) if name.startswith(PROGRAM))
    items[PROGRAM + 'SHA256SUMS.txt'] = manifest.encode()
    return items


def package(release, edition, destination):
    items = installed_files(release, edition)
    items['使用说明.txt'] = guide()
    items[REQUEST] = TICKET
    return write_zip(items, destination, edition)


def write_zip(items, destination, edition):
    """Write only the supplied entries and verify them before publishing the file."""
    total = sum(p.stat().st_size if isinstance(p, Path) else len(p) for p in items.values())
    if destination.exists():
        raise FileExistsError(destination)
    partial=destination.with_name(destination.name+'.partial')
    with ZipFile(partial,mode='x',compression=ZIP_DEFLATED,compresslevel=9) as z:
        for name,value in sorted(items.items()):
            if isinstance(value,Path): z.write(value,APP+name)
            else: z.writestr(APP+name,value)
    with ZipFile(partial) as z:
        if z.testzip() or len(z.namelist())!=len(items) or set(z.namelist())!={APP+n for n in items}:
            raise ValueError('压缩包校验失败')
        for name,value in items.items():
            if z.read(APP+name)!=(value.read_bytes() if isinstance(value,Path) else value):
                raise ValueError('文件校验失败 '+name)
    partial.rename(destination)
    return dict(version=VERSION,edition=edition,entries=len(items),uncompressed=total,
                bytes=destination.stat().st_size,sha256=digest(destination))


def distribute(release, edition):
    prefix = f'{PROJECT_NAME}-{edition}-{VERSION}-win64'
    file=release.parent/(prefix+'.zip')
    i=1
    while file.exists() or file.with_name(file.name+'.partial').exists():
        i+=1
        file=release.parent/f'{prefix}-{i}.zip'
    print('Verified',file,package(release,edition,file))
    return file
