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
        let info = entry.image();
        let stamp = info.map_or(entry.stamp, |i| i.captured);
        let time = chrono::DateTime::from_timestamp_millis(stamp)
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%Y年%-m月%-d日 %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default();
        let origin = format!("{}   ·   {time}", source_label(&entry.source));
        let name = info.map(|i| i.name.as_str()).filter(|s| !s.is_empty());
        c.fit(
            B(43, 6, w - 60, 31),
            name.unwrap_or(&origin),
            13,
            INK,
            true,
            DT_LEFT,
        );
        let image_format = info.map(|i| match (i.format.as_str(), i.animated) {
            ("PNG", true) => "APNG 动图".to_owned(),
            (label, true) => format!("{label} 动图"),
            (label, false) => label.to_owned(),
        });
        let format = if md && lens.format == Format::Rendered {
            "Markdown 预览"
        } else if md && lens.plain() {
            "Markdown 原文"
        } else if lens.plain() {
            "纯文本"
        } else {
            image_format
                .as_deref()
                .unwrap_or_else(|| entry.kind.label())
        };
        let detail = match entry.kind {
            Kind::Image => format!(
                "{} × {}   ·   {}   ·   {}%",
                grouped(entry.width),
                grouped(entry.height),
                bytes(info.map_or(entry.bytes, |i| i.size as i64)),
                grouped(lens.zoom)
            ),
            Kind::Files => format!("{} 个文件", grouped(entry.paths)),
            _ => format!(
                "{} 字符   ·   {}",
                grouped(entry.characters),
                bytes(entry.bytes)
            ),
        };
        c.fit(
            B(18, 36, w - 36, 26),
            &format!("{format}   ·   {detail}"),
            12,
            MUTED,
            false,
            DT_LEFT,
        );
        let b = B(18, 74, w - 36, h - 140);
        c.rect(B(16, 65, w - 32, 1), RULE, 0);
        let image = lens
            .composite
            .as_ref()
            .or(lens.playback.frame.as_ref())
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
        let counts = format!(
            "复制 {} 次   ·   取用 {} 次",
            grouped(entry.copies),
            grouped(entry.uses)
        );
        let status = if entry.kind == Kind::Image {
            if info.is_none() {
                "无法读取原始图片"
            } else if info.is_some_and(|i| i.animated && i.format == "AVIF") {
                "动态 AVIF 暂不播放，原始文件已保留"
            } else if lens.playback.limited {
                "动画预览受限，原始文件已保留"
            } else if picture.is_none() {
                "暂不支持此格式的图片预览，原始文件已保留"
            } else {
                "已独立保存原始图片"
            }
        } else {
            ""
        };
        let detail = if name.is_some() { &origin } else { &counts };
        c.fit(B(17, h - 57, w - 34, 25), detail, 12, MUTED, false, DT_LEFT);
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
        if !status.is_empty() {
            hint = if status.chars().count() < 13 && image.is_some() {
                format!("{status}   ·   {hint}")
            } else {
                status.to_owned()
            };
        }
        c.fit(B(17, h - 32, w - 32, 25), &hint, 12, TEAL, false, DT_LEFT);
    }
}
