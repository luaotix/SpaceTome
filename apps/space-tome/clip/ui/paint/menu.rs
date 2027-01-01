use super::*;
use crate::clip::ui::menu::{Actions, Command, KindOfMenu};

impl State {
    pub(super) fn action_list(&self, c: &mut Canvas, m: &Actions) {
        let b = m.bounds(self);
        let B(x, y, w, h) = b;
        let line = Actions::row_height(self);
        let capacity = m.capacity(self);
        // Native EDIT children normally paint above their parent. During a
        // menu, composite their current text into this same buffer instead.
        // A click outside then always dismisses, even over a text control.
        // A hidden single-line EDIT may return an empty WM_PRINT image.
        if !self.term().is_empty() {
            let field = self.search_box(self.sides().0);
            c.text(B(field.0, 10, field.2, 40), self.term(), 14, INK, false);
        }
        c.hits.clear();
        c.hit(B(0, 0, self.w, self.h), Op::DismissMenu);
        c.rect(B(x - 1, y + 2, w + 2, h + 2), RULE, 13);
        c.border(b, WHITE, RIM, 12);
        let desk = theme().tactile();
        if desk {
            c.rect(B(x + 10, y + 3, 1, h - 6), 0xd99c85, 0);
            c.rect(B(x + 36, y + 2, w - 72, 1), 0xfffdf1, 0);
        }
        for (i, row) in m.rows.iter().enumerate().skip(m.top).take(capacity) {
            let ry = y + 8 + (i - m.top) as i32 * line;
            let area = B(x + 7, ry + 1, w - 14, line - 2);
            let active = c.hit(area, Op::MenuItem(i)) || m.focus == Some(i);
            if desk && active && !row.destructive() {
                c.finish(area, Finish::Mint, 6);
            } else if active || row.checked {
                c.rect(
                    area,
                    if row.destructive() {
                        DANGER
                    } else if active {
                        SELECT
                    } else {
                        LIGHT
                    },
                    7,
                );
            }
            if desk && !active && !row.checked {
                c.rect(B(x + 12, ry + line - 1, w - 21, 1), 0xf1e4cf, 0);
                if i == m.top || row.divider {
                    c.finish(B(x + 1, ry + line / 2 - 3, 12, 6), Finish::Brass, 3);
                }
            }
            if row.divider && i != m.top {
                c.rect(B(x + 17, ry, w - 34, 1), RULE, 0);
            }
            let ink = if row.destructive() {
                ALERT
            } else if row.checked || active {
                TEAL
            } else {
                INK
            };
            let tint = if ink == INK { MUTED } else { ink };
            match row.command {
                Command::Tag(key)
                | Command::Run(Op::Label(key))
                | Command::Task(Prompt::Label(key)) => {
                    if let Some(i) = self.history.page.labels.iter().position(|v| v.0 == key) {
                        let surface = if active {
                            SELECT
                        } else if row.checked {
                            LIGHT
                        } else {
                            WHITE
                        };
                        c.label_badge(
                            B(x + 18, ry + line / 2 - 11, 20, 20),
                            self.badge_at(i),
                            surface,
                        );
                    }
                }
                Command::Run(Op::Groups | Op::Favorites) => c.drawer(x + 29, ry + line / 2, 10),
                _ => c.icon(B(x + 13, ry, 32, line), row.icon, 15, tint),
            }
            // Keep long key names readable with the largest UI font. Short
            // hints leave space for labels such as “移出当前分组”.
            let hint_width = if row.hint.chars().count() > 8 {
                self.style.size(12) * 6 + 5
            } else {
                79
            };
            let right = if row.hint.is_empty() {
                if row.branch() || row.checked {
                    48
                } else {
                    20
                }
            } else {
                hint_width + 25
            };
            c.text(
                B(x + 49, ry, w - 49 - right, line),
                &row.label,
                14,
                ink,
                row.checked,
            );
            if row.branch() {
                c.icon(B(x + w - 42, ry, 30, line), "\u{e76c}", 12, MUTED);
            } else if !row.hint.is_empty() {
                c.label(
                    B(x + w - 19 - hint_width, ry, hint_width, line),
                    &row.hint,
                    12,
                    if row.checked { TEAL } else { MUTED },
                    false,
                    DT_RIGHT,
                );
            } else if row.checked {
                c.icon(B(x + w - 42, ry, 30, line), "\u{e73e}", 14, TEAL);
            }
        }
        if capacity < m.rows.len() {
            let y = y + h - 44;
            c.rect(B(x + 14, y, w - 28, 1), RULE, 0);
            c.text(
                B(x + 18, y + 4, w - 108, 34),
                &format!(
                    "{}–{} / {}",
                    grouped(m.top + 1),
                    grouped(m.top + capacity),
                    grouped(m.rows.len())
                ),
                12,
                MUTED,
                false,
            );
            if m.top > 0 {
                c.glyph(
                    B(x + w - 85, y + 4, 34, 34),
                    Op::MenuPage(-(capacity as isize)),
                    "\u{e70e}",
                    MUTED,
                );
            }
            if m.top + capacity < m.rows.len() {
                c.glyph(
                    B(x + w - 46, y + 4, 34, 34),
                    Op::MenuPage(capacity as isize),
                    "\u{e70d}",
                    MUTED,
                );
            }
        }
    }
    pub(super) fn menu_hint(&self) -> &'static str {
        if self
            .menu
            .as_ref()
            .is_some_and(|m| matches!(m.kind, KindOfMenu::Groups | KindOfMenu::Slots))
        {
            "↑ ↓  选择     Enter  确认     Esc  返回"
        } else {
            "↑ ↓  选择     Enter  执行     Esc  收起菜单"
        }
    }
}
