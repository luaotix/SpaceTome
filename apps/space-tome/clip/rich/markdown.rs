//! Read-only preview. The source body and original clipboard formats never
//! pass through the Markdown renderer on their way to search, copy or paste.
use super::{Decoration, Document, Style};
use space_core::{
    clip::{Entry, Kind, Parts},
    markdown::{self, Fence, Fences, Inline, Lists},
};

pub const PREVIEW_LIMIT: usize = 450_000;
const MAX_LINE: usize = 16_384;

#[derive(Default)]
pub struct Preview {
    markdown: Option<Document>,
    rich: Option<Document>,
}

#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub enum Format {
    #[default]
    Rendered,
    Source,
    Original,
}

impl Preview {
    pub fn new(entry: &Entry, parts: &Parts) -> Self {
        Self {
            markdown: match entry.kind {
                Kind::Text | Kind::Rich => render(&entry.body, PREVIEW_LIMIT),
                _ => None,
            },
            rich: match entry.kind {
                Kind::Rich | Kind::Link => Document::display(parts, &entry.link, PREVIEW_LIMIT),
                _ => None,
            },
        }
    }
    pub fn has_formats(&self) -> bool {
        self.markdown.is_some() || self.rich.is_some()
    }
    pub fn markdown(&self) -> bool {
        self.markdown.is_some()
    }
    pub fn show(&self, mode: Format) -> Option<&Document> {
        match mode {
            Format::Rendered => self.markdown.as_ref().or(self.rich.as_ref()),
            Format::Original => self.rich.as_ref(),
            Format::Source => None,
        }
    }
    pub fn cycle(&self, current: Format, forward: bool) -> Format {
        use Format::*;
        if self.markdown.is_some() && self.rich.is_some() {
            match (current, forward) {
                (Rendered, true) | (Original, false) => Source,
                (Source, true) | (Rendered, false) => Original,
                _ => Rendered,
            }
        } else if current == Rendered {
            Source
        } else {
            Rendered
        }
    }
}

/// List bodies are excerpts. Keep the parser bounded even for an expanded card.
pub fn card_preview(entry: &Entry) -> Option<Document> {
    match entry.kind {
        Kind::Text | Kind::Rich => render(&entry.body, MAX_LINE),
        _ => None,
    }
}

