//! Non-activating, click-through help for native controls. The host supplies a
//! client hit rectangle, content and palette. Layout, timing, cursor avoidance
//! and window lifetime are shared between tools.
mod arrival;
mod position;
use std::rc::Rc;
mod render;
use crate::window::{Window, WindowClass};
use position::Placement;
use std::{
    mem::{size_of, zeroed},
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{
        ClientToScreen, ScreenToClient, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HDC,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

/// Colors are 0xRRGGBB. Sizes are in the owner's logical units.
#[derive(Clone, Copy)]
pub struct Style<'a> {
    pub scale: f64,
    pub face: &'a str,
    pub size: i32,
    pub bold: bool,
    pub surface: u32,
    pub paper: bool,
    pub motion: u8,
    pub wash: Option<crate::gdi::Gradient>,
    pub border: u32,
    pub ink: u32,
    pub muted: u32,
    pub key_bg: u32,
    pub key_ink: u32,
}
#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct Content {
    pub title: String,
    pub keys: String,
    pub detail: String,
}
impl Content {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            title: label.into(),
            ..Self::default()
        }
    }
    pub fn keys(mut self, label: impl Into<String>) -> Self {
        self.keys = label.into();
        self
    }
    pub fn detail(mut self, text: impl Into<String>) -> Self {
        self.detail = text.into();
        self
    }
}
const NAME: *const u16 = windows_sys::w!("SpaceTome.HoverHint");
const BLEND: BLENDFUNCTION = BLENDFUNCTION {
    BlendOp: AC_SRC_OVER as _,
    BlendFlags: 0,
    SourceConstantAlpha: 255,
    AlphaFormat: AC_SRC_ALPHA as _,
};

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_TIMER if w == arrival::TIMER => {
            arrival::tick(h);
            0
        }
        WM_NCDESTROY | WM_SHOWWINDOW if m == WM_NCDESTROY || w == 0 => {
            arrival::stop(h);
            DefWindowProcW(h, m, w, l)
        }
        WM_NCHITTEST => HTTRANSPARENT as _,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as _,
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(h, m, w, l),
    }
}

struct Visible {
    pos: Placement,
    image: Rc<render::Image>,
    content: Content,
    bounds: (i32, i32),
}
#[derive(Default)]
pub struct Popup {
    window: Option<Window>,
    class: Option<WindowClass>,
    visible: Option<Visible>,
    pending: Option<Instant>,
    last: Option<Instant>,
}
impl Popup {
    pub fn raw(&self) -> HWND {
        self.window
            .as_ref()
            .map(Window::raw)
            .filter(|&h| unsafe { IsWindow(h) != 0 })
            .unwrap_or(0)
    }
    pub fn visible(&self) -> bool {
        self.visible.is_some() && self.raw() != 0
    }

