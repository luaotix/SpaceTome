//! Sidebar, results, and preview. Native edit rectangles come from layout.
use super::*;
use chrono::{Local, TimeZone};

fn when(ms: i64, long: bool) -> String {
    let Some(d) = Local.timestamp_millis_opt(ms).single() else {
        return String::new();
    };
    let now = Local::now().date_naive();
    let days = (now - d.date_naive()).num_days();
    match (days, long) {
        (0, false) => d.format("%H:%M").to_string(),
        (0, true) => d.format("今天 %H:%M").to_string(),
        (1, false) => "昨天".into(),
        (1, true) => d.format("昨天 %H:%M").to_string(),
        (_, false) => d.format("%m/%d").to_string(),
        _ => d.format("%Y年%-m月%-d日 %H:%M").to_string(),
    }
}
impl State {
    pub(super) fn sidebar(&self, c: &mut Canvas, a: i32) {
        let h = self.h;
        c.rect(B(21, 20, 35, 35), PRIMARY, 10);
        c.icon(B(21, 20, 35, 35), "\u{e77f}", 20, ON_PRIMARY);
        c.text(B(68, 11, a - 77, 51), "剪藏", 22, INK, true);
        let normal = self.picker.is_none() && !self.settings;
        let shelf = &self.history.query.shelf;
        let collection = shelf.collection() && self.picker.is_none();
        let mut row = |y: i32, op: Op, icon: &str, title: &str, count: Option<usize>, on: bool| {
            let r = B(11, y, a - 22, 38);
            let hot = c.hit(r, op);
            if hot || on {
                c.rect(r, if on { SELECT } else { HOVER }, 8);
            }
            let color = if on { TEAL } else { INK };
            let icon_box = B(17, y, 31, 38);
            let tint = if on { TEAL } else { MUTED };
            if op == Op::Tools(Tab::Symbols) {
                c.center(icon_box, "Ω", 17, tint, true);
            } else {
                c.icon(icon_box, icon, 16, tint);
            }
            c.text(
                B(52, y, a - if count.is_some() { 105 } else { 65 }, 38),
                title,
                14,
                color,
                on,
            );
            if let Some(n) = count {
                c.label(
                    B(a - 57, y, 40, 38),
                    &if n < 1000 {
                        n.to_string()
                    } else {
                        "999+".into()
                    },
                    12,
                    if on { TEAL } else { MUTED },
                    false,
                    DT_RIGHT,
                );
            }
        };
        row(
            77,
            Op::History,
            "\u{e81c}",
            "历史记录",
            Some(self.history.page.history),
            normal && matches!(shelf, Shelf::History),
        );
        row(
            119,
            Op::Favorites,
            "\u{e734}",
            "文匣",
            Some(self.history.page.stars),
            normal && collection,
        );
        row(
            161,
            Op::Slots,
            "\u{e8f1}",
            "独立存储",
            Some(self.history.page.slots.iter().filter(|v| **v != 0).count()),
            normal && matches!(shelf, Shelf::Slots),
        );
        for (i, tab, icon) in [(0, Tab::Emoji, "\u{e76e}"), (1, Tab::Symbols, "\u{e8ef}")] {
            row(
                215 + i * 42,
                Op::Tools(tab),
                icon,
                tab.title(),
                None,
                !self.settings && self.picker.as_ref().is_some_and(|p| p.tab == tab),
            );
        }
        c.rect(B(22, 206, a - 44, 1), RULE, 0);
        if self.picker.is_some() || *shelf == Shelf::Slots {
            return;
        }
        c.rect(B(22, 302, a - 44, 1), RULE, 0);
        c.text(
            B(22, 305, a - 69, 32),
            if collection {
                "收藏标签"
            } else {
                "我的分组"
            },
            12,
            MUTED,
            true,
        );
        c.glyph(
            B(a - 47, 305, 30, 30),
            if collection {
                Op::NewLabel
            } else {
                Op::NewGroup
            },
            "\u{e710}",
            MUTED,
        );
        let n = self.nav_count();
        let rows = self.group_rows();
        for i in self.history.group_row..(self.history.group_row + rows).min(n) {
            let (op, name, num, on, icon) = if collection {
                match i {
                    0 => (
                        Op::Important,
                        "重点收藏",
                        self.history.page.important,
                        *shelf == Shelf::Important,
                        "\u{e735}",
                    ),
                    1 => (
                        Op::Untagged,
                        "未分类",
                        self.history.page.untagged,
                        *shelf == Shelf::Untagged,
                        "\u{e8b7}",
                    ),
                    _ => {
                        let (id, name, num) = &self.history.page.labels[i - 2];
                        (
                            Op::Label(*id),
                            name.as_str(),
                            *num,
                            *shelf == Shelf::Label(*id),
                            "\u{e8ec}",
                        )
                    }
                }
            } else {
                let (id, name, num) = &self.history.page.groups[i];
                (
                    Op::Group(*id),
                    name.as_str(),
                    *num as usize,
                    *shelf == Shelf::Group(*id),
                    "\u{e8b7}",
                )
            };
            let r = self.group_box(i - self.history.group_row);
            let y = r.1;
            let active = on && normal;
            let hot = c.hit(r, op);
            if active || hot {
                c.rect(r, if active { SELECT } else { HOVER }, 8);
            }
            let color = if active { TEAL } else { MUTED };
            c.icon(
                B(18, y, 29, 33),
                icon,
                14,
                if op == Op::Important { AMBER } else { color },
            );
            c.text(
                B(51, y, a - 96, 33),
                name,
                13,
                if active { TEAL } else { INK },
                active,
            );
            c.label(
                B(a - 52, y, 31, 33),
                &num.to_string(),
                12,
                color,
                false,
                DT_RIGHT,
            );
        }
        if let Some(thumb) = self.group_thumb(n) {
            c.rect(thumb, RULE, 2);
        }
        if normal && collection && self.editor.prompt.is_none() {
            c.rect(B(21, h - 67, a - 42, 1), RULE, 0);
            c.button(
                B(16, h - 53, a - 32, 37),
                Op::NewPhrase,
                "＋  新建短语",
                false,
            );
        }
    }
    pub(super) fn list(&self, c: &mut Canvas, a: i32, b: i32) {
        let h = self.h;
        for (i, (label, kind)) in [
            ("全部", None),
            ("文字", Some(Kind::Text)),
            ("图片", Some(Kind::Image)),
            ("链接", Some(Kind::Link)),
            ("文件", Some(Kind::Files)),
        ]
        .into_iter()
        .enumerate()
        {
            let step = ((b - a - 94) / 5).clamp(42, 54);
            let r = B(a + 10 + i as i32 * step, 92, step - 2, 30);
            let active = kind == self.history.query.kind;
            let hot = c.hit(r, Op::Tab(i as u8));
            if hot || active {
                c.rect(r, if active { SELECT } else { LIGHT }, 8);
            }
            c.center(r, label, 13, if active { TEAL } else { MUTED }, active);
        }
        if self.history.page.total > PAGE {
            c.glyph(B(b - 74, 91, 29, 32), Op::Up, "\u{e76b}", MUTED);
            c.glyph(B(b - 41, 91, 29, 32), Op::Down, "\u{e76c}", MUTED);
        } else if !self.history.query.term.is_empty() {
            c.label(
                B(b - 83, 91, 62, 32),
                &format!("{} 条", self.history.page.total),
                13,
                MUTED,
                false,
                DT_RIGHT,
            );
        }
        let layout = self.history_layout();
        let rows = layout.rows();
        let scroll = self.history.page.total > rows;
        for (i, e) in self
            .history
            .page
            .items
            .iter()
            .skip(self.history.row)
            .take(rows)
            .enumerate()
        {
            let r = layout.row(i, scroll);
            let y = r.1;
            let edge = r.0 + r.2;
            let hot = c.hit(r, Op::Select(e.id));
            let marked = if self.batch.marked.is_empty() {
                self.history.selected == e.id
            } else {
                self.batch.marked.contains(&e.id)
            };
            if marked {
                c.border(r, SELECT, TEAL, 11);
            } else if hot {
                c.rect(r, LIGHT, 10);
            }
            let area = B(a + 27, y + 15, 43, 43);
            if let Some((_, p)) = self.history.thumbs.iter().find(|(id, _)| *id == e.id) {
                c.photo(area, p, true);
            } else {
                let (glyph, tint, bg) = category(e.kind);
                c.rect(area, bg, 10);
                c.icon(area, glyph, 18, tint);
            }
            let slot = self.history.query.shelf == Shelf::Slots;
            let badge = if marked && self.multiple() {
                "✓".into()
            } else if slot {
                format!(
                    "位置 {}",
                    e.slots
                        .iter()
                        .map(u8::to_string)
                        .collect::<Vec<_>>()
                        .join("/")
                )
            } else if e.rank > 0 && !self.history.query.shelf.collection() {
                (e.rank % 10).to_string()
            } else {
                String::new()
            };
            let right = if badge.is_empty() {
                edge - 12
            } else {
                let n = if slot {
                    3 * self.style.size(12) + 14 + (e.slots.len() as i32 - 1) * self.style.size(12)
                } else {
                    23
                };
                let key = B(edge - n - 12, y + 25, n, 23);
                c.border(key, LIGHT, RIM, 6);
                c.center(key, &badge, 12, MUTED, true);
                key.0 - 9
            };
            let start = a + 82;
            c.text(
                B(start, y + 12, right - start, 26),
                &e.title.replace('\t', " "),
                15,
                INK,
                false,
            );
            let starred = if self.history.query.shelf.collection() {
                e.important
            } else {
                e.star
            };
            if starred {
                c.icon(B(start, y + 37, 14, 24), "\u{e735}", 12, AMBER);
            }
            let source = if starred { start + 19 } else { start };
            c.text(
                B(source, y + 37, right - source - 52, 24),
                &if self.history.query.shelf.collection() && !e.labels.is_empty() {
                    e.labels
                        .iter()
                        .map(|id| self.label_name(*id))
                        .collect::<Vec<_>>()
                        .join(" · ")
                } else {
                    e.source.clone()
                },
                13,
                MUTED,
                false,
            );
            c.label(
                B(right - 50, y + 37, 50, 24),
                &when(e.stamp, false),
                12,
                MUTED,
                false,
                DT_RIGHT,
            );
        }
        if let Some(thumb) = layout.thumb(
            self.history.page.total,
            self.history.query.offset + self.history.row,
        ) {
            c.rect(thumb, RIM, 3);
        }
        if self.history.page.items.is_empty() {
            let label = if self.history.load_failed {
                "暂时无法读取"
            } else if !self.history.loaded {
                "正在读取…"
            } else if !self.history.query.term.is_empty() || self.history.query.kind.is_some() {
                "没有匹配的内容"
            } else {
                match self.history.query.shelf {
                    Shelf::Important => "还没有重点收藏",
                    Shelf::Untagged => "暂无未分类收藏",
                    Shelf::Label(_) => "标签下暂无收藏",
                    Shelf::Favorites => "还没有收藏",
                    Shelf::History => "暂无历史记录",
                    Shelf::Group(_) => "分组里还没有内容",
                    Shelf::Slots => "三个位置都是空的",
                }
            };
            c.center(
                B(a + 12, h / 2 - 23, b - a - 24, 42),
                label,
                15,
                MUTED,
                false,
            );
        }
    }

