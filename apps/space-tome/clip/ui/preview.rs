//! QcClip-style delayed, non-activating content preview. The owner keeps
//! keyboard focus and its original paste destination throughout the preview.
mod animation;
mod surface;
mod zoom;
use super::*;
use crate::clip::rich::Format;
use space_core::grouped;
use space_platform::{
    gdi::Paint,
    window::{Window, WindowClass},
};
use std::ptr::null;
use std::time::Instant;
use surface::Surface;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use zoom::Zoom;

/// Keep the paths themselves untouched for copy, drag and paste.
fn file_summary(entry: &Entry) -> String {
    let Some(Attachment::Files(report)) = entry.attachment.as_deref() else {
        return "仅记录文件路径".to_owned();
    };
    let mut lines = vec![];
    if report.saved > 0 || (entry.paths > 1 && report != &FileReport::default()) {
        lines.push(format!(
            "已记录 {} 个文件路径，其中 {} 张图片已独立保存",
            grouped(entry.paths),
            grouped(report.saved)
        ));
    } else if report == &FileReport::default() {
        lines.push("仅记录文件路径".to_owned());
    }
    for (count, reason) in [
        (report.too_large, "图片超过收录限制，仅记录路径"),
        (
            report.unavailable,
            "文件不可读取，或位于网络或云端，仅记录路径",
        ),
        (report.unsupported, "暂不支持此格式的图片预览，仅记录路径"),
        (report.skipped, "超出单次读取张数，仅记录路径"),
    ] {
        if count > 0 {
            lines.push(if entry.paths <= 1 {
                reason.into()
            } else {
                format!("{} 项 · {reason}", grouped(count))
            });
        }
    }
    lines.join("\n")
}

/// Keep an anchor until the reader actually scrolls. A round trip therefore
/// restores the exact wrap even if another view has no matching paragraph.
#[derive(Clone, Copy)]
struct Reading {
    format: Format,
    scroll: usize,
    max: usize,
    paragraphs: usize,
    row: usize,
    wrap: usize,
    wraps: usize,
    markdown: bool,
}
impl Reading {
    fn at(lens: &Lens) -> Option<Self> {
        let lines = &lens.flow;
        let rows = &lines.paragraphs;
        let i = rows
            .partition_point(|&(_, y)| y <= lens.scroll)
            .checked_sub(1)?;
        let (row, start) = rows[i];
        let end = rows.get(i + 1).map_or(lines.lines.len(), |r| r.1);
        Some(Self {
            format: lens.format,
            scroll: lens.scroll,
            max: lens.max_scroll(),
            paragraphs: rows.len(),
            row,
            wrap: lens.scroll - start,
            wraps: (end - start).max(1),
            markdown: lines.markdown,
        })
    }
    fn restore(&self, lens: &Lens) -> usize {
        let max = lens.max_scroll();
        if self.format == lens.format || self.scroll == 0 || max == 0 {
            return self.scroll.min(max);
        }
        if self.scroll == self.max {
            return max;
        }
        let lines = &lens.flow;
        let rows = &lines.paragraphs;
        let mapped =
            (self.markdown && lens.plain()) || (self.format == Format::Source && lines.markdown);
        if !mapped && self.paragraphs != rows.len() {
            // HTML / RTF can describe a completely different set of blocks.
            return (self.scroll * max + self.max / 2) / self.max.max(1);
        }
        let i = rows.partition_point(|&(line, _)| line < self.row);
        let Some(&(line, start)) = rows.get(i) else {
            return max;
        };
        if line != self.row {
            // A hidden fence or separator maps to the following paragraph.
            return start.min(max);
        }
        let end = rows.get(i + 1).map_or(lines.lines.len(), |r| r.1);
        let wraps = (end - start).max(1);
        let offset = (self.wrap * wraps + self.wraps / 2) / self.wraps;
        (start + offset.min(wraps - 1)).min(max)
    }
}

