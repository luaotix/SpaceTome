use super::*;
use space_theme::Finish;
pub(super) fn caption(c: &Canvas, y: i32, s: &str) {
    label(c, Box2(26, y, 344, 27), s, 12, theme().soft, DT_LEFT, false)
}
pub(super) fn card(c: &Canvas, y: i32, h: i32) {
    if theme().tactile() {
        c.plate(Box2(18, y + 2, 360, h), 0xe8cb9e, 0xd5b58c, 13);
    }
    c.plate(Box2(18, y, 360, h), theme().card, theme().line, 13)
}
pub(super) fn rule(c: &Canvas, y: i32) {
    c.surface(Box2(33, y, 330, 1), theme().line, 0)
}
impl Ui {
    pub(super) fn target(&mut self, a: Box2, op: Op) -> bool {
        let idx = self.controls.len();
        self.controls.push((op, a));
        HOVER.with(Cell::get) == idx as u16 + 1 || self.focus == Some(idx)
    }
    pub(super) fn button(&mut self, c: &Canvas, a: Box2, s: &str, op: Op, primary: bool) {
        let hot = self.target(a, op);
        if theme().tactile() {
            if primary {
                c.keycap(a, Finish::Teal, 9);
                if hot {
                    c.overlay(a, 0xffffff, 9, 0.1);
                }
            } else {
                c.press_key(a, false, hot, 9);
            }
        } else {
            c.surface(
                a,
                match (primary, hot) {
                    (true, true) => theme().accent,
                    (true, false) => theme().strong,
                    (false, true) => theme().selected,
                    _ => theme().even,
                },
                9,
            );
        }
        label(
            c,
            Box2(a.0 + 3, a.1, a.2 - 6, a.3),
            s,
            14,
            if primary {
                theme().on_accent()
            } else {
                theme().strong
            },
            DT_CENTER,
            primary,
        )
    }
    pub(super) fn row(&mut self, c: &Canvas, y: i32, name: &str, value: &str, op: Op) {
        if self.target(Box2(21, y, 354, 44), op) {
            c.surface(Box2(22, y + 2, 352, 40), theme().even, 9)
        }
        label(
            c,
            Box2(33, y, 118, 44),
            name,
            14,
            theme().ink,
            DT_LEFT,
            false,
        );
        label(
            c,
            Box2(155, y, 184, 44),
            value,
            13,
            theme().strong,
            DT_RIGHT,
            false,
        );
        label(
            c,
            Box2(343, y, 20, 44),
            "›",
            20,
            theme().soft,
            DT_CENTER,
            false,
        )
    }
    pub(super) fn toggle(&mut self, c: &Canvas, y: i32, name: &str, on: bool, op: Op) {
        if self.target(Box2(21, y, 354, 44), op) {
            c.surface(Box2(22, y + 2, 352, 40), theme().even, 9)
        }
        label(
            c,
            Box2(33, y, 260, 44),
            name,
            14,
            theme().ink,
            DT_LEFT,
            false,
        );
        switch(c, 325, y + 12, on)
    }
    pub(super) fn step(
        &mut self,
        c: &Canvas,
        y: i32,
        name: &str,
        n: i32,
        i: usize,
        limits: Option<(i32, i32)>,
    ) {
        label(
            c,
            Box2(33, y, 174, 44),
            name,
            14,
            theme().ink,
            DT_LEFT,
            false,
        );
        for (x, s, d) in [(226, "−", -1), (326, "+", 1)] {
            let area = Box2(x, y + 6, 34, 32);
            if limits.is_some_and(|(lo, hi)| (d < 0 && n <= lo) || (d > 0 && n >= hi)) {
                label(c, area, s, 14, theme().muted(), DT_CENTER, false);
            } else {
                self.button(c, area, s, Op::Step(i, d), false);
            }
        }
        label(
            c,
            Box2(264, y, 58, 44),
            &format!("{n}{}", if i == 3 { "%" } else { "" }),
            14,
            theme().ink,
            DT_CENTER,
            true,
        );
    }
    pub(super) fn header(&mut self, c: &Canvas) {
        self.controls.clear();
        let paper = if theme().tactile() {
            theme().paper
        } else {
            theme().settings
        };
        if let Some(Backdrop {
            bounds: [left, top, right, bottom],
            stops,
        }) = BACKDROP.with(Cell::get)
        {
            space_platform::gdi::gradient(
                c.dc,
                RECT {
                    left,
                    top,
                    right,
                    bottom,
                },
                stops,
                0,
            );
        } else {
            c.surface(Box2(0, 0, W + 1, H + 1), paper, 0);
        }
        if self.on_page() {
            return;
        }
        let back = self.target(Box2(16, 12, 44, 40), Op::Back);
        if back {
            c.surface(Box2(16, 12, 44, 40), theme().even, 10)
        }
        symbol(
            c,
            9,
            Box2(25, 21, 24, 24),
            if back { theme().even } else { paper },
        );
    }
    pub(super) fn footer(&mut self, c: &Canvas, ready: bool, reset: &str) {
        if self.on_page() {
            c.surface(Box2(19, 501, 358, 1), theme().line, 0);
            if self.pending.is_none() {
                if ready && self.notice.is_empty() {
                    self.button(c, Box2(18, 515, 112, 39), reset, Op::Reset, false);
                }
                self.button(
                    c,
                    Box2(255, 515, 123, 39),
                    if ready { "保存" } else { "重新连接" },
                    Op::Save,
                    true,
                )
            }
        }
        if !self.notice.is_empty() && (ready || self.sub != Sub::None) {
            label(
                c,
                Box2(21, 514, 229, 40),
                &self.notice,
                12,
                theme().warning(0x96512d),
                DT_LEFT,
                false,
            );
        }
    }
    pub(super) fn list(&mut self, c: &Canvas, all: Vec<String>, current: &str) {
        let fonts = self.sub != Sub::Adapters;
        card(c, 71, 396);
        for (i, name) in all.iter().enumerate().skip(self.offset).take(9) {
            let y = 71 + 44 * (i - self.offset) as i32;
            let a = Box2(23, y, 350, 44);
            if self.target(a, Op::Choose(i)) || name == current {
                let r = Box2(23, y + 2, 350, 40);
                if theme().tactile() {
                    c.press_key(r, name == current, true, 8);
                } else {
                    c.surface(r, theme().even, 8);
                }
            }
            let display = if name.is_empty() && self.sub == Sub::Adapters {
                "自动选择"
            } else if name.is_empty() {
                "系统默认"
            } else {
                name.split_once(" | ").map_or(name.as_str(), |p| p.1)
            };
            label(
                c,
                Box2(34, y, 234, 44),
                display,
                14,
                theme().ink,
                DT_LEFT,
                name == current,
            );
            if fonts && !name.is_empty() {
                preferences::ink(
                    c,
                    Box2(266, y, 94, 44),
                    "字 Aa 12",
                    16,
                    theme().strong,
                    DT_CENTER,
                    false,
                    name,
                )
            }
        }
        self.button(c, Box2(18, 506, 103, 42), "上一页", Op::Prev, false);
        label(
            c,
            Box2(121, 506, 154, 42),
            &format!("{} / {}", self.offset / 9 + 1, all.len().div_ceil(9)),
            14,
            theme().soft,
            DT_CENTER,
            false,
        );
        self.button(c, Box2(275, 506, 103, 42), "下一页", Op::Next, false);
    }
}
pub(super) fn switch(c: &Canvas, x: i32, y: i32, on: bool) {
    if theme().tactile() {
        c.slide_switch(x, y, on, theme().strong);
        return;
    }
    c.surface(
        Box2(x, y, 36, 20),
        if on {
            theme().strong
        } else {
            print::mix(theme().soft, theme().bar, 0.46)
        },
        10,
    );
    c.surface(
        Box2(x + if on { 18 } else { 2 }, y + 2, 16, 16),
        if on { theme().on_accent() } else { 0xffffff },
        8,
    );
}
