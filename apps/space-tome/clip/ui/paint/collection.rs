use super::*;

impl State {
    pub(super) fn label_editor(&self, c: &mut Canvas, b: i32, prompt: Prompt) {
        use space_core::snippets::{Badge, ICONS};
        let B(x, y, w, h) = self.label_box(b);
        let title = match prompt {
            Prompt::CollectNew => "新建分组并收藏",
            Prompt::Label(0) => "新建文匣分组",
            _ => "编辑分组",
        };
        c.text(B(x, y, w, 38), title, 19, INK, true);
        c.border(layout::label_frame(self.label_box(b)), LIGHT, TEAL, 9);
        let picked = self.editor.badge;
        let hint = picked.map_or("自动匹配", |b| ICONS[b.icon].1);
        c.text(
            B(x, y + 93, w, 31),
            &format!("分组图标   ·   {hint}"),
            14,
            MUTED,
            true,
        );
        // One keyboard order and one hit per tile. The first choice follows
        // the group name. All other choices include their color.
        let cols = (ICONS.len() + 1).div_ceil(2) as i32;
        for n in 0..=ICONS.len() {
            let (col, row) = (n as i32 % cols, n as i32 / cols);
            let cell = (w + 6) / cols;
            let b = B(x + (w + 6) * col / cols, y + 126 + row * 51, cell - 6, 44);
            let icon = n.checked_sub(1);
            let active = picked.map(|b| b.icon) == icon;
            let hot = c.hit(b, Op::Badge(icon));
            let bg = if active {
                SELECT
            } else if hot {
                HOVER
            } else {
                WHITE
            };
            c.border(b, bg, if active || hot { TEAL } else { RULE }, 9);
            if let Some(badge) = icon.and_then(Badge::choice) {
                // Existing selections can carry a custom legacy tint.
                let mark = picked.filter(|v| v.icon == badge.icon).unwrap_or(badge);
                c.label_badge(B(b.0 + (b.2 - 28) / 2 - 1, b.1 + 7, 28, 28), mark, bg);
            } else {
                c.fit(
                    b,
                    "自动",
                    13,
                    if active { TEAL } else { INK },
                    active,
                    DT_CENTER,
                );
            }
        }
        let by = y + h - 46;
        c.rect(B(x, by - 15, w, 1), RULE, 0);
        c.button(B(x + w - 209, by, 89, 38), Op::Cancel, "取消", false);
        c.button(
            B(x + w - 110, by, 110, 38),
            Op::Ok,
            if self.editor.writing {
                "保存中"
            } else if prompt == Prompt::CollectNew {
                "收藏"
            } else {
                "保存"
            },
            true,
        );
    }

    pub(super) fn phrase_view(&self, c: &mut Canvas, b: B) {
        let B(x, y, w, h) = b;
        c.text(B(x + 25, y + 13, w - 55, 43), "短语内容", 15, TEAL, true);
        c.border(layout::phrase_frame(b), LIGHT, RULE, 10);
        let tag = y + h - 152;
        c.text(
            B(x + 26, tag, w - 130, 30),
            &format!(
                "文匣分组   ·   已选 {} 个",
                grouped(self.editor.draft_labels.len())
            ),
            13,
            MUTED,
            true,
        );
        if self.history.page.labels.len() > 6 {
            c.glyph(
                B(x + w - 96, tag, 30, 28),
                Op::TagPage(-1),
                "\u{e76b}",
                MUTED,
            );
            c.glyph(
                B(x + w - 58, tag, 30, 28),
                Op::TagPage(1),
                "\u{e76c}",
                MUTED,
            );
        }
        if self.history.page.labels.is_empty() {
            c.text(
                B(x + 26, tag + 29, w - 50, 30),
                "保存后可在左侧「文匣」旁新建分组",
                13,
                MUTED,
                false,
            );
        }
        let col = (w - 48) / 3;
        for (i, (key, name, _)) in self
            .history
            .page
            .labels
            .iter()
            .skip(self.editor.label_page * 6)
            .take(6)
            .enumerate()
        {
            let b = B(
                x + 25 + (i % 3) as i32 * col,
                tag + 31 + (i / 3) as i32 * 29,
                col - 6,
                26,
            );
            let on = self.editor.draft_labels.contains(key);
            let hot = c.hit(b, Op::DraftTag(*key));
            let surface = if on {
                SELECT
            } else if hot {
                HOVER
            } else {
                WHITE
            };
            c.border(b, surface, if on { TEAL } else { RULE }, 6);
            c.label_badge(
                B(b.0 + 6, b.1 + 3, 18, 18),
                self.badge_at(self.editor.label_page * 6 + i),
                surface,
            );
            c.fit(
                B(b.0 + 30, b.1, b.2 - 36, b.3),
                name,
                13,
                if on { TEAL } else { INK },
                on,
                DT_LEFT,
            );
        }
        c.text(
            B(x + 26, y + h - 52, w - 265, 32),
            &self.status,
            13,
            AMBER,
            false,
        );
        c.button(
            B(x + w - 217, y + h - 52, 86, 35),
            Op::Cancel,
            "取消",
            false,
        );
        c.button(
            B(x + w - 119, y + h - 52, 94, 35),
            Op::Ok,
            if self.editor.writing {
                "保存中"
            } else {
                "保存"
            },
            true,
        );
    }
}
