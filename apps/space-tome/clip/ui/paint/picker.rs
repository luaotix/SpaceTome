use super::*;
use crate::clip::catalog::{self, Choice};

fn tile(c: &mut Canvas, p: &Picker, area: B, choice: Choice, size: i32) {
    if c.dc == 0 {
        return;
    }
    let Some(item) = p.glyph(choice) else { return };
    if p.tab == Tab::Kaomoji {
        c.fit(
            B(area.0 + 6, area.1, area.2 - 12, area.3),
            &item.glyphs[choice.variant],
            16,
            INK,
            false,
            DT_CENTER,
        );
        return;
    }
    if p.tab == Tab::Emoji {
        let index = item.tile + choice.variant;
        let mut tiles = p.tiles.borrow_mut();
        let pixels = tiles
            .entry(index)
            .or_insert_with(|| catalog::pixels(index).unwrap_or_default());
        let square = B(
            area.0 + (area.2 - size) / 2,
            area.1 + (area.3 - size) / 2,
            size,
            size,
        );
        if unsafe { Graphics::new(c.dc) }.is_some_and(|g| g.symbol(pixels, 48, square.rect(c.s))) {
            return;
        }
    }
    c.center(area, &item.glyphs[choice.variant], size - 3, INK, false);
}

impl State {
    fn categories(&self, c: &mut Canvas, a: i32, p: &Picker, grid: Grid) {
        let h = self.h;
        let width = grid.left - a - 18;
        let divider = a + width;
        c.rect(B(a, 76, width, h - 118), LIGHT, 0);
        let hot = c.hit(B(divider - 4, 76, 9, h - 118), Op::CategoryDivider)
            || self.splitting == Some(Op::CategoryDivider);
        c.rect(
            B(divider - 1, 76, if hot { 3 } else { 1 }, h - 118),
            if hot { TEAL } else { RULE },
            1,
        );
        c.rect(B(divider - 1, h / 2 - 15, 3, 30), RIM, 2);
        let n = p.nav_length(grid);
        for (row, &i) in p.order.iter().skip(p.nav).take(n).enumerate() {
            let y = 87 + row as i32 * 39;
            let b = B(a + 6, y, width - 12, 35);
            let active = !p.searching() && p.group == i;
            let hot = c.hit(b, Op::Category(i));
            if active || hot {
                c.rect(b, if active { SELECT } else { HOVER }, 8);
            }
            let color = if active { TEAL } else { MUTED };
            let show_icon = width >= 118 && p.tab != Tab::Kaomoji;
            let icon = B(a + 7, y, 28, 35);
            if show_icon {
                match p.tab {
                    _ if i == 0 => c.icon(icon, "\u{e81c}", 15, color),
                    Tab::Emoji => {
                        const FACES: [&str; 8] = ["😄", "👋", "🐼", "🍊", "🚗", "⚽", "💡", "💯"];
                        if let Some(v) = p.tab.find(FACES[i - 1]) {
                            tile(c, p, icon, v, 20);
                        }
                    }
                    Tab::Kaomoji => {}
                    Tab::Symbols => {
                        const ICONS: [&str; 10] =
                            ["“", "→", "±", "¥", "◇", "╬", "☆", "⌘", "Ω", "①"];
                        c.center(icon, ICONS[i - 1], 17, color, false);
                    }
                }
            }
            let start = if show_icon { 38 } else { 12 };
            c.fit(
                B(a + start, y, width - start - 10, 35),
                p.group_name(i),
                14,
                if active { TEAL } else { INK },
                active,
                DT_LEFT,
            );
        }
        let bottom = if p.book.is_some() {
            c.button(
                B(a + 8, h - 85, width - 16, 34),
                Op::Face(Manage::New),
                "新建分组",
                false,
            );
            h - 125
        } else {
            h - 83
        };
        if p.groups() > n {
            let y = bottom;
            if p.nav > 0 {
                c.glyph(B(a + 21, y, 32, 31), Op::ScrollGroups(-1), "\u{e70e}", TEAL);
            }
            if p.nav + n < p.groups() {
                c.glyph(
                    B(divider - 52, y, 32, 31),
                    Op::ScrollGroups(1),
                    "\u{e70d}",
                    TEAL,
                );
            }
        }
    }
    pub(super) fn palette(&self, c: &mut Canvas, a: i32, p: &Picker) {
        let (w, h) = (self.w, self.h);
        let grid = Grid::new(p.tab, a, w, h, self.category_width);
        let (left, n) = (grid.left, p.results.len());
        // The decoded cache is scoped to this open tab. Bound it while scrolling.
        if p.tiles.borrow().len() > grid.capacity() * 2 + 16 {
            p.tiles.borrow_mut().clear();
        }
        self.categories(c, a, p, grid);
        let recent = p.group == 0 && !p.searching() && p.variants.is_none();
        let variants = p.variants.is_some();
        let start = if variants {
            c.glyph(B(left, 88, 32, 32), Op::Back, "\u{e72b}", TEAL);
            left + 38
        } else {
            left + 4
        };
        let mut end = w - 20;
        let many = n > grid.capacity();
        if p.book.is_some() && !recent && !p.searching() {
            if many && end - start < 280 {
                c.glyph(B(end - 34, 87, 34, 34), Op::FaceMenu, "\u{e712}", TEAL);
                end -= 42;
            } else {
                c.button(B(end - 62, 87, 62, 34), Op::FaceMenu, "管理", false);
                end -= 70;
            }
            if end - start >= if many { 300 } else { 220 } {
                c.button(
                    B(end - 108, 87, 108, 34),
                    Op::Face(Manage::Add),
                    "添加颜文字",
                    false,
                );
                end -= 116;
            } else {
                c.glyph(
                    B(end - 34, 87, 34, 34),
                    Op::Face(Manage::Add),
                    "\u{e710}",
                    TEAL,
                );
                end -= 42;
            }
        } else if recent && n > 0 {
            c.button(B(end - 92, 87, 92, 34), Op::ClearRecent, "清空最近", false);
            end -= 102;
        }
        let first = if n > 0 { p.start + 1 } else { 0 };
        let last = n.min(p.start + grid.capacity());
        let show_total = end - start >= 350;
        let controls = if many && show_total {
            240
        } else if many || show_total {
            82
        } else {
            0
        };
        c.fit(
            B(start, 80, end - start - controls, 48),
            p.title(),
            18,
            INK,
            true,
            DT_LEFT,
        );
        if many {
            if show_total {
                c.fit(
                    B(end - 239, 80, 156, 48),
                    &format!("{}–{} / {}", grouped(first), grouped(last), grouped(n)),
                    13,
                    MUTED,
                    false,
                    DT_RIGHT,
                );
            }
            for (op, icon, x, enabled) in [
                (Op::Up, "\u{e76b}", end - 73, p.start > 0),
                (Op::Down, "\u{e76c}", end - 34, last < n),
            ] {
                let b = B(x, 88, 32, 32);
                if enabled {
                    c.glyph(b, op, icon, TEAL);
                } else {
                    c.icon(b, icon, 15, RIM);
                }
            }
        } else if n > 0 && show_total {
            c.label(
                B(end - 80, 80, 70, 48),
                &format!("{} 个", grouped(n)),
                13,
                MUTED,
                false,
                DT_RIGHT,
            );
        }
        if n == 0 {
            let msg = if recent && p.pending {
                "正在读取…"
            } else if let Some(e) = p.error.filter(|_| recent) {
                e
            } else if p.searching() {
                "没有匹配的内容，换个关键词试试"
            } else if p.book.is_some() && !recent {
                "分组里还没有颜文字，点击上方添加"
            } else {
                "输入或复制后，最近用过的字符会出现在这里"
            };
            if grid.width < 360 {
                c.paragraph(
                    B(left + 4, 134 + (h - 317) / 2, grid.width - 8, 68),
                    msg,
                    15,
                    MUTED,
                );
            } else {
                c.center(B(left, 134, w - left - 22, h - 250), msg, 15, MUTED, false);
            }
            return;
        }
        for (i, &choice) in p.results.iter().enumerate().take(last).skip(p.start) {
            let b = grid.cell(i - p.start);
            let hot = c.hit(b, Op::Cell(i));
            let on = p.selected == i;
            let card = B(b.0 + 2, b.1 + 2, b.2 - 4, b.3 - 4);
            if on {
                c.border(card, SELECT, TEAL, 10);
            } else if hot {
                c.rect(card, HOVER, 10);
            }
            {
                tile(c, p, b, choice, 30);
                if p.can_expand(choice) {
                    c.rect(B(b.0 + b.2 - 10, b.1 + b.3 - 10, 4, 4), TEAL, 2);
                }
            }
        }
        if let Some(choice) = p.active() {
            let y = h - 111;
            c.rect(B(left, y, w - left - 24, 1), RULE, 0);
            if let Some(g) = p.glyph(choice) {
                // In a narrow grid use two lines in the same footer. Neither
                // the skin tone button nor the name may cover the categories.
                if grid.width < 410 {
                    if p.tab == Tab::Kaomoji {
                        c.fit(
                            B(left, y + 1, grid.width, 31),
                            p.value(choice).unwrap_or_default(),
                            15,
                            INK,
                            true,
                            DT_LEFT,
                        );
                    } else {
                        tile(c, p, B(left, y + 1, 30, 31), choice, 24);
                        let code = g.codes(choice.variant);
                        let width = grid.width - 36;
                        let detail = (code.len() as i32 * 8 + 8).min(width / 2);
                        c.fit(
                            B(left + 36, y + 1, width - detail - 4, 31),
                            g.name,
                            14,
                            INK,
                            true,
                            DT_LEFT,
                        );
                        c.fit(
                            B(w - 20 - detail, y + 1, detail, 31),
                            &code,
                            12,
                            MUTED,
                            false,
                            DT_RIGHT,
                        );
                    }
                    if p.can_expand(choice) {
                        c.button(B(left, y + 34, 66, 32), Op::Variants, "肤色", false);
                    }
                    c.button(B(w - 184, y + 34, 74, 32), Op::CopyText, "复制", false);
                    c.button(B(w - 102, y + 34, 82, 32), Op::Use, "输入", true);
                    return;
                }
                if p.tab == Tab::Kaomoji {
                    let width = w - left - 227;
                    if width >= 160 {
                        c.fit(
                            B(left + 2, y + 6, width - 4, 27),
                            p.value(choice).unwrap_or_default(),
                            15,
                            INK,
                            true,
                            DT_LEFT,
                        );
                        c.fit(
                            B(left + 2, y + 33, width - 4, 24),
                            &format!("{} · {}", p.group_name(g.category + 1), g.name),
                            13,
                            MUTED,
                            false,
                            DT_LEFT,
                        );
                    } else {
                        c.fit(B(left, y + 4, width, 61), g.name, 13, INK, true, DT_LEFT);
                    }
                } else {
                    tile(c, p, B(left, y + 4, 48, 61), choice, 34);
                    let x = left + 57;
                    let width = if p.can_expand(choice) {
                        c.button(B(w - 303, y + 16, 72, 37), Op::Variants, "肤色", false);
                        w - 320 - x
                    } else {
                        w - 235 - x
                    };
                    c.text(B(x, y + 8, width, 28), g.name, 15, INK, true);
                    c.text(
                        B(x, y + 35, width, 23),
                        &g.codes(choice.variant),
                        12,
                        MUTED,
                        false,
                    );
                }
            }
            c.button(B(w - 217, y + 16, 85, 37), Op::CopyText, "复制", false);
            c.button(B(w - 119, y + 16, 96, 37), Op::Use, "输入", true);
        }
    }
}