#[derive(Default)]
pub(super) struct Lens {
    pub playback: animation::Playback,
    window: Option<Window>,
    class: Option<WindowClass>,
    pub id: i64,
    pub format: Format,
    previous: Format,
    reading: Option<Reading>,
    pub alt_armed: bool,
    pub manual: bool,
    pub bar: scroll::Bar,
    pub scroll: usize,
    pub zoom: i32,
    plan: Option<Zoom>,
    origin: (i32, i32),
    surface: Option<Surface>,
    paper: Option<space_theme::Palette>,
    pub composite: Option<Pixels>,
    pub image_box: Option<RECT>,
    pub flow: flow::Flow,
    pub w: i32,
    pub h: i32,
}
impl Lens {
    pub fn plain(&self) -> bool {
        self.format == Format::Source
    }
    pub fn visible_lines(&self) -> usize {
        ((self.h - 140) / self.flow.height.max(1)).max(1) as usize
    }
    pub fn max_scroll(&self) -> usize {
        self.flow.lines.len().saturating_sub(self.visible_lines())
    }
    pub(super) fn zooming(&self) -> bool {
        self.plan.as_ref().is_some_and(Zoom::moving)
    }
    fn size(&self, scale: f64) -> SIZE {
        let r = B(0, 0, self.w, self.h).rect(scale);
        SIZE {
            cx: r.right,
            cy: r.bottom,
        }
    }

