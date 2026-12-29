use super::*;
use space_platform::hooks::EventHook;
use windows_sys::Win32::{
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL,
    },
    System::Threading::GetCurrentThreadId,
    UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK},
};

pub(super) const BAR_RAISED: u32 = WM_APP + 1;
const READOUT_CLICK: u32 = WM_APP + 2;

unsafe extern "system" fn readout_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as _,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(0, IDC_HAND));
            return 1;
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            SetCapture(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, msg as isize);
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let pressed = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as u32;
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            let mut rect = zeroed();
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            if pressed + 1 == msg
                && GetClientRect(hwnd, &mut rect) != 0
                && x >= 0
                && x < rect.right
                && y >= 0
                && y < rect.bottom
            {
                PostMessageW(hwnd, READOUT_CLICK, usize::from(msg == WM_RBUTTONUP), lp);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

// Out-of-context notifications arrive on the installing message thread.
// Defer to its pump so a callback can never re-enter a borrowed Display.
unsafe extern "system" fn bar_event(
    _: HWINEVENTHOOK,
    _: u32,
    source: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if source != 0 {
        PostThreadMessageW(GetCurrentThreadId(), BAR_RAISED, source as usize, 0);
    }
}

// Explorer raises the bar on press, before the tray owner opens its menu.
// Capture also covers clicks when the bar is already in the foreground.
unsafe fn watch_bar(bar: HWND) -> Vec<EventHook> {
    let thread = GetWindowThreadProcessId(bar, std::ptr::null_mut());
    if thread == 0 {
        return Vec::new(); // Never fall back to a desktop-wide hook.
    }
    [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_CAPTURESTART]
        .into_iter()
        .filter_map(|event| {
            let raw = SetWinEventHook(
                event,
                event,
                0,
                Some(bar_event),
                0,
                thread,
                WINEVENT_OUTOFCONTEXT,
            );
            (raw != 0).then(|| EventHook::from_raw(raw))
        })
        .collect()
}

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// Compare the application's client area with the entire display containing
// the taskbar. Maximized window frames can extend beyond the work area.
unsafe fn fullscreen_on_bar(bar: HWND, app: HWND) -> bool {
    if app == 0
        || app == bar
        || app == GetShellWindow()
        || app == GetDesktopWindow()
        || IsIconic(app) != 0
        || GetWindowLongW(app, GWL_STYLE) as u32 & WS_VISIBLE == 0
    {
        return false;
    }
    let mut info = zeroed::<MONITORINFO>();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let mut client = zeroed::<RECT>();
    if GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTONULL), &mut info) == 0
        || GetClientRect(app, &mut client) == 0
    {
        return false;
    }
    let screen = info.rcMonitor;
    if client.right < screen.right - screen.left || client.bottom < screen.bottom - screen.top {
        return false;
    }
    let mut start = zeroed::<POINT>();
    let mut end = POINT {
        x: client.right,
        y: client.bottom,
    };
    if ClientToScreen(app, &mut start) == 0
        || ClientToScreen(app, &mut end) == 0
        || start.x.min(end.x) > screen.left
        || start.x.max(end.x) < screen.right
        || start.y > screen.top
        || end.y < screen.bottom
    {
        return false;
    }
    // Both desktop icons and clipped taskbar previews can have full-size clients.
    let mut class = [0u16; 32];
    let n = GetClassNameW(app, class.as_mut_ptr(), class.len() as i32);
    match String::from_utf16_lossy(&class[..n as usize]).as_str() {
        "WorkerW" | "Progman" => false,
        "XamlExplorerHostIslandWindow" => {
            space_monitor_win::appearance::fullscreen_island(app, bar, screen)
        }
        _ => true,
    }
}

#[derive(Default)]
pub(super) struct Display {
    pub(super) hwnd: HWND,
    pub(super) anchor: Option<(HWND, Slot)>,
    pub(super) contrast: paint::Contrast,
    pub(super) canvas: Option<paint::Canvas>,
    pub(super) frames: usize,
    pub(super) deferred: bool,
    pub(super) first_row_y: i32,
    fullscreen_hidden: bool,
    pub(super) events: Vec<EventHook>,
}

