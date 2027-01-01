//! A single premultiplied surface for the card, keycaps, text and shadow.
//! Font measurement and drawing always select the same objects.
use super::*;
use crate::gdi::{MemoryDc, Object, Selection};
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::*;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}
fn rgb(v: u32) -> u32 {
    v.swap_bytes() >> 8
}

struct Font(Object);
impl Font {
    fn new(style: Style<'_>, px: i32, bold: bool) -> Self {
        let face = wide(&format!("{}\0", style.face));
        unsafe {
            Self(Object::from_raw(CreateFontW(
                -px,
                0,
                0,
                0,
                if bold || style.bold { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                ANTIALIASED_QUALITY as _,
                0,
                face.as_ptr(),
            )))
        }
    }
    fn select(&self, dc: HDC) -> Selection {
        unsafe { Selection::select(dc, self.0.raw()) }
    }
}

fn width(dc: HDC, text: &[u16]) -> i32 {
    let mut sz = SIZE { cx: 0, cy: 0 };
    unsafe {
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as _, &mut sz);
    }
    sz.cx
}
fn height(dc: HDC) -> i32 {
    unsafe {
        let mut tm = zeroed();
        GetTextMetricsW(dc, &mut tm);
        tm.tmHeight + tm.tmExternalLeading
    }
}
struct Lines {
    rows: Vec<Vec<u16>>,
    width: i32,
    step: i32,
}
impl Lines {
    fn measure(dc: HDC, text: &str, max_width: i32, leading: i32) -> Option<Self> {
        let mut rows = vec![];
        let mut widest = 0;
        let step = height(dc) + leading;
        for line in text.lines().take(32) {
            let bytes = wide(line);
            let mut s = &bytes[..];
            while !s.is_empty() && rows.len() < 32 {
                let mut n = 0;
                let mut sz = SIZE { cx: 0, cy: 0 };
                if unsafe {
                    GetTextExtentExPointW(
                        dc,
                        s.as_ptr(),
                        s.len().min(1024) as _,
                        max_width,
                        &mut n,
                        null_mut(),
                        &mut sz,
                    )
                } == 0
                {
                    return None;
                }
                let mut count = n as usize;
                if count < s.len() && count > 0 {
                    if (0xd800..=0xdbff).contains(&s[count - 1]) {
                        count -= 1;
                    }
                    // Prefer a nearby natural boundary, but always split long
                    // paths and unbroken file names instead of clipping them.
                    if let Some(i) = s[..count]
                        .iter()
                        .rposition(|&c| matches!(c, 32 | 47 | 92 | 45))
                    {
                        if i * 3 >= count * 2 {
                            count = i + 1;
                        }
                    }
                }
                if count == 0 {
                    return None;
                }
                widest = widest.max(width(dc, &s[..count]));
                rows.push(s[..count].to_vec());
                s = &s[count..];
            }
        }
        Some(Self {
            rows,
            width: widest,
            step,
        })
    }
    fn h(&self) -> i32 {
        self.step * self.rows.len() as i32
    }
    fn draw(&self, dc: HDC, x: i32, top: i32, right: i32, bottom: i32, color: u32) {
        for (i, line) in self.rows.iter().enumerate() {
            let y = top + i as i32 * self.step;
            if y + self.step > bottom {
                break;
            }
            let mut r = RECT {
                left: x,
                top: y,
                right,
                bottom: y + self.step,
            };
            let last = i + 1 < self.rows.len() && y + 2 * self.step > bottom;
            if last {
                let mut text = line.clone();
                text.push(0x2026);
                label(dc, &mut r, &text, color, DT_LEFT);
            } else {
                label(dc, &mut r, line, color, DT_LEFT);
            }
        }
    }
}
fn label(dc: HDC, r: &mut RECT, text: &[u16], color: u32, alignment: u32) {
    unsafe {
        SetTextColor(dc, rgb(color));
        DrawTextW(
            dc,
            text.as_ptr(),
            text.len() as _,
            r,
            DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | DT_VCENTER | alignment,
        );
    }
}

