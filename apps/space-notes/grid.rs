//! Tables are a view over unchanged RichEdit source. Coordinates and click
//! offsets are UTF-16; hidden ranges never include the paragraph separator.
use super::*;
use space_platform::clipboard::Opened;
use std::{collections::HashMap, rc::Rc};
use windows_sys::Win32::System::DataExchange::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug)]
struct Cell {
    at: i32,
    value: String,
}
#[derive(Debug)]
struct Source {
    start: i32,
    end: i32,
    cells: Vec<Cell>,
    pipes: Vec<usize>,
}
#[derive(Debug)]
struct Table {
    columns: Vec<Align>,
    lines: Vec<Source>,
}

#[derive(Default, Debug)]
pub struct Tables {
    blocks: Vec<Table>,
    measured: RefCell<Option<(Key, Pages)>>,
}
#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub start: i32,
    pub end: i32,
    pub twips: i32,
    pub header: bool,
    pub last: bool,
}
pub struct SourceRow<'a> {
    pub start: i32,
    pub end: i32,
    pub header: bool,
    pub last: bool,
    pub separator: bool,
    pub pipes: &'a [usize],
}

fn run(bytes: &[u8], i: usize) -> usize {
    bytes[i..].iter().take_while(|&&b| b == bytes[i]).count()
}
fn code_end(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    let n = run(bytes, start);
    let mut j = start + n;
    while j < bytes.len() {
        if bytes[j] != b'`' {
            j += 1;
            continue;
        }
        let len = run(bytes, j);
        if len == n {
            return Some((j, n));
        }
        j += len;
    }
    None
}

