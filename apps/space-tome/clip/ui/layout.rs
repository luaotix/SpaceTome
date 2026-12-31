//! Logical units only. Win32 converts the cursor once on entry and rectangles
//! once on output. Use these same rows for painting, navigation and menus.
use super::{Op, Prompt, State, B};

pub(super) const FOOTER: i32 = 38;
pub(super) const ICONS: i32 = 52;
pub(super) const DEFAULT_NAV: i32 = 148;
pub(super) const TOOL_START: usize = 6;
pub(super) const LABEL_START: usize = 12;
pub(super) const DEFAULT_CATEGORY: i32 = 156;
pub(super) const LIST_TOP: i32 = 69;
const GROUP_TOP: i32 = 61;
const GROUP_HEIGHT: i32 = 37;

pub(super) fn scale(width: i32, height: i32, dpi: u32) -> f64 {
    (dpi as f64 / 96.)
        .min(width as f64 / 460.)
        .min(height as f64 / 420.)
        .max(0.45)
}
pub(super) fn sidebar(width: i32, desired: i32) -> i32 {
    if desired < 106 || width < 524 {
        ICONS
    } else {
        desired.clamp(112, 320).min(width - 412)
    }
}
pub(super) struct HistoryLayout {
    width: i32,
    height: i32,
}
impl HistoryLayout {
    pub(super) fn menu(&self, (x, y): (i32, i32), w: i32, h: i32) -> B {
        let right = (self.width - w - 10).max(8);
        let bottom = (self.height - FOOTER - h - 6).max(10);
        let x = if x + w + 12 < self.width {
            x + 4
        } else {
            x - w
        };
        let y = if y + 3 > bottom {
            (y - h - 4).max(62)
        } else {
            y + 3
        };
        B(x.clamp(8, right), y.clamp(10, bottom), w, h)
    }
}

pub(super) fn phrase_frame(B(x, y, w, h): B) -> B {
    B(x + 25, y + 66, w - 50, h - 224)
}
pub(super) fn scope_frame(B(x, y, w, h): B) -> B {
    B(x + 14, y + 74, w - 28, h - 128)
}
pub(super) fn label_frame(B(x, y, w, _): B) -> B {
    B(x, y + 43, w, 45)
}
pub(super) fn task_frame(B(x, y, w, _): B) -> B {
    B(x, y + 119, w, 47)
}

fn inset(B(x, y, w, h): B, dx: i32, dy: i32) -> B {
    B(x + dx, y + dy, w - 2 * dx, h - 2 * dy)
}

impl State {
    pub(super) fn sides(&self) -> (i32, i32) {
        let a = if self.settings {
            176
        } else {
            sidebar(self.w, self.sidebar)
        };
        (a, a)
    }
    pub(super) fn history_layout(&self) -> HistoryLayout {
        HistoryLayout {
            width: self.w,
            height: self.h,
        }
    }
    pub(super) fn rows(&self) -> usize {
        self.cards
            .rows(self.history.row, self.list_bottom() - self.list_top())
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
        ((self.h - GROUP_TOP - 49) / GROUP_HEIGHT).max(1) as usize
    }
    pub(super) fn group_box(&self, index: usize) -> B {
        let margin = if self.sides().0 == ICONS { 7 } else { 9 };
        B(
            margin,
            GROUP_TOP + index as i32 * GROUP_HEIGHT,
            self.sides().0 - 2 * margin,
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
        self.w - if self.pinned { 151 } else { 48 }
    }
    pub(super) fn search_box(&self, a: i32) -> B {
        B(a + 46, 15, (self.pin_x() - a - 126).max(48), 30)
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
            Some(Prompt::Label(_) | Prompt::CollectNew) => {
                inset(label_frame(self.label_box(b)), 13, 7)
            }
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
    pub(super) fn label_box(&self, b: i32) -> B {
        let w = (self.w - b - 48).min(552);
        let h = (self.h - 120).min(320);
        B(b + (self.w - b - w) / 2, 76 + (self.h - 120 - h) / 5, w, h)
    }
    pub(super) fn task_box(&self, b: i32) -> B {
        B(b + 27, 97, self.w - b - 54, self.h - 155)
    }
    pub(super) fn list_top(&self) -> i32 {
        LIST_TOP
            + if self.history.query.source.is_some() {
                34
            } else {
                0
            }
    }
    pub(super) fn list_bottom(&self) -> i32 {
        self.h - FOOTER - if self.multiple() { 54 } else { 0 }
    }
    pub(super) fn card_width(&self) -> i32 {
        self.w - self.sides().0 - 27
    }
    pub(super) fn list_view(&self) -> bool {
        self.picker.is_none() && !self.settings && self.editor.prompt.is_none()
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
        assert_eq!(scale(460, 420, 192), 1.);
        assert_eq!(scale(760, 720, 96), 1.);
        assert_eq!(sidebar(760, 176), 176);
        assert_eq!(sidebar(460, 320), 52);
        assert_eq!(sidebar(760, 91), 52);
        assert_eq!(sidebar(524, 176), 112);
        assert_eq!(sidebar(760, 109), 112);
        assert_eq!(sidebar(1200, 555), 320);
        for w in [460, 570, 760, 1460] {
            for desired in [52, 176, 320] {
                assert!(w - sidebar(w, desired) >= 408);
            }
        }
    }
    #[test]
    fn menus_stay_inside_the_window() {
        let l = HistoryLayout {
            width: 460,
            height: 420,
        };
        for point in [(0, 0), (450, 417), (120, 200)] {
            let (x, y, w, h) = rect(l.menu(point, 264, 225));
            assert!(x >= 0 && x + w <= 460 && y >= 0 && y + h <= 420);
        }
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
