use super::*;
use space_core::grouped;

impl Painter<'_> {
    fn shortcuts(&self, pairs: &[(u8, &str)]) -> String {
        pairs
            .iter()
            .filter_map(|&(id, name)| {
                let k = self.state.key_for(id);
                (k != prefs::NONE).then(|| format!("{} {name}", k.label()))
            })
            .collect::<Vec<_>>()
            .join("     ")
    }

    fn badge(&mut self, i: usize, y: i32, on: bool, bg: u32) {
        if i >= 10 || self.state.key_for(hotkey::RESULTS) == prefs::NONE {
            return;
        }
        self.c.surface(
            Box2(35, y - 12, 24, 24),
            if on {
                self.p.strong
            } else {
                art::blend(bg, self.p.strong, 0.07)
            },
            6,
        );
        self.text(
            Box2(35, y - 12, 24, 24),
            &((i + 1) % 10).to_string(),
            14,
            if on {
                self.p.on_accent()
            } else {
                self.p.accent
            },
            true,
            true,
        );
    }
    fn selected(&self, i: usize) -> bool {
        i == self.state.results.selected
    }
    fn stripe(&mut self, r: Box2, i: usize, op: Op) -> u32 {
        let hot = self.area(r, op) || self.state.hover == Some(Op::DeleteHistory(i));
        let on = self.selected(i);
        let bg = if on {
            self.p.selected
        } else if hot {
            self.p.hover
        } else if i % 2 == 1 {
            self.p.even
        } else {
            self.p.paper
        };
        if self.p.tactile() {
            self.c
                .surface(Box2(r.0 + 3, r.1 + r.3 + 1, r.2 - 6, 1), 0xe4cfae, 0);
            if on || hot {
                self.c.plate(r, bg, art::blend(bg, self.p.accent, 0.27), 6);
                self.c
                    .surface(Box2(r.0, r.1 + 4, 4, r.3 - 8), self.p.accent, 2);
            }
        } else if on || hot || (i % 2 == 1 && !self.p.continuous()) || self.p.frosted() {
            let radius = if r.3 > 40 { 11 } else { 8 };
            if on {
                self.c
                    .plate(r, bg, art::blend(bg, self.p.accent, 0.23), radius);
            } else {
                self.c.surface(r, bg, radius);
            }
        }
        bg
    }
    pub(super) fn pager(&mut self, y: i32, count: usize, start: usize, limit: usize) {
        let w = self.state.dimensions.0;
        if count <= limit {
            return;
        }
        let pages = count.div_ceil(limit);
        if start > 0 {
            self.button(Box2(w - 238, y, 73, 33), "‹  上一页", Op::Prev);
        }
        self.center(
            Box2(w - 162, y, 65, 33),
            &format!("{} / {}", grouped(start / limit + 1), grouped(pages)),
            13,
            self.p.soft,
        );
        if start + limit < count {
            self.button(Box2(w - 96, y, 73, 33), "下一页  ›", Op::Next);
        }
    }
    pub(super) fn history(&mut self) {
        let w = self.state.dimensions.0;
        let s = self.state;
        self.text(
            Box2(27, 80, 267, 36),
            "搜索历史",
            17,
            self.p.ink,
            true,
            false,
        );
        if !s.cfg.history.is_empty() {
            self.button(Box2(w - 137, 82, 112, 33), "清空记录", Op::ClearHistory);
        }
        if s.count() == 0 {
            self.center(Box2(25, 127, w - 52, 41), "还没有搜索记录", 15, self.p.soft);
        }
        let height = self.style.leading().history();
        for (i, term) in s.cfg.history.iter().take(s.limit()).enumerate() {
            let y = 122 + height * i as i32;
            let cy = y + (height - 3) / 2;
            let bg = self.stripe(Box2(20, y, w - 40, height - 3), i, Op::Row(i));
            self.badge(i, cy, self.selected(i), bg);
            glyph(&self.c, Box2(79, cy - 10, 20, 20), "history", self.p.soft);
            self.item_name(Box2(116, y, w - 225, height - 3), term, 17, DT_LEFT);
            self.button(Box2(w - 72, cy - 17, 40, 35), "×", Op::DeleteHistory(i));
        }
    }
    fn filter_header(&mut self) {
        let w = self.state.dimensions.0;
        let s = self.state;
        let r = Box2(25, 82, 145, 34);
        let hot = self.area(r, Op::Choose(Picker::Location));
        self.c.surface(
            r,
            if hot || s.picker == Some(Picker::Location) {
                self.p.selected
            } else {
                self.p.even
            },
            7,
        );
        glyph(&self.c, Box2(34, 90, 18, 18), "folder", self.p.accent);
        self.label(Box2(61, 82, 86, 34), &s.location.name, 14, self.p.strong);
        glyph(
            &self.c,
            Box2(147, 91, 14, 14),
            "chevron-down",
            self.p.accent,
        );
        self.c.surface(Box2(181, 87, 1, 24), self.p.line, 0);
        let kinds = files::kinds(&s.cfg.filters);
        let current = kinds.iter().position(|k| k == &s.kind).unwrap_or(0);
        let mut x = 195;
        let visible = (((w - 151 - 195 - 56) / 82) + 1).clamp(1, 6) as usize;
        for (i, rule) in kinds.iter().enumerate().take(visible) {
            let r = Box2(x, 83, if i == 0 { 53 } else { 79 }, 32);
            let hot = self.area(r, Op::QuickType(i));
            if hot || current == i {
                self.c.surface(
                    r,
                    if current == i {
                        self.p.selected
                    } else {
                        self.p.hover
                    },
                    6,
                );
            }
            self.center(r, &rule.name, 14, self.p.strong);
            x += r.2 + 3;
        }
        let name = if current >= visible {
            &s.kind.name
        } else {
            "···"
        };
        self.button(Box2(w - 151, 83, 89, 32), name, Op::Choose(Picker::Kind));
        let r = Box2(w - 60, 82, 36, 34);
        if self.area(r, Op::ClearFilters) {
            self.c.surface(r, self.p.hover, 7);
        }
        glyph(&self.c, Box2(w - 51, 90, 18, 18), "refresh", self.p.soft);
    }
    fn filter_list(&mut self, picker: Picker) {
        let w = self.state.dimensions.0;
        let s = self.state;
        let (title, edit, value) = match picker {
            Picker::Kind => ("文件类型", Editor::Type, &s.kind),
            Picker::Location => ("搜索位置", Editor::Folder, &s.location),
        };
        self.text(Box2(27, 121, 91, 40), title, 17, self.p.ink, true, false);
        self.label(
            Box2(120, 121, w - 238, 40),
            &format!(
                "{}     Esc 返回",
                self.shortcuts(&[(hotkey::RESULTS, "直选"), (hotkey::OPEN, "确认")])
            ),
            13,
            self.p.soft,
        );
        self.button(
            Box2(w - 104, 124, 79, 33),
            "管理  ›",
            Op::ManageFilter(edit),
        );
        let mut y = 163;
        for (i, rule) in s
            .choices
            .iter()
            .skip(s.results.start)
            .take(s.limit())
            .enumerate()
        {
            let bg = self.stripe(Box2(20, y, w - 40, 38), i, Op::Filter(i));
            self.badge(i, y + 19, self.selected(i), bg);
            self.label(Box2(83, y, 149, 38), &rule.name, 15, self.p.ink);
            let hint = if rule.value.is_empty() {
                "不限"
            } else {
                &rule.value
            };
            self.label(Box2(247, y, w - 358, 38), hint, 13, self.p.soft);
            if rule == value {
                self.center(Box2(w - 89, y, 43, 38), "✓", 16, self.p.accent);
            }
            y += 40;
        }
        self.pager(y + 4, s.results.total, s.results.start, s.limit());
    }
    pub(super) fn results(&mut self) {
        let w = self.state.dimensions.0;
        let s = self.state;
        let mut y = 88;
        if s.file_mode {
            self.filter_header();
            if let Some(picker) = s.picker {
                return self.filter_list(picker);
            }
            let title = if s.results.total == 0 {
                "文件和文件夹".into()
            } else {
                format!("文件和文件夹   ·   {}", number(Some(s.results.total as _)))
            };
            self.text(Box2(27, 121, 300, 38), &title, 15, self.p.ink, true, false);
            self.label(
                Box2(282, 121, w - 307, 38),
                &self.shortcuts(&[(hotkey::RESULTS, "直选"), (hotkey::OPEN, "打开")]),
                13,
                self.p.soft,
            );
            y = 163;
        } else if s.page != Page::Main {
            let name = match s.page {
                Page::All => "全部应用与工具",
                Page::Pins => "已固定",
                _ => "最近使用",
            };
            self.text(
                Box2(26, 81, 264, 38),
                &format!("{name}  ·  {}", grouped(s.results.total)),
                17,
                self.p.ink,
                true,
                false,
            );
            self.button(Box2(w - 107, 85, 85, 32), "返回  ›", Op::Back);
            y = 125;
        }
        let leading = self.style.leading();
        let height = leading.result(s.file_mode);
        if s.count() == 0 {
            let r = Box2(20, y, w - 40, height - 4);
            if s.file_mode {
                self.button(r, &s.results.empty, Op::Retry);
            } else {
                self.center(r, &s.results.empty, 15, self.p.soft);
            }
            return;
        }
        for (i, item) in s.results.rows.iter().enumerate() {
            let r = Box2(20, y, w - 40, height - 4);
            let bg = self.stripe(r, i, Op::Row(i));
            let cy = y + (height - 4) / 2;
            let badge = s.key_for(hotkey::RESULTS) != prefs::NONE
                && (s.count() > 1 || s.results.total > 1 || s.file_mode);
            if badge {
                self.badge(i, cy, self.selected(i), bg);
            }
            let x = if badge { 73 } else { 36 };
            self.icon(item, Box2(x, cy - 15, 30, 30), bg);
            if matches!(item.source, Source::Disk(_)) {
                let name_height = 24 + leading.body + leading.single() / 4;
                self.item_name(
                    Box2(x + 45, y + 2, w - x - 85, name_height),
                    &item.name,
                    17,
                    DT_LEFT,
                );
                let dir = Path::new(&item.path)
                    .parent()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&item.path);
                if self.c.dc != 0 {
                    self.path(
                        Box2(
                            x + 45,
                            y + 3 + name_height,
                            w - x - 85,
                            height - 9 - name_height,
                        ),
                        dir,
                    );
                }
            } else {
                self.item_name(
                    Box2(x + 45, y, w - 381, height - 4),
                    &item.name,
                    17,
                    DT_LEFT,
                );
                if self.c.dc != 0 {
                    self.right(
                        Box2(w - 253, y, 217, height - 4),
                        &item.hint(),
                        14,
                        self.p.soft,
                    );
                }
            }
            if let Some((_, after)) = s.drop_at.filter(|(index, _)| *index == i) {
                self.c.surface(
                    Box2(27, if after { y + height - 2 } else { y - 2 }, w - 54, 2),
                    self.p.accent,
                    1,
                );
            }
            y += height;
        }
        if s.results.total > s.limit() {
            if s.file_mode {
                self.label(
                    Box2(27, y + 2, w - 279, 35),
                    &self.shortcuts(&[(hotkey::LOCATE, "定位"), (hotkey::COPY_PATH, "复制路径")]),
                    13,
                    self.p.soft,
                );
            }
            self.pager(y + 3, s.results.total, s.results.start, s.limit());
        }
    }
    /// Keep a row of names on one baseline. Long user-provided names may
    /// lose a little size before ellipsising, not most of their legibility.
    pub(super) fn item_name(&self, r: Box2, text: &str, size: i32, flags: u32) {
        let px = self.style.text_size(size);
        super::super::super::preferences::fit(
            &self.c,
            r,
            text,
            px,
            (px * 4 / 5).max(11),
            self.p.ink,
            flags,
            self.style.bold,
            &self.style.font,
        );
    }
    fn path(&mut self, r: Box2, text: &str) {
        self.aligned(r, text, 13, self.p.soft, DT_PATH_ELLIPSIS);
    }
    pub(super) fn right(&mut self, r: Box2, text: &str, size: i32, color: u32) {
        self.aligned(r, text, size, color, DT_RIGHT | DT_END_ELLIPSIS);
    }
    pub(super) fn aligned(&mut self, r: Box2, text: &str, size: i32, color: u32, flags: u32) {
        let size = self.style.text_size(size);
        super::super::super::preferences::fit(
            &self.c,
            r,
            text,
            size,
            size,
            color,
            flags,
            self.style.bold,
            &self.style.font,
        );
    }
}
