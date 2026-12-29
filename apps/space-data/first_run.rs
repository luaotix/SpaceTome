//! One desktop package supports both startup paths. A failed
//! initialization can never publish a partially populated daily workspace.
use crate::{db, devices, maintenance, monitor, paths};
use anyhow::{ensure, Context, Result};
use space_storage::{
    bundle, check_file, checked_dir,
    install::{self, Module, DAILY_MARKER, DAILY_STAMP, FIRST_RUN, INSTALLED, SETUP, SETUP_STAMP},
    PROFILE_DIR,
};
use std::{fs, path::Path};

#[derive(Clone, Copy)]
pub(super) enum Mode {
    New,
    Upgrade,
}

pub(super) fn initialize(exe: &Path, mode: Mode) -> Result<()> {
    let root = install::root_for(exe).context("请完整解压桌面版")?;
    ensure!(Module::SpaceData.checked(root)? == exe);
    for module in Module::ALL {
        module.checked(root)?;
    }
    for parts in [
        ["Modules", "SpaceData", "e_sqlite3.dll"],
        ["Modules", "Shared", "WebView2Loader.dll"],
        ["Modules", "Jilu", "index.html"],
    ] {
        check_file(&paths::at(root, &parts)?)?;
    }
    prepare(root, mode)
}

