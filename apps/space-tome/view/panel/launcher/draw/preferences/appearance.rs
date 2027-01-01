//! The overview describes current choices. Only the chooser enumerates
//! themes, and the same chooser edits both the suite and a single module.
use super::*;
use space_theme::{Module, Scope as ApplyTo, Theme, MODULES};

fn summary(value: space_theme::Resolved, reading: bool) -> String {
    if value.native {
        return "原有外观".into();
    }
    if !value.follows {
        return format!("固定 · {}", value.theme.name);
    }
    if reading && value.scope == ApplyTo::Controls {
        return "仅控件跟随".into();
    }
    if reading {
        "整窗跟随".into()
    } else {
        "跟随全局".into()
    }
}
impl Painter<'_> {
    fn appearance_nav(&mut self) {
        self.button(
            Box2(726, 90, 140, 35),
            "返回外观与主题",
            Op::Appearance(AppearancePage::Overview),
        );
    }
    // A small real palette sample, using the same art, field, cards and
    // selection colors as the main panel. No bitmap per installed theme.
    fn sample(&mut self, r: Box2, p: Palette) {
        if p.art == space_theme::Art::Desktop {
            self.desk_sample(r);
            return;
        }
        if !self.c.visible(r) {
            return;
        }
        let Box2(x, y, w, h) = r;
        if let Some(image) = p.art.panorama() {
            let rect = r.rect(self.c.s);
            unsafe {
                let round = (22. * self.c.s).round() as i32;
                let clip = Object::from_raw(CreateRoundRectRgn(
                    rect.left,
                    rect.top,
                    rect.right + 1,
                    rect.bottom + 1,
                    round,
                    round,
                ));
                let saved = SaveDC(self.c.dc);
                if saved != 0 {
                    if clip.raw() != 0 {
                        ExtSelectClipRgn(self.c.dc, clip.raw(), RGN_AND);
                    }
                    landscape::miniature(&self.c, r, p, image);
                    RestoreDC(self.c.dc, saved);
                }
            }
            // The miniature echoes the open launcher. Its horizon stays clear,
            // especially at gallery size, where a second card would hide it.
            let u = (w / 18).clamp(10, 18);
            glyph(&self.c, Box2(x + u, y + u, u, u), "search", p.strong);
            self.c
                .surface(Box2(x + u * 3, y + u * 3 / 2 - 2, w / 3, 4), p.line, 2);
            for (i, color) in [p.accent, p.blue, p.strong].into_iter().enumerate() {
                self.c.surface(
                    Box2(x + w - (4 - i as i32) * u, y + u + 2, u / 2, u / 2),
                    color,
                    u / 4,
                );
            }
            let cy = y + h - h / 5;
            for i in 0..5 {
                let center = x + w * (1 + 2 * i) / 10;
                if i == 0 {
                    self.c
                        .plate(Box2(center - u, cy - u, 2 * u, 2 * u), p.selected, p.rim, 5);
                }
                self.c.surface(
                    Box2(center - u / 2, cy - u / 2, u, u),
                    [p.strong, p.blue, p.accent, p.soft, p.strong][i as usize],
                    3,
                );
            }
            self.c.plate_pixels(r, None, p.line, p.rim, 11);
            return;
        }
        let large = h >= 143;
        let top = if large { 79 } else { h / 2 };
        self.c.plate(r, p.paper, p.line, 11);
        let backdrop = Box2(x + 6, y + 6, w - 12, top);
        match p.art {
            space_theme::Art::Hills => mountains(&self.c, backdrop),
            space_theme::Art::Frost => art::wash(&self.c, backdrop, p.art, 3),
            _ => self.c.surface(backdrop, p.bar, 6),
        }
        let (pad, ht) = if large { (19, 35) } else { (13, 22) };
        let line_y = y + top + 4 - ht / 2;
        self.c.plate(
            Box2(x + pad, line_y, w - 2 * pad, ht),
            p.field,
            p.rim,
            ht / 2,
        );
        let glyph_w = if large { 17 } else { 12 };
        glyph(
            &self.c,
            Box2(x + pad + 10, line_y + (ht - glyph_w) / 2, glyph_w, glyph_w),
            "search",
            p.soft,
        );
        let dot = if large { 10 } else { 7 };
        let line = if large { 6 } else { 4 };
        self.c.surface(
            Box2(
                x + pad + glyph_w + 17,
                line_y + (ht - line) / 2,
                w / 3,
                line,
            ),
            p.line,
            line / 2,
        );
        for (i, col) in [p.strong, p.blue, p.accent].into_iter().enumerate() {
            self.c.surface(
                Box2(
                    x + w - pad - 11 - dot - (dot + 5) * i as i32,
                    line_y + (ht - dot) / 2,
                    dot,
                    dot,
                ),
                col,
                dot / 2 + 1,
            );
        }
        let cy = line_y + ht + if large { 12 } else { 6 };
        let ch = y + h - cy - if large { 12 } else { 6 };
        let gap = if large { 9 } else { 6 };
        let cw = (w - 2 * pad - 2 * gap) / 3;
        if ch > 5 {
            for (i, color) in [p.selected, p.card, p.card].into_iter().enumerate() {
                let cx = x + pad + (cw + gap) * i as i32;
                self.c.plate(Box2(cx, cy, cw, ch), color, p.line, 6);
                if large {
                    self.c.surface(
                        Box2(cx + 9, cy + (ch - 15) / 2, 15, 15),
                        [p.strong, p.blue, p.accent][i],
                        5,
                    );
                    self.c.surface(
                        Box2(cx + 32, cy + (ch - 5) / 2, cw - 42, 5),
                        if i == 0 { p.strong } else { p.soft },
                        3,
                    );
                } else {
                    self.c.surface(
                        Box2(cx + 8, cy + (ch - 3) / 2, cw / 2, 3),
                        if i == 0 { p.strong } else { p.soft },
                        2,
                    );
                }
            }
        }
    }
    pub(super) fn typography_aside(&mut self, x: i32) {
        let p = self.p;
        self.text(Box2(x, 94, 215, 38), "适用范围", 17, p.ink, true, false);
        self.label(Box2(x, 142, 215, 36), "主面板和取色共用字体", 14, p.soft);
        self.label(Box2(x, 180, 215, 36), "缩放仅作用于主面板", 14, p.soft);
        self.text(Box2(x, 355, 215, 38), "字号范围", 17, p.ink, true, false);
        for (i, name) in ["正文", "辅助", "统计数字"].into_iter().enumerate() {
            let (lo, hi) = crate::view::panel::preferences::SIZES[i];
            let y = 408 + i as i32 * 46;
            self.label(Box2(x, y, 101, 40), name, 14, p.soft);
            self.right(Box2(x + 102, y, 99, 40), &format!("{lo}–{hi}"), 14, p.ink);
        }
        self.button(
            Box2(x, 272, 190, 42),
            "返回外观与主题",
            Op::Appearance(AppearancePage::Overview),
        );
    }
    pub(super) fn appearance_home(&mut self) {
        let s = self.state;
        let p = self.p;
        let t = space_theme::find(&s.theme).unwrap_or_else(space_theme::default_theme);
        let motion = s.appearance.settings().motion;
        self.label(Box2(546, 88, 80, 38), "主题动态", 15, p.soft);
        for (i, (level, name)) in space_theme::Motion::OPTIONS.into_iter().enumerate() {
            self.choice(
                Box2(630 + i as i32 * 81, 90, 74, 34),
                name,
                motion == level,
                Op::Motion(level),
            );
        }
        let hero = Box2(240, 138, 626, 193);
        let hot = self.area(hero, Op::Appearance(AppearancePage::Choose(Module::Host)));
        self.elevate(hero, 16);
        self.group(
            hero,
            hot && p.continuous(),
            if hot { p.strong } else { p.line },
            16,
        );
        self.sample(Box2(256, 154, 335, 161), p);
        self.text(
            Box2(617, 153, 220, 26),
            "全局主题",
            14,
            p.soft,
            false,
            false,
        );
        self.text(Box2(616, 182, 230, 41), t.name, 25, p.ink, true, false);
        self.label(
            Box2(617, 222, 237, 27),
            "右键主面板内的 S 快速切换",
            14,
            p.soft,
        );
        self.c.surface(
            Box2(617, 264, 164, 40),
            if hot { p.accent } else { p.strong },
            10,
        );
        self.text(
            Box2(637, 264, 112, 40),
            "更换主题",
            16,
            p.on_accent(),
            true,
            false,
        );
        glyph(&self.c, Box2(745, 276, 16, 16), "next", p.on_accent());
        self.text(Box2(241, 345, 140, 38), "模块外观", 18, p.ink, true, false);
        let page = s.options.module_page;
        let pages = MODULES.len().div_ceil(MODULES_PER_PAGE);
        if pages > 1 {
            self.button(
                Box2(664, 348, 52, 31),
                "上一页",
                Op::ModulePage((page + pages - 1) % pages),
            );
            self.center(
                Box2(718, 348, 82, 31),
                &format!("{} / {}", page + 1, pages),
                14,
                p.soft,
            );
            self.button(
                Box2(805, 348, 60, 31),
                "下一页",
                Op::ModulePage((page + 1) % pages),
            );
        }
        for (i, d) in MODULES
            .iter()
            .skip(page * MODULES_PER_PAGE)
            .take(MODULES_PER_PAGE)
            .enumerate()
        {
            let v = s.appearance.settings().resolve(d.module);
            let x = 240 + (i % 4) as i32 * 159;
            let y = 391 + (i / 4) as i32 * 104;
            let r = Box2(x, y, 149, 93);
            let hot = self.area(r, Op::Appearance(AppearancePage::Choose(d.module)));
            let color = if v.follows { p.soft } else { p.strong };
            self.group(r, hot, if hot { p.rim } else { p.line }, 11);
            glyph(&self.c, Box2(x + 13, y + 14, 21, 21), d.icon, p.strong);
            self.text(Box2(x + 41, y + 7, 105, 35), d.name, 15, p.ink, true, false);
            self.label(
                Box2(x + 14, y + 45, 110, 32),
                &summary(v, d.paper),
                14,
                color,
            );
            glyph(&self.c, Box2(x + 122, y + 55, 13, 13), "next", p.soft);
        }
        let r = Box2(240, 612, 626, 72);
        let hot = self.area(r, Op::Appearance(AppearancePage::Typography));
        self.group(r, hot, p.line, 12);
        self.c.surface(Box2(255, 626, 44, 44), p.selected, 10);
        self.text(Box2(255, 626, 44, 44), "Aa", 18, p.strong, true, true);
        self.text(
            Box2(315, 612, 162, 72),
            "字体与缩放",
            17,
            p.ink,
            true,
            false,
        );
        let style = &self.style;
        let names = format!(
            "{}  ·  {}  ·  {}%",
            style.font,
            style.digits,
            style.percent()
        );
        self.label(Box2(476, 612, 338, 72), &names, 14, p.soft);
        glyph(&self.c, Box2(829, 639, 18, 18), "next", p.soft);
    }
    pub(super) fn choose_appearance(&mut self, m: Module) {
        let s = self.state;
        let p = self.p;
        let mut current = s.appearance.settings().resolve(m);
        if current.follows {
            current.theme = space_theme::find(&s.theme).unwrap_or_else(space_theme::default_theme);
        }
        let d = space_theme::descriptor(m);
        self.appearance_nav();
        let mut y = 146;
        if let Some(d) = d {
            if d.paper {
                for (i, (label, mode)) in [
                    ("原有外观", None),
                    ("仅控件跟随", Some(ApplyTo::Controls)),
                    ("整窗跟随", Some(ApplyTo::Whole)),
                ]
                .into_iter()
                .enumerate()
                {
                    let on = if current.native {
                        mode.is_none()
                    } else {
                        mode == Some(current.scope)
                    };
                    self.choice(
                        Box2(240 + i as i32 * 212, y, 202, 40),
                        label,
                        on,
                        Op::PaperMode(m, mode),
                    );
                }
                y += 49;
                if current.native {
                    self.sheet(Box2(240, 212, 626, 228), 14);
                    self.c.surface(Box2(511, 240, 84, 68), p.selected, 16);
                    glyph(&self.c, Box2(535, 256, 36, 36), d.icon, p.strong);
                    self.text(
                        Box2(266, 321, 574, 36),
                        "保留原有外观",
                        19,
                        p.ink,
                        true,
                        true,
                    );
                    self.center(
                        Box2(260, 367, 586, 39),
                        "纸张和控件保持原样，全局主题变化时不会改变。",
                        15,
                        p.soft,
                    );
                    self.center(
                        Box2(240, 466, 626, 36),
                        "仅控件跟随会保留纸张，整窗跟随会临时覆盖纸张。",
                        14,
                        p.soft,
                    );
                    self.button(
                        Box2(720, 665, 146, 34),
                        "恢复模块默认",
                        Op::ResetAppearance(m),
                    );
                    return;
                }
                self.label(
                    Box2(242, y, 622, 31),
                    if current.scope == ApplyTo::Whole {
                        "当前主题临时覆盖纸张，退出整窗跟随后还原。"
                    } else {
                        "只改变工具栏、菜单和弹窗，保留原有纸张。"
                    },
                    14,
                    p.soft,
                );
                y += 41;
            }
            self.choice(
                Box2(240, y, 153, 39),
                "跟随全局",
                current.follows,
                Op::FollowTheme(m, true),
            );
            self.choice(
                Box2(402, y, 153, 39),
                "独立主题",
                !current.follows,
                Op::FollowTheme(m, false),
            );
            self.label(
                Box2(574, y, 292, 39),
                &format!(
                    "{} · {}",
                    if current.follows {
                        "跟随"
                    } else {
                        "已固定"
                    },
                    current.theme.name
                ),
                15,
                p.soft,
            );
            y += 53;
        }
        let hint = if d.is_none() {
            "点选预览立即切换，未独立设置的模块会同步更新。"
        } else if current.follows {
            "选择独立主题会固定当前外观，点选下方预览也可直接固定。"
        } else {
            "点选预览切换此模块的主题，选择跟随全局即可重新同步。"
        };
        self.label(Box2(241, y, 625, 31), hint, 14, p.soft);
        y += 43;
        let results: Vec<_> = s.options.themes().collect();
        let n = results.len();
        let index = s.options.find_selected.min(n.saturating_sub(1));
        let page = index / THEMES_PER_PAGE;
        let h = if n <= 2 {
            (648 - y).min(224)
        } else {
            (648 - y - 14) / 2
        };
        let active = if m == Module::Host {
            s.theme.as_str()
        } else {
            current.theme.id
        };
        if n == 0 {
            self.sheet(Box2(240, y, 626, 152), 13);
            self.center(Box2(256, y + 28, 594, 40), "没有匹配的主题", 17, p.ink);
            self.button(Box2(478, y + 83, 150, 39), "清除搜索", Op::ClearThemeSearch);
        }
        for (i, t) in results
            .iter()
            .skip(page * THEMES_PER_PAGE)
            .take(THEMES_PER_PAGE)
            .enumerate()
        {
            let x = 240 + (i % 2) as i32 * 320;
            let top = y + (i / 2) as i32 * (h + 14);
            self.theme_card(
                Box2(x, top, 306, h),
                t,
                m,
                active == t.id,
                index == page * THEMES_PER_PAGE + i,
            );
        }
        let pages = n.div_ceil(THEMES_PER_PAGE);
        if pages > 1 {
            self.button(
                Box2(242, 665, 75, 34),
                "上一页",
                Op::ThemePage((page + pages - 1) % pages),
            );
            self.center(
                Box2(323, 665, 100, 34),
                &format!("{} / {}", page + 1, pages),
                14,
                p.soft,
            );
            self.button(
                Box2(429, 665, 75, 34),
                "下一页",
                Op::ThemePage((page + 1) % pages),
            );
        }
        if d.is_some() {
            self.button(
                Box2(720, 665, 146, 34),
                "恢复模块默认",
                Op::ResetAppearance(m),
            );
        }
    }
    fn theme_card(&mut self, r: Box2, t: &Theme, m: Module, active: bool, cursor: bool) {
        let p = self.p;
        let Box2(x, y, w, h) = r;
        let op = if m == Module::Host {
            Op::SelectTheme(t.id)
        } else {
            Op::PinTheme(m, t.id)
        };
        let hot = self.area(r, op);
        self.elevate(r, 13);
        self.group(
            r,
            false,
            if hot || cursor {
                p.strong
            } else if active {
                p.accent
            } else {
                p.line
            },
            13,
        );
        self.sample(Box2(x + 10, y + 10, w - 20, h - 65), t.palette);
        self.text(
            Box2(x + 16, y + h - 52, w - 70, 47),
            t.name,
            16,
            if active { p.strong } else { p.ink },
            active,
            false,
        );
        if active {
            self.c
                .surface(Box2(x + w - 42, y + h - 41, 26, 26), p.strong, 13);
            glyph(
                &self.c,
                Box2(x + w - 37, y + h - 36, 16, 16),
                "check",
                p.on_accent(),
            );
        }
    }
}