pub(super) struct Image {
    _selection: Selection,
    _bitmap: Object,
    memory: MemoryDc,
    pub size: SIZE,
    bits: *mut u32,
    strip: Option<arrival::Strip>,
}
impl Image {
    pub fn reflect(&self, t: f32, level: u8) -> bool {
        let Some(strip) = &self.strip else {
            return false;
        };
        // The Rc on this window thread owns the selected DIB for this
        // entire borrow. No GDI work is issued until the borrow ends.
        unsafe {
            if GdiFlush() == 0 {
                return false;
            }
            let pixels =
                std::slice::from_raw_parts_mut(self.bits, (self.size.cx * self.size.cy) as usize);
            strip.apply(pixels, t, level);
        }
        true
    }
    pub fn dc(&self) -> HDC {
        self.memory.raw()
    }
    pub fn new(style: Style<'_>, text: &Content, available: (i32, i32)) -> Option<Self> {
        let scale = style.scale.clamp(0.8, 5.);
        let p = |n: i32| (n as f64 * scale).round() as i32;
        let (shadow, pad, vert) = (p(8), p(12), p(8));
        let max_width = p(380).min(available.0 - 2 * (pad + shadow));
        let max_height = available.1 - 2 * (vert + shadow);
        if max_width < p(36) || max_height < p(20) {
            return None;
        }
        let memory = MemoryDc::new(0);
        let dc = memory.raw();
        if dc == 0 {
            return None;
        }
        let title_font = Font::new(style, p(style.size.clamp(12, 18)).max(12), true);
        let body_font = Font::new(style, p((style.size - 1).clamp(12, 17)).max(12), false);
        let key_font = Font::new(style, p((style.size - 1).clamp(12, 16)).max(12), true);
        let measure = |f: &Font, s: &str| {
            let _selected = f.select(dc);
            Lines::measure(dc, s, max_width, p(2))
        };
        let title = measure(&title_font, &text.title)?;
        let body = measure(&body_font, &text.detail)?;
        let gap = p(4);
        let (keys, key_h, key_w) = {
            let _selected = key_font.select(dc);
            let key_h = (height(dc) + p(4)).max(p(21));
            let keys = text
                .keys
                .split(" + ")
                .filter(|s| !s.is_empty())
                .map(|s| {
                    let t = wide(s);
                    let w = (width(dc, &t) + p(12)).max(key_h);
                    (t, w)
                })
                .collect::<Vec<_>>();
            let key_w =
                keys.iter().map(|(_, w)| w).sum::<i32>() + gap * (keys.len() as i32 - 1).max(0);
            (keys, key_h, key_w)
        };
        let has_keys = key_w > 0 && key_w <= max_width;
        let inline = has_keys && title.rows.len() == 1 && title.width + p(14) + key_w <= max_width;
        let title_h = title.h().max(p(18));
        let head_h = if inline {
            title_h.max(key_h)
        } else if has_keys {
            title_h + gap + key_h
        } else {
            title_h
        };
        let body_gap = if body.rows.is_empty() { 0 } else { gap };
        let text_w = if inline {
            title.width + p(14) + key_w
        } else {
            title.width.max(key_w.min(max_width))
        };
        let inner_w = (text_w.max(body.width) + p(1)).min(max_width);
        let inner_h = (head_h + body_gap + body.h()).min(max_height);
        let (w, h) = (inner_w + 2 * (shadow + pad), inner_h + 2 * (shadow + vert));
        if w <= 0 || h <= 0 || (w as i64) * (h as i64) > 8_000_000 {
            return None;
        }
        let mut bmi: BITMAPINFO = unsafe { zeroed() };
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..unsafe { zeroed() }
        };
        let mut bits = null_mut();
        let bitmap = unsafe {
            Object::from_raw(CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0))
        };
        if bitmap.raw() == 0 || bits.is_null() {
            return None;
        }
        let selected = unsafe { Selection::select(dc, bitmap.raw()) };
        if !selected.valid() {
            return None;
        }
        // GDI does not keep the alpha channel when drawing text. All text is
        // inset within the opaque rectangle. Restore only that inner region.
        let x = shadow + pad;
        let y = shadow + vert;
        let card = RECT {
            left: shadow,
            top: shadow,
            right: w - shadow,
            bottom: h - shadow,
        };
        if let Some(stops) = style.wash {
            // Composite the outline and keycaps over the same device pixels
            // as the parent, retaining the layered window's premultiplied edge.
            unsafe {
                let bg = Object::solid(rgb(style.surface));
                FillRect(dc, &card, bg.raw());
                crate::gdi::gradient(dc, card, stops, 0);
                GdiFlush();
            }
        }
        // End the pixel borrow before GDI writes through the selected bitmap.
        let mut caps = Vec::new();
        {
            let pixels =
                unsafe { std::slice::from_raw_parts_mut(bits.cast::<u32>(), (w * h) as usize) };
            let mut image = Surface { pixels, stride: w };
            image.card(card, if style.paper { p(4) } else { p(10) }, shadow, style);
            let mut key_x = if inline { x + inner_w - key_w } else { x };
            let key_y = if inline {
                y + (head_h - key_h) / 2
            } else {
                y + title_h + gap
            };
            if has_keys && key_y + key_h <= y + inner_h {
                for (key, kw) in keys {
                    let b = RECT {
                        left: key_x,
                        top: key_y,
                        right: key_x + kw,
                        bottom: key_y + key_h,
                    };
                    image.cap(b, p(5), style);
                    caps.push((key, b));
                    key_x += kw + gap;
                }
            }
        }
        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
        }
        {
            let _selected = title_font.select(dc);
            let top = if inline {
                y + (head_h - title.h()) / 2
            } else {
                y
            };
            title.draw(dc, x, top, x + inner_w, y + inner_h, style.ink);
        }
        if !body.rows.is_empty() {
            let _selected = body_font.select(dc);
            body.draw(
                dc,
                x,
                y + head_h + body_gap,
                x + inner_w,
                y + inner_h,
                style.muted,
            );
        }
        {
            let _selected = key_font.select(dc);
            for (t, mut b) in caps {
                label(dc, &mut b, &t, style.key_ink, DT_CENTER);
            }
        }
        unsafe {
            GdiFlush();
        }
        let pixels =
            unsafe { std::slice::from_raw_parts_mut(bits.cast::<u32>(), (w * h) as usize) };
        for row in pixels
            .chunks_exact_mut(w as usize)
            .skip(y as usize)
            .take(inner_h as usize)
        {
            for pixel in &mut row[x as usize..(x + inner_w) as usize] {
                *pixel |= 0xff000000;
            }
        }
        let strip = (style.motion > 0
            && style.wash.and_then(|mesh| mesh.2).is_some()
            && inner_w > 0)
            .then(|| {
                let offset = ((y + inner_h + 1) * w + x) as usize;
                let width = inner_w as usize;
                let stride = w as usize;
                let mut original = Vec::with_capacity((inner_w * (vert - 3)) as usize);
                for row in 0..(vert - 3) as usize {
                    let i = offset + row * stride;
                    original.extend_from_slice(&pixels[i..i + width]);
                }
                arrival::Strip {
                    offset,
                    width,
                    stride,
                    original,
                }
            });
        Some(Self {
            bits: bits.cast::<u32>(),
            strip,
            _selection: selected,
            _bitmap: bitmap,
            memory,
            size: SIZE { cx: w, cy: h },
        })
    }
}

