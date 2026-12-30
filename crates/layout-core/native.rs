use super::model::{Bounds, Desktop, Window};
use std::{
    hash::{Hash, Hasher},
    io,
    path::Path,
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        Input::KeyboardAndMouse::{GetActiveWindow, IsWindowEnabled, SetActiveWindow},
        WindowsAndMessaging::*,
    },
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(buf.split(|&c| c == 0).next().unwrap_or_default())
}
pub fn title(h: HWND) -> String {
    let mut s = [0; 2048];
    unsafe {
        GetWindowTextW(h, s.as_mut_ptr(), s.len() as i32);
    }
    text(&s)
}
fn class(h: HWND) -> String {
    let mut s = [0; 256];
    unsafe {
        GetClassNameW(h, s.as_mut_ptr(), s.len() as i32);
    }
    text(&s)
}
fn bounds(r: RECT) -> Bounds {
    Bounds {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
    }
}
pub fn frame(h: HWND) -> Option<Bounds> {
    let mut r = unsafe { std::mem::zeroed() };
    (unsafe { GetWindowRect(h, &mut r) } != 0).then(|| bounds(r))
}

fn visible_frame(h: HWND, raw: Bounds) -> Bounds {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut r as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    };
    // DWM can still report the previous frame during a DPI transition.
    if ok == 0
        && r.left >= raw.x
        && r.top >= raw.y
        && r.right <= raw.x.saturating_add(raw.w)
        && r.bottom <= raw.y.saturating_add(raw.h)
        && r.right > r.left
        && r.bottom > r.top
        && r.left.abs_diff(raw.x) <= 96
        && r.top.abs_diff(raw.y) <= 96
        && r.right.abs_diff(raw.x + raw.w) <= 96
        && r.bottom.abs_diff(raw.y + raw.h) <= 96
    {
        bounds(r)
    } else {
        raw
    }
}
pub fn area(h: HWND) -> Bounds {
    unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        GetMonitorInfoW(m, &mut info);
        bounds(info.rcWork)
    }
}

pub fn screens() -> (String, Vec<Bounds>) {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, arg: LPARAM) -> BOOL {
        use std::fmt::Write;
        let (signature, areas) = &mut *(arg as *mut (String, Vec<Bounds>));
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of_val(&info) as u32;
        if GetMonitorInfoW(m, &mut info.monitorInfo) != 0 {
            let b = info.monitorInfo.rcMonitor;
            let a = info.monitorInfo.rcWork;
            let _ = write!(
                signature,
                "{}:{},{},{},{},{},{},{},{};",
                text(&info.szDevice),
                b.left,
                b.top,
                b.right,
                b.bottom,
                a.left,
                a.top,
                a.right,
                a.bottom
            );
            areas.push(bounds(a));
        }
        1
    }
    let mut result = Default::default();
    unsafe {
        EnumDisplayMonitors(0, null(), Some(collect), &mut result as *mut _ as isize);
    }
    result
}

fn path(pid: u32) -> Option<String> {
    space_platform::process::image(pid)?
        .into_os_string()
        .into_string()
        .ok()
}

pub type Instance = std::os::windows::io::OwnedHandle;
pub fn instance(root: &Path, desktop: bool) -> io::Result<Option<Instance>> {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    root.to_string_lossy().to_lowercase().hash(&mut hash);
    desktop.hash(&mut hash);
    let name = format!(r"Local\SpaceLayout.Window.{:X}", hash.finish());
    let (owner, existing) = space_platform::process::instance_lock(&name)?;
    unsafe {
        if !existing {
            return Ok(Some(owner));
        }
        if desktop {
            // TOGGLE closes the editor. Directly reopening practice mode must
            // leave its example windows alone. F7 has its own explicit toggle.
            let exe = std::env::current_exe()?;
            let class = wide(space_protocol::window::SPACE_LAYOUT);
            let mark = wide(space_protocol::window::LAYOUT_MODE);
            let mut h = 0;
            loop {
                h = FindWindowExW(0, h, class.as_ptr(), null());
                if h == 0 {
                    break;
                }
                let mut pid = 0;
                if GetPropW(h, mark.as_ptr())
                    == space_protocol::window::LayoutMode::Desktop as isize
                    && GetWindowThreadProcessId(h, &mut pid) != 0
                    && path(pid).is_some_and(|p| p.eq_ignore_ascii_case(&exe.to_string_lossy()))
                {
                    space_platform::activation::post_toggle(
                        h,
                        pid,
                        space_protocol::window::TOGGLE,
                        0,
                    )?;
                    break;
                }
            }
        }
    }
    Ok(None)
}

pub enum Scope {
    Examples([HWND; 2]),
    Desktop,
}

