//! QcClip-style delayed, non-activating content preview. The owner keeps
//! keyboard focus and its original paste destination throughout the preview.
use super::*;
use space_platform::{
    gdi::Paint,
    window::{Window, WindowClass},
};
use std::ptr::null;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

#[derive(Default)]
pub(super) struct Lens {
    window: Option<Window>,
    class: Option<WindowClass>,
    pub id: i64,
    pub plain: bool,
    pub scroll: usize,
    pub zoom: i32,
    pub image_box: Option<B>,
    pub flow: flow::Flow,
    pub w: i32,
    pub h: i32,
}
impl Lens {
    fn ensure(&mut self, parent: HWND) -> Option<HWND> {
        if let Some(w) = &self.window {
            return Some(w.raw());
        }
        unsafe {
            let instance = GetModuleHandleW(null());
            let name = w!("SpaceTome.Clip.Preview");
            if self.class.is_none() {
                self.class = Some(
                    WindowClass::register(&WNDCLASSW {
                        hInstance: instance,
                        lpszClassName: name,
                        lpfnWndProc: Some(proc),
                        ..zeroed()
                    })
                    .ok()?,
                );
            }
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                name,
                w!("剪藏内容预览"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                parent,
                0,
                instance,
                null(),
            );
            if hwnd == 0 {
                return None;
            }
            self.window = Some(Window::from_raw(hwnd));
            Some(hwnd)
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            space_storage::fixture::paint(hwnd, space_theme::Module::Clip, w)
        }
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT | WM_PRINTCLIENT => {
            let dc = Paint::begin(hwnd, if msg == WM_PRINTCLIENT { w as isize } else { 0 });
            with(|s| s.paint_preview(dc.raw()));
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

// Logical coordinates on the owner's monitor. Prefer the larger side.
// If the window occupies the work area, keep the preview away from the pointer.
fn place(work: B, owner: B, row: B, width: i32, height: i32) -> B {
    let B(x, y, w, h) = work;
    let right = x + w;
    let bottom = y + h;
    let max_w = (w * 4 / 5).max(1);
    let max_h = (h * 4 / 5).max(1);
    let mut pw = width.min(max_w);
    let mut ph = height.min(max_h);
    let left = owner.0 - x - 8;
    let east = right - owner.0 - owner.2 - 8;
    let mut px = row.0 + (row.2 - pw) / 2;
    let mut py = row.1 + (row.3 - ph) / 2;
    if left.max(east) >= pw.min(332) {
        pw = pw.min(left.max(east));
        px = if east >= left {
            owner.0 + owner.2 + 8
        } else {
            owner.0 - pw - 8
        };
    } else {
        let above = row.1 - y - 8;
        let below = bottom - row.1 - row.3 - 8;
        if above.max(below) >= ph.min(252) {
            ph = ph.min(above.max(below));
            py = if below >= above {
                row.1 + row.3 + 8
            } else {
                row.1 - ph - 8
            };
        } else {
            px = if row.0 + row.2 / 2 >= x + w / 2 {
                x + 10
            } else {
                right - pw - 10
            };
        }
    }
    B(px.clamp(x, right - pw), py.clamp(y, bottom - ph), pw, ph)
}
// Zoom the image and its window together. Once the adjacent strip is
// exhausted, overlap the owner (the popup is click-through) instead of
// cropping the image or letting the window extend beyond the work area.
fn zoomed(work: B, initial: B, iw: i32, ih: i32, requested: i32) -> (B, B, i32) {
    let (dw, dh) = (36, 140);
    let (aw, ah) = ((work.2 - 16).max(initial.2), (work.3 - 16).max(initial.3));
    let fit = |w: i32, h: i32| {
        ((w - dw).max(1) as f64 / iw as f64).min((h - dh).max(1) as f64 / ih as f64)
    };
    let base = fit(initial.2, initial.3);
    let limit = (fit(aw, ah) / base * 100.).floor() as i32;
    let zoom = requested.clamp(25, limit.clamp(100, 500));
    let scale = base * zoom as f64 / 100.;
    let pw = (iw as f64 * scale).round().max(1.) as i32;
    let ph = (ih as f64 * scale).round().max(1.) as i32;
    let w = (pw + dw).max(initial.2.min(380)).min(aw);
    let h = (ph + dh).max(initial.3.min(260)).min(ah);
    let x = (initial.0 + (initial.2 - w) / 2).clamp(work.0, work.0 + work.2 - w);
    let y = (initial.1 + (initial.3 - h) / 2).clamp(work.1, work.1 + work.3 - h);
    (
        B(x, y, w, h),
        B((w - pw) / 2, 74 + (h - dh - ph) / 2, pw, ph),
        zoom,
    )
}
impl State {
    pub(super) fn close_preview(&mut self) {
        unsafe {
            KillTimer(self.hwnd(), window::PREVIEW);
            if self.lens.id == 0 {
                return;
            }
            if let Some(w) = &self.lens.window {
                ShowWindow(w.raw(), SW_HIDE);
            }
        }
        self.lens.id = 0;
        self.lens.flow = Default::default();
        self.history.rich = None;
        self.history.detail = None;
        if self.history.pending_edit == 0 {
            super::super::preview(0);
        }
    }
    pub(super) fn arm_preview(&mut self) {
        let p = super::super::settings();
        if p.preview != 0 || self.gestures() || self.menu.is_some() || !self.list_view() {
            return;
        }
        if p.hover_ms == 0 {
            self.open_hover();
            return;
        }
        unsafe {
            SetTimer(self.hwnd(), window::PREVIEW, p.hover_ms, None);
        }
    }
    pub(super) fn open_hover(&mut self) {
        if self.gestures()
            || self.menu.is_some()
            || !self.list_view()
            || self.history.pending_edit > 0
            || !space_platform::activation::can_focus(
                self.hwnd(),
                cfg!(test) || space_storage::isolated_station(),
            )
        {
            return;
        }
        if let Some(Op::Select(id)) = self.hot {
            if id == self.cards.hover {
                self.preview_item(id, false);
            }
        }
    }
    pub(super) fn preview_item(&mut self, id: i64, manual: bool) {
        if id == 0 || !self.list_view() || self.history.pending_edit != 0 {
            return;
        }
        self.close_preview();
        self.lens.id = id;
        self.lens.zoom = 100;
        self.lens.scroll = 0;
        self.lens.plain = false;
        if !super::super::preview(id) {
            self.lens.id = 0;
            if manual {
                self.note("剪藏繁忙，请稍后预览")
            }
        }
    }
    pub(super) fn show_preview(&mut self) {
        let Some((entry, image)) = &self.history.detail else {
            return;
        };
        if !self.list_view() || self.lens.id != entry.id || self.menu.is_some() || !visible() {
            self.close_preview();
            return;
        }
        let row = self
            .visible_cards()
            .find(|(i, _)| self.history.page.items[*i].id == entry.id)
            .map_or(B(0, 0, self.w, 50), |v| v.1);
        let owner = self.hwnd();
        let s = self.s;
        let unit = |v: i32| (v as f64 / s).round() as i32;
        let (work, frame) = unsafe {
            let mut rect: RECT = zeroed();
            let mut monitor: MONITORINFO = zeroed();
            monitor.cbSize = size_of::<MONITORINFO>() as u32;
            if GetWindowRect(owner, &mut rect) == 0
                || GetMonitorInfoW(
                    MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                ) == 0
            {
                return;
            }
            let r = monitor.rcWork;
            (
                B(
                    unit(r.left),
                    unit(r.top),
                    unit(r.right - r.left),
                    unit(r.bottom - r.top),
                ),
                B(unit(rect.left), unit(rect.top), self.w, self.h),
            )
        };
        let at = B(frame.0 + row.0, frame.1 + row.1, row.2, row.3);
        let photo = image.as_ref().filter(|_| !self.lens.plain);
        let width = photo.map_or(580, |p| (p.width + 36).clamp(380, 900));
        let height = photo.map_or(650, |p| (p.height + 144).clamp(260, 880));
        let mut outer = place(work, frame, at, width, height);
        self.lens.image_box = None;
        if let Some(p) = photo {
            let (bounds, image_box, zoom) = zoomed(work, outer, p.width, p.height, self.lens.zoom);
            self.lens.zoom = zoom;
            self.lens.image_box = Some(image_box);
            outer = bounds;
        } else {
            let rich = if self.lens.plain {
                None
            } else {
                self.history.rich.as_ref()
            };
            let src = if !entry.body.is_empty() {
                entry.body.as_str()
            } else if !entry.link.is_empty() {
                &entry.link
            } else {
                &entry.title
            };
            let limit = src.floor_char_boundary(450000.min(src.len()));
            let mut lines = flow::Typesetter::new(self, outer.2 - 48, 8500).layout(
                &src[..limit],
                rich,
                &self.history.query.term,
                entry.kind == Kind::Link,
            );
            lines.more |= limit < src.len();
            let desired = lines.height * lines.lines.len() as i32 + 146;
            if desired < outer.3 {
                outer.1 += (outer.3 - desired) / 2;
                outer.3 = desired;
            }
            self.lens.flow = lines;
        }
        self.lens.w = outer.2;
        self.lens.h = outer.3;
        let Some(hwnd) = self.lens.ensure(owner) else {
            self.note("预览暂时不可用");
            self.close_preview();
            return;
        };
        let r = outer.rect(s);
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOP,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
            InvalidateRect(hwnd, null(), 0);
        }
    }
    pub(super) fn preview_wheel(&mut self, delta: i16) -> bool {
        if self.lens.id == 0
            || self.history.detail.is_none()
            || unsafe { GetKeyState(VK_CONTROL as i32) } >= 0
        {
            return false;
        }
        let (e, img) = self.history.detail.as_ref().unwrap();
        if unsafe { GetKeyState(VK_MENU as i32) } < 0 {
            if self.history.rich.is_some()
                || img.is_some() && (!e.body.is_empty() || !e.link.is_empty())
            {
                self.lens.plain = !self.lens.plain;
                self.lens.scroll = 0;
                self.show_preview();
            }
        } else if img.is_some() && !self.lens.plain {
            self.lens.zoom = (self.lens.zoom + if delta > 0 { 15 } else { -15 }).clamp(25, 500);
            self.show_preview();
            return true;
        } else {
            let n = ((self.lens.h - 140) / self.lens.flow.height.max(1)).max(1) as usize;
            self.lens.scroll = self
                .lens
                .scroll
                .saturating_add_signed(if delta > 0 { -3 } else { 3 })
                .min(self.lens.flow.lines.len().saturating_sub(n));
        }
        if let Some(w) = &self.lens.window {
            unsafe {
                InvalidateRect(w.raw(), null(), 0);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_grows_beyond_the_side_gap_without_cropping_or_leaving_work_area() {
        for work in [B(-1600, 0, 1600, 920), B(0, -760, 1040, 760)] {
            let initial = B(work.0, work.1 + 40, 416, 400);
            let mut prior = 0;
            for z in [100, 115, 160, 250, 500] {
                let (b, p, zoom) = zoomed(work, initial, 480, 300, z);
                assert!(b.2 >= prior && zoom <= z);
                if z == 115 {
                    assert!(b.2 > prior && b.3 > initial.3);
                }
                assert!(p.0 >= 18 && p.1 >= 74 && p.0 + p.2 <= b.2 - 18 && p.1 + p.3 <= b.3 - 66);
                assert!(
                    b.0 >= work.0
                        && b.0 + b.2 <= work.0 + work.2
                        && b.1 >= work.1
                        && b.1 + b.3 <= work.1 + work.3
                );
                prior = b.2;
            }
        }
    }
    #[test]
    fn popup_prefers_more_space_and_respects_negative_monitor_coordinates() {
        let left = B(-1600, 0, 1600, 960);
        let row = B(-790, 120, 540, 120);
        let r = place(left, B(-840, 10, 760, 720), row, 520, 680);
        assert!(r.0 + r.2 < -840 && r.0 >= -1600);
        for work in [B(0, 0, 640, 480), B(-1200, -800, 1200, 800)] {
            let r = place(work, work, work, 1200, 900);
            assert!(r.2 <= work.2 * 4 / 5 && r.3 <= work.3 * 4 / 5);
            assert!(
                r.0 >= work.0
                    && r.1 >= work.1
                    && r.0 + r.2 <= work.0 + work.2
                    && r.1 + r.3 <= work.1 + work.3
            );
        }
    }
}
