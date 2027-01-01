//! Native SpaceColor. One window, one reusable Win32 edit control, no browser runtime.
mod color;
mod draw;
mod model;
use super::LAST;
use crate::{
    native,
    view::{rgb, Box2 as B},
};
use color::{hex, Hsv};
use model::{Entry, Page, State};
use space_platform::{
    gdi::{self, motion, Object},
    picker,
    window::WindowClass,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    mem::zeroed,
    ptr::null,
    rc::Rc,
};
use windows_sys::{
    w,
    Win32::{
        Foundation::{POINT, RECT as NativeRect},
        Graphics::{
            Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{EM_SETLIMITTEXT, EM_SETREADONLY, EM_SETSEL},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
};
const CLASS: *const u16 = w!("SpaceTome.ColorStudio");
const FIXTURE: u32 = WM_APP + 504;
const COPY_TIMER: usize = 0x53434f50;
const HINT_TIMER: usize = 0x5348494e;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Settings,
    Prefix,
    Theme,
    Pin,
    Min,
    Max,
    Close,
    Page(Page),
    Book(usize),
    Tone(usize),
    Group(&'static str),
    Field(usize),
    Query,
    Name(&'static str),
    Tile(Entry),
    Copy(usize),
    Original,
    Harmony(u32),
    Favorite,
    Undo(bool),
    Sample,
    Control(usize),
    Track,
}
use Action as A;
struct Studio {
    hwnd: isize,
    edit: isize,
    picking: Cell<bool>,
    pinned: Cell<bool>,
    state: RefCell<State>,
    scene: RefCell<draw::Scene>,
    hot: Cell<Option<A>>,
    drag: Cell<Option<(A, Hsv)>>,
    editing: Cell<Option<A>>,
    edit_font: RefCell<Option<Object>>,
    brush: RefCell<Option<Object>>,
    pending: Cell<Option<u32>>,
}
thread_local! {
    static CURRENT: RefCell<Option<Rc<Studio>>> = const { RefCell::new(None) };
    static REGISTERED: OnceCell<WindowClass> = const { OnceCell::new() };
}

fn current() -> Option<Rc<Studio>> {
    CURRENT.with_borrow(Clone::clone)
}

pub(crate) fn refresh_theme() {
    if let Some(s) = current() {
        s.refresh();
    }
}
pub(crate) fn refresh_fonts() {
    refresh_theme()
}
pub(crate) fn refresh_shortcut() {
    refresh_theme()
}
pub(crate) fn shutdown() {
    if let Some(window) = current() {
        unsafe {
            DestroyWindow(window.hwnd);
        }
    }
    picker::cancel();
}

pub(super) fn open(rgb: u32, sample: Option<u32>) -> Result<(), &'static str> {
    if let Some(window) = current() {
        if !window.picking.get() {
            window.present(sample, true);
        }
        return Ok(());
    }
    let (hwnd, edit) = unsafe {
        let h = create_window()?;
        let e = CreateWindowExW(
            0,
            w!("EDIT"),
            null(),
            WS_CHILD | ES_AUTOHSCROLL as u32,
            0,
            0,
            0,
            0,
            h,
            0,
            GetModuleHandleW(null()),
            null(),
        );
        if e == 0 {
            native::clear_module_id(h);
            DestroyWindow(h);
            return Err("无法创建调色输入框。");
        }
        SendMessageW(e, EM_SETLIMITTEXT, 128, 0);
        (h, e)
    };
    let mut state = State::new(rgb);
    match super::favorites::update(&space_storage::profile(), None) {
        Ok(v) => state.saved = v,
        Err(_) => state.hint = "无法读取收藏",
    }
    let s = Rc::new(Studio {
        hwnd,
        edit,
        state: RefCell::new(state),
        pinned: Cell::new(false),
        picking: Cell::new(false),
        scene: RefCell::default(),
        hot: Cell::default(),
        drag: Cell::default(),
        editing: Cell::default(),
        edit_font: RefCell::default(),
        brush: RefCell::default(),
        pending: Cell::default(),
    });
    CURRENT.set(Some(s.clone()));
    s.present(sample, true);
    Ok(())
}

const STYLE: u32 = WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;

// Size the client, not the frame. Scale both axes together on small work areas.
unsafe fn placement(
    monitor: isize,
    suggested: Option<(&NativeRect, u32)>,
) -> Option<(i32, i32, i32, i32)> {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return None;
    }
    let r = info.rcWork;
    let dpi = suggested.map(|(_, dpi)| dpi).unwrap_or_else(|| {
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        dx
    });
    let mut frame: NativeRect = zeroed();
    if AdjustWindowRectExForDpi(&mut frame, STYLE, 0, WS_EX_TOOLWINDOW, dpi) == 0 {
        return None;
    }
    let dx = frame.right - frame.left;
    let dy = frame.bottom - frame.top;
    fit_window(
        r,
        dx,
        dy,
        dpi,
        suggested.map(|(rect, _)| (rect.left, rect.top)),
    )
}

fn fit_window(
    r: NativeRect,
    dx: i32,
    dy: i32,
    dpi: u32,
    origin: Option<(i32, i32)>,
) -> Option<(i32, i32, i32, i32)> {
    let scale = (1.25 * dpi as f64 / 96.)
        .min(f64::from(r.right - r.left - dx) / 912.)
        .min(f64::from(r.bottom - r.top - dy) / 584.);
    if scale <= 0. {
        return None;
    }
    let w = ((912. * scale).round() as i32 + dx).min(r.right - r.left);
    let h = ((584. * scale).round() as i32 + dy).min(r.bottom - r.top);
    let (x, y) = origin.unwrap_or((
        r.left + (r.right - r.left - w) / 2,
        r.top + (r.bottom - r.top - h) / 2,
    ));
    Some((
        x.clamp(r.left, r.right - w),
        y.clamp(r.top, r.bottom - h),
        w,
        h,
    ))
}

unsafe fn create_window() -> Result<isize, &'static str> {
    let instance = GetModuleHandleW(null());
    REGISTERED.with(|slot| {
        if slot.get().is_none() {
            let wc = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: CLASS,
                hIcon: LoadIconW(instance, 3usize as _),
                hCursor: LoadCursorW(0, IDC_ARROW),
                hbrBackground: (COLOR_WINDOW + 1) as isize,
                ..zeroed()
            };
            let _ = slot.set(WindowClass::register(&wc).map_err(|_| "SpaceColor 窗口注册失败。")?);
        }
        Ok::<_, &'static str>(())
    })?;
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let (x, y, width, height) = placement(monitor, None).ok_or("无法定位当前显示器。")?;
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        CLASS,
        w!("SpaceColor"),
        STYLE,
        x,
        y,
        width,
        height,
        0,
        0,
        instance,
        null(),
    );
    if hwnd == 0 {
        Err("无法创建 SpaceColor 窗口。")
    } else {
        native::module_icon(hwnd, instance, 3, "SpaceTome.SpaceColor");
        Ok(hwnd)
    }
}