// Accept optional outer delimiters and escaped pipes. A literal pipe inside
// matched backticks is not a column boundary, even for multi-backtick spans.
fn split(line: &str, start: i32) -> Option<Source> {
    if !line.contains('|') {
        return None;
    }
    let bytes = line.as_bytes();
    let mut pipes = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'`' => i = code_end(bytes, i).map_or_else(|| i + run(bytes, i), |(j, n)| j + n),
            b'|' => {
                pipes.push(i);
                if pipes.len() > 129 {
                    return None;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    let first = *pipes.first()?;
    let last = *pipes.last()?;
    let mut pos = if line[..first].trim().is_empty() {
        first + 1
    } else {
        0
    };
    let end = if last >= pos && line[last + 1..].trim().is_empty() {
        last
    } else {
        line.len()
    };
    if pos == end && first == last {
        return None;
    }
    let mut cells = Vec::new();
    let mut index = start + line[..pos].encode_utf16().count() as i32;
    for &p in pipes.iter().chain(std::iter::once(&end)) {
        if p < pos || p > end {
            continue;
        }
        let raw = &line[pos..p];
        let lead = raw.len() - raw.trim_start().len();
        let at = index + raw[..lead].encode_utf16().count() as i32;
        cells.push(Cell {
            at,
            value: raw.trim().replace("\\|", "|"),
        });
        index += raw.encode_utf16().count() as i32 + 1;
        pos = p + 1;
    }
    if cells.is_empty() {
        return None;
    }
    let mut before = 0;
    let mut units = 0;
    for pipe in &mut pipes {
        units += line[before..*pipe].encode_utf16().count();
        before = *pipe;
        *pipe = units;
    }
    Some(Source {
        start,
        end: start + line.encode_utf16().count() as i32,
        cells,
        pipes,
    })
}

fn alignment(cell: &Cell) -> Option<Align> {
    let value = &cell.value;
    let mid = value.strip_prefix(':').unwrap_or(value);
    let mid = mid.strip_suffix(':').unwrap_or(mid);
    if mid.is_empty() || !mid.bytes().all(|b| b == b'-') {
        return None;
    }
    Some(if value.ends_with(':') {
        if value.starts_with(':') {
            Align::Center
        } else {
            Align::Right
        }
    } else {
        Align::Left
    })
}

impl Tables {
    pub fn parse(source: &str) -> Self {
        let mut blocks = Vec::new();
        if !source.contains('|') {
            return Self::default();
        }
        let mut lines = Vec::new();
        let mut offset = 0;
        let mut fence = None;
        for line in source.split('\n') {
            let raw = line.trim_start();
            let bytes = raw.as_bytes();
            let delim = matches!(bytes.first(), Some(b'`' | b'~')) && run(bytes, 0) >= 3;
            let row = if let Some((marker, count)) = fence {
                if delim
                    && bytes[0] == marker
                    && run(bytes, 0) >= count
                    && raw[run(bytes, 0)..].trim().is_empty()
                {
                    fence = None
                }
                None
            } else if delim {
                fence = Some((bytes[0], run(bytes, 0)));
                None
            } else {
                split(line, offset)
            };
            offset += line.encode_utf16().count() as i32 + 1;
            lines.push(row);
        }
        let mut i = 0;
        while i + 1 < lines.len() {
            let (Some(header), Some(sep)) = (&lines[i], &lines[i + 1]) else {
                i += 1;
                continue;
            };
            let n = header.cells.len();
            if n != sep.cells.len() {
                i += 1;
                continue;
            }
            let Some(columns) = sep.cells.iter().map(alignment).collect::<Option<Vec<_>>>() else {
                i += 1;
                continue;
            };
            let mut rows = vec![lines[i].take().unwrap(), lines[i + 1].take().unwrap()];
            i += 2;
            while i < lines.len() && lines[i].as_ref().is_some_and(|r| r.cells.len() <= n) {
                rows.push(lines[i].take().unwrap());
                i += 1;
            }
            blocks.push(Table {
                columns,
                lines: rows,
            });
        }
        Self {
            blocks,
            ..Self::default()
        }
    }
    /// Replace complete table runs only. Per-row pipe indices are relative to
    /// their line. Cell positions, painted hit targets and row ranges are absolute.
    pub fn splice(&mut self, left: i32, right: i32, delta: i32, mut patch: Self) {
        fn shift(blocks: &mut [Table], d: i32) {
            for table in blocks {
                for line in &mut table.lines {
                    line.start += d;
                    line.end += d;
                    for cell in &mut line.cells {
                        cell.at += d;
                    }
                }
            }
        }
        let first = self
            .blocks
            .partition_point(|t| t.lines.last().unwrap().end < left);
        let after = self.blocks.partition_point(|t| t.lines[0].start < right);
        if delta != 0 {
            shift(&mut self.blocks[after..], delta);
        }
        if first != after || !patch.blocks.is_empty() {
            shift(&mut patch.blocks, left);
            self.blocks.splice(first..after, patch.blocks);
            *self.measured.get_mut() = None;
        } else if delta != 0 && after < self.blocks.len() {
            if let Some((_, pages)) = self.measured.get_mut() {
                // The paint snapshot can outlive this edit. Share all glyph
                // runs and widths until the next layout pass replaces it.
                for table in Rc::make_mut(pages) {
                    if table.rows[0].range.start < right {
                        continue;
                    }
                    for row in &mut table.rows {
                        row.range.start += delta;
                        row.range.end += delta;
                        for cell in &mut row.cells {
                            cell.offset += delta;
                        }
                    }
                }
            }
        }
    }
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
    pub fn expand(&self, mut from: i32, mut to: i32) -> (i32, i32) {
        for table in &self.blocks {
            let start = table.lines[0].start;
            let end = table.lines.last().unwrap().end;
            if end < from || (to >= 0 && start >= to) {
                continue;
            }
            from = from.min(start);
            if to >= 0 {
                to = to.max(end);
            }
        }
        (from, to)
    }
    pub fn markers(&self, start: i32, hidden: &mut [bool]) {
        let Some(table) = self.blocks.get(
            self.blocks
                .partition_point(|t| t.lines.last().unwrap().end < start),
        ) else {
            return;
        };
        let Ok(i) = table.lines.binary_search_by_key(&start, |r| r.start) else {
            return;
        };
        if i == 1 {
            hidden.fill(true);
            return;
        }
        for &pipe in &table.lines[i].pipes {
            if let Some(bit) = hidden.get_mut(pipe) {
                *bit = true
            }
        }
    }
}

// Read CF_HTML as inert UTF-8. A malformed fragment, merged cell, unexpected
// content or an unrecognised entity always falls back to the Unicode text.
fn entities(mut raw: &str) -> Option<String> {
    let mut out = String::new();
    while let Some((head, rest)) = raw.split_once('&') {
        out.push_str(head);
        let (name, tail) = rest.split_once(';')?;
        let ch = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "nbsp" => ' ',
            "quot" => '"',
            "apos" => '\'',
            s if s.starts_with("#x") || s.starts_with("#X") => {
                char::from_u32(u32::from_str_radix(&s[2..], 16).ok()?)?
            }
            s if s.starts_with('#') => char::from_u32(s[1..].parse().ok()?)?,
            _ => return None,
        };
        if ch == '\0' {
            return None;
        }
        out.push(ch);
        raw = tail;
    }
    out.push_str(raw);
    Some(out)
}
fn same_text(a: &str, b: &str) -> bool {
    a.chars()
        .filter(|c| !c.is_whitespace())
        .eq(b.chars().filter(|c| !c.is_whitespace()))
}
fn markdown(rows: &[Vec<String>]) -> Option<String> {
    let count = rows.first()?.len();
    if count == 0 || rows.len() < 2 || count > 128 || rows.iter().any(|r| r.len() != count) {
        return None;
    }
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        if i == 1 {
            out.push('|');
            out.push_str(&" --- |".repeat(count));
            out.push('\n');
        }
        out.push('|');
        for cell in row {
            out.push(' ');
            out.push_str(&cell.trim().replace('\\', "\\\\").replace('|', "\\|"));
            out.push_str(" |");
        }
        out.push('\n');
    }
    out.pop();
    Some(out)
}
fn recover(plain: &str, html: &str) -> Option<String> {
    if plain.is_empty() || plain.contains('|') && !Tables::parse(plain).is_empty() {
        return None;
    }
    let start = "<!--startfragment-->";
    let lower = html.to_ascii_lowercase();
    let pos = lower
        .find(start)
        .map(|i| i + start.len())
        .or_else(|| lower.find('<'))?;
    let end = lower.find("<!--endfragment-->").unwrap_or(html.len());
    let mut html = html.get(pos..end)?;
    let mut out = String::new();
    let mut rows = Vec::new();
    let mut row: Option<Vec<String>> = None;
    let mut cell: Option<String> = None;
    let mut outside = false;
    let mut valid_table = true;
    let mut tables = 0;
    while !html.is_empty() {
        if html.starts_with("<!--") {
            html = html.split_once("-->")?.1;
            continue;
        }
        if !html.starts_with('<') {
            let n = html.find('<').unwrap_or(html.len());
            let text = entities(&html[..n])?.replace(['\n', '\r', '\t'], " ");
            html = &html[n..];
            if let Some(c) = &mut cell {
                c.push_str(&text)
            } else if !text.trim().is_empty() {
                outside = true
            }
            out.push_str(&text);
            continue;
        }
        let (tag, rest) = html[1..].split_once('>')?;
        html = rest;
        let tag = tag.trim().to_ascii_lowercase();
        let closing = tag.starts_with('/');
        let name = tag.trim_matches('/').split_ascii_whitespace().next()?;
        match name {
            "script" | "style" | "noscript" | "template" if !closing => {
                let key = format!("</{name}>");
                let n = html.to_ascii_lowercase().find(&key)?;
                html = &html[n + key.len()..];
            }
            "table" if !closing => {
                tables += 1;
            }
            "tr" if !closing => {
                if row.is_some() {
                    return None;
                }
                row = Some(Vec::new());
            }
            "tr" => {
                rows.push(row.take()?);
                out.push_str("\n\n");
            }
            "th" | "td" if !closing => {
                if cell.is_some() || tag.contains("rowspan") || tag.contains("colspan") {
                    return None;
                }
                cell = Some(String::new());
            }
            "th" | "td" => row.as_mut()?.push(cell.take()?),
            "br" => {
                out.push('\n');
                if cell.is_some() {
                    valid_table = false
                }
            }
            "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "pre"
            | "section" | "article" => {
                while out.ends_with([' ', '\t', '\n']) {
                    out.pop();
                }
                if !out.is_empty() {
                    out.push_str("\n\n")
                }
            }
            _ => {}
        }
    }
    if !same_text(&out, plain) {
        return None;
    }
    if !rows.is_empty() {
        if valid_table && tables <= 1 && !outside && row.is_none() && cell.is_none() {
            return markdown(&rows);
        }
        return None;
    }
    if plain.contains(['\n', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let text = out
        .trim()
        .split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n");
    (text.contains('\n') && same_text(&text, plain)).then_some(text)
}

unsafe fn read_clipboard(h: HWND) -> Option<String> {
    const LIMIT: usize = 32 * 1024 * 1024;
    let reader = Opened::new(h)?;
    let plain = reader
        .unicode(LIMIT, false)?
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let fmt = RegisterClipboardFormatW(wide("HTML Format").as_ptr());
    let html = if fmt != 0 && IsClipboardFormatAvailable(fmt) != 0 {
        reader.bytes(fmt as u16, LIMIT).and_then(|mut bytes| {
            if let Some(end) = bytes.iter().position(|&b| b == 0) {
                bytes.truncate(end);
            }
            String::from_utf8(bytes).ok()
        })
    } else {
        None
    };
    drop(reader);
    Some(
        html.and_then(|data| recover(&plain, &data))
            .unwrap_or(plain),
    )
}
pub unsafe fn paste(h: HWND) -> bool {
    if GetWindowLongW(h, GWL_STYLE) & ES_READONLY != 0 {
        return true;
    }
    let (a, b) = edit::range(h);
    let Some(value) = read_clipboard(h) else {
        return false;
    };
    if !value.is_empty() && edit::range(h) == (a, b) {
        edit::replace(h, a, b, &value);
    }
    true
}

// Text layout and painting use the same fonts and glyph advances. Compression
// is proportional to each column's preferred size above a readable minimum.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Key {
    width: i32,
    pt: i32,
    dpi: i32,
    paper: u32,
}
impl Key {
    fn px(self, n: i32) -> i32 {
        (n as f64 * self.dpi as f64 / 96.).round_ties_even() as i32
    }
    fn pad(self) -> i32 {
        self.px(10)
    }
    fn gap(self) -> i32 {
        self.px(3)
    }
}
fn compress(widths: &mut [i32], minimum: i32, limit: i32) {
    let mut budget = limit - minimum * widths.len() as i32;
    let mut total: i64 = widths.iter().map(|&w| i64::from(w - minimum)).sum();
    if total <= i64::from(budget) {
        return;
    }
    for width in widths {
        let spare = i64::from(*width - minimum);
        let allocated = if total > 0 {
            (spare * i64::from(budget) / total) as i32
        } else {
            0
        };
        *width = minimum + allocated;
        budget -= allocated;
        total -= spare;
    }
}
const REGULAR: usize = 0;
const BOLD: usize = 1;
const CODE: usize = 2;
struct Fonts {
    handles: [space_platform::gdi::Object; 3],
    prev: HGDIOBJ,
    dc: HDC,
    height: i32,
}
impl Fonts {
    unsafe fn load(dc: HDC, key: Key) -> Option<Self> {
        let mut handles = std::array::from_fn(|_| space_platform::gdi::Object::default());
        let prev = GetCurrentObject(dc, OBJ_FONT as u32);
        let mut height = 0;
        for (style, slot) in handles.iter_mut().enumerate() {
            let code = style == CODE;
            let px = (key.pt * key.dpi + 36) / 72;
            *slot = space_platform::gdi::Object::from_raw(CreateFontW(
                if code {
                    -((key.pt as f32 * 0.92 * key.dpi as f32 / 72.).round() as i32)
                } else {
                    -px
                },
                0,
                0,
                0,
                if style == BOLD { 700 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                wide(if code { "Consolas" } else { "Microsoft YaHei" }).as_ptr(),
            ));
            if slot.raw() != 0 {
                SelectObject(dc, slot.raw());
                let mut tm: TEXTMETRICW = zeroed();
                if GetTextMetricsW(dc, &mut tm) != 0 {
                    if style == REGULAR {
                        height = tm.tmHeight;
                    }
                }
            }
        }
        let result = Self {
            handles,
            prev,
            dc,
            height,
        };
        (height > 0 && result.handles.iter().all(|font| font.raw() != 0)).then_some(result)
    }
    unsafe fn set(&self, style: usize) {
        SelectObject(self.dc, self.handles[style].raw());
    }
    unsafe fn measure(&self, style: usize, text: &[u16]) -> i32 {
        self.set(style);
        let mut size: SIZE = zeroed();
        GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32, &mut size);
        size.cx.max(0)
    }
}
impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.prev);
        }
    }
}

