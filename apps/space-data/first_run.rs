//! A first-use package has one consumable request beside Modules. A failed
//! initialization can never publish a partially populated daily workspace.
use crate::{db, devices, maintenance, monitor, paths};
use anyhow::{ensure, Context, Result};
use space_storage::{
    bundle, check_file, checked_dir,
    install::{self, Module, DAILY_MARKER, DAILY_STAMP, FIRST_RUN},
    PROFILE_DIR,
};
use std::{fs, path::Path};

const REQUEST: &str = "desktop.v1";

pub(super) fn initialize(exe: &Path) -> Result<()> {
    let root = install::root_for(exe).context("请完整解压首次使用包")?;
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
    create(root)
}

fn create(root: &Path) -> Result<()> {
    paths::local(root.to_str().context("安装路径不可用")?)?;
    for parent in root.ancestors() {
        checked_dir(parent)?;
        ensure!(
            !parent.join(DAILY_MARKER).try_exists()?,
            "不能在现有个人资料内安装"
        );
    }
    for name in [
        PROFILE_DIR,
        "Rust",
        "app",
        "Config",
        "Settings",
        "Data",
        "Runtime",
        "Backups",
        "Trial",
    ] {
        ensure!(
            !paths::at(root, &[name])?.try_exists()?,
            "此处已有资料或其他版本。请用全新目录，升级请使用「仅更新程序」包。"
        );
    }
    let stage = root.join(FIRST_RUN);
    checked_dir(&stage)?;
    let request = stage.join(REQUEST);
    check_file(&request)?;
    let mut entries = fs::read_dir(&stage)?;
    ensure!(
        entries
            .next()
            .transpose()?
            .is_some_and(|e| e.file_name() == REQUEST)
            && entries.next().is_none()
            && fs::metadata(&request)?.len() == DAILY_STAMP.len() as u64
            && fs::read(&request)? == DAILY_STAMP,
        "首次使用目录不完整或上次准备中断，请解压到新目录"
    );
    drop(entries);

    // create_dir arbitrates simultaneous launches even in other sessions.
    // Never resume a partial tree or delete an unknown file on failure.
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
    // Both moves use MoveFileEx without REPLACE_EXISTING. A Profile that
    // appeared mid-initialization takes precedence, even if it is empty.
    db::install_new(&request, &stage.join(DAILY_MARKER))?;
    db::install_new(&stage, &root.join(PROFILE_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn package() -> Result<PathBuf> {
        let root =
            crate::test_output::root().join(format!("首次 安装-{}", space_platform::random_id()?));
        fs::create_dir_all(root.join(FIRST_RUN))?;
        fs::write(root.join(FIRST_RUN).join(REQUEST), DAILY_STAMP)?;
        Ok(root)
    }

    #[test]
    fn fresh_installations_are_independent_and_consumed_once() -> Result<()> {
        let new = || -> Result<(String, String)> {
            let root = package()?;
            create(&root)?;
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
            assert!(create(&root).is_err());
            fs::rename(&profile, root.join("saved"))?;
            assert!(create(&root).is_err());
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
            assert!(create(&root).is_err());
            assert_eq!(fs::read(old)?, b"unchanged");
            assert!(!root.join(PROFILE_DIR).join(DAILY_MARKER).exists());
            assert!(!root.join(FIRST_RUN).join(bundle::DIR).exists());
        }
        let root = package()?;
        let ticket = root.join(FIRST_RUN).join(REQUEST);
        fs::write(&ticket, b"wrong version")?;
        assert!(create(&root).is_err());
        assert!(!root.join(PROFILE_DIR).exists());
        assert_eq!(fs::read(&ticket)?, b"wrong version");
        Ok(())
    }
}
