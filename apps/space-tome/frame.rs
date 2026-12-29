use crate::{
    native::wide,
    view::{self, MODEL},
};
use std::{
    cell::Cell,
    mem::{size_of, zeroed},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

use space_protocol::window::HostCommand;
pub use space_protocol::window::{CMD, DESKTOP_MARK, HOST as MAIN};
const HELP: &str = "SpaceTome.Help";
const TRAY: u32 = WM_APP + 2;
pub(crate) const TRAY_MENU: u16 = 193;
pub(crate) const TOOLS_HELP: u16 = 194;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const REDRAW: u32 = WM_APP + 3;
pub const RECREATE: u32 = WM_APP + 4;
pub const SHOW: u16 = 111;
fn bounded_text(dst: &mut [u16], text: &str) {
    let mut n = 0;
    for c in text.chars() {
        if c == '\0' || n + c.len_utf16() >= dst.len() {
            break;
        }
        n += c.encode_utf16(&mut dst[n..]).len();
    }
    if let Some(end) = dst.get_mut(n) {
        *end = 0;
    }
}
#[test]
fn tray_text_truncates_before_a_surrogate_pair() {
    let mut tip = [1u16; 5];
    bounded_text(&mut tip, "abc😀");
    assert_eq!(tip, [97, 98, 99, 0, 1]);
    bounded_text(&mut tip, "ab😀c");
    assert_eq!(String::from_utf16(&tip[..4]).unwrap(), "ab😀");
    assert_eq!(tip[4], 0);
    assert_eq!(crate::commands::title(u16::MAX), "未知操作");
}
pub const CANCEL: u32 = WM_APP + 5;
pub const SESSION: u32 = WM_APP + 6;
// Independent reasons carried in wParam. The console can remain locked on wake.
pub const SLEEPING: usize = 1;
pub const DISCONNECTED: usize = 2;
pub const LOCKED: usize = 4;
pub const ENDING_SESSION: usize = 8;
pub const HELP_ACTION: u16 = HostCommand::Help as u16;
pub const SPACE_NOTES_ACTION: u16 = HostCommand::SpaceNotes as u16;
pub const SPACE_LAYOUT_ACTION: u16 = HostCommand::SpaceLayout as u16;
pub const JILU_ACTION: u16 = HostCommand::Jilu as u16;
thread_local! {
    static MAIN_HWND:Cell<HWND>=const{Cell::new(0)};
    static TASKBAR:Cell<u32>=const{Cell::new(0)};
}
// Anchor the actual popup edge. Windows measures the final width including
// native menu borders, high contrast text and any per-monitor scaling.
pub(crate) fn tray_anchor(mut p: POINT, info: &MONITORINFO) -> (POINT, u32) {
    let (work, screen) = (info.rcWork, info.rcMonitor);
    let side = if work.right < screen.right && p.x >= work.right {
        p.x = work.right;
        TPM_RIGHTALIGN
    } else if work.left > screen.left && p.x < work.left {
        p.x = work.left;
        TPM_LEFTALIGN
    } else {
        return (p, 0);
    };
    let vertical = if p.y - work.top >= work.bottom - p.y {
        TPM_BOTTOMALIGN
    } else {
        TPM_TOPALIGN
    };
    (p, side | vertical)
}

fn tray_icon_rect() -> Option<RECT> {
    let main = MAIN_HWND.get();
    if main == 0 {
        return None;
    }
    unsafe {
        let key = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as _,
            hWnd: main,
            uID: 1,
            ..zeroed()
        };
        let mut icon: RECT = zeroed();
        (Shell_NotifyIconGetRect(&key, &mut icon) >= 0
            && icon.left < icon.right
            && icon.top < icon.bottom)
            .then_some(icon)
    }
}
pub(crate) fn tray_icon_contains(point: POINT) -> bool {
    tray_icon_rect().is_some_and(|icon| unsafe { PtInRect(&icon, point) != 0 })
}

pub fn invalidate(h: HWND) {
    unsafe {
        InvalidateRect(h, std::ptr::null(), 0);
    }
}
pub(crate) unsafe fn queue(id: u16) {
    MAIN_HWND.with(|main| PostMessageW(main.get(), CMD, id as usize, 0));
}