#[derive(Debug)]
struct Part {
    style: usize,
    text: Vec<u16>,
    width: i32,
}
#[derive(Default, Debug)]
struct Line {
    parts: Vec<Part>,
    width: i32,
}
#[derive(Debug, Clone)]
struct PaintedCell {
    offset: i32,
    alignment: Align,
    lines: Rc<[Line]>,
}
#[derive(Debug, Clone)]
struct PaintedRow {
    range: Row,
    height: i32,
    cells: Vec<PaintedCell>,
}
#[derive(Debug, Clone)]
struct Painted {
    widths: Vec<i32>,
    rows: Vec<PaintedRow>,
}
type Pages = Rc<Vec<Painted>>;
fn spans(value: &str, header: bool) -> Vec<(usize, Vec<u16>)> {
    let mut runs = Vec::new();
    let mut begin = 0;
    let bytes = value.as_bytes();
    let mut i = 0;
    let regular = if header { BOLD } else { REGULAR };
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        let matched = match bytes[i] {
            b'`' => code_end(bytes, i).map(|(end, n)| (CODE, end, n)),
            b'*' if bytes[i..].starts_with(b"**") => {
                value[i + 2..].find("**").map(|n| (BOLD, i + 2 + n, 2))
            }
            _ => None,
        };
        if let Some((style, end, width)) = matched.filter(|(_, end, width)| *end > i + *width) {
            if i > begin {
                runs.push((regular, value[begin..i].encode_utf16().collect()))
            }
            runs.push((style, value[i + width..end].encode_utf16().collect()));
            i = end + width;
            begin = i;
        } else {
            i += 1
        }
    }
    if begin < value.len() {
        runs.push((regular, value[begin..].encode_utf16().collect()))
    }
    runs
}
unsafe fn wrap(
    fonts: &Fonts,
    runs: Vec<(usize, Vec<u16>)>,
    width: i32,
    key: Key,
) -> Option<Vec<Line>> {
    let mut out = vec![Line::default()];
    for (style, value) in runs {
        let extra = if style == CODE { key.gap() * 2 } else { 0 };
        let mut remaining = value.as_slice();
        fonts.set(style);
        while !remaining.is_empty() {
            let line = out.last_mut().unwrap();
            let available = width - line.width - extra;
            let mut fit = 0;
            let mut size: SIZE = zeroed();
            // Limit each measurement to a line-sized prefix to avoid repeatedly
            // scanning the entire remainder of a long cell.
            let n = remaining.len().min(1024);
            if available > 0
                && GetTextExtentExPointW(
                    fonts.dc,
                    remaining.as_ptr(),
                    n as i32,
                    available,
                    &mut fit,
                    std::ptr::null_mut(),
                    &mut size,
                ) == 0
            {
                return None;
            }
            let mut count = fit.max(0) as usize;
            if count < remaining.len()
                && count > 0
                && (0xd800..0xdc00).contains(&remaining[count - 1])
            {
                count -= 1;
            }
            if count == 0 {
                if line.parts.is_empty() {
                    return None;
                }
                out.push(Line::default());
                continue;
            }
            if count < remaining.len() && word(remaining[count]) && word(remaining[count - 1]) {
                if let Some(boundary) = remaining[..count].iter().rposition(|&c| !word(c)) {
                    count = boundary + 1;
                }
            }
            let text = remaining[..count].to_vec();
            let part_width = fonts.measure(style, &text) + extra;
            line.parts.push(Part {
                style,
                text,
                width: part_width,
            });
            line.width += part_width;
            remaining = &remaining[count..];
            if !remaining.is_empty() {
                out.push(Line::default())
            }
            if out.len() > 300 {
                return None;
            }
        }
    }
    Some(out)
}
fn word(unit: u16) -> bool {
    unit <= 127 && (unit as u8).is_ascii_alphanumeric()
}

