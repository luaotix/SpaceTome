//! Content cards share geometry with pointer and keyboard events.
use super::super::actions::CardOp;
use super::*;
use chrono::{Local, TimeZone};

pub(super) fn when(stamp: i64, full: bool) -> String {
    let Some(t) = Local.timestamp_millis_opt(stamp).single() else {
        return String::new();
    };
    let days = (Local::now().date_naive() - t.date_naive()).num_days();
    match (days, full) {
        (_, true) => t.format("%Y年%-m月%-d日 %H:%M").to_string(),
        (0, _) => t.format("%H:%M").to_string(),
        (1, _) => t.format("昨天 %H:%M").to_string(),
        _ => t.format("%-m月%-d日").to_string(),
    }
}
impl State {
    pub(super) fn list(&self, c: &mut Canvas, a: i32, recording: bool) {
        let q = &self.history.query;
        if let Some(name) = &q.source {
            let r = B(a + 12, 66, self.w - a - 28, 29);
            c.rect(r, SELECT, 7);
            c.text(
                B(r.0 + 10, 66, r.2 - 44, 29),
                &format!("来源  ·  {name}"),
                13,
                TEAL,
                true,
            );
            c.glyph(
                B(self.w - 46, 67, 26, 26),
                Op::ClearSource,
                "\u{e711}",
                TEAL,
            );
        }
        if self.history.page.items.is_empty() {
            let y = self.list_top() + ((self.list_bottom() - self.list_top() - 110) / 2).max(0);
            let (title, action) = if self.history.load_failed {
                ("暂时无法读取剪藏", Some((Op::Retry, "重试")))
            } else if !self.history.loaded {
                ("正在读取…", None)
            } else if !q.term.is_empty() || q.source.is_some() {
                ("没有找到匹配的内容", Some((Op::ResetFilter, "清除筛选")))
            } else if q.shelf.collection() {
                ("这个分组里还没有内容", Some((Op::NewPhrase, "新建短语")))
            } else if q.shelf == Shelf::Slots {
                (
                    "还没有独立存储的内容",
                    Some((Op::Section(Section::Slots), "管理独立位置")),
                )
            } else if !recording {
                (
                    "开启记录后，复制的内容会显示在这里",
                    Some((Op::Prefs, "剪藏设置")),
                )
            } else {
                ("暂无复制记录", None)
            };
            c.icon(B(a, y, self.w - a, 35), "\u{e77f}", 26, RIM);
            c.center(
                B(a + 10, y + 39, self.w - a - 20, 38),
                title,
                14,
                MUTED,
                false,
            );
            if let Some((op, label)) = action {
                c.button(B((a + self.w - 118) / 2, y + 87, 118, 35), op, label, true);
            }
            return;
        }
        let top = self.list_top();
        let bottom = self.list_bottom();
        let saved = c.clip(B(a, top, self.w - a, bottom - top));
        let faces = (c.dc != 0).then(|| flow::Faces::new(&self.style, self.s));
        for (i, b) in self.visible_cards() {
            let start = c.hits.len();
            self.card(c, &self.history.page.items[i], b, faces.as_ref());
            for (rect, _) in &mut c.hits[start..] {
                rect.3 = rect.3.min((bottom - rect.1).max(0));
            }
        }
        c.unclip(saved);
        let n = self.history.page.total;
        let rows = self.rows();
        if n > rows {
            let length = bottom - top - 7;
            let size = (length as usize * rows / n).max(25) as i32;
            let scroll = (q.offset + self.history.row).min(n - rows);
            let y = ((length - size) as usize * scroll / (n - rows)) as i32;
            c.rect(B(self.w - 9, top + y, 4, size), RIM, 2);
        }
    }

