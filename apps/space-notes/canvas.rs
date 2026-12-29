//! RichEdit still owns input, layout, the caret and its undo stack. Decorations
//! only change the final pixels. Two shared bitmaps serve all visible panes.
use super::*;
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::UI::Shell::DefSubclassProc;

pub const MARK: u32 = 0x3b4252;
const TEXTURE: u32 = 0xe8e9e8;
const DOT: u32 = 0xd8dbdb;
pub(super) type Band = (i32, i32, bool);

#[derive(Default, Clone)]
struct Style {
    base: u32,
    pt: i32,
    dpi: i32,
    inline: Rc<Vec<(i32, i32)>>,
    blocks: Rc<Vec<CodeBox>>,
    marks: Rc<Vec<(i32, i32)>>,
    line_height: i32,
    end: i32,
    band: Option<Band>,
}
use space_platform::gdi::{Layer, Object, Paint};
pub(super) unsafe fn buffered(dc: HDC, width: i32, height: i32, draw: impl FnOnce(HDC)) {
    if width > 0 && height > 0 {
        if let Some(layer) = Layer::new(dc, width, height) {
            SetBkMode(layer.raw(), TRANSPARENT as i32);
            draw(layer.raw());
            BitBlt(dc, 0, 0, width, height, layer.raw(), 0, 0, SRCCOPY);
            return;
        }
    }
    draw(dc)
}
struct Buffers {
    width: i32,
    height: i32,
    text: Layer,
    paper: Layer,
}

thread_local! {
    static STYLES: RefCell<BTreeMap<HWND, Style>>=const {RefCell::new(BTreeMap::new())};
    static BUFFERS: RefCell<Option<Buffers>>=const {RefCell::new(None)};
}
pub fn forget(h: HWND) {
    STYLES.with(|map| {
        map.borrow_mut().remove(&h);
    });
}
pub unsafe fn configure(
    h: HWND,
    p: &Prefs,
    projection: &Projection,
    inline: Rc<Vec<(i32, i32)>>,
    blocks: Vec<CodeBox>,
) {
    let mut marks = p
        .marks
        .iter()
        .filter_map(|i| {
            let start = *projection.lines.get(*i)?;
            Some((start, projection.lines.get(*i + 1).copied().unwrap_or(-1)))
        })
        .collect::<Vec<_>>();
    marks.sort_unstable();
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let height = projection.row_height(projection.lines.len() - 1, p.size, dpi);
    STYLES.with(|map| {
        let mut map = map.borrow_mut();
        let style = map.entry(h).or_default();
        style.base = skin::paper(p.paper);
        style.pt = p.size;
        style.dpi = dpi;
        style.inline = inline;
        style.blocks = Rc::new(blocks);
        style.marks = Rc::new(marks);
        style.end = projection.end();
        style.line_height = height;
    });
}
pub unsafe fn paper(h: HWND, base: u32) {
    STYLES.with(|map| map.borrow_mut().entry(h).or_default().base = base);
    SendMessageW(h, 0x443, 0, rgb(base) as isize);
}
pub unsafe fn band(h: HWND, next: Option<Band>) {
    let before = STYLES.with(|map| {
        let mut map = map.borrow_mut();
        std::mem::replace(&mut map.entry(h).or_default().band, next)
    });
    if before != next {
        let width = client(h).right;
        for (y, dy, _) in [before, next].into_iter().flatten() {
            let rect = RECT {
                left: 0,
                top: y,
                right: width,
                bottom: y + dy,
            };
            InvalidateRect(h, &rect, 0);
        }
    }
}
unsafe fn fill(dc: HDC, area: RECT, color: u32) {
    SetDCBrushColor(dc, rgb(color));
    FillRect(dc, &area, GetStockObject(DC_BRUSH));
}
pub unsafe fn background(dc: HDC, area: RECT, color: u32, x: i32, y: i32) {
    if color == TEXTURE {
        let mask = [0x80u16, 0, 0, 0, 8, 0, 0, 0];
        let bitmap = Object::from_raw(CreateBitmap(8, 8, 1, 1, mask.as_ptr().cast()));
        if bitmap.raw() != 0 {
            let brush = Object::from_raw(CreatePatternBrush(bitmap.raw()));
            if brush.raw() != 0 {
                let old_text = SetTextColor(dc, rgb(color));
                let old_bg = SetBkColor(dc, rgb(DOT));
                let mut org = POINT { x: 0, y: 0 };
                SetBrushOrgEx(dc, x % 8, y % 8, &mut org);
                let ok = FillRect(dc, &area, brush.raw());
                SetBrushOrgEx(dc, org.x, org.y, std::ptr::null_mut());
                SetTextColor(dc, old_text);
                SetBkColor(dc, old_bg);
                if ok != 0 {
                    return;
                }
            }
        }
    }
    fill(dc, area, color)
}

