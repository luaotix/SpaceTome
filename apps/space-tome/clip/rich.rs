//! A bounded clipboard reader shared by the list, magnifier and multi-paste.
//! Only text and simple visual attributes leave these parsers. No original
//! markup, objects, font names, resource URLs or executable data are emitted.
mod color;
pub use color::{samples, Color};
mod html;
mod rtf;

use space_core::clip::Parts;
use std::fmt::Write;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub link: bool,
    pub ink: Option<Color>,
    pub fill: Option<Color>,
}

#[derive(Debug, Default)]
pub struct Document {
    pub text: String,
    /// UTF-8 start and style. Adjacent equal runs are merged.
    pub spans: Vec<(usize, Style)>,
    pub truncated: bool,
}
impl Document {
    fn push(&mut self, c: char, style: Style, limit: usize) {
        if c == '\0' {
            return;
        }
        if self.text.len() + c.len_utf8() > limit || self.spans.len() >= 8192 {
            self.truncated = true;
            return;
        }
        if self.spans.last().is_none_or(|v| v.1 != style) {
            self.spans.push((self.text.len(), style));
        }
        self.text.push(c);
    }
    fn line(&mut self, limit: usize) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.push('\n', Style::default(), limit);
        }
    }
    pub fn read(parts: &Parts, limit: usize) -> Option<Self> {
        use super::qc::{capture::FormatKind, classify_format};
        for format in [FormatKind::Html, FormatKind::Rtf] {
            for (name, bytes) in parts {
                if classify_format(0, name) != format {
                    continue;
                }
                let n = bytes
                    .len()
                    .min(limit.saturating_mul(16).clamp(64 * 1024, 4 * 1024 * 1024));
                let mut doc = if matches!(format, FormatKind::Html) {
                    html::parse(&bytes[..n], limit)
                } else {
                    rtf::parse(&bytes[..n], limit)
                };
                doc.truncated |= n < bytes.len();
                if !doc.text.trim().is_empty() {
                    return Some(doc);
                }
            }
        }
        None
    }
    /// A browser may offer a page title in HTML and a different address in
    /// the text format. Keep the actual destination visible when browsing.
    pub fn display(parts: &Parts, link: &str, limit: usize) -> Option<Self> {
        let mut d = Self::read(parts, limit)?;
        if !link.is_empty() && !d.text.contains(link) {
            d.line(limit);
            for ch in link.chars() {
                d.push(
                    ch,
                    Style {
                        link: true,
                        ..Style::default()
                    },
                    limit,
                );
                if d.truncated {
                    break;
                }
            }
        }
        Some(d)
    }
    pub fn append_html(&self, out: &mut String) {
        for (i, &(a, s)) in self.spans.iter().enumerate() {
            let b = self.spans.get(i + 1).map_or(self.text.len(), |v| v.0);
            out.push_str("<span style=\"");
            if s.bold {
                out.push_str("font-weight:bold;");
            }
            if s.italic {
                out.push_str("font-style:italic;");
            }
            if s.underline || s.link {
                out.push_str("text-decoration:underline;");
            }
            if let Some(c) = s.ink.or(s.link.then_some(Color::solid(0x1966ad))) {
                let _ = write!(out, "color:{c};");
            }
            if let Some(c) = s.fill {
                let _ = write!(out, "background-color:{c};");
            }
            out.push_str("\">");
            escape(&self.text[a..b], out);
            out.push_str("</span>");
        }
    }
}
pub fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("<br>"),
            '\r' | '\0' => {}
            c => out.push(c),
        }
    }
}
/// CF_HTML offsets are bytes in the final UTF-8 buffer, excluding the NUL.
pub fn clipboard_html(fragment: &str) -> Vec<u8> {
    let head = |a: usize, b: usize, c: usize, d: usize| {
        format!("Version:1.0\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n")
    };
    let before = "<html><body><!--StartFragment-->";
    let after = "<!--EndFragment--></body></html>";
    let a = head(0, 0, 0, 0).len();
    let c = a + before.len();
    let d = c + fragment.len();
    let mut value = head(a, d + after.len(), c, d);
    value.push_str(before);
    value.push_str(fragment);
    value.push_str(after);
    value.push('\0');
    value.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_preview_shows_the_actual_destination_beside_an_html_label() {
        let link = "https://example.invalid/test";
        let snippet = vec![("HTML Format".into(), clipboard_html("<b>Title</b>"))];
        let shown = Document::display(&snippet, link, 128).unwrap();
        assert_eq!(shown.text.trim(), format!("Title\n{link}"));
        assert!(shown.spans.last().unwrap().1.link);
        let literal = vec![("HTML Format".into(), clipboard_html(link))];
        assert_eq!(
            Document::display(&literal, link, 128).unwrap().text.trim(),
            link
        );
    }
    #[test]
    fn safe_styles_lists_and_utf8_offsets() {
        let raw = r#"<body><div style="color: rgb(20, 11, 30); background-color:#fea"><b>中文&amp;字</b><script>bad()</script><img src="https://bad"><br><a href="file://bad">here</a></div><li>1</li></body>"#;
        let data = clipboard_html(raw);
        let d = Document::read(&vec![("HTML Format".into(), data.clone())], 1024).unwrap();
        assert_eq!(d.text.trim(), "中文&字\nhere\n• 1");
        assert!(d.spans[0].1.bold);
        assert_eq!(d.spans[0].1.fill, Some(Color::solid(0xffeeaa)));
        assert_eq!(d.spans[0].1.ink, Some(Color::solid(0x140b1e)));
        let mut safe = String::new();
        d.append_html(&mut safe);
        assert!(!safe.contains("bad"));
        assert!(safe.contains("underline"));
        let mut offsets = std::str::from_utf8(&data)
            .unwrap()
            .lines()
            .skip(1)
            .take(4)
            .map(|l| l.split_once(':').unwrap().1.parse::<usize>().unwrap());
        assert_eq!(data[offsets.next().unwrap()], b'<');
        assert_eq!(offsets.next().unwrap(), data.len() - 1);
        assert_eq!(
            &data[offsets.next().unwrap()..offsets.next().unwrap()],
            raw.as_bytes()
        );
    }
    #[test]
    fn translucent_html_keeps_the_tint_in_display_and_batch_output() {
        let raw = r#"<p style="background-color:rgba(0,0,0,0.03);color:rgb(22,28,32)">A<span style="background-color:transparent">B</span></p>"#;
        let parts = vec![("HTML Format".into(), clipboard_html(raw))];
        let d = Document::read(&parts, 64).unwrap();
        assert_eq!(d.text.trim(), "AB");
        assert_eq!(d.spans[0].1.fill.unwrap().on(0xffffff), 0xf7f7f7);
        let mut safe = String::new();
        d.append_html(&mut safe);
        assert!(safe.contains("background-color:#00000008;"));
        assert_eq!(parts[0].1, clipboard_html(raw));
    }
    #[test]
    fn rtf_does_not_leak_destinations() {
        let data=br"{\rtf1\ansi{\fonttbl{\f0 BAD;}}{\colortbl;\red191\green0\blue1;}{\b\cf1 \u20013?\u25991?}\par A{\*\generator bad;}\u-10179?\u-8704?}".to_vec();
        let d = Document::read(&vec![("Rich Text Format".into(), data)], 128).unwrap();
        assert_eq!(d.text, "中文\nA😀");
        assert!(d.spans[0].1.bold);
        assert_eq!(d.spans[0].1.ink, Some(Color::solid(0xbf0001)));
    }
}
