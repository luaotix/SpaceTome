use super::*;
use crate::clip::catalog::{self, Choice};

fn tile(c: &mut Canvas, p: &Picker, area: B, choice: Choice, size: i32) {
    if c.dc == 0 {
        return;
    }
    let Some(item) = p.glyph(choice) else { return };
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
    c.center(area, item.glyphs[choice.variant], size - 3, INK, false);
}

impl State {
    fn categories(&self, c: &mut Canvas, a: i32, p: &Picker, grid: Grid) {
        let h = self.h;
        c.rect(B(a, 76, 139, h - 118), LIGHT, 0);
        c.rect(B(a + 139, 76, 1, h - 118), RULE, 0);
        let n = p.nav_length(grid);
        for i in p.nav..(p.nav + n).min(p.groups()) {
            let y = 87 + (i - p.nav) as i32 * 39;
            let b = B(a + 9, y, 121, 35);
            let active = !p.searching() && p.group == i;
            let hot = c.hit(b, Op::Category(i));
            if active || hot {
                c.rect(b, if active { SELECT } else { HOVER }, 8);
            }
            let color = if active { TEAL } else { MUTED };
            let icon = B(a + 12, y, 32, 35);
            match p.tab {
                _ if i == 0 => c.icon(icon, "\u{e81c}", 15, color),
                Tab::Emoji => {
                    const FACES: [&str; 8] = ["😄", "👋", "🐼", "🍊", "🚗", "⚽", "💡", "💯"];
                    if let Some(v) = p.tab.find(FACES[i - 1]) {
                        tile(c, p, icon, v, 20);
                    }
                }
                Tab::Symbols => {
                    const ICONS: [&str; 10] = ["“", "→", "±", "¥", "◇", "╬", "☆", "⌘", "Ω", "①"];
                    c.center(icon, ICONS[i - 1], 17, color, false);
                }
            }
            c.text(
                B(a + 46, y, 80, 35),
                p.group_name(i),
                14,
                if active { TEAL } else { INK },
                active,
            );
        }
        if p.groups() > n {
            let y = h - 83;
            if p.nav > 0 {
                c.glyph(B(a + 21, y, 32, 31), Op::ScrollGroups(-1), "\u{e70e}", TEAL);
            }
            if p.nav + n < p.groups() {
                c.glyph(B(a + 86, y, 32, 31), Op::ScrollGroups(1), "\u{e70d}", TEAL);
            }
        }
    }
    pub(super) fn palette(&self, c: &mut Canvas, a: i32, p: &Picker) {
        let (w, h) = (self.w, self.h);
        let grid = Grid::new(p.tab, a, w, h);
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
        let end = if recent && n > 0 {
            c.button(B(w - 111, 87, 89, 34), Op::ClearRecent, "清空最近", false);
            w - 122
        } else {
            w - 18
        };
        let many = n > grid.capacity();
        let first = if n > 0 { p.start + 1 } else { 0 };
        let last = n.min(p.start + grid.capacity());
        let controls = if many { 192 } else { 82 };
        c.text(
            B(start, 80, end - start - controls, 48),
            p.title(),
            18,
            INK,
            true,
        );
        if many {
            c.label(
                B(end - 191, 80, 108, 48),
                &format!("{first}–{last} / {n}"),
                13,
                MUTED,
                false,
                DT_RIGHT,
            );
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
        } else if n > 0 {
            let units = "个";
            c.label(
                B(end - 80, 80, 70, 48),
                &format!("{n} {units}"),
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
            } else {
                "输入或复制后，最近用过的字符会出现在这里"
            };
            c.center(B(left, 134, w - left - 22, h - 250), msg, 15, MUTED, false);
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
            c.button(B(w - 217, y + 16, 85, 37), Op::CopyText, "复制", false);
            c.button(B(w - 119, y + 16, 96, 37), Op::Use, "输入", true);
        }
    }
}
