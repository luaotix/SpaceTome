#![forbid(unsafe_code)]

use std::os::windows::fs::MetadataExt;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub use space_platform::{check_file, checked_dir};
pub mod bundle;
pub mod config;
pub mod delivery;
pub mod fixture;
pub mod keyboard;
pub mod protection;
pub mod theme;

fn reject_links(root: &Path) -> io::Result<()> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let info = fs::symlink_metadata(entry.path())?;
            if info.file_attributes() & 0x400 != 0 {
                return Err(io::Error::other("隔离资料内存在链接"));
            }
            if info.is_dir() {
                pending.push(entry.path());
            } else {
                check_file(&entry.path())?;
            }
        }
    }
    Ok(())
}

pub fn prepare(base: &Path) -> io::Result<PathBuf> {
    for parent in base.ancestors() {
        checked_dir(parent)?;
        if let Some(n) = parent.file_name().and_then(|s| s.to_str()) {
            if [
                "profile",
                "profiles",
                "private",
                "Data",
                "Config",
                "DesktopNext",
                "Archive",
            ]
            .iter()
            .any(|name| name.eq_ignore_ascii_case(n))
            {
                return Err(io::Error::other("请在独立目录调试，不可在日用目录下启动"));
            }
        }
    }
    let root = base.join("Trial");
    match fs::create_dir(&root) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => checked_dir(&root)?,
        Err(e) => return Err(e),
    }
    reject_links(&root)?;
    let marker = root.join(".spacetome-trial-v1");
    const STAMP: &str = "SpaceTome / isolated Rust workspace v1\n";
    if !marker.exists() {
        if fs::read_dir(&root)?.next().is_some() {
            return Err(io::Error::other("隔离目录有其他资料，已拒绝接管"));
        }
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)?;
        file.write_all(STAMP.as_bytes())?;
        file.sync_all()?;
    }
    if fs::read_to_string(&marker)? != STAMP {
        return Err(io::Error::other("隔离资料身份不匹配"));
    }
    Ok(root)
}

pub fn daily_mode() -> bool {
    static MODE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let args = std::env::args_os().skip(1).collect::<Vec<_>>();
        args.iter().any(|s| s == "--daily") || (args.is_empty() && installed())
    })
}
pub mod install;
pub const PROFILE_DIR: &str = "Profile";
pub const OLD_PROFILE: &str = "Rust/profiles/daily";

pub fn installed() -> bool {
    std::env::current_exe()
        .ok()
        .is_some_and(|exe| install::root_for(&exe).is_some())
}

/// The private harness must be both outside WinSta0 and staged in .artifacts.
pub fn isolated_station() -> bool {
    static MODE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        std::env::current_exe().is_ok_and(|p| {
            p.ancestors()
                .any(|a| a.file_name().is_some_and(|n| n == ".artifacts"))
        }) && space_platform::noninteractive_station()
    })
}

/// Resolving a daily path never creates a profile. Only the host can request
/// initialization during a manual launch from a freshly extracted package.
/// Checking specific subfolders avoids walking a growing backup tree on every F2.
pub fn workspace(base: &Path) -> io::Result<PathBuf> {
    if !daily_mode() {
        return prepare(base);
    }
    let exe = std::env::current_exe()?;
    let root = install::root_for(&exe)
        .filter(|_| exe.parent() == Some(base))
        .ok_or_else(|| {
            io::Error::other("请从安装根目录启动 SpaceTome.exe，并保留 Modules 和 Profile 目录")
        })?;
    checked_dir(base)?;
    if base != root {
        checked_dir(base.parent().unwrap())?;
    }
    installed_profile(root)
}

