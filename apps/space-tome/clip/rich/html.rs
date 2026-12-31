use super::{Document, Style};

fn color(raw: &str) -> Option<u32> {
    let v = raw.trim();
    if let Some(v) = v.strip_prefix('#') {
        return match v.len() {
            3 => {
                let c = u32::from_str_radix(v, 16).ok()?;
                Some(((c & 0xf00) << 8 | (c & 0xf0) << 4 | c & 15) * 17)
            }
            6 => u32::from_str_radix(v, 16).ok(),
            _ => None,
        };
    }
    if v.starts_with("rgb(") || v.starts_with("rgba(") {
        let mut nums = v
            .split_once('(')?
            .1
            .split(')')
            .next()?
            .split([',', ' ', '/'])
            .filter(|s| !s.is_empty());
        let mut c = 0;
        for _ in 0..3 {
            c = (c << 8) | nums.next()?.parse::<u8>().ok()? as u32;
        }
        return (nums.next() != Some("0")).then_some(c);
    }
    Some(match v {
        "red" => 0xff0000,
        "green" => 0x008000,
        "blue" => 0xff,
        "white" => 0xffffff,
        "black" => 0,
        "gray" | "grey" => 0x808080,
        "yellow" => 0xffff00,
        "orange" => 0xffa500,
        "purple" => 0x800080,
        _ => return None,
    })
}
fn attr<'a>(mut tag: &'a str, key: &str) -> Option<&'a str> {
    while !tag.is_empty() {
        let trimmed = tag.trim_start();
        let cut = trimmed
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(trimmed.len());
        let k = &trimmed[..cut];
        tag = trimmed[cut..].trim_start();
        if !tag.starts_with('=') {
            continue;
        }
        tag = tag[1..].trim_start();
        let (value, rest) = match tag.as_bytes().first()? {
            b'\'' | b'"' => tag[1..].split_once(tag.as_bytes()[0] as char)?,
            _ => tag.split_once(char::is_whitespace).unwrap_or((tag, "")),
        };
        if k == key {
            return Some(value);
        }
        tag = rest;
    }
    None
}
fn entity(s: &str) -> Option<char> {
    Some(match s {
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "amp" => '&',
        "nbsp" | "ensp" | "emsp" => ' ',
        "bull" => '•',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        _ => {
            let n = s.strip_prefix('#')?;
            char::from_u32(if let Some(v) = n.strip_prefix(['x', 'X']) {
                u32::from_str_radix(v, 16).ok()?
            } else {
                n.parse().ok()?
            })?
        }
    })
}
#[derive(Default, Clone, Copy)]
struct Frame {
    style: Style,
    preserve: bool,
    hidden: bool,
}
fn opened(mut f: Frame, name: &str, attrs: &str) -> Frame {
    let s = &mut f.style;
    match name {
        "script" | "style" | "object" | "iframe" | "head" | "svg" | "template" | "title" => {
            f.hidden = true
        }
        "strong" | "b" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" => s.bold = true,
        "a" => s.link = true,
        "u" | "ins" => s.underline = true,
        "i" | "em" => s.italic = true,
        "mark" => s.fill = Some(0xffef9a),
        "pre" => f.preserve = true,
        "font" => s.ink = attr(attrs, "color").and_then(color).or(s.ink),
        _ => {}
    }
    for pair in attr(attrs, "style").unwrap_or("").split(';') {
        let Some((k, v)) = pair.split_once(':') else {
            continue;
        };
        let v = v.trim().trim_end_matches("!important").trim();
        match k.trim() {
            "color" => s.ink = color(v).or(s.ink),
            "background" | "background-color" => s.fill = color(v).or(s.fill),
            "font-weight" => {
                s.bold = matches!(v, "bold" | "bolder") || v.parse::<u16>().unwrap_or(0) >= 600
            }
            "font-style" => s.italic = v == "italic",
            "white-space" => f.preserve = v.starts_with("pre") || v == "break-spaces",
            "text-decoration" | "text-decoration-line" => s.underline = v.contains("underline"),
            "display" if v == "none" => f.hidden = true,
            "visibility" if v == "hidden" => f.hidden = true,
            _ => {}
        }
    }
    f
}