impl Display {
    fn shown(&self) -> bool {
        self.hwnd != 0 && unsafe { GetWindowLongW(self.hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0 }
    }
    pub(super) fn status(&self, locator: &layout::Locator, ink: usize) -> config::DisplayStatus {
        use config::DisplayMode;
        let active = matches!(locator.mode, DisplayMode::Visible | DisplayMode::Rotating);
        let mode = if self.deferred || self.fullscreen_hidden {
            DisplayMode::Fullscreen
        } else if active && (self.anchor.is_none() || !self.shown()) {
            // A slot and a successful layered paint do not imply a visible window.
            DisplayMode::WindowUnavailable
        } else {
            locator.mode
        };
        config::DisplayStatus {
            mode,
            spacing: locator.spacing,
            contrast: if matches!(mode, DisplayMode::Visible | DisplayMode::Rotating) {
                self.contrast.status(ink)
            } else {
                Default::default()
            },
        }
    }
    pub(super) unsafe fn click(&self, msg: &MSG) -> Option<space_transport::ReadoutClick> {
        if msg.message != READOUT_CLICK
            || self.hwnd == 0
            || msg.hwnd != self.hwnd
            || ((msg.lParam >> 16) as i16 as i32) < self.first_row_y
            || !self.shown()
        {
            return None;
        }
        Some(if msg.wParam == 0 {
            space_transport::ReadoutClick::Network
        } else {
            space_transport::ReadoutClick::Settings
        })
    }
    pub(super) unsafe fn register() -> std::io::Result<space_platform::window::WindowClass> {
        let mut cls: WNDCLASSW = zeroed();
        let name = wide("SpaceMonitor.Readings");
        cls.lpszClassName = name.as_ptr();
        cls.lpfnWndProc = Some(readout_proc);
        cls.hInstance = GetModuleHandleW(null());
        space_platform::window::WindowClass::register(&cls)
    }
    pub(super) unsafe fn handle_bar_event(&mut self, msg: &MSG) -> bool {
        if msg.hwnd != 0 || msg.message != BAR_RAISED {
            return false;
        }
        // A queued notification may outlive an old taskbar or its slot.
        if let Some((bar, _)) = self.anchor {
            let source = msg.wParam as HWND;
            if source == bar || IsChild(bar, source) != 0 {
                self.maintain();
            }
        }
        true
    }
    pub(super) unsafe fn clear(&mut self) {
        self.events.clear();
        if self.hwnd != 0 {
            DestroyWindow(self.hwnd);
        }
        self.hwnd = 0;
        self.anchor = None;
        self.fullscreen_hidden = false;
        self.canvas = None;
        self.deferred = false;
        self.contrast.reset_frame();
    }
    // A fullscreen app can stay on this monitor when focus moves to another.
    // A hit alone is insufficient. Its top-level client must span this display.
    unsafe fn fullscreen(&self, bar: HWND, foreground: HWND, point: POINT) -> bool {
        if fullscreen_on_bar(bar, foreground) {
            return true;
        }
        let hit = GetAncestor(WindowFromPoint(point), GA_ROOT);
        hit != 0
            && hit != bar
            && hit != self.hwnd
            && hit != foreground
            && fullscreen_on_bar(bar, hit)
    }
    // A partial overlap only invalidates the background samples. Leave
    // the actual overlap (including transparent corners) to the compositor.
    unsafe fn clear_for_color(&self, bar: HWND, r: RECT) -> bool {
        if space_platform::noninteractive_station() {
            return true;
        }
        [r.left + 1, r.right - 2].into_iter().all(|x| {
            [r.top + 1, r.bottom - 2].into_iter().all(|y| {
                let hit = WindowFromPoint(POINT { x, y });
                hit != 0 && (hit == self.hwnd || GetAncestor(hit, GA_ROOT) == bar)
            })
        })
    }
    // Freeze color only. A menu must not stop sampling, pagination or
    // repainting the numbers, even if its shadow reaches the taskbar.
    pub(super) unsafe fn background(&self, slot: Slot, c: &Settings) -> Option<RECT> {
        if c.ink != 0 {
            return None;
        }
        let (bar, _) = self.anchor?;
        let mut area = zeroed::<RECT>();
        if GetWindowRect(self.hwnd, &mut area) == 0
            || area.right - area.left != slot.w
            || area.bottom - area.top != slot.h
            || buttons::color_menu_open(bar, area)
            || !self.clear_for_color(bar, area)
            || self.fullscreen(
                bar,
                GetForegroundWindow(),
                POINT {
                    x: area.left + slot.w / 2,
                    y: area.top + slot.h / 2,
                },
            )
        {
            return None;
        }
        Some(area)
    }
    // The shell can rise above an already topmost tool window without
    // changing its bounds, WS_VISIBLE or WS_EX_TOPMOST. Compare these two
    // windows only. Do not continually raise the readout over other apps.
    unsafe fn above_bar(&self, bar: HWND) -> bool {
        if GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 {
            return false;
        }
        if GetWindowLongW(bar, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 {
            return true;
        }
        let mut cursor = bar;
        // Bound the walk even if another thread is reordering windows.
        for _ in 0..128 {
            cursor = GetWindow(cursor, GW_HWNDPREV);
            if cursor == self.hwnd {
                return true;
            }
            if cursor == 0 {
                return false;
            }
        }
        true
    }
    pub(super) unsafe fn maintain(&mut self) {
        self.maintain_for(GetForegroundWindow());
    }
    pub(super) unsafe fn maintain_for(&mut self, foreground: HWND) {
        let Some((bar, slot)) = self.anchor else {
            return;
        };
        if IsWindow(bar) == 0 {
            self.clear();
            return;
        }
        let mut origin = zeroed::<POINT>();
        let mut r = zeroed::<RECT>();
        if ClientToScreen(bar, &mut origin) == 0 || GetWindowRect(self.hwnd, &mut r) == 0 {
            return;
        }
        let x = origin.x + slot.x;
        let y = origin.y + slot.y;
        let hidden = !self.shown();
        let center = POINT {
            x: x + slot.w / 2,
            y: y + slot.h / 2,
        };
        self.fullscreen_hidden = self.fullscreen(bar, foreground, center);
        if self.fullscreen_hidden {
            if !hidden {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            return;
        }
        if self.deferred {
            return;
        } // Repaint the latest sample before showing again.
        let moved =
            r.left != x || r.top != y || r.right - r.left != slot.w || r.bottom - r.top != slot.h;
        let reorder = hidden || !self.above_bar(bar);
        if !moved && !reorder {
            return;
        }
        let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        if !moved {
            flags |= SWP_NOMOVE | SWP_NOSIZE;
        }
        if hidden {
            flags |= SWP_SHOWWINDOW;
        }
        // Insert just above the taskbar, below any menu already in front of
        // it. Moving an otherwise correctly stacked readout must not raise it.
        let after = if reorder {
            self.insert_after(bar)
        } else {
            None
        };
        self.place(after, x, y, slot, flags);
    }
    unsafe fn insert_after(&self, bar: HWND) -> Option<HWND> {
        if GetWindowLongW(bar, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 {
            return Some(HWND_TOPMOST);
        }
        // Invisible helpers do not cover the taskbar. Avoid depending on
        // their lifetime or z-order band to show the readings.
        let mut prev = bar;
        for _ in 0..128 {
            prev = GetWindow(prev, GW_HWNDPREV);
            if prev == self.hwnd {
                return None;
            }
            if prev == 0 || GetWindowLongW(prev, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 {
                return Some(HWND_TOPMOST);
            }
            if GetWindowLongW(prev, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
                return Some(prev);
            }
        }
        // With an unstable order prefer the next maintenance pass to
        // raising the readings above an unrelated menu.
        None
    }
    pub(super) unsafe fn place(
        &self,
        after: Option<HWND>,
        x: i32,
        y: i32,
        slot: Slot,
        mut flags: u32,
    ) {
        if after.is_none() {
            flags |= SWP_NOZORDER;
        }
        let ok = SetWindowPos(self.hwnd, after.unwrap_or(0), x, y, slot.w, slot.h, flags);
        // The reference may disappear between enumeration and placement.
        // Restore visibility and geometry independently of z-order, then
        // let the next pass restore stacking relative to the current bar.
        if after.is_some() && (ok == 0 || (flags & SWP_SHOWWINDOW != 0 && !self.shown())) {
            SetWindowPos(self.hwnd, 0, x, y, slot.w, slot.h, flags | SWP_NOZORDER);
        }
        if flags & SWP_SHOWWINDOW != 0 && !self.shown() {
            ShowWindow(self.hwnd, SW_SHOWNA);
        }
    }
    pub(super) unsafe fn refresh(
        &mut self,
        values: impl FnOnce() -> [String; config::N],
        c: &Settings,
        position: Option<(HWND, Slot)>,
        page: usize,
    ) {
        let Some((bar, slot)) = position.filter(|&(bar, _)| IsWindow(bar) != 0) else {
            self.clear();
            return;
        };
        if self.anchor.map(|v| v.0) != Some(bar) || IsWindow(self.hwnd) == 0 {
            self.clear();
            let mut origin = zeroed::<POINT>();
            if ClientToScreen(bar, &mut origin) == 0 {
                return;
            }
            self.hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                wide("SpaceMonitor.Readings").as_ptr(),
                null(),
                WS_POPUP,
                origin.x + slot.x,
                origin.y + slot.y,
                slot.w,
                slot.h,
                0,
                0,
                GetModuleHandleW(null()),
                null(),
            );
            if self.hwnd == 0 {
                return;
            }
        }
        if self.anchor != Some((bar, slot)) {
            if self.events.is_empty() {
                self.events = watch_bar(bar);
            }
            self.contrast.reset_frame();
            self.anchor = Some((bar, slot));
        }
        self.render_for(values, c, bar, slot, page, GetForegroundWindow());
    }
    pub(super) unsafe fn render_for(
        &mut self,
        values: impl FnOnce() -> [String; config::N],
        c: &Settings,
        bar: HWND,
        slot: Slot,
        page: usize,
        foreground: HWND,
    ) {
        let mut center = POINT {
            x: slot.x + slot.w / 2,
            y: slot.y + slot.h / 2,
        };
        if ClientToScreen(bar, &mut center) != 0 && self.fullscreen(bar, foreground, center) {
            if !self.deferred {
                self.deferred = true;
                self.contrast.reset_frame();
                ShowWindow(self.hwnd, SW_HIDE);
            }
            return;
        }
        if paint::render(self, slot, values(), c, page) {
            self.deferred = false;
            self.maintain();
        } else {
            self.clear()
        }
    }
}
