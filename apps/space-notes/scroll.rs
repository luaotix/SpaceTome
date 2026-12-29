//! RichEdit keeps its own range and line wrapping. Only its client rectangle
//! is exposed. The parent draws and handles the narrow track on each page.
use super::*;
use chrome::Vector;

pub const HELP: usize = 3;
pub const IDLE: usize = 20;
pub const NEAR: u32 = WM_APP + 58;

#[derive(Clone, Copy)]
pub struct Thumb {
    pub track: RECT,
    top: i32,
    height: i32,
    max: i32,
}
impl Thumb {
    pub(super) unsafe fn draw(self, v: &Vector, dpi: i32, size: f32, color: u32) {
        let r = self.track;
        let width = (size * dpi as f32 / 96.)
            .max(3.)
            .min((r.right - r.left - 2) as f32);
        let cx = (r.left + r.right) as f32 * 0.5;
        let y = self.top as f32 + width * 0.5;
        v.line(
            cx,
            y,
            cx,
            ((self.top + self.height) as f32 - width * 0.5).max(y),
            width,
            color,
        );
    }
    fn new(track: RECT, page: i32, extent: i32, pos: i32, minimum: i32) -> Option<Self> {
        let max = extent.saturating_sub(page);
        let length = track.bottom - track.top;
        if max <= 0 || page <= 0 || length <= 0 {
            return None;
        }
        let height = ((length as i64 * page as i64 / extent as i64) as i32)
            .max(minimum)
            .min(length);
        let top =
            track.top + (pos.clamp(0, max) as i64 * (length - height) as i64 / max as i64) as i32;
        Some(Self {
            track,
            top,
            height,
            max,
        })
    }
    pub unsafe fn editor(track: RECT, h: HWND) -> Option<Self> {
        let mut info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_POS | SIF_PAGE | SIF_RANGE,
            ..zeroed()
        };
        if GetScrollInfo(h, SB_VERT, &mut info) == 0 {
            return None;
        }
        // ES_DISABLENOSCROLL keeps the old range even when MSFTEDIT disables
        // scrolling after a resize. Do not give a short note a phantom thumb.
        let mut bar = SCROLLBARINFO {
            cbSize: size_of::<SCROLLBARINFO>() as u32,
            ..zeroed()
        };
        if GetScrollBarInfo(h, OBJID_VSCROLL, &mut bar) != 0 && bar.rgstate[0] & 1 != 0 {
            return None;
        }
        let page = track.bottom - track.top;
        Self::new(
            track,
            page,
            info.nMax.saturating_sub(info.nMin).saturating_add(1),
            info.nPos.saturating_sub(info.nMin),
            24,
        )
    }
    pub fn help(track: RECT, page: i32, max: i32, pos: i32, min: i32) -> Option<Self> {
        let length = track.bottom - track.top;
        if max <= 0 || length <= 0 || page <= 0 {
            return None;
        }
        let height = ((length as f64 * page as f64 / (page + max) as f64).round_ties_even() as i32)
            .max(min)
            .min(length);
        let top = track.top
            + ((length - height) as f64 * pos.clamp(0, max) as f64 / max as f64).round_ties_even()
                as i32;
        Some(Self {
            track,
            top,
            height,
            max,
        })
    }
    pub fn grab(self, y: i32) -> i32 {
        if (self.top..self.top + self.height).contains(&y) {
            y - self.top
        } else {
            self.height / 2
        }
    }
    pub fn position(self, y: i32, offset: i32) -> i32 {
        let travel = (self.track.bottom - self.track.top - self.height).max(1);
        let px = (y - self.track.top - offset).clamp(0, travel);
        (px as i64 * self.max as i64 / travel as i64) as i32
    }
}

