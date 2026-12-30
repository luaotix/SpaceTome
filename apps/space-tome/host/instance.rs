//! Single-instance activation and mutual exclusion for desktop input.
use crate::{frame, native};
use std::os::windows::io::OwnedHandle as InstanceLock;
use std::path::Path;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Keep the lock until the service and the input thread have stopped.
pub(super) fn acquire_desktop() -> Result<InstanceLock, String> {
    if native::other_engine() {
        return Err("另一套空格键程序正在运行，请先退出后再启动 SpaceTome。".into());
    }
    // A test station shares the session namespace with the installed host.
    let name = if space_storage::isolated_station() {
        r"Local\SpaceTome.Isolated.Desktop.Owner"
    } else {
        r"Local\SpaceTome.Desktop.Owner"
    };
    let (guard, existing) =
        space_platform::process::instance_lock(name).map_err(|_| "无法取得桌面模式的独占锁。")?;
    if existing {
        return Err("SpaceTome 已在运行。".into());
    }
    Ok(guard)
}

pub(super) fn activate_existing(exe: &Path) -> Result<bool, String> {
    let existing = native::own_window(frame::MAIN, exe);
    if existing != 0 {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(existing, &mut pid);
            space_platform::activation::post_reveal(
                existing,
                pid,
                frame::CMD,
                crate::view::panel::OPEN as usize,
                0,
            )
            .map_err(|_| "无法通知已运行的主程序。")?;
        }
        return Ok(true);
    }
    Ok(false)
}