pub(crate) unsafe fn set_card_scrollbars(h: HWND) {
    let height = MODEL.with(|m| view::guide::height(m.borrow().guide));
    // A vertical bar can make a horizontal bar necessary and conversely.
    for _ in 0..2 {
        let mut rect = zeroed();
        GetClientRect(h, &mut rect);
        // A normal page already fits by construction above the minimum scale.
        let scale = if height > view::CARD_HEIGHT {
            view::scale(h).max(0.8)
        } else {
            0.8
        };
        for (bar, length, page) in [
            (SB_HORZ, view::WIDTH, rect.right),
            (SB_VERT, height, rect.bottom),
        ] {
            let info = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMax: (length as f64 * scale).round() as i32 - 1,
                nPage: page.max(1) as u32,
                ..zeroed()
            };
            SetScrollInfo(h, bar, &info, 1);
        }
    }
}
unsafe fn scroll_card(h: HWND, bar: i32, cmd: i32, wheel: i32) {
    let mut info = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        ..zeroed()
    };
    if GetScrollInfo(h, bar, &mut info) == 0 {
        return;
    }
    info.nPos = if wheel != 0 {
        info.nPos - wheel * 3 / 4
    } else {
        match cmd {
            SB_LINEUP => info.nPos - 26,
            SB_LINEDOWN => info.nPos + 26,
            SB_PAGEUP => info.nPos - info.nPage as i32,
            SB_PAGEDOWN => info.nPos + info.nPage as i32,
            SB_THUMBTRACK | SB_THUMBPOSITION => info.nTrackPos,
            SB_TOP => 0,
            SB_BOTTOM => info.nMax,
            _ => return,
        }
    };
    info.fMask = SIF_POS;
    SetScrollInfo(h, bar, &info, 1);
    invalidate(h);
}
unsafe fn guide_at(h: HWND, lp: LPARAM) -> Option<usize> {
    let scale = view::scale(h).max(0.8);
    let x = lp as i16 as i32 + GetScrollPos(h, SB_HORZ);
    let y = (lp >> 16) as i16 as i32 + GetScrollPos(h, SB_VERT);
    view::guide::pick(
        (x as f64 / scale).floor() as i32,
        (y as f64 / scale).floor() as i32,
    )
}

unsafe fn guide_position(h: HWND) -> [i32; 2] {
    [GetScrollPos(h, SB_HORZ), GetScrollPos(h, SB_VERT)]
}

unsafe fn select_guide(h: HWND, tab: usize) {
    let position = guide_position(h);
    MODEL.with(|m| {
        let mut m = m.borrow_mut();
        let from = m.guide;
        if from != tab {
            m.guide_visits.visit((from, position));
            m.guide = tab;
        }
    });
    set_card_scrollbars(h);
    invalidate(h);
}