struct Surface<'a> {
    pixels: &'a mut [u32],
    stride: i32,
}
// Signed distance to the curved corners at each pixel centre.
fn distance(r: RECT, x: i32, y: i32, radius: i32) -> f32 {
    let dx = (r.left + radius - x - 1).max(x - r.right + radius);
    let dy = (r.top + radius - y - 1).max(y - r.bottom + radius);
    let (a, b) = (dx as f32 + 0.5, dy as f32 + 0.5);
    if dx < 0 || dy < 0 {
        return a.max(b) - radius as f32;
    }
    (a * a + b * b).sqrt() - radius as f32
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let n = (t.clamp(0., 1.) * 256.).round() as u32;
    let m = 256 - n;
    let rb = (((a & 0xff00ff) * m + (b & 0xff00ff) * n) >> 8) & 0xff00ff;
    let g = (((a & 0x00ff00) * m + (b & 0x00ff00) * n) >> 8) & 0x00ff00;
    rb | g
}
impl Surface<'_> {
    fn card(&mut self, r: RECT, radius: i32, pad: i32, style: Style<'_>) {
        let edge = (style.scale as f32 * 0.8).max(1.);
        for (y, row) in self
            .pixels
            .chunks_exact_mut(self.stride as usize)
            .enumerate()
        {
            for (x, pixel) in row.iter_mut().enumerate() {
                let d = distance(r, x as _, y as _, radius);
                let base = if style.paper {
                    let u = (x as i32 - r.left) as f32 / style.scale as f32;
                    let v = (r.bottom - y as i32) as f32 / style.scale as f32;
                    if u >= 5. && u < 6.0 {
                        mix(style.border, 0xba5741, 0.41)
                    } else if v < 3.0 {
                        mix(style.surface, style.border, 0.40)
                    } else {
                        style.surface
                    }
                } else if style.wash.is_some() {
                    *pixel & 0xffffff
                } else {
                    style.surface
                };
                *pixel = if d < -edge - 0.5 {
                    0xff000000 | base
                } else {
                    let shadow_dist = distance(r, x as _, y as i32 - pad / 5, radius);
                    let falloff = (1. - shadow_dist / (pad as f32 * 0.8)).clamp(0., 1.);
                    let opacity = 0.19 * falloff * falloff;
                    let a = (0.5 - d).clamp(0., 1.);
                    let alpha = a + opacity * (1. - a);
                    let ink = mix(base, style.border, d + edge + 0.5);
                    (((alpha * 255.).round() as u32) << 24) | mix(mix(0, 0x122337, opacity), ink, a)
                };
            }
        }
    }
    fn cap(&mut self, r: RECT, radius: i32, style: Style<'_>) {
        let border = mix(style.key_bg, style.border, 0.36);
        let edge = (style.scale as f32 * 0.6).max(1.);
        for y in r.top..r.bottom {
            for x in r.left..r.right {
                let d = distance(r, x, y, radius);
                let key = if style.paper {
                    let h = (r.bottom - r.top) as f32;
                    let t = (y - r.top) as f32 / h;
                    if t > 0.84 {
                        mix(style.key_bg, style.border, 0.48)
                    } else {
                        mix(style.key_bg, 0xfffdf1, 0.53 * (1. - t))
                    }
                } else {
                    style.key_bg
                };
                let c = mix(key, border, d + edge + 0.5);
                let dst = &mut self.pixels[(y * self.stride + x) as usize];
                *dst = 0xff000000 | mix(*dst & 0xffffff, c, 0.5 - d);
            }
        }
    }
}
