use space_core::engine::Tool;
use space_protocol::window::{LayoutMode, LAYOUT_MODE, SPACE_LAYOUT, SPACE_NOTES, TOGGLE};
pub use space_protocol::window::{OPACITY, PAGE};
use std::{
    mem::zeroed,
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::{
    Foundation::*, Graphics::Dwm::DwmGetWindowAttribute, System::SystemInformation::GetLocalTime,
    UI::WindowsAndMessaging::*,
};
pub fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}
pub fn notify(hwnd: HWND, message: &str) {
    unsafe {
        MessageBoxW(
            hwnd,
            wide(message).as_ptr(),
            wide("SpaceTome").as_ptr(),
            MB_OK | MB_ICONWARNING | MB_TOPMOST,
        );
    }
}
pub fn stamp() -> String {
    unsafe {
        let mut t = zeroed();
        GetLocalTime(&mut t);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        )
    }
}
pub fn image(hwnd: HWND) -> Option<PathBuf> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        space_platform::process::image(pid)
    }
}

pub fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&buf[..n as usize])
}

pub fn own_window(cls: &str, path: &Path) -> HWND {
    matching_window(cls, path, None)
}
fn matching_window(cls: &str, path: &Path, mode: Option<LayoutMode>) -> HWND {
    unsafe {
        let name = wide(cls);
        let mark = mode.map(|mode| (mode, wide(LAYOUT_MODE)));
        let mut h = 0;
        loop {
            h = FindWindowExW(0, h, name.as_ptr(), std::ptr::null());
            if h == 0 {
                return 0;
            }
            if let Some((mode, mark)) = &mark {
                if GetPropW(h, mark.as_ptr()) != *mode as isize {
                    continue;
                }
            }
            if image(h).as_deref() == Some(path) {
                return h;
            }
        }
    }
}

pub fn notes_window() -> HWND {
    let base = std::env::current_exe().expect("application location");
    own_window(
        SPACE_NOTES,
        &space_storage::install::Module::SpaceNotes.companion(&base),
    )
}

pub fn open(tool: Tool, desktop: bool) -> Result<(), String> {
    use space_storage::install::Module;
    let (cls, module, mode) = if tool == Tool::SpaceLayout {
        (
            SPACE_LAYOUT,
            Module::SpaceLayout,
            Some(LayoutMode::for_desktop(desktop)),
        )
    } else {
        (SPACE_NOTES, Module::SpaceNotes, None)
    };
    let base = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = module.companion(&base);
    let window = matching_window(cls, &path, mode);
    unsafe {
        if matches!(tool, Tool::PageUp | Tool::PageDown) {
            if window == 0
                || IsIconic(window) != 0
                || GetWindowLongW(window, GWL_STYLE) as u32 & WS_VISIBLE == 0
                || IsWindowEnabled(window) == 0
            {
                if desktop {
                    return Ok(());
                }
                return Err("请先打开试用便笺，再翻屏。".into());
            }
            if PostMessageW(
                window,
                PAGE,
                if tool == Tool::PageUp { usize::MAX } else { 1 },
                0,
            ) == 0
            {
                return Err("翻屏请求未送达。".into());
            }
        } else if window != 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            AllowSetForegroundWindow(pid);
            if PostMessageW(window, TOGGLE, 0, 0) == 0 {
                return Err("面板切换失败。".into());
            }
        } else {
            space_storage::check_file(&path).map_err(|e| format!("配套程序不可用。{e}"))?;
            let mut proc = Command::new(&path);
            proc.current_dir(path.parent().unwrap());
            if space_storage::daily_mode() {
                proc.arg("--daily");
            } else if desktop && cls == SPACE_LAYOUT {
                proc.arg("--desktop");
            }
            proc.spawn()
                .map_err(|e| format!("无法启动 {} · {e}", path.display()))?;
        }
    }
    Ok(())
}
pub fn is_composing(target: HWND) -> bool {
    struct Scan {
        pid: u32,
        found: bool,
    }
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        let ctx = &mut *(data as *mut Scan);
        if IsWindowVisible(h) == 0 {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let hit = match class(h).as_str() {
            "WindInputCandidate" => image(h)
                .and_then(|p| {
                    p.file_name()?
                        .to_str()
                        .map(|v| v.eq_ignore_ascii_case("wind_input.exe"))
                })
                .unwrap_or(false),
            "WindInputHostCandidateWnd" | "MSCTFIME Composition" => pid == ctx.pid,
            _ => false,
        };
        if hit {
            let mut cloaked = 0i32;
            if DwmGetWindowAttribute(h, 14, (&mut cloaked as *mut i32).cast(), 4) == 0
                && cloaked != 0
            {
                return 1;
            }
            ctx.found = true;
            return 0;
        }
        1
    }
    let mut scan = Scan {
        pid: 0,
        found: false,
    };
    unsafe {
        GetWindowThreadProcessId(target, &mut scan.pid);
        EnumWindows(Some(visit), &mut scan as *mut _ as LPARAM);
    }
    scan.found
}

static OWNS_NEXT_LOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn claim_next(owned: bool) {
    OWNS_NEXT_LOCK.store(owned, std::sync::atomic::Ordering::Release);
}
pub fn other_engine() -> bool {
    unsafe {
        if !space_storage::isolated_station()
            && !OWNS_NEXT_LOCK.load(std::sync::atomic::Ordering::Acquire)
        {
            if space_platform::process::mutex_present(r"Local\Desktop.Next.Input.Owner") {
                return true;
            }
        }
        let class = wide("AutoHotkey");
        let mut h = 0;
        loop {
            h = FindWindowExW(0, h, class.as_ptr(), std::ptr::null());
            if h == 0 {
                return false;
            }
            let mut name = [0u16; 1024];
            let n = GetWindowTextW(h, name.as_mut_ptr(), name.len() as i32);
            if String::from_utf16_lossy(&name[..n as usize])
                .to_ascii_lowercase()
                .contains("\\spacehotkeys.ahk - autohotkey")
            {
                return true;
            }
        }
    }
}
