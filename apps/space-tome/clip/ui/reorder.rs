//! Reordering is an in-window drop. Keep cards and sidebar groups still until release.
//! Resolve the destination against the same variable-height rows used by paint.
use super::*;

pub(super) const EDGE_SCROLL: usize = 573;
const EDGE: i32 = 24;

#[derive(Default)]
pub(super) struct Drag {
    point: Option<(i32, i32)>,
    from_y: i32,
    pub(super) edge: i8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Gap {
    pub target: i64,
    pub after: bool,
    pub y: i32,
}

fn placement(
    rows: impl Iterator<Item = (i64, B)>,
    lifted: &[i64],
    y: i32,
    from_y: i32,
    top: i32,
    bottom: i32,
) -> Option<Gap> {
    let mut dest = None;
    for (id, B(_, t, _, h)) in rows {
        // Near the exact centre use the direction of travel, including
        // rounding at fractional DPI. Both halves share the gap between cards.
        let mid = t + h / 2;
        let after = if (y - mid).abs() <= 3 {
            y > from_y
        } else {
            y > mid
        };
        let line = if after {
            t + h + cards::GAP / 2
        } else {
            t - cards::GAP / 2
        };
        dest = Some(Gap {
            target: id,
            after,
            y: line.clamp(top + 3, bottom - 4),
        });
        if y < t + h + cards::GAP / 2 {
            break;
        }
    }
    dest.filter(|g| !lifted.contains(&g.target))
}

impl State {
    pub(super) fn can_reorder_cards(&self) -> bool {
        self.history.query.shelf == Shelf::History || self.history.query.shelf.collection()
    }

    fn over_cards(&self, x: i32, y: i32) -> bool {
        let left = self.sides().0 + 12;
        !self.batch.lifted.is_empty()
            && self.list_view()
            && self.can_reorder_cards()
            && self.history.loaded
            && self.menu.is_none()
            && (left..left + self.card_width()).contains(&x)
            && self.list_bottom() - self.list_top() > 8
            && (self.list_top()..self.list_bottom()).contains(&y)
    }

    pub(super) fn gap_at(&self, x: i32, y: i32) -> Option<Gap> {
        if !self.over_cards(x, y) {
            return None;
        }
        placement(
            self.visible_cards()
                .map(|(i, b)| (self.history.page.items[i].id, b)),
            &self.batch.lifted,
            y,
            self.batch.order.from_y,
            self.list_top(),
            self.list_bottom(),
        )
    }

    pub(super) fn insertion(&self) -> Option<Gap> {
        let (x, y) = self.batch.order.point?;
        self.gap_at(x, y)
    }

    // The two virtual views are fixed rows. Only actual label IDs may
    // appear on either side of a group drop, including the three built-ins.
    pub(super) fn label_gap_at(&self, x: i32, y: i32) -> Option<(u32, bool, i32)> {
        let from = self.batch.lifted_label?;
        if !(0..self.sides().0).contains(&x) || self.settings || self.editor.prompt.is_some() {
            return None;
        }
        let first = self.history.group_row;
        let end = self.nav_count().min(first + self.group_rows());
        let begin = first.max(layout::LABEL_START);
        if begin >= end || y < self.group_box(begin - first).1 - 2 || y >= self.h - 49 {
            return None;
        }
        for i in begin..end {
            let B(_, t, _, h) = self.group_box(i - first);
            if y < t + h + 2 || i + 1 == end {
                let id = self.history.page.labels[i - layout::LABEL_START].0;
                let middle = t + h / 2;
                let after = if (middle - y).abs() <= 2 {
                    y > self.batch.order.from_y
                } else {
                    y > middle
                };
                return (id != from).then_some((id, after, if after { t + h + 1 } else { t - 2 }));
            }
        }
        None
    }

    pub(super) fn label_insertion(&self) -> Option<(u32, bool, i32)> {
        let (x, y) = self.batch.order.point?;
        self.label_gap_at(x, y)
    }

