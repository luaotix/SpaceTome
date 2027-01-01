//! Shared shell for the launcher, its embedded settings and transient views.
mod buffer;
mod editor;
pub(crate) mod launcher;
pub(crate) mod menu;
pub(crate) mod network;
mod paint;
pub(crate) mod space_sound;
#[cfg(test)]
pub(crate) use editor::fixture;
use paint::{pin, raster, symbol};
mod edges;
mod preferences;
mod print;
pub use editor::{configure, edit_key};
pub use launcher::external_settings as settings;
use preferences::{style, Style};

use super::*;
use crate::frame;
use crate::service::{Request, Service, Totals};
use chrono::Local;
use space_platform::window::{Window, WindowClass};
use std::sync::{mpsc, OnceLock};
use std::{cell::Cell, mem::size_of, ptr::null};
use windows_sys::Win32::{
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*},
};
pub const OPEN: u16 = 190;

fn modifiers() -> u32 {
    let held = |k: u16| u32::from(unsafe { GetKeyState(k as i32) } < 0);
    held(VK_MENU)
        | held(VK_CONTROL) << 1
        | held(VK_SHIFT) << 2
        | (held(VK_LWIN) | held(VK_RWIN)) << 3
}

pub(crate) fn pin_shortcut(vk: u16) -> bool {
    let binding = crate::shortcuts::pin_binding();
    vk != 0
        && binding.key_code == u32::from(vk)
        && binding.mods == modifiers()
        && !(binding.mods & 2 != 0 && unsafe { GetKeyState(VK_RMENU as i32) } < 0)
}

/// The launcher and clipboard draw their own colors, fonts and shadows, but
/// align the same chord to the same right edge in logical units.
pub(crate) fn keycap_layout(
    label: &str,
    right: i32,
    mid: i32,
    secondary: i32,
) -> impl Iterator<Item = (&str, Box2)> {
    let mut x = right;
    label.rsplit(" + ").map(move |part| {
        let width = keycap_width(part, secondary);
        x -= width;
        let area = Box2(x, mid - 15, width, 30);
        x -= 5;
        (part, area)
    })
}

#[cfg(test)]
#[test]
fn keycaps_align_to_the_right_and_follow_text_size() {
    let parts = keycap_layout("Ctrl + Shift + V", 500, 50, 17)
        .map(|(s, Box2(x, y, w, h))| (s, x, y, w, h))
        .collect::<Vec<_>>();
    assert_eq!(
        parts,
        [
            ("V", 468, 35, 32, 30),
            ("Shift", 411, 35, 52, 30),
            ("Ctrl", 360, 35, 46, 30)
        ]
    );
    let (_, Box2(x, _, w, _)) = keycap_layout("空格", 100, 50, 19).next().unwrap();
    assert_eq!((x, w), (36, 64));
    let (_, Box2(_, _, w, _)) = keycap_layout("Ctrl + Home", 500, 50, 20).next().unwrap();
    assert!(w >= 64);
}

fn keycap_width(part: &str, secondary: i32) -> i32 {
    let base = match part {
        "空格" | "Home" => 60,
        "Shift" => 52,
        "Ctrl" | "回车" | "数字" | "逗号" | "Tab" => 46,
        "Alt" => 38,
        _ if part.chars().count() >= 3 => 42,
        _ => 32,
    };
    base + (secondary - 17).max(0) * 2
}

/// Read the committed host style, not the appearance editor's preview.
pub(crate) fn color_fonts() -> space_platform::picker::Fonts {
    let st = style();
    space_platform::picker::Fonts {
        ui: typeface::resolved_name(&st.font),
        digits: typeface::resolved_name(&st.digits),
        body: st.body,
        secondary: st.secondary,
        numbers: st.numbers,
        bold: st.bold,
    }
}

// The private test desktop has its own thread input queue. No system input.
#[cfg(test)]
fn test_ctrl_d(h: HWND, shift: bool) {
    test_d(h, true, shift)
}