impl Table {
    unsafe fn measure(&self, fonts: &Fonts, key: Key) -> Option<Painted> {
        let minimum = key.px(48);
        let limit = key.width - key.px(6);
        let cols = self.columns.len();
        if cols as i32 * minimum > limit {
            return None;
        }
        let mut widths = vec![minimum; cols];
        let mut parts = Vec::new();
        for (i, row) in self.lines.iter().enumerate() {
            let mut cells = Vec::new();
            if i != 1 {
                for (column, cell) in row.cells.iter().enumerate() {
                    let runs = spans(&cell.value, i == 0);
                    let mut width = 2 * key.pad();
                    for (style, text) in &runs {
                        let pad = if *style == CODE { 2 * key.gap() } else { 0 };
                        width = width.saturating_add(fonts.measure(*style, text) + pad);
                    }
                    widths[column] = widths[column].max(width);
                    cells.push(runs);
                }
            }
            parts.push(cells)
        }
        compress(&mut widths, minimum, limit);
        let mut rows = Vec::new();
        for (index, (row, cells)) in self.lines.iter().zip(parts).enumerate() {
            let mut height = key.px(2);
            let mut painted = Vec::new();
            for (c, runs) in cells.into_iter().enumerate() {
                let lines = wrap(fonts, runs, widths[c] - 2 * key.pad(), key)?;
                let n = lines.len() as i32;
                height = height.max(n * fonts.height + (n - 1) * key.gap() + 2 * key.px(6));
                painted.push(PaintedCell {
                    offset: row.cells[c].at,
                    alignment: self.columns[c],
                    lines: lines.into(),
                })
            }
            if index != 1 && painted.is_empty() {
                return None;
            }
            let twips = (height * 1440 + key.dpi - 1) / key.dpi;
            if twips > 31000 {
                return None;
            }
            rows.push(PaintedRow {
                range: Row {
                    start: row.start,
                    end: row.end,
                    twips,
                    header: index == 0,
                    last: index + 1 == self.lines.len(),
                },
                height,
                cells: painted,
            });
        }
        Some(Painted { widths, rows })
    }
}
#[derive(Debug)]
struct View {
    key: Key,
    pages: Pages,
    marks: Vec<i32>,
    a: i32,
    b: i32,
}
impl View {
    fn visible(&self) -> impl Iterator<Item = &Painted> {
        self.pages
            .iter()
            .filter(|t| self.a > t.rows.last().unwrap().range.end || self.b < t.rows[0].range.start)
    }
}
thread_local! {
    static VIEWS:RefCell<HashMap<HWND,Rc<View>>>=RefCell::new(HashMap::new());
}
pub fn forget(h: HWND) {
    VIEWS.with(|views| {
        views.borrow_mut().remove(&h);
    });
}
fn view(h: HWND) -> Option<Rc<View>> {
    VIEWS.with(|views| views.borrow().get(&h).cloned())
}
impl Tables {
    pub fn spacing(&self, start: i32, gap: i32) -> Option<(i32, i32)> {
        let i = self
            .blocks
            .partition_point(|t| t.lines.last().unwrap().end < start);
        let lines = &self.blocks.get(i)?.lines;
        let row = lines.binary_search_by_key(&start, |r| r.start).ok()?;
        let before = if row == 0 && start > 0 { gap * 4 } else { 0 };
        let after = if row + 1 == lines.len() { gap * 8 } else { 60 };
        Some((before, after))
    }
    // Layout leaves a table in source mode when a selection intersects it
    // or its columns cannot fit. Use exactly the same decision when styling.
    pub fn editing_rows(&self, h: HWND, from: i32, to: i32) -> impl Iterator<Item = SourceRow<'_>> {
        let first = self
            .blocks
            .partition_point(|t| t.lines.last().unwrap().end < from);
        self.blocks[first..]
            .iter()
            .take_while(move |t| to < 0 || t.lines[0].start < to)
            .filter(move |t| height(h, t.lines[0].start).is_none())
            .flat_map(|t| {
                t.lines.iter().enumerate().map(move |(i, r)| SourceRow {
                    start: r.start,
                    end: r.end,
                    header: i == 0,
                    last: i + 1 == t.lines.len(),
                    separator: i == 1,
                    pipes: &r.pipes,
                })
            })
    }
    pub unsafe fn layout(
        &self,
        h: HWND,
        p: &Prefs,
        lines: &[i32],
        a: i32,
        b: i32,
        from: i32,
        to: i32,
    ) -> Vec<Row> {
        if self.is_empty() {
            forget(h);
            return Vec::new();
        }
        let key = Key {
            width: client(h).right,
            pt: p.size,
            dpi: GetDpiForWindow(h).max(96) as i32,
            paper: skin::paper(p.paper),
        };
        let mut measured = self.measured.borrow_mut();
        if measured.as_ref().map(|v| v.0) != Some(key) {
            let window_dc = space_platform::gdi::WindowDc::get(h);
            let dc = window_dc.raw();
            if dc == 0 {
                forget(h);
                return Vec::new();
            }
            let Some(fonts) = Fonts::load(dc, key) else {
                forget(h);
                return Vec::new();
            };
            let pages = self
                .blocks
                .iter()
                .filter_map(|t| t.measure(&fonts, key))
                .collect::<Vec<_>>();
            drop(fonts);
            *measured = Some((key, Rc::new(pages)));
        }
        let pages = measured.as_ref().unwrap().1.clone();
        let mut marks = p
            .marks
            .iter()
            .filter_map(|&i| lines.get(i).copied())
            .collect::<Vec<_>>();
        marks.sort_unstable();
        let next = Rc::new(View {
            key,
            pages,
            a,
            b,
            marks,
        });
        let rows = next
            .visible()
            .flat_map(|t| &t.rows)
            .map(|r| r.range)
            .filter(|r| r.end >= from && (to < 0 || r.start < to))
            .collect();
        VIEWS.with(|views| {
            views.borrow_mut().insert(h, next);
        });
        rows
    }
}

