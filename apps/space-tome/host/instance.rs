//! Single-instance activation and mutual exclusion for desktop input.
use crate::{frame, native};
use std::os::windows::io::OwnedHandle as InstanceLock;
use std::path::Path;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
/// Keep both locks alive until the service and the input thread have stopped.
pub(super) struct DesktopLocks {
    _owner: InstanceLock,
    _compatibility: Option<InstanceLock>,
}

fn acquire(name: &str, unavailable: &str, occupied: &str) -> Result<InstanceLock, String> {
    let (guard, existing) =
        space_platform::process::instance_lock(name).map_err(|_| unavailable)?;
    if existing {
        return Err(occupied.into());
    }
    Ok(guard)
}

pub(super) fn acquire_desktop() -> Result<DesktopLocks, String> {
    if native::other_engine() {
        return Err(
            "日用版正在运行，已取消桌面模式。如需练习，请双击试用包中的 SpaceTome.exe。".into(),
        );
    }
    // Non-interactive test desktops share the session namespace with the
    // installed host. Never take its lock or claim the previous runtime.
    let isolated = space_storage::isolated_station();
    let owner = acquire(
        if isolated {
            r"Local\SpaceTome.Isolated.Desktop.Owner"
        } else {
            r"Local\SpaceTome.Desktop.Owner"
        },
        "无法取得桌面模式的独占锁。",
        "SpaceTome 已在运行。",
    )?;
    let compatibility = if isolated {
        None
    } else {
        let lock = acquire(
            r"Local\Desktop.Next.Input.Owner",
            "无法取得输入锁，已取消启用。",
            "其他输入程序已取得输入锁。",
        )?;
        native::claim_next(true);
        Some(lock)
    };
    Ok(DesktopLocks {
        _owner: owner,
        _compatibility: compatibility,
    })
}

pub(super) fn activate_existing(exe: &Path, desktop: bool) -> Result<bool, String> {
    let existing = native::own_window(frame::MAIN, exe);
    if existing != 0 {
        if (unsafe { GetPropW(existing, native::wide(frame::DESKTOP_MARK).as_ptr()) } != 0)
            != desktop
        {
            return Err("另一个模式已在运行。请先从托盘退出 SpaceTome，再打开所需模式。".into());
        }
        unsafe {
            if space_storage::daily_mode() {
                let command = crate::view::panel::OPEN;
                PostMessageW(existing, frame::CMD, command as usize, 0);
            } else {
                ShowWindowAsync(existing, SW_RESTORE);
                SetForegroundWindow(existing);
            }
        }
        return Ok(true);
    }
    Ok(false)
}
