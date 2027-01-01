//! Pre-measure each visible paragraph with the same GDI faces as the painter.
//! Positions are device pixels relative to the text origin. No clipboard I/O.
use super::*;
use crate::clip::rich::{samples, Color, Decoration, Document, Style};
use space_platform::gdi::{Selection, WindowDc};

pub(super) struct Run {
    pub x: i32,
    pub text: Vec<u16>,
    pub width: i32,
    pub style: Style,
    pub sample: Option<Color>,
}
#[derive(Default)]
pub(super) struct Flow {
    pub lines: Vec<Vec<Run>>,
    pub more: bool,
    pub markdown: bool,
    /// (source row, first visual line). Wraps share a row. A Markdown
    /// fence or table separator can occupy no visual lines at all.
    pub paragraphs: Vec<(usize, usize)>,
    pub height: i32,
}
pub(super) struct Faces {
    normal: Object,
    strong: Object,
    italic: Object,
    both: Object,
    pub height: i32,
}
impl Faces {
    pub fn new(t: &Typography, s: f64) -> Self {
        let font = |bold| t.font(s, t.reading, bold, false);
        let italic = |bold| {
            let obj = font(bold);
            unsafe {
                let mut f: LOGFONTW = zeroed();
                if GetObjectW(
                    obj.raw(),
                    size_of::<LOGFONTW>() as i32,
                    (&mut f as *mut LOGFONTW).cast(),
                ) == 0
                {
                    return obj;
                }
                f.lfItalic = 1;
                Object::from_raw(CreateFontIndirectW(&f))
            }
        };
        Self {
            normal: font(false),
            strong: font(true),
            italic: italic(false),
            both: italic(true),
            height: t.reading + 8,
        }
    }
    pub fn font(&self, s: Style) -> isize {
        match (s.bold, s.italic) {
            (true, true) => &self.both,
            (false, true) => &self.italic,
            (true, false) => &self.strong,
            _ => &self.normal,
        }
        .raw()
    }
}
pub(super) struct Typesetter {
    dc: WindowDc,
    pub faces: Faces,
    max_width: i32,
    chip_width: i32,
    limit: usize,
}
impl Typesetter {
    pub fn new(s: &State, width: i32, limit: usize) -> Self {
        let dc = WindowDc::get(s.hwnd());
        let mut faces = Faces::new(&s.style, s.s);
        // The nominal font size excludes internal leading. Leave the whole
        // measured cell above an underline, including descending letters.
        for font in [&faces.normal, &faces.strong, &faces.italic, &faces.both] {
            unsafe {
                let _select = Selection::select(dc.raw(), font.raw());
                let mut m: TEXTMETRICW = zeroed();
                if GetTextMetricsW(dc.raw(), &mut m) != 0 {
                    faces.height = faces
                        .height
                        .max(((m.tmHeight + 3) as f64 / s.s).ceil() as i32 + 2);
                }
            }
        }
        Self {
            dc,
            chip_width: (faces.height as f64 * 1.55 * s.s).round() as i32,
            faces,
            max_width: ((width.max(24) as f64 * s.s).floor() as i32).max(1),
            limit: limit.max(1),
        }
    }
    pub fn layout(&self, plain: &str, styled: Option<&Document>, term: &str, link: bool) -> Flow {
        let rows = styled.map_or(&[][..], |d| d.source_lines.as_slice());
        let row = |i: usize| rows.get(i).copied().unwrap_or(i);
        let mut flow = Flow {
            markdown: !rows.is_empty(),
            paragraphs: vec![(row(0), 0)],
            height: self.faces.height,
            lines: vec![vec![]],
            more: styled.is_some_and(|d| d.truncated),
        };
        let s = styled.map_or(plain, |d| d.text.as_str());
        let spans = styled.map_or(&[][..], |d| d.spans.as_slice());
        let mut index = 0;
        let mut style = Style {
            link,
            ..Default::default()
        };
        // Do not decorate URL fragments or alter the original text for copy.
        let mut chips = samples(if link { "" } else { s }).peekable();
        let mut pos = 0;
        let mut x = 0;
        let needles = term
            .split_whitespace()
            .take(8)
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>();
        let lower = (!needles.is_empty()).then(|| s.to_ascii_lowercase());
        let mut marks = vec![];
        if let Some(lower) = lower {
            for word in needles {
                marks.extend(
                    lower
                        .match_indices(&word)
                        .take(1024)
                        .map(|(i, v)| (i, i + v.len())),
                );
            }
            marks.sort_unstable();
        }
        let mut mark = 0;
        let mut end_mark = 0;
        let mut changed = String::new();
        while pos < s.len() {
            while index < spans.len() && spans[index].0 <= pos {
                style = spans[index].1;
                index += 1;
            }
            let mut end = spans.get(index).map_or(s.len(), |v| v.0);
            while mark < marks.len() && marks[mark].0 <= pos {
                end_mark = end_mark.max(marks[mark].1);
                mark += 1;
            }
            if mark < marks.len() {
                end = end.min(marks[mark].0);
            }
            if let Some(&(at, color)) = chips.peek() {
                if at == pos {
                    chips.next();
                    if !style.link && !self.sample(color, &mut x, &mut flow) {
                        flow.more = true;
                        return flow;
                    }
                }
            }
            if let Some(&(at, _)) = chips.peek() {
                end = end.min(at);
            }
            let mut run = style;
            if pos < end_mark {
                end = end.min(end_mark);
                run.ink = Some(Color::solid(0x442600));
                run.fill = Some(Color::solid(0xffdc85));
            }
            let text = &s[pos..end];
            for piece in text.split_inclusive('\n') {
                let line = piece.trim_end_matches(['\n', '\r']);
                let clean = if line.contains('\t') {
                    changed.clear();
                    for ch in line.chars() {
                        if ch == '\t' {
                            changed.push_str("    ")
                        } else {
                            changed.push(ch)
                        }
                    }
                    changed.as_str()
                } else {
                    line
                };
                if !clean.is_empty() && !self.line(clean, run, &mut x, &mut flow) {
                    flow.more = true;
                    return flow;
                }
                pos += piece.len();
                if piece.ends_with('\n') && pos < s.len() {
                    x = 0;
                    if flow.lines.len() >= self.limit {
                        flow.more = true;
                        return flow;
                    }
                    flow.paragraphs
                        .push((row(flow.paragraphs.len()), flow.lines.len()));
                    flow.lines.push(vec![]);
                }
            }
        }
        flow
    }
    fn sample(&self, color: Color, x: &mut i32, flow: &mut Flow) -> bool {
        let width = self.chip_width.min(self.max_width / 3);
        if *x > 0 && *x + width * 3 > self.max_width {
            if flow.lines.len() >= self.limit {
                return false;
            }
            flow.lines.push(vec![]);
            *x = 0;
        }
        flow.lines.last_mut().unwrap().push(Run {
            x: *x,
            text: vec![],
            width,
            style: Style::default(),
            sample: Some(color),
        });
        *x += width;
        true
    }
    fn line(&self, text: &str, style: Style, x: &mut i32, flow: &mut Flow) -> bool {
        if style.decoration != Decoration::None {
            let width = match style.decoration {
                Decoration::Rule => self.max_width,
                _ => (self.chip_width * 3 / 5).min(self.max_width / 2),
            };
            // Keep the link mark and at least the first character together.
            if *x > 0 && *x + 2 * width > self.max_width {
                if flow.lines.len() >= self.limit {
                    return false;
                }
                flow.lines.push(vec![]);
                *x = 0;
            }
            flow.lines.last_mut().unwrap().push(Run {
                x: *x,
                text: vec![],
                width,
                style,
                sample: None,
            });
            *x += width;
            return true;
        }
        let dc = self.dc.raw();
        let _font = unsafe { Selection::select(dc, self.faces.font(style)) };
        let mut chars = text.encode_utf16().peekable();
        let mut buf = Vec::with_capacity(513);
        let mut widths = [0i32; 514];
        while chars.peek().is_some() {
            buf.clear();
            buf.extend(chars.by_ref().take(512));
            if buf.last().is_some_and(|c| (0xd800..0xdc00).contains(c)) {
                buf.extend(chars.next());
            }
            let mut tail = buf.as_slice();
            while !tail.is_empty() {
                let mut fit = 0;
                let mut size: SIZE = unsafe { zeroed() };
                let available = (self.max_width - *x).max(0);
                if unsafe {
                    GetTextExtentExPointW(
                        dc,
                        tail.as_ptr(),
                        tail.len() as i32,
                        available,
                        &mut fit,
                        widths.as_mut_ptr(),
                        &mut size,
                    )
                } == 0
                {
                    return false;
                }
                let mut n = (fit.max(0) as usize).min(tail.len());
                if n > 0 && n < tail.len() && (0xdc00..0xe000).contains(&tail[n]) {
                    n -= 1;
                }
                if n == 0 && *x == 0 {
                    n = if (0xd800..0xdc00).contains(&tail[0]) {
                        2
                    } else {
                        1
                    };
                }
                if n > 0 {
                    if n < tail.len() && tail[n] < 128 && (tail[n] as u8).is_ascii_alphabetic() {
                        if let Some(i) = tail[..n]
                            .iter()
                            .rposition(|c| *c == 32)
                            .filter(|i| *i > n * 2 / 3)
                        {
                            n = i + 1;
                        }
                    }
                    let width = widths[n - 1].max(0);
                    flow.lines.last_mut().unwrap().push(Run {
                        x: *x,
                        text: tail[..n].to_vec(),
                        width,
                        style,
                        sample: None,
                    });
                    *x += width;
                    tail = &tail[n..];
                }
                if !tail.is_empty() {
                    if flow.lines.len() >= self.limit {
                        return false;
                    }
                    flow.lines.push(vec![]);
                    *x = 0;
                }
            }
        }
        true
    }
}