struct Writer {
    doc: Document,
    limit: usize,
    recognized: bool,
}
impl Writer {
    fn text(&mut self, text: &str, style: Style) {
        for ch in text.chars() {
            self.doc.push(ch, style, self.limit);
            if self.doc.truncated {
                break;
            }
        }
    }
    fn newline(&mut self, row: usize) {
        if !self.doc.source_lines.is_empty() {
            self.doc.push('\n', Style::default(), self.limit);
        }
        self.doc.source_lines.push(row);
    }
    fn inline(&mut self, line: &str, base: Style) {
        let links = line.contains("](") && line.contains('[');
        if line.len() > MAX_LINE || !links && !line.contains(['*', '`', '<']) {
            self.text(line, base);
            return;
        }
        let input: Vec<_> = line.encode_utf16().collect();
        if links {
            self.linked(&input, base);
            return;
        }
        let mut at = 0;
        // The shared recognizer emits disjoint runs in UTF-16 order.
        markdown::inline_spans(&input, &mut |a, b, mark| {
            if self.doc.truncated {
                return;
            }
            self.units(&input[at..a], base);
            at = b;
            let style = match mark {
                Inline::Hidden => return,
                Inline::Code => Style { code: true, ..base },
                Inline::Strong => Style { bold: true, ..base },
            };
            self.recognized = true;
            self.units(&input[a..b], style);
        });
        self.units(&input[at..], base);
    }
    fn linked(&mut self, input: &[u16], base: Style) {
        // Work on the same UTF-16 boundaries as Notes. Keep code literal,
        // including when a destination contains punctuation or backticks.
        let mut styles = vec![Some(base); input.len()];
        markdown::inline_spans(input, &mut |a, b, mark| {
            let style = match mark {
                Inline::Hidden => None,
                Inline::Code => Some(Style { code: true, ..base }),
                Inline::Strong => Some(Style { bold: true, ..base }),
            };
            self.recognized |= style.is_some() && a < b;
            styles[a..b].fill(style);
        });
        let mut open = None;
        let mut at = 0;
        while at < input.len() {
            let i = at;
            at += 1;
            if input[i] == 92 {
                at += 1;
                continue;
            }
            if styles[i].is_none_or(|s| s.code) {
                continue;
            }
            match input[i] {
                91 => open = (i == 0 || input[i - 1] != 33).then_some(i),
                93 => {
                    let Some(start) = open.take() else { continue };
                    if input.get(at) != Some(&40)
                        || styles[start + 1..i].iter().all(Option::is_none)
                        || blank(&input[start + 1..i])
                    {
                        continue;
                    }
                    let Some(end) = destination(input, at) else {
                        break;
                    };
                    if blank(&input[at + 1..end]) {
                        continue;
                    }
                    self.recognized = true;
                    styles[start] = Some(Style {
                        decoration: Decoration::Chain,
                        ..base
                    });
                    for style in styles[start + 1..i].iter_mut().flatten() {
                        style.link = true;
                    }
                    styles[i..=end].fill(None);
                    at = end + 1;
                }
                _ => {}
            }
        }
        let mut begin = 0;
        while begin < styles.len() && !self.doc.truncated {
            let style = styles[begin];
            let mut end = begin + 1;
            while end < styles.len() && styles[end] == style {
                end += 1;
            }
            if let Some(s) = style {
                if s.decoration == Decoration::Chain {
                    self.doc.push('\u{fffc}', s, self.limit);
                } else {
                    self.units(&input[begin..end], s);
                }
            }
            begin = end;
        }
    }
    fn units(&mut self, units: &[u16], style: Style) {
        for ch in char::decode_utf16(units.iter().copied()) {
            if self.doc.truncated {
                break;
            }
            self.doc
                .push(ch.unwrap_or(char::REPLACEMENT_CHARACTER), style, self.limit);
        }
    }
}

fn blank(text: &[u16]) -> bool {
    text.iter()
        .all(|&v| char::from_u32(v.into()).is_some_and(char::is_whitespace))
}

