//! Scrollbar geometry is shared by paint and input. The history is paged,
//! while the preview has a measured line count. Neither needs a polling timer.
use super::*;

pub(super) const HIDE_SCROLL: usize = 572;

#[derive(Clone, Copy)]
pub(super) struct Rail {
    pub lane: B,
    pub thumb: B,
    max: usize,
}
impl Rail {
    fn new(lane: B, total: usize, visible: usize, max: usize, pos: usize) -> Option<Self> {
        if total == 0 || max == 0 || lane.3 < 28 {
            return None;
        }
        let size = ((lane.3 as usize * visible / total) as i32).clamp(25, lane.3 - 1);
        let travel = (lane.3 - size) as usize;
        let y = lane.1 + ((pos.min(max) * travel + max / 2) / max) as i32;
        Some(Self {
            lane,
            thumb: B(lane.0, y, lane.2, size),
            max,
        })
    }
    fn move_to(&mut self, y: i32) -> usize {
        let travel = self.lane.3 - self.thumb.3;
        let offset = (y - self.lane.1).clamp(0, travel);
        self.thumb.1 = self.lane.1 + offset;
        (offset as usize * self.max + travel as usize / 2) / travel as usize
    }
}
#[derive(Clone, Copy)]
struct Drag {
    rail: Rail,
    grip: i32,
}
#[derive(Default)]
pub(super) struct Bar {
    pub hover: bool,
    shown: bool,
    drag: Option<Drag>,
}
pub(super) enum Input {
    Pass,
    Repaint,
    Grab,
    Seek(usize, bool),
}
impl Bar {
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn visible(&self, rail: Option<Rail>) -> Option<Rail> {
        self.drag.map(|d| d.rail).or(rail.filter(|_| self.shown))
    }
    pub fn reveal(&mut self, h: HWND) {
        self.shown = true;
        unsafe {
            if self.hover || self.dragging() {
                KillTimer(h, HIDE_SCROLL);
            } else if SetTimer(h, HIDE_SCROLL, 900, None) == 0 {
                self.shown = false;
            }
        }
    }
    pub fn expire(&mut self, h: HWND) -> bool {
        unsafe {
            KillTimer(h, HIDE_SCROLL);
        }
        if self.hover || self.dragging() {
            return false;
        }
        std::mem::take(&mut self.shown)
    }
    pub fn leave(&mut self, h: HWND) {
        if std::mem::take(&mut self.hover) {
            self.reveal(h);
        }
    }
    pub fn reset(&mut self, h: HWND) {
        let active = self.dragging();
        *self = Self::default();
        unsafe {
            KillTimer(h, HIDE_SCROLL);
            if active && GetCapture() == h {
                ReleaseCapture();
            }
        }
    }

    pub fn input(
        &mut self,
        h: HWND,
        rail: Option<Rail>,
        msg: u32,
        flags: usize,
        x: i32,
        y: i32,
    ) -> Input {
        let Some(mut rail) = self.drag.map(|d| d.rail).or(rail) else {
            self.leave(h);
            return Input::Pass;
        };
        let over = rail.lane.hit(x, y);
        let changed = self.hover != over;
        self.hover = over;
        if over && (changed || msg == WM_LBUTTONUP) {
            track_leave(h);
        }
        if let Some(mut d) = self.drag {
            if msg == WM_LBUTTONUP || msg == WM_MOUSEMOVE && flags & 1 == 0 {
                self.drag = None;
                self.reveal(h);
                unsafe {
                    if GetCapture() == h {
                        ReleaseCapture();
                    }
                }
                if msg == WM_LBUTTONUP && d.rail.thumb.1 != y - d.grip {
                    let pos = d.rail.move_to(y - d.grip);
                    return Input::Seek(pos, pos == d.rail.max);
                }
                return Input::Grab;
            }
            if msg == WM_MOUSEMOVE && d.rail.thumb.1 != y - d.grip {
                let pos = d.rail.move_to(y - d.grip);
                self.drag = Some(d);
                return Input::Seek(pos, pos == d.rail.max);
            }
            return Input::Grab;
        }
        if over && matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
            let on_thumb = rail.thumb.hit(x, y);
            let grip = if on_thumb {
                y - rail.thumb.1
            } else {
                rail.thumb.3 / 2
            };
            let pos = rail.move_to(y - grip);
            unsafe {
                SetCapture(h);
            }
            if unsafe { GetCapture() } == h {
                self.drag = Some(Drag { rail, grip });
            }
            self.reveal(h);
            return if on_thumb {
                Input::Grab
            } else {
                Input::Seek(pos, pos == rail.max)
            };
        }
        if changed {
            self.reveal(h);
            Input::Repaint
        } else {
            Input::Pass
        }
    }
}

