//! Recorded workspace preview and placement handles.
use super::super::{project, screen_pairs, screens_fallback};
use super::*;
impl<S: Surface> PageLayout<'_, S> {
    fn outline(&self, b: R, c: u32, n: i32) {
        for line in [
            r(b.x, b.y, b.w, n),
            r(b.x, b.y + b.h - n, b.w, n),
            r(b.x, b.y, n, b.h),
            r(b.x + b.w - n, b.y, n, b.h),
        ] {
            self.out.fill(line, c)
        }
    }
    pub(super) fn diagram(&mut self, app: &View<'_>, s: &Scheme, b: R, sel: usize) {
        let u = app.state;
        let editing = app.edit.is_some();
        self.out.landscape(b);
        let mut scheme = std::borrow::Cow::Borrowed(s);
        if let Some(ed) = app.edit {
            scheme.to_mut().entries[sel] = ed.entry.clone()
        }
        let pairs = screen_pairs(app.edit.as_ref().map_or(&s.screen, |e| &e.screen));
        let mut screens: Vec<_> = pairs.iter().map(|v| v.0).collect();
        if screens.is_empty() {
            screens = screens_fallback(&scheme)
        }
        let compact = b.h < 190 || b.w < 590;
        let side = if compact { 72 } else { 135 };
        let v = if compact { 12 } else { 30 };
        let area = b.inset(side, v);
        let map = project(&scheme, &screens, area, Some(sel));
        self.layout.ratio = map.ratio;
        let backdrop = self.p.over_landscape();
        let white = backdrop.ink;
        let soft = backdrop.soft;
        let labels = !compact;
        if labels {
            self.symbol(r(b.x + 17, b.y + 16, 18, 18), Glyph::Monitor, white);
            let t = match pairs.len() {
                0 => "窗口范围".into(),
                1 => "主屏".into(),
                n => format!("{} 块屏幕", grouped(n)),
            };
            self.text(r(b.x + 43, b.y + 9, 85, 31), &t, white);
            if let [(full, work)] = pairs.as_slice() {
                self.out.label(
                    r(b.x + 17, b.y + 39, 117, 25),
                    &dims(*full),
                    13,
                    false,
                    soft,
                    false,
                );
                let y = b.y + b.h - 33;
                self.out.label(
                    r(b.x + 16, y, 158, 24),
                    &format!("工作区   {}", dims(*work)),
                    12,
                    false,
                    white,
                    false,
                );
                let gap = (full.w - work.w).max(full.h - work.h);
                if gap > 0 {
                    self.out.label(
                        r(b.x + b.w - 126, y, 120, 24),
                        &format!("任务栏   {} px", grouped(gap)),
                        12,
                        false,
                        white,
                        true,
                    )
                }
            }
        }
        let mut left = b.x + b.w;
        for (idx, z) in map.screens.iter().enumerate() {
            let screen = *z;
            left = left.min(screen.x);
            let rim = r(screen.x - 6, screen.y - 6, screen.w + 12, screen.h + 12);
            if self.p.tactile() {
                self.out.finish(rim, space_theme::Finish::Inset, 4);
                self.out.fill(screen, 0xfffcf3);
                for x in (screen.x + 14..screen.x + screen.w).step_by(14) {
                    self.out.fill(r(x, screen.y, 1, screen.h), 0xe1e9de);
                }
                for y in (screen.y + 14..screen.y + screen.h).step_by(14) {
                    self.out.fill(r(screen.x, y, screen.w, 1), 0xe1e9de);
                }
            } else {
                self.out.overlay(rim, backdrop.paper, 154);
            }
            self.outline(rim, backdrop.rim, 1);
            self.outline(screen, backdrop.soft, 1);
            if let Some((full, work)) = pairs.get(idx) {
                let scale = |n: i32| (n as f64 * map.ratio).round() as i32;
                let x = screen.x;
                let y = screen.y;
                let w = screen.w;
                let h = screen.h;
                for (size, vertical, after) in [
                    (work.x - full.x, true, false),
                    (full.x + full.w - work.x - work.w, true, true),
                    (work.y - full.y, false, false),
                    (full.y + full.h - work.y - work.h, false, true),
                ] {
                    if size <= 0 {
                        continue;
                    }
                    let n = scale(size).max(1).min(if vertical { w } else { h });
                    for k in 0..n {
                        let color = backdrop.selected;
                        let col = if vertical {
                            r(if after { x + w - n + k } else { x + k }, y, 1, h)
                        } else {
                            r(x, if after { y + h - n + k } else { y + k }, w, 1)
                        };
                        self.out.fill(col, color);
                        for j in ((6 - k % 6)..if vertical { h } else { w }).step_by(6) {
                            self.out.fill(
                                r(
                                    col.x + if vertical { 0 } else { j },
                                    col.y + if vertical { j } else { 0 },
                                    1,
                                    1,
                                ),
                                backdrop.soft,
                            )
                        }
                    }
                }
            }
        }
        let s = scheme.as_ref();
        for &(i, z) in &map.windows {
            if u.solo && i != sel {
                continue;
            }
            let a = z;
            let e = &s.entries[i];
            let active = i == sel;
            let color = self.p.group(i);
            if self.p.tactile() && a.w > 8 && a.h > 8 {
                self.out
                    .tile(r(a.x + 2, a.y + 3, a.w, a.h), 0xc6aa7e, 0xbca07c, 4);
                self.out.tile(
                    a,
                    mix(space_theme::Finish::index(i), 0xfffced, 110),
                    color,
                    5,
                );
                self.out.fill(r(a.x + 2, a.y + 2, a.w - 4, 1), 0xfff9e7);
                self.out.fill(
                    r(a.x + 2, a.y + a.h - 3, a.w - 4, 2),
                    space_theme::Finish::index(i),
                );
            } else {
                self.out.overlay(
                    a,
                    if active { backdrop.selected } else { color },
                    if active { 188 } else { 29 },
                );
            }
            self.outline(a, color, if active { 2 } else { 1 });
            if !editing {
                self.hit(a, Row(i))
            }
            if !active {
                continue;
            }
            let x = a.x;
            let y = a.y;
            let w = a.w;
            let h = a.h;
            if w > 42 && h > 50 {
                self.out.overlay(r(x + 1, y + 1, w - 2, 17), color, 73);
                for j in 1..4 {
                    self.out
                        .tile(r(x + w - 7 * j - 5, y + 8, 3, 3), color, color, 2)
                }
            }
            let cx = x + w / 2;
            let cy = y + h / 2;
            if w >= 32 && h >= 30 {
                let large = h >= 111 && w > 120;
                let n = if large { 32 } else { 20 };
                self.entry_icon(cx - n / 2, cy - if large { 40 } else { 10 }, n, e);
                if large {
                    self.out.label(
                        r(x + 5, cy - 2, w - 10, 26),
                        name(&e.exe),
                        15,
                        true,
                        white,
                        true,
                    );
                    self.out.label(
                        r(x + 5, cy + 23, w - 10, 20),
                        &dims(e.bounds),
                        13,
                        false,
                        soft,
                        true,
                    )
                }
            }
            let f = e.placement.edges;
            if editing {
                if f & 3 == 0 || f & 12 == 0 {
                    self.hit(a, Handle(0))
                }
                if labels && w >= 96 {
                    let line = |x: i32, y: i32, width: i32, t: &str, c: &mut Self| {
                        let mid = x + width / 2;
                        if c.p.tactile() {
                            // Knock the ticks out behind the dimension. The
                            // number should stay legible above the top ruler.
                            c.out
                                .tile(r(x - 2, y - 9, width + 4, 18), 0xfffae8, 0xcda66d, 4);
                            for end in [x + 3, x + width - 4] {
                                c.out.fill(r(end, y - 3, 1, 7), backdrop.soft);
                            }
                            c.out
                                .label(r(x, y - 9, width, 18), t, 12, false, white, true);
                            return;
                        }
                        c.out.fill(r(x, y, width / 2 - 26, 1), backdrop.soft);
                        c.out.fill(r(mid + 26, y, width / 2 - 26, 1), backdrop.soft);
                        c.out
                            .label(r(mid - 34, y - 12, 68, 24), t, 12, false, white, true)
                    };
                    line(x, b.y + 13, w, &format!("{} px", grouped(e.bounds.w)), self);
                    if pairs.len() == 1 && x - left > 65 {
                        line(
                            left,
                            b.y + b.h - 15,
                            x - left,
                            &format!(
                                "{} px",
                                grouped(i64::from(e.bounds.x) - i64::from(pairs[0].0.x))
                            ),
                            self,
                        )
                    }
                    if h > 65 && x + w + 76 < b.x + b.w {
                        let xx = x + w + 36;
                        self.out.fill(r(xx, y, 1, h / 2 - 12), backdrop.soft);
                        self.out.fill(r(xx, cy + 12, 1, h / 2 - 12), backdrop.soft);
                        self.out
                            .overlay(r(xx - 34, cy - 10, 68, 20), backdrop.paper, 155);
                        self.out.label(
                            r(xx - 35, cy - 11, 70, 22),
                            &format!("{} px", grouped(e.bounds.h)),
                            12,
                            false,
                            white,
                            true,
                        )
                    }
                }
            }
            for (bit, xx, yy, vertical) in [
                (1, x, cy, true),
                (2, x + w, cy, true),
                (4, cx, y, false),
                (8, cx, y + h, false),
            ] {
                let locked = f & bit != 0;
                if !locked && !editing {
                    continue;
                }
                let len = if vertical { h } else { w };
                if len < 14 {
                    continue;
                }
                let n = (len / 2).min(if locked { 62 } else { 34 });
                let thick = if locked { 4 } else { 6 };
                let mark = if vertical {
                    r(xx - thick / 2, yy - n / 2, thick, n)
                } else {
                    r(xx - n / 2, yy - thick / 2, n, thick)
                };
                self.out
                    .tile(mark, color, if locked { color } else { backdrop.paper }, 3);
                if !locked {
                    self.hit(
                        if vertical {
                            r(xx - 6, yy - n / 2 - 4, 12, n + 8)
                        } else {
                            r(xx - n / 2 - 4, yy - 6, n + 8, 12)
                        },
                        Handle(bit),
                    )
                }
            }
        }
        if editing {
            return;
        }
        let cap = ((b.h - 16) / 36).max(1) as usize;
        let count = cap.min(s.entries.len());
        let first = sel.saturating_sub(count / 2).min(s.entries.len() - count);
        let dock = r(
            left - 64,
            b.y + (b.h - count as i32 * 36 - 8) / 2,
            44,
            count as i32 * 36 + 8,
        );
        if dock.x >= b.x + 3 && (!labels || dock.x >= b.x + 120) {
            self.out.overlay(dock, backdrop.paper, 213);
            for j in 0..count {
                let i = first + j;
                let t = r(dock.x + 5, dock.y + 5 + j as i32 * 36, 34, 34);
                if i == sel || self.hover == Some(Row(i)) {
                    self.out.tile(t, backdrop.selected, self.p.group(i), 7)
                }
                self.entry_icon(t.x + 6, t.y + 6, 22, &s.entries[i]);
                self.hit(t, Row(i))
            }
        }
        let xx = b.x + b.w - if compact { 65 } else { 91 };
        let yy = b.y + if compact { 6 } else { 14 };
        let n = if compact { 28 } else { 34 };
        self.out
            .tile(r(xx - 2, yy, n * 2 + 4, 32), backdrop.bar, backdrop.rim, 7);
        for (k, g) in [Glyph::Layers, Glyph::Single].into_iter().enumerate() {
            let t = r(xx + k as i32 * n, yy + 2, n - 1, 28);
            if (k == 1) == u.solo {
                self.out.tile(t, backdrop.rim, backdrop.rim, 6)
            }
            self.symbol(r(t.x + n / 2 - 8, t.y + 6, 16, 16), g, white);
            let action = Solo(k == 1);
            self.hit(t, action);
        }
    }
}