pub(super) fn parse(bytes: &[u8], limit: usize) -> Document {
    let data = String::from_utf8_lossy(bytes);
    let mut rest = data.trim_end_matches('\0');
    if rest.trim_start().starts_with("Version:") {
        rest = rest.find('<').map_or("", |i| &rest[i..]);
    }
    // Keep inherited colors on ancestors of the fragment.
    let before = rest.split_once("<!--StartFragment-->");
    if let Some((_, fragment)) = before {
        let end = fragment
            .split_once("<!--EndFragment-->")
            .map_or(fragment.len(), |v| v.0.len());
        rest = &rest[..rest.len() - fragment.len() + end];
    }
    let mut doc = Document::default();
    let mut stack = Vec::<(String, Frame)>::new();
    let mut frame = Frame::default();
    let mut space = false;
    let mut inside = before.is_none();
    while !rest.is_empty() && !doc.truncated {
        if rest.starts_with("<!--") {
            if rest.starts_with("<!--StartFragment-->") {
                inside = true;
            }
            let Some((_, after)) = rest.split_once("-->") else {
                break;
            };
            rest = after;
            continue;
        }
        if rest.starts_with('<')
            && rest
                .as_bytes()
                .get(1)
                .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?'))
        {
            let Some(stop) = rest.as_bytes().iter().take(32768).position(|&c| c == b'>') else {
                doc.truncated = true;
                break;
            };
            let tag = rest[1..stop].trim().to_ascii_lowercase();
            rest = &rest[stop + 1..];
            let close = tag.starts_with('/');
            let (name, attrs) = tag
                .trim_start_matches('/')
                .trim_end_matches('/')
                .split_once(char::is_whitespace)
                .unwrap_or((tag.trim_matches('/'), ""));
            let block = matches!(
                name,
                "p" | "div"
                    | "li"
                    | "tr"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "section"
                    | "ul"
                    | "ol"
                    | "pre"
                    | "blockquote"
                    | "hr"
            );
            if block && inside && !frame.hidden {
                doc.line(limit);
                space = false;
            }
            if close {
                if let Some(i) = stack.iter().rposition(|(n, _)| n == name) {
                    frame = stack[i].1;
                    stack.truncate(i);
                }
                if inside && matches!(name, "td" | "th") && !frame.hidden {
                    doc.push('\t', frame.style, limit);
                }
                continue;
            }
            if name == "br" && inside && !frame.hidden {
                doc.push('\n', frame.style, limit);
                space = false;
            }
            if tag.ends_with('/')
                || name.starts_with(['!', '?'])
                || matches!(
                    name,
                    "img"
                        | "br"
                        | "hr"
                        | "meta"
                        | "input"
                        | "link"
                        | "wbr"
                        | "base"
                        | "source"
                        | "col"
                )
            {
                continue;
            }
            if stack.len() >= 96 {
                doc.truncated = true;
                break;
            }
            stack.push((name.to_owned(), frame));
            frame = opened(frame, name, attrs);
            if name == "li" && inside && !frame.hidden {
                doc.push('•', frame.style, limit);
                space = true;
            }
            continue;
        }
        let mut c = rest.chars().next().unwrap();
        rest = &rest[c.len_utf8()..];
        if frame.hidden || !inside {
            continue;
        }
        if c == '&' {
            if let Some((n, value)) = rest
                .as_bytes()
                .iter()
                .take(12)
                .position(|&b| b == b';')
                .and_then(|n| Some((n, entity(&rest[..n])?)))
            {
                c = value;
                rest = &rest[n + 1..];
            }
        } else if c.is_ascii_whitespace() && !frame.preserve {
            space = true;
            continue;
        }
        if space && !doc.text.is_empty() && !doc.text.ends_with([' ', '\t', '\n']) {
            doc.push(' ', frame.style, limit);
        }
        space = false;
        if c != '\r' {
            doc.push(c, frame.style, limit);
        }
    }
    doc
}