/// No auto-migration on startup. If a new archive was extracted onto an older
/// installation, neither copy of the user's profile may be silently selected.
pub fn installed_profile(install: &Path) -> io::Result<PathBuf> {
    if install.join(install::FIRST_RUN).try_exists()? {
        return Err(io::Error::other(
            "检测到未完成的初始化。请保留原目录，重新解压到新目录。",
        ));
    }
    if install.join(install::SETUP).try_exists()?
        && install.join(install::INSTALLED).try_exists()?
    {
        return Err(io::Error::other(
            "请勿覆盖解压。请先备份原目录，再把程序包解压到新目录。",
        ));
    }
    if install.join(OLD_PROFILE).try_exists()? || install.join("app").try_exists()? {
        return Err(io::Error::other(
            "此处已有其他资料。请将程序包解压到新目录，按说明保留原资料。",
        ));
    }
    let root = install.join(PROFILE_DIR);
    if !root.try_exists()? {
        return Err(io::Error::other(
            "缺少 Profile。升级请完整复制原来的 Profile。首次使用请将程序包完整解压到新目录，双击 SpaceTome.exe。",
        ));
    }
    for dir in root.ancestors() {
        checked_dir(dir)?;
    }
    let marker = root.join(install::DAILY_MARKER);
    check_file(&marker)?;
    if fs::read(marker)? != install::DAILY_STAMP {
        return Err(io::Error::other(
            "资料版本不匹配。请先按升级说明迁移完整的 Profile，切勿只改标记或覆盖原目录。",
        ));
    }
    if root.join("run").try_exists()? {
        return Err(io::Error::other(
            "检测到无法识别的运行目录。请检查 Profile，勿混合不同的资料目录。",
        ));
    }
    for sub in ["Config", "Settings", "Data", "Runtime", "Backups"] {
        let dir = root.join(sub);
        if dir.try_exists()? {
            checked_dir(&dir)?;
        }
    }
    bundle::active(&root)?;
    Ok(root)
}
#[cfg(test)]
mod installation_tests {
    use super::*;

    #[test]
    fn only_a_single_marked_profile_can_be_used() -> io::Result<()> {
        let dir =
            crate::test_output::root().join(format!("install-{}", space_platform::random_id()?));
        let profile = dir.join("Profile");
        let marker = profile.join(".space-rust-daily-v1");
        fs::create_dir_all(&profile)?;
        assert!(installed_profile(&dir).is_err());
        fs::write(&marker, "invalid")?;
        assert!(installed_profile(&dir).is_err());
        fs::write(&marker, "SpaceTome / installed Rust workspace v1\n")?;
        assert_eq!(installed_profile(&dir)?, profile);
        fs::create_dir(dir.join(install::FIRST_RUN))?;
        assert!(installed_profile(&dir).is_err());
        fs::remove_dir(dir.join(install::FIRST_RUN))?;
        fs::create_dir(dir.join("app"))?;
        assert!(installed_profile(&dir).is_err());
        fs::remove_dir(dir.join("app"))?;
        fs::create_dir(profile.join("run"))?;
        assert!(installed_profile(&dir).is_err());
        fs::rename(profile.join("run"), profile.join("Runtime"))?;
        assert_eq!(installed_profile(&dir)?, profile);
        fs::create_dir_all(dir.join("Rust/profiles/daily"))?;
        assert!(installed_profile(&dir).is_err());
        assert!(!profile.join("Data").exists());
        assert_eq!(
            fs::read(&marker)?,
            b"SpaceTome / installed Rust workspace v1\n"
        );
        fs::remove_dir_all(dir)
    }
}

pub fn profile() -> PathBuf {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        workspace(std::env::current_exe().unwrap().parent().unwrap()).expect("隔离工作目录不可用")
    })
    .clone()
}

/// The notes window and offline recovery must contend for the same file,
/// including profiles which still keep separate Config files.
pub fn notes_lock(root: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut dir = root.to_owned();
    let parts: &[&str] = if bundle::active(root)? {
        &["Runtime"]
    } else {
        &["Config", "SpaceNotes"]
    };
    for part in parts {
        dir.push(part);
        if !dir.try_exists()? {
            fs::create_dir(&dir)?;
        }
        checked_dir(&dir)?;
    }
    let lock = dir.join("SpaceNotes.lock");
    if lock.try_exists()? {
        check_file(&lock)?;
    }
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(lock)
}

/// Keep the existing per-profile, per-mode name so recovery can reserve the
/// layout editor without sending a toggle to a running window.
pub fn layout_instance(
    root: &Path,
    desktop: bool,
) -> io::Result<(std::os::windows::io::OwnedHandle, bool)> {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    root.to_string_lossy().to_lowercase().hash(&mut hash);
    desktop.hash(&mut hash);
    space_platform::process::instance_lock(&format!(
        r"Local\SpaceLayout.Window.{:X}",
        hash.finish()
    ))
}

#[cfg(test)]
#[path = "../../tests/output.rs"]
mod test_output;
