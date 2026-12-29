//! Installed entry checks. The current process becomes the host.
use space_storage::install::{Module, FIRST_RUN};
use std::{path::Path, process::Command};

/// Only a manual launch of a dedicated desktop bundle may create a profile.
/// The host holds both desktop locks before invoking the one-shot data owner.
pub(super) fn first_run(root: &Path) -> Result<bool, String> {
    if !root
        .join(FIRST_RUN)
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok(false);
    }
    if root
        .join(space_storage::PROFILE_DIR)
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Err("这里已有 Profile，未新建或替换资料。升级请将「仅更新程序」包解压到新目录，再完整复制原有 Profile。".into());
    }
    validate(root)?;
    let data = Module::SpaceData.at(root);
    let output = Command::new(&data)
        .arg("--initialize-desktop")
        .current_dir(data.parent().unwrap())
        .output()
        .map_err(|e| format!("无法准备本机资料。{e}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "首次使用未能完成。请保留原目录，将首次使用包完整解压到新的本地可写目录后重试。\n{}",
            detail.trim()
        ));
    }
    Ok(true)
}

pub(super) fn check(root: &Path) -> Result<(), String> {
    validate(root)?;
    let data = root.join("Profile/Data/SpaceData");
    space_storage::checked_dir(&data)
        .and_then(|_| space_storage::check_file(&data.join("SpaceData.db")))
        .map_err(|_| {
            "迹录主库缺失或不可用。请检查完整的 Profile，程序不会重建或覆盖它。".to_owned()
        })?;
    Ok(())
}

fn validate(root: &Path) -> Result<(), String> {
    let incomplete = "请将程序完整解压到本地可写目录，保留「SpaceTome.exe」旁的 Modules 文件夹。";
    for module in Module::ALL {
        module
            .checked(root)
            .map_err(|e| format!("{incomplete}\n{module:?} 组件不可用。{e}"))?;
    }
    let data = Module::SpaceData.at(root);
    space_storage::check_file(&data.with_file_name("e_sqlite3.dll"))
        .map_err(|e| format!("{incomplete}\ne_sqlite3.dll 不可用。{e}"))?;
    Ok(())
}

/// One read-only request from the installed host. This path never activates
/// a running window or starts services, even when the monitor is unavailable.
pub(super) fn readout_status() -> anyhow::Result<()> {
    use anyhow::Context;
    use space_monitor_core::config::{Action, Reply};
    use std::io::Write;
    let exe = std::env::current_exe()?;
    let root = space_storage::install::root_for(&exe).context("not installed")?;
    let profile = space_storage::installed_profile(root)?;
    let request = serde_json::to_vec(&Action::Display(None))?;
    let response = crate::service::module_runtime()
        .context("no runtime")?
        .block_on(space_transport::space_monitor(&profile, &request))?;
    let snapshot = serde_json::from_slice::<Reply>(&response)?
        .ok()
        .context("monitor unavailable")?;
    let display = snapshot.display.context("missing display status")?;
    // Never forward the settings snapshot, a sensor value or a window title.
    let mut output = std::io::stdout().lock();
    serde_json::to_writer(
        &mut output,
        &serde_json::json!({
            "hidden":snapshot.hidden, "mode":display.mode,
            "spacing":display.spacing, "contrast":display.contrast,
        }),
    )?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}
