//! Logical units only. Win32 converts the cursor once on entry and rectangles
//! once on output. Use these same rows for painting, navigation and menus.
use super::{Op, Prompt, State, B};

pub(super) const FOOTER: i32 = 42;
const LIST_TOP: i32 = 139;
const ROW_HEIGHT: i32 = 78;
const GROUP_TOP: i32 = 337;
const GROUP_HEIGHT: i32 = 36;

pub(super) fn scale(width: i32, height: i32, dpi: u32) -> f64 {
    (dpi as f64 / 96.)
        .min(width as f64 / 878.)
        .min(height as f64 / 574.)
        .max(0.55)
}

fn columns(width: i32, ui: i32) -> (i32, i32) {
    let a = (if width < 1010 { 176 } else { 198 }) + (ui - 16).max(0) * 4;
    (a, a + ((width - a) * 40 / 100).clamp(306, 460))
}

pub(super) struct HistoryLayout {
    left: i32,
    split: i32,
    width: i32,
    height: i32,
}

impl HistoryLayout {
    fn new(width: i32, height: i32, ui: i32) -> Self {
        let (left, split) = columns(width, ui);
        Self {
            left,
            split,
            width,
            height,
        }
    }
    pub(super) fn rows(&self) -> usize {
        ((self.height - LIST_TOP - FOOTER) / ROW_HEIGHT).max(1) as usize
    }
    pub(super) fn row(&self, index: usize, scroll: bool) -> B {
        let left = self.left + 12;
        let edge = self.split - if scroll { 26 } else { 12 };
        B(
            left,
            LIST_TOP + index as i32 * ROW_HEIGHT,
            edge - left,
            ROW_HEIGHT - 5,
        )
    }
    pub(super) fn thumb(&self, total: usize, offset: usize) -> Option<B> {
        let rows = self.rows();
        if total <= rows {
            return None;
        }
        let range = self.height - LIST_TOP - FOOTER - 12;
        let len = (range * rows as i32 / total as i32).max(24);
        let y = ((range - len) as i64 * offset as i64 / (total - rows) as i64) as i32;
        Some(B(self.split - 13, LIST_TOP + y, 5, len))
    }
    pub(super) fn menu(&self, (x, y): (i32, i32), w: i32, h: i32) -> B {
        // Prefer the space below/above the row; toolbar menus align to the button.
        let left = if x <= self.split {
            (x + 3).min(self.split - w - 9)
        } else {
            x - w
        };
        let bottom = self.height - FOOTER - 8;
        let mut top = y + 3;
        if (self.left..self.split).contains(&x) && top >= LIST_TOP {
            let i = (top - LIST_TOP) / ROW_HEIGHT;
            let B(_, row, _, height) = self.row(i as usize, false);
            if row + height + 3 + h <= bottom {
                top = row + height + 3;
            } else if row - h - 3 >= 80 {
                top = row - h - 3;
            }
        }
        B(
            left.clamp(10, self.width - w - 10),
            top.clamp(80, (bottom - h).max(80)),
            w,
            h,
        )
    }
}

pub(super) fn phrase_frame(B(x, y, w, h): B) -> B {
    B(x + 25, y + 66, w - 50, h - 224)
}
pub(super) fn scope_frame(B(x, y, w, h): B) -> B {
    B(x + 14, y + 74, w - 28, h - 128)
}
pub(super) fn task_frame(B(x, y, w, _): B) -> B {
    B(x, y + 119, w, 47)
}

fn inset(B(x, y, w, h): B, dx: i32, dy: i32) -> B {
    B(x + dx, y + dy, w - 2 * dx, h - 2 * dy)
}

impl State {
    pub(super) fn sides(&self) -> (i32, i32) {
        columns(self.w, self.style.ui)
    }
    pub(super) fn history_layout(&self) -> HistoryLayout {
        HistoryLayout::new(self.w, self.h, self.style.ui)
    }
    pub(super) fn rows(&self) -> usize {
        self.history_layout().rows()
    }

    pub(super) fn selection_anchor(&self) -> (i32, i32) {
        self.hits
            .iter()
            .find(|(_, op)| *op == Op::Select(self.history.selected))
            .map_or((self.sides().0 + 45, LIST_TOP + 1), |(b, _)| {
                (b.0 + 42, b.1 + 32)
            })
    }