    fn card(&self, c: &mut Canvas, e: &Entry, b: B, faces: Option<&flow::Faces>) {
        let B(x, y, w, h) = b;
        let id = e.id;
        let checked = self.batch.marked.contains(&id);
        let selected = if self.batch.marked.is_empty() {
            self.history.selected == id
        } else {
            checked
        };
        let hot = self.cards.hover == id
            && self.menu.is_none()
            && self.hot != Some(Op::Card(id, CardOp::Source));
        let line = if selected {
            TEAL
        } else if hot {
            RIM
        } else {
            RULE
        };
        c.hit(b, Op::Select(id));
        if theme().tactile() {
            let thickness = if selected || hot { 4 } else { 2 };
            c.rect(B(x + 1, y + thickness, w, h), 0xd2b187, 9);
            c.rect(B(x + 1, y + thickness - 1, w - 1, h), 0xf6dab0, 9);
        }
        c.border(b, if checked { SELECT } else { WHITE }, line, 10);
        if theme().tactile() {
            // Keep the folded clip on the paper edge, outside the source,
            // action buttons and content preview.
            let index = if self.history.query.shelf.collection() {
                0
            } else {
                1
            };
            c.rect(B(x + 12, y - 1, 49, 4), Finish::index(index), 2);
            if selected || e.rank > 0 || e.star {
                let cx = x + 17;
                c.border(B(cx + 3, y - 5, 13, 9), WHITE, RIM, 4);
                c.finish(
                    B(cx, y, 19, 7),
                    if e.star { Finish::Coral } else { Finish::Teal },
                    2,
                );
                c.rect(
                    B(cx + 4, y + 3, 11, 1),
                    if e.star { 0xfce8bf } else { 0x9fcac1 },
                    0,
                );
            }
        }
        if selected {
            c.rect(B(x + 1, y + 12, 3, h - 24), TEAL, 2);
        }
        let mut right = x + w - 8;
        if e.rank > 0 {
            right -= 27;
            c.rect(
                B(right, y + 5, 26, 23),
                if selected { SELECT } else { LIGHT },
                6,
            );
            c.center(B(right, y + 5, 26, 23), &e.rank.to_string(), 12, TEAL, true);
        }
        right -= 30;
        c.kind(B(right + 3, y + 5, 23, 23), e.kind);
        if hot && !self.multiple() {
            let mut ops = vec![
                (CardOp::More, "\u{e712}"),
                (CardOp::Paste, "\u{e77f}"),
                (CardOp::Copy, "\u{e8c8}"),
                (CardOp::Star, if e.star { "\u{e735}" } else { "\u{e734}" }),
            ];
            if e.manual && w >= 446 {
                ops.push((CardOp::Edit, "\u{e70f}"));
            }
            if w >= (if e.manual { 510 } else { 446 }) {
                ops.push((CardOp::Delete, "\u{e74d}"));
            }
            for (op, icon) in ops {
                right -= 28;
                if op == CardOp::Star && e.star && !e.important {
                    let b = B(right, y + 3, 27, 27);
                    if c.hit(b, Op::Card(id, op)) {
                        c.rect(b, SELECT, 7);
                    }
                    c.drawer(right + 13, y + 16, 9);
                    continue;
                }
                c.glyph(
                    B(right, y + 3, 27, 27),
                    Op::Card(id, op),
                    icon,
                    if op == CardOp::Delete {
                        ALERT
                    } else if op == CardOp::Star && e.star {
                        AMBER
                    } else {
                        MUTED
                    },
                );
            }
        } else {
            if e.star {
                right -= 24;
                if e.important {
                    c.icon(B(right, y + 4, 24, 24), "\u{e735}", 15, AMBER);
                } else {
                    c.drawer(right + 12, y + 16, 9);
                }
            }
            if let Some(&pos) = e.slots.first() {
                let (label, width) = match e.slots.as_slice() {
                    [_] => (format!("位置 {pos}"), 75),
                    [_, other] if w >= 430 => (format!("位置 {pos}、{other}"), 115),
                    many => (format!("位置 {pos} +{}", many.len() - 1), 110),
                };
                right -= width + 4;
                c.fit(
                    B(right, y + 4, width, 24),
                    &label,
                    12,
                    TEAL,
                    false,
                    DT_RIGHT,
                );
            }
        }
        let mut left = x + 14;
        if self.multiple() {
            let box_ = B(left, y + 8, 17, 17);
            c.border(
                box_,
                if checked { PRIMARY } else { WHITE },
                if checked { TEAL } else { RIM },
                5,
            );
            if checked {
                c.icon(box_, "\u{e73e}", 12, ON_PRIMARY);
            }
            left += 24;
        }
        let time = when(e.stamp, false);
        let measure = match e.kind {
            Kind::Image => {
                let dims = format!("{} × {}", e.width, e.height);
                match self.cards.picture(id) {
                    Some(p) => format!("{dims}  ·  {}", bytes(p.original_bytes)),
                    None => dims,
                }
            }
            Kind::Files => format!("{} 个文件", e.paths),
            _ => format!("{} 字符", e.characters),
        };
        let info = format!("{time}  ·  {measure}");
        let units = info
            .chars()
            .map(|v| match v {
                ' ' | '·' | '.' | ':' => 3,
                '×' => 8,
                v if v.is_ascii() => 6,
                _ => 10,
            })
            .sum::<i32>();
        let space = right - left;
        let show_source = space >= 188
            && !e.source.is_empty()
            && !(e.manual && self.history.query.shelf.collection());
        let width = (units * self.style.size(12) / 10 + 8).min(space - 60);
        c.text(
            B(
                left,
                y + 3,
                if show_source { width } else { right - left - 4 },
                27,
            ),
            &info,
            12,
            MUTED,
            false,
        );
        if show_source {
            let sx = left + width;
            let r = B(sx, y + 4, (right - sx - 4).min(165), 25);
            let filter = self.can_filter_source(e);
            if filter && c.hit(r, Op::Card(id, CardOp::Source)) {
                c.rect(r, SELECT, 6);
            }
            c.text(
                B(sx + 4, y + 3, r.2 - 6, 27),
                &e.source,
                12,
                if filter { TEAL } else { MUTED },
                false,
            );
        }
        let mut content = B(x + 14, y + 33, w - 28, h - 43);
        if cards::caption(e) {
            c.text(
                B(content.0, content.1, content.2, cards::TITLE),
                &e.title,
                14,
                INK,
                true,
            );
            content.1 += cards::TITLE;
            content.3 -= cards::TITLE;
        }
        let mut more = false;
        match e.kind {
            Kind::Image => {
                if let Some(p) = self
                    .cards
                    .picture(id)
                    .or_else(|| self.history.thumbs.iter().find(|t| t.0 == id).map(|t| &t.1))
                {
                    let image_w =
                        (content.3 as f64 * e.width as f64 / e.height.max(1) as f64) as i32;
                    c.thumbnail(
                        B(content.0, content.1, image_w.clamp(1, content.2), content.3),
                        p,
                    );
                } else {
                    c.center(content, "图片", 14, MUTED, false);
                }
            }
            Kind::Files => {
                let count = (content.3 / 48).max(1) as usize;
                for (i, path) in e.body.lines().take(count).enumerate() {
                    let y = content.1 + i as i32 * 48;
                    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
                    c.icon(B(x + 12, y, 26, 42), "\u{e8a5}", 19, MUTED);
                    c.text(B(x + 45, y, w - 65, 22), name, 14, INK, false);
                    c.text(B(x + 45, y + 21, w - 65, 21), path, 12, MUTED, false);
                }
                more = e.paths > count;
            }
            _ => {
                if let Some(lines) = self.cards.flows.get(&id) {
                    if let Some(faces) = faces {
                        c.flow(
                            content,
                            faces,
                            lines,
                            0,
                            if checked { SELECT } else { WHITE },
                        );
                    }
                    more = lines.more;
                }
            }
        }
        let expanded = self.cards.expanded == id;
        if more || expanded {
            let mut r = B(x + w - 65, y + h - 29, 54, 23);
            let mut action = |op, title: &str| {
                let on = c.hit(r, Op::Card(id, op));
                c.border(r, if on { SELECT } else { LIGHT }, RULE, 6);
                c.center(r, title, 12, TEAL, false);
                r.0 -= 61;
            };
            action(CardOp::Expand, if expanded { "收起" } else { "展开" });
            if more {
                action(CardOp::Preview, "预览");
            }
        }
    }
    pub(super) fn batch_view(&self, c: &mut Canvas, a: i32) {
        let y = self.list_bottom();
        let w = self.w - a;
        c.rect(B(a, y, w, 54), LIGHT, 0);
        c.rect(B(a, y, w, 1), RULE, 0);
        c.text(
            B(a + 13, y, 105, 54),
            &format!("已选 {} 条", self.batch.marked.len()),
            13,
            TEAL,
            true,
        );
        let mut r = self.w - 12;
        c.button(B(r - 76, y + 10, 76, 34), Op::Paste, "粘贴", true);
        r -= 84;
        c.button(
            B(r - 74, y + 10, 74, 34),
            Op::Reverse,
            if self.batch.reverse {
                "反序"
            } else {
                "正序"
            },
            false,
        );
        r -= 78;
        for (op, icon) in [
            (Op::Unselect, "\u{e711}"),
            (Op::More, "\u{e712}"),
            (Op::Groups, "\u{e734}"),
            (Op::Copy, "\u{e8c8}"),
            (Op::Delete, "\u{e74d}"),
        ] {
            if r < a + 140 {
                break;
            }
            r -= 34;
            c.glyph(
                B(r, y + 11, 32, 32),
                op,
                icon,
                if op == Op::Delete { ALERT } else { MUTED },
            );
        }
    }
    pub(super) fn summary_bar(&self, c: &mut Canvas, a: i32, prefs: &settings::Settings) {
        let p = &self.history.page;
        let y = self.h - FOOTER;
        let mut right = self.w - 10;
        if p.total > PAGE {
            right -= 66;
            c.glyph(B(right, y + 3, 30, 31), Op::Up, "\u{e76b}", MUTED);
            c.glyph(B(right + 32, y + 3, 30, 31), Op::Down, "\u{e76c}", MUTED);
        }
        let room = right - a;
        let stats = if !prefs.recording {
            "记录已暂停".into()
        } else if !prefs.statistics {
            "剪贴板统计已关闭".into()
        } else if let Some([copy, paste]) = self.history.today {
            if room >= 433 {
                format!("剪贴板统计 · 今日复制 {copy}  粘贴 {paste}")
            } else {
                format!("今日复制 {copy}  粘贴 {paste}")
            }
        } else {
            "剪贴板统计".into()
        };
        let width = (room * 58 / 100).clamp(165, 304);
        let r = B(a + 8, y + 4, width, 30);
        if c.hit(r, Op::Report) {
            c.rect(r, SELECT, 7);
        }
        c.icon(B(a + 12, y, 21, FOOTER), "\u{e9d2}", 14, TEAL);
        c.fit(
            B(a + 38, y, width - 48, FOOTER),
            &stats,
            12,
            TEAL,
            false,
            DT_LEFT,
        );
        c.icon(B(a + width - 16, y, 20, FOOTER), "\u{e76c}", 11, TEAL);
        let n = if p.total > PAGE {
            format!(
                "{} / {} 页",
                (self.history.query.offset / PAGE) + 1,
                p.total.div_ceil(PAGE)
            )
        } else if self.history.query.shelf == Shelf::History && p.history == p.total {
            format!("历史 {} 条", p.history)
        } else {
            format!("{} 条", p.total)
        };
        let storage = bytes(p.storage_bytes as i64);
        let label = if room > 506 && p.total > PAGE {
            format!("{n}  ·  历史 {} 条  ·  {storage}", p.history)
        } else if room > 348 {
            format!("{n}  ·  {storage}")
        } else {
            n
        };
        c.label(
            B(a + width + 6, y, right - a - width - 12, FOOTER),
            &label,
            12,
            MUTED,
            false,
            DT_RIGHT,
        );
    }
}
