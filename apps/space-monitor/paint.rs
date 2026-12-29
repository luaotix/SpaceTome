mod contrast;
use super::{config::N, wide, Display, Settings, Slot};
pub(super) use contrast::Contrast;
use space_platform::gdi::{MemoryDc, Object, Selection, WindowDc};
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA},
};

// Render at triple resolution so narrow glyphs keep their fractional widths.
const SCALE: i32 = 3;
#[cfg(test)]
pub(super) static FONTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

// The content Windows actually received. Keep only visible rows so a
// different page or an unrelated sensor cannot trigger a raster pass.
struct Frame {
    slot: Slot,
    page: usize,
    ink: u32,
    font: String,
    bold: bool,
    size: i32,
    rows: Vec<(usize, String, String)>,
}

impl Frame {
    fn matches(
        &self,
        slot: Slot,
        page: usize,
        ink: u32,
        c: &Settings,
        values: &[String; N],
    ) -> bool {
        let items = slot.items(&c.order, page);
        self.slot == slot
            && self.page == page
            && self.ink == ink
            && self.size == c.size
            && self.bold == c.bold
            && self.font == c.font
            && self.rows.len() == items.len()
            && self
                .rows
                .iter()
                .zip(items)
                .all(|((id, tag, text), i)| id == i && *tag == c.labels[*i] && *text == values[*i])
    }
    fn capture(slot: Slot, page: usize, ink: u32, c: &Settings, mut values: [String; N]) -> Self {
        let rows = slot
            .items(&c.order, page)
            .iter()
            .map(|&id| (id, c.labels[id].clone(), std::mem::take(&mut values[id])))
            .collect();
        Self {
            slot,
            page,
            ink,
            font: c.font.clone(),
            bold: c.bold,
            size: c.size,
            rows,
        }
    }
}

// All handles stay on the display thread. Bitmap and font selection guards
// are local to each draw, so a canvas can be discarded safely at any time.
pub(super) struct Canvas {
    dc: MemoryDc,
    bitmap: Object,
    bits: *mut u32,
    size: (i32, i32),
    fonts: Fonts,
    last: Option<Frame>,
}

impl Canvas {
    #[cfg(test)]
    pub(super) unsafe fn check_readout(&self, slot: Slot) {
        let (w, h) = (slot.w as usize, slot.h as usize);
        let bits =
            std::slice::from_raw_parts(self.bits, self.size.0 as usize * self.size.1 as usize);
        let alpha: Vec<u8> = bits
            .chunks_exact(self.size.0 as usize)
            .take(h)
            .flat_map(|line| line[..w].iter().map(|pixel| (pixel >> 24) as u8))
            .collect();
        for row in 0..slot.rows {
            let line = &alpha[(row * h / slot.rows) * w..((row + 1) * h / slot.rows) * w];
            assert!(line
                .chunks_exact(w)
                .any(|pixels| pixels[w / 2..].iter().any(|x| *x > 100)));
        }
        if let Some(dir) = std::env::var_os("SPACE_READOUT_PREVIEW") {
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("readout-{w}x{h}.alpha")),
                alpha,
            )
            .unwrap();
        }
    }

    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let dc = MemoryDc::new(0);
        if dc.raw() == 0 {
            return None;
        }
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = Object::from_raw(CreateDIBSection(
            dc.raw(),
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            0,
            0,
        ));
        if bitmap.raw() == 0 || bits.is_null() {
            return None;
        }
        std::ptr::write_bytes(bits.cast::<u32>(), 0, (w as usize) * (h as usize));
        Some(Self {
            dc,
            bitmap,
            bits: bits.cast(),
            size: (w, h),
            fonts: Fonts::default(),
            last: None,
        })
    }
}

#[derive(Default)]
struct Fonts {
    entries: Vec<(String, i32, i32, Object)>,
}
impl Fonts {
    unsafe fn get(&mut self, face: &str, weight: i32, height: i32) -> HGDIOBJ {
        if let Some(f) = self
            .entries
            .iter()
            .find(|f| f.0 == face && f.1 == weight && f.2 == height)
        {
            return f.3.raw();
        }
        #[cfg(test)]
        FONTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let font = CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            ANTIALIASED_QUALITY as _,
            0,
            wide(face).as_ptr(),
        );
        if font != 0 {
            if self.entries.len() >= 96 {
                self.entries.clear();
            }
            self.entries
                .push((face.to_owned(), weight, height, Object::from_raw(font)));
        }
        font
    }
}

