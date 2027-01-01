//! Native window, child edits and lifetime. Messages are handed to events.rs.
//! state owns page and gesture state, layout owns logical coordinates,
//! paint reads a page, frame publishes it and icons supplies ready icons.
use super::*;
pub mod adjust;
mod frame;
mod icons;
mod layout;
mod paint;
mod state;
pub(crate) use layout::{Layout, Viewport, R};
pub(crate) use state::*;
pub(crate) mod theme;
use space_platform::{
    gdi::{Layer, Object, Paint, Selection, WindowDc},
    window::WindowClass,
};
use space_protocol::window::{LayoutMode, LAYOUT_MODE};
pub use space_protocol::window::{REVEAL_ONLY, SPACE_LAYOUT as MAIN, TOGGLE};
use theme::Palette;
use windows_sys::Win32::{Graphics::Gdi::*, UI::Controls::*};
pub const DESKTOP_TITLE: &str = "窗序 · SpaceLayout";
const BLUE: u32 = 0x846342;
pub const ACTION: u32 = WM_APP + 32;
pub const REFLOW: u32 = WM_APP + 33;
// Sent messages bypass the owner loop. Relay them once without deciding
// which page can be dismissed in the window procedure.
pub const SENT_TOGGLE: u32 = WM_APP + 36;
pub const SENT_REVEAL: u32 = WM_APP + 37;
pub const VISIT_PREVIOUS: usize = 112;
pub const VISIT_NEXT: usize = 113;
pub const QUIT: usize = 110;
pub const ACTIVATED: usize = 111;
pub const INPUT: usize = 119;
pub const WIDTH: usize = 220;
pub const ARGS: usize = 224;
pub const VERIFY: usize = 43;
pub const IDLE: usize = 44;
pub const HOVER_TIMER: usize = 45;
pub const ICON_READY: usize = 46;
pub const DISMISS_HINT: u32 = WM_APP + 34;
pub const CAPTURE_ENDED: u32 = WM_APP + 35;

impl R {
    pub fn dip(self, d: i32) -> RECT {
        let s = |v: i32| Viewport::pixel(d, v);
        RECT {
            left: s(self.x),
            top: s(self.y),
            right: s(self.x + self.w),
            bottom: s(self.y + self.h),
        }
    }
}

thread_local! {
    // EN_CHANGE runs synchronously inside SetWindowTextW. The callback
    // needs only the identity of the edit, never a second borrow of App.
    static WRITING_EDIT: std::cell::Cell<HWND> = const { std::cell::Cell::new(0) };
    // GetFocus may already be null after a minimize. Remember the selected
    // field, never its contents, and let the owner validate it on restore.
    static LAST_FIELD: std::cell::Cell<HWND> = const { std::cell::Cell::new(0) };
}