/// Parse only the delimiters. Never visit, resolve or fetch a pasted target.
fn destination(input: &[u16], opening: usize) -> Option<usize> {
    let mut depth = 1;
    let mut i = opening + 1;
    while i < input.len() {
        match input[i] {
            92 => i += 1,
            40 => depth += 1,
            41 => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn render(source: &str, limit: usize) -> Option<Document> {
    let end = source.floor_char_boundary(limit.min(source.len()));
    let text = &source[..end];
    if !text.contains(['#', '*', '`', '~', '-', '+', ')', '.', '>', '|']) {
        return None;
    }
    let mut out = Writer {
        doc: Document::default(),
        limit,
        recognized: false,
    };
    let plain = Style::default();
    let title = Style {
        heading: true,
        bold: true,
        ..plain
    };
    let code = Style {
        code: true,
        ..plain
    };
    let mut fences = Fences::default();
    let mut lists = Lists::default();
    // A very long single line remains available verbatim, without spending
    // the clipboard worker's time searching it for paired delimiters.
    let tables = if text.contains('|') && text.lines().all(|l| l.len() <= MAX_LINE) {
        markdown::table::parse(text)
    } else {
        vec![]
    };
    let mut rows = tables
        .iter()
        .flat_map(|t| t.lines.iter().enumerate())
        .peekable();
    let mut offset = 0;
    for (row_index, raw) in text.split('\n').enumerate() {
        if out.doc.truncated || out.doc.source_lines.len() >= 8500 {
            out.doc.truncated = true;
            break;
        }
        let start = offset;
        offset += raw.encode_utf16().count() as i32 + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some((i, row)) = rows.next_if(|(_, r)| r.start == start) {
            lists = Lists::default();
            out.recognized = true;
            if i == 1 {
                continue;
            } // separator row
            out.newline(row_index);
            for (column, cell) in row.cells.iter().enumerate() {
                if column > 0 {
                    out.text(
                        "  │  ",
                        Style {
                            heading: true,
                            ..plain
                        },
                    );
                }
                out.inline(&cell.value, if i == 0 { title } else { plain });
            }
            continue;
        }
        if let Some(part) = fences.line(line) {
            lists = Lists::default();
            out.recognized = true;
            match part {
                Fence::Begin(lang) if !lang.is_empty() => {
                    out.newline(row_index);
                    out.text(lang, title);
                }
                Fence::Body => {
                    out.newline(row_index);
                    out.text(line, code);
                }
                _ => {}
            }
            continue;
        }
        out.newline(row_index);
        let trimmed = line.trim();
        if trimmed.len() >= 3 && trimmed.bytes().all(|v| v == b'-') {
            out.recognized = true;
            out.doc.push(
                '\u{fffc}',
                Style {
                    decoration: Decoration::Rule,
                    ..plain
                },
                limit,
            );
        } else if let Some(n) = markdown::heading(line) {
            out.recognized = true;
            out.inline(&line[n + 1..], title);
        } else if let Some((prefix, list)) = lists.parse(line) {
            out.recognized = true;
            let mut body = &line[prefix..];
            out.text(&"    ".repeat(list.depth.into()), plain);
            if list.ordered {
                let end = if list.parenthesis { ')' } else { '.' };
                out.text(&format!("{}{end}  ", list.number), title);
            } else if let Some(tail) = body.strip_prefix("[ ] ") {
                out.text("☐  ", title);
                body = tail;
            } else if let Some(tail) = body
                .strip_prefix("[x] ")
                .or_else(|| body.strip_prefix("[X] "))
            {
                out.text("☑  ", title);
                body = tail;
            } else {
                out.text("•  ", title);
            }
            out.inline(body, plain);
            continue;
        } else if let Some(body) = line.strip_prefix("> ") {
            out.recognized = true;
            out.text("▏ ", title);
            out.inline(
                body,
                Style {
                    italic: true,
                    ..plain
                },
            );
        } else {
            out.inline(line, plain);
        }
        if !line.trim().is_empty() {
            lists = Lists::default();
        }
    }
    out.doc.truncated |= end < source.len();
    (out.recognized && !out.doc.text.trim().is_empty()).then_some(out.doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(d: &Document, part: &str) -> Style {
        let pos = d.text.find(part).unwrap();
        d.spans.iter().rev().find(|(at, _)| *at <= pos).unwrap().1
    }
    #[test]
    fn notes_syntax_and_utf16_offsets_keep_emoji_and_literal_code() {
        let raw = "## 潮汐 🌊\r\n- [x] 做好 **记录** 和 `检查`\r\n1) 海岸\r\n1) 海风\r\n> 摘录\r\n~~~rs\r\n**原样**\r\n~~~";
        let d = render(raw, PREVIEW_LIMIT).unwrap();
        assert!(style(&d, "潮汐").heading && style(&d, "记录").bold);
        assert!(style(&d, "检查").code && style(&d, "摘录").italic);
        assert!(style(&d, "**原样**").code && !style(&d, "**原样**").bold);
        assert!(d
            .text
            .contains("潮汐 🌊\n☑  做好 记录 和 检查\n1)  海岸\n2)  海风"));
        assert!(d.spans.iter().all(|(i, _)| d.text.is_char_boundary(*i)));
    }
    #[test]
    fn tables_share_notes_fences_escaped_pipes_and_code_rules() {
        let d = render(
            "列一 | 列二\r\n---|:---:\r\n紫\\|蓝 | `a|b`\r\n```\r\na|b\r\n-|-\r\n```",
            1024,
        )
        .unwrap();
        assert_eq!(d.text, "列一  │  列二\n紫|蓝  │  a|b\na|b\n-|-");
        assert!(style(&d, "列一").bold && style(&d, "a|b").code);
    }
    #[test]
    fn literal_text_stays_plain_and_large_previews_are_bounded() {
        for raw in [
            "#178C79",
            "C:\\tmp\\abc.md",
            "a * b",
            "**未闭合",
            "`未闭合",
            "https://example.com/a",
            "1.25",
            "a|b",
            "\\**转义**",
        ] {
            assert!(render(raw, 1024).is_none(), "{raw}");
        }
        let d = render(&format!("# Title\n{}", "文🌱".repeat(500)), 500).unwrap();
        assert!(d.truncated && d.text.len() <= 500);
        let d = render(&"**a** ".repeat(20_000), PREVIEW_LIMIT);
        assert!(d.is_none(), "long single lines stay plain");
        let d = render(&"**b**\n".repeat(20_000), PREVIEW_LIMIT).unwrap();
        assert!(d.truncated && d.spans.len() <= 8192);
    }
    #[test]
    fn rules_and_link_marks_are_preview_objects_not_changes_to_the_body() {
        let raw =
            "  --- \r\n去 [**海风**🌿](https://example.org/a(b)c) 和 [归途](../回去.md)。\r\n----";
        let entry = Entry {
            body: raw.into(),
            kind: Kind::Text,
            ..Default::default()
        };
        let d = card_preview(&entry).unwrap();
        assert_eq!(d.source_lines, [0, 1, 2]);
        assert_eq!(
            d.text,
            "\u{fffc}\n去 \u{fffc}海风🌿 和 \u{fffc}归途。\n\u{fffc}"
        );
        assert_eq!(
            d.spans
                .iter()
                .filter(|(_, s)| s.decoration == Decoration::Rule)
                .count(),
            2
        );
        assert_eq!(
            d.spans
                .iter()
                .filter(|(_, s)| s.decoration == Decoration::Chain)
                .count(),
            2
        );
        assert!(style(&d, "海风").link && style(&d, "海风").bold && style(&d, "🌿").link);
        assert!(style(&d, "归途").link && !style(&d, "。").link);
        assert_eq!(entry.body, raw);
    }
    #[test]
    fn incomplete_links_images_escapes_and_code_stay_literal() {
        for raw in [
            "A---B",
            "--",
            "[a](",
            "[a]( )",
            "[a](x(y)",
            "[](a)",
            "![图](x)",
            r"\[a](x)",
            "arr[0]",
        ] {
            assert!(render(raw, 1024).is_none(), "{raw}");
        }
        let list = render("- -", 1024).unwrap();
        assert!(!list
            .spans
            .iter()
            .any(|(_, s)| s.decoration == Decoration::Rule));
        let d = render(
            "~~~\n---\n[代码](保留)\n~~~\n\x60[另一个](目标)\x60 [链接](a\\)b)",
            1024,
        )
        .unwrap();
        assert_eq!(d.text, "---\n[代码](保留)\n[另一个](目标) \u{fffc}链接");
        assert_eq!(d.source_lines, [1, 2, 4]);
        assert!(style(&d, "---").code && style(&d, "另一个").code && style(&d, "链接").link);
        let d = render("甲|乙\n---|---\n[a](b)|c", 1024).unwrap();
        assert_eq!(d.source_lines, [0, 2]);
        assert!(!d
            .spans
            .iter()
            .any(|(_, s)| s.decoration == Decoration::Rule));
        assert!(style(&d, "a").link);
    }
    #[test]
    fn rich_source_is_an_independent_format_while_paste_uses_original_parts() {
        let entry = Entry {
            kind: Kind::Rich,
            body: "# 章节".into(),
            ..Default::default()
        };
        let parts = vec![(
            "HTML Format".into(),
            super::super::clipboard_html("<b>排版</b>"),
        )];
        let preview = Preview::new(&entry, &parts);
        use Format::*;
        assert_eq!(preview.show(Rendered).unwrap().text, "章节");
        assert!(preview.show(Source).is_none());
        assert_eq!(preview.show(Original).unwrap().text.trim(), "排版");
        assert_eq!(preview.cycle(Rendered, true), Source);
        assert_eq!(preview.cycle(Source, true), Original);
        assert_eq!(preview.cycle(Rendered, false), Original);
        assert_eq!(entry.body, "# 章节");
        assert_eq!(Document::read(&parts, 1024).unwrap().text.trim(), "排版");
    }
}
