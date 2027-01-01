//! Only visible rows are painted. Section backgrounds and the indented
//! branches use the same scrolled rows as drag, keyboard and context menus.
mod marks;
use super::*;
use space_theme::mix;

impl State {
    pub(super) fn sidebar(&self, c: &mut Canvas, a: i32) {
        let tiny = a == layout::ICONS;
        let h = self.h;
        let page = &self.history.page;
        let q = &self.history.query;
        let active = self.picker.as_ref().map(|p| p.tab);
        let compact = a < 132;
        let b = B(if a < 150 { 9 } else { 14 }, 13, 34, 34);
        let hot = c.hit(b, Op::Collapse);
        if theme().tactile() {
            c.finish(b, Finish::Teal, 9);
        } else {
            c.rect(b, if hot { TEAL } else { PRIMARY }, 10);
        }
        c.icon(b, "\u{e77f}", 19, ON_PRIMARY);
        if !tiny {
            let start = b.0 + 40;
            c.fit(
                B(start, 7, a - start - if compact { 6 } else { 36 }, 46),
                "剪藏",
                20,
                INK,
                true,
                DT_LEFT,
            );
            if !compact {
                c.glyph(B(a - 34, 15, 28, 30), Op::Collapse, "\u{e89f}", MUTED);
            }
        }

        let first = self.history.group_row;
        let end = self.nav_count().min(first + self.group_rows());
        // A single inset for storage and the three input tools. Its corners
        // stay inside the scroll viewport even when either end is offscreen.
        let tools = first.max(5)..end.min(9);
        if !tools.is_empty() {
            let B(x, y, w, _) = self.group_box(tools.start - first);
            let B(_, top, _, height) = self.group_box(tools.end - first - 1);
            let paper = mix(c.tone(BAR), c.tone(WHITE), 0.80);
            c.rect(
                B(x - 1, y + 1, w + 2, top + height - y),
                mix(paper, c.tone(RIM), 0.32),
                10,
            );
            c.rect(B(x - 1, y, w + 2, top + height - y), paper, 10);
        }
        for i in first..end {
            let (op, title, count) = match i {
                0 => (Op::History, "历史记录", Some(page.history)),
                1 => (Op::Tab(1), "文字", None),
                2 => (Op::Tab(2), "图片", None),
                3 => (Op::Tab(3), "链接", None),
                4 => (Op::Tab(4), "文件", None),
                5 => (
                    Op::Slots,
                    "独立存储",
                    Some(page.slots.iter().filter(|n| **n != 0).count()),
                ),
                6 => (Op::Tools(Tab::Emoji), "表情", None),
                7 => (Op::Tools(Tab::Symbols), "符号", None),
                8 => (Op::Tools(Tab::Kaomoji), "颜文字", None),
                9 => (Op::Favorites, "文匣", Some(page.stars)),
                10 => (Op::Important, "收藏", Some(page.important)),
                11 => (Op::Untagged, "未分类", Some(page.untagged)),
                _ => {
                    let (key, name, n) = &page.labels[i - layout::LABEL_START];
                    (Op::Label(*key), name.as_str(), Some(*n))
                }
            };
            let selected = match op {
                Op::Label(id) if self.batch.lifted_label.is_some() => {
                    self.batch.lifted_label == Some(id)
                }
                Op::Tools(tab) => active == Some(tab),
                _ if active.is_some() => false,
                Op::History => q.shelf == Shelf::History && q.kind.is_none(),
                Op::Slots => q.shelf == Shelf::Slots,
                Op::Tab(n) => {
                    q.shelf == Shelf::History
                        && q.kind
                            == Some(
                                [Kind::Text, Kind::Image, Kind::Link, Kind::Files][n as usize - 1],
                            )
                }
                Op::Favorites => q.shelf == Shelf::Favorites,
                Op::Important => q.shelf == Shelf::Important,
                Op::Untagged => q.shelf == Shelf::Untagged,
                Op::Label(key) => q.shelf == Shelf::Label(key),
                _ => false,
            };
            let row = self.group_box(i - first);
            let B(x, y, w, h) = row;
            let drop =
                self.lifting() && self.hot == Some(op) && self.drop_target(Some(op)).is_some();
            let hot = c.hit(row, op) && (!self.lifting() || drop);
            let heading = matches!(op, Op::History | Op::Favorites);
            let nested = matches!(i, 1..=4 | 10..);
            let indent = if !tiny && nested {
                if compact {
                    9
                } else {
                    16
                }
            } else {
                0
            };
            let cx = if tiny {
                a / 2
            } else {
                x + indent + if compact { 15 } else { 17 }
            };
            let cy = y + h / 2;
            let rail = x + if compact { 8 } else { 13 };
            if theme().tactile() {
                if selected || hot || heading {
                    c.finish(
                        row,
                        if selected {
                            Finish::Mint
                        } else if hot {
                            Finish::Amber
                        } else {
                            Finish::Ivory
                        },
                        7,
                    );
                }
                if !tiny && (heading || matches!(op, Op::Label(_))) {
                    let shade = Finish::index(i);
                    c.border(
                        B(x - 3, y + 5, 9, h - 10),
                        shade,
                        space_theme::mix(shade, 0x855123, 0.2),
                        3,
                    );
                }
            } else if selected || hot {
                let fill = if selected { SELECT } else { HOVER };
                c.rect(row, fill, 8);
            }
            if drop {
                c.border(row, SELECT, TEAL, 8);
            }
            if indent > 0 {
                let top = if i == first || matches!(i, 1 | 10) {
                    y + 2
                } else {
                    y - 3
                };
                let bottom = if i == 4 || i + 1 == self.nav_count() {
                    y + h - 3
                } else {
                    y + h
                };
                c.rect(B(rail, top, 1, bottom - top), RULE, 0);
            }
            if selected {
                // The selected child replaces part of its own vertical
                // guide. A root's mark sits at the leading edge instead.
                let at = if indent > 0 { rail - 1 } else { x };
                c.rect(B(at, cy - 10, 3, 20), TEAL, 2);
            }
            let shade = if selected || hot { TEAL } else { MUTED };
            let mark = if op == Op::Important {
                AMBER
            } else if heading {
                TEAL
            } else {
                shade
            };
            match op {
                Op::Favorites => c.drawer(cx, cy, 11),
                Op::Label(_) => {
                    let bg = if selected {
                        SELECT
                    } else if hot {
                        HOVER
                    } else {
                        BAR
                    };
                    c.label_badge(
                        B(cx - 12, cy - 12, 22, 22),
                        self.badge_at(i - layout::LABEL_START),
                        bg,
                    );
                }
                _ => c.nav_mark(cx, cy, op, mark),
            }
            if tiny {
                continue;
            }
            let left = cx
                + if matches!(op, Op::Label(_)) {
                    17
                } else if compact {
                    13
                } else {
                    15
                };
            let mut right = x + w - if compact { 4 } else { 6 };
            if op == Op::Favorites && !self.lifting() {
                let add = B(x + w - 27, y + 4, 26, 26);
                let over = c.hit(add, Op::NewLabel);
                c.rect(
                    B(add.0 + 2, y + 6, 22, 22),
                    if over { SELECT } else { WHITE },
                    6,
                );
                c.icon(add, "\u{e710}", 13, TEAL);
                right = add.0 - 2;
            }
            if let Some(n) = count.filter(|_| c.dc != 0) {
                let digits = grouped(n);
                let badge = heading || op == Op::Slots;
                let cw = c.count_width(&digits) + if badge { 8 } else { 0 };
                let limit = title.chars().take(4).count() as i32 * if nested { 13 } else { 12 } + 3;
                if right - left >= cw + 3 + limit {
                    if badge {
                        let height = (c.style.size(12) + 7).min(24);
                        let paper = mix(
                            c.tone(WHITE),
                            c.tone(mark),
                            if selected { 0.04 } else { 0.10 },
                        );
                        c.rect(B(right - cw, cy - height / 2, cw, height), paper, 7);
                    }
                    c.label(
                        B(right - cw, y, cw, h),
                        &digits,
                        12,
                        if selected { TEAL } else { MUTED },
                        false,
                        if badge { DT_CENTER } else { DT_RIGHT },
                    );
                    right -= cw + 3;
                }
            }
            c.fit(
                B(left, y, right - left, h),
                title,
                if nested { 13 } else { 14 },
                if selected { TEAL } else { INK },
                selected || heading,
                DT_LEFT,
            );
        }
        if let Some((_, _, y)) = self.label_insertion() {
            let B(x, _, w, _) = self.group_box(0);
            c.rect(B(x + 2, y - 1, w - 4, 3), TEAL, 1);
            for dx in [x, x + w - 6] {
                c.rect(B(dx, y - 3, 6, 6), TEAL, 3);
            }
        }
        if let Some(b) = self.group_thumb(self.nav_count()) {
            c.rect(b, RIM, 2);
        }
        if tiny {
            c.glyph(B(8, h - 43, 36, 34), Op::CollectionMenu, "\u{e710}", TEAL);
        } else {
            let add = B(9, h - 46, a - 18, 35);
            let hot = c.hit(add, Op::NewPhrase);
            c.border(
                add,
                if hot { HOVER } else { WHITE },
                if hot { TEAL } else { RULE },
                9,
            );
            let label = (a - 47).min(c.style.size(13) * 4 + 6);
            let x = (a - label - 21) / 2;
            c.icon(B(x, h - 46, 19, 35), "\u{e710}", 13, TEAL);
            c.fit(
                B(x + 21, h - 46, label, 35),
                "新建短语",
                13,
                TEAL,
                true,
                DT_CENTER,
            );
        }
    }
}