    fn scroll_edge(&self) -> i8 {
        let Some((x, y)) = self.batch.order.point else {
            return 0;
        };
        if self.batch.lifted_label.is_some() {
            if !(0..self.sides().0).contains(&x) {
                return 0;
            }
            let first = self.history.group_row;
            let top = self.group_box(0).1;
            let B(_, y0, _, h) = self.group_box(self.group_rows() - 1);
            if first > layout::LABEL_START && (top..top + 16).contains(&y) {
                return -1;
            }
            if first + self.group_rows() < self.nav_count()
                && (y0 + h - 16..self.h - 49).contains(&y)
            {
                return 1;
            }
            return 0;
        }
        if !self.over_cards(x, y) {
            return 0;
        }
        let h = &self.history;
        if y < self.list_top() + EDGE && (h.row > 0 || h.query.offset > 0) {
            -1
        } else if y >= self.list_bottom() - EDGE
            && (h.row < self.last_row() || h.query.offset + PAGE < h.page.total)
        {
            1
        } else {
            0
        }
    }

    pub(super) fn track_reorder(&mut self, x: i32, y: i32, from_y: i32) {
        let was = (self.insertion(), self.label_insertion());
        self.batch.order.point = Some((x, y));
        self.batch.order.from_y = from_y;
        if was != (self.insertion(), self.label_insertion()) {
            self.invalidate();
        }
        self.arm_edge_scroll(false);
    }

    fn stop_edge_scroll(&mut self) {
        if self.batch.order.edge != 0 {
            unsafe {
                KillTimer(self.hwnd(), EDGE_SCROLL);
            }
            self.batch.order.edge = 0;
        }
    }

    pub(super) fn stop_reorder(&mut self) {
        self.stop_edge_scroll();
        self.batch.order.point = None;
    }

    // Give a normal drop time to finish. Only repeat while there is another
    // row at this edge. A page in flight resumes from its Listed reply.
    pub(super) fn arm_edge_scroll(&mut self, repeat: bool) {
        let step = self.scroll_edge();
        if step == self.batch.order.edge {
            return;
        }
        self.stop_edge_scroll();
        if step != 0 {
            let delay = if repeat { 150 } else { 350 };
            if unsafe { SetTimer(self.hwnd(), EDGE_SCROLL, delay, None) } != 0 {
                self.batch.order.edge = step;
            }
        }
    }

    pub(super) fn drag_scroll_tick(&mut self) {
        let step = self.batch.order.edge;
        self.stop_edge_scroll();
        if step == 0 || self.scroll_edge() != step || unsafe { GetCapture() } != self.hwnd() {
            return;
        }
        if self.batch.lifted_label.is_some() {
            self.history.group_row = self
                .history
                .group_row
                .saturating_add_signed(step as isize)
                .min(self.nav_count().saturating_sub(self.group_rows()));
            self.hits.clear();
            self.arm_edge_scroll(true);
            self.invalidate();
            return;
        }
        self.flash_history();
        let row = self
            .history
            .row
            .saturating_add_signed(step as isize)
            .min(self.last_row());
        self.hot = None;
        self.hits.clear();
        if row == self.history.row {
            self.turn(step > 0);
        } else {
            self.history.row = row;
            self.request_card();
            self.arm_edge_scroll(true);
        }
        self.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_real_row_heights_and_clips_line_at_both_edges() {
        let rows = [(2, B(0, 60, 200, 70)), (1, B(0, 138, 200, 220))];
        let at = |y, from| placement(rows.into_iter(), &[4], y, from, 60, 300);
        assert_eq!(
            at(62, 258),
            Some(Gap {
                target: 2,
                after: false,
                y: 63
            })
        );
        assert_eq!(at(95, 258), at(62, 258));
        assert_eq!(
            at(95, 20),
            Some(Gap {
                target: 2,
                after: true,
                y: 134
            })
        );
        assert_eq!(
            at(144, 20),
            Some(Gap {
                target: 1,
                after: false,
                y: 134
            })
        );
        assert_eq!(
            at(288, 20),
            Some(Gap {
                target: 1,
                after: true,
                y: 296
            })
        );
        assert_eq!(
            placement(rows.into_iter(), &[4, 1], 225, 100, 60, 300),
            None
        );
        assert_eq!(placement(std::iter::empty(), &[4], 225, 100, 60, 300), None);
    }
}
