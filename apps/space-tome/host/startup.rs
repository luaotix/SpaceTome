//! Installed entry checks. The current process becomes the host.
use space_storage::install::{Module, SETUP};
use std::{path::Path, process::Command};

/// An existing profile always takes precedence. Pass the chosen operation to
/// SpaceData so a profile disappearing between checks cannot turn into a reset.
pub(super) fn prepare(root: &Path, manual: bool) -> Result<bool, String> {
    if !root.join(SETUP).try_exists().map_err(|e| e.to_string())? {
        return Ok(false);
    }
    let fresh = !root
        .join(space_storage::PROFILE_DIR)
        .try_exists()
        .map_err(|e| e.to_string())?;
    if fresh && !manual {
        return Err(
            "缺少 Profile。首次使用请手动双击 SpaceTome.exe，升级请先完整复制原有 Profile。".into(),
        );
    }
    validate(root)?;
    let data = Module::SpaceData.at(root);
    let output = Command::new(&data)
        .arg(if fresh {
            "--initialize-desktop"
        } else {
            "--upgrade-desktop"
        })
        .current_dir(data.parent().unwrap())
        .output()
        .map_err(|e| format!("无法准备本机资料。{e}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "无法启动 SpaceTome。请保留原目录，升级时须完整复制原有 Profile。\n{}",
            detail.trim()
        ));
    }
    Ok(fresh)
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
