"""Build program-only updates and blank first-use packages.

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
REQUEST = 'FirstRun/desktop.v1'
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
                'data', 'deploy', 'logs', 'experiments', 'node_modules'}
    return (':' in name or '\\' in name or any(part in reserved for part in parts)
            or parts[-1].startswith('.env')
            or parts[-1].endswith(('.db', '.sqlite', '.sqlite3', '.initial', '.settings', '.jilu',
                                   '.db-wal', '.db-shm', '-wal', '-shm', '.json', '.yaml', '.csv',
                                   '.dmp', '.mdmp', '.hdmp', '.pdb', '.dbg', '.log', '.ini', '.tmp',
                                   '.bak', '.partial', '.pem', '.key', '.pfx', '.p12', '.zip', '.lnk')))


def programs(release,edition):
    if (edition != 'Desktop' or release.resolve() != release
            or release.parent != ROOT/'.artifacts/packages'
            or not release.name.startswith(f'SpaceTome-Trial-{edition}-{VERSION}-win64')):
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


def guide(edition, *, fresh=False):
    if fresh:
        return textfile(f"""SpaceTome · 方寸之书 {VERSION}    首次使用    Windows 10 / 11 x64

已在使用 SpaceTome？请改用「仅更新程序」包，保留原来的 Profile。
只想体验快捷键？请用名称中带 Trial 的试用包。日用版会启用全局快捷键、本机活动统计和任务栏读数。

将整个 SpaceTome 文件夹解压到本机可写的新位置，双击 SpaceTome.exe。
首次启动会在程序旁建立 Profile，并打开主面板。默认按 Shift＋空格唤出，左键点托盘 S 图标查看概览。
按空格＋F2 打开便笺，空格＋F6 查看迹录。未安装清风也可以正常使用。
在「设置 → 剪藏」主动开启记录后，可用 Alt＋V 查看历史。剪藏会保存原文、图片和文件路径。
个人资料与自动备份保存在本机 Profile，未加密。在「设置 → 数据与备份」查看规则和资料位置。
程序不会自动设置开机启动。退出前请保存便笺，通过 S 图标的菜单正常退出。

以后升级请使用「仅更新程序」包。不要覆盖解压、复制 FirstRun 或单独替换数据库。
如首次启动中断，请保留原目录，重新解压到新位置。""")
    return textfile(f"""SpaceTome {VERSION} · {edition} 程序更新包

本包不会创建空白资料。初次使用请用「首次使用」包。若已在主机用 SpaceTransfer 为新电脑准备 Profile，请把本包解压到新目录，与该 Profile 并列。
先保存写作和便笺，关闭布局及迁移工具。恢复记录后按空格＋F6 提交计数，确认无保存错误后正常退出，备份整个旧目录。
也可左键点托盘 S 图标，从概览左下角进入「运行状态」，点「保存统计」并等待「键鼠统计已保存」。
把更新包解压到新的空目录。不要覆盖解压，也不要混用两台电脑的资料。
从 0.9.0 或之后的相同资料格式升级，复制本机的整个 Profile 文件夹到新目录，让它与 Modules 并列。
从更早版本升级，请先按源码中的 scripts/migration/README.md 离线迁移资料副本。不要只改标记或覆盖原来的资料。
确认 Profile 里有 .space-rust-daily-v1 标记，保留全部子目录和数据库旁文件。不要复制旧 app 或 Modules。
双击「SpaceTome.exe」，确认历史、设备名称、便笺和设置。如已设开机启动，请将快捷方式改指根目录的 SpaceTome.exe，工作目录为安装根目录，参数为 --daily。
用「SpaceWindLink.exe」关联本机可信的清风目录。点击迹录「刷新」或导出时，程序会调用已安装的「每日词云」扩展处理待分词批次。
如有异常先正常退出并保留新目录。恢复原有版本时保留当次生成的新资料供核查。
此包不含个人资料。""")


def installed_files(release, edition):
    """Select the verified program tree and its installed checksum list."""
    items = programs(release, edition)
    manifest = ''.join(f'{digest(file)}  {name[len(PROGRAM):]}\n'
                       for name, file in sorted(items.items()) if name.startswith(PROGRAM))
    items[PROGRAM + 'SHA256SUMS.txt'] = manifest.encode()
    return items


def package(release, edition, destination, *, fresh=False):
    items = installed_files(release, edition)
    items['使用说明.txt' if fresh else '程序更新说明.txt'] = (
        guide(edition, fresh=fresh) +
        "\r\n许可和第三方清单见 Modules/Shared/licenses/SpaceTome，源码包名称和校验值见其中的 SOURCE.txt。\r\n".encode()
    )
    if fresh:
        items[REQUEST] = MARKER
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


def distribute(release,edition, *, fresh=False):
    purpose='首次使用' if fresh else '仅更新程序'
    prefix=f'{PROJECT_NAME}-{edition}-Win10-x64-{VERSION}-{purpose}'
    file=release.parent/(prefix+'.zip')
    i=1
    while file.exists() or file.with_name(file.name+'.partial').exists():
        i+=1
        file=release.parent/f'{prefix}-{i}.zip'
    print('Verified',purpose,file,package(release,edition,file,fresh=fresh))
    return file