unsafe extern "system" fn help_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if space_platform::navigation::handle(msg, wp, lp, |direction| {
        let position = guide_position(h);
        let to = MODEL.with(|m| {
            let mut m = m.borrow_mut();
            let from = m.guide;
            let (tab, scroll) = m.guide_visits.travel(direction, (from, position))?;
            m.guide = tab;
            Some(scroll)
        });
        if let Some(scroll) = to {
            set_card_scrollbars(h);
            for (bar, pos) in [SB_HORZ, SB_VERT].into_iter().zip(scroll) {
                let info = SCROLLINFO {
                    cbSize: size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_POS,
                    nPos: pos,
                    ..zeroed()
                };
                SetScrollInfo(h, bar, &info, 1);
            }
            invalidate(h);
        }
    }) {
        return 1;
    }
    match msg {
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE if guide_at(h, lp).is_some() => {
            SetCursor(LoadCursorW(0, IDC_HAND));
            return 0;
        }
        WM_LBUTTONDOWN => {
            if let Some(tab) = guide_at(h, lp) {
                select_guide(h, tab);
            }
            return 0;
        }
        WM_KEYDOWN if matches!(wp as u16, VK_LEFT | VK_RIGHT | VK_TAB) => {
            let n = view::guide::pages().len();
            let back =
                wp as u16 == VK_LEFT || (wp as u16 == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0);
            let tab = MODEL.with(|m| (m.borrow().guide + if back { n - 1 } else { 1 }) % n);
            select_guide(h, tab);
            return 0;
        }
        WM_VSCROLL | WM_HSCROLL => {
            scroll_card(
                h,
                if msg == WM_VSCROLL { SB_VERT } else { SB_HORZ },
                wp as u16 as i32,
                0,
            );
            return 0;
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            let horiz = msg == WM_MOUSEHWHEEL || wp & 4 != 0;
            if delta != 0 {
                scroll_card(
                    h,
                    if horiz { SB_HORZ } else { SB_VERT },
                    0,
                    if msg == WM_MOUSEHWHEEL { -delta } else { delta },
                );
            }
            return 0;
        }
        WM_PAINT => {
            view::paint(h, true, 0);
            return 0;
        }
        WM_PRINTCLIENT => {
            view::paint(h, true, wp as HDC);
            return 0;
        }
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
            return 0;
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            ShowWindow(h, SW_HIDE);
            return 0;
        }
        WM_DPICHANGED => {
            if lp != 0 {
                resize_area(h, true, Some(*(lp as *const RECT)));
            } else {
                resize(h, true);
            }
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

unsafe extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        crate::clip::OPEN => {
            crate::clip::dispatched(wp, lp);
            return 0;
        }
        WM_MEASUREITEM | WM_DRAWITEM if wp == 0 && view::panel::menu::handle(msg, lp) => return 1,
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            view::paint(h, false, 0);
            return 0;
        }
        WM_PRINTCLIENT => {
            view::paint(h, false, wp as HDC);
            return 0;
        }
        WM_CTLCOLOREDIT => {
            let p = view::appearance::colors(space_theme::Module::Tools);
            SetBkColor(wp as HDC, view::rgb(p.field));
            SetTextColor(wp as HDC, view::rgb(p.ink));
            SetDCBrushColor(wp as HDC, view::rgb(p.field));
            return GetStockObject(DC_BRUSH);
        }
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            let s = view::scale(h);
            let x = (lp as i16 as f64 / s) as i32;
            let y = ((lp >> 16) as i16 as f64 / s) as i32;
            let key = view::hit(x, y);
            if msg == WM_LBUTTONUP {
                if key != 0 {
                    queue(key);
                }
            } else {
                MODEL.with(|model| {
                    if let Ok(mut m) = model.try_borrow_mut() {
                        if m.hover != key {
                            m.hover = key;
                            invalidate(h);
                        }
                    }
                });
            }
            return 0;
        }
        WM_SETCURSOR if lp as u16 == HTCLIENT as u16 => {
            if MODEL.with(|m| m.try_borrow().is_ok_and(|m| m.hover != 0)) {
                SetCursor(LoadCursorW(0, IDC_HAND));
                return 1;
            }
        }
        TRAY => {
            let panel = view::panel::hwnd() != 0;
            match lp as u16 as u32 {
                WM_RBUTTONUP | WM_CONTEXTMENU if panel && view::panel::space_sound::available() => {
                    view::panel::space_sound::tray()
                }
                WM_MBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU => queue(TRAY_MENU),
                WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT if panel => view::panel::tray(),
                WM_LBUTTONDBLCLK if panel => {}
                WM_LBUTTONDBLCLK => queue(if space_storage::daily_mode() {
                    HELP_ACTION
                } else {
                    SHOW
                }),
                _ => {}
            }
            return 0;
        }
        WM_CONTEXTMENU => {
            queue(view::MENU);
            return 0;
        }
        WM_QUERYENDSESSION => {
            PostMessageW(h, SESSION, ENDING_SESSION, 1);
            return 1;
        }
        WM_ENDSESSION => {
            if wp == 0 {
                PostMessageW(h, SESSION, ENDING_SESSION, 0);
            } else {
                // Mark shutdown even if we did not receive the query first.
                PostMessageW(h, SESSION, ENDING_SESSION, 1);
                queue(view::EXIT);
            }
            return 0;
        }
        WM_CLOSE => {
            if space_storage::daily_mode() {
                ShowWindow(h, SW_HIDE);
            } else {
                queue(view::EXIT);
            }
            return 0;
        }
        WM_DPICHANGED => {
            PostMessageW(h, REDRAW, 0, 0);
            return 0;
        }
        WM_ACTIVATEAPP if wp == 0 => {
            PostMessageW(h, CANCEL, 0, 0);
        }
        WM_POWERBROADCAST => {
            match wp as u32 {
                PBT_APMSUSPEND => {
                    PostMessageW(h, SESSION, SLEEPING, 1);
                }
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL => {
                    PostMessageW(h, SESSION, SLEEPING, 0);
                }
                _ => {}
            }
            return 1;
        }
        WM_WTSSESSION_CHANGE => {
            let (mask, on) = match wp as u32 {
                WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => (DISCONNECTED, 1),
                WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => (DISCONNECTED, 0),
                WTS_SESSION_LOCK => (LOCKED, 1),
                WTS_SESSION_UNLOCK => (LOCKED, 0),
                _ => return 0,
            };
            PostMessageW(h, SESSION, mask, on);
            return 0;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        _ => {}
    }
    if msg >= 0xc000 && TASKBAR.with(|n| n.get() == msg) {
        PostMessageW(h, RECREATE, 0, 0);
        return 0;
    }
    DefWindowProcW(h, msg, wp, lp)
}
const FRAME: u32 = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
unsafe fn resize(hwnd: HWND, card: bool) {
    resize_area(hwnd, card, None);
}
unsafe fn resize_area(hwnd: HWND, card: bool, suggested: Option<RECT>) {
    let mut work: RECT = zeroed();
    if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) == 0 {
        work.right = GetSystemMetrics(SM_CXSCREEN);
        work.bottom = GetSystemMetrics(SM_CYSCREEN);
    }
    if let Some(r) = suggested {
        let monitor = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        let mut m = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        if GetMonitorInfoW(monitor, &mut m) != 0 {
            work = m.rcWork;
        }
    }
    let height = if card {
        view::CARD_HEIGHT
    } else {
        view::HEIGHT
    };
    let dpi = GetDpiForWindow(hwnd).max(96);
    let mut border: RECT = zeroed();
    AdjustWindowRectExForDpi(&mut border, FRAME, 0, 0, dpi);
    let dx = border.right - border.left;
    let dy = border.bottom - border.top;
    let gap = if card { 0 } else { 24 };
    let max_w = (work.right - work.left - dx - gap).max(1);
    let max_h = (work.bottom - work.top - dy - gap).max(1);
    let s = (f64::from(dpi) / 96.)
        .min(f64::from(max_w) / view::WIDTH as f64)
        .min(f64::from(max_h) / height as f64)
        .max(if card { 0.8 } else { 0.4 });
    let width = ((s * view::WIDTH as f64).round() as i32).min(max_w) + dx;
    let height = ((s * height as f64).round() as i32).min(max_h) + dy;
    let x = if card {
        (work.right - width - 32).max(work.left)
    } else {
        work.left + (work.right - work.left - width) / 2
    };
    SetWindowPos(
        hwnd,
        0,
        x,
        work.top + (work.bottom - work.top - height) / 2,
        width,
        height,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
    if card {
        set_card_scrollbars(hwnd);
    }
}
use space_platform::{
    gdi::Object,
    window::{Icon, Menu, Window, WindowClass},
};

