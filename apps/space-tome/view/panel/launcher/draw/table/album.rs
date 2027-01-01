//! A spread covers the board while picking a decoration. Reopening an
//! existing piece selects it on the board instead of making a duplicate.
use super::*;

impl Painter<'_> {
    pub(super) fn album(&mut self) {
        let state = self.state;
        let (width, height) = state.dimensions;
        let x = (width - 828) / 2;
        let page = Box2(x, 44, 828, 464);
        self.area(Box2(0, 0, width, height), Op::Desk(Action::Shelf));
        self.area(page, Op::Desk(Action::Interior));
        sprite(&self.c, Art::Spread, page, 0, 11);
        for (side, title, ink, range) in [
            (0, "贴纸", 0x985038, 0..12),
            (1, "小摆件", 0x21635d, 12..18),
        ] {
            let left = x + 30 + side * 430;
            let n = range.len();
            let placed = range
                .filter(|&i| state.board().0.contains_key(&COLLECTION[i].0))
                .count();
            self.text(Box2(left + 8, 77, 103, 37), title, 20, ink, true, false);
            self.text(
                Box2(left + 112, 80, 123, 32),
                &format!("已放 {placed} / {n}"),
                13,
                self.p.soft,
                false,
                false,
            );
            self.c.surface(Box2(left + 7, 117, 326, 1), 0xdab793, 0);
        }
        self.button(Box2(x + 705, 78, 86, 35), "收起", Op::Desk(Action::Shelf));
        for (i, &(piece, label)) in COLLECTION.iter().enumerate() {
            let sticker = i < 12;
            let j = i as i32;
            let r = if sticker {
                Box2(x + 31 + j % 4 * 84, 124 + j / 4 * 100, 82, 97)
            } else {
                Box2(x + 461 + j % 3 * 112, 124 + (j - 12) / 3 * 150, 110, 147)
            };
            let placed = state.board().0.contains_key(&piece);
            let hover = self.area(r, Op::Desk(Action::Add(piece)));
            let selected = state.desk.browsing == Some(i);
            if hover || selected {
                self.c.overlay(r, self.p.selected, 11, 0.72);
                self.c
                    .plate_pixels(r, None, self.p.accent, self.p.strong, 11);
            }
            let lift = if hover && state.appearance.settings().motion != space_theme::Motion::Off {
                3
            } else {
                0
            };
            let (art, angle, depth) = if sticker {
                (
                    Box2(r.0 + 8, r.1 + 5 - lift, 66, 62),
                    [-5, 3, -3, 6, 5, -4][i % 6],
                    2,
                )
            } else {
                (
                    Box2(r.0 + 6, r.1 + 9 - lift, 98, 96),
                    [0, -5, 3, 5, -5, 0][i - 12],
                    5,
                )
            };
            sprite(&self.c, Art::collection(i), art, angle, depth + lift);
            if placed {
                let dot = Box2(r.0 + r.2 - 21, r.1 + 4, 19, 19);
                self.c.plate(dot, self.p.strong, 0xfff8e7, 10);
                glyph(
                    &self.c,
                    Box2(dot.0 + 3, dot.1 + 3, 13, 13),
                    "check",
                    self.p.on_accent(),
                );
            }
            self.text(
                Box2(r.0, r.1 + if sticker { 68 } else { 107 }, r.2, 27),
                label,
                13,
                if placed { self.p.strong } else { 0x563823 },
                placed,
                true,
            );
        }
        self.center(
            Box2(x + 32, 433, 335, 33),
            "选一枚，贴到桌上",
            14,
            self.p.soft,
        );
        self.center(
            Box2(x + 461, 433, 335, 33),
            "再点已放的图案，就能找到它",
            14,
            self.p.soft,
        );
    }
}
