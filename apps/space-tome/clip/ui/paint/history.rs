//! Content cards share geometry with pointer and keyboard events.
use super::super::actions::CardOp;
use super::*;
use chrono::{Local, TimeZone};

pub(super) fn when(stamp: i64, full: bool) -> String {
    let Some(t) = Local.timestamp_millis_opt(stamp).single() else {
        return String::new();
    };
    local_time(t.naive_local(), Local::now().date_naive(), full)
}

fn local_time(t: chrono::NaiveDateTime, today: chrono::NaiveDate, full: bool) -> String {
    // Calendar boundaries also cover New Year and daylight saving changes.
    let format = match ((today - t.date()).num_days(), full) {
        (0, false) => "%H:%M:%S",
        (1, false) => "昨日 %H:%M:%S",
        _ => "%Y-%m-%d %H:%M:%S",
    };
    t.format(format).to_string()
}
impl State {
    pub(super) fn list(&self, c: &mut Canvas, a: i32, recording: bool) {
        let q = &self.history.query;
        if let Some(name) = &q.source {
            let r = B(a + 12, 66, self.w - a - 28, 29);
            c.rect(r, SELECT, 7);
            c.text(
                B(r.0 + 10, 66, r.2 - 44, 29),
                &format!("来源  ·  {}", source_label(name)),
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
            c.scrollbar(&self.bar, self.history_rail());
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
        if let Some(gap) = self.insertion() {
            let x = a + 12;
            let w = self.card_width();
            c.rect(B(x + 3, gap.y - 1, w - 6, 3), TEAL, 1);
            for dx in [x, x + w - 7] {
                c.rect(B(dx, gap.y - 3, 7, 7), TEAL, 3);
            }
        }
        c.unclip(saved);
        c.scrollbar(&self.bar, self.history_rail());
    }

    fn card(&self, c: &mut Canvas, e: &Entry, b: B, faces: Option<&flow::Faces>) {
        let B(x, y, w, h) = b;
        let id = e.id;
        let checked = self.batch.marked.contains(&id);
        // Turning a page chooses a keyboard focus on the new page. During
        // a drag only the original lifted card(s) should look selected.
        let selected = if let [lifted] = self.batch.lifted.as_slice() {
            *lifted == id
        } else if self.batch.marked.is_empty() {
            self.history.selected == id
        } else {
            checked
        };
        let hot = self.cards.hover == id && self.menu.is_none();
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
        let md = self.cards.flows.get(&id).is_some_and(|flow| flow.markdown);
        c.kind(B(right + 3, y + 5, 23, 23), e.kind, md);
        if e.kind == Kind::Image
            && e.image().map_or_else(
                || self.cards.picture(id).is_some_and(|p| p.animated),
                |i| i.animated,
            )
        {
            right -= 50;
            let badge = B(right + 2, y + 5, 46, 23);
            c.rect(badge, SELECT, 6);
            c.fit(badge, "动图", 12, TEAL, true, DT_CENTER);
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
                let dims = format!("{} × {}", grouped(e.width), grouped(e.height));
                if let Some(info) = e.image() {
                    format!("{dims}  ·  {}", bytes(info.size as i64))
                } else {
                    match self.cards.picture(id) {
                        Some(p) => format!("{dims}  ·  {}", bytes(p.original_bytes)),
                        None => dims,
                    }
                }
            }
            Kind::Files => format!("{} 个文件", grouped(e.paths)),
            _ => format!("{} 字符", grouped(e.characters)),
        };
        // Retain seconds and the source on compact cards. Hide the size
        // before cutting off the timestamp. Hit testing uses the same widths
        // on the no-DC layout pass.
        let slot = e.slots.first().map(|&pos| match e.slots.as_slice() {
            [_] => (format!("位置 {pos}"), 75_i32),
            [_, other] if w >= 430 => (format!("位置 {pos}、{other}"), 115),
            many => (format!("位置 {pos} +{}", many.len() - 1), 110),
        });
        // Size the title once for both states. The toolbar uses only the
        // remainder. In particular a hover on Source must not move Source.
        let badges = if e.star { 24 } else { 0 } + slot.as_ref().map_or(0, |(_, w)| w + 4);
        let destination = self.cards.destinations.get(&id);
        let reserve = if self.multiple() {
            badges
        } else {
            let tools = if right - left >= 260 { 84 } else { 28 };
            badges.max(tools + if destination.is_some() { 28 } else { 0 })
        };
        let space = (right - left - reserve).max(0);
        let units = |text: &str| {
            text.chars()
                .map(|v| match v {
                    ' ' | '·' | '.' | ':' | ',' | '-' => 4,
                    '×' => 8,
                    v if v.is_ascii() => 6,
                    _ => 10,
                })
                .sum::<i32>()
                * self.style.size(12)
                / 10
                + 8
        };
        let short = units(&time);
        let source = source_label(&e.source);
        let show_source = space >= short + 52
            && !source.is_empty()
            && !(e.manual && self.history.query.shelf.collection());
        let name_width = if show_source {
            (units(source) + 12).clamp(52, 165)
        } else {
            0
        };
        let available = (space - name_width.min(80))
            .max(short.min(space))
            .min(space);
        let info = format!("{time}  ·  {measure}");
        let (label, width) = if units(&info) <= available {
            (info.as_str(), units(&info))
        } else {
            (time.as_str(), short.min(available))
        };
        c.fit(B(left, y + 3, width, 27), label, 12, MUTED, false, DT_LEFT);
        let mut header_end = left + width;
        if show_source {
            let sx = header_end;
            let r = B(sx, y + 4, name_width.min(space - width), 25);
            header_end += r.2;
            let filter = self.can_filter_source(e);
            if filter && c.hit(r, Op::Card(id, CardOp::Source)) {
                c.rect(r, SELECT, 6);
            }
            c.text(
                B(sx + 4, y + 3, r.2 - 6, 27),
                source,
                12,
                if filter { TEAL } else { MUTED },
                false,
            );
        }
        if hot && !self.multiple() {
            // Lay out from the right so More and Open survive compact widths.
            let mut ops = vec![(CardOp::More, "\u{e712}")];
            if let Some(dest) = destination {
                ops.push((CardOp::Open, dest.icon()));
            }
            ops.extend([
                (CardOp::Paste, "\u{e77f}"),
                (CardOp::Copy, "\u{e8c8}"),
                (CardOp::Star, if e.star { "\u{e735}" } else { "\u{e734}" }),
            ]);
            if e.manual && w >= 446 {
                ops.push((CardOp::Edit, "\u{e70f}"));
            }
            if w >= (if e.manual { 510 } else { 446 }) {
                ops.push((CardOp::Delete, "\u{e74d}"));
            }
            for (op, icon) in ops {
                // Keep all header hit boxes stable. Remaining actions are
                // available from More or the card's context menu.
                let step = if op == CardOp::Delete { 34 } else { 28 };
                if right - step < header_end {
                    break;
                }
                right -= step;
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
            if let Some((label, width)) = slot {
                let width = width.min((right - header_end - 4).max(0));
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
            &format!("已选 {} 条", grouped(self.batch.marked.len())),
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
            let (copy, paste) = (grouped(copy), grouped(paste));
            if room >= 433 && copy.len() + paste.len() <= 9 {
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
                grouped((self.history.query.offset / PAGE) + 1),
                grouped(p.total.div_ceil(PAGE))
            )
        } else if self.history.query.shelf == Shelf::History && p.history == p.total {
            format!("历史 {} 条", grouped(p.history))
        } else {
            format!("{} 条", grouped(p.total))
        };
        let storage = bytes(p.storage_bytes as i64);
        let label = if room > 506 && p.total > PAGE {
            format!("{n}  ·  历史 {} 条  ·  {storage}", grouped(p.history))
        } else if room > 348 {
            format!("{n}  ·  {storage}")
        } else {
            n
        };
        c.fit(
            B(a + width + 6, y, right - a - width - 12, FOOTER),
            &label,
            12,
            MUTED,
            false,
            DT_RIGHT,
        );
    }
}

#[cfg(test)]
mod time_tests {
    use super::local_time;
    use chrono::NaiveDate;

    #[test]
    fn card_times_respect_local_midnight_and_details_are_unambiguous() {
        let today = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let at = |d: NaiveDate| d.and_hms_opt(22, 5, 55).unwrap();
        let yesterday = today.pred_opt().unwrap();
        assert_eq!(local_time(at(today), today, false), "22:05:55");
        assert_eq!(local_time(at(yesterday), today, false), "昨日 22:05:55");
        assert_eq!(
            local_time(at(yesterday.pred_opt().unwrap()), today, false),
            "2026-12-30 22:05:55"
        );
        assert_eq!(
            local_time(at(today.succ_opt().unwrap()), today, false),
            "2027-01-02 22:05:55"
        );
        assert_eq!(local_time(at(today), today, true), "2027-01-01 22:05:55");
        assert_eq!(
            local_time(at(yesterday), today, true),
            "2026-12-31 22:05:55"
        );
    }
}