struct RegisteredWindow {
    window: Window,
    _class: WindowClass,
}
unsafe fn create(name: &str, title: &str, card: bool) -> Result<RegisteredWindow, String> {
    let instance = GetModuleHandleW(null());
    let class = wide(name);
    let mut wc: WNDCLASSW = zeroed();
    wc.hInstance = instance;
    wc.lpszClassName = class.as_ptr();
    wc.hCursor = LoadCursorW(0, IDC_ARROW);
    wc.hIcon = LoadIconW(instance, if card { 2usize } else { 1usize } as _);
    wc.lpfnWndProc = if card {
        Some(help_proc)
    } else {
        Some(main_proc)
    };
    let registered = WindowClass::register(&wc).map_err(|e| e.to_string())?;
    let hwnd = CreateWindowExW(
        if card { WS_EX_TOPMOST } else { 0 },
        class.as_ptr(),
        wide(title).as_ptr(),
        FRAME | if card { 0 } else { WS_MINIMIZEBOX },
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        900,
        600,
        0,
        0,
        instance,
        null(),
    );
    if hwnd == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    resize(hwnd, card);
    Ok(RegisteredWindow {
        window: Window::from_raw(hwnd),
        _class: registered,
    })
}

pub struct Frame {
    pub main: HWND,
    pub help: HWND,
    pub edit: HWND,
    pub notices: view::notice::Popup,
    _windows: [RegisteredWindow; 2],
    _richedit: space_platform::com::richedit::RichEditLibrary,
    font: Object,
    icon: Icon,
    tip: Cell<&'static str>,
}
impl Frame {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let richedit = space_platform::com::richedit::RichEditLibrary::load()
                .ok_or("无法加载 Windows RichEdit。")?;
            let main_window = create(
                MAIN,
                if space_storage::daily_mode() {
                    "SpaceTome"
                } else {
                    "SpaceTome · 隔离试用"
                },
                false,
            )?;
            let main = main_window.window.raw();
            MAIN_HWND.with(|h| h.set(main));
            TASKBAR.with(|n| n.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())));
            let help_window = create(HELP, "SpaceTome 操作表", true)?;
            let help = help_window.window.raw();
            let edit = CreateWindowExW(
                0,
                wide("RichEdit50W").as_ptr(),
                null(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | (ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL | ES_WANTRETURN) as u32,
                0,
                0,
                1,
                1,
                main,
                11,
                GetModuleHandleW(null()),
                null(),
            );
            if edit == 0 {
                return Err("创建练习输入框失败。".into());
            }
            SendMessageW(edit, WM_USER + 89, 1, 0); // EM_SETTEXTMODE, plain text
            SendMessageW(edit, WM_USER + 53, 0, 32767); // EM_EXLIMITTEXT
            let mut me = Self {
                main,
                edit,
                help,
                _windows: [help_window, main_window],
                _richedit: richedit,
                font: Object::default(),
                icon: Icon::from_raw(make_icon()),
                tip: Cell::new(""),
                notices: view::notice::Popup::new(),
            };
            me.fit();
            me.reset();
            me.tray(NIM_ADD);
            Ok(me)
        }
    }
    pub fn reset(&self) {
        unsafe {
            SetWindowTextW(self.edit, wide(view::SAMPLE).as_ptr());
            let start = view::SAMPLE
                .split("这段文字")
                .next()
                .unwrap()
                .encode_utf16()
                .count();
            SendMessageW(self.edit, EM_SETSEL, start, (start + 4) as isize);
            SendMessageW(self.edit, EM_EMPTYUNDOBUFFER, 0, 0);
        }
    }
    pub fn fit(&mut self) {
        unsafe {
            resize(self.main, false);
            let s = view::scale(self.main);
            let r = view::EDIT.rect(s);
            MoveWindow(
                self.edit,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                1,
            );
            let next = view::font(s, 19, false);
            SendMessageW(self.edit, WM_SETFONT, next.raw() as usize, 1);
            self.font = next;
        }
    }
    pub fn open(&self) {
        unsafe {
            ShowWindow(self.main, SW_RESTORE);
            SetForegroundWindow(self.main);
            SetFocus(self.edit);
        }
    }
    pub fn toggle_help(&self) {
        unsafe {
            if GetWindowLongW(self.help, GWL_STYLE) as u32 & WS_VISIBLE != 0
                && IsIconic(self.help) == 0
            {
                ShowWindow(self.help, SW_HIDE);
            } else {
                self.show_guide(0);
            }
        }
    }
    pub(crate) fn show_guide(&self, page: usize) {
        unsafe {
            MODEL.with(|m| {
                let mut m = m.borrow_mut();
                m.guide_visits.clear();
                m.guide = page;
            });
            resize(self.help, true);
            ShowWindow(self.help, SW_RESTORE);
            SetForegroundWindow(self.help);
            invalidate(self.help);
        }
    }
    pub fn refresh(&self) {
        invalidate(self.main);
        invalidate(self.help);
        view::panel::refresh();
        self.tray(NIM_MODIFY);
    }
    pub fn tray(&self, command: u32) {
        unsafe {
            if FindWindowW(wide("Shell_TrayWnd").as_ptr(), null()) == 0 {
                return;
            }
            let mut data: NOTIFYICONDATAW = zeroed();
            data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = self.main;
            data.uID = 1;
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = TRAY;
            data.hIcon = self.icon.raw();
            let name = MODEL.with(|m| {
                if m.borrow().disabled {
                    concat!("SpaceTome ", env!("CARGO_PKG_VERSION"), " · 键控已暂停")
                } else if m.borrow().desktop {
                    concat!("SpaceTome ", env!("CARGO_PKG_VERSION"))
                } else {
                    "SpaceTome · 隔离试用"
                }
            });
            if command == NIM_MODIFY && self.tip.get() == name {
                return;
            }
            bounded_text(&mut data.szTip, name);
            if Shell_NotifyIconW(command, &data) != 0 {
                self.tip.set(name);
            }
        }
    }
    pub fn host_notice(&self, notice: &space_transport::HostNotice) {
        let message = &notice.text;
        // Only modify our existing icon. A failed notification must never add
        // another icon. Private stations also use the native corner fallback.
        unsafe {
            if !space_storage::isolated_station() {
                let mut data: NOTIFYICONDATAW = zeroed();
                data.cbSize = size_of::<NOTIFYICONDATAW>() as _;
                data.hWnd = self.main;
                data.uID = 1;
                data.uFlags = NIF_INFO;
                data.dwInfoFlags = NIIF_WARNING;
                let title = wide(notice.title);
                if title.len() > data.szInfoTitle.len() {
                    return self.alert(message, true);
                }
                data.szInfoTitle[..title.len()].copy_from_slice(&title);
                bounded_text(&mut data.szInfo, message);
                if Shell_NotifyIconW(NIM_MODIFY, &data) != 0 {
                    return;
                }
            }
        }
        self.alert(message, true);
    }
    pub fn alert(&self, message: &str, warning: bool) {
        self.notices.message(message, warning);
    }
    pub(crate) fn create_menu(&self) -> Menu {
        let disabled = MODEL.with(|m| m.borrow().disabled);
        unsafe {
            let menu = Menu::popup();
            for (id, label) in [
                (SHOW, "显示练习窗口"),
                (HELP_ACTION, crate::commands::title(HELP_ACTION)),
                (
                    SPACE_NOTES_ACTION,
                    crate::commands::title(SPACE_NOTES_ACTION),
                ),
                (
                    crate::commands::SNIPPETS,
                    crate::commands::title(crate::commands::SNIPPETS),
                ),
                (
                    crate::commands::CLIP,
                    crate::commands::title(crate::commands::CLIP),
                ),
                (JILU_ACTION, crate::commands::title(JILU_ACTION)),
                (
                    crate::commands::PICK_COLOR,
                    crate::commands::title(crate::commands::PICK_COLOR),
                ),
                (
                    crate::commands::COLOR_STUDIO,
                    crate::commands::title(crate::commands::COLOR_STUDIO),
                ),
                (
                    SPACE_LAYOUT_ACTION,
                    crate::commands::title(SPACE_LAYOUT_ACTION),
                ),
                (0, ""),
                (view::APP_NETWORK, crate::commands::title(view::APP_NETWORK)),
                (view::MONITOR, crate::commands::title(view::MONITOR)),
                (
                    view::KEY_PAUSE,
                    if crate::space_input::paused() {
                        "恢复键迹记录"
                    } else {
                        "暂停键迹记录"
                    },
                ),
                (0, ""),
                (
                    view::PAUSE,
                    if disabled {
                        "恢复键控"
                    } else {
                        "暂停键控"
                    },
                ),
                (view::RELOAD, "重载快捷键和设置"),
                (0, ""),
                (view::HIDE, "隐藏练习窗口"),
                (
                    view::EXIT,
                    if space_storage::daily_mode() {
                        "退出 SpaceTome"
                    } else {
                        "退出 SpaceTome 试用版"
                    },
                ),
            ] {
                if (matches!(
                    id,
                    crate::commands::PICK_COLOR | crate::commands::COLOR_STUDIO
                )) || (space_storage::daily_mode() && matches!(id, SHOW | view::HIDE))
                    || (!space_storage::daily_mode()
                        && matches!(id, view::SAVE_STATS | view::KEY_PAUSE))
                    || (matches!(
                        id,
                        view::MONITOR
                            | view::APP_NETWORK
                            | crate::commands::CLIP
                            | crate::commands::SNIPPETS
                    ) && !space_storage::daily_mode())
                {
                    continue;
                }
                let key = u8::try_from(id)
                    .ok()
                    .filter(|k| *k != 0 && crate::commands::GLOBALS.contains(k))
                    .map(crate::shortcuts::binding_label)
                    .unwrap_or_default()
                    .replace(" + ", "＋");
                let label = if key.is_empty() {
                    label.to_string()
                } else {
                    format!("{label}　{key}")
                };
                AppendMenuW(
                    menu.raw(),
                    if id == 0 { MF_SEPARATOR } else { MF_STRING },
                    id as usize,
                    wide(&label).as_ptr(),
                );
            }
            menu
        }
    }
    pub fn menu(&self, from_tray: bool) -> u16 {
        let mut point = unsafe { zeroed() };
        let mut align = 0;
        unsafe {
            GetCursorPos(&mut point);
            if from_tray {
                // The pointer may already have moved when the shell callback is dispatched.
                if let Some(icon) = tray_icon_rect().filter(|icon| PtInRect(icon, point) == 0) {
                    point.x = icon.left + (icon.right - icon.left) / 2;
                    point.y = icon.top + (icon.bottom - icon.top) / 2;
                }
                let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as _,
                    ..zeroed()
                };
                if GetMonitorInfoW(monitor, &mut info) != 0 {
                    (point, align) = tray_anchor(point, &info);
                }
            }
        }
        if space_storage::daily_mode() && view::panel::hwnd() != 0 {
            view::panel::menu::show(point, |menu| self.track(menu, point, align))
        } else {
            // Without a left-click panel the tools still need a launch path.
            self.track(self.create_menu(), point, align)
        }
    }
    pub(crate) fn track(&self, owner: Menu, p: POINT, align: u32) -> u16 {
        unsafe {
            let menu = owner.raw();
            if menu == 0 {
                return 0;
            }
            SetForegroundWindow(self.main);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | align,
                p.x,
                p.y,
                0,
                self.main,
                null(),
            );
            PostMessageW(self.main, WM_NULL, 0, 0);
            id as u16
        }
    }
    pub fn handle_display_message(&mut self, msg: u32) -> bool {
        match msg {
            REDRAW => self.fit(),
            RECREATE => self.tray(NIM_ADD),
            _ => return false,
        }
        true
    }
}
unsafe fn make_icon() -> HICON {
    let icon = LoadImageW(
        GetModuleHandleW(null()),
        1usize as _,
        IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON),
        0,
    );
    if icon != 0 {
        return icon;
    }
    let mut pixels = [0u32; 32 * 32];
    for y in 0..32 {
        for x in 0..32 {
            let px = x.min(31 - x);
            let py = y.min(31 - y);
            if px + py < 4 {
                continue;
            }
            pixels[y * 32 + x] = if (6..=25).contains(&x) && (19..=21).contains(&y)
                || (x == 6 || x == 7 || x == 24 || x == 25) && (13..=19).contains(&y)
            {
                0xffe5e9f0
            } else if (12..=19).contains(&x) && (9..=11).contains(&y) {
                0xff88c0d0
            } else {
                0xff344c66
            };
        }
    }
    CreateIcon(
        GetModuleHandleW(null()),
        32,
        32,
        1,
        32,
        [0u8; 128].as_ptr(),
        pixels.as_ptr().cast(),
    )
}
impl Drop for Frame {
    fn drop(&mut self) {
        self.tray(NIM_DELETE);
    }
}