#[derive(Default)]
pub struct Bars {
    pub visible: [bool; 3],
    pub drag: Option<(usize, i32)>,
    pub wheel_remainder: i32,
    pub wheel_target: Option<usize>,
}
impl App {
    pub(super) unsafe fn pulse(&mut self, i: usize) {
        if i >= 3 {
            return;
        }
        self.scroll.visible[i] = true;
        if self.hover != Some(Action::Scroll(i)) && self.scroll.drag.is_none_or(|d| d.0 != i) {
            self.later(IDLE + i, 1200);
        } else {
            KillTimer(self.h, IDLE + i);
        }
        if let Some(thumb) = self.hits.thumbs[i] {
            InvalidateRect(self.h, &thumb.track, 0);
        } else {
            self.repaint();
        }
    }
    pub(super) unsafe fn compose_scroll(
        &self,
        hits: &mut frame::Hits,
        target: Option<HDC>,
        i: usize,
        thumb: Option<Thumb>,
    ) {
        hits.thumbs[i] = thumb;
        let Some(thumb) = thumb else { return };
        let r = thumb.track;
        hits.zones.push((r, Action::Scroll(i)));
        let Some(dc) = target else { return };
        let hot =
            self.hover == Some(Action::Scroll(i)) || self.scroll.drag.is_some_and(|d| d.0 == i);
        let (size, normal) = if i == HELP {
            (
                if hot { 6. } else { 3.5 },
                skin::controls().map_or(0xc4bcb0, |p| p.rim),
            )
        } else {
            if !hot && !self.scroll.visible[i] {
                return;
            }
            (if hot { 8. } else { 3. }, skin::page().line)
        };
        if let Some(v) = Vector::new(dc) {
            thumb.draw(
                &v,
                self.dpi,
                size,
                if hot { skin::page().blue } else { normal },
            );
        }
    }
    pub(super) unsafe fn drag_thumb(&mut self, y: i32) {
        let Some((i, offset)) = self.scroll.drag else {
            return;
        };
        if self.hits.thumbs[i].is_none() {
            self.ensure_hits();
        }
        let Some(thumb) = self.hits.thumbs[i] else {
            return;
        };
        let pos = thumb.position(y, offset);
        if i == HELP {
            self.guide.scroll = pos;
        } else if let Some(file) = self.session.tab().files.get(i) {
            edit::jump(self.docs[file].h, pos);
            self.later(TIMER_SESSION, 900);
        }
        self.repaint();
    }
    pub(super) unsafe fn wheel_at(&mut self, w: usize, screen: isize) {
        let (x, y) = xy(screen);
        let mut pt = POINT { x, y };
        ScreenToClient(self.h, &mut pt);
        if pt.y >= 0 && pt.y < self.toolbar {
            self.ensure_hits();
        }
        if pt.y >= 0
            && pt.y < self.toolbar
            && (self.hits.strip.left..self.hits.strip.right).contains(&pt.x)
        {
            let delta = (w >> 16) as i16;
            if delta != 0 {
                self.hits.strip.offset = (self.hits.strip.offset - 130 * i32::from(delta.signum()))
                    .clamp(0, self.hits.strip.max_offset);
                self.hits.strip.reveal = false;
                self.set_hover(None);
                self.repaint();
            }
            return;
        }
        let width = client(self.h).right;
        let child = self
            .session
            .tab()
            .files
            .iter()
            .enumerate()
            .find_map(|(i, name)| {
                let (l, r) = self.pane_span(i, width);
                (pt.x >= l && pt.x < r).then(|| self.docs[name].h)
            })
            .unwrap_or(self.docs[&self.current_file()].h);
        self.wheel(w, child);
    }
}

// Force an allocated native bar even for a short page. This keeps the client
// width constant when a document grows past its first screen.
pub const KEEP_SCROLLBAR: u32 = 0x2000; // ES_DISABLENOSCROLL
pub unsafe fn fit(h: HWND, r: RECT, dpi: i32) {
    let width = (r.right - r.left).max(1);
    let height = (r.bottom - r.top).max(1);
    // RichEdit's actual nonclient width can differ from the system metric
    // during a DPI transition. Always clip at the measured client edge.
    let before = client(h);
    let window = rect(h);
    let native = window.right - window.left - before.right;
    let outer = width
        + if native > 0 {
            native
        } else {
            GetSystemMetricsForDpi(SM_CXVSCROLL, dpi as u32)
        };
    let resize = before.right != width || before.bottom != height;
    MoveWindow(h, r.left, r.top, outer, height, 0);
    let delta = width - client(h).right;
    if delta != 0 {
        MoveWindow(h, r.left, r.top, outer + delta, height, 0);
    }
    if resize || delta != 0 || !shown(h) {
        let region = space_platform::gdi::Object::from_raw(CreateRectRgn(0, 0, width, height));
        if region.raw() != 0 && SetWindowRgn(h, region.raw(), 0) != 0 {
            region.into_raw(); // Windows owns the region only on success.
        }
    }
    InvalidateRect(h, null(), 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrome::area;
    #[test]
    fn mouse_and_thumb_use_the_same_scroll_range() {
        let r = area(0, 44, 10, 540);
        assert!(Thumb::new(r, 496, 496, 0, 24).is_none());
        let t = Thumb::new(r, 496, 992, 248, 24).unwrap();
        assert_eq!((t.height, t.top), (248, 168));
        let grab = t.grab(200);
        assert_eq!(t.position(200, grab), 248);
        assert_eq!(t.position(0, grab), 0);
        assert_eq!(t.position(900, grab), 496);
        let long = Thumb::new(r, 496, 90_000_000, 89_999_504, 24).unwrap();
        assert_eq!(long.height, 24);
        assert_eq!(long.top + long.height, 540);
        assert_eq!(long.position(540, 0), 89_999_504);
    }
}