impl Studio {
    fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
            // Invisible stations may omit spontaneous paints. Queue a real frame
            // after the current action releases its mutable state.
            if space_storage::isolated_station() && space_platform::activation::visible(self.hwnd) {
                PostMessageW(self.hwnd, WM_PAINT, 0, 0);
            }
        }
    }
    fn refresh(&self) {
        self.invalidate();
        unsafe {
            if space_platform::activation::visible(self.hwnd) {
                UpdateWindow(self.hwnd);
            }
            if self.editing.get().is_some() {
                self.position_edit();
            }
        }
    }
    fn note(&self, text: &'static str) {
        self.state.borrow_mut().hint = text;
        unsafe {
            SetTimer(self.hwnd, HINT_TIMER, 1400, None);
        }
        self.invalidate();
    }
    fn copy(&self, text: String) {
        self.note(if super::copy_color(&text, super::ColorSource::Studio) {
            "已复制"
        } else {
            "剪贴板正忙，请重试"
        });
    }
    fn present(&self, rgb: Option<u32>, activate: bool) {
        if let Some(value) = rgb {
            self.end_edit(false);
            self.state.borrow_mut().change(Hsv::from(value));
            LAST.set(Some(value));
        }
        unsafe {
            let hidden = GetWindowLongW(self.hwnd, GWL_STYLE) as u32 & WS_VISIBLE == 0;
            if activate {
                crate::activation::show(
                    self.hwnd,
                    crate::activation::View::Color,
                    self.pinned.get(),
                    space_platform::activation::Focus::Managed,
                );
            } else if hidden {
                crate::popup::shown(
                    self.hwnd,
                    crate::activation::View::Color,
                    crate::activation::Trace(0),
                    self.pinned.get(),
                );
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            if hidden {
                let off = 0i32;
                DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                    (&off as *const i32).cast(),
                    4,
                );
            }
        }
        self.refresh();
    }
    fn sample(&self) {
        if self.picking.get() || picker::active() {
            return;
        }
        self.picking.set(true);
        unsafe {
            // Exclude the studio's hide transition from the next DWM frame.
            let off = 1i32;
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                (&off as *const i32).cast(),
                4,
            );
            ShowWindow(self.hwnd, SW_HIDE);
        }

        let origin = crate::activation::Stamp::at(space_platform::activation::foreground());
        if let Err(error) = picker::pick_start(
            space_storage::isolated_station(),
            crate::view::panel::color_fonts(),
            super::readout(),
            picker::Target::Editor(return_to_editor),
            || origin.current(),
        ) {
            return_to_editor(None, origin.current());
            native::notify(self.hwnd, &error);
        } else if !picker::active() {
            return_to_editor(None, false);
        }
    }
    fn text(&self) -> String {
        let mut data = [0; 130];
        let n = unsafe { GetWindowTextW(self.edit, data.as_mut_ptr(), 130) };
        String::from_utf16_lossy(&data[..n as usize])
    }
    fn position_edit(&self) {
        let Some(action) = self.editing.get() else {
            return;
        };
        let (b, k, (dx, dy)) = {
            let scene = self.scene.borrow();
            let Some(&(b, _)) = scene.hits.iter().find(|(_, a)| *a == action) else {
                return;
            };
            (b, scene.k, scene.offset)
        };
        let style = crate::view::panel::color_fonts();
        let numeric = matches!(action, A::Field(_));
        let font = draw::font(&style, k, 14, if numeric { 1 } else { 0 }, false);
        let h = (22. * k).round() as i32;
        let r = B(b.0 + 5, b.1, b.2 - 10, b.3).rect(k);
        unsafe {
            SendMessageW(self.edit, WM_SETFONT, font.raw() as usize, 0);
            self.edit_font.replace(Some(font));
            SetWindowPos(
                self.edit,
                0,
                dx + r.left,
                dy + (r.top + r.bottom - h) / 2,
                r.right - r.left,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.edit, null(), 1);
        }
    }
    fn start_edit(&self, a: A) {
        let value = {
            let t = self.state.borrow();
            match a {
                A::Field(i) => t.hsv.value(i, t.prefix),
                A::Query => t.visit.query.clone(),
                A::Name(n) => n.to_owned(),
                _ => return,
            }
        };
        unsafe {
            SendMessageW(
                self.edit,
                EM_SETREADONLY,
                matches!(a, A::Name(_)) as usize,
                0,
            );
            SetWindowTextW(
                self.edit,
                value.encode_utf16().chain([0]).collect::<Vec<_>>().as_ptr(),
            );
            self.editing.set(Some(a));
            self.position_edit();
            SetFocus(self.edit);
            SendMessageW(self.edit, EM_SETSEL, 0, -1);
        }
    }
    fn apply(&self, i: usize) -> bool {
        let text = self.text();
        let Some((hsv, clipped)) = color::parse(i, &text) else {
            self.note("请检查数值格式和范围");
            return false;
        };
        self.state.borrow_mut().change(hsv);
        if clipped {
            self.note("已限制在 sRGB 色域内")
        }
        true
    }
    fn end_edit(&self, commit: bool) {
        let Some(a) = self.editing.take() else { return };
        if let A::Field(i) = a {
            if commit {
                self.apply(i);
            }
        }
        unsafe {
            if GetFocus() == self.edit {
                SetFocus(self.hwnd);
            }
            ShowWindow(self.edit, SW_HIDE);
        }
        self.invalidate();
    }
    fn flush_copy(&self) {
        unsafe {
            KillTimer(self.hwnd, COPY_TIMER);
        }
        if let Some(rgb) = self.pending.take() {
            let prefix = self.state.borrow().prefix;
            self.copy(hex(rgb, prefix));
        }
    }
    fn run(&self, action: A, double: bool) {
        if self.picking.get() {
            return;
        }
        if action != A::Pin {
            self.end_edit(true);
        }
        if !matches!(action, A::Settings | A::Pin) {
            self.state.borrow_mut().settings = false;
        }
        let book = self.state.borrow().visit.book;
        match action {
            A::Pin => unsafe {
                let hwnd = self.hwnd;
                let on = !self.pinned.get();
                self.pinned.set(on);
                let mut style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                if on {
                    style |= WS_MAXIMIZEBOX;
                } else {
                    style &= !WS_MAXIMIZEBOX;
                }
                SetWindowLongW(hwnd, GWL_STYLE, style as i32);
                crate::popup::taskbar_pin(hwnd, on);
            },
            A::Min | A::Max if self.pinned.get() => unsafe {
                ShowWindow(
                    self.hwnd,
                    if action == A::Min {
                        SW_MINIMIZE
                    } else if IsZoomed(self.hwnd) == 0 {
                        SW_MAXIMIZE
                    } else {
                        SW_RESTORE
                    },
                );
            },
            A::Close => unsafe {
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
            },
            A::Settings => {
                let mut t = self.state.borrow_mut();
                t.settings = !t.settings;
            }
            A::Prefix => {
                let mut t = self.state.borrow_mut();
                t.prefix = !t.prefix;
            }
            A::Theme => unsafe { crate::frame::queue(crate::view::APPEARANCE) },
            A::Page(page) => self.state.borrow_mut().goto(page, book),
            A::Book(i) => self.state.borrow_mut().goto(Page::Library, i),
            A::Group(g) => {
                let v = &mut self.state.borrow_mut().visit;
                v.group = if v.group == g { "" } else { g };
                v.scroll = 0;
            }
            A::Tone(i) => {
                let v = &mut self.state.borrow_mut().visit;
                v.tone = if v.tone == Some(i) { None } else { Some(i) };
                v.scroll = 0;
                v.group = "";
            }
            A::Field(_) | A::Query | A::Name(_) => self.start_edit(action),
            A::Tile(e) => {
                if double || self.state.borrow().visit.page == Page::Saved {
                    unsafe {
                        KillTimer(self.hwnd, COPY_TIMER);
                    }
                    self.pending.set(None);
                    let mut t = self.state.borrow_mut();
                    t.change(Hsv::from(e.rgb));
                    t.goto(Page::Edit, book);
                } else {
                    self.pending.set(Some(e.rgb));
                    unsafe {
                        if SetTimer(self.hwnd, COPY_TIMER, GetDoubleClickTime(), None) == 0 {
                            self.flush_copy();
                        }
                    }
                }
            }
            A::Copy(i) => {
                let value = {
                    let t = self.state.borrow();
                    t.hsv.value(i, t.prefix)
                };
                self.copy(value);
            }
            A::Original => {
                let mut t = self.state.borrow_mut();
                let c = t.original;
                t.change(Hsv::from(c));
            }
            A::Harmony(rgb) => self.state.borrow_mut().change(Hsv::from(rgb)),
            A::Favorite => {
                let key = hex(self.state.borrow().hsv.rgb(), true);
                match super::favorites::update(&space_storage::profile(), Some(&key)) {
                    Ok(v) => {
                        self.state.borrow_mut().saved = v;
                    }
                    Err(_) => self.note("收藏保存失败"),
                }
            }
            A::Undo(redo) => self.state.borrow_mut().undo(redo),
            A::Sample => self.sample(),
            _ => {}
        }
        self.invalidate();
    }
    fn drag_to(&self, x: i32, y: i32) {
        let Some((a, _)) = self.drag.get() else {
            return;
        };
        let mut t = self.state.borrow_mut();
        match a {
            A::Control(0) => {
                let dx = f64::from(x - 278);
                let dy = f64::from(331 - y);
                if dx != 0. || dy != 0. {
                    t.hsv.0 = dx.atan2(dy).to_degrees().rem_euclid(360.);
                }
                t.hsv.1 = (dx.hypot(dy) / 128.).min(1.);
            }
            A::Control(i) => {
                let fraction = ((x - 150) as f64 / 256.).clamp(0., 1.);
                if i == 1 {
                    t.hsv.1 = fraction
                } else {
                    t.hsv.2 = fraction
                }
            }
            A::Track => t.visit.scroll = self.scene.borrow().track_scroll(y),
            _ => return,
        }
        self.invalidate();
    }
    fn finish_drag(&self) {
        if let Some((A::Control(_), old)) = self.drag.take() {
            let mut t = self.state.borrow_mut();
            let new = t.hsv;
            t.hsv = old;
            t.change(new);
        }
    }
    fn key(&self, key: u16) -> bool {
        if self.picking.get() {
            return false;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
        let edit = self.editing.get();
        if key == VK_ESCAPE {
            if edit.is_some() {
                self.end_edit(false);
            } else if self.state.borrow().settings {
                self.run(A::Settings, false);
            } else {
                self.run(A::Close, false);
            }
        } else if key == VK_RETURN && edit.is_some() {
            if let Some(A::Field(i)) = edit {
                if !self.apply(i) {
                    return true;
                }
            }
            self.end_edit(false);
        } else if key == VK_TAB {
            if self.state.borrow().visit.page == Page::Edit {
                let step = if unsafe { GetKeyState(VK_SHIFT as i32) } < 0 {
                    6
                } else {
                    1
                };
                let next = if let Some(A::Field(i)) = edit {
                    (i + step) % 7
                } else {
                    0
                };
                self.run(A::Field(next), false);
            } else {
                self.run(A::Query, false);
            }
        } else if ctrl && key == 65 && edit.is_some() {
            unsafe {
                SendMessageW(self.edit, EM_SETSEL, 0, -1);
            }
        } else if ctrl && matches!(key, 89 | 90) && edit.is_none() {
            self.run(A::Undo(key == 89), false);
        } else if ctrl && key == 70 && self.state.borrow().visit.page != Page::Edit {
            self.run(A::Query, false);
        } else if edit.is_none()
            && matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN)
            && self.state.borrow().visit.page == Page::Edit
        {
            let mut t = self.state.borrow_mut();
            let mut hsv = t.hsv;
            let sign = if matches!(key, VK_UP | VK_RIGHT) {
                1.
            } else {
                -1.
            };
            let axis = match self.hot.get() {
                Some(A::Control(i)) => i,
                _ => 0,
            };
            match axis {
                1 => hsv.1 = (hsv.1 + sign * 0.01).clamp(0., 1.),
                2 => hsv.2 = (hsv.2 + sign * 0.01).clamp(0., 1.),
                _ => hsv.0 = (hsv.0 + sign).rem_euclid(360.),
            }
            t.change(hsv);
            self.invalidate();
        } else {
            return false;
        }
        true
    }
}
pub(crate) fn toggle_pin(h: isize) {
    if let Some(s) = current().filter(|s| s.hwnd == h) {
        s.run(A::Pin, false);
    }
}
pub(crate) fn filter(msg: &MSG) -> bool {
    matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
        && current()
            .is_some_and(|s| (msg.hwnd == s.hwnd || msg.hwnd == s.edit) && s.key(msg.wParam as u16))
}
fn return_to_editor(rgb: Option<u32>, activate: bool) {
    if let Some(state) = current() {
        if state.picking.replace(false) {
            state.present(rgb, activate);
        }
    }
}

