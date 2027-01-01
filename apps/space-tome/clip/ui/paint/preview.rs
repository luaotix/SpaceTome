use super::*;
use crate::clip::rich::Format;
impl State {
    pub(in crate::clip::ui) fn paint_preview(&self, dc: HDC) {
        let Some((entry, picture)) = &self.history.detail else {
            return;
        };
        let lens = &self.lens;
        let (w, h) = (lens.w, lens.h);
        if lens.id != entry.id || w <= 0 || h <= 0 {
            return;
        }
        let mut c = Canvas::new(dc, self.s, self.style.clone(), theme(), None);
        c.rect(B(0, 0, w + 2, h + 2), RIM, 0);
        c.rect(B(1, 1, w - 2, h - 2), WHITE, 0);
        let md = self.history.formats.markdown();
        c.kind(
            B(13, 10, 23, 23),
            if lens.plain() { Kind::Text } else { entry.kind },
            md && lens.format != Format::Original,
        );
        c.text(
            B(43, 6, w - 60, 31),
            &format!(
                "{}   ·   {}",
                source_label(&entry.source),
                history::when(entry.stamp, true)
            ),
            13,
            INK,
            true,
        );
        let format = if md && lens.format == Format::Rendered {
            "Markdown 预览"
        } else if md && lens.plain() {
            "Markdown 原文"
        } else if lens.plain() {
            "纯文本"
        } else {
            entry.kind.label()
        };
        let detail = match entry.kind {
            Kind::Image => format!(
                "{} × {}   ·   {}   ·   {}%",
                grouped(entry.width),
                grouped(entry.height),
                bytes(picture.as_ref().map_or(entry.bytes, |p| p.original_bytes)),
                grouped(lens.zoom)
            ),
            Kind::Files => format!("{} 个文件", grouped(entry.paths)),
            _ => format!(
                "{} 字符   ·   {}",
                grouped(entry.characters),
                bytes(entry.bytes)
            ),
        };
        c.text(
            B(18, 36, w - 36, 26),
            &format!("{format}   ·   {detail}"),
            12,
            MUTED,
            false,
        );
        let b = B(18, 74, w - 36, h - 140);
        c.rect(B(16, 65, w - 32, 1), RULE, 0);
        let image = lens
            .composite
            .as_ref()
            .or(picture.as_ref())
            .filter(|_| !lens.plain());
        if let Some(p) = image {
            c.photo(lens.image_box.unwrap_or_else(|| b.rect(self.s)), p, false);
        } else {
            let f = flow::Faces::new(&self.style, self.s);
            let n = lens.visible_lines();
            c.flow(
                B(b.0, b.1, b.2, n as i32 * lens.flow.height),
                &f,
                &lens.flow,
                lens.scroll,
                WHITE,
            );
            c.scrollbar(&lens.bar, lens.rail());
        }
        c.rect(B(16, h - 59, w - 32, 1), RULE, 0);
        c.text(
            B(17, h - 57, w - 34, 25),
            &format!(
                "复制 {} 次   ·   取用 {} 次",
                grouped(entry.copies),
                grouped(entry.uses)
            ),
            12,
            MUTED,
            false,
        );
        let mut hint = if image.is_some() {
            "Ctrl + 滚轮缩放"
        } else if lens.flow.more {
            "预览已截短，粘贴保留完整内容"
        } else {
            "Ctrl + 滚轮阅读"
        }
        .to_owned();
        if self.switchable() {
            hint.push_str(if lens.plain() {
                "    Alt 返回预览"
            } else {
                "    Alt 查看原文"
            });
            if w >= 470 {
                hint.push_str("    Ctrl + Alt + 滚轮切换格式");
            }
        }
        if w >= 550 {
            crate::clip::PREFS.with_borrow(|prefs| {
                if prefs.hotkeys && prefs.recording && prefs.keys[1].mods != 0 {
                    if let Some(e) = self
                        .history
                        .page
                        .items
                        .iter()
                        .find(|e| e.id == entry.id && e.rank > 0)
                    {
                        hint.push_str("    ");
                        hint.push_str(
                            &prefs.keys[1]
                                .label(true)
                                .replace("1–0", &(e.rank % 10).to_string()),
                        );
                    }
                }
            });
        }
        c.text(B(17, h - 32, w - 32, 25), &hint, 12, TEAL, false);
    }
}
