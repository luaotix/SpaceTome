//! Plan actions, window list and inline numeric editor.
use super::*;
impl<S: Surface> PageLayout<'_, S> {
    pub(super) fn home(&mut self, app: &View<'_>, b: R) {
        let p = self.p;
        let u = app.state;
        let x = b.x;
        let w = b.w;
        let right = x + w;
        let bottom = b.y + b.h;
        let Some(s) = app.lib.items.get(u.index) else {
            if let Some(prompt) = u.prompt() {
                self.prompt(prompt, r(x, 125, w, 190));
                return;
            }
            self.out.landscape(r(x, 90, w, (b.h / 2).min(320)));
            let y = 112 + (b.h / 2).min(320);
            self.out
                .label(r(x, y, w, 40), "创建第一套布局方案", 19, true, p.ink, true);
            self.button(
                r(x + w / 2 - 55, y + 54, 110, 35),
                "新建方案",
                Name(Naming::New(None)),
                true,
            );
            return;
        };
        let compact = self.h < 770;
        let top = if compact { 109 } else { 127 };
        let mid = (53 + top) / 2;
        let title_w = w - 278;
        self.out.label(
            r(x, 53, title_w, top - 53),
            &s.name,
            if w < 600 { 19 } else { 24 },
            true,
            p.ink,
            false,
        );
        let editing = u.page == Page::Edit;
        if !editing {
            let tw = self
                .out
                .measure(&s.name, if w < 600 { 19 } else { 24 }, true)
                .min(title_w);
            self.button(
                r(x + tw + 9, mid - 15, 30, 30),
                "…",
                Menu(Tools::Plan(u.index)),
                false,
            );
            if !s.entries.is_empty() {
                self.button(
                    r(right - if u.desktop { 235 } else { 112 }, mid - 18, 112, 36),
                    "恢复布局",
                    Run,
                    !u.desktop,
                );
                if u.desktop {
                    self.button(
                        r(right - 112, mid - 18, 112, 36),
                        "启动布局",
                        LaunchPlan,
                        true,
                    )
                }
            }
        } else {
            self.out.label(
                r(right - 190, mid - 16, 190, 32),
                "编辑中 · 保存后生效",
                13,
                false,
                p.soft,
                true,
            )
        }
        if let Some(prompt) = u.prompt() {
            self.prompt(prompt, r(x, bottom - 207, w, 195));
            return;
        }
        let height = if compact {
            (self.h - 465).max(100)
        } else {
            (self.h - 570).min(w * 2 / 5)
        };
        let hero = r(x, top, w, height);
        if s.entries.is_empty() {
            self.out.landscape(hero);
            self.out.label(
                r(x, top + height / 2 - 25, w, 50),
                "添加窗口后可预览布局",
                16,
                true,
                p.over_landscape().ink,
                true,
            );
        }
        let sel = u
            .row
            .filter(|&j| j < s.entries.len())
            .unwrap_or_else(|| s.entries.iter().position(|e| e.id == s.front).unwrap_or(0));
        if !s.entries.is_empty() {
            self.diagram(app, s, hero, sel)
        }
        let y = top + height;
        let bh = if compact { 40 } else { 52 };
        if u.desktop && !s.entries.is_empty() {
            if editing {
                for (dx, label, on) in [(0, "自动归位", s.enabled()), (139, "登录时启动", s.login)]
                {
                    self.out.label(
                        r(x + dx, y, 135, bh),
                        &format!("{label}   {}", if on { "已启用" } else { "未启用" }),
                        13,
                        false,
                        p.soft,
                        false,
                    );
                }
                self.out.fill(r(x + 119, y + bh / 2 - 8, 1, 16), p.line);
            } else {
                self.toggle(x, y + bh / 2 - 16, s.enabled(), Toggle(u.index));
                self.out.fill(r(x + 119, y + bh / 2 - 8, 1, 16), p.line);
                self.toggle(x + 139, y + bh / 2 - 16, s.login, Login)
            }
        }
        if let Some(e) = s.entries.get(sel) {
            let status = if let Some(ed) = app.edit {
                let b = ed.entry.bounds;
                let work = ed.work;
                if !ed.valid {
                    "请检查尺寸和坐标".into()
                } else {
                    let (t, n) = match ed.entry.placement.edges {
                        f if f & 2 != 0 => (
                            "右",
                            i64::from(work.x) + i64::from(work.w) - i64::from(b.x) - i64::from(b.w),
                        ),
                        f if f & 1 != 0 => ("左", i64::from(b.x) - i64::from(work.x)),
                        f if f & 8 != 0 => (
                            "下",
                            i64::from(work.y) + i64::from(work.h) - i64::from(b.y) - i64::from(b.h),
                        ),
                        _ => ("上", i64::from(b.y) - i64::from(work.y)),
                    };
                    format!("距{t}边缘 {} px", grouped(n))
                }
            } else if s.mixed() {
                "部分自动归位".into()
            } else if w < 550 {
                pos(e).to_owned()
            } else {
                format!("{}    {}", name(&e.exe), pos(e))
            };
            let start = (right - self.out.measure(&status, 13, false))
                .max(x + if u.desktop { 290 } else { 25 });
            self.symbol(
                r(start - 23, y + bh / 2 - 8, 16, 16),
                Glyph::Monitor,
                p.soft,
            );
            self.out.label(
                r(start, y, right - start + 2, bh),
                &status,
                13,
                false,
                p.soft,
                false,
            )
        }
        let y = y + bh;
        self.out.fill(r(x, y, w, 1), p.line);
        let area = r(x, y, w, bottom - y);
        if let Some(ed) = app.edit {
            self.editor(&ed.entry, area)
        } else {
            self.list(app, s, area, sel)
        }
    }
    fn editor(&mut self, e: &Entry, b: R) {
        let p = self.p;
        let x = b.x;
        let w = b.w;
        let y = b.y;
        let right = x + w;
        let bottom = b.y + b.h;
        let dense = b.h < 300;
        let head = if dense { 36 } else { 49 };
        let field = if dense { 30 } else { 36 };
        let narrow = w < 670;
        self.button(r(x, y + head / 2 - 14, 27, 28), "‹", Cancel, false);
        self.entry_icon(x + 40, y + head / 2 - 11, 23, e);
        let tw = self.out.measure(name(&e.exe), 15, true).min(w - 315);
        self.out.label(
            r(x + 73, y, tw + 2, head),
            name(&e.exe),
            15,
            true,
            p.ink,
            false,
        );
        self.text(r(x + tw + 85, y, 121, head), "/   尺寸与贴边", p.soft);
        self.out.label(
            r(right - 60, y, 60, head),
            "单位   px",
            13,
            false,
            p.soft,
            false,
        );
        let gap = if narrow { 9 } else { 15 };
        let step = (w + gap) / 4;
        let flags = e.placement.edges;
        for (i, t) in ["宽度", "高度", "横坐标 X", "纵坐标 Y"]
            .into_iter()
            .enumerate()
        {
            let left = x + i as i32 * step;
            let locked = super::super::locked_fields(flags)[i];
            self.out.label(
                r(left, y + head, step - gap, 25),
                t,
                13,
                false,
                p.soft,
                false,
            );
            let box_ = r(left, y + head + 25, step - gap, field);
            self.input(box_, WIDTH + i, locked);
            if locked {
                let b = e.bounds;
                self.text(
                    r(left + 9, box_.y, box_.w - 35, field),
                    &[b.w, b.h, b.x, b.y][i].to_string(),
                    p.soft,
                )
            }
            if box_.w >= 118 {
                self.out.label(
                    r(left + box_.w - 27, box_.y, 23, field),
                    "px",
                    12,
                    false,
                    p.soft,
                    false,
                )
            }
        }
        let y = y + head + 25 + field + if dense { 8 } else { 17 };
        let l = if narrow { 36 } else { 77 };
        let step = if narrow { (w - 36 - 173) / 4 } else { 72 };
        self.text(r(x, y, l, field), "贴边", p.soft);
        for (j, t) in ["左", "右", "上", "下"].into_iter().enumerate() {
            let bit = 1 << j;
            self.button(
                r(x + l + step * j as i32, y, step - 5, field),
                t,
                Edge(bit),
                flags & bit != 0,
            )
        }
        let sw = if narrow { 56 } else { 72 };
        if w >= 670 {
            self.text(r(right - 3 * sw - 57, y, 52, field), "启动时", p.soft)
        }
        for (i, m) in [Show::Normal, Show::Minimized, Show::Maximized]
            .into_iter()
            .enumerate()
        {
            self.button(
                r(right - (3 - i as i32) * sw + 4, y, sw - 4, field),
                m.label(),
                Mode(m),
                m == e.launch.show,
            )
        }
        let y = y + field + if dense { 8 } else { 17 };
        self.text(r(x, y, 74, field), "启动参数", p.soft);
        self.input(r(x + 77, y, w - 77, field), ARGS, false);
        let h = if dense { 46 } else { 82 };
        let cy = bottom - h / 2;
        self.out.fill(r(x, bottom - h, w, 1), p.line);
        self.button(r(x, cy - 16, 98, 32), "试应用", Trial, false);
        if w > 600 {
            self.out.label(
                r(x + 114, cy - 16, w - 300, 32),
                "拖动亮边调整尺寸    ↑ ↓ 微调 1 px    Shift × 10",
                12,
                false,
                p.soft,
                false,
            )
        }
        self.button(r(right - 159, cy - 16, 60, 32), "取消", Cancel, false);
        self.button(r(right - 85, cy - 16, 85, 32), "保存", Act::Ok, true)
    }
    fn list(&mut self, app: &View<'_>, s: &Scheme, b: R, sel: usize) {
        let p = self.p;
        let x = b.x;
        let y = b.y;
        let w = b.w;
        let right = x + w;
        let compact = b.h < 315;
        let head = if compact { 44 } else { 59 };
        let row = if compact { 47 } else { 57 };
        self.out
            .label(r(x, y, 70, head), "窗口清单", 16, true, p.ink, false);
        let badge = r(
            x + 74,
            y + head / 2 - 10,
            if s.entries.len() < 10 { 23 } else { 34 },
            20,
        );
        self.out.tile(badge, p.even, p.even, 10);
        self.out
            .label(badge, &s.entries.len().to_string(), 12, false, p.soft, true);
        self.button(
            r(right - 99, y + head / 2 - 15, 99, 31),
            "添加窗口",
            Add(None),
            false,
        );
        let wide = w >= 745;
        let snug = w < 600;
        let ops = right - 75;
        let state = ops - if snug { 57 } else { (w * 15 / 100).min(136) };
        let snap = state - if snug { 92 } else { (w * 18 / 100).max(117) };
        let xy = snap - if wide { w * 16 / 100 } else { 0 };
        let dim = xy - if snug { 96 } else { (w * 17 / 100).max(110) };
        let header = if compact { 23 } else { 29 };
        for (col, t) in [
            (x + 13, "应用"),
            (dim, "尺寸"),
            (xy, if wide { "位置 (X, Y)" } else { "" }),
            (snap, "贴边"),
            (state, "启动状态"),
            (ops + 14, "操作"),
        ] {
            self.out
                .label(r(col, y + head, 95, header), t, 12, false, p.soft, false)
        }
        let sy = y + head + header;
        let base = self.begin(
            1,
            r(x - 2, sy, w + 15, b.h - head - header - 4),
            row * s.entries.len() as i32,
            self.reveal.then_some((row * sel as i32, row)),
        );
        let report = app.report.0 == s.fingerprint();
        for (j, e) in s.entries.iter().enumerate() {
            let yy = base + row * j as i32;
            if yy + row <= sy || yy >= b.y + b.h {
                continue;
            }
            let mid = yy + row / 2;
            let rect = r(x, yy + 1, w, row - 3);
            let active = sel == j;
            let hot = rect.contains(self.pt.0, self.pt.1);
            if active || hot {
                let bg = if active { p.selected } else { p.hover };
                self.out.tile(
                    rect,
                    bg,
                    if active { mix(bg, p.accent, 122) } else { bg },
                    7,
                )
            }
            self.hit(rect, Row(j));
            self.out.tile(
                r(x + 2, mid - 13, 3, 26),
                self.p.group(j),
                self.p.group(j),
                1,
            );
            let tx = x + if snug { 37 } else { 50 };
            self.entry_icon(tx - 33, mid - 12, 24, e);
            let result = report.then(|| app.report.1.get(j)).flatten();
            let detail = if let Some(t) = result {
                t.as_str()
            } else if !wide {
                ""
            } else if s.entries.iter().any(|v| v.id != e.id && v.exe == e.exe) {
                &e.title
            } else {
                ""
            };
            let mut title = name(&e.exe).to_string();
            if s.front == e.id {
                title.insert_str(0, "☆ ")
            }
            let slot = dim - tx - 7;
            self.out.label(
                r(tx, mid - if detail.is_empty() { 11 } else { 20 }, slot, 22),
                &title,
                if snug { 12 } else { 14 },
                active,
                p.ink,
                false,
            );
            if !detail.is_empty() {
                self.out
                    .label(r(tx, mid + 1, slot, 19), detail, 12, false, p.strong, false)
            }
            let font = if snug { 12 } else { 14 };
            self.out.label(
                r(
                    dim,
                    if wide { yy } else { mid - 21 },
                    xy - dim - 3,
                    if wide { row } else { 22 },
                ),
                &dims(e.bounds),
                font,
                false,
                p.ink,
                false,
            );
            self.out.label(
                r(
                    if wide { xy } else { dim },
                    if wide { yy } else { mid + 1 },
                    if wide { snap - xy - 4 } else { xy - dim - 3 },
                    if wide { row } else { 19 },
                ),
                &format!("{}, {}", e.bounds.x, e.bounds.y),
                if wide { 14 } else { 12 },
                false,
                if wide { p.ink } else { p.soft },
                false,
            );
            let delta = if snug { 0 } else { 23 };
            if !snug {
                self.symbol(
                    r(snap, mid - 8, 16, 16),
                    edge_icon(e.placement.edges),
                    if active { p.strong } else { p.soft },
                )
            }
            self.out.label(
                r(snap + delta, yy, state - snap - delta - 2, row),
                pos(e),
                font,
                false,
                if s.mixed() && e.placement.auto {
                    p.strong
                } else {
                    p.ink
                },
                false,
            );
            self.out.label(
                r(state, yy, ops - state, row),
                e.launch.show.label(),
                font,
                false,
                p.soft,
                false,
            );
            self.button(r(ops, mid - 15, 30, 30), "编辑", Edit(j), false);
            self.button(
                r(ops + 32, mid - 15, 30, 30),
                "…",
                Menu(Tools::Entry(j)),
                false,
            )
        }
        self.end(1)
    }
}