pub struct Ui {
    pub h: HWND,
    classes: Vec<Option<WindowClass>>,
    _graphics: space_platform::gdiplus::Startup,
    pub(super) pin_chord: (u32, u32),
    pub hint: space_platform::hint::Popup,
    layer: Option<Layer>,
    fonts: paint::Fonts,
    edit_font: Object,
    edit_dpi: i32,
    next_focus: Option<usize>,
    #[cfg(test)]
    pub(crate) frames: usize,
    icon_timer: bool,
    icons: icons::Icons,
}
unsafe fn paint_sample(h: HWND) {
    let paint = space_platform::gdi::Paint::begin(h, 0);
    let dc = paint.raw();
    let mut r: RECT = zeroed();
    GetClientRect(h, &mut r);
    let a = title(h).contains('A');
    SetDCBrushColor(dc, if a { BLUE } else { 0x6A6545 });
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    let f = font(scale(h, 18), true);
    let _selected = space_platform::gdi::Selection::select(dc, f.raw());
    SetTextColor(dc, 0xFFFFFF);
    SetBkMode(dc, TRANSPARENT as i32);
    let text = if a { "A    写作" } else { "B    资料" };
    DrawTextW(
        dc,
        wide(text).as_ptr(),
        -1,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
}
unsafe extern "system" fn sample_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_sample(h);
            0
        }
        WM_CLOSE => {
            ShowWindow(h, SW_MINIMIZE);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(result) = space_platform::window::client_frame(h, msg, wp) {
        return result;
    }
    // Sent browser commands bypass GetMessage. Hand them back to the owner
    // loop just like ordinary control notifications.
    if space_platform::navigation::handle(msg, wp, lp, |direction| {
        let code = match direction {
            space_platform::navigation::Direction::Back => VISIT_PREVIOUS,
            space_platform::navigation::Direction::Forward => VISIT_NEXT,
        };
        PostMessageW(h, ACTION, code, 0);
    }) {
        return 1;
    }
    match msg {
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            space_storage::fixture::paint(h, space_theme::Module::Layout, wp)
        }
        WM_PAINT | WM_PRINTCLIENT => {
            let paint = Paint::begin(h, wp as HDC);
            let dc = GetWindowLongPtrW(h, GWLP_USERDATA);
            let r = rect(h);
            if dc != 0 {
                BitBlt(paint.raw(), 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
                if msg == WM_PAINT {
                    space_platform::gdi::motion::present(h, paint.raw(), None);
                }
            }
            0
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let dc = wp as HDC;
            let p = Palette::get(
                (GetPropW(h, wide("SpaceLayout.Theme").as_ptr()) as usize).saturating_sub(1),
            );
            let locked = IsWindowEnabled(lp) == 0;
            let bg = paint::rgb(if locked { p.bar } else { p.field });
            SetTextColor(dc, paint::rgb(if locked { p.soft } else { p.ink }));
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            GetStockObject(DC_BRUSH)
        }
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => {
            let mut r: RECT = zeroed();
            GetWindowRect(h, &mut r);
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            if IsZoomed(h) != 0 {
                return HTCLIENT as isize;
            }
            let n = scale(h, 5);
            let code = match (
                x < r.left + n,
                x >= r.right - n,
                y < r.top + n,
                y >= r.bottom - n,
            ) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTLEFT,
                (_, true, _, _) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ => HTCLIENT,
            };
            code as isize
        }
        WM_DESTROY => {
            LAST_FIELD.set(0);
            RemovePropW(h, wide("SpaceLayout.Theme").as_ptr());
            RemovePropW(h, wide(LAYOUT_MODE).as_ptr());
            RemovePropW(h, wide(space_protocol::window::LAYOUT_REQUEST).as_ptr());
            RemovePropW(h, wide("SpaceLayout.Schemes").as_ptr());
            0
        }
        TOGGLE | REVEAL_ONLY => {
            if IsWindowEnabled(h) != 0 && activation::current_toggle(lp) {
                let relay = if msg == TOGGLE {
                    SENT_TOGGLE
                } else {
                    SENT_REVEAL
                };
                PostMessageW(h, relay, wp, lp);
            }
            0
        }
        WM_CLOSE => {
            PostMessageW(h, ACTION, QUIT, 0);
            0
        }
        WM_SETFOCUS => {
            if IsIconic(h) == 0 {
                LAST_FIELD.set(0);
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_COMMAND if (wp >> 16) as u32 == EN_SETFOCUS => {
            LAST_FIELD.set(lp);
            0
        }
        WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
            if WRITING_EDIT.get() != lp {
                PostMessageW(h, ACTION, wp & 0xffff, 0);
            }
            0
        }
        WM_GETMINMAXINFO if lp != 0 => {
            let m = &mut *(lp as *mut MINMAXINFO);
            let a = area(h);
            let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as _;
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                m.ptMaxPosition = POINT {
                    x: a.x - info.rcMonitor.left,
                    y: a.y - info.rcMonitor.top,
                };
                m.ptMaxSize = POINT { x: a.w, y: a.h };
            }
            m.ptMinTrackSize.x = scale(h, 650).min(a.w);
            m.ptMinTrackSize.y = scale(h, 510).min(a.h);
            0
        }
        WM_DPICHANGED if lp != 0 => {
            let r = &*(lp as *const RECT);
            SetWindowPos(
                h,
                0,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            PostMessageW(h, REFLOW, 0, 0);
            0
        }
        #[cfg(test)]
        WM_WINDOWPOSCHANGED => {
            let flags = (*(lp as *const WINDOWPOS)).flags;
            if flags & (SWP_HIDEWINDOW | SWP_SHOWWINDOW) != 0 {
                let style =
                    GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW);
                crate::tests::VISIBILITY
                    .with_borrow_mut(|v| v.push((flags & SWP_SHOWWINDOW != 0, style)));
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_CAPTURECHANGED => {
            // A normal button-up also sends this synchronously. The owner
            // rechecks capture when it processes the notification.
            PostMessageW(h, CAPTURE_ENDED, 0, 0);
            0
        }
        WM_MOVE | WM_ENTERSIZEMOVE | WM_CANCELMODE | WM_ACTIVATE | WM_SHOWWINDOW => {
            let cancel = matches!(msg, WM_CANCELMODE | WM_ENTERSIZEMOVE)
                || msg == WM_ACTIVATE && wp & 0xffff == WA_INACTIVE as usize
                || msg == WM_SHOWWINDOW && wp == 0;
            if cancel && GetCapture() == h {
                ReleaseCapture();
            }
            let blur = msg == WM_ACTIVATE && cancel;
            if msg == WM_ACTIVATE && !blur {
                PostMessageW(h, ACTION, ACTIVATED, 0);
            }
            PostMessageW(h, DISMISS_HINT, cancel as usize, blur as isize);
            if msg == WM_SHOWWINDOW && wp != 0 {
                // Restart any visible icon work paused on hide.
                PostMessageW(h, REFLOW, 0, 0);
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_SETTINGCHANGE | WM_POWERBROADCAST => {
            space_platform::gdi::motion::invalidate_policy();
            PostMessageW(h, REFLOW, 0, 0);
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_SIZE => {
            if wp == SIZE_MINIMIZED as usize {
                if GetCapture() == h {
                    ReleaseCapture();
                }
                PostMessageW(h, DISMISS_HINT, 1, 0);
            } else {
                PostMessageW(h, REFLOW, 0, 0);
            }
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
unsafe fn register(name: &str, sample: bool) -> io::Result<Option<WindowClass>> {
    let name = wide(name);
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: if sample {
            Some(sample_proc)
        } else {
            Some(proc)
        },
        hInstance: GetModuleHandleW(null()),
        hCursor: LoadCursorW(0, IDC_ARROW),
        hIcon: LoadIconW(GetModuleHandleW(null()), 1usize as _),
        lpszClassName: name.as_ptr(),
        ..zeroed()
    };
    WindowClass::shared(&wc)
}

pub unsafe fn scale(h: HWND, n: i32) -> i32 {
    (n * (GetDpiForWindow(h) as i32).max(96) + 48) / 96
}
pub unsafe fn font(size: i32, bold: bool) -> Object {
    face(size, bold, "Microsoft YaHei UI")
}
unsafe fn face(size: i32, bold: bool, name: &str) -> Object {
    Object::from_raw(CreateFontW(
        -size,
        0,
        0,
        0,
        if bold { 700 } else { 400 },
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        wide(name).as_ptr(),
    ))
}
unsafe fn child(parent: HWND, id: usize, cls: &str, name: &str, opts: u32) -> HWND {
    CreateWindowExW(
        0,
        wide(cls).as_ptr(),
        wide(name).as_ptr(),
        WS_CHILD | WS_CLIPSIBLINGS | opts,
        0,
        0,
        1,
        1,
        parent,
        id as isize,
        GetModuleHandleW(null()),
        null(),
    )
}
unsafe fn rect(h: HWND) -> RECT {
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    r
}
pub unsafe fn alert(h: HWND, msg: &str) {
    MessageBoxW(
        h,
        wide(msg).as_ptr(),
        wide("窗序").as_ptr(),
        MB_OK | MB_ICONINFORMATION,
    );
}

impl Ui {
    pub unsafe fn create(desktop: bool) -> io::Result<Self> {
        let graphics = space_platform::gdiplus::Startup::new().map_err(io::Error::other)?;
        let classes = vec![register(MAIN, false)?];
        let name = if desktop {
            DESKTOP_TITLE
        } else {
            "窗序 · SpaceLayout 独立示例"
        };
        let h = CreateWindowExW(
            WS_EX_CONTROLPARENT | WS_EX_TOOLWINDOW,
            wide(MAIN).as_ptr(),
            wide(name).as_ptr(),
            WS_POPUP
                | WS_THICKFRAME
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            0,
            800,
            600,
            0,
            0,
            GetModuleHandleW(null()),
            null(),
        );
        if h == 0 {
            return Err(io::Error::last_os_error());
        }
        let ui = Self {
            h,
            classes,
            _graphics: graphics,
            pin_chord: space_protocol::window::DEFAULT_PIN,
            hint: Default::default(),
            layer: None,
            fonts: Default::default(),
            // The effective DPI depends on the final client size.
            edit_font: Object::default(),
            edit_dpi: 0,
            next_focus: None,
            #[cfg(test)]
            frames: 0,
            icon_timer: false,
            icons: Default::default(),
        };
        if SetPropW(
            h,
            wide(LAYOUT_MODE).as_ptr(),
            LayoutMode::for_desktop(desktop) as isize,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let a = area(h);
        let w = scale(h, 1136).min(a.w);
        let height = scale(h, 844).min(a.h);
        MoveWindow(
            h,
            a.x + (a.w - w) / 2,
            a.y + (a.h - height) / 2,
            w,
            height,
            0,
        );
        for id in [INPUT, WIDTH, WIDTH + 1, WIDTH + 2, WIDTH + 3, ARGS] {
            let c = child(h, id, "EDIT", "", ES_AUTOHSCROLL as u32 | WS_TABSTOP);
            if c == 0 {
                return Err(io::Error::last_os_error());
            }
            SendMessageW(
                c,
                EM_SETLIMITTEXT,
                if id == INPUT {
                    80
                } else if id == ARGS {
                    1024
                } else {
                    11
                },
                0,
            );
        }
        Ok(ui)
    }
    pub fn dismiss_hint(&mut self) {
        self.hint.cancel(self.h, HOVER_TIMER);
    }
    pub unsafe fn value(&self, id: usize, s: &str) {
        let h = GetDlgItem(self.h, id as i32);
        if title(h) != s {
            let value = wide(s);
            let previous = WRITING_EDIT.replace(h);
            SetWindowTextW(h, value.as_ptr());
            WRITING_EDIT.set(previous);
        }
    }
    pub unsafe fn restore_focus(&self) -> HWND {
        let current = GetFocus();
        let field = if IsChild(self.h, current) != 0 {
            current
        } else {
            LAST_FIELD.get()
        };
        if IsChild(self.h, field) != 0
            && IsWindowEnabled(field) != 0
            && space_platform::activation::visible(field)
        {
            field
        } else {
            self.h
        }
    }
    pub unsafe fn focus_input(&self, id: usize) {
        let c = GetDlgItem(self.h, id as i32);
        SetFocus(c);
        SendMessageW(c, EM_SETSEL, 0, -1);
    }
    pub unsafe fn show_inputs(&mut self, layout: &Layout) {
        for id in [INPUT, WIDTH, WIDTH + 1, WIDTH + 2, WIDTH + 3, ARGS] {
            let h = GetDlgItem(self.h, id as i32);
            if let Some((_, r)) = layout.fields.iter().find(|(k, _)| *k == id) {
                let r = r.dip(layout.viewport.dpi);
                SetWindowPos(
                    h,
                    0,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
                );
            } else if GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
                ShowWindow(h, SW_HIDE);
            }
        }
        if let Some(id) = self.next_focus.take() {
            if layout.fields.iter().any(|(field, _)| *field == id) && self.visible() {
                self.focus_input(id);
            }
        }
    }
}

impl App {
    pub fn hint_for(&self, a: Act) -> Option<&'static str> {
        if self.state.press.is_some()
            || self.state.menu().is_some()
            || self.state.prompt().is_some()
        {
            return None;
        }
        Some(match a {
            Act::Solo(false) => "叠放预览全部窗口",
            Act::Solo(true) => "只预览选中的窗口",
            Act::Pin => {
                if self.state.pin {
                    "取消常驻"
                } else {
                    "常驻"
                }
            }
            Act::Min => "最小化",
            Act::Maximize => {
                if unsafe { IsZoomed(self.ui.h) } != 0 {
                    "还原窗口"
                } else {
                    "最大化"
                }
            }
            Act::Close => "关闭窗序",
            Act::Menu(Menu::Themes) => "设置 · 窗序主题",
            Act::Menu(Menu::Plan(_)) => "方案操作",
            Act::Menu(Menu::Group(_)) => "分组操作",
            Act::Menu(Menu::Entry(_)) => "窗口操作",
            Act::Name(Name::NewGroup) => "新建分组",
            Act::Name(Name::New(Some(_))) => "在组内新建方案",
            Act::Name(Name::New(None)) => "新建布局方案",
            Act::Edit(_) => "编辑窗口尺寸与贴边",
            Act::Rules => "查看自动归位方案",
            Act::Refresh => "刷新窗口列表",
            _ => return None,
        })
    }
    pub(super) fn hint_style(&self) -> space_platform::hint::Style<'static> {
        let p = Palette::get(self.state.theme);
        space_platform::hint::Style {
            scale: self.state.layout.viewport.dpi as f64 / 96.,
            face: "Microsoft YaHei UI",
            size: 14,
            bold: false,
            surface: p.card,
            border: p.rim,
            ink: p.ink,
            muted: p.soft,
            motion: self.state.hint_motion,
            wash: p.surface(0),
            paper: p.tactile(),
            key_bg: p.selected,
            key_ink: p.strong,
        }
    }
    pub fn show_hint(&mut self, pt: POINT) {
        use space_platform::hint::Content;
        let (x, y) = self.state.layout.viewport.point(pt.x, pt.y);
        let Some((b, op)) = self.state.layout.target(x, y) else {
            return;
        };
        if self.state.hover != Some(op) || self.state.press.is_some() {
            return;
        }
        let Some(label) = self.hint_for(op) else {
            return;
        };
        let style = self.hint_style();
        self.ui.hint.show(
            self.ui.h,
            b.dip(self.state.layout.viewport.dpi),
            pt,
            style,
            &Content::new(label),
        );
    }
}
impl Drop for Ui {
    fn drop(&mut self) {
        self.dismiss_hint();
        self.hint = Default::default();
        unsafe {
            self.stop_icon_timer();
            space_platform::gdi::motion::stop(self.h);
            SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
            DestroyWindow(self.h);
        }
    }
}
pub unsafe fn examples(ui: &mut Ui) -> io::Result<[HWND; 2]> {
    let parent = ui.h;
    let s = area(parent);
    let w = scale(parent, 375).min((s.w - 45) / 2);
    let height = scale(parent, 205).min((s.h - 30) / 2);
    let mut handles = [0; 2];
    let mut pending = Vec::new();
    for (i, (class, title)) in [
        ("SpaceTome.SampleA", "示例 A · 写作"),
        ("SpaceTome.SampleB", "示例 B · 资料"),
    ]
    .into_iter()
    .enumerate()
    {
        ui.classes.push(register(class, true)?);
        let x = if i == 0 { s.x + 16 } else { s.x + s.w - w - 16 };
        let h = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(title).as_ptr(),
            WS_OVERLAPPEDWINDOW,
            x,
            s.y + s.h - height - 16,
            w,
            height,
            0,
            0,
            GetModuleHandleW(null()),
            null(),
        );
        if h == 0 {
            return Err(io::Error::last_os_error());
        }
        pending.push(space_platform::window::Window::from_raw(h));
        handles[i] = h;
        ShowWindow(h, SW_SHOWNOACTIVATE);
    }
    for window in pending {
        window.into_raw();
    }
    Ok(handles)
}