    /// Use the actual client hit point. A queued timer must not open a hint
    /// after a leave, capture, occlusion or change of owner.
    pub fn pointer(owner: HWND) -> Option<POINT> {
        unsafe {
            let mut pt = zeroed();
            if IsWindow(owner) == 0
                || windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() != 0
                || GetCursorPos(&mut pt) == 0
                || WindowFromPoint(pt) != owner
                || ScreenToClient(owner, &mut pt) == 0
            {
                return None;
            }
            Some(pt)
        }
    }
    pub fn hide(&mut self) {
        self.pending = None;
        if self.visible.take().is_some() {
            unsafe {
                let hwnd = self.raw();
                if hwnd != 0 {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
            self.last = Some(Instant::now());
        }
    }
    pub fn cancel(&mut self, owner: HWND, timer: usize) {
        if self.pending.is_some() && unsafe { IsWindow(owner) != 0 } {
            unsafe {
                KillTimer(owner, timer);
            }
        }
        self.hide();
    }
    pub fn arm(&mut self, owner: HWND, timer: usize) {
        self.cancel(owner, timer);
        if unsafe { IsWindow(owner) == 0 } {
            return;
        }
        let quick = self
            .last
            .is_some_and(|at| at.elapsed() < Duration::from_millis(800));
        let ms = if quick { 110 } else { 350 };
        self.pending = Some(Instant::now() + Duration::from_millis(ms));
        unsafe {
            SetTimer(owner, timer, ms as _, None);
        }
    }
    pub fn ready(&mut self, owner: HWND, timer: usize) -> bool {
        if unsafe { IsWindow(owner) == 0 } {
            self.pending = None;
            return false;
        }
        unsafe {
            KillTimer(owner, timer);
        }
        let Some(at) = self.pending else {
            return false;
        };
        if let Some(left) = at.checked_duration_since(Instant::now()) {
            unsafe {
                SetTimer(owner, timer, (left.as_millis() as u32).max(10), None);
            }
            return false;
        }
        self.pending = None;
        true
    }
    fn ensure_window(&mut self, owner: HWND) -> Option<HWND> {
        let current = self.raw();
        if current != 0 {
            return Some(current);
        }
        if let Some(stale) = self.window.take() {
            stale.into_raw();
        }
        unsafe {
            let instance = GetModuleHandleW(null());
            if self.class.is_none() {
                self.class = WindowClass::shared(&WNDCLASSW {
                    hInstance: instance,
                    lpszClassName: NAME,
                    lpfnWndProc: Some(proc),
                    ..zeroed()
                })
                .ok()?;
            }
            let h = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                NAME,
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                owner,
                0,
                instance,
                null(),
            );
            if h == 0 {
                return None;
            }
            self.window = Some(Window::from_raw(h));
            Some(h)
        }
    }

    /// Both target and pointer are physical client coordinates, including
    /// offsets within non-client frames. The surface remains fixed on small
    /// mouse movements and moves only if the cursor would touch it.
    pub fn show(
        &mut self,
        owner: HWND,
        target: RECT,
        mut pointer: POINT,
        style: Style<'_>,
        content: &Content,
    ) {
        self.hide();
        unsafe {
            // Top-level owners on a non-interactive window station can have
            // WS_VISIBLE while IsWindowVisible reports a hidden desktop.
            if IsWindow(owner) == 0
                || content.title.is_empty()
                || GetWindowLongW(owner, GWL_STYLE) as u32 & WS_VISIBLE == 0
                || IsIconic(owner) != 0
                || ClientToScreen(owner, &mut pointer) == 0
            {
                return;
            }
            let Some(pos) = Placement::new(owner, target, pointer, style.scale) else {
                return;
            };
            let render = |bounds| {
                let image = render::Image::new(style, content, bounds)?;
                let point = pos.place(pointer, image.size)?;
                Some((image, point, bounds))
            };
            let Some((image, dest, bounds)) =
                render(pos.available()).or_else(|| render(pos.compact(pointer)))
            else {
                return;
            };
            let Some(hwnd) = self.ensure_window(owner) else {
                return;
            };
            if UpdateLayeredWindow(
                hwnd,
                0,
                &dest,
                &image.size,
                image.dc(),
                &POINT { x: 0, y: 0 },
                0,
                &BLEND,
                ULW_ALPHA,
            ) == 0
            {
                return;
            }
            if SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            ) == 0
            {
                return;
            }
            let image = Rc::new(image);
            arrival::begin(hwnd, &image, style);
            self.visible = Some(Visible {
                pos,
                image,
                bounds,
                content: content.clone(),
            });
        }
    }
    /// Repaint the existing layered surface without changing the delay,
    /// position, owner, z-order or focus of an already shown hint.
    pub fn recolor(&mut self, style: Style<'_>) {
        let hwnd = self.raw();
        if hwnd == 0 {
            self.visible = None;
            return;
        }
        let Some(v) = &mut self.visible else { return };
        let Some(image) = render::Image::new(style, &v.content, v.bounds) else {
            return;
        };
        if image.size.cx != v.image.size.cx || image.size.cy != v.image.size.cy {
            return;
        }
        unsafe {
            if UpdateLayeredWindow(
                hwnd,
                0,
                null(),
                &image.size,
                image.dc(),
                &POINT { x: 0, y: 0 },
                0,
                &BLEND,
                ULW_ALPHA,
            ) != 0
            {
                arrival::stop(hwnd);
                v.image = Rc::new(image);
            }
        }
    }
    pub fn moved(&mut self, owner: HWND, mut pointer: POINT) {
        let Some(v) = &self.visible else {
            return;
        };
        unsafe {
            let mut r = zeroed();
            if IsWindow(owner) == 0
                || ClientToScreen(owner, &mut pointer) == 0
                || GetWindowRect(self.raw(), &mut r) == 0
            {
                self.hide();
            } else if v.pos.obstructed(r, pointer) {
                if let Some(pt) = v.pos.place(pointer, v.image.size) {
                    SetWindowPos(
                        self.raw(),
                        0,
                        pt.x,
                        pt.y,
                        0,
                        0,
                        SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                } else {
                    self.hide();
                }
            }
        }
    }
    /// Composite the exact window surface into the owner's print DC, without
    /// reading desktop pixels. Returns its bounds in the owner's client space.
    /// # Safety
    /// The caller supplies a live, writable DC for the same UI thread.
    pub unsafe fn print(&self, owner: HWND, dc: HDC) -> Option<RECT> {
        use windows_sys::Win32::Graphics::Gdi::{GdiAlphaBlend, OffsetRect};
        let v = self.visible.as_ref()?;
        let mut r = zeroed();
        let mut origin = zeroed();
        if IsWindow(owner) == 0
            || GetWindowRect(self.raw(), &mut r) == 0
            || ClientToScreen(owner, &mut origin) == 0
        {
            return None;
        }
        OffsetRect(&mut r, -origin.x, -origin.y);
        let SIZE { cx, cy } = v.image.size;
        (GdiAlphaBlend(dc, r.left, r.top, cx, cy, v.image.dc(), 0, 0, cx, cy, BLEND) != 0)
            .then_some(r)
    }
}
