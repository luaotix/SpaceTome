//! Title bar, navigation and common controls.
use super::*;
use space_theme::Finish;
impl<S: Surface> PageLayout<'_, S> {
    pub(super) fn symbol(&self, b: R, g: Glyph, ink: u32) {
        self.out.symbol(b, g, ink, b.center())
    }
    pub(super) fn button(&mut self, b: R, t: &str, a: Act, primary: bool) {
        let p = self.p;
        let hot = self.hover == Some(a) && self.enabled(a);
        let icon = match t {
            "分组" => Some(Glyph::Folder),
            "＋" => Some(Glyph::Plus),
            "…" => Some(Glyph::More),
            "−" => Some(Glyph::Minus),
            "×" => Some(Glyph::Cross),
            "‹" => Some(Glyph::Back),
            "✓" => Some(Glyph::Check),
            "编辑" => Some(Glyph::Pencil),
            "最大化" if a == Maximize => Some(Glyph::Max),
            _ => None,
        };
        let lit = matches!(a, Edge(_) | Mode(_)) && primary;
        let ink = if lit {
            p.strong
        } else if primary {
            p.on_accent()
        } else if icon.is_some() && !hot {
            p.soft
        } else {
            p.ink
        };
        if p.tactile() {
            let shape = if lit {
                Finish::Mint
            } else if primary {
                Finish::Teal
            } else if hot {
                Finish::Amber
            } else {
                Finish::Ivory
            };
            self.out.tile(r(b.x, b.y + 2, b.w, b.h), p.line, p.line, 7);
            self.out.finish(b, shape, 7);
        } else if primary || hot || icon.is_none() {
            let bg = if lit {
                p.selected
            } else if primary {
                if hot {
                    p.accent
                } else {
                    p.strong
                }
            } else if hot {
                p.hover
            } else {
                p.card
            };
            self.out.tile(
                b,
                bg,
                if lit {
                    p.strong
                } else if primary || hot {
                    bg
                } else {
                    p.line
                },
                7,
            );
        }
        if let Some(g) = icon {
            self.symbol(r(b.x + b.w / 2 - 8, b.y + b.h / 2 - 8, 16, 16), g, ink)
        } else {
            let g = match a {
                LaunchPlan => Some(Glyph::Play),
                Run => Some(Glyph::Restore),
                Trial => Some(Glyph::Eye),
                Add(None) => Some(Glyph::Plus),
                Act::Ok if t == "保存" => Some(Glyph::Check),
                Edge(bit) if b.w >= 52 => Some(edge_icon(bit)),
                _ => None,
            };
            let size = if b.w < 62 || matches!(a, Mode(_)) {
                13
            } else {
                14
            };
            if let Some(g) = g.filter(|_| b.w >= 48) {
                let start =
                    b.x + ((b.w - self.out.measure(t, size, primary && !lit) - 22) / 2).max(4);
                self.symbol(r(start, b.y + b.h / 2 - 8, 16, 16), g, ink);
                self.out.label(
                    r(start + 21, b.y, b.x + b.w - start - 22, b.h),
                    t,
                    size,
                    primary && !lit,
                    ink,
                    false,
                )
            } else {
                self.out.label(b, t, size, primary && !lit, ink, true)
            }
        }
        self.hit(b, a)
    }
    pub(super) fn toggle(&mut self, x: i32, y: i32, on: bool, a: Act) {
        let p = self.p;
        let (title, dx) = if a == Login {
            ("登录时启动", 80)
        } else {
            ("自动归位", 67)
        };
        let b = r(x - 4, y, dx + 42, 32);
        if self.hover == Some(a) {
            self.out.tile(b, p.hover, p.hover, 6)
        }
        self.text(r(x, y, dx, 32), title, p.ink);
        let bg = if on { p.strong } else { p.rim };
        self.out.tile(r(x + dx, y + 7, 33, 18), bg, bg, 9);
        let dot = if on { p.on_accent() } else { 0xf6f8fc };
        if p.tactile() {
            self.out.finish(
                r(x + dx + if on { 16 } else { 0 }, y + 7, 17, 17),
                Finish::Ivory,
                8,
            );
        } else {
            self.out.tile(
                r(x + dx + if on { 18 } else { 3 }, y + 10, 12, 12),
                dot,
                dot,
                6,
            );
        }
        self.hit(b, a)
    }
    pub(super) fn miniature(&self, x: i32, y: i32, s: &Scheme) {
        let g = match s.entries.len() {
            0 => Glyph::Grid3,
            1 => Glyph::Grid1,
            2 if s.entries[0].bounds.y == s.entries[1].bounds.y => Glyph::Grid1,
            2 => Glyph::Grid2,
            3 => Glyph::Grid4,
            _ => Glyph::Grid0,
        };
        self.symbol(r(x, y - 2, 18, 18), g, self.p.soft)
    }
    pub(super) fn header(&mut self, u: &State, l: &Library, side: i32) {
        let p = self.p;
        let w = self.w;
        let h = self.h;
        self.out.fill(r(0, 0, w, 53), p.bar);
        if p.tactile() {
            self.out.veneer(r(0, 0, w, 53));
            self.out.fill(r(0, 53, w, h - 53), p.paper);
        } else if let Some(colors) = p.surface(h) {
            self.out.gradient(r(0, 0, w, h), colors, 0);
        } else {
            for i in 0..64 {
                let opacity = (i - 31i32).unsigned_abs();
                let col = mix(
                    p.bar,
                    if i < 31 { p.accent } else { p.blue },
                    opacity * if i < 31 { 36 } else { 21 } / 32,
                );
                self.out
                    .fill(r(i * w / 64, 0, (i + 1) * w / 64 - i * w / 64, 53), col);
            }
        }
        self.out.fill(r(0, 52, w, 1), p.line);
        if !p.continuous() {
            self.out
                .fill(r(0, 53, side, h - 53), mix(p.settings, p.paper, 60));
        }
        self.out.fill(r(side, 53, 1, h - 53), p.line);
        if p.tactile() {
            for y in (92..h - 24).step_by(85) {
                self.out.finish(r(side - 6, y, 12, 7), Finish::Brass, 3);
            }
        }
        self.hit(r(0, 0, w, 52), Drag);
        self.symbol(r(20, 13, 27, 27), Glyph::Layout, p.strong);
        self.out
            .label(r(57, 0, 45, 52), "窗序", 18, true, p.ink, false);
        let gear = w - if u.pin { 200 } else { 83 };
        let right = gear - if u.desktop { 16 } else { 118 };
        let left = if right >= 510 {
            self.out
                .label(r(106, 1, 112, 52), "SpaceLayout", 15, false, p.soft, false);
            232
        } else {
            106
        };
        self.out.fill(r(left - 6, 17, 1, 18), p.rim);
        if !u.desktop {
            self.button(r(gear - 110, 11, 92, 31), "打乱位置", Mix, false)
        }
        self.out.fill(r(gear - 10, 18, 1, 17), p.rim);
        let controls = [Menu(Tools::Themes), Pin, Min, Maximize, Close];
        for (i, &a) in controls[..if u.pin { 5 } else { 2 }].iter().enumerate() {
            let b = r(gear + i as i32 * 39, 10, 32, 32);
            let hot = self.hover == Some(a) && self.enabled(a);
            if hot {
                self.out.tile(b, p.hover, p.hover, 7);
            }
            let ink = if !self.enabled(a) {
                p.rim
            } else if hot || (a == Pin && u.pin) {
                p.strong
            } else {
                p.soft
            };
            self.out.window_icon(b, a, u.pin, ink);
            self.hit(b, a);
        }
        let hint = if !u.message.is_empty() {
            &u.message
        } else if u.naming().is_some() {
            "输入名称后按 Enter 确认，Esc 取消"
        } else {
            match u.hover {
                Some(Row(j)) => l
                    .items
                    .get(u.index)
                    .and_then(|s| s.entries.get(j))
                    .map_or("", |e| &e.path),
                Some(LaunchPlan) => "启动缺少的软件并调整已有窗口，多个匹配时跳过",
                Some(Run) => "只调整已打开的窗口",
                Some(Login) => "下次登录时启动，不会更改计划任务",
                Some(Handle(0)) => "沿未锁定的方向拖动窗口",
                Some(Handle(_)) => "拖动调整尺寸，贴边方向保持不变",
                Some(Rules) => "查看自动归位方案",
                Some(Refresh) => "刷新窗口和尺寸，保留仍可用的选择",
                _ if u.page == Page::Add => "Enter 确认，Esc 取消",
                Some(Name(Naming::NewGroup)) => "新建分组",
                Some(Pin) if u.pin => "取消常驻",
                Some(Pin) => "常驻",
                Some(Menu(Tools::Themes)) if u.inherit => "跟随 SpaceTome",
                _ if !u.desktop => "独立示例 · 只操作示例窗口",
                _ if u.page == Page::Edit => "Enter 保存，Esc 取消",
                _ => "双击窗口行编辑",
            }
        };
        self.summary(u, l, left, right, hint);
        let key = r(20, h - 41, 68, 24);
        self.out.tile(key, p.card, p.line, 5);
        self.out.label(key, "空格 + F7", 12, false, p.soft, true);
        self.out.label(
            r(97, h - 41, side - 99, 24),
            "打开窗序",
            12,
            false,
            p.soft,
            false,
        );
    }

    fn summary(&mut self, u: &State, l: &Library, left: i32, right: i32, hint: &str) {
        let p = self.p;
        let count = l.items.iter().filter(|s| s.enabled()).count();
        let login = l
            .items
            .iter()
            .find(|s| s.login)
            .map_or("未启用", |s| s.name.as_str());
        let available = right - left;
        let tight = available < 300;
        let size = if tight { 12 } else { 13 };
        let amount = if tight {
            format!("{} 套", grouped(count))
        } else {
            format!("{} 套方案", grouped(count))
        };
        let rules_w = if tight {
            94
        } else {
            103 + self.out.measure(&amount, size, false)
        };
        let login_w = if !u.desktop {
            0
        } else if tight {
            available - rules_w
        } else {
            (110 + self.out.measure(login, size, false))
                .min(196)
                .min(available - rules_w)
        };
        let info_w = self.out.measure(hint, 13, false) + 26;
        let stacked = available - rules_w - login_w < 166
            || (!u.message.is_empty() && info_w > available - rules_w - login_w);
        let cy = if stacked { 14 } else { 26 };
        let y = cy - 12;
        let rules = r(
            left,
            cy - if stacked { 12 } else { 16 },
            rules_w,
            if stacked { 24 } else { 32 },
        );
        if self.hover == Some(Rules) || u.page == Page::Rules {
            self.out.tile(rules, p.hover, p.hover, 6)
        }
        self.hit(rules, Rules);
        let mut x = left + 8;
        if !tight {
            self.symbol(r(x, cy - 8, 16, 16), Glyph::Auto, p.accent);
            x += 23;
        }
        let label = if tight { 52 } else { 60 };
        self.out
            .label(r(x, y, label, 24), "自动归位", size, false, p.soft, false);
        self.out.label(
            r(x + label, y, left + rules_w - x - label, 24),
            &amount,
            size,
            false,
            p.strong,
            false,
        );
        let login_x = left + rules_w;
        if u.desktop {
            self.out.fill(r(login_x, cy - 7, 1, 14), p.rim);
            let mut x = login_x + if tight { 8 } else { 14 };
            if !tight {
                self.symbol(r(x, cy - 8, 16, 16), Glyph::Power, p.accent);
                x += 23;
            }
            let (caption, width) = if tight {
                ("登录", 30)
            } else {
                ("登录启动", 60)
            };
            self.out
                .label(r(x, y, width, 24), caption, size, false, p.soft, false);
            self.out.label(
                r(x + width, y, login_x + login_w - x - width, 24),
                login,
                size,
                false,
                p.strong,
                false,
            );
        }
        let (start, y) = if stacked {
            (left + 8, 26)
        } else {
            ((right - info_w).max(login_x + login_w + 8), 14)
        };
        self.symbol(r(start, y + 5, 14, 14), Glyph::Info, p.accent);
        self.out.label(
            r(start + 21, y, right - start - 21, 24),
            hint,
            size,
            false,
            if u.message.is_empty() {
                p.soft
            } else {
                p.strong
            },
            false,
        );
    }
}