unsafe extern "system" fn proc(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
    let Some(s) = current().filter(|s| s.hwnd == hwnd) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    if crate::popup::transient(hwnd, msg, wp, lp, || {
        s.end_edit(true);
        s.state.borrow_mut().settings = false;
    }) {
        return 0;
    }
    if space_platform::navigation::handle(msg, wp, lp, |direction| {
        if !s.picking.get() {
            s.end_edit(true);
            s.state.borrow_mut().navigate(matches!(
                direction,
                space_platform::navigation::Direction::Forward
            ));
            s.invalidate();
        }
    }) {
        return 1;
    }
    match msg {
        WM_PAINT | WM_PRINTCLIENT => draw::paint(
            &s,
            if msg == WM_PRINTCLIENT {
                wp as isize
            } else {
                0
            },
        ),
        WM_ERASEBKGND => return 1,
        WM_SIZE | WM_SHOWWINDOW => {
            if IsIconic(hwnd) != 0 || msg == WM_SHOWWINDOW && wp == 0 {
                motion::stop(hwnd);
            } else {
                s.refresh();
            }
        }
        WM_POWERBROADCAST | WM_SETTINGCHANGE
            if msg == WM_POWERBROADCAST || wp != SPI_SETWORKAREA as usize =>
        {
            motion::invalidate_policy();
            s.invalidate();
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_COMMAND if lp == s.edit => {
            if wp >> 16 == EN_CHANGE as usize && s.editing.get() == Some(A::Query) {
                let query = s.text();
                let v = &mut s.state.borrow_mut().visit;
                v.query = query;
                v.scroll = 0;
                v.group = "";
                s.invalidate();
            }
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC if lp == s.edit => {
            let p = draw::palette();
            SetTextColor(wp as isize, rgb(p.ink));
            SetBkColor(wp as isize, rgb(p.field));
            let brush = Object::solid(rgb(p.field));
            let handle = brush.raw();
            s.brush.replace(Some(brush));
            return handle;
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_LBUTTONUP => {
            let (x, y, hit) = s.scene.borrow().hit(lp);
            if msg == WM_LBUTTONUP {
                if s.drag.get().is_some() {
                    s.drag_to(x, y);
                    s.finish_drag();
                    ReleaseCapture();
                }
            } else if msg == WM_MOUSEMOVE {
                if s.drag.get().is_some() {
                    s.drag_to(x, y);
                } else if s.hot.replace(hit) != hit {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut track);
                    s.invalidate();
                }
                if hit.is_some() {
                    SetCursor(LoadCursorW(0, IDC_HAND));
                }
            } else if msg == WM_RBUTTONDOWN {
                if let Some(A::Name(name)) = hit {
                    s.copy(name.to_owned());
                }
            } else if let Some(a) = hit {
                if matches!(a, A::Control(_) | A::Track) {
                    s.end_edit(true);
                    SetCapture(hwnd);
                    s.hot.set(hit);
                    s.drag.set(Some((a, s.state.borrow().hsv)));
                    s.drag_to(x, y);
                } else {
                    s.run(a, msg == WM_LBUTTONDBLCLK);
                }
            } else {
                s.end_edit(true);
                if s.state.borrow().settings {
                    s.run(A::Settings, false);
                } else if y < 51 {
                    if msg == WM_LBUTTONDBLCLK {
                        s.run(A::Max, false);
                    } else {
                        let mut point = POINT {
                            x: lp as i16 as i32,
                            y: (lp >> 16) as i16 as i32,
                        };
                        ClientToScreen(hwnd, &mut point);
                        let screen = (point.x as u16 as isize) | ((point.y as u16 as isize) << 16);
                        SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, screen);
                    }
                }
            }
        }
        0x02a3 => {
            // WM_MOUSELEAVE
            if s.hot.take().is_some() {
                s.invalidate();
            }
        }
        WM_CAPTURECHANGED => s.finish_drag(),
        WM_MOUSEWHEEL => {
            if s.state.borrow().visit.page != Page::Edit {
                s.end_edit(true);
                let step = (wp >> 16) as i16 as i32;
                let v = &mut s.state.borrow_mut().visit;
                v.scroll = (v.scroll - step * 84 / 120).clamp(0, s.scene.borrow().limit);
                s.invalidate();
            }
        }
        WM_TIMER if wp == HINT_TIMER => {
            KillTimer(hwnd, wp);
            s.state.borrow_mut().hint = "";
            s.invalidate();
        }
        WM_TIMER if wp == COPY_TIMER => s.flush_copy(),
        WM_NCLBUTTONDBLCLK if wp == HTCAPTION as usize && !s.pinned.get() => return 0,
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            if s.picking.get() {
                use std::io::Write;
                let Some(path) = space_storage::fixture::target(space_theme::Module::Color, wp)
                else {
                    return 0;
                };
                if let Some((rgb, bytes)) = space_platform::picker::synthetic_lens() {
                    if std::fs::File::create_new(path.with_extension("bmp"))
                        .and_then(|mut f| f.write_all(&bytes))
                        .is_ok()
                    {
                        return rgb as isize + 1;
                    }
                }
                return 0;
            }
            let Some(path) = space_storage::fixture::target(space_theme::Module::Color, wp) else {
                return 0;
            };
            let Some((bmp, _)) = gdi::print_client(hwnd) else {
                return 0;
            };
            let Ok(img) = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp) else {
                return 0;
            };
            let Ok(mut file) = std::fs::File::create_new(path) else {
                return 0;
            };
            return img.write_to(&mut file, image::ImageFormat::Png).is_ok() as isize;
        }
        FIXTURE if space_storage::isolated_station() => {
            let a = match wp {
                1 => A::Sample,
                2 => A::Undo(false),
                3 => A::Favorite,
                4 => A::Page(Page::Library),
                6 => {
                    s.key(VK_ESCAPE);
                    return 0;
                }
                7 => {
                    s.refresh();
                    return 0;
                }
                8 => A::Page(Page::Edit),
                9 => A::Page(Page::Saved),
                10 => A::Pin,
                11 => A::Max,
                12 => A::Min,
                _ => return 0,
            };
            s.run(a, false);
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE
            if (msg != WM_SETTINGCHANGE || wp == SPI_SETWORKAREA as usize)
                && IsIconic(hwnd) == 0
                && IsZoomed(hwnd) == 0 =>
        {
            let mut old: NativeRect = zeroed();
            GetWindowRect(hwnd, &mut old);
            let (r, dpi) = if msg == WM_DPICHANGED {
                (&*(lp as *const NativeRect), (wp & 0xffff) as u32)
            } else {
                (&old, GetDpiForWindow(hwnd))
            };
            if let Some((x, y, w, h)) =
                placement(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), Some((r, dpi)))
            {
                SetWindowPos(hwnd, 0, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
            }
        }
        WM_DESTROY => {
            native::clear_module_id(hwnd);
            CURRENT.take();
            if s.picking.replace(false) {
                picker::cancel();
            }
            motion::stop(hwnd);
            if space_storage::isolated_station() {
                RemovePropW(hwnd, w!("SpaceTome.Test.ColorReady"));
            }
            RemovePropW(hwnd, w!("SpaceTome.Color.Sample"));
            RemovePropW(hwnd, w!("SpaceTome.Color.Page"));
            RemovePropW(hwnd, w!("SpaceTome.Color.Surface"));
            RemovePropW(hwnd, w!("SpaceTome.Color.Motion"));
            RemovePropW(hwnd, w!("SpaceTome.Color.Fonts"));
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[test]
fn studio_fits_small_and_negative_work_areas() {
    for dpi in [96, 120, 144, 192, 288, 480] {
        for width in 40..=2400 {
            let r = NativeRect {
                left: -2400,
                top: -70,
                right: -2400 + width,
                bottom: 651,
            };
            let (x, y, w, h) = fit_window(r, 16, 48, dpi, Some((2900, -250))).unwrap();
            assert!(
                w > 16
                    && h > 48
                    && x >= r.left
                    && y >= r.top
                    && x + w <= r.right
                    && y + h <= r.bottom
            );
        }
    }
}
