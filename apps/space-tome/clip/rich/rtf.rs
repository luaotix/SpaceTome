use super::{Document, Style};
use windows_sys::Win32::Globalization::MultiByteToWideChar;

#[derive(Clone, Copy, Default)]
struct Group {
    style: Style,
    hidden: bool,
    colors: bool,
    skip: usize,
    page: u32,
}
fn flush(raw: &mut Vec<u8>, g: Group, doc: &mut Document, limit: usize) {
    if !raw.is_empty() && !g.hidden {
        if raw.is_ascii() {
            for &c in raw.iter() {
                doc.push(c as char, g.style, limit);
            }
        } else {
            let mut chars = vec![0u16; raw.len()];
            // One UTF-16 unit per input byte is sufficient for these Windows code pages.
            let n = unsafe {
                MultiByteToWideChar(
                    g.page,
                    0,
                    raw.as_ptr(),
                    raw.len() as i32,
                    chars.as_mut_ptr(),
                    chars.len() as i32,
                )
            };
            for c in char::decode_utf16(chars[..n.max(0) as usize].iter().copied()) {
                doc.push(c.unwrap_or('�'), g.style, limit);
            }
        }
    }
    raw.clear();
}
pub(super) fn parse(bytes: &[u8], limit: usize) -> Document {
    let mut stack = vec![];
    let mut doc = Document::default();
    let mut g = Group {
        page: 1252,
        skip: 1,
        ..Default::default()
    };
    let mut palette = vec![];
    let mut color = None;
    let mut skip = 0;
    let mut hi = None;
    let mut raw = Vec::new();
    let mut i = 0;
    while i < bytes.len() && !doc.truncated {
        let b = bytes[i];
        i += 1;
        match b {
            b'{' => {
                flush(&mut raw, g, &mut doc, limit);
                if stack.len() >= 96 {
                    doc.truncated = true;
                    break;
                }
                stack.push(g);
                skip = 0;
            }
            b'}' => {
                flush(&mut raw, g, &mut doc, limit);
                let Some(p) = stack.pop() else { break };
                g = p;
                skip = 0;
            }
            b'\\' => {
                let Some(&next) = bytes.get(i) else { break };
                if next == b'\'' {
                    let Some(pair) = bytes.get(i + 1..i + 3) else {
                        break;
                    };
                    if skip > 0 {
                        skip -= 1;
                    } else if !g.hidden {
                        if let Some(c) = std::str::from_utf8(pair)
                            .ok()
                            .and_then(|s| u8::from_str_radix(s, 16).ok())
                        {
                            raw.push(c);
                        }
                    }
                    i += 3;
                    continue;
                }
                flush(&mut raw, g, &mut doc, limit);
                if !next.is_ascii_alphabetic() {
                    i += 1;
                    if next == b'*' {
                        g.hidden = true;
                    } else if skip > 0 {
                        skip -= 1;
                    } else if !g.hidden && matches!(next, b'\\' | b'{' | b'}' | b'~') {
                        doc.push(
                            if next == b'~' { ' ' } else { next as char },
                            g.style,
                            limit,
                        );
                    }
                    continue;
                }
                let a = i;
                while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1;
                }
                let word = &bytes[a..i];
                let a = i;
                if bytes.get(i) == Some(&b'-') {
                    i += 1;
                }
                while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                let arg = std::str::from_utf8(&bytes[a..i])
                    .ok()
                    .and_then(|s| s.parse::<i32>().ok())
                    .unwrap_or(1);
                if bytes.get(i) == Some(&b' ') {
                    i += 1;
                }
                match word {
                    b"fonttbl" | b"stylesheet" | b"info" | b"pict" | b"object" | b"fldinst"
                    | b"header" | b"footer" | b"listtable" | b"filetbl" | b"datastore"
                    | b"themedata" | b"xmlnstbl" => g.hidden = true,
                    b"bin" => i = i.saturating_add(arg.max(0) as usize),
                    b"colortbl" => {
                        g.colors = true;
                        g.hidden = true;
                    }
                    b"red" | b"green" | b"blue" if g.colors => {
                        let pos = match word {
                            b"red" => 16,
                            b"green" => 8,
                            _ => 0,
                        };
                        *color.get_or_insert(0u32) |= (arg.clamp(0, 255) as u32) << pos;
                    }
                    _ if g.hidden => {}
                    b"ansicpg"
                        if matches!(arg, 874 | 932 | 936 | 949 | 950 | 1250..=1258 | 65001) =>
                    {
                        g.page = arg as u32
                    }
                    b"b" => g.style.bold = arg != 0,
                    b"i" => g.style.italic = arg != 0,
                    b"ul" => g.style.underline = arg != 0,
                    b"ulnone" => g.style.underline = false,
                    b"plain" => g.style = Style::default(),
                    b"cf" => {
                        g.style.ink = palette
                            .get(arg as usize)
                            .copied()
                            .flatten()
                            .map(super::Color::solid)
                    }
                    b"highlight" | b"cb" => {
                        g.style.fill = palette
                            .get(arg as usize)
                            .copied()
                            .flatten()
                            .map(super::Color::solid)
                    }
                    b"line" | b"par" | b"row" => doc.push('\n', g.style, limit),
                    b"tab" | b"cell" => doc.push('\t', g.style, limit),
                    b"uc" => g.skip = arg.clamp(0, 16) as usize,
                    b"u" => {
                        skip = g.skip;
                        let unit = arg as u16;
                        if (0xd800..=0xdbff).contains(&unit) {
                            hi = Some(unit);
                        } else {
                            for c in char::decode_utf16(hi.take().into_iter().chain([unit])) {
                                doc.push(c.unwrap_or('�'), g.style, limit);
                            }
                        }
                    }
                    _ => {}
                }
            }
            b';' if g.colors && palette.len() < 4096 => palette.push(color.take()),
            b'\r' | b'\n' | 0 => {}
            _ if skip > 0 => skip -= 1,
            _ if !g.hidden => {
                raw.push(b);
                if raw.len() > limit.saturating_mul(2) {
                    doc.truncated = true;
                }
            }
            _ => {}
        }
    }
    flush(&mut raw, g, &mut doc, limit);
    doc
}