impl Scope {
    /// Recheck the cancellation signal after all queries which can reenter
    /// the host. Automatic placement never restores a minimized window.
    pub fn place_if(
        &self,
        entry: &super::model::Entry,
        w: &Window,
        current: impl FnOnce() -> bool,
    ) -> bool {
        w.normal
            && entry.outer_bounds(w).is_some_and(|bounds| {
                self.request_if(w, bounds, |latest| {
                    if !latest.normal {
                        return false;
                    }
                    let thread = unsafe { GetWindowThreadProcessId(w.hwnd, std::ptr::null_mut()) };
                    let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
                    info.cbSize = std::mem::size_of_val(&info) as u32;
                    thread != 0
                        && unsafe { GetGUIThreadInfo(thread, &mut info) } != 0
                        && info.flags & GUI_INMOVESIZE == 0
                        && current()
                })
            })
    }
    fn request_if(&self, w: &Window, b: Bounds, allow: impl FnOnce(&Window) -> bool) -> bool {
        if !self
            .read(w.hwnd)
            .is_some_and(|latest| latest.same(w) && allow(&latest))
        {
            return false;
        }
        unsafe {
            if !w.normal {
                match self {
                    Self::Examples(_) => {
                        ShowWindow(w.hwnd, SW_RESTORE);
                    }
                    Self::Desktop => {
                        ShowWindowAsync(w.hwnd, SW_RESTORE);
                    }
                }
            }
            SetWindowPos(
                w.hwnd,
                0,
                b.x,
                b.y,
                b.w,
                b.h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            ) != 0
        }
    }
    pub fn inventory(&self) -> Vec<Window> {
        unsafe extern "system" fn collect(h: HWND, arg: LPARAM) -> BOOL {
            let list = &mut *(arg as *mut Vec<HWND>);
            list.push(h);
            1
        }
        let mut handles = Vec::new();
        match self {
            Self::Examples(pair) => handles.extend_from_slice(pair),
            Self::Desktop => unsafe {
                EnumWindows(Some(collect), &mut handles as *mut _ as isize);
            },
        }
        handles.into_iter().filter_map(|h| self.read(h)).collect()
    }

    fn permitted(&self, h: HWND, pid: u32) -> Option<(String, String)> {
        match self {
            Self::Examples(pair) => {
                if pid != std::process::id() {
                    return None;
                }
                let i = pair.iter().position(|&hwnd| hwnd == h)?;
                let c = class(h);
                if c != ["SpaceTome.SampleA", "SpaceTome.SampleB"][i] {
                    return None;
                }
                Some((c, ["示例写作", "示例资料"][i].into()))
            }
            Self::Desktop => {
                if pid == std::process::id() {
                    return None;
                }
                let c = class(h);
                if matches!(
                    c.as_str(),
                    "" | "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
                ) {
                    return None;
                }
                let mut cloaked = 0i32;
                if unsafe {
                    DwmGetWindowAttribute(
                        h,
                        DWMWA_CLOAKED as u32,
                        (&mut cloaked as *mut i32).cast(),
                        4,
                    )
                } == 0
                    && cloaked != 0
                {
                    return None;
                }
                let file = path(pid)?;
                let filename = file.rsplit('\\').next()?.to_ascii_lowercase();
                if filename == "spacelayout.exe" {
                    return None;
                }
                if filename == "spacenotes.exe" || c == space_protocol::window::SPACE_NOTES {
                    let notes = space_storage::install::Module::SpaceNotes
                        .companion(&std::env::current_exe().ok()?);
                    if c != space_protocol::window::SPACE_NOTES
                        || !notes.to_str()?.eq_ignore_ascii_case(&file)
                    {
                        return None;
                    }
                }
                Some((c, file))
            }
        }
    }
}

/// Only notify the host paired with this editor. The host reads its own profile.
pub fn reload_host() -> bool {
    post_host(space_protocol::window::RELOAD_LAYOUT, 0, 0)
}
pub fn host_window() -> Option<HWND> {
    use space_protocol::window::{DESKTOP_MARK, HOST};
    let Ok(exe) = std::env::current_exe() else {
        return None;
    };
    let host = space_storage::install::Module::SpaceTome.companion(&exe);
    let mut h = 0;
    unsafe {
        loop {
            h = FindWindowExW(0, h, wide(HOST).as_ptr(), null());
            if h == 0 {
                return None;
            }
            let mut pid = 0;
            if GetPropW(h, wide(DESKTOP_MARK).as_ptr()) != 0
                && GetWindowThreadProcessId(h, &mut pid) != 0
                && space_platform::process::image(pid).as_deref() == Some(&host)
            {
                return Some(h);
            }
        }
    }
}
pub fn post_host(message: u32, wp: usize, lp: isize) -> bool {
    host_window().is_some_and(|h| unsafe { PostMessageW(h, message, wp, lp) != 0 })
}
impl Desktop for Scope {
    fn read(&self, h: HWND) -> Option<Window> {
        if let Self::Examples(pair) = self {
            if !pair.contains(&h) {
                return None;
            }
        }
        unsafe {
            let mut pid = 0;
            if h == 0
                || GetWindowThreadProcessId(h, &mut pid) == 0
                || pid == 0
                || (IsWindowVisible(h) == 0
                    && !(space_storage::isolated_station()
                        && GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0))
                || IsWindowEnabled(h) == 0
                || GetWindow(h, GW_OWNER) != 0
                || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            {
                return None;
            }
            let (class, path) = self.permitted(h, pid)?;
            let raw = frame(h)?;
            Some(Window {
                hwnd: h,
                pid,
                path,
                class,
                title: title(h),
                bounds: raw,
                visible: visible_frame(h, raw),
                normal: IsIconic(h) == 0 && IsZoomed(h) == 0,
            })
        }
    }
    fn request(&self, w: &Window, b: Bounds) -> bool {
        self.request_if(w, b, |_| true)
    }
    fn activate(&self, w: &Window) -> bool {
        if !self.read(w.hwnd).is_some_and(|candidate| candidate.same(w)) {
            return false;
        }
        unsafe {
            if matches!(self, Scope::Examples(_)) {
                SetActiveWindow(w.hwnd);
                GetActiveWindow() == w.hwnd
            } else {
                SetForegroundWindow(w.hwnd) != 0
            }
        }
    }
}
