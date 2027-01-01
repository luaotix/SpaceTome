//! Home layout settings and a scaled preview based on the same layout as the launcher.
use super::*;

impl Painter<'_> {
    pub(super) fn home_options(&mut self) {
        let s = self.state;
        let cfg = &s.cfg;
        let p = self.p;
        self.caption(132, "宽度与排数");
        self.sheet(Box2(240, 168, 295, 158), 13);
        for (i, (label, v, min, max)) in [
            ("最少列数", cfg.min_columns, 6, cfg.max_columns),
            ("最多列数", cfg.max_columns, cfg.min_columns, 12),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 177 + i as i32 * 49;
            self.label(Box2(257, y, 118, 38), label, 15, p.ink);
            self.field(Box2(394, y + 1, 124, 36));
            for (x, delta, glyph, active) in [(396, -1, "−", v > min), (481, 1, "＋", v < max)] {
                let r = Box2(x, y + 3, 35, 32);
                if active {
                    self.button(r, glyph, Op::Columns(i == 1, delta));
                } else {
                    self.center(r, glyph, 14, p.rim);
                }
            }
            self.text(Box2(431, y, 50, 38), &v.to_string(), 16, p.ink, true, true);
        }
        self.label(Box2(257, 275, 136, 38), "固定项最多显示", 15, p.ink);
        self.field(Box2(394, 276, 124, 36));
        for n in 1..=2 {
            let r = Box2(397 + (n as i32 - 1) * 60, 279, 58, 30);
            let active = n == cfg.pin_rows;
            let hot = self.area(r, Op::PinRows(n));
            self.segment(r, active, hot, 6);
            self.text(
                r,
                &format!("{n} 排"),
                14,
                if active { p.strong } else { p.ink },
                active,
                true,
            );
        }
        self.preview_home();
        self.note(
            330,
            if s.is_desk() {
                "列数和排数控制收纳容量。桌面会为摆件保留足够宽度。"
            } else {
                "宽度随固定项数量变化。最少和最多列数相同即可固定宽度。"
            },
        );
        for (i, (name, on, op)) in [
            ("最近使用", cfg.show_recent, Op::ToggleRecent),
            ("已固定", cfg.show_pins, Op::TogglePins),
            ("数据摘要", cfg.show_summary, Op::ToggleSummary),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 240 + i as i32 * 211;
            self.sheet(Box2(x, 375, 203, 49), 11);
            self.toggle(Box2(x + 4, 378, 193, 43), on, op);
            self.label(Box2(x + 16, 375, 124, 49), name, 15, p.ink);
        }
        if cfg.show_summary {
            self.caption(440, &format!("摘要项目    {} / 6", cfg.summary.len()));
            self.right(
                Box2(456, 439, 408, 32),
                "勾选显示项目，在下方拖动排序或点击替换",
                13,
                p.soft,
            );
            for (i, m) in Metric::ALL.iter().enumerate() {
                let active = cfg.summary.contains(m);
                let r = Box2(
                    240 + (i % 6) as i32 * 105,
                    478 + (i / 6) as i32 * 42,
                    100,
                    36,
                );
                let hot = self.area(r, Op::ToggleMetric(i));
                let bg = if active {
                    p.selected
                } else if hot {
                    p.hover
                } else {
                    p.card
                };
                if p.tactile() {
                    self.c.press_key(r, active, hot, 9);
                } else {
                    self.c.plate(r, bg, if hot { p.accent } else { p.line }, 9);
                }
                let check = Box2(r.0 + 13, r.1 + 10, 16, 16);
                if active {
                    if p.tactile() {
                        self.c.finish(check, Finish::Teal, 4);
                    } else {
                        self.c.surface(check, p.strong, 4);
                    }
                    self.text(check, "✓", 12, p.on_accent(), true, true);
                } else if p.tactile() {
                    self.c.finish(check, Finish::Inset, 4);
                } else {
                    self.c.plate(check, p.field, p.rim, 4);
                }
                self.label(
                    Box2(r.0 + 39, r.1, 57, 36),
                    m.label().0,
                    14,
                    if active { p.strong } else { p.ink },
                );
            }
            self.slots(Slots::Summary, 572, cfg.summary.len());
        } else {
            if s.is_desk() {
                self.caption(448, "摘要记录纸已收起");
                self.note(
                    480,
                    "再次开启会保留原项目、顺序和位置。点桌历仍可查看概览。",
                );
            } else {
                self.caption(448, "底部数据摘要已隐藏");
                self.note(480, "重新开启后保留原项目和顺序。概览入口移到搜索框右侧。");
            }
        }
        self.button(Box2(706, 671, 160, 35), "恢复默认布局", Op::ResetHome);
    }

    fn preview_home(&mut self) {
        let s = self.state;
        let p = self.p;
        let g = s.layout();
        self.sheet(Box2(549, 168, 317, 158), 13);
        if s.is_desk() {
            let width = desk::width(g) * 118 / desk::HEIGHT;
            self.desk_sample(Box2(707 - width / 2, 175, width, 118));
            self.center(
                Box2(554, 290, 307, 30),
                &format!("{} 列  ·  固定 {} 排  ·  贴纸册可布置", g.cols, g.rows),
                13,
                p.soft,
            );
            return;
        }
        let scale = (280. / g.width as f64).min(106. / g.height as f64);
        let u = |n: i32| (scale * n as f64).round() as i32;
        let x = 707 - u(g.width) / 2;
        let y = 234 - u(g.height) / 2;
        let scaled = |r: Box2| Box2(x + u(r.0), y + u(r.1), u(r.2).max(1), u(r.3).max(1));
        self.c
            .plate(Box2(x, y, u(g.width), u(g.height)), p.settings, p.rim, 6);
        self.c
            .surface(scaled(Box2(13, 13, g.width - 26, 62)), p.field, 3);
        self.c
            .surface(scaled(Box2(34, 39, g.width / 3, 10)), p.rim, 1);
        for i in 0..if g.footer.is_some() { 4 } else { 5 } {
            self.c
                .surface(scaled(Box2(g.width - 52 - i * 42, 32, 22, 22)), p.accent, 3);
        }
        for (pins, section, ink) in [(false, g.recent, p.strong), (true, g.pins, p.blue)] {
            let Some(area) = section else { continue };
            self.c.surface(scaled(area), p.card, 3);
            self.c
                .surface(scaled(Box2(34, area.1 + 14, 85, 10)), p.rim, 1);
            let count = if pins {
                s.cfg
                    .pins
                    .iter()
                    .filter(|id| s.index.lookup.contains_key(*id))
                    .take(g.cols * g.rows)
                    .count()
            } else {
                s.cfg
                    .recent
                    .iter()
                    .filter(|id| s.index.lookup.contains_key(*id))
                    .take(g.cols)
                    .count()
            };
            for i in 0..g.cols * if pins { g.rows } else { 1 } {
                let r = g.cell(pins, i);
                let side = g.icon_size(pins);
                let px = r.0 + (r.2 - side) / 2;
                self.c.surface(
                    scaled(Box2(px, r.1 + 7, side, side)),
                    if i < count { ink } else { p.line },
                    2,
                );
                self.c
                    .surface(scaled(Box2(px - 4, r.1 + side + 14, side + 8, 7)), p.rim, 1);
            }
        }
        if let Some(f) = g.footer {
            let step = (f.2 - 100) / s.cfg.summary.len() as i32;
            for i in 0..s.cfg.summary.len() as i32 {
                self.c.surface(
                    scaled(Box2(33 + step * i, f.1 + 21, step.min(108) - 15, 12)),
                    p.soft,
                    1,
                );
            }
            self.c
                .surface(scaled(Box2(g.width - 98, f.1 + 10, 78, 33)), p.accent, 2);
        }
        self.center(
            Box2(554, 290, 307, 30),
            &format!(
                "当前 {} 列  ·  固定 {} 排  ·  摘要 {} 项",
                g.cols,
                g.rows,
                if s.cfg.show_summary {
                    s.cfg.summary.len()
                } else {
                    0
                }
            ),
            13,
            p.soft,
        );
    }
}