pub(super) fn height(h: HWND, at: i32) -> Option<i32> {
    let current = view(h)?;
    let i = current
        .pages
        .partition_point(|t| t.rows.last().unwrap().range.end < at);
    let page = current.pages.get(i)?;
    if current.a <= page.rows.last()?.range.end && current.b >= page.rows.first()?.range.start {
        return None;
    }
    let row = page
        .rows
        .binary_search_by_key(&at, |r| r.range.start)
        .ok()?;
    Some(page.rows[row].height)
}
unsafe fn block(dc: HDC, x: i32, y: i32, right: i32, bottom: i32, color: u32) {
    let brush = GetStockObject(DC_BRUSH);
    SetDCBrushColor(dc, rgb(color));
    FillRect(
        dc,
        &RECT {
            left: x,
            top: y,
            right,
            bottom,
        },
        brush,
    );
}
impl Painted {
    unsafe fn visit(
        &self,
        h: HWND,
        key: Key,
        mut draw: impl FnMut(&PaintedRow, usize, i32, i32, i32),
    ) {
        let bottom = client(h).bottom;
        let left = key.px(2);
        let mut start = 0;
        if self.rows.len() > 40 {
            let top = POINT { x: 0, y: 0 };
            let at = SendMessageW(h, 0x427, 0, &top as *const _ as isize) as i32;
            start = self
                .rows
                .partition_point(|r| r.range.end < at)
                .saturating_sub(1);
        }
        for (i, row) in self.rows.iter().enumerate().skip(start) {
            let y = edit::point(h, row.range.start).y;
            if y >= bottom {
                break;
            }
            if y + row.height < 0 {
                continue;
            }
            let next = self
                .rows
                .get(i + 1)
                .map(|r| edit::point(h, r.range.start).y)
                .unwrap_or(y + row.height);
            let end = if next > y { next } else { y + row.height };
            draw(row, i, left, y, end);
        }
    }
    unsafe fn draw(
        &self,
        h: HWND,
        fonts: &Fonts,
        key: Key,
        marks: &[i32],
        band: Option<canvas::Band>,
    ) {
        let dc = fonts.dc;
        let total = self.widths.iter().sum::<i32>();
        let grid = canvas::blend(key.paper, skin::page_color(0x4c566a), 0.16);
        let border = canvas::blend(key.paper, skin::page_color(0x4c566a), 0.28);
        let accent = canvas::blend(key.paper, skin::page().blue, 0.36);
        let left = key.px(2);
        let top = edit::point(h, self.rows[0].range.start).y;
        let last = self.rows.last().unwrap();
        let bottom = edit::point(h, last.range.start).y + last.height;
        if bottom < 0 || top >= client(h).bottom {
            return;
        }
        let state = SaveDC(dc);
        let radius = key.px(4);
        let clip = space_platform::gdi::Object::from_raw(CreateRoundRectRgn(
            left,
            top,
            left + total + 1,
            bottom + 1,
            2 * radius,
            2 * radius,
        ));
        if clip.raw() != 0 {
            ExtSelectClipRgn(dc, clip.raw(), RGN_AND);
        }
        self.visit(h, key, |row, i, left, y, end| {
            let right = left + total;
            if i == 1 {
                block(dc, left, y, right, end, accent);
                return;
            }
            let marked = marks.binary_search(&row.range.start).is_ok();
            let fill = if marked {
                skin::mark()
            } else if i == 0 {
                canvas::blend(key.paper, skin::page().blue, 0.14)
            } else if i % 2 == 1 {
                canvas::blend(key.paper, skin::page_color(0x4c566a), 0.055)
            } else if key.paper == PAPERS[4].1 {
                key.paper
            } else {
                canvas::blend(
                    key.paper,
                    skin::reading().map_or(0xffffff, |p| p.card),
                    0.28,
                )
            };
            block(dc, left, y, right, end, fill);
            if i > 2 {
                block(dc, left, y, right, y + 1, grid);
            }
            let mut x = left;
            for (column, &width) in self.widths.iter().enumerate() {
                if column > 0 {
                    block(dc, x, y, x + 1, end, grid);
                }
                if let Some(cell) = row.cells.get(column) {
                    let clip = SaveDC(dc);
                    IntersectClipRect(dc, x + 1, y + 1, x + width - 1, end - 1);
                    let n = cell.lines.len() as i32;
                    let mut top = y + (end - y - n * fonts.height - (n - 1) * key.gap()) / 2;
                    for line in cell.lines.iter() {
                        let mut cursor = x + match cell.alignment {
                            Align::Left => key.pad(),
                            Align::Center => (width - line.width) / 2,
                            Align::Right => width - line.width - key.pad(),
                        };
                        for part in &line.parts {
                            let code = part.style == CODE;
                            if code {
                                block(
                                    dc,
                                    cursor,
                                    top + 1,
                                    cursor + part.width,
                                    top + fonts.height - 1,
                                    if marked {
                                        canvas::blend(fill, 0xffffff, 48. / 255.)
                                    } else {
                                        canvas::code_back(key.paper)
                                    },
                                );
                            }
                            fonts.set(part.style);
                            SetTextColor(
                                dc,
                                rgb(if marked {
                                    skin::page().on
                                } else if code {
                                    skin::page_color(0x2c596b)
                                } else {
                                    skin::page().text
                                }),
                            );
                            TextOutW(
                                dc,
                                cursor + if code { key.gap() } else { 0 },
                                top,
                                part.text.as_ptr(),
                                part.text.len() as i32,
                            );
                            cursor += part.width;
                        }
                        top += fonts.height + key.gap();
                    }
                    RestoreDC(dc, clip);
                }
                x += width;
            }
        });
        RestoreDC(dc, state);
        if let Some(v) = chrome::Vector::new(dc) {
            v.outline(
                chrome::area(left, top, left + total, bottom),
                radius as f32,
                border,
            );
            if let Some((y, height, active)) = band {
                let hit = chrome::area(left, top.max(y), left + total, bottom.min(y + height));
                if hit.bottom > hit.top {
                    v.tint(hit, skin::page().blue, if active { 28 } else { 14 });
                }
            }
        }
    }
}
pub unsafe fn paint(h: HWND, dc: HDC) {
    paint_with_band(h, dc, None);
}
pub(super) unsafe fn paint_with_band(h: HWND, dc: HDC, band: Option<canvas::Band>) {
    let Some(current) = view(h) else { return };
    if current.visible().next().is_none() {
        return;
    }
    let window_dc = (dc == 0).then(|| space_platform::gdi::WindowDc::get(h));
    let dc = window_dc.as_ref().map_or(dc, |v| v.raw());
    if dc == 0 {
        return;
    }
    let saved = SaveDC(dc);
    if saved != 0 {
        SetBkMode(dc, TRANSPARENT as i32);
        if let Some(fonts) = Fonts::load(dc, current.key) {
            for table in current.visible() {
                table.draw(h, &fonts, current.key, &current.marks, band)
            }
        }
        RestoreDC(dc, saved);
    }
}
pub unsafe fn click(h: HWND, x: i32, y: i32) -> Option<i32> {
    let current = view(h)?;
    for table in current.visible() {
        let mut target = None;
        table.visit(h, current.key, |row, _, mut left, top, bottom| {
            if y < top || y >= bottom || x < left {
                return;
            }
            for (c, &width) in table.widths.iter().enumerate() {
                if x < left + width {
                    target = Some(row.cells.get(c).map_or(row.range.start, |cell| cell.offset));
                    break;
                }
                left += width;
            }
        });
        if let Some(position) = target {
            SetFocus(h);
            edit::select(h, position, position);
            return Some(position);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offsets_alignment_and_markers() {
        let source =
            "前😀\n| 甲 | 名称 | 价格 |\n| :- | :-: | --: |\n| a\\|b | ``x|`y`` | 7 |\n正文";
        let tables = Tables::parse(source);
        assert_eq!(tables.blocks.len(), 1);
        let t = &tables.blocks[0];
        assert_eq!(t.columns, [Align::Left, Align::Center, Align::Right]);
        assert_eq!(t.lines.len(), 3);
        assert_eq!(t.lines[0].start, 4);
        assert_eq!(t.lines[2].cells[0].value, "a|b");
        assert_eq!(t.lines[2].cells[1].value, "``x|`y``");
        assert_eq!(
            t.lines[2].cells[2].at,
            source.split('7').next().unwrap().encode_utf16().count() as i32
        );
        let mut hidden = vec![false; (t.lines[2].end - t.lines[2].start) as usize];
        tables.markers(t.lines[2].start, &mut hidden);
        assert_eq!(hidden.iter().filter(|&&b| b).count(), 4);
        assert_eq!(tables.expand(7, 12), (4, t.lines[2].end));
        assert_eq!(tables.expand(0, 4), (0, 4));
    }
    #[test]
    fn rejects_non_tables_and_preserves_source() {
        for source in [
            "a|b\n-|-|-",
            "a|b\n0|-",
            "```md\na|b\n-|-\n```",
            "~~~\na|b\n-|-\n~~~",
            "`x|y`\n-|-\n",
            "\\|\n-|-",
        ] {
            assert!(Tables::parse(source).is_empty(), "{source}");
        }
        let source = "甲|乙\n-|-\n三|四\n\n五|六\n-:|:-\n\n";
        assert_eq!(Tables::parse(source).blocks.len(), 2);
        assert!(recover(source, "<div>ignored</div>").is_none());
    }
    #[test]
    fn clipboard_requires_matching_text() {
        assert_eq!(
            recover("甲乙", "<p>甲</p><script>discard</script><div>乙</div>").as_deref(),
            Some("甲\n\n乙")
        );
        assert_eq!(
            recover("甲 & 乙", "<p>甲</p><p>&amp; &#x4e59;</p>").as_deref(),
            Some("甲\n\n& 乙")
        );
        assert!(recover("甲乙", "<p>甲</p><div>丙</div>").is_none());
        assert!(recover("甲\n乙", "<p>甲</p><p>乙</p>").is_none());
        assert!(recover(
            "甲\t乙\n丙\t丁",
            "<table><tr><td colspan=2>甲乙</td></tr><tr><td>丙</td><td>丁</td></tr></table>"
        )
        .is_none());
        let html="Version:1\n<!--StartFragment--><table><tr><th>品种</th><th>总价</th></tr><tr><td>甲|乙</td><td>￥70</td></tr></table><!--EndFragment-->";
        assert_eq!(
            recover("品种\t总价\n甲|乙\t￥70", html).as_deref(),
            Some("| 品种 | 总价 |\n| --- | --- |\n| 甲\\|乙 | ￥70 |")
        );
    }
    #[test]
    fn proportional_columns_fit_without_rounding_spill() {
        for width in 192..600 {
            let mut widths = [100, 400, 48, 100];
            compress(&mut widths, 48, width);
            assert_eq!(widths.iter().sum::<i32>(), width);
            assert!(widths.iter().all(|&w| w >= 48));
        }
        let runs = spans("甲 **乙** `ab`", false);
        assert_eq!(
            runs.iter().map(|p| p.0).collect::<Vec<_>>(),
            [REGULAR, BOLD, REGULAR, CODE]
        );
    }

    #[test]
    #[ignore = "requires an isolated, noninteractive SpacePairs desktop"]
    fn private() {
        use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
        unsafe {
            let mut flags = [0u32; 3];
            let mut desktop = [0u16; 256];
            let station = GetProcessWindowStation();
            assert_ne!(
                GetUserObjectInformationW(
                    station,
                    UOI_FLAGS,
                    flags.as_mut_ptr().cast(),
                    12,
                    std::ptr::null_mut()
                ),
                0
            );
            assert_eq!(flags[2] & 1, 0);
            let desk = GetThreadDesktop(GetCurrentThreadId());
            assert_ne!(
                GetUserObjectInformationW(
                    desk,
                    UOI_NAME,
                    desktop.as_mut_ptr().cast(),
                    512,
                    std::ptr::null_mut()
                ),
                0
            );
            assert!(String::from_utf16_lossy(&desktop).starts_with("SpacePairs-"));
            let _graphics = chrome::Startup::new().unwrap();
            let _ole = space_platform::com::Apartment::ole().unwrap();
            let _richedit = space_platform::com::richedit::RichEditLibrary::load().unwrap();
            // Registration failure must not steal the original class brush.
            let class = wide("SpaceTome.Test.ClassBrush");
            let wc = WNDCLASSW {
                hInstance: GetModuleHandleW(null()),
                lpszClassName: class.as_ptr(),
                lpfnWndProc: Some(DefWindowProcW),
                ..zeroed()
            };
            let first = space_platform::window::WindowClass::solid(wc, 0x005522).unwrap();
            assert!(space_platform::window::WindowClass::solid(wc, 0x113355).is_err());
            let mut info = zeroed();
            assert_ne!(GetClassInfoW(wc.hInstance, class.as_ptr(), &mut info), 0);
            assert_eq!(GetObjectType(info.hbrBackground), OBJ_BRUSH as u32);
            drop(first);
            assert_eq!(GetClassInfoW(wc.hInstance, class.as_ptr(), &mut info), 0);
            let _again = space_platform::window::WindowClass::solid(wc, 0x335511).unwrap();
            let parent = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                530,
                490,
                0,
                0,
                0,
                null(),
            );
            assert_ne!(parent, 0);
            let source="前言\n| 甲 | 金额 |\n| :- | -: |\n| **中文** `代码` | 99 |\n| 自动折行自动折行自动折行自动折行自动折行 | 78 |\n后文";
            let h = edit::create(parent, source, false);
            assert_ne!(h, 0);
            // Exercise the actual TOM interface, including QI and a second
            // pause after release. A broken ABI must not silently skip styling.
            for _ in 0..2 {
                let pause = space_platform::com::richedit::Pause::new(h).expect("RichEdit TOM");
                assert!(pause.frozen());
            }
            MoveWindow(h, 0, 0, 500, 460, 0);
            ShowWindow(h, SW_SHOW);
            let p = Prefs::default();
            let parsed = edit::Projection::new(source);
            edit::select(h, 0, 0);
            parsed.apply(h, &p, 0, -1);
            assert_eq!(edit::raw(h), source);
            let cache = view(h).unwrap();
            let grid = cache.visible().next().unwrap();
            assert_eq!(grid.rows.len(), 4);
            assert!(grid.rows[3].height > grid.rows[2].height);
            for rows in grid.rows.windows(2) {
                let actual =
                    edit::point(h, rows[1].range.start).y - edit::point(h, rows[0].range.start).y;
                let expected = rows[0].height
                    + if rows[0].range.header {
                        (p.gap * 4 * cache.key.dpi + 720) / 1440
                    } else {
                        0
                    };
                assert!(
                    (actual - expected).abs() <= 2,
                    "expected {expected}, observed {actual}"
                );
            }
            let window_dc = space_platform::gdi::WindowDc::get(h);
            let dc = window_dc.raw();
            let layer = space_platform::gdi::Layer::new(dc, 500, 460).unwrap();
            let mem = layer.raw();
            SendMessageW(h, WM_PRINTCLIENT, mem as usize, PRF_CLIENT as isize);
            let y = edit::point(h, grid.rows[0].range.start).y + 4;
            let y2 = edit::point(h, grid.rows[2].range.start).y + 4;
            assert_eq!(GetPixel(mem, 6, y), rgb(0xd8e0ea));
            assert_eq!(GetPixel(mem, 6, y2), rgb(0xf1f3f7));
            // Render real native glyphs, a marked paragraph with line
            // numbering off, the textured paper and the multi-pane band.
            let note = edit::create(parent, "甲乙丙\n标记正文\n普通内容", false);
            assert_ne!(note, 0);
            MoveWindow(note, 0, 0, 500, 460, 0);
            ShowWindow(note, SW_SHOW);
            let mut prefs = Prefs {
                paper: 4,
                numbers: false,
                marks: vec![1],
                ..Prefs::default()
            };
            let original = edit::raw(note);
            let view_note = edit::Projection::new(&original);
            edit::select(note, 0, 1);
            canvas::paper(note, PAPERS[4].1);
            view_note.apply(note, &prefs, 0, -1);
            let paint_note = || {
                SendMessageW(note, WM_PRINTCLIENT, mem as usize, PRF_CLIENT as isize);
            };
            paint_note();
            let mark_y = edit::point(note, 4).y + 3;
            let normal_y = edit::point(note, 9).y;
            let base = rgb(PAPERS[4].1);
            assert_eq!(GetPixel(mem, 350, mark_y), rgb(canvas::MARK));
            let mut dots = 0;
            let mut flat = 0;
            for y in 320..336 {
                for x in 320..336 {
                    let px = GetPixel(mem, x, y);
                    if px == base {
                        flat += 1;
                    }
                    if px == rgb(0xd8dbdb) {
                        dots += 1;
                    }
                }
            }
            assert_eq!((dots, flat), (8, 248));
            assert!(
                (normal_y..normal_y + 30).any(|yy| (1..100).any(|xx| {
                    let pixel = GetPixel(mem, xx, yy);
                    pixel != base && pixel != rgb(0xd8dbdb) && pixel != rgb(canvas::MARK)
                })),
                "RichEdit text missing"
            );
            canvas::band(note, Some((normal_y, 25, true)));
            paint_note();
            assert_eq!(GetPixel(mem, 350, normal_y + 1), rgb(0xd1d8de));
            assert_eq!(edit::range(note), (0, 1));
            assert_eq!(original, edit::raw(note));
            prefs.marks.clear();
            prefs.paper = 0;
            canvas::paper(note, PAPERS[0].1);
            canvas::band(note, None);
            view_note.apply(note, &prefs, 0, -1);
            paint_note();
            assert_eq!(GetPixel(mem, 350, mark_y), rgb(PAPERS[0].1));
            assert_eq!(edit::range(note), (0, 1));
            assert_eq!(SendMessageW(note, 0xC6, 0, 0), 0, "style changed undo");
            DestroyWindow(note);
            println!("PASS textured paper, paragraph highlight, glyphs, line band, no undo or selection change");
            drop(layer);
            drop(window_dc);
            let hit = click(h, 16, y2).unwrap();
            parsed.apply_at(h, &p, 0, -1, (hit, hit));
            let (a, b) = edit::range(h);
            assert_eq!(
                (a, b),
                (grid.rows[2].cells[0].offset, grid.rows[2].cells[0].offset)
            );
            assert!(view(h).unwrap().visible().next().is_none());
            assert_eq!(edit::raw(h), source);
            edit::select(h, 0, 0);
            MoveWindow(h, 0, 0, 65, 460, 0);
            parsed.apply(h, &p, 0, -1);
            assert!(view(h).unwrap().visible().next().is_none());
            assert_eq!(edit::raw(h), source);
            // A hidden run at position zero can snap the first click to the
            // delimiter. Apply the intended offset again after showing source.
            let bare = "| 甲 | 乙 |\n| :- | -: |\n| 数据 | 7 |\n正文";
            MoveWindow(h, 0, 0, 500, 460, 0);
            edit::replace(h, 0, -1, bare);
            let parsed = edit::Projection::new(bare);
            let end = bare.encode_utf16().count() as i32;
            edit::select(h, end, end);
            parsed.apply(h, &p, 0, -1);
            let hit = click(h, 10, edit::point(h, 0).y + 5).unwrap();
            assert_eq!(hit, 2);
            parsed.apply_at(h, &p, 0, -1, (hit, hit));
            assert_eq!(edit::range(h), (2, 2));
            assert_eq!(edit::raw(h), bare);
            // Only publish synthetic formats after the private station checks.
            use space_platform::clipboard::Data;
            use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
            let session = Opened::new(h).unwrap();
            assert!(session.empty());
            let text = wide("甲\t乙\r\n数据\t7")
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            assert!(session.put(Data::bytes(CF_UNICODETEXT, &text).unwrap()));
            let html =
                "<table><tr><th>甲</th><th>乙</th></tr><tr><td>数据</td><td>7</td></tr></table>\0";
            let format = RegisterClipboardFormatW(wide("HTML Format").as_ptr()) as u16;
            assert!(session.put(Data::bytes(format, html.as_bytes()).unwrap()));
            drop(session);
            let before = GetClipboardSequenceNumber();
            edit::select(h, 0, -1);
            SendMessageW(h, WM_PASTE, 0, 0);
            assert_eq!(edit::raw(h), "| 甲 | 乙 |\n| --- | --- |\n| 数据 | 7 |");
            assert_eq!(GetClipboardSequenceNumber(), before);
            SendMessageW(h, WM_UNDO, 0, 0);
            assert_eq!(edit::raw(h), bare);
            println!("PASS exact line heights, header/body pixels, first and wrapped cell clicks, source, narrow pane, HTML paste and undo");
            DestroyWindow(parent);
            assert!(view(h).is_none());
        }
    }
}
