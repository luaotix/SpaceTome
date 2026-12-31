use super::*;

impl State {
    pub(super) fn phrase_view(&self, c: &mut Canvas, b: B) {
        let B(x, y, w, h) = b;
        c.text(B(x + 25, y + 13, w - 55, 43), "短语内容", 15, TEAL, true);
        c.border(layout::phrase_frame(b), LIGHT, RULE, 10);
        let tag = y + h - 152;
        c.text(
            B(x + 26, tag, w - 130, 30),
            &format!("文匣分组   ·   已选 {} 个", self.editor.draft_labels.len()),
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
            c.border(
                b,
                if on {
                    SELECT
                } else if hot {
                    HOVER
                } else {
                    WHITE
                },
                if on { TEAL } else { RULE },
                6,
            );
            c.center(
                B(b.0 + 5, b.1, b.2 - 10, b.3),
                name,
                13,
                if on { TEAL } else { INK },
                on,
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
