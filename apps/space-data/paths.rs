use super::*;
use std::os::windows::{
    ffi::OsStrExt,
    fs::{MetadataExt, OpenOptionsExt},
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ,
};
pub fn name_ok(s: &str) -> bool {
    !s.trim().is_empty()
        && !s.ends_with(['.', ' '])
        && !s.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c))
}
pub fn at(root: &Path, parts: &[&str]) -> Result<PathBuf> {
    let mut path = root.to_owned();
    for part in parts {
        ensure!(name_ok(part), "无效文件名");
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(m) => ensure!(
                m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
                "不允许目录联接"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(path)
}
pub fn database(root: &Path, name: &str) -> Result<PathBuf> {
    for suffix in ["-wal", "-shm", "-journal"] {
        at(root, &[&format!("{name}{suffix}")])?;
    }
    at(root, &[name])
}
pub(crate) fn local(raw: &str) -> Result<PathBuf> {
    let b = raw.as_bytes();
    ensure!(
        b.len() >= 4 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\'),
        "需要本地绝对路径"
    );
    let drive = Path::new(&raw[..3]);
    let text: Vec<_> = drive.as_os_str().encode_wide().chain(Some(0)).collect();
    ensure!(
        matches!(unsafe { GetDriveTypeW(text.as_ptr()) }, 2 | 3),
        "仅限本地磁盘"
    );
    let s = raw[3..].trim_end_matches(['\\', '/']);
    at(drive, &s.split(['\\', '/']).collect::<Vec<_>>())
}
pub fn isolated(s: &str) -> Result<PathBuf> {
    let p = local(s)?;
    let exe = std::env::current_exe()?;
    let root = exe
        .ancestors()
        .find(|a| a.join("Cargo.toml").is_file() && a.join("apps/space-data/main.rs").is_file())
        .context("测试目录需要开发版")?;
    ensure!(
        [".artifacts", "private"]
            .iter()
            .any(|d| p.starts_with(root.join(d)) && p != root.join(d)),
        "仅限隔离工作区"
    );
    Ok(p)
}
pub fn read(file: &Path, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut f = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(file)?;
    let len = f.metadata()?.len();
    ensure!(len <= limit, "文件过大");
    let mut bytes = vec![0u8; len as usize];
    f.read_exact(&mut bytes)?;
    Ok(bytes)
}
pub fn text(raw: &[u8]) -> Result<&str> {
    Ok(std::str::from_utf8(raw)?.trim_start_matches('\u{feff}'))
}
pub struct Settings<'a> {
    profile: &'a Path,
    pub data: Value,
}
impl<'a> Settings<'a> {
    pub fn new(profile: &'a Path) -> Result<Self> {
        let file = at(profile, &["Config", "SpaceData", "Sources.json"])?;
        let data = if let Some(raw) = space_storage::config::read(&file)? {
            ensure!(raw.len() <= 1024 * 1024, "来源设置文件过大");
            strict::parse(&raw, 4)?
        } else {
            json!({})
        };
        strict::fields(&data, &["windInputDir", "windInputInstallDir", "appIcons"])?;
        Ok(Self { profile, data })
    }
    pub fn resolve(&self, value: &Value) -> Result<PathBuf> {
        let raw = value.as_str().context("配置需要本地绝对路径")?;
        if let Some(root) = self.profile.ancestors().find(|a| {
            a.file_name()
                .is_some_and(|n| n == ".artifacts" || n == "private")
        }) {
            let path = Path::new(raw);
            ensure!(path.starts_with(root), "隔离模式禁止读取日用来源");
        } else if !space_storage::daily_mode() {
            ensure!(
                Path::new(raw).starts_with(self.profile),
                "隔离运行时只能使用指定目录中的来源"
            );
        }
        local(raw)
    }
    pub fn input(&self) -> Result<PathBuf> {
        if let Some(v) = self.data.get("windInputDir") {
            let p = self.resolve(v)?;
            ensure!(p.is_dir(), "来源目录不可用");
            Ok(p)
        } else {
            at(self.profile, &["Sources", "WindInput"])
        }
    }
    pub fn defaults(&self, input: &Path) -> Result<PathBuf> {
        if let Some(v) = self.data.get("windInputInstallDir") {
            let p = self.resolve(v)?;
            ensure!(p.is_dir(), "默认目录不可用");
            at(&p, &["data"])
        } else {
            at(input, &["data"])
        }
    }
}

pub fn space_required(dir: &Path, bytes: u64) -> Result<()> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let folder = dir.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let mut available = 0;
    ensure!(
        unsafe {
            GetDiskFreeSpaceExW(
                folder.as_ptr(),
                &mut available,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } != 0,
        "无法检查可用空间，请确认目标位置可用"
    );
    ensure!(
        available >= bytes,
        "可用空间不足。请在目标磁盘至少留出 {} MiB",
        bytes.div_ceil(1024 * 1024)
    );
    Ok(())
}