pub(super) fn blend(base: u32, accent: u32, amount: f32) -> u32 {
    let mut value = 0;
    for shift in [0, 8, 16] {
        let a = ((base >> shift) & 255) as f32;
        let b = ((accent >> shift) & 255) as f32;
        value |= ((a + (b - a) * amount).round_ties_even() as u32) << shift;
    }
    value
}
pub(super) fn code_back(base: u32) -> u32 {
    blend(
        base,
        skin::page_color(0x4c566a),
        if base == 0xd8dee9 { 0.14 } else { 0.11 },
    )
}
pub(super) struct CodeBox {
    pub start: i32,
    pub end: i32,
    pub closed: bool,
    pub language: Option<Rc<str>>,
}

unsafe fn code_boxes(
    h: HWND,
    dc: HDC,
    bounds: RECT,
    style: &Style,
    first: i32,
    overlays: &mut Vec<RECT>,
) {
    use chrome::{area, Font, Vector};
    let dpi = style.dpi;
    let scale = dpi as f32 / 96.;
    let px = |n: f32| (n * scale).round_ties_even() as i32;
    let pad = px(2.);
    let blocks = &style.blocks;
    let start = blocks.partition_point(|block| block.end < first);
    for block in &blocks[start..] {
        let top = edit::point(h, block.start).y;
        if top >= bounds.bottom {
            break;
        }
        let bottom = edit::point(h, block.end).y
            + if block.closed {
                px(6.)
            } else {
                ((style.pt as f32 * 0.9).max(9.) * dpi as f32 / 72. * 2703. / 2048.).ceil() as i32
                    + px(4.)
            };
        if bottom <= 0 {
            continue;
        }
        let rect = area(pad, top, bounds.right - pad, bottom.max(top + 6));
        let accent = px(3.);
        overlays.push(rect);
        if let Some(v) = Vector::new(dc) {
            v.code_box(rect, 4. * scale, style.base, accent);
        }
        if let Some(lang) = block.language.as_deref().filter(|lang| !lang.is_empty()) {
            let font = Font::new("Consolas", dpi, 8.5, false);
            let sz = chrome::measure(dc, font.raw(), lang);
            let left = (rect.right - sz.cx - px(6.)).max(pad + accent + 4);
            if left + sz.cx <= rect.right {
                SetBkMode(dc, TRANSPARENT as i32);
                chrome::words(
                    dc,
                    font.raw(),
                    area(left, top + px(3.), rect.right, rect.bottom),
                    lang,
                    skin::page_color(0x6e8098),
                    DT_SINGLELINE,
                );
            }
        }
    }
}

unsafe fn inline_boxes(h: HWND, dc: HDC, bounds: RECT, style: &Style, first: i32) {
    use chrome::{area, Vector};
    let dpi = style.dpi;
    let scale = dpi as f32 / 96.;
    let pad = (2. * scale).round_ties_even() as i32;
    let runs = &style.inline;
    let start = runs.partition_point(|&(_, end)| end <= first);
    let height =
        ((style.pt as f32 * 0.92).max(9.) * dpi as f32 / 72. * 2398. / 2048.).ceil() as i32;
    for &(a, b) in &runs[start..] {
        let p = edit::point(h, a);
        if p.y >= bounds.bottom {
            break;
        }
        let mut pos = a.max(first);
        let mut line = SendMessageW(h, 0x436, 0, pos as isize).max(0) as usize;
        while pos < b {
            let start = edit::point(h, pos);
            if start.y >= bounds.bottom {
                break;
            }
            let next = SendMessageW(h, EM_LINEINDEX, line + 1, 0) as i32;
            let end = if next > pos { b.min(next) } else { b };
            if start.y + height > 0 {
                let stop = edit::point(h, end);
                let right = if stop.y == start.y {
                    stop.x
                } else {
                    bounds.right - pad
                };
                if right > start.x {
                    if let Some(v) = Vector::new(dc) {
                        let left = (start.x - pad).max(0);
                        let r = area(
                            left,
                            start.y,
                            left + right - start.x + 2 * pad - 1,
                            start.y + height - 1,
                        );
                        let i = style.marks.partition_point(|&(start, _)| start <= a);
                        let marked =
                            i > 0 && (style.marks[i - 1].1 < 0 || a < style.marks[i - 1].1);
                        let color = if marked {
                            blend(skin::mark(), skin::page().on, 44. / 255.)
                        } else {
                            code_back(style.base)
                        };
                        v.rounded(r, 2.5 * scale, color, None);
                    }
                }
            }
            line += 1;
            pos = end;
        }
    }
}

