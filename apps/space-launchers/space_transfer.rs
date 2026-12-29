//! Keep the SQLite-dependent UI next to the shipped SQLite DLL.
#![windows_subsystem = "windows"]
use std::{env, process::Command};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
fn main() {
    let result = (|| -> std::io::Result<()> {
        let root = env::current_exe()?;
        let target = space_storage::install::Module::SpaceData.checked(root.parent().unwrap())?;
        let status = Command::new(&target)
            .current_dir(target.parent().unwrap())
            .args(["--daily", "--transfer-ui"])
            .status()?;
        if !status.success() {
            std::process::exit(2);
        }
        Ok(())
    })();
    if let Err(e) = result {
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        unsafe {
            MessageBoxW(
                0,
                wide(&format!(
                    "请将工具放回解压后的安装目录，与 Modules 和 Profile 文件夹放在一起。\n{e}"
                ))
                .as_ptr(),
                wide("迹录数据迁移 · SpaceTransfer").as_ptr(),
                MB_ICONWARNING,
            );
        }
        std::process::exit(1);
    }
}

space_core::mark_edition!();