    fn stop(&mut self, owner: HWND) {
        if let Some(z) = &mut self.plan {
            if z.moving() {
                unsafe {
                    KillTimer(owner, window::ZOOM);
                }
                z.finish();
            }
        }
    }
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
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_LAYERED,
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
        WM_NCHITTEST => {
            if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0 {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP | WM_MOUSEMOVE => {
            with(|s| {
                if s.lens.manual {
                    let x = (l as i16 as f64 / s.s) as i32;
                    let y = ((l >> 16) as i16 as f64 / s.s) as i32;
                    if msg != WM_MOUSEMOVE {
                        s.lens.alt_armed = false;
                    }
                    match s.lens.bar.input(hwnd, s.lens.rail(), msg, w, x, y) {
                        scroll::Input::Pass => {}
                        scroll::Input::Seek(pos, _) if pos != s.lens.scroll => {
                            s.scroll_preview(pos)
                        }
                        _ => s.present_preview(),
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            with(|s| s.lens.bar.leave(hwnd));
            0
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            with(|s| {
                if s.lens.bar.dragging() {
                    s.lens.bar.reset(hwnd);
                    s.present_preview();
                }
            });
            0
        }
        WM_TIMER if w == scroll::HIDE_SCROLL => {
            with(|s| {
                if s.lens.bar.expire(hwnd) && s.lens.id != 0 {
                    s.present_preview();
                }
            });
            0
        }
        WM_MOUSEWHEEL => {
            with(|s| {
                let delta = (w >> 16) as i16;
                if s.lens.manual && !s.lens.bar.dragging() && !s.preview_wheel(delta) {
                    s.scroll_preview(s.lens.scroll.saturating_add_signed(if delta > 0 {
                        -3
                    } else {
                        3
                    }));
                }
            });
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT | WM_PRINTCLIENT => {
            let dc = Paint::begin(hwnd, if msg == WM_PRINTCLIENT { w as isize } else { 0 });
            // Layered windows are already composed. Copy exactly the same
            // pixels for WM_PRINTCLIENT and for non-layered drivers.
            with(|s| {
                if s.lens.surface.is_some() && s.lens.paper != Some(paint::theme()) {
                    s.present_preview();
                }
                if msg == WM_PRINTCLIENT
                    || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED == 0
                {
                    if let Some(frame) = &s.lens.surface {
                        frame.copy_to(dc.raw(), s.lens.size(s.s));
                    }
                }
            });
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
impl State {
    pub(super) fn close_preview(&mut self) {
        unsafe {
            KillTimer(self.hwnd(), window::PREVIEW);
            if self.lens.id == 0 {
                return;
            }
            if let Some(w) = &self.lens.window {
                self.lens.bar.reset(w.raw());
                ShowWindow(w.raw(), SW_HIDE);
            }
        }
        self.lens.playback.stop(self.hwnd());
        self.lens.playback = Default::default();
        self.lens.stop(self.hwnd());
        self.lens.plan = None;
        self.lens.surface = None;
        self.lens.paper = None;
        self.lens.composite = None;
        self.lens.image_box = None;
        self.lens.id = 0;
        self.lens.manual = false;
        self.lens.alt_armed = false;
        self.lens.reading = None;
        self.lens.flow = Default::default();
        self.history.formats = Default::default();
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
        self.lens.manual = manual;
        self.lens.previous = Format::Rendered;
        self.lens.zoom = 100;
        self.lens.scroll = 0;
        self.lens.format = Format::Rendered;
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
        let photo = image.as_ref().filter(|_| !self.lens.plain());
        let width = photo.map_or(580, |p| (p.width + 36).clamp(380, 900));
        let height = photo.map_or(650, |p| (p.height + 144).clamp(260, 880));
        let mut outer = place(work, frame, at, width, height);
        self.lens.stop(owner);
        self.lens.image_box = None;
        if let Some(p) = photo {
            self.lens
                .plan
                .get_or_insert_with(|| Zoom::new(work, outer, p.width, p.height));
        } else {
            let rich = self.history.formats.show(self.lens.format);
            let files;
            let src = if entry.kind == Kind::Files {
                files = format!("{}\n\n{}", file_summary(entry), entry.body);
                files.as_str()
            } else if !entry.body.is_empty() {
                entry.body.as_str()
            } else if !entry.link.is_empty() {
                &entry.link
            } else {
                &entry.title
            };
            let limit = src.floor_char_boundary(crate::clip::rich::PREVIEW_LIMIT.min(src.len()));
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
            self.lens.w = outer.2;
            self.lens.h = outer.3;
            self.lens.scroll = self.lens.reading.map_or_else(
                || self.lens.scroll.min(self.lens.max_scroll()),
                |r| r.restore(&self.lens),
            );
            let r = outer.rect(s);
            self.lens.origin = (r.left, r.top);
        }
        let Some(hwnd) = self.lens.ensure(owner) else {
            self.note("预览暂时不可用");
            self.close_preview();
            return;
        };
        // Hover previews must not intercept clicks in the app beneath them.
        // An explicit, scrollable preview can accept the mouse without focus.
        let interactive = self.lens.manual && photo.is_none() && self.lens.rail().is_some();
        if !interactive {
            self.lens.bar.reset(hwnd);
        }
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let next = if interactive {
                ex & !WS_EX_TRANSPARENT
            } else {
                ex | WS_EX_TRANSPARENT
            };
            if ex != next {
                SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
            }
        }
        if photo.is_some() {
            self.lens.playback.start(owner);
        } else {
            self.lens.playback.stop(owner);
            self.lens.paper = None;
        }
        self.present_preview();
    }

    fn present_preview(&mut self) {
        let Some(hwnd) = self.lens.window.as_ref().map(Window::raw) else {
            return;
        };
        let paper = paint::theme();
        let lens = &self.lens;
        if !lens.plain() {
            if let Some(plan) = &lens.plan {
                let f = plan.frame(self.s);
                // Keep fractional wheel movement, but don't repaint the same
                // pixels. Opening or switching formats clears image_box.
                let bounds = |r: RECT| (r.left, r.top, r.right, r.bottom);
                if lens.paper == Some(paper)
                    && (lens.w, lens.h) == f.size
                    && lens.origin == f.origin
                    && lens.zoom == f.percent
                    && lens.image_box.map(bounds) == Some(bounds(f.image))
                {
                    return;
                }
                (self.lens.w, self.lens.h) = f.size;
                self.lens.image_box = Some(f.image);
                self.lens.zoom = f.percent;
                self.lens.origin = f.origin;
            }
        }
        if self.lens.paper != Some(paper) {
            self.lens.composite = self
                .lens
                .playback
                .frame
                .as_ref()
                .or_else(|| self.history.detail.as_ref()?.1.as_ref())
                .and_then(|image| image.on_card(paper.card));
            self.lens.paper = Some(paper);
        }
        let size = self.lens.size(self.s);
        let ok = Surface::prepare(&mut self.lens.surface, size).is_some_and(|dc| {
            self.paint_preview(dc);
            Surface::present(hwnd, self.lens.origin, size, dc)
        });
        if !ok {
            self.close_preview();
            self.note("预览暂时不可用");
        }
    }

    fn zoom_image(&mut self, delta: i16) {
        let h = self.hwnd();
        let Some(plan) = &mut self.lens.plan else {
            return;
        };
        let motion = crate::view::appearance::resolved(space_theme::Module::Clip).motion;
        let now = Instant::now();
        let ticking = plan.moving();
        if !plan.wheel(delta, motion, now) {
            return;
        }
        if plan.moving() {
            // Don't reset the timer or redraw on every high-resolution event.
            if ticking {
                return;
            }
            if unsafe { SetTimer(h, window::ZOOM, 15, None) } == 0 {
                plan.finish();
            } else {
                plan.advance(now);
            }
        } else if ticking {
            unsafe {
                KillTimer(h, window::ZOOM);
            }
        }
        self.present_preview();
    }

    pub(super) fn zoom_tick(&mut self) {
        let Some(plan) = self.lens.plan.as_mut().filter(|p| p.moving()) else {
            return;
        };
        plan.advance(Instant::now());
        if !plan.moving() {
            unsafe {
                KillTimer(self.hwnd(), window::ZOOM);
            }
        }
        self.present_preview();
    }

    pub(super) fn switchable(&self) -> bool {
        self.lens.id != 0
            && self.history.detail.as_ref().is_some_and(|(e, image)| {
                self.lens.id == e.id
                    && (self.history.formats.has_formats()
                        || image.is_some() && (!e.body.is_empty() || !e.link.is_empty()))
            })
    }

    fn switch_format(&mut self, cycle: Option<bool>) {
        if !self.switchable() || self.lens.bar.dragging() {
            return;
        }
        let lens = &mut self.lens;
        if !lens.plain() {
            lens.previous = lens.format;
        }
        if lens.reading.is_none() && (lens.plain() || lens.plan.is_none()) {
            lens.reading = Reading::at(lens);
        }
        lens.format = match cycle {
            Some(forward) => self.history.formats.cycle(lens.format, forward),
            None if lens.plain() => lens.previous,
            None => Format::Source,
        };
        self.show_preview();
    }

    /// A tap is only known on release. Cancel on any other key, wheel,
    /// pointer press, loss of activation or replacement of the preview.
    pub(super) fn preview_alt(&mut self, msg: &MSG) -> bool {
        let alt = matches!(msg.wParam as u16, VK_MENU | VK_LMENU | VK_RMENU);
        let up = matches!(msg.message, WM_SYSKEYUP | WM_KEYUP);
        if !alt {
            self.lens.alt_armed = false;
            return false;
        }
        let active = self.switchable()
            && self.list_view()
            && !self.gestures()
            && self.menu.is_none()
            && self.editor.prompt.is_none()
            && !crate::native::is_composing(msg.hwnd);
        let solo = active
            && [VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN]
                .iter()
                .all(|&vk| unsafe { GetKeyState(vk as i32) } >= 0);
        if up {
            if std::mem::take(&mut self.lens.alt_armed) && solo {
                self.switch_format(None);
            }
        } else if msg.lParam & (1 << 30) == 0 {
            self.lens.alt_armed = solo;
        }
        // Even a cancelled tap (Ctrl+Alt+wheel, for example) must finish
        // here. DefWindowProc can turn an unmatched Alt release into
        // SC_KEYMENU and capture the next click in the system menu.
        active
    }

    pub(super) fn scroll_preview(&mut self, line: usize) {
        let scroll = line.min(self.lens.max_scroll());
        if scroll != self.lens.scroll {
            self.lens.scroll = scroll;
            self.lens.reading = None;
            if let Some(window) = &self.lens.window {
                self.lens.bar.reveal(window.raw());
            }
            self.present_preview();
        }
    }

    pub(super) fn preview_wheel(&mut self, delta: i16) -> bool {
        self.lens.alt_armed = false;
        if self.lens.id == 0
            || self.history.detail.is_none()
            || unsafe { GetKeyState(VK_CONTROL as i32) } >= 0
        {
            return false;
        }
        if unsafe { GetKeyState(VK_MENU as i32) } < 0 {
            self.switch_format(Some(delta > 0));
        } else if self.lens.plan.is_some() && !self.lens.plain() {
            self.zoom_image(delta);
        } else {
            self.scroll_preview(self.lens.scroll.saturating_add_signed(if delta > 0 {
                -3
            } else {
                3
            }));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reader(format: Format, rows: &[(usize, usize)], lines: usize, scroll: usize) -> Lens {
        Lens {
            format,
            scroll,
            h: 200,
            flow: flow::Flow {
                height: 20,
                paragraphs: rows.to_vec(),
                markdown: format == Format::Rendered,
                lines: (0..lines).map(|_| vec![]).collect(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
    #[test]
    fn switching_keeps_source_row_wrap_and_endpoints() {
        let raw = reader(
            Format::Source,
            &[(0, 0), (1, 2), (2, 3), (3, 7), (4, 15)],
            25,
            5,
        );
        let md = reader(Format::Rendered, &[(0, 0), (2, 1), (4, 3)], 12, 0);
        let reading = Reading::at(&raw).unwrap();
        assert_eq!(reading.restore(&md), 2);
        assert_eq!(reading.restore(&raw), 5);
        let mut raw = raw;
        for (from, to) in [(0, 0), (2, 1), (3, 1), (7, 3), (22, 9)] {
            raw.scroll = from;
            assert_eq!(Reading::at(&raw).unwrap().restore(&md), to);
        }
        let rich = reader(Format::Original, &[(0, 0), (1, 4)], 13, 5);
        assert_eq!(Reading::at(&rich).unwrap().restore(&raw), 11);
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
