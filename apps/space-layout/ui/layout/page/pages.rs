//! Auto placement rules, candidate windows, add and problems pages.
use super::*;
impl<S: Surface> PageLayout<'_, S> {
    pub(super) fn other(&mut self, app: &View<'_>, b: R) {
        let u = app.state;
        let x = b.x;
        let w = b.w;
        let right = x + w;
        let bottom = b.y + b.h;
        let (heading, sub) = match u.page {
            Page::Rules => (
                "自动归位",
                "按方案整体开启。同一软件只能在一个方案中自动归位。",
            ),
            Page::Problems => ("恢复结果", "未能恢复的窗口"),
            Page::Pick => (
                "选择匹配窗口",
                app.picker.map_or("", |pick| pick.label.as_str()),
            ),
            _ if app.list.replacing.is_some() => {
                ("重新记录", "选择一个窗口，更新位置和尺寸，保留原贴边方向。")
            }
            _ => ("添加窗口", "勾选一个或多个普通窗口，记录当前位置和尺寸。"),
        };
        self.out
            .label(r(x, 52, w - 139, 60), heading, 20, true, self.p.ink, false);
        if u.page == Page::Add {
            self.button(r(right - 116, 65, 116, 33), "刷新列表", Refresh, false)
        } else {
            self.button(r(right - 116, 65, 116, 33), "‹  返回", Cancel, false)
        }
        if let Some(p) = u.prompt() {
            self.prompt(p, r(x, 114, w, 196));
            return;
        }
        self.text(r(x, 111, w, 32), sub, self.p.soft);
        self.out.fill(r(x, 149, w, 1), self.p.line);
        if u.page == Page::Rules {
            let total = app
                .lib
                .items
                .iter()
                .filter(|s| s.enabled())
                .map(|s| 54 + s.entries.iter().filter(|e| e.placement.auto).count() as i32 * 46)
                .sum();
            if total == 0 {
                self.out.label(
                    r(x, 191, w, 47),
                    "尚未开启自动归位。请在预览下方开启。",
                    15,
                    false,
                    self.p.soft,
                    true,
                );
                return;
            }
            let mut y = self.begin(1, r(x, 153, w + 12, bottom - 161), total, None);
            for (idx, s) in app
                .lib
                .items
                .iter()
                .enumerate()
                .filter(|(_, s)| s.enabled())
            {
                if y + 54 > 153 && y < bottom {
                    self.out
                        .tile(r(x, y + 9, w, 42), self.p.selected, self.p.selected, 5);
                    self.miniature(x + 11, y + 23, s);
                    self.out.label(
                        r(x + 42, y + 9, w - 185, 42),
                        &format!("{}   ›   {}", s.name, s.group),
                        15,
                        true,
                        self.p.strong,
                        false,
                    );
                    self.hit(r(x, y + 9, w - 152, 42), Go(idx, None));
                    if s.mixed() {
                        self.button(
                            r(right - 148, y + 14, 145, 32),
                            "关闭部分归位",
                            Toggle(idx),
                            false,
                        )
                    } else {
                        self.toggle(right - 114, y + 14, true, Toggle(idx))
                    }
                }
                y += 54;
                for (j, e) in s
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.placement.auto)
                {
                    if y + 46 > 153 && y < bottom {
                        self.entry_icon(x + 13, y + 12, 21, e);
                        self.text(r(x + 48, y, w - 294, 46), name(&e.exe), self.p.ink);
                        self.text(r(right - 233, y, 108, 46), pos(e), self.p.strong);
                        self.text(r(right - 116, y, 113, 46), &dims(e.bounds), self.p.soft);
                        self.out.fill(r(x, y + 45, w, 1), self.p.line);
                        self.hit(r(x, y, w, 46), Go(idx, Some(j)))
                    }
                    y += 46
                }
            }
            self.end(1);
            return;
        }
        let pick = app.picker;
        let windows = pick.map_or(&app.list.windows, |p| &p.windows);
        let problems = u.page == Page::Problems;
        let n = if problems {
            app.problems.len()
        } else {
            windows.len()
        };
        if n == 0 {
            self.out.label(
                r(x, 194, w, 39),
                "没有可记录的普通窗口",
                15,
                false,
                self.p.soft,
                true,
            )
        }
        let base = self.begin(1, r(x, 151, w + 12, bottom - 217), n as i32 * 55, None);
        for j in 0..n {
            let y = base + j as i32 * 55;
            if y + 55 < 151 || y > bottom - 66 {
                continue;
            }
            let b = r(x, y, w, 54);
            if problems {
                self.text(b, &app.problems[j], self.p.ink);
                continue;
            }
            let win = &windows[j];
            let selected = app.list.picked.contains(&j) && pick.is_none();
            let tag = if pick.is_some() {
                None
            } else {
                match app.list.marks[j] {
                    selection::Mark::Recorded(row) if Some(row) == app.list.replacing => {
                        Some("当前记录")
                    }
                    selection::Mark::Recorded(_) => Some("已记录"),
                    selection::Mark::Ambiguous { .. } => Some("待辨认"),
                    selection::Mark::Free => None,
                }
            };
            if selected || b.contains(self.pt.0, self.pt.1) {
                self.out.tile(b, self.p.selected, self.p.selected, 4)
            }
            let exe = win.path.rsplit('\\').next().unwrap_or("");
            if pick.is_none() {
                if app.list.blocked(j) && !selected {
                    self.out
                        .label(r(x + 8, y + 15, 22, 24), "—", 14, true, self.p.soft, true);
                } else {
                    self.out.tile(
                        r(x + 10, y + 18, 18, 18),
                        if selected {
                            self.p.strong
                        } else {
                            self.p.field
                        },
                        self.p.rim,
                        4,
                    );
                    if selected {
                        self.out.label(
                            r(x + 10, y + 17, 18, 19),
                            "✓",
                            14,
                            true,
                            self.p.on_accent(),
                            true,
                        )
                    }
                }
            }
            if let Some(t) = tag {
                self.out
                    .tile(r(right - 198, y + 14, 68, 25), self.p.card, self.p.line, 5);
                self.out.label(
                    r(right - 198, y + 14, 68, 25),
                    t,
                    12,
                    true,
                    self.p.accent,
                    true,
                );
            }
            let label_width = w - 209 - if tag.is_some() { 86 } else { 0 };
            self.icon(x + 41, y + 16, 23, &win.path, exe);
            self.out.label(
                r(x + 76, y + 4, label_width, 23),
                name(exe),
                14,
                true,
                self.p.ink,
                false,
            );
            self.out.label(
                r(x + 76, y + 26, label_width, 23),
                &win.title,
                13,
                false,
                self.p.soft,
                false,
            );
            self.text(r(right - 118, y, 115, 54), &dims(win.visible), self.p.soft);
            self.hit(
                b,
                if pick.is_some() {
                    Candidate(j)
                } else {
                    Check(j)
                },
            );
            self.out.fill(r(x + 8, y + 54, w - 16, 1), self.p.line);
        }
        self.end(1);
        if u.page == Page::Add {
            self.text(
                r(x, bottom - 51, w - 211, 38),
                &format!("已选 {} 个窗口", grouped(app.list.picked.len())),
                self.p.soft,
            );
            self.button(r(right - 198, bottom - 49, 65, 34), "取消", Cancel, false);
            self.button(
                r(right - 125, bottom - 49, 125, 34),
                if app.list.replacing.is_some() {
                    "重新记录"
                } else {
                    "添加所选窗口"
                },
                Act::Ok,
                true,
            );
        } else if pick.is_some_and(|p| !p.trial) {
            self.button(r(right - 88, bottom - 49, 88, 34), "跳过", Skip, false)
        }
    }
}
