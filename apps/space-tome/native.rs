use space_core::engine::Tool;
use space_protocol::window::{
    LayoutMode, LAYOUT_MODE, REVEAL_ONLY, SPACE_LAYOUT, SPACE_NOTES, TOGGLE,
};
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

// Group taskbar windows by module without changing the host EXE or tray identity.
fn module_id(h: HWND, id: Option<&str>) -> windows::core::Result<()> {
    use windows::Win32::{
        Foundation::HWND as Window,
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::{
            Com::StructuredStorage::{PropVariantChangeType, PROPVARIANT, PVCHF_DEFAULT},
            Variant::VT_LPWSTR,
        },
        UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
    };
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(Window(h as _))?;
        let mut value = PROPVARIANT::default();
        if let Some(id) = id {
            PropVariantChangeType(&mut value, &PROPVARIANT::from(id), PVCHF_DEFAULT, VT_LPWSTR)?;
        }
        store.SetValue(&PKEY_AppUserModel_ID, &value)
    }
}

pub(crate) fn clear_module_id(h: HWND) {
    let _ = module_id(h, None);
}

pub(crate) unsafe fn module_icon(h: HWND, instance: HINSTANCE, group: usize, id: &str) {
    // LR_SHARED icons belong to the module and outlive the HWND.
    for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        let size = windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi(
            metric,
            windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h),
        );
        let icon = LoadImageW(instance, group as _, IMAGE_ICON, size, size, LR_SHARED);
        if icon != 0 {
            SendMessageW(h, WM_SETICON, kind as usize, icon);
        }
    }
    // The class and WM_SETICON still work on desktops without a shell.
    let _ = module_id(h, Some(id));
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

pub fn open(tool: Tool) -> Result<(), String> {
    use space_storage::install::Module;
    let (cls, module, mode) = if tool == Tool::SpaceLayout {
        (SPACE_LAYOUT, Module::SpaceLayout, Some(LayoutMode::Desktop))
    } else {
        (SPACE_NOTES, Module::SpaceNotes, None)
    };
    let base = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = module.companion(&base);
    let window = matching_window(cls, &path, mode);
    use crate::activation::{self, View};
    use space_platform::activation as platform;
    let view = if tool == Tool::SpaceLayout {
        View::Layout
    } else {
        View::Notes
    };
    unsafe {
        if matches!(tool, Tool::PageUp | Tool::PageDown) {
            if window == 0
                || IsIconic(window) != 0
                || GetWindowLongW(window, GWL_STYLE) as u32 & WS_VISIBLE == 0
                || IsWindowEnabled(window) == 0
            {
                return Ok(());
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
        } else if !activation::ready() {
            return Ok(());
        } else if window != 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            let message = match activation::intent() {
                activation::Intent::Toggle => TOGGLE,
                activation::Intent::Open => REVEAL_ONLY,
            };
            let trace = activation::take_trace(view);
            let granted =
                platform::post_toggle(window, pid, message, trace.0 as usize).map_err(|_| {
                    trace.mark("请求投递失败");
                    "面板切换失败。"
                })?;
            activation::sent(view, trace, pid, granted);
        } else {
            space_storage::check_file(&path).map_err(|e| format!("配套程序不可用。{e}"))?;
            let mut proc = Command::new(&path);
            proc.current_dir(path.parent().unwrap());
            proc.arg("--daily");
            if !activation::ready() {
                return Ok(());
            }
            let trace = activation::take_trace(view);
            platform::Launch::prepare(&mut proc, trace.0 as usize);
            let child = proc.spawn().map_err(|e| {
                trace.mark("配套程序启动失败");
                format!("无法启动 {} · {e}", path.display())
            })?;
            activation::sent(view, trace, child.id(), platform::grant(child.id()));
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

pub fn other_engine() -> bool {
    unsafe {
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
