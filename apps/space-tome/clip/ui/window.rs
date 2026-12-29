//! HWND ownership, activation/return, pinning, child controls and message dispatch.
use super::*;
use crate::popup::{self, Cause};
use space_platform::{
    gdi::Paint,
    gdiplus::Startup,
    window::{Window, WindowClass},
};
use std::ptr::null;
use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::HiDpi::*};

// tests/clip_station.py only. Never return a search term or clipboard data.
const PICKER_STATUS: u32 = WM_APP + 621;
const SEARCH: usize = 501;
const BODY: usize = 502;
const FIELD: usize = 503;
pub(super) const REDRAW: u32 = WM_APP + 61;
const BLUR: u32 = WM_APP + 62;
pub(super) const CHOOSE_DIR: u32 = WM_APP + 63;
pub(super) const DEBOUNCE: usize = 566;
const STATUS: usize = 567;
pub(super) const HINT: usize = 568;

// Drop the window (and its native children) before the class, GDI+ and fonts.
pub(super) struct Controls {
    window: Window,
    _class: WindowClass,
    _plus: Startup,
    pub(super) search: HWND,
    pub(super) body: HWND,
    pub(super) field: HWND,
    pub(super) edit: Object,
    pub(super) large: Object,
}

pub(super) fn read(edit: HWND) -> String {
    unsafe {
        let mut buf = vec![0u16; GetWindowTextLengthW(edit).clamp(0, MAX_TEXT as i32) as usize + 1];
        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

impl State {
    pub(super) unsafe fn create(target: HWND) -> Output<Self> {
        let plus = Startup::new().map_err(|_| "无法初始化剪藏绘图")?;
        let instance = GetModuleHandleW(null());
        let class = WindowClass::register(&WNDCLASSW {
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(0, IDC_ARROW),
            hIcon: LoadIconW(instance, 1 as _),
            lpszClassName: w!("SpaceTome.Clip"),
            ..zeroed()
        })
        .map_err(|_| "无法注册剪藏窗口")?;
        let monitor = MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        let s = f64::from(GetDpiForWindow(target).max(96)) / 96.;
        let width = ((1184. * s) as i32).min((work.right - work.left - 48).max(640));
        let height = ((752. * s) as i32).min((work.bottom - work.top - 48).max(430));
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("SpaceTome.Clip"),
            w!("剪藏 · SpaceTome"),
            WS_POPUP
                | WS_THICKFRAME
                | WS_SYSMENU
                | WS_MAXIMIZEBOX
                | WS_MINIMIZEBOX
                | WS_CLIPCHILDREN,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            0,
            0,
            instance,
            null(),
        );
        if hwnd == 0 {
            return Err("无法创建剪藏窗口");
        }
        let window = Window::from_raw(hwnd);
        let edit = |id, style: u32| {
            CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_CHILD | WS_TABSTOP | style,
                0,
                0,
                1,
                1,
                hwnd,
                id as isize,
                instance,
                null(),
            )
        };
        let search = edit(SEARCH, ES_AUTOHSCROLL as u32);
        let body = edit(
            BODY,
            (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_VSCROLL,
        );
        let field = edit(
            FIELD,
            (ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL) as u32,
        );
        if search == 0 || body == 0 || field == 0 {
            return Err("无法创建剪藏输入框");
        }
        SendMessageW(search, EM_SETLIMITTEXT, 512, 0);
        SendMessageW(
            search,
            EM_SETCUEBANNER,
            1,
            w!("搜索内容、来源、标签或分组") as isize,
        );
        SendMessageW(field, EM_SETLIMITTEXT, MAX_TEXT, 0);
        let mut state = Self {
            controls: Controls {
                window,
                _class: class,
                _plus: plus,
                search,
                body,
                field,
                edit: Default::default(),
                large: Default::default(),
            },
            hint: Default::default(),
            style: Typography::read(),
            s: 0.,
            w: 0,
            h: 0,
            picker: None,
            history: Default::default(),
            pinned: false,
            busy: false,
            editor: Default::default(),
            batch: Default::default(),
            target: Target::new(target),
            settings: false,
            prefs: Default::default(),
            menu: None,
            hits: vec![],
            hot: None,
            status: String::new(),
        };
        state.layout();
        Ok(state)
    }
    pub(super) fn hwnd(&self) -> HWND {
        self.controls.window.raw()
    }
    pub(super) fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd(), null(), 0);
        }
    }
    pub(super) fn note(&mut self, msg: &str) {
        self.status = msg.into();
        unsafe {
            SetTimer(self.hwnd(), STATUS, 4200, None);
        }
        self.invalidate();
    }
    pub(super) fn layout(&mut self) {
        unsafe {
            let h = self.hwnd();
            let mut r = zeroed();
            GetClientRect(h, &mut r);
            if r.right < 100 || r.bottom < 100 {
                return;
            }
            let s = layout::scale(r.right, r.bottom, GetDpiForWindow(h));
            self.layout_type(s);
            self.hits.clear();
            self.w = (r.right as f64 / s).round() as i32;
            self.h = (r.bottom as f64 / s).round() as i32;
            if let Some(m) = self.menu.as_ref() {
                let top = m.top.min(m.rows.len().saturating_sub(m.capacity(self)));
                self.menu.as_mut().unwrap().top = top;
            }
            let (a, b) = self.sides();
            let body = self.body_box(b);
            let show_body = if let Some(p) = self.picker.as_mut() {
                let grid = Grid::new(p.tab, a, self.w, self.h);
                p.align(grid);
                false
            } else {
                self.history
                    .detail
                    .as_ref()
                    .is_some_and(|(v, _)| v.kind != Kind::Image)
            };
            let controls = self.editor.prompt.is_none() && !self.settings;
            let move_control = |hwnd: HWND, area: B, show: bool| {
                if !show {
                    ShowWindow(hwnd, SW_HIDE);
                    return;
                }
                let r = area.rect(s);
                SetWindowPos(
                    hwnd, // Keep native text selections intact while the in-client menu is open.
                    0,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE
                        | SWP_NOZORDER
                        | if self.menu.is_some() {
                            SWP_HIDEWINDOW
                        } else {
                            SWP_SHOWWINDOW
                        },
                );
            };
            move_control(
                self.controls.search,
                self.search_box(a),
                controls
                    && (GetFocus() == self.controls.search
                        || GetWindowTextLengthW(self.controls.search) > 0),
            );
            let reading = controls && show_body && !self.multiple();
            move_control(self.controls.body, body, reading);
            if reading && self.menu.is_none() {
                self.preview_scroll();
            }
            let field = self.editor_box(a, b);
            move_control(
                self.controls.field,
                field,
                self.editor.prompt.is_some_and(Prompt::has_field),
            );
            self.invalidate();
        }
    }

    // A click can arrive before WM_PAINT. Use the same shapes and order even
    // without a drawing target. Rendering does not mutate the page.
    pub(super) fn rebuild_hits(&mut self) {
        self.hits = self.render(0);
    }

    pub(super) fn track_target(&mut self, h: HWND) {
        if !self.pinned || self.gestures() || self.editor.prompt.is_some() || h == self.hwnd() {
            return;
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(h, &mut pid);
        }
        let target = Target::new(h);
        if pid != std::process::id() && target.valid() {
            self.target = target;
        }
    }
    pub(super) fn pin(&mut self, on: bool) {
        if self.pinned == on {
            return;
        }
        self.pinned = on;
        let h = self.hwnd();
        popup::pin(h, on);
        unsafe {
            if !on && IsZoomed(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            let style =
                GetWindowLongW(h, GWL_EXSTYLE) as u32 & !(WS_EX_APPWINDOW | WS_EX_TOOLWINDOW);
            SetWindowLongW(
                h,
                GWL_EXSTYLE,
                (style
                    | if on {
                        WS_EX_APPWINDOW
                    } else {
                        WS_EX_TOOLWINDOW
                    }) as i32,
            );
            SetWindowPos(
                h,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        self.layout();
    }
    pub(super) fn return_to_target(&mut self) {
        if !self.pinned {
            self.hide(true);
        } else if self.target.valid() {
            unsafe {
                SetForegroundWindow(self.target.hwnd);
            }
        }
    }
    pub(super) fn blur(&mut self) {
        // A cancelled OLE drag can return without a separate activation message.
        let active = unsafe { GetForegroundWindow() };
        if active != self.hwnd()
            && (active == 0 || unsafe { GetAncestor(active, GA_ROOTOWNER) } != self.hwnd())
        {
            self.implicit_close(Cause::Blur);
        }
    }
    fn implicit_close(&mut self, cause: Cause) {
        let h = self.hwnd();
        if self.menu.is_some() {
            self.dismiss_menu();
            if cause == Cause::Click {
                popup::menu_consumed(h, true);
                return;
            }
        }
        if self.prefs.editing() {
            self.prefs.stop();
            self.invalidate();
        }
        if popup::dismiss(
            h,
            visible(),
            self.pinned,
            self.editor.prompt.is_some() || self.gestures(),
            cause,
        ) {
            self.hide(false);
        }
    }

    pub(super) fn hide(&mut self, restore: bool) {
        crate::activation::cancel(self.hwnd());
        self.end_pointer(false);
        self.dismiss_menu();
        self.prefs.cancel();
        self.clear_marks();
        self.pin(false);
        self.hint.cancel(self.hwnd(), HINT);
        self.editor.prompt = None;
        self.batch.removal = None;
        self.leave_picker();
        self.settings = false;
        self.hot = None;
        self.hits.clear();
        unsafe {
            // Hidden views must not issue a late search. The status timer is
            // kept so a transient notice still expires while the view is hidden.
            KillTimer(self.hwnd(), DEBOUNCE);
            ShowWindow(self.hwnd(), SW_HIDE);
            if restore && self.target.valid() {
                SetForegroundWindow(self.target.hwnd);
            }
            SetWindowTextW(self.controls.body, w!(""));
            SetWindowTextW(self.controls.field, w!(""));
        }
        self.history.detail = None;
        self.history.thumbs.clear();
        self.history.page = Page::default();
        self.history.loaded = false;
        super::super::preview(0);
    }
}
fn coords(l: LPARAM) -> (i32, i32) {
    (l as i16 as i32, (l >> 16) as i16 as i32)
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if crate::activation::settled(h, w) => return 0,
        crate::activation::CHECK => {
            crate::activation::confirm(h, w);
            return 0;
        }
        // Creation also sends this with wParam == FALSE. Returning the full
        // client rectangle in both forms prevents a jump on the first pin.
        WM_NCCALCSIZE => return 0,
        PICKER_STATUS if space_storage::isolated_station() => {
            return with(|s| {
                let Some(p) = &s.picker else { return 0 };
                let tab = match p.tab {
                    Tab::Emoji => 10,
                    Tab::Symbols => 20,
                };
                let blocked = s.settings
                    || s.menu.is_some()
                    || s.editor.prompt.is_some()
                    || s.editor.writing
                    || s.busy
                    || p.term != read(s.controls.search);
                tab + p.fixture_status(blocked)
            })
            .unwrap_or(0);
        }
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            return space_storage::fixture::paint(h, space_theme::Module::Clip, w)
        }
        WM_ERASEBKGND => return 1,
        WM_GETMINMAXINFO => {
            let scale = (GetDpiForWindow(h) as f64 / 96.).max(1.);
            let mm = &mut *(l as *mut MINMAXINFO);
            let mut m: MONITORINFO = zeroed();
            m.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m) != 0 {
                mm.ptMaxPosition = POINT {
                    x: m.rcWork.left - m.rcMonitor.left,
                    y: m.rcWork.top - m.rcMonitor.top,
                };
                mm.ptMaxSize = POINT {
                    x: m.rcWork.right - m.rcWork.left,
                    y: m.rcWork.bottom - m.rcWork.top,
                };
                mm.ptMinTrackSize = POINT {
                    x: ((850. * scale) as i32).min(mm.ptMaxSize.x),
                    y: ((545. * scale) as i32).min(mm.ptMaxSize.y),
                };
            }
            return 0;
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(
                h,
                0,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            PostMessageW(h, REDRAW, 0, 0);
            return 0;
        }
        WM_ACTIVATE => {
            if w & 65535 == WA_INACTIVE as usize {
                popup::defer_blur(h, BLUR);
            } else {
                popup::menu_consumed(h, false);
                if l != 0 {
                    with(|s| s.track_target(l));
                }
            }
        }
        BLUR | popup::DOWN | popup::SWITCH => {
            if let Some(cause) = popup::event(h, msg, w, l) {
                with(|s| s.implicit_close(cause));
            }
            return 0;
        }
        CHOOSE_DIR => {
            batch::choose_dir(h);
            return 0;
        }
        WM_NCLBUTTONDBLCLK if w == HTCAPTION as usize && !with(|s| s.pinned).unwrap_or(false) => {
            return 0
        }
        WM_CLOSE => {
            with(|s| {
                if s.editor.prompt.is_none() && !s.busy {
                    s.hide(false)
                } else {
                    s.note("请先保存或取消当前操作")
                }
            });
            return 0;
        }
        WM_FONTCHANGE | WM_SETTINGCHANGE => {
            PostMessageW(h, REDRAW, 0, 0);
            return 0;
        }
        WM_SIZE | REDRAW => {
            with(State::layout);
            return 0;
        }
        WM_NCHITTEST => {
            let (x, y) = coords(l);
            let mut point = POINT { x, y };
            ScreenToClient(h, &mut point);
            if let Some(hit) = with(|s| s.hit_test(point.x, point.y)) {
                return hit as isize;
            }
        }
        WM_PAINT | WM_PRINTCLIENT => {
            let dc = Paint::begin(h, if msg == WM_PRINTCLIENT { w as isize } else { 0 });
            with(|s| s.hits = s.render(dc.raw()));
            return 0;
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            // EDIT can paint synchronously inside layout, while VIEW is borrowed.
            // Its background must also be correct below the last line of text.
            let dc = w as isize;
            let palette = paint::theme();
            let color = rgb(palette.field);
            SetTextColor(dc, rgb(palette.ink));
            SetBkColor(dc, color);
            return typography::edit_brush(color);
        }
        WM_COMMAND if (w & 65535) == SEARCH && w >> 16 == EN_KILLFOCUS as usize => {
            PostMessageW(h, REDRAW, 0, 0);
            return 0;
        }
        WM_COMMAND if (w & 65535) == SEARCH && w >> 16 == EN_CHANGE as usize => {
            if with(|s| s.controls.search == l).unwrap_or_default() {
                SetTimer(h, DEBOUNCE, 120, None);
            }
            return 0;
        }
        WM_TIMER if w == HINT => {
            with(State::show_hint);
            return 0;
        }
        WM_MOUSELEAVE | WM_KILLFOCUS | WM_ENTERSIZEMOVE => {
            with(|s| {
                s.hint.cancel(h, HINT);
                s.hot = None;
                s.invalidate();
            });
        }
        WM_TIMER if matches!(w, STATUS | DEBOUNCE) => {
            KillTimer(h, w);
            with(|s| {
                if w == STATUS {
                    s.status.clear();
                    s.invalidate();
                } else {
                    s.search_now()
                }
            });
            return 0;
        }
        WM_MOUSEWHEEL => {
            let (x, y) = coords(l);
            let mut p = POINT { x, y };
            ScreenToClient(h, &mut p);
            with(|s| s.wheel(p.x, p.y, (w >> 16) as i16));
            return 0;
        }
        WM_CAPTURECHANGED => {
            with(|s| s.end_pointer(false));
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK => {
            let (x, y) = coords(l);
            with(|s| s.pointer(msg, w, x, y));
            return 0;
        }
        WM_SETCURSOR if (l & 65535) == HTCLIENT as isize => {
            if with(|s| s.hot.is_some() && s.hot != Some(Op::DismissMenu)).unwrap_or(false) {
                SetCursor(LoadCursorW(0, IDC_HAND));
                return 1;
            }
        }
        _ => {}
    }
    DefWindowProcW(h, msg, w, l)
}