    pub(super) fn content(&self, c: &mut Canvas, b: i32, recording: bool) {
        let w = self.w;
        let h = self.h;
        let x = b + 24;
        let width = w - x - 24;
        let Some(e) = self.item() else {
            let mid = x + width / 2;
            let y = h / 2 - 124;
            c.rect(B(mid - 36, y, 72, 72), SELECT, 21);
            c.icon(B(mid - 36, y, 72, 72), "\u{e77f}", 35, TEAL);
            let (t, l) = if self.history.load_failed {
                ("剪藏暂时不可用", "请检查本地数据库或 SpaceData 服务。")
            } else if !self.history.query.term.is_empty() || self.history.query.kind.is_some() {
                ("试试其他条件", "换一个关键词，或者切回「全部」。")
            } else if self.history.query.shelf == Shelf::Slots {
                (
                    "随取随用的三个位置",
                    "右键历史记录，选择「独立存储」后存入。",
                )
            } else if self.history.query.shelf.collection() {
                ("保留常用内容", "新建短语，或在历史中点击星标收藏到文匣。")
            } else if matches!(self.history.query.shelf, Shelf::Group(_)) {
                ("整理剪藏", "右键历史记录，选择「设置分组」。")
            } else if recording {
                ("等待下一次复制", "复制文字、链接或图片后，会出现在这里。")
            } else {
                ("剪藏已就绪", "开启后保存新复制的文字、链接、富文本和图片。")
            };
            c.center(B(x, y + 91, width, 34), t, 20, INK, true);
            c.prose(
                B(x + 4, y + 134, width - 8, 60),
                l,
                self.style.ui,
                MUTED,
                DT_CENTER | DT_WORDBREAK,
            );
            if self.history.load_failed {
                c.button(B(mid - 59, y + 197, 118, 39), Op::Retry, "重新读取", true);
            } else if !self.history.query.term.is_empty() || self.history.query.kind.is_some() {
                c.button(
                    B(mid - 62, y + 197, 124, 39),
                    Op::ResetFilter,
                    "清除筛选",
                    false,
                );
            } else if !recording && self.history.query.shelf == Shelf::History {
                c.button(B(mid - 59, y + 197, 118, 39), Op::Toggle, "开始记录", true);
            }
            return;
        };
        let (glyph, tint, bg) = category(e.kind);
        let badge = B(
            x,
            96,
            36 + self.style.size(13) * if e.kind == Kind::Rich { 3 } else { 2 },
            28,
        );
        c.rect(badge, bg, 7);
        c.icon(B(x + 5, 96, 23, 27), glyph, 13, tint);
        c.text(
            B(x + 29, 96, badge.2 - 29, 27),
            e.kind.label(),
            13,
            tint,
            true,
        );
        let start = x + badge.2 + 12;
        c.text(
            B(start, 88, w - start - 136, 42),
            &if e.manual {
                when(e.stamp, true)
            } else {
                format!("{}  ·  {}", e.source, when(e.stamp, width > 400))
            },
            13,
            MUTED,
            false,
        );
        if self.history.query.shelf.collection() {
            c.glyph(
                B(w - 131, 93, 33, 33),
                Op::Mark,
                if e.important { "\u{e735}" } else { "\u{e734}" },
                if e.important { AMBER } else { MUTED },
            );
            c.glyph(B(w - 97, 93, 33, 33), Op::Tags, "\u{e8ec}", MUTED);
        } else {
            c.glyph(
                B(w - 131, 93, 33, 33),
                Op::Star,
                if e.star { "\u{e735}" } else { "\u{e734}" },
                if e.star { AMBER } else { MUTED },
            );
            c.glyph(B(w - 97, 93, 33, 33), Op::Groups, "\u{e8f4}", MUTED);
        }
        c.glyph(B(w - 63, 93, 33, 33), Op::More, "\u{e712}", MUTED);
        let area = self.preview_box(b);
        if let Some((_, Some(image))) = &self.history.detail {
            c.photo(area, image, false);
        } else {
            c.border(area, PANEL, RULE, 13);
            if self.history.detail.is_none() || e.kind == Kind::Image {
                c.center(
                    area,
                    if self.history.detail.is_none() {
                        "正在读取…"
                    } else {
                        "图片预览不可用"
                    },
                    14,
                    MUTED,
                    false,
                );
            }
        }
        let caption = self.has_caption(e);
        let y = area.1 + area.3 + 6;
        if caption {
            c.text(B(x, y, width - 40, 35), &e.title, 17, INK, true);
        }
        c.glyph(
            B(w - 60, y, 34, 34),
            if e.manual { Op::EditPhrase } else { Op::Rename },
            "\u{e70f}",
            MUTED,
        );
        let meta = if e.kind == Kind::Files {
            self.history
                .detail
                .as_ref()
                .map(|(v, _)| format!("{} 项 · 仅保存路径", v.body.lines().count()))
                .unwrap_or_default()
        } else if e.kind == Kind::Image {
            format!("{} × {} 像素", e.width, e.height)
        } else {
            self.history
                .detail
                .as_ref()
                .map(|(e, _)| format!("{} 字符", e.body.chars().count()))
                .unwrap_or_default()
        };
        let available = width - if caption { 0 } else { 40 };
        let info = if !e.manual && available >= 23 * self.style.size(13) {
            format!(
                "{meta}  ·  {}  ·  复制 {} 次  ·  取用 {} 次",
                bytes(e.bytes),
                e.copies,
                e.uses
            )
        } else {
            if !e.manual && available >= 18 * self.style.size(13) {
                format!(
                    "{meta}  ·  {}  ·  复制 {}  ·  取用 {}",
                    bytes(e.bytes),
                    e.copies,
                    e.uses
                )
            } else {
                format!("{meta}  ·  {}  ·  取用 {} 次", bytes(e.bytes), e.uses)
            }
        };
        c.text(
            B(x, y + i32::from(caption) * 35, available, 34),
            &info,
            13,
            MUTED,
            false,
        );
        let mut pos = x;
        let mut names = if self.history.query.shelf.collection() {
            self.history
                .page
                .labels
                .iter()
                .filter(|v| e.labels.contains(&v.0))
                .map(|v| v.1.clone())
                .collect::<Vec<_>>()
        } else {
            self.history
                .page
                .groups
                .iter()
                .filter(|v| e.groups.contains(&v.0))
                .map(|v| v.1.clone())
                .collect::<Vec<_>>()
        };
        if names.is_empty() && self.history.query.shelf.collection() {
            names.push("＋ 添加标签".into());
        }
        let manage = if self.history.query.shelf.collection() {
            Op::Tags
        } else {
            Op::Groups
        };
        for (name, op) in names
            .into_iter()
            .map(|n| (n, manage))
            .chain(e.slots.iter().map(|n| (format!("位置 {n}"), Op::SlotList)))
        {
            let n = (name.chars().count() as i32 * self.style.size(12) + 24).min(165);
            if pos + n > w - 20 {
                break;
            }
            let r = B(pos, h - 150, n, 25);
            c.rect(r, SELECT, 8);
            c.center(r, &name, 12, TEAL, false);
            c.hit(r, op);
            pos += n + 7;
        }
        c.glyph(B(x, h - 102, 36, 36), Op::Delete, "\u{e74d}", MUTED);
        if e.kind == Kind::Image {
            c.button(B(x + 43, h - 103, 73, 38), Op::Export, "导出", false);
        }
        let space = (width - if e.kind == Kind::Image { 140 } else { 30 }).clamp(145, 202);
        let paste = space / 2 + 7;
        c.button(
            B(x + width - space, h - 103, space - paste - 10, 38),
            Op::Copy,
            "复制",
            false,
        );
        c.button(
            B(x + width - paste, h - 103, paste, 38),
            Op::Paste,
            "粘贴   ↵",
            true,
        );
    }
}