// Hinting makes the proportional estimate approximate. Check both sides
// so narrow labels don't lose a font size when the estimate rounds down.
fn fitting_height(max: i32, w: i32, mut measure: impl FnMut(i32) -> Option<i32>) -> Option<i32> {
    if max < 8 {
        return None;
    }
    let width = measure(max)?;
    if width <= w || max == 8 {
        return Some(max);
    }
    let mut size = ((max as i64 * w as i64 / width.max(1) as i64) as i32).clamp(8, max - 1);
    if measure(size)? > w {
        while size > 8 {
            size -= 1;
            if measure(size)? <= w {
                break;
            }
        }
    } else {
        while size + 1 < max && measure(size + 1)? <= w {
            size += 1;
        }
    }
    Some(size)
}

unsafe fn line(
    fonts: &mut Fonts,
    dc: HDC,
    s: &str,
    x: i32,
    y: i32,
    w: i32,
    max_height: i32,
    face: &str,
    weight: i32,
) {
    let txt = wide(s);
    let Some(height) = fitting_height(max_height, w, |h| {
        let selected = Selection::select(dc, fonts.get(face, weight, h));
        if !selected.valid() {
            return None;
        }
        let mut extent: SIZE = zeroed();
        (GetTextExtentPoint32W(dc, txt.as_ptr(), txt.len() as i32 - 1, &mut extent) != 0)
            .then_some(extent.cx)
    }) else {
        return;
    };
    let selected = Selection::select(dc, fonts.get(face, weight, height));
    if selected.valid() {
        let mut rc = RECT {
            left: x,
            top: y - max_height,
            right: x + w,
            bottom: y + max_height,
        };
        DrawTextW(
            dc,
            txt.as_ptr(),
            -1,
            &mut rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
}

#[test]
fn narrow_lines_fit_without_enumerating_every_height() {
    for w in [1, 8, 24, 72, 148, 270, 320, 450] {
        let mut count = 0;
        let width = |h: i32| h * 5 + h / 7;
        let expected = (8..=72).rev().find(|&h| width(h) <= w).unwrap_or(8);
        assert_eq!(
            fitting_height(72, w, |h| {
                count += 1;
                Some(width(h))
            }),
            Some(expected)
        );
        assert!(count <= 5);
    }
}

unsafe fn draw(
    fonts: &mut Fonts,
    dc: HDC,
    slot: Slot,
    values: &[String; N],
    c: &Settings,
    page: usize,
) {
    let Slot { w, h, .. } = slot;
    SetTextColor(dc, 0xffffff);
    SetBkMode(dc, TRANSPARENT as _);
    let items = slot.items(&c.order, page);
    let rows = slot.rows as i32;
    let size = (h * 88 / (rows * 100)).min((c.size * slot.dpi * SCALE + 48) / 96 + 1);
    for (index, &id) in items.iter().enumerate() {
        let i = slot.rows - items.len() + index;
        let center = ((2 * i + 1) as i32 * h + rows) / (2 * rows);
        let tag = &c.labels[id];
        let arrow = matches!(id, 0 | 1 | 11) && tag == super::config::TAG[id];
        let split = if tag.is_empty() {
            0
        } else if arrow {
            w * 23 / 100
        } else if tag.chars().count() == 1 {
            w * 30 / 100
        } else {
            w * 48 / 100
        };
        let custom = !c.font.is_empty();
        let face = if arrow {
            "Segoe UI Symbol"
        } else if custom {
            &c.font
        } else if tag.is_ascii() {
            "Segoe UI"
        } else {
            "Microsoft YaHei UI"
        };
        if split > 0 {
            // Keep the one-character activity labels distinct from five-digit values.
            let gap = if id >= super::config::KEYS { w / 22 } else { 0 };
            line(
                fonts,
                dc,
                tag,
                SCALE,
                center - if arrow { SCALE } else { 0 },
                split - SCALE - gap,
                if arrow {
                    size + 2 * SCALE
                } else {
                    size - SCALE
                },
                face,
                if c.bold && arrow {
                    600
                } else if c.bold {
                    500
                } else {
                    400
                },
            );
        }
        line(
            fonts,
            dc,
            &values[id],
            split,
            center,
            w - split - 2 * SCALE,
            size,
            if custom { &c.font } else { "Segoe UI" },
            if c.bold { 600 } else { 400 },
        );
    }
    GdiFlush();
}

fn tint(alpha: u32, ink: u32) -> u32 {
    let channel = |c: u32| ((ink >> c) & 255) * alpha / 255;
    alpha << 24 | channel(16) << 16 | channel(8) << 8 | channel(0)
}

#[test]
fn transparent_background() {
    for color in [0x10181e, 0xffffff] {
        assert_eq!(tint(0, color), 0);
        assert_eq!(tint(128, color) >> 24, 128);
        assert_eq!(tint(255, color), 0xff000000 | color);
    }
}

pub(super) unsafe fn render(
    display: &mut Display,
    slot: Slot,
    values: [String; N],
    c: &Settings,
    page: usize,
) -> bool {
    let Slot { w, h, .. } = slot;
    let large = Slot {
        w: w * SCALE,
        h: h * SCALE,
        ..slot
    };
    let now = std::time::Instant::now();
    let area = if c.ink == 0 && display.contrast.due_at(now) {
        display.background(slot, c)
    } else {
        None
    };
    if display
        .canvas
        .as_ref()
        .is_none_or(|b| b.size != (large.w, large.h))
    {
        let previous = display.canvas.take();
        display.canvas = Canvas::new(large.w, large.h);
        if let (Some(old), Some(new)) = (previous, display.canvas.as_mut()) {
            new.fonts = old.fonts;
        }
    }
    let Some(canvas) = &mut display.canvas else {
        return false;
    };
    let dc = canvas.dc.raw();
    let selected = Selection::select(dc, canvas.bitmap.raw());
    if !selected.valid() {
        return false;
    }
    let hwnd = display.hwnd;
    let stride = large.w as usize;
    let len = stride * large.h as usize;
    let bits = canvas.bits;
    let ink = display.contrast.choose(c, now, |previous| {
        let r = area?;
        contrast::sample(r, dc, bits, stride, previous)
    });
    // Sampling contrast and repairing Z-order must still run for identical text.
    if !display.deferred
        && canvas
            .last
            .as_ref()
            .is_some_and(|old| old.matches(slot, page, ink, c, &values))
    {
        return true;
    }
    std::ptr::write_bytes(bits, 0, len);
    draw(&mut canvas.fonts, dc, large, &values, c, page);
    let data = std::slice::from_raw_parts_mut(bits, len);
    // Each output row occupies the left edge of the same, larger DIB.
    let k = SCALE as usize;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let offset = (y * stride + x) * k;
            let mut sum = 0;
            for dy in 0..k {
                for dx in 0..k {
                    sum += data[offset + dy * stride + dx] & 255;
                }
            }
            data[y * stride + x] = tint((sum + 4) / 9, ink);
        }
    }
    // Even manual colors leave ink on screen for the next auto sample.
    display
        .contrast
        .remember(data, w as usize, h as usize, stride);
    // Alpha zero is click-through on layered windows. Leave empty page
    // rows fully clear. Remember the real glyph mask before this step.
    let skip = (slot.rows - slot.items(&c.order, page).len()) * h as usize / slot.rows;
    display.first_row_y = skip as i32;
    for y in skip..h as usize {
        for pixel in &mut data[y * stride..y * stride + w as usize] {
            if *pixel == 0 {
                *pixel = 0x01000000;
            }
        }
    }
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as _,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as _,
    };
    let ok = UpdateLayeredWindow(
        hwnd,
        0,
        null(),
        &SIZE { cx: w, cy: h },
        dc,
        &POINT { x: 0, y: 0 },
        0,
        &blend,
        ULW_ALPHA,
    );
    if ok != 0 {
        canvas.last = Some(Frame::capture(slot, page, ink, c, values));
        display.frames = display.frames.wrapping_add(1);
    }
    ok != 0
}
