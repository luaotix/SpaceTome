use super::*;

impl State {
    pub(super) fn batch_view(&self, c: &mut Canvas, b: i32) {
        let x = b + 25;
        let width = self.w - x - 25;
        let h = self.h;
        let n = self.batch.marked.len();
        c.text(
            B(x, 87, width - 100, 40),
            &format!("已选择 {n} 条"),
            19,
            INK,
            true,
        );
        c.button(
            B(x + width - 93, 90, 93, 33),
            Op::Unselect,
            "取消多选",
            false,
        );
        c.border(B(x, 144, width, 128), LIGHT, RULE, 12);
        c.icon(B(x, 160, width, 42), "\u{e8b0}", 28, TEAL);
        c.center(
            B(x, 205, width, 30),
            "按住所选条目，拖到目标窗口",
            16,
            INK,
            true,
        );
        c.center(
            B(x, 234, width, 24),
            "从上到下合并文字，图片以文件传递",
            13,
            MUTED,
            false,
        );
        let last = h - 143;
        let rows = ((last - 292) / 41).max(0) as usize;
        for (i, e) in self
            .history
            .page
            .items
            .iter()
            .filter(|e| self.batch.marked.contains(&e.id))
            .take(rows)
            .enumerate()
        {
            let y = 289 + 41 * i as i32;
            let (icon, tint, _) = category(e.kind);
            c.icon(B(x, y, 32, 37), icon, 16, tint);
            c.text(B(x + 37, y, width - 44, 37), &e.title, 14, INK, false);
            c.rect(B(x + 35, y + 38, width - 38, 1), RULE, 0);
        }
        let (images, known) = self.batch_images();
        let export = images || !known;
        if export {
            c.button(B(x, h - 152, width, 36), Op::Export, "导出所选图片", false);
        }
        let remove = match self.history.query.shelf {
            Shelf::Group(_) => "移出分组",
            Shelf::Slots => "清空位置",
            _ if self.history.query.shelf.collection() => "移出文匣",
            _ => "批量删除",
        };
        c.button(B(x, h - 102, 97, 38), Op::Delete, remove, false);
        let w = ((width - 113) / 2).min(126);
        if !images {
            c.button(
                B(self.w - 36 - 2 * w, h - 102, w, 38),
                Op::Copy,
                "合并复制",
                false,
            );
        }
        c.button(
            B(self.w - 25 - w, h - 102, w, 38),
            Op::Paste,
            "批量粘贴",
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
            &format!("收藏标签   ·   已选 {} 个", self.editor.draft_labels.len()),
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
                "保存后可在左侧「收藏标签」中新建标签",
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
