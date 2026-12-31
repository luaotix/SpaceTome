use super::*;
impl State {
    pub(in crate::clip::ui) fn paint_preview(&self, output: HDC) {
        let Some((entry, picture)) = &self.history.detail else {
            return;
        };
        let lens = &self.lens;
        let (w, h) = (lens.w, lens.h);
        if lens.id != entry.id || w <= 0 || h <= 0 {
            return;
        }
        let area = B(0, 0, w, h);
        let px = area.rect(self.s);
        let layer = Layer::new(output, px.right + 2, px.bottom + 2);
        let dc = layer.as_ref().map_or(output, Layer::raw);
        let mut c = Canvas::new(dc, self.s, self.style.clone(), theme(), None);
        c.rect(B(0, 0, w + 2, h + 2), RIM, 0);
        c.rect(B(1, 1, w - 2, h - 2), WHITE, 0);
        c.icon(B(13, 6, 25, 31), category(entry.kind).0, 17, TEAL);
        c.text(
            B(43, 6, w - 60, 31),
            &format!(
                "{}   ·   {}",
                entry.source,
                history::when(entry.stamp, true)
            ),
            13,
            INK,
            true,
        );
        let format = if lens.plain {
            "纯文本"
        } else {
            entry.kind.label()
        };
        let detail = match entry.kind {
            Kind::Image => format!(
                "{} × {}   ·   {}   ·   {}%",
                entry.width,
                entry.height,
                bytes(picture.as_ref().map_or(entry.bytes, |p| p.original_bytes)),
                lens.zoom
            ),
            Kind::Files => format!("{} 个文件", entry.paths),
            _ => format!("{} 字符   ·   {}", entry.characters, bytes(entry.bytes)),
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
        let image = picture.as_ref().filter(|_| !lens.plain);
        if let Some(p) = image {
            let old = c.clip(b);
            let pw = b.2 * lens.zoom / 100;
            let ph = b.3 * lens.zoom / 100;
            c.photo(
                B(b.0 + (b.2 - pw) / 2, b.1 + (b.3 - ph) / 2, pw, ph),
                p,
                false,
            );
            c.unclip(old);
        } else {
            let f = flow::Faces::new(&self.style, self.s);
            let n = (b.3 / f.height).max(1) as usize;
            c.flow(
                B(b.0, b.1, b.2, n as i32 * f.height),
                &f,
                &lens.flow,
                lens.scroll,
            );
            let total = lens.flow.lines.len();
            if total > n {
                let size = ((b.3 as usize * n / total) as i32).max(12);
                c.rect(
                    B(
                        w - 11,
                        b.1 + ((b.3 - size) as usize * lens.scroll / (total - n)) as i32,
                        4,
                        size,
                    ),
                    RIM,
                    2,
                );
            }
        }
        c.rect(B(16, h - 59, w - 32, 1), RULE, 0);
        c.text(
            B(17, h - 57, w - 34, 25),
            &format!(
                "复制 {} 次   ·   取用 {} 次   ·   {}",
                entry.copies, entry.uses, entry.title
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
        if self.history.rich.is_some()
            || picture.is_some() && (!entry.body.is_empty() || !entry.link.is_empty())
        {
            hint.push_str("    Ctrl + Alt + 滚轮切换格式");
        }
        let prefs = crate::clip::settings();
        if let Some(e) = self.history.page.items.iter().find(|e| {
            e.id == entry.id
                && e.rank > 0
                && prefs.hotkeys
                && prefs.recording
                && prefs.keys[1].mods != 0
        }) {
            if w >= 550 {
                hint.push_str("    ");
                hint.push_str(
                    &prefs.keys[1]
                        .label(true)
                        .replace("1–0", &(e.rank % 10).to_string()),
                );
            }
        }
        c.text(B(17, h - 32, w - 32, 25), &hint, 12, TEAL, false);
        if layer.is_some() {
            unsafe {
                BitBlt(output, 0, 0, px.right + 1, px.bottom + 1, dc, 0, 0, SRCCOPY);
            }
        }
    }
}