pub(super) fn track_leave(h: HWND) {
    // A private station has no desktop cursor. Tests supply paired messages.
    if !space_storage::isolated_station() {
        unsafe {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
        }
    }
}

impl State {
    pub(super) fn history_rail(&self) -> Option<Rail> {
        if self.information() {
            let height = self.h - 60 - layout::FOOTER;
            let limit = self.info_limit();
            return Rail::new(
                B(self.w - 15, 65, 9, height - 10),
                (height + limit) as usize,
                height as usize,
                limit as usize,
                self.prefs.offset as usize,
            );
        }
        let history = &self.history;
        if !self.list_view() || !history.loaded || history.page.total == 0 {
            return None;
        }
        let top = self.list_top();
        // Leave six logical pixels at the frame for window resizing.
        let lane = B(self.w - 15, top, 9, self.list_bottom() - top - 7);
        let total = history.page.total;
        let last = (total - 1) / PAGE * PAGE;
        // The last partial page must remain reachable, even with only one entry.
        let max = if history.query.offset == last {
            last + self.last_row()
        } else {
            last.max(total.saturating_sub(self.rows()))
        };
        Rail::new(
            lane,
            total,
            self.rows(),
            max,
            history.query.offset + history.row,
        )
    }
    pub(super) fn flash_history(&mut self) {
        if self.history_rail().is_some() {
            self.bar.reveal(self.hwnd());
        }
    }
    pub(super) fn history_pointer(&mut self, msg: u32, flags: usize, x: i32, y: i32) -> bool {
        if !self.bar.dragging()
            && (self.gestures()
                || self.menu.is_some()
                || self.batch.pending.is_some()
                || (!self.list_view() && !self.information())
                || self.controls.search_pending)
        {
            return false;
        }
        let result = self
            .bar
            .input(self.hwnd(), self.history_rail(), msg, flags, x, y);
        match result {
            Input::Pass => return false,
            Input::Repaint => {
                self.invalidate();
                return false;
            }
            _ => {}
        }
        self.hint.cancel(self.hwnd(), HINT);
        self.close_preview();
        self.cancel_collapse();
        self.hot = None;
        self.cards.hover = 0;
        if let Input::Seek(pos, bottom) = result {
            if self.information() {
                self.prefs.offset = (pos as i32).min(self.info_limit());
                self.hits.clear();
                self.invalidate();
                return true;
            }
            let end = self.history.page.total.saturating_sub(1);
            self.seek_history(if bottom { end } else { pos.min(end) });
        }
        self.invalidate();
        true
    }
}

impl preview::Lens {
    pub(super) fn rail(&self) -> Option<Rail> {
        if self.id == 0 || self.image_box.is_some() {
            return None;
        }
        Rail::new(
            B(self.w - 15, 74, 11, self.h - 140),
            self.flow.lines.len(),
            self.visible_lines(),
            self.max_scroll(),
            self.scroll,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_endpoints_and_monotonic_drag_with_a_short_last_page() {
        for (total, rows, max) in [(52, 6, 50), (12, 3, 9), (80000, 8, 79992)] {
            let mut rail = Rail::new(B(0, 69, 9, 503), total, rows, max, 0).unwrap();
            assert_eq!(rail.move_to(-300), 0);
            let mut prev = 0;
            for y in 69..=580 {
                let pos = rail.move_to(y);
                assert!(pos >= prev && pos <= max);
                prev = pos;
            }
            assert_eq!(prev, max);
            assert_eq!(rail.thumb.1 + rail.thumb.3, 572);
            assert_eq!(rail.move_to(69), 0);
        }
        assert!(Rail::new(B(0, 69, 9, 400), 3, 3, 0, 0).is_none());
    }
}
