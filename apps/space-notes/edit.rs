//! RichEdit owns the source text, selection and native undo stack. Layout
//! changes use TOM's undo suspension and never write formatted text to disk.
use super::*;
use std::mem::{size_of, zeroed};
use windows_sys::Win32::UI::Controls::{
    EM_EMPTYUNDOBUFFER, EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT, EM_GETMODIFY, EM_REPLACESEL,
    EM_SCROLLCARET, EM_SETMODIFY,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

#[path = "paragraph.rs"]
mod paragraph;
use paragraph::{Block, Kind, Lists};
pub const BEGIN_EDIT: u32 = WM_APP + 59;
pub const PAGE_KEY: u32 = WM_APP + 60;
pub const REDRAW: u32 = WM_APP + 52;
pub const GRID_CELL: u32 = WM_APP + 53;
pub const COMPOSITION: u32 = WM_APP + 54;
pub const ATTEND: u32 = WM_APP + 55;
pub const WHEEL: u32 = WM_APP + 56;
const HEADING_SCALE: [f32; 6] = [1.45, 1.32, 1.2, 1.12, 1.06, 1.0];

unsafe fn composition(h: HWND, m: u32) {
    SendMessageW(
        GetParent(h),
        COMPOSITION,
        (m == WM_IME_STARTCOMPOSITION) as usize,
        h,
    );
}

pub unsafe fn track_find(h: HWND) -> bool {
    SetWindowSubclass(h, Some(find_proc), 1, 0) != 0
}
unsafe extern "system" fn find_proc(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    if space_platform::navigation::handle(m, w, l, |_| {
        SendMessageW(GetParent(h), m, w, l);
    }) {
        return 1;
    }
    match m {
        WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION => composition(h, m),
        WM_NCDESTROY => {
            RemoveWindowSubclass(h, Some(find_proc), id);
        }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}

unsafe extern "system" fn edit_proc(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    font: usize,
) -> isize {
    let parent = GetParent(h);
    if matches!(
        m,
        WM_LBUTTONDOWN | WM_KEYDOWN | WM_PASTE | WM_IME_STARTCOMPOSITION
    ) {
        SendMessageW(parent, BEGIN_EDIT, 0, h);
    }
    if space_platform::navigation::handle(m, w, l, |_| {
        SendMessageW(GetParent(h), m, w, l);
    }) {
        return 1;
    }
    match m {
        WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION => composition(h, m),
        WM_KEYDOWN
            if matches!(w as u16, VK_NEXT | VK_PRIOR)
                && [VK_SHIFT, VK_CONTROL, VK_MENU]
                    .iter()
                    .all(|key| GetKeyState(*key as i32) >= 0) =>
        {
            let result = DefSubclassProc(h, m, w, l);
            SendMessageW(parent, PAGE_KEY, (w as u16 == VK_NEXT) as usize, h);
            return result;
        }
        WM_SETFOCUS => {
            PostMessageW(parent, ATTEND, 0, h);
        }
        WM_MOUSEWHEEL => {
            PostMessageW(parent, WHEEL, w, l);
            return 0;
        }
        WM_NCHITTEST if resize_target(parent, l).is_some() => return HTTRANSPARENT as isize,
        WM_MOUSEMOVE if w & 1 == 0 && xy(l).0 >= client(h).right - 14 => {
            PostMessageW(parent, scroll::NEAR, 0, h);
        }
        WM_VSCROLL | WM_LBUTTONUP | WM_KEYUP | WM_MOUSEMOVE if m != WM_MOUSEMOVE || w & 1 == 1 => {
            PostMessageW(parent, REDRAW, 0, h);
        }
        WM_PAINT | WM_PRINTCLIENT => {
            if (m == WM_PAINT || w != 0)
                && canvas::paint(h, if m == WM_PRINTCLIENT { w as HDC } else { 0 })
            {
                return 0;
            }
            let answer = DefSubclassProc(h, m, w, l);
            grid::paint(h, if m == WM_PRINTCLIENT { w as HDC } else { 0 });
            return answer;
        }
        WM_NCDESTROY => {
            canvas::forget(h);
            grid::forget(h);
            RemoveWindowSubclass(h, Some(edit_proc), id);
            let result = DefSubclassProc(h, m, w, l);
            drop(space_platform::gdi::Object::from_raw(font as HFONT));
            return result;
        }
        WM_LBUTTONDOWN => {
            let (x, y) = xy(l);
            if let Some(pos) = grid::click(h, x, y) {
                SetFocus(h);
                SendMessageW(parent, GRID_CELL, pos as usize, h);
                return 0;
            }
        }
        WM_PASTE => {
            if grid::paste(h) {
                return 0;
            }
            return SendMessageW(h, 0x440, 13, 0);
        }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}
pub unsafe fn create(parent: HWND, src: &str, ro: bool) -> HWND {
    let style = WS_CHILD
        | WS_VSCROLL
        | scroll::KEEP_SCROLLBAR
        | WS_TABSTOP
        | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32;
    let h = CreateWindowExW(
        0,
        wide("RICHEDIT50W").as_ptr(),
        null(),
        style | if ro { ES_READONLY as u32 } else { 0 },
        0,
        0,
        100,
        100,
        parent,
        0,
        GetModuleHandleW(null()),
        null(),
    );
    if h == 0 {
        return 0;
    }
    SendMessageW(h, 0x435, 0, 128 * 1024 * 1024);
    SendMessageW(h, 0x45b, 0, 0); // EM_AUTOURLDETECT
    SendMessageW(h, 0x452, 200, 0);
    // Empty paragraphs keep the default run even after a selection format.
    let font = chrome::Font::new(
        "Microsoft YaHei",
        GetDpiForWindow(h).max(96) as i32,
        16.,
        false,
    );
    SendMessageW(h, WM_SETFONT, font.raw() as usize, 0);
    SetWindowTextW(h, wide(&src.replace('\n', "\r")).as_ptr());
    SendMessageW(h, EM_EMPTYUNDOBUFFER, 0, 0);
    SendMessageW(h, 0x445, 0, 0x1 | 0x4);
    // WM_SETFONT borrows the handle until this control is destroyed.
    if SetWindowSubclass(h, Some(edit_proc), 1, font.raw() as usize) == 0 {
        DestroyWindow(h);
        return 0;
    }
    font.into_raw();
    h
}
pub unsafe fn raw(h: HWND) -> String {
    let text = space_platform::com::richedit::raw_text(h);
    String::from_utf16_lossy(&text).replace('\r', "\n")
}
pub unsafe fn range(h: HWND) -> (i32, i32) {
    let mut r = [0i32; 2];
    SendMessageW(h, 0x434, 0, r.as_mut_ptr() as isize);
    (r[0], r[1])
}
pub unsafe fn select(h: HWND, a: i32, b: i32) {
    SendMessageW(h, 0x437, 0, [a, b].as_ptr() as isize);
}
pub unsafe fn replace(h: HWND, a: i32, b: i32, value: &str) {
    select(h, a, b);
    SendMessageW(h, 0x458, 0, 0);
    SendMessageW(
        h,
        EM_REPLACESEL,
        1,
        wide(&value.replace('\n', "\r")).as_ptr() as isize,
    );
    SendMessageW(h, 0x458, 0, 0);
    SendMessageW(h, EM_SCROLLCARET, 0, 0);
}
pub unsafe fn scroll(h: HWND) -> i32 {
    let mut pt: POINT = zeroed();
    SendMessageW(h, 0x4dd, 0, &mut pt as *mut _ as isize);
    pt.y
}
pub unsafe fn jump(h: HWND, y: i32) {
    let p = POINT { x: 0, y: y.max(0) };
    SendMessageW(h, 0x4de, 0, &p as *const _ as isize);
}
pub unsafe fn point(h: HWND, index: i32) -> POINT {
    let mut pt: POINT = zeroed();
    SendMessageW(h, 0x426, &mut pt as *mut _ as usize, index as isize);
    pt
}
// Preserve the first visible character and its vertical offset across reflow.
// Merely restoring the old pixel count would land on a different paragraph.
pub(super) struct ReadingPosition {
    pub character: i32,
    pub offset: i32,
}
impl ReadingPosition {
    pub unsafe fn capture(h: HWND, delta: i32) -> Option<Self> {
        let line = if delta == 0 {
            SendMessageW(h, EM_GETFIRSTVISIBLELINE, 0, 0)
        } else {
            let p = POINT { x: 2, y: delta };
            let at = SendMessageW(h, 0x427, 0, &p as *const _ as isize);
            SendMessageW(h, 0x436, 0, at)
        };
        let character = SendMessageW(h, EM_LINEINDEX, line.max(0) as usize, 0) as i32;
        (character >= 0).then(|| Self {
            character,
            offset: delta.saturating_sub(point(h, character).y),
        })
    }
    pub unsafe fn target(&self, h: HWND) -> i32 {
        scroll(h)
            .saturating_add(point(h, self.character).y)
            .saturating_add(self.offset)
    }
}
/// Keep two complete content rows in common between pages. A heading's
/// leading space, a blank line or a collapsed code fence is not a reading row.
pub(super) unsafe fn page(doc: &Doc, direction: i32, dpi: i32) {
    let h = doc.h;
    let height = client(h).bottom;
    let top = SendMessageW(h, EM_GETFIRSTVISIBLELINE, 0, 0).max(0) as i32;
    let count = SendMessageW(h, EM_GETLINECOUNT, 0, 0) as i32;
    let position = scroll(h);
    if direction == 0 || height <= 0 || count <= 0 || direction < 0 && position <= 0 {
        return;
    }
    let normal = (doc.prefs.size as f32 * dpi as f32 / 72. * 2703. / 2048.).ceil() as i32;
    let fallback = (height - 2 * normal).max(normal).max(1);
    let bounds = |line: i32| -> Option<(i32, i32, bool)> {
        let at = SendMessageW(h, EM_LINEINDEX, line as usize, 0) as i32;
        if at < 0 || at > doc.view.end() {
            return None;
        }
        let index = doc.view.line(at);
        let y = point(h, at).y;
        if let Some(dy) = grid::height(h, at) {
            return Some((y, y + dy, dy > dpi * 3 / 96));
        }
        if let Some(dy) = doc.view.fence_height(index, doc.line, dpi) {
            return Some((y, y + dy, false));
        }
        if let Some((y, dy)) = doc.view.visual(h, &doc.prefs, dpi, line) {
            Some((y, y + dy, true))
        } else {
            Some((y, y + normal, false))
        }
    };
    let mut rows = Vec::new();
    for line in top..count {
        let Some((y, bottom, content)) = bounds(line) else {
            continue;
        };
        if y >= height {
            break;
        }
        if content && y >= -2 && (direction < 0 || bottom <= height + 2) {
            rows.push((line, y, bottom));
            if direction < 0 && rows.len() == 2 {
                break;
            }
        }
    }
    let step = if direction > 0 {
        rows.len()
            .checked_sub(2)
            .filter(|&i| i > 0)
            .map(|i| rows[i].1)
            .filter(|&y| y > 0)
            .unwrap_or(fallback)
    } else {
        let mut best = 0;
        if let Some(&(last, _, bottom)) = rows.last() {
            for line in (0..last).rev() {
                let Some((y, _, _)) = bounds(line) else {
                    continue;
                };
                if bottom - y <= height {
                    best = y;
                } else if line < top {
                    break;
                }
            }
        }
        if best < 0 {
            best
        } else if top == 0 {
            -position
        } else {
            -fallback
        }
    };
    jump(h, position.saturating_add(step));
}

#[repr(C)]
struct CharFormat {
    len: u32,
    mask: u32,
    effects: u32,
    height: i32,
    offset: i32,
    color: u32,
    charset: u8,
    family: u8,
    face: [u16; 32],
    weight: u16,
    spacing: i16,
    background: u32,
    locale: u32,
    reserved: u32,
    style: i16,
    kerning: u16,
    extra: [u8; 4],
}
#[derive(Clone, Copy)]
#[repr(C)]
struct Paragraph {
    len: u32,
    mask: u32,
    numbering: u16,
    effects: u16,
    left: i32,
    right: i32,
    offset: i32,
    align: u16,
    tabcount: i16,
    tabs: [i32; 32],
    before: i32,
    after: i32,
    spacing: i32,
    style: i16,
    rule: u8,
    level: u8,
    shading: [u16; 2],
    numbering_start: u16,
    numbering_style: u16,
    numbering_tab: u16,
    borders: [u16; 3],
}
const BOLD: u32 = 1;
const HIDDEN: u32 = 0x100;
const COLOR: u32 = 0x40000000;
const FACE: u32 = 0x20000000;
const BACK: u32 = 0x04000000;
const SIZE: u32 = 0x80000000;
unsafe fn format(
    h: HWND,
    a: i32,
    b: i32,
    mask: u32,
    effects: u32,
    twips: i32,
    fg: u32,
    bg: u32,
    face: &str,
) {
    let mut f: CharFormat = zeroed();
    f.len = size_of::<CharFormat>() as u32;
    f.mask = mask;
    f.effects = effects;
    f.height = twips;
    f.charset = 1;
    f.color = rgb(fg);
    f.background = rgb(bg);
    for (slot, c) in f.face.iter_mut().zip(face.encode_utf16()) {
        *slot = c
    }
    select(h, a, b);
    SendMessageW(h, 0x444, 1, &f as *const _ as isize);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Style {
    Heading(i32),
    Hidden,
    Code,
    Strong,
    Block,
    List,
    Fence(usize),
}
#[derive(Clone, Debug)]
struct Span {
    a: i32,
    b: i32,
    kind: Style,
}

fn inline_spans(input: &[u16], span: &mut impl FnMut(usize, usize, Style)) {
    let space = |c: u16| char::from_u32(c.into()).is_some_and(char::is_whitespace);
    if input.len() >= 4
        && input[0] == 60
        && input[3..].last() == Some(&62)
        && matches!(input[1], 66 | 98)
        && matches!(input[2], 82 | 114)
    {
        let inside = &input[3..input.len() - 1];
        if inside
            .strip_suffix(&[47])
            .unwrap_or(inside)
            .iter()
            .all(|&v| space(v))
        {
            span(0, input.len(), Style::Hidden);
            return;
        }
    }
    let mut i = 0;
    while i < input.len() {
        match input[i] {
            92 => {
                if input
                    .get(i + 1)
                    .is_none_or(|&c| c < 128 && b"\\\x60*{}[]<>()#+-.!_|>".contains(&(c as u8)))
                {
                    span(i, i + 1, Style::Hidden);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            42 if input[i..].starts_with(&[42, 42])
                && (i == 0 || !matches!(input[i - 1], 42 | 92))
                && input.get(i + 2).is_some_and(|&v| v != 42 && !space(v)) =>
            {
                if let Some(end) = input[i + 2..]
                    .iter()
                    .position(|&v| v == 42)
                    .map(|k| i + 2 + k)
                {
                    if !space(input[end - 1])
                        && input[end..].starts_with(&[42, 42])
                        && input.get(end + 2) != Some(&42)
                        && !input[i + 2..end].contains(&96)
                    {
                        span(i, i + 2, Style::Hidden);
                        span(i + 2, end, Style::Strong);
                        span(end, end + 2, Style::Hidden);
                        i = end + 2;
                        continue;
                    }
                }
                i += 2;
            }
            96 => {
                let n = input[i..].iter().take_while(|&&v| v == 96).count();
                let mut j = i + n;
                let mut close = None;
                while j < input.len() {
                    if input[j] != 96 {
                        j += 1;
                        continue;
                    }
                    let len = input[j..].iter().take_while(|&&v| v == 96).count();
                    if len == n {
                        close = Some(j);
                        break;
                    }
                    j += len;
                }
                if let Some(end) = close {
                    let value = &input[i + n..end];
                    let trim = usize::from(
                        value.first() == Some(&32)
                            && value.last() == Some(&32)
                            && value.iter().any(|&c| c != 32),
                    );
                    span(i, i + n + trim, Style::Hidden);
                    span(i + n + trim, end - trim, Style::Code);
                    span(end - trim, end + n, Style::Hidden);
                    i = end + n;
                } else {
                    i += n;
                }
            }
            _ => i += 1,
        }
    }
}
#[derive(Default)]
pub struct Projection {
    pub total: usize,
    pub lines: Vec<i32>,
    spans: Vec<Span>,
    prefix: Vec<usize>,
    blocks: Vec<Block>,
    rows: Vec<Kind>,
    pub preview: bool,
    inline: std::rc::Rc<Vec<(i32, i32)>>,
    pub tables: grid::Tables,
}
impl Projection {
    pub fn new(text: &str) -> Self {
        let mut view = Self {
            tables: grid::Tables::parse(text),
            ..Self::default()
        };
        let mut fenced: Option<(usize, char, usize)> = None;
        let mut at = 0;
        let mut prefix = vec![0];
        let mut count = 0;
        let mut lists = Lists::default();
        for line in text.split('\n') {
            view.lines.push(at);
            let input = line.encode_utf16().collect::<Vec<_>>();
            let length = input.len();
            let mut hide = vec![false; length];
            let mut span = |a: usize, b: usize, kind: Style| {
                if a < b && b <= length {
                    if matches!(kind, Style::Hidden | Style::List) {
                        hide[a..b].fill(true)
                    }
                    if kind == Style::Code {
                        std::rc::Rc::make_mut(&mut view.inline)
                            .push((at + a as i32, at + b as i32));
                    }
                    view.spans.push(Span {
                        a: at + a as i32,
                        b: at + b as i32,
                        kind,
                    })
                }
            };
            let content = line.trim_start();
            let head = content.chars().next().unwrap_or(' ');
            let depth = if matches!(head, '`' | '~') {
                content.chars().take_while(|&v| v == head).count()
            } else {
                0
            };
            let line_index = view.lines.len() - 1;
            let mut kind = Kind::Plain;
            if let Some((block, token, minimum)) = fenced {
                kind = Kind::Code(block);
                if token == head && depth >= minimum && content[depth..].trim().is_empty() {
                    view.blocks[block].last = line_index;
                    view.blocks[block].closed = true;
                    fenced = None;
                    span(0, length, Style::Fence(block));
                    hide.fill(true);
                } else {
                    span(0, length, Style::Block);
                }
            } else if depth >= 3 {
                let block = view.blocks.len();
                let language = content[depth..].split_whitespace().next().unwrap_or("");
                view.blocks.push(Block {
                    first: line_index,
                    last: usize::MAX,
                    language: language.into(),
                    closed: false,
                });
                kind = Kind::Code(block);
                fenced = Some((block, head, depth));
                span(0, length, Style::Fence(block));
                hide.fill(true);
            } else {
                let n = line.bytes().take_while(|&v| v == b'#').count();
                if (1..=6).contains(&n) && line.as_bytes().get(n) == Some(&32) {
                    kind = Kind::Heading(n);
                    span(0, length, Style::Heading(n as i32));
                    span(0, n + 1, Style::Hidden);
                } else if content.is_empty() {
                    kind = Kind::Empty;
                } else if let Some((end, list)) = lists.parse(line) {
                    kind = list;
                    span(0, end, Style::List);
                }
                inline_spans(&input, &mut span);
            }
            if !matches!(kind, Kind::List { .. } | Kind::Empty) {
                lists = Lists::default();
            }
            view.rows.push(kind);
            view.tables.markers(at, &mut hide);
            for (i, &unit) in input.iter().enumerate() {
                if !hide[i]
                    && !char::from_u32(unit as u32).is_some_and(char::is_whitespace)
                    && !(0xdc00..0xe000).contains(&unit)
                {
                    count += 1;
                }
                prefix.push(count);
            }
            prefix.push(count);
            at += length as i32 + 1;
        }
        if let Some((block, _, _)) = fenced {
            view.blocks[block].last = view.lines.len() - 1;
        }
        view.prefix = prefix;
        view.total = count;
        view
    }
    // Reparse the smallest changed paragraph run. Include the surrounding
    // pipe run if a header, separator or body row might have changed shape.
    // A change to fence structure still uses the complete Markdown parser.
    pub fn update(&mut self, old: &str, text: &str) -> Option<(usize, usize)> {
        if old == text {
            return None;
        }
        let common = old
            .bytes()
            .zip(text.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let mut start = old.as_bytes()[..common]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1);
        let tail = old.as_bytes()[common..]
            .iter()
            .rev()
            .zip(text.as_bytes()[common..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let mut old_end = old.as_bytes()[old.len() - tail..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(old.len(), |i| old.len() - tail + i);
        let mut new_end = text.len() - (old.len() - old_end);
        if old[start..old_end].contains('|') || text[start..new_end].contains('|') {
            while start > 0 {
                let prev = old[..start - 1].rfind('\n').map_or(0, |p| p + 1);
                if !old[prev..start - 1].contains('|') {
                    break;
                }
                start = prev;
            }
            while old_end < old.len() {
                let next = old[old_end + 1..]
                    .find('\n')
                    .map_or(old.len(), |i| old_end + 1 + i);
                if !old[old_end + 1..next].contains('|') {
                    break;
                }
                new_end += next - old_end;
                old_end = next;
            }
        }
        let line = old.as_bytes()[..start]
            .iter()
            .filter(|&&b| b == b'\n')
            .count();
        let old_count = 1 + old.as_bytes()[start..old_end]
            .iter()
            .filter(|&&b| b == b'\n')
            .count();
        let end_line = line + old_count;
        if self
            .blocks
            .iter()
            .any(|b| b.last >= line && b.first < end_line)
        {
            return None;
        }
        let part = Self::new(&text[start..new_end]);
        if !part.blocks.is_empty() {
            return None;
        }
        // Numbering crosses empty lines and nested items. A change in the
        // middle of a list can change the numbering beyond the edited range.
        let neighbour = |kind: Option<&Kind>| matches!(kind, Some(Kind::List { .. }));
        let before_list = neighbour(self.rows[..line].iter().rev().find(|&&r| r != Kind::Empty));
        let after_list = neighbour(self.rows[end_line..].iter().find(|&&r| r != Kind::Empty));
        if (before_list || after_list)
            && (self.rows[line..end_line]
                .iter()
                .chain(&part.rows)
                .any(|r| matches!(r, Kind::List { .. }))
                || before_list
                    && after_list
                    && self.rows[line..end_line].iter().all(|&r| r == Kind::Empty)
                        != part.rows.iter().all(|&r| r == Kind::Empty))
        {
            return None;
        }
        let new_count = part.lines.len();
        let left = self.lines[line];
        let right = self
            .lines
            .get(end_line)
            .copied()
            .unwrap_or((self.prefix.len() - 1) as i32);
        let shift = part.prefix.len() as i32 - 1 - (right - left);
        self.tables.splice(left, right, shift, part.tables);
        self.rows.splice(line..end_line, part.rows);
        for block in &mut self.blocks {
            if block.first >= end_line {
                block.first = block.first - old_count + new_count;
                block.last = block.last - old_count + new_count;
            }
        }
        if !self.inline.is_empty() || !part.inline.is_empty() {
            let runs = std::rc::Rc::make_mut(&mut self.inline);
            let lo = runs.partition_point(|&(a, _)| a < left);
            let hi = runs.partition_point(|&(a, _)| a < right);
            for (a, b) in &mut runs[hi..] {
                *a += shift;
                *b += shift;
            }
            runs.splice(
                lo..hi,
                part.inline.iter().map(|&(a, b)| (a + left, b + left)),
            );
        }
        let low = self.spans.partition_point(|s| s.a < left);
        let high = self.spans.partition_point(|s| s.a < right);
        for span in &mut self.spans[high..] {
            span.a += shift;
            span.b += shift;
        }
        self.spans.splice(
            low..high,
            part.spans.into_iter().map(|mut s| {
                s.a += left;
                s.b += left;
                s
            }),
        );
        for pos in &mut self.lines[end_line..] {
            *pos += shift;
        }
        self.lines
            .splice(line..end_line, part.lines.into_iter().map(|n| left + n));
        let base = self.prefix[left as usize];
        let previous = self.prefix[right as usize] - base;
        if part.total != previous {
            for n in &mut self.prefix[right as usize + 1..] {
                *n = *n - previous + part.total;
            }
            self.total = self.total - previous + part.total;
        }
        self.prefix.splice(
            left as usize + 1..right as usize + 1,
            part.prefix.into_iter().skip(1).map(|n| n + base),
        );
        Some((line, line + new_count - 1))
    }
    pub fn expand(&self, mut left: usize, mut right: usize) -> (usize, usize) {
        for block in &self.blocks {
            let (a, b) = (block.first, block.last);
            if a <= right && b >= left {
                left = left.min(a);
                right = right.max(b);
            }
        }
        (left, right)
    }
    pub fn end(&self) -> i32 {
        self.prefix.len().saturating_sub(2) as i32
    }
    pub fn line(&self, cursor: i32) -> usize {
        self.lines
            .partition_point(|p| *p <= cursor)
            .saturating_sub(1)
    }
    pub fn row_height(&self, line: usize, size: i32, dpi: i32) -> i32 {
        let pt = match self.rows[line] {
            Kind::Heading(level) => size as f32 * HEADING_SCALE[level - 1],
            Kind::Code(_) => (size as f32 * 0.90).max(9.),
            _ => size as f32,
        };
        (pt * dpi as f32 / 72. * 2703. / 2048.).ceil() as i32
    }
    pub fn fence_height(&self, line: usize, selection: (usize, usize), dpi: i32) -> Option<i32> {
        let Kind::Code(i) = self.rows[line] else {
            return None;
        };
        let block = &self.blocks[i];
        if block.editing((!self.preview).then_some(selection)) {
            return None;
        }
        block.fence_height(line, dpi)
    }
    // Use display lines so a wrapped paragraph can be aligned with the caret
    // in another pane without moving that pane's own selection.
    pub unsafe fn visual(&self, h: HWND, p: &Prefs, dpi: i32, line: i32) -> Option<(i32, i32)> {
        if line < 0 {
            return None;
        }
        let start = SendMessageW(h, EM_LINEINDEX, line as usize, 0) as i32;
        if start < 0 || start > self.end() {
            return None;
        }
        let index = self.line(start);
        let next = SendMessageW(h, EM_LINEINDEX, line as usize + 1, 0) as i32;
        let first = start == self.lines[index];
        let last = next < 0 || self.line(next) != index;
        if let Some(height) = grid::height(h, self.lines[index]) {
            return Some((point(h, start).y, height));
        }
        let (before, after) = match self.rows[index] {
            Kind::Heading(_) => (if index > 0 { p.gap * 12 } else { 0 }, p.gap * 8),
            Kind::Plain => self
                .tables
                .spacing(self.lines[index], p.gap)
                .unwrap_or((0, p.gap * 10)),
            Kind::List { .. } => (0, p.gap * 4),
            Kind::Empty => return None,
            Kind::Code(i) => {
                let b = &self.blocks[i];
                (
                    if index == b.first && index > 0 {
                        p.gap * 4
                    } else {
                        0
                    },
                    if index == b.last { p.gap * 8 } else { 40 },
                )
            }
        };
        let px = |twips: i32| (twips as f64 * dpi as f64 / 1440.).round_ties_even() as i32;
        let y = point(h, start).y + if first { px(before) } else { 0 };
        let bottom = if next > start {
            point(h, next).y - if last { px(after) } else { 0 }
        } else {
            y + self.row_height(index, p.size, dpi)
        };
        (bottom > y).then_some((y, bottom - y))
    }
    pub fn selected(&self, a: i32, b: i32) -> usize {
        let count = |i: i32| {
            self.prefix
                .get(i.max(0) as usize)
                .copied()
                .unwrap_or(self.total)
        };
        count(b).saturating_sub(count(a))
    }
    pub unsafe fn apply(&self, h: HWND, p: &Prefs, from: i32, to: i32) {
        self.apply_at(h, p, from, to, range(h));
    }
    pub unsafe fn apply_at(&self, h: HWND, p: &Prefs, from: i32, to: i32, selection: (i32, i32)) {
        let (a, b) = selection;
        let visible_lines = (!self.preview).then(|| (self.line(a), self.line(b)));
        let dpi = GetDpiForWindow(h).max(96) as i32;
        canvas::configure(
            h,
            p,
            self,
            self.inline.clone(),
            self.blocks
                .iter()
                .map(|block| canvas::CodeBox {
                    start: self.lines[block.first],
                    end: if block.closed && !block.editing(visible_lines) {
                        self.lines[block.last]
                    } else {
                        self.lines
                            .get(block.last + 1)
                            .map_or(self.end(), |v| v - 1)
                            .saturating_sub(1)
                            .max(self.lines[block.last])
                    },
                    closed: block.closed && !block.editing(visible_lines),
                    language: (!block.editing(visible_lines)).then(|| block.language.clone()),
                })
                .collect(),
        );
        let (from, to) = self.tables.expand(from, to);
        if self.tables.is_empty() && from == 0 && to == -1 {
            grid::forget(h);
        }
        let Some(guard) = space_platform::com::richedit::Pause::new(h) else {
            return;
        };
        let modified = SendMessageW(h, EM_GETMODIFY, 0, 0);
        let y = scroll(h);
        let visible = shown(h);
        if visible && !guard.frozen() {
            SendMessageW(h, WM_SETREDRAW, 0, 0);
        }
        format(
            h,
            from,
            to,
            BOLD | HIDDEN | SIZE | FACE | BACK | COLOR | 0x300ce,
            BACK,
            p.size * 20,
            skin::page().text,
            0,
            "Microsoft YaHei",
        );
        let mut para = Paragraph::normal(p);
        para.send(h);
        let end_line = if to < 0 {
            self.lines.len()
        } else {
            self.lines.partition_point(|&v| v < to)
        };
        for index in self.line(from)..end_line {
            para.special(h, index, self, p, visible_lines, dpi);
        }
        let first_line = self.lines[self.line(from)];
        let first_span = self.spans.partition_point(|s| s.a < first_line);
        let last_span = if to < 0 {
            self.spans.len()
        } else {
            self.spans.partition_point(|s| s.a < to)
        };
        let styles = &self.spans[first_span..last_span];
        // Apply paragraph markers first, then inline runs and finally code.
        // RichEdit also uses the last run when updating its native caret.
        let pass = |s: &Span| match s.kind {
            Style::List => 0,
            Style::Fence(_) | Style::Block => 2,
            _ => 1,
        };
        for span in (0..=2).flat_map(|i| styles.iter().filter(move |s| pass(s) == i)) {
            if span.b <= from {
                continue;
            }
            let (s, e) = (span.a, span.b);
            match span.kind {
                Style::Heading(level) => {
                    let color = [0x5e81ac, 0x3e7d91, 0x467e79, 0x657c4d, 0x92743f, 0x806b91]
                        [level as usize - 1];
                    format(
                        h,
                        s,
                        e,
                        BOLD | COLOR | SIZE,
                        BOLD,
                        (p.size as f32 * HEADING_SCALE[level as usize - 1] * 20.) as i32,
                        skin::page_color(color),
                        0,
                        "",
                    );
                }
                Style::Strong => format(h, s, e, BOLD, BOLD, 0, 0, 0, ""),
                Style::Hidden | Style::List => {
                    let show = visible_lines.is_some_and(|(line, _)| line == self.line(s));
                    format(
                        h,
                        s,
                        e,
                        COLOR | HIDDEN,
                        if show { 0 } else { HIDDEN },
                        0,
                        skin::page_color(0x8293a9),
                        0,
                        "",
                    );
                    if span.kind == Style::List {
                        select(h, s, s);
                    }
                }
                Style::Code => format(
                    h,
                    s,
                    e,
                    FACE | BACK | COLOR | SIZE,
                    BACK,
                    ((p.size as f32 * 0.92).max(9.) * 20.) as i32,
                    skin::page_color(0x2c596b),
                    0,
                    "Consolas",
                ),
                Style::Fence(block) if !self.blocks[block].editing(visible_lines) => {
                    format(
                        h,
                        s,
                        e,
                        FACE | HIDDEN | COLOR | SIZE,
                        HIDDEN,
                        80,
                        skin::paper(p.paper),
                        0,
                        "Consolas",
                    );
                }
                Style::Fence(_) | Style::Block => {
                    let fg = if span.kind == Style::Block {
                        skin::page_color(0x2e3b4e)
                    } else {
                        skin::page_color(0x8293a9)
                    };
                    format(
                        h,
                        s,
                        e,
                        FACE | COLOR | BACK | SIZE,
                        0,
                        ((p.size as f32 * 0.9).max(9.) * 20.) as i32,
                        fg,
                        canvas::blend(skin::paper(p.paper), skin::page_color(0x4c566a), 0.08),
                        "Consolas",
                    );
                    if matches!(span.kind, Style::Fence(_)) {
                        select(h, s, s);
                    }
                }
            }
        }
        let (first, last) = if self.preview { (-1, -1) } else { (a, b) };
        let rows = self.tables.layout(h, p, &self.lines, first, last, from, to);
        for row in self.tables.editing_rows(h, from, to) {
            if row.separator {
                format(
                    h,
                    row.start,
                    row.end,
                    COLOR,
                    0,
                    0,
                    skin::page_color(0x8293a9),
                    0,
                    "",
                );
            } else {
                if row.header {
                    format(h, row.start, row.end, BOLD, BOLD, 0, 0, 0, "");
                }
                for &offset in row.pipes {
                    let pos = row.start + offset as i32;
                    format(
                        h,
                        pos,
                        pos + 1,
                        COLOR,
                        0,
                        0,
                        skin::page_color(0x8293a9),
                        0,
                        "",
                    );
                }
            }
            select(h, row.start, row.start);
            para.before = if row.header && row.start > 0 {
                p.gap * 4
            } else {
                0
            };
            para.after = if row.last { p.gap * 8 } else { 60 };
            para.send(h);
        }
        for &marked in &p.marks {
            let Some(&start) = self.lines.get(marked) else {
                continue;
            };
            let end = self
                .lines
                .get(marked + 1)
                .map_or_else(|| self.end(), |&next| next - 1);
            if end > from && (to < 0 || start < to) && end > start {
                format(
                    h,
                    start,
                    end,
                    COLOR | BACK,
                    0,
                    0,
                    skin::page().on,
                    skin::mark(),
                    "",
                );
            }
        }
        for row in rows {
            format(
                h,
                row.start,
                row.end,
                HIDDEN | SIZE | COLOR | BACK,
                HIDDEN | BACK,
                80,
                skin::paper(p.paper),
                0,
                "",
            );
            para.before = if row.header && row.start > 0 {
                p.gap * 4
            } else {
                0
            };
            para.after = if row.last { p.gap * 8 } else { 0 };
            para.rule = 4;
            para.spacing = row.twips;
            SendMessageW(h, 0x447, 0, &para as *const _ as isize);
        }
        select(h, a, b);
        if a == b {
            // Never let the next typed character inherit a hidden Markdown marker.
            format(h, a, b, HIDDEN, 0, 0, 0, 0, "");
        }
        SendMessageW(h, EM_SETMODIFY, modified as usize, 0);
        jump(h, y);
        // TOM may bring the caret back into view when it commits the new layout.
        // Restore the reading position before exposing that intermediate frame.
        if visible && guard.frozen() {
            SendMessageW(h, WM_SETREDRAW, 0, 0);
        }
        drop(guard);
        jump(h, y);
        if visible {
            SendMessageW(h, WM_SETREDRAW, 1, 0);
            InvalidateRect(h, null(), 1);
        }
    }
}

pub fn fingerprint(value: &str) -> u64 {
    value.as_bytes().iter().fold(14695981039346656037, |h, &c| {
        (h ^ c as u64).wrapping_mul(1099511628211)
    })
}
pub fn map_marks(old: &str, new: &str, marks: &mut Vec<usize>) {
    if marks.is_empty() {
        return;
    }
    let before = old.split('\n').collect::<Vec<_>>();
    let after = new.split('\n').collect::<Vec<_>>();
    let leading = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    let trailing = before[leading..]
        .iter()
        .rev()
        .zip(after[leading..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    marks.retain_mut(|m| {
        if *m < leading {
            return true;
        }
        if *m >= before.len() - trailing {
            *m = (*m + after.len()).saturating_sub(before.len());
            return *m < after.len();
        }
        *m < after.len() - trailing
    });
}
// RichEdit can include one implicit final paragraph mark in EM_EXGETSEL.
// Text buffers and EM_REPLACESEL offsets use UTF-16 without that mark.
fn text_span(length: usize, a: i32, b: i32) -> Option<(usize, usize)> {
    let (i, j) = (usize::try_from(a).ok()?, usize::try_from(b).ok()?);
    if i > j || i > length || j > length.checked_add(1)? {
        return None;
    }
    let end = j.min(length);
    (i < end || i == j).then_some((i, end))
}
pub fn clean(source: &str, a: i32, b: i32) -> Option<(i32, i32, String)> {
    let length = source.encode_utf16().count();
    let (i, j) = text_span(length, a, b)?;
    let (left, end) = if i == j { (0, length) } else { (i, j) };
    let mut at = 0;
    let mut result = String::new();
    for line in source.split_inclusive('\n') {
        let next = at + line.encode_utf16().count();
        if !line.trim().is_empty() || at < left || next > end {
            result.push_str(line);
        }
        at = next;
    }
    if result == source {
        return None;
    }
    let units = result.encode_utf16().collect::<Vec<_>>();
    let stop = units.len().checked_sub(length.checked_sub(end)?)?;
    let text = String::from_utf16(units.get(left..stop)?).ok()?;
    Some((left.try_into().ok()?, end.try_into().ok()?, text))
}
pub unsafe fn bold(h: HWND) {
    let source = raw(h).encode_utf16().collect::<Vec<_>>();
    let (a, b) = range(h);
    let Some((i, j)) = text_span(source.len(), a, b) else {
        return;
    };
    let Ok(selection) = String::from_utf16(&source[i..j]) else {
        return;
    };
    let (a, b) = (i as i32, j as i32);
    if i >= 2
        && j + 2 <= source.len()
        && source[i - 2..i] == [42, 42]
        && source[j..j + 2] == [42, 42]
    {
        replace(h, a - 2, b + 2, &selection);
        select(h, a - 2, b - 2);
    } else if j >= i + 4 && selection.starts_with("**") && selection.ends_with("**") {
        replace(h, a, b, &selection[2..selection.len() - 2]);
        select(h, a, b - 4);
    } else {
        replace(h, a, b, &format!("**{selection}**"));
        select(h, a + 2, b + 2)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_can_include_implicit_paragraph_after_utf16_text() {
        let text = "🙂\n \n甲";
        assert_eq!(clean(text, 0, 7), Some((0, 6, "🙂\n甲".into())));
        assert_eq!(clean(text, 3, 7), Some((3, 6, "甲".into())));
        assert_eq!(clean(text, 0, 6), clean(text, 0, 7));
        assert_eq!(clean(text, 2, 2), clean(text, 0, 7));
        for (a, b) in [(-1, 0), (3, 2), (0, i32::MAX), (6, 7), (1, 7)] {
            assert_eq!(clean(text, a, b), None);
        }
    }
    #[test]
    fn paragraph_mapping() {
        let mut marks = vec![0, 1, 2, 3];
        map_marks("a\nb\nc\nd", "a\nc\nd", &mut marks);
        assert_eq!(marks, [0, 1, 2]);
        map_marks("a\nc\nd", "a\nb\nc\nd", &mut marks);
        assert_eq!(marks, [0, 2, 3]);
    }
    #[test]
    fn index() {
        let p = Projection::new("# 标题\n🙂 **加粗**\n`ab`");
        assert_eq!(p.total, 7);
        assert_eq!(p.selected(5, 7), 1);
        assert_eq!(p.lines, [0, 5, 15]);
        assert_eq!(clean("a\n\n    \nb", 2, 3), Some((2, 3, String::new())));
        assert_eq!(size_of::<CharFormat>(), 116);
        assert_eq!(size_of::<Paragraph>(), 188);
    }
    #[test]
    fn multiline_edits_match_fresh_projection() {
        let sample = "🙂之前\n|A|B|\n|---|:---:|\n|一|二|\n\n~~~\n|1|2|\n~~~\n中**粗体**文\n表|列\n-|-\n四|五\n结束\n";
        let pieces = [
            "\n",
            "|",
            "🙂",
            "**中**",
            "",
            "é",
            "a\nb\n",
            "加",
            "~~~",
            "a|b\n-|-\n",
            "# x\n",
            "\\|",
        ];
        let mut state = 17u32;
        let mut next = |n: usize| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            state as usize % n
        };
        let mut fast = 0;
        for _ in 0..100 {
            let mut prev = sample.to_owned();
            let mut view = Projection::new(&prev);
            for _ in 0..40 {
                let mut pos = prev.char_indices().map(|(i, _)| i).collect::<Vec<_>>();
                pos.push(prev.len());
                let a = next(pos.len());
                let b = a + next(5.min(pos.len() - a));
                let mut new = prev.clone();
                new.replace_range(pos[a]..pos[b], pieces[next(pieces.len())]);
                let fresh = Projection::new(&new);
                if view.update(&prev, &new).is_some() {
                    fast += 1;
                    assert_eq!(view.rows, fresh.rows);
                    assert_eq!(view.inline, fresh.inline);
                    assert_eq!(
                        (view.total, &view.lines, &view.prefix, &view.blocks),
                        (fresh.total, &fresh.lines, &fresh.prefix, &fresh.blocks),
                        "{prev:?} -> {new:?}"
                    );
                    assert_eq!(
                        format!("{:?} {:?}", view.spans, view.tables),
                        format!("{:?} {:?}", fresh.spans, fresh.tables),
                        "{prev:?} -> {new:?}"
                    );
                } else {
                    view = fresh;
                }
                prev = new;
            }
        }
        assert!(fast > 1600);
        let large = "段落\n".repeat(34000) + sample;
        let mut view = Projection::new(&large);
        assert_eq!(
            view.update(&large, &("字".to_owned() + &large)),
            Some((0, 0))
        );
    }
    #[test]
    fn incremental_plain_and_markdown() {
        for target in [0, 1, 2] {
            for value in [
                "",
                " 1. 标题",
                "# 标题",
                "中🙂文",
                "**粗体**",
                "* x",
                "α",
                "中文 `x`",
            ] {
                let mut source = ["**粗体**", "🙂🙂", "中文 `x`"];
                let original = source.join("\n");
                let mut view = Projection::new(&original);
                if source[target] == value {
                    continue;
                }
                source[target] = value;
                let updated = source.join("\n");
                assert_eq!(view.update(&original, &updated), Some((target, target)));
                let replacement = Projection::new(&updated);
                assert_eq!(view.total, replacement.total);
                assert_eq!(view.lines, replacement.lines);
                assert_eq!(view.prefix, replacement.prefix);
                assert_eq!(
                    format!("{:?}", view.spans),
                    format!("{:?}", replacement.spans)
                );
            }
        }
        let block = Projection::new("之前\n```rs\nlet x=0;\n~~~\n```\n之后");
        assert_eq!(block.expand(3, 3), (1, 4));
        assert_eq!(block.expand(5, 5), (5, 5));
    }
}