fn prepare(root: &Path, mode: Mode) -> Result<()> {
    paths::local(root.to_str().context("安装路径不可用")?)?;
    for parent in root.ancestors() {
        checked_dir(parent)?;
        ensure!(
            !parent.join(DAILY_MARKER).try_exists()?,
            "不能在现有个人资料内安装"
        );
    }
    for name in [
        FIRST_RUN, "Rust", "app", "Config", "Settings", "Data", "Runtime", "Backups", "Trial",
    ] {
        ensure!(
            !paths::at(root, &[name])?.try_exists()?,
            "此处已有其他资料或上次初始化中断，请解压到新目录"
        );
    }
    let request = paths::at(root, &[SETUP])?;
    check_file(&request)?;
    ensure!(
        fs::metadata(&request)?.len() == SETUP_STAMP.len() as u64
            && fs::read(&request)? == SETUP_STAMP,
        "桌面版文件不完整，请重新解压"
    );
    let receipt = paths::at(root, &[INSTALLED])?;
    ensure!(
        !receipt.try_exists()?,
        "请勿覆盖解压，请把桌面版解压到新目录"
    );
    let profile = paths::at(root, &[PROFILE_DIR])?;
    match mode {
        Mode::Upgrade => {
            // Never create, fix or replace any part of an existing profile.
            space_storage::installed_profile(root).context("请检查完整的 Profile 和资料标记")?;
            let stats = paths::at(&profile, &["Data", "SpaceData"])?;
            checked_dir(&stats)?;
            bundle::load(&profile).context("个人设置缺失或损坏")?;
            let main = paths::database(&stats, "SpaceData.db")?;
            check_file(&main).context("迹录主库缺失或不可用")?;
            // This validation is only done once when consuming the package
            // request, never on each ordinary launch.
            let conn = db::open(&main, false, false)?;
            db::check(&conn, 4)?;
            devices::check_identity(&conn)?;
            return db::install_new(&request, &receipt);
        }
        Mode::New => ensure!(!profile.try_exists()?, "这里已有 Profile，未新建或替换资料"),
    }

    // Only one launch may stage the workspace. Keep interrupted setup visible
    // and never resume or delete an unknown directory on the next launch.
    let stage = root.join(FIRST_RUN);
    fs::create_dir(&stage)?;
    checked_dir(&stage)?;
    let data = stage.join("Data");
    fs::create_dir(&data)?;
    checked_dir(&data)?;
    let stats = data.join("SpaceData");
    fs::create_dir(&stats)?;
    checked_dir(&stats)?;
    fs::create_dir(data.join("SpaceNotes"))?;
    fs::create_dir(stage.join("Runtime"))?;
    fs::create_dir(stage.join("Backups"))?;
    bundle::create_empty(&stage)?;
    let main = paths::database(&stats, "SpaceData.db")?;
    ensure!(!main.try_exists()?, "发现已有迹录主库");
    let created = devices::init_host(&stats)?;
    ensure!(created["rows"] == 0, "新资料不应包含历史");
    {
        let mut conn = db::open(&main, true, false)?;
        monitor::start_empty(&mut conn)?;
        maintenance::verify(&conn)?;
    }
    // Both moves refuse to overwrite. Consuming the request first prevents a
    // missing profile from being silently created again, even after a crash.
    use std::io::Write;
    fs::File::create_new(stage.join(DAILY_MARKER))?.write_all(DAILY_STAMP)?;
    db::install_new(&request, &receipt)?;
    db::install_new(&stage, &profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn package() -> Result<PathBuf> {
        let root =
            crate::test_output::root().join(format!("首次 安装-{}", space_platform::random_id()?));
        fs::create_dir_all(&root)?;
        fs::write(root.join(SETUP), SETUP_STAMP)?;
        Ok(root)
    }

    #[test]
    fn fresh_installations_are_independent_and_consumed_once() -> Result<()> {
        let new = || -> Result<(String, String)> {
            let root = package()?;
            prepare(&root, Mode::New)?;
            let profile = space_storage::installed_profile(&root)?;
            assert!(!root.join(FIRST_RUN).exists() && !profile.join("Config").exists());
            assert!(bundle::load(&profile)?.is_empty());
            assert!(bundle::create_empty(&profile).is_err());
            let db = db::open(&profile.join("Data/SpaceData/SpaceData.db"), false, false)?;
            let identity = db.query_row("SELECT family,local FROM device_workspace", [], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            assert!(db
                .prepare("SELECT 1 FROM monitor_meta WHERE key='enabled' AND value='1'")?
                .exists([])?);
            for table in ["monitor_history", "monitor_days", "source_days"] {
                assert!(!db.prepare(&format!("SELECT 1 FROM {table}"))?.exists([])?);
            }
            drop(db);
            assert!(prepare(&root, Mode::New).is_err());
            fs::rename(&profile, root.join("saved"))?;
            assert!(prepare(&root, Mode::New).is_err());
            assert!(!profile.exists());
            Ok(identity)
        };
        let (a, b) = new()?;
        let (c, d) = new()?;
        assert_ne!(a, c);
        assert_ne!(b, d);
        Ok(())
    }

    #[test]
    fn upgrade_requires_the_complete_profile_and_consumes_only_the_ticket() -> Result<()> {
        let root = package()?;
        assert!(prepare(&root, Mode::Upgrade).is_err());
        assert!(!root.join(PROFILE_DIR).exists());
        let origin = package()?;
        prepare(&origin, Mode::New)?;
        let profile = root.join(PROFILE_DIR);
        fs::rename(origin.join(PROFILE_DIR), &profile)?;
        let main = profile.join("Data/SpaceData/SpaceData.db");
        let hidden = profile.join(DAILY_MARKER);
        let original = fs::read(&main)?;
        fs::rename(&main, profile.join("save"))?;
        assert!(prepare(&root, Mode::Upgrade).is_err());
        for bad in [&b""[..], b"not a database"] {
            fs::write(&main, bad)?;
            assert!(prepare(&root, Mode::Upgrade).is_err());
            assert_eq!(fs::read(&main)?, bad);
            assert_eq!(fs::read(root.join(SETUP))?, SETUP_STAMP);
        }
        fs::remove_file(&main)?;
        fs::rename(profile.join("save"), &main)?;
        let settings = profile.join(bundle::DIR).join(bundle::FILE);
        let saved = fs::read(&settings)?;
        fs::write(&settings, b"damaged")?;
        assert!(prepare(&root, Mode::Upgrade).is_err());
        assert_eq!(fs::read(&settings)?, b"damaged");
        assert_eq!(fs::read(root.join(SETUP))?, SETUP_STAMP);
        fs::write(&settings, &saved)?;
        fs::write(&hidden, b"wrong")?;
        assert!(prepare(&root, Mode::Upgrade).is_err());
        assert_eq!(fs::read(&hidden)?, b"wrong");
        fs::write(hidden, DAILY_STAMP)?;
        assert!(prepare(&root, Mode::New).is_err());
        prepare(&root, Mode::Upgrade)?;
        assert!(!root.join(SETUP).exists());
        assert_eq!(fs::read(root.join(INSTALLED))?, SETUP_STAMP);
        assert_eq!(fs::read(&main)?, original);
        assert_eq!(fs::read(settings)?, saved);
        fs::write(root.join(SETUP), SETUP_STAMP)?;
        assert!(prepare(&root, Mode::Upgrade).is_err());
        fs::rename(&profile, root.join("saved"))?;
        assert!(prepare(&root, Mode::New).is_err());
        assert!(!profile.exists());
        Ok(())
    }

    #[test]
    fn mixed_or_incomplete_installations_are_not_repaired() -> Result<()> {
        for name in [
            PROFILE_DIR,
            "Rust/profiles/daily",
            "app",
            "Trial",
            "Config",
            "FirstRun/Data",
        ] {
            let root = package()?;
            fs::create_dir_all(root.join(name))?;
            let old = root.join(name).join("original");
            fs::write(&old, b"unchanged")?;
            assert!(prepare(&root, Mode::New).is_err());
            assert_eq!(fs::read(old)?, b"unchanged");
            assert!(!root.join(PROFILE_DIR).join(DAILY_MARKER).exists());
            assert!(!root.join(FIRST_RUN).join(bundle::DIR).exists());
        }
        let root = package()?;
        let ticket = root.join(SETUP);
        fs::write(&ticket, b"wrong version")?;
        assert!(prepare(&root, Mode::New).is_err());
        assert!(!root.join(PROFILE_DIR).exists());
        assert_eq!(fs::read(&ticket)?, b"wrong version");
        Ok(())
    }
}