unsafe fn decorate(h: HWND, dc: HDC, area: RECT, style: &Style) -> Vec<RECT> {
    let mut overlays = Vec::new();
    background(
        dc,
        area,
        style.base,
        0,
        if style.base == TEXTURE {
            -edit::scroll(h)
        } else {
            0
        },
    );
    if let Some((y, dy, active)) = style.band {
        let r = RECT {
            left: 0,
            top: y,
            right: area.right,
            bottom: y + dy,
        };
        if let Some(v) = chrome::Vector::new(dc) {
            v.tint(r, skin::page().blue, if active { 42 } else { 18 });
        }
    }
    if style.marks.is_empty() && style.inline.is_empty() && style.blocks.is_empty() {
        return overlays;
    }
    let first = SendMessageW(h, EM_GETFIRSTVISIBLELINE, 0, 0).max(0);
    let top = SendMessageW(h, EM_LINEINDEX, first as usize, 0).max(0) as i32;
    code_boxes(h, dc, area, style, top, &mut overlays);
    let i = style
        .marks
        .partition_point(|&(start, _)| start < top)
        .saturating_sub(1);
    for &(start, end) in &style.marks[i..] {
        let y = edit::point(h, start).y;
        if y >= area.bottom {
            break;
        }
        let bottom = if end < 0 {
            edit::point(h, style.end)
                .y
                .saturating_add(style.line_height)
        } else {
            edit::point(h, end).y
        };
        if bottom > 0 && bottom > y {
            let mark = chrome::area(0, y, area.right, bottom);
            fill(dc, mark, skin::mark());
            overlays.push(mark);
        }
    }
    inline_boxes(h, dc, area, style, top);
    overlays
}

// RichEdit draws opaque backgrounds for marked text and fenced code. Carry
// the reading band across these surfaces after compositing the glyphs.
unsafe fn overlay_band(dc: HDC, band: Option<Band>, overlays: &[RECT]) {
    let Some((y, height, active)) = band else {
        return;
    };
    for &r in overlays {
        let hit = RECT {
            top: r.top.max(y),
            bottom: r.bottom.min(y + height),
            ..r
        };
        if hit.bottom > hit.top {
            if let Some(v) = chrome::Vector::new(dc) {
                v.tint(hit, skin::page().blue, if active { 42 } else { 18 });
            }
        }
    }
}
impl Buffers {
    unsafe fn fit(existing: &mut Option<Self>, dc: HDC, width: i32, height: i32) -> Option<&Self> {
        if !(1..=16384).contains(&width)
            || !(1..=16384).contains(&height)
            || width * height > 20_000_000
        {
            return None;
        }
        if existing
            .as_ref()
            .is_none_or(|b| b.width < width || b.height < height)
        {
            *existing = Some(Self {
                width,
                height,
                text: Layer::new(dc, width, height)?,
                paper: Layer::new(dc, width, height)?,
            });
        }
        existing.as_ref()
    }
}

// Return false when ordinary RichEdit painting is sufficient. The shared
// buffer is borrowed only during a paint so nested paints can fall back safely.
pub unsafe fn paint(h: HWND, output: HDC) -> bool {
    let style = STYLES.with(|map| map.borrow().get(&h).cloned());
    let Some(style) = style else { return false };
    if style.base != TEXTURE
        && style.marks.is_empty()
        && style.band.is_none()
        && style.inline.is_empty()
        && style.blocks.is_empty()
    {
        return false;
    }
    let rect = client(h);
    let (w, height) = (rect.right, rect.bottom);
    BUFFERS.with(|pool| {
        let Ok(mut buffer) = pool.try_borrow_mut() else {
            return false;
        };
        let paint = Paint::begin(h, output);
        let dc = paint.raw();
        if dc == 0 {
            return false;
        }
        let mut ok = false;
        if let Some(b) = Buffers::fit(&mut buffer, dc, w, height) {
            let text = b.text.raw();
            let paper = b.paper.raw();
            let state = SaveDC(text);
            if state != 0 {
                fill(text, rect, style.base);
                DefSubclassProc(h, WM_PRINTCLIENT, text as usize, PRF_CLIENT as isize);
                RestoreDC(text, state);
                let overlays = decorate(h, paper, rect, &style);
                if GdiTransparentBlt(
                    paper,
                    0,
                    0,
                    w,
                    height,
                    text,
                    0,
                    0,
                    w,
                    height,
                    rgb(style.base),
                ) != 0
                {
                    overlay_band(paper, style.band, &overlays);
                    grid::paint_with_band(h, paper, style.band);
                    ok = BitBlt(dc, 0, 0, w, height, paper, 0, 0, SRCCOPY) != 0;
                }
            }
        }
        if !ok {
            DefSubclassProc(h, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
            grid::paint(h, dc);
        }
        true
    })
}