    pub(super) fn group_rows(&self) -> usize {
        let footer = if self.history.query.shelf.collection() {
            70
        } else {
            14
        };
        ((self.h - GROUP_TOP - footer) / GROUP_HEIGHT).max(1) as usize
    }
    pub(super) fn group_box(&self, index: usize) -> B {
        B(
            11,
            GROUP_TOP + index as i32 * GROUP_HEIGHT,
            self.sides().0 - 22,
            GROUP_HEIGHT - 3,
        )
    }
    pub(super) fn group_thumb(&self, total: usize) -> Option<B> {
        let rows = self.group_rows();
        if total <= rows {
            return None;
        }
        let size = ((rows * rows * GROUP_HEIGHT as usize / total) as i32).max(15);
        let top = ((rows as i32 * GROUP_HEIGHT - size) * self.history.group_row as i32)
            / (total - rows) as i32;
        Some(B(self.sides().0 - 7, GROUP_TOP + top, 3, size))
    }

    pub(super) fn pin_x(&self) -> i32 {
        self.w - if self.pinned { 188 } else { 66 }
    }
    pub(super) fn search_box(&self, a: i32) -> B {
        let right = self.pin_x() - 60;
        B(a + 62, 23, (right - a - 108).min(540), 30)
    }
    pub(super) fn scope_card(&self, a: i32, exclusion: bool) -> B {
        let h = ((self.h - 172) / 2).min(257);
        B(
            a + 26,
            106 + if exclusion { h + 16 } else { 0 },
            self.w - a - 52,
            h,
        )
    }
    pub(super) fn editor_box(&self, a: i32, b: i32) -> B {
        match self.editor.prompt {
            Some(Prompt::Phrase(_)) => inset(phrase_frame(self.phrase_box(a)), 14, 14),
            Some(Prompt::Apps | Prompt::Exclude) => inset(
                scope_frame(self.scope_card(a, self.editor.prompt == Some(Prompt::Exclude))),
                10,
                8,
            ),
            _ => inset(task_frame(self.task_box(b)), 13, 8),
        }
    }
    pub(super) fn phrase_box(&self, a: i32) -> B {
        B(a + 6, 82, self.w - a - 12, self.h - 134)
    }
    pub(super) fn task_box(&self, b: i32) -> B {
        B(b + 27, 97, self.w - b - 54, self.h - 155)
    }
    pub(super) fn preview_box(&self, b: i32) -> B {
        let caption = self.item().is_some_and(|e| self.has_caption(e));
        let tags = self.item().is_some_and(|e| self.has_tags(e));
        let bottom = self.h - 167 - i32::from(caption) * 35 - i32::from(tags) * 36;
        B(b + 24, LIST_TOP, self.w - b - 48, bottom - LIST_TOP)
    }
    pub(super) fn body_box(&self, b: i32) -> B {
        inset(self.preview_box(b), 15, 14)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(B(x, y, w, h): B) -> (i32, i32, i32, i32) {
        (x, y, w, h)
    }

    #[test]
    fn narrow_and_wide_layouts_keep_the_same_logical_targets() {
        assert_eq!(scale(1756, 1148, 192), 2.);
        assert_eq!(scale(878, 574, 192), 1.);
        assert_eq!(scale(320, 200, 96), 0.55);
        assert_eq!(columns(878, 16), (176, 482));
        assert_eq!(columns(1200, 18), (206, 603));
        let layout = HistoryLayout::new(1200, 720, 16);
        assert_eq!(layout.rows(), 6);
        assert_eq!(rect(layout.row(0, false)), (210, 139, 376, 73));
        assert_eq!(rect(layout.row(5, true)), (210, 529, 362, 73));
        assert!(layout.thumb(6, 0).is_none());
        assert_eq!(rect(layout.thumb(12, 0).unwrap()), (585, 139, 5, 263));
        assert_eq!(rect(layout.thumb(12, 6).unwrap()), (585, 403, 5, 263));
        assert_eq!(HistoryLayout::new(1200, 727, 16).rows(), 7);
    }
    #[test]
    fn menus_prefer_the_list_and_avoid_the_clicked_row_when_possible() {
        let layout = HistoryLayout::new(1200, 720, 16);
        assert_eq!(
            rect(layout.menu((290, 170), 264, 296)),
            (293, 215, 264, 296)
        );
        assert_eq!(
            rect(layout.menu((510, 550), 264, 296)),
            (325, 230, 264, 296)
        );
        assert_eq!(
            rect(layout.menu((1120, 100), 264, 296)),
            (856, 103, 264, 296)
        );
        assert_eq!(rect(layout.menu((12, 5), 264, 296)), (15, 80, 264, 296));
    }
    #[test]
    fn native_edits_fit_their_painted_frames() {
        let area = B(200, 100, 650, 420);
        assert_eq!(
            rect(inset(phrase_frame(area), 14, 14)),
            (239, 180, 572, 168)
        );
        assert_eq!(rect(inset(scope_frame(area), 10, 8)), (224, 182, 602, 276));
        assert_eq!(rect(inset(task_frame(area), 13, 8)), (213, 227, 624, 31));
    }
}