#[cfg(test)]
fn test_d(h: HWND, ctrl: bool, shift: bool) {
    unsafe {
        let mut prior = [0u8; 256];
        assert_ne!(GetKeyboardState(prior.as_mut_ptr()), 0);
        let mut state = [0u8; 256];
        if ctrl {
            state[VK_CONTROL as usize] = 0x80;
        }
        if shift {
            state[VK_SHIFT as usize] = 0x80;
        }
        assert_ne!(SetKeyboardState(state.as_ptr()), 0);
        for flags in [1, 1 | (1 << 30)]
            .into_iter()
            .take(if ctrl { 2 } else { 1 })
        {
            let mut msg: MSG = zeroed();
            msg.hwnd = h;
            msg.message = WM_KEYDOWN;
            msg.wParam = VK_D as usize;
            msg.lParam = flags;
            if !crate::shortcuts::routing::filter(&msg) && !launcher::filter(&msg) {
                DispatchMessageW(&msg);
            }
        }
        assert_ne!(SetKeyboardState(prior.as_ptr()), 0);
        let root = GetAncestor(h, GA_ROOT);
        assert_ne!(root, 0);
        assert_eq!(GetWindowLongW(root, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
    }
}

const W: i32 = 396;
const H: i32 = 568;
const TIMER: usize = 1;
pub const FETCH: u16 = 192;
fn number(n: Option<u64>) -> String {
    n.map_or_else(|| "—".into(), space_core::grouped)
}
thread_local! {
    static TOTALS:RefCell<Option<Totals>>=const{RefCell::new(None)};
    static WAIT:RefCell<Option<mpsc::Receiver<Option<Totals>>>>=const{RefCell::new(None)};
    static AGAIN: RefCell<Option<crate::service::Commands>> = const { RefCell::new(None) };
}
pub fn request(service: Option<&Service>) {
    if let Some(service) = service {
        request_tx(&service.sender());
    }
}
fn request_tx(service: &crate::service::Commands) {
    if hwnd() == 0 {
        return;
    }
    enqueue(service);
}
fn enqueue(service: &crate::service::Commands) {
    // Keep at most one follow-up (e.g. midnight or an explicit refresh).
    if WAIT.with(|w| w.borrow().is_some()) {
        AGAIN.with(|next| next.replace(Some(service.clone())));
        return;
    }
    let (tx, rx) = mpsc::channel();
    if service.send(Request::Panel(tx)).is_ok() {
        WAIT.with(|w| w.replace(Some(rx)));
    } else {
        read_failed();
        refresh();
    }
}
fn read_failed() {
    TOTALS.with(|v| {
        v.borrow_mut()
            .get_or_insert_with(Totals::default)
            .read_failed = true
    });
}
// A posted wake-up can arrive late, twice, or inside a native modal loop.
// Only the receiver tells us whether the current request has finished.
pub fn try_complete() {
    let ready = WAIT.with(|w| {
        let mut slot = w.borrow_mut();
        let result = match slot.as_ref()?.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Disconnected) => None,
            Err(mpsc::TryRecvError::Empty) => return None,
        };
        slot.take();
        Some(result)
    });
    let Some(next) = ready else { return };
    if next.is_some() {
        TOTALS.with(|t| t.replace(next));
    } else {
        read_failed();
    }
    if let Some(service) = AGAIN.with(|next| next.take()) {
        request_tx(&service);
    }
    refresh();
}
#[cfg(test)]
pub fn example() {
    example_at(690)
}
#[cfg(test)]
pub fn with_missing_fonts(render: impl FnOnce()) {
    let old = style();
    let mut demo = old.clone();
    demo.font = "SpaceTome_missing_body".into();
    demo.digits = "SpaceTome_missing_digits".into();
    preferences::apply(demo);
    render();
    preferences::apply(old);
}
pub fn example_at(tm: usize) {
    #[cfg(test)]
    print::CLOCK.with(|s| s.set(tm));
    let mut day: [[u64; 24]; 2] = [
        [
            0, 0, 0, 0, 0, 0, 0, 0, 180, 1018, 624, 719, 338, 65, 440, 757, 534, 165, 33, 205, 453,
            581, 120, 0,
        ],
        [
            0, 0, 0, 0, 0, 0, 0, 48, 1060, 2870, 1820, 2140, 788, 240, 850, 1810, 2366, 840, 369,
            659, 1305, 1940, 704, 102,
        ],
    ];
    let mut lifetime: [[u64; 24]; 2] = [
        [
            38202, 14985, 5598, 494, 0, 0, 1976, 13832, 33098, 78545, 110654, 91554, 49893, 31616,
            46929, 92212, 119217, 94683, 37543, 26017, 50387, 94189, 95176, 53845,
        ],
        [
            132340, 79618, 19001, 6155, 0, 0, 9100, 46834, 159236, 230156, 252101, 178907, 96344,
            110528, 210754, 301076, 251566, 186133, 111063, 82964, 161644, 247017, 206739, 161912,
        ],
    ];
    for j in 0..2 {
        for h in 0..24 {
            day[j][h] = (day[j][h] * (tm.saturating_sub(h * 60).min(60)) as u64 + 30) / 60;
            lifetime[j][h] += day[j][h];
        }
    }
    let sums: [[u64; 24]; 2] = [
        [
            6908, 2688, 990, 89, 0, 0, 343, 2455, 5947, 14174, 19884, 16275, 8765, 5509, 8164,
            16136, 21050, 16855, 6714, 4651, 8966, 16668, 16776, 9476,
        ],
        [
            29424, 17745, 4199, 1344, 0, 0, 1946, 10102, 34739, 50648, 55626, 39342, 21046, 23991,
            45587, 65116, 54514, 40411, 24133, 18027, 35143, 53831, 45226, 35540,
        ],
    ];
    TOTALS.with(|t| {
        t.replace(Some(Totals {
            day: Local::now().date_naive().to_string(),
            keys: Some(lifetime[1].iter().sum()),
            chars: Some(day[0].iter().sum()),
            total_chars: Some(lifetime[0].iter().sum()),
            today_keys: Some(day[1].iter().sum()),
            clicks: [Some(3258), Some(541090)],
            writing: [Some(5621), Some(485156)],
            hours: [day, lifetime].map(|p| p.map(Some)),
            mean: sums.map(|a| Some(a.map(|n| n as f64 / 29.))),
            wind_pending: false,
            input: crate::service::InputSync::Confirmed,
            read_failed: false,
        }));
    });
}
fn label(c: &Canvas, a: Box2, s: &str, px: i32, color: u32, align: u32, bold: bool) {
    preferences::label(c, a, s, px, color, align, bold)
}
fn row_values(data: Option<&Totals>, date: &str) -> [[Option<u64>; 2]; 2] {
    let day = data.filter(|t| t.day == date);
    [
        [day.and_then(|t| t.chars), day.and_then(|t| t.today_keys)],
        [data.and_then(|t| t.total_chars), data.and_then(|t| t.keys)],
    ]
}
unsafe fn draw(h: HWND, external: HDC) {
    buffer::page(h, external, factor(h));
}
thread_local! {
    static SETTINGS:Cell<HWND>=const{Cell::new(0)};
    static HOVER:Cell<u16>=const{Cell::new(0)};
    static DOWN:Cell<u16>=const{Cell::new(0)};
    static LAST_CLICK:Cell<u64>=const{Cell::new(0)};
}
pub struct Panel {
    _launcher: launcher::Launcher,
    _space_sound: Option<Popup>,
    _network: Option<Popup>,
    _drawing: space_platform::gdiplus::Startup,
}
struct Popup {
    _window: Window,
    _class: WindowClass,
}
pub fn hwnd() -> HWND {
    launcher::hwnd()
}
pub(crate) fn settings_hwnd() -> HWND {
    SETTINGS.with(Cell::get)
}
pub fn refresh() {
    launcher::invalidate();
    let h = settings_hwnd();
    if h != 0 {
        frame::invalidate(h)
    }
}
fn factor(h: HWND) -> f64 {
    width_scale(h, W)
}
fn width_scale(h: HWND, width: i32) -> f64 {
    let mut r = unsafe { zeroed() };
    unsafe { GetClientRect(h, &mut r) };
    r.right.max(1) as f64 / width as f64
}
unsafe fn ring(c: &Canvas, a: Box2, radius: i32, color: u32) {
    if c.dc == 0 {
        return;
    }
    let r = a.rect(c.s);
    let pen = Object::from_raw(CreatePen(PS_SOLID, (1.2 * c.s).round() as i32, rgb(color)));
    let _p = Selection::select(c.dc, pen.raw());
    let _b = Selection::select(c.dc, GetStockObject(NULL_BRUSH));
    let d = (c.s * radius as f64 * 2.).round() as i32;
    RoundRect(c.dc, r.left, r.top, r.right, r.bottom, d, d);
}
unsafe fn pick(h: HWND, lp: LPARAM) -> u16 {
    let s = factor(h);
    let x = (lp as i16 as f64 / s).floor() as i32;
    let y = ((lp >> 16) as i16 as f64 / s).floor() as i32;
    editor::pick(x, y)
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if launcher::buttons(msg, wp, lp) {
        return 1;
    }
    match msg {
        WM_TIMER if wp == editor::POLL => editor::poll(h),
        editor::READY => editor::ready(h),
        WM_FONTCHANGE | WM_SETTINGCHANGE => {
            typeface::refresh();
            refresh();
        }
        WM_ERASEBKGND => return 1,
        WM_SHOWWINDOW if wp == 0 => {
            HOVER.with(|v| v.set(0));
            DOWN.with(|v| v.set(0));
        }
        WM_PRINTCLIENT | WM_PAINT => draw(h, if msg == WM_PRINTCLIENT { wp as _ } else { 0 }),
        WM_MOUSEMOVE => {
            if DOWN.with(Cell::get) != 0 && editor::pointer(h, msg, lp) {
                return 0;
            }
            let id = pick(h, lp);
            if HOVER.with(|v| v.replace(id)) != id {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
                frame::invalidate(h);
            }
            if id != 0 {
                SetCursor(LoadCursorW(0, IDC_HAND));
            }
        }
        0x02a3 => {
            HOVER.with(|v| v.set(0));
            frame::invalidate(h)
        }
        WM_LBUTTONDOWN => {
            editor::pointer(h, msg, lp);
            let id = pick(h, lp);
            if id != 0 {
                DOWN.with(|v| v.set(id));
                SetCapture(h);
                frame::invalidate(h);
            }
        }
        WM_LBUTTONUP => {
            let id = DOWN.with(|v| v.replace(0));
            let dragged = id != 0 && editor::pointer(h, msg, lp);
            if GetCapture() == h {
                ReleaseCapture();
            }
            refresh();
            if !dragged && id != 0 && id == pick(h, lp) {
                editor::click(h, id)
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            editor::pointer(h, msg, lp);
            if msg == WM_CANCELMODE && GetCapture() == h {
                ReleaseCapture();
            }
            DOWN.with(|v| v.set(0));
            refresh()
        }
        WM_CONTEXTMENU | WM_CLOSE => editor::back(h),
        WM_MOUSEWHEEL => editor::scroll((wp >> 16) as i16),
        WM_KEYDOWN => editor::key(h, wp as u16),
        WM_DESTROY => SETTINGS.with(|v| v.set(0)),
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}
pub unsafe fn create(service: Option<&Service>) -> Result<Panel, String> {
    let drawing = space_platform::gdiplus::Startup::new()?;
    Ok(Panel {
        _space_sound: space_sound::create().ok(),
        _network: network::create().ok(),
        _launcher: launcher::create(service.map(Service::sender))?,
        _drawing: drawing,
    })
}
unsafe fn popup(class_name: &str, title: &str, callback: WNDPROC) -> Result<(Popup, HWND), String> {
    create_view(class_name, title, callback, 0)
}
unsafe fn create_editor(parent: HWND) -> Result<Popup, String> {
    let (page, h) = create_view(
        "SpaceTome.SettingsPage",
        "SpaceTome · 设置",
        Some(proc),
        parent,
    )?;
    SETTINGS.with(|v| v.set(h));
    Ok(page)
}
unsafe fn create_view(
    class_name: &str,
    title: &str,
    callback: WNDPROC,
    parent: HWND,
) -> Result<(Popup, HWND), String> {
    let name = wide(class_name);
    let mut wc: WNDCLASSW = zeroed();
    wc.hInstance = GetModuleHandleW(null());
    wc.lpszClassName = name.as_ptr();
    wc.hCursor = LoadCursorW(0, IDC_ARROW);
    // The menu shadow is rectangular. The launcher supplies its own shaped edge.
    wc.style = if parent == 0 && class_name != "SpaceTome.Launcher" {
        CS_DROPSHADOW
    } else {
        0
    };
    wc.hIcon = LoadIconW(wc.hInstance, 1usize as _);
    wc.lpfnWndProc = callback;
    let class = WindowClass::register(&wc).map_err(|e| e.to_string())?;
    let h = CreateWindowExW(
        if parent == 0 { WS_EX_TOOLWINDOW } else { 0 },
        name.as_ptr(),
        wide(title).as_ptr(),
        (if parent == 0 {
            WS_POPUP
        } else {
            WS_CHILD | WS_TABSTOP
        }) | WS_CLIPCHILDREN,
        0,
        0,
        W,
        H,
        parent,
        if parent == 0 { 0 } else { 710 },
        wc.hInstance,
        null(),
    );
    if h == 0 {
        return Err("创建主面板失败".into());
    }
    Ok((
        Popup {
            _window: Window::from_raw(h),
            _class: class,
        },
        h,
    ))
}
unsafe fn place(
    h: HWND,
    pt: POINT,
    width: i32,
    logical_height: i32,
    max_height: i32,
    corner: i32,
) -> bool {
    let m = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as _;
    if GetMonitorInfoW(m, &mut mi) == 0 {
        return false;
    }
    let r = mi.rcWork;
    if r.right - r.left < 100 || r.bottom - r.top < 100 {
        return false;
    }
    // Move to the target monitor before reading its DPI. A visible panel
    // already on that monitor can resize directly without an intermediate jump.
    if MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != m {
        SetWindowPos(
            h,
            0,
            r.right - width,
            r.bottom - logical_height,
            width,
            logical_height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
    let s = (GetDpiForWindow(h).max(96) as f64 / 96. * style().scale())
        .min((r.bottom - r.top - 24) as f64 / max_height as f64)
        .min((r.right - r.left - 24) as f64 / width as f64);
    let unit = |v: i32| (v as f64 * s).round() as i32;
    let (w, height, margin) = (unit(width), unit(logical_height), unit(12));
    let x = (pt.x - w / 2)
        .min(r.right - w - margin)
        .max(r.left + margin);
    let x = if pt.x < r.left {
        r.left + margin
    } else if pt.y >= r.bottom || pt.y <= r.top {
        x
    } else {
        r.right - w - margin
    };
    let y = if pt.y <= r.top {
        r.top + margin
    } else {
        r.bottom - height - margin
    };
    round_popup(h, w, height, unit(2 * corner));
    // Mixer content can resize after focus has moved to another application.
    SetWindowPos(h, 0, x, y, w, height, SWP_NOACTIVATE | SWP_NOZORDER) != 0
}
unsafe fn round_popup(h: HWND, w: i32, height: i32, radius: i32) {
    let region = space_platform::gdi::Object::from_raw(CreateRoundRectRgn(
        0,
        0,
        w + 1,
        height + 1,
        radius,
        radius,
    ));
    if region.raw() != 0 && SetWindowRgn(h, region.raw(), 0) != 0 {
        // On success Windows takes ownership. Failure leaves it with the guard.
        region.into_raw();
    }
}
pub unsafe fn tray() {
    let now = windows_sys::Win32::System::SystemInformation::GetTickCount64();
    if now.saturating_sub(LAST_CLICK.with(Cell::get)) < GetDoubleClickTime() as u64 {
        return;
    }
    LAST_CLICK.with(|t| t.set(now));
    launcher::tray();
}

#[cfg(test)]
#[test]
fn failed_dispatch_marks_the_snapshot_and_does_not_leave_a_waiter() {
    let (tx, rx) = mpsc::channel();
    let service = crate::service::Commands::new(tx).unwrap();
    drop(rx);
    example();
    enqueue(&service);
    assert!(WAIT.with(|w| w.borrow().is_none()));
    let old = TOTALS.with(|v| v.take().unwrap());
    assert!(old.read_failed && old.keys.is_some());
}

#[test]
fn failed_refresh_keeps_last_snapshot() {
    example();
    let last = TOTALS.with(|v| v.borrow().as_ref().unwrap().keys);
    let (tx, rx) = mpsc::channel();
    tx.send(None).unwrap();
    WAIT.with(|v| v.replace(Some(rx)));
    try_complete();
    TOTALS.with(|v| {
        let old = v.take().unwrap();
        assert_eq!(old.keys, last);
        assert!(old.read_failed);
        assert!(!old.wind_pending);
        assert_eq!(old.warning(&old.day), Some("统计读取失败"));
        assert_eq!(row_values(Some(&old), "2099-01-01")[0], [None, None]);
    });
}
