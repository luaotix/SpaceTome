//! Per-frame GDI resources. Zero DC requests the same hit regions without pixels.
use super::*;
use space_platform::gdi::Selection;
use space_platform::gdiplus::Path;
use std::collections::BTreeMap;
use windows_sys::Win32::Graphics::GdiPlus as gp;
pub(super) struct Canvas {
    palette: space_theme::Palette,
    pub(super) dc: HDC,
    pub(super) s: f64,
    pub(super) style: Typography,
    fonts: BTreeMap<(i32, bool, bool, bool), Object>,
    pub(super) hits: Vec<(B, Op)>,
    hot: Option<Op>,
}
impl Canvas {
    pub(super) fn new(
        dc: HDC,
        s: f64,
        style: Typography,
        palette: space_theme::Palette,
        hot: Option<Op>,
    ) -> Self {
        Self {
            dc,
            s,
            style,
            palette,
            fonts: BTreeMap::new(),
            hits: vec![],
            hot,
        }
    }
    pub(super) fn tone(&self, c: u32) -> u32 {
        let p = self.palette;
        match c {
            WHITE => p.card,
            LIGHT | PANEL => p.field,
            INK => p.ink,
            MUTED => p.soft,
            SELECT => p.selected,
            TEAL => p.strong,
            RULE => p.line,
            PRIMARY => p.accent,
            ON_PRIMARY => p.on_accent(),
            HOVER => p.hover,
            BAR => p.bar,
            AMBER => p.warning(0xba741e),
            LINK => p.blue,
            DANGER => p.danger_fill(),
            ALERT => p.danger(0xb54d32),
            RIM => p.rim,
            _ => c,
        }
    }
    pub(super) fn finish(&self, b: B, surface: Finish, radius: i32) {
        if self.dc == 0 {
            return;
        }
        if surface == Finish::Maple && radius == 0 {
            space_platform::gdi::texture(self.dc, b.rect(self.s), Finish::veneer());
            return;
        }
        let r = b.rect(self.s);
        let px = (self.s * radius as f64).round() as i32;
        if !space_platform::gdi::bevel(self.dc, r, surface.mesh(), surface.edges(), px) {
            self.rect(b, surface.edges().1, radius);
            space_platform::gdi::gradient(self.dc, r, surface.mesh(), px);
        }
    }
    pub(super) fn rect(&self, b: B, color: u32, r: i32) {
        if self.dc == 0 || b.2 <= 0 || b.3 <= 0 {
            return;
        }
        unsafe {
            if r == 0 {
                let fill = Object::solid(rgb(self.tone(color)));
                FillRect(self.dc, &b.rect(self.s), fill.raw());
                return;
            }
            let (Some(g), Some(path)) = (Graphics::new(self.dc), Path::new()) else {
                return;
            };
            let k = self.s as f32;
            let (x, y, w, h) = (
                b.0 as f32 * k,
                b.1 as f32 * k,
                b.2 as f32 * k,
                b.3 as f32 * k,
            );
            let d = (2 * r).min(b.2).min(b.3) as f32 * k;
            for (a, b, start) in [
                (x, y, 180.),
                (x + w - d, y, 270.),
                (x + w - d, y + h - d, 0.),
                (x, y + h - d, 90.),
            ] {
                gp::GdipAddPathArc(path.raw(), a, b, d, d, start, 90.);
            }
            gp::GdipClosePathFigure(path.raw());
            gp::GdipSetSolidFillColor(g.brush(), 0xff000000 | self.tone(color));
            gp::GdipFillPath(g.graphics(), g.brush(), path.raw());
        }
    }
    pub(super) fn border(&self, b: B, bg: u32, line: u32, r: i32) {
        self.rect(b, line, r);
        self.rect(B(b.0 + 1, b.1 + 1, b.2 - 2, b.3 - 2), bg, r - 1);
    }
    pub(super) fn label(
        &mut self,
        b: B,
        text: &str,
        size: i32,
        color: u32,
        bold: bool,
        align: u32,
    ) {
        if self.dc == 0 || b.2 <= 0 || text.is_empty() {
            return;
        }
        let symbol = size < 0;
        let digits = !symbol
            && text
                .bytes()
                .all(|v| v.is_ascii_digit() || b":./ ".contains(&v));
        let size = if symbol {
            size.abs()
        } else {
            self.style.size(size)
        };
        self.paint_label(b, text, (size, bold, symbol, digits), color, align);
    }
    fn text_width(&mut self, units: &[u16], px: i32, bold: bool, digits: bool) -> Option<i32> {
        let font = self
            .fonts
            .entry((px, bold, false, digits))
            .or_insert_with(|| self.style.font(self.s, px, bold, digits));
        let mut measured: SIZE = unsafe { zeroed() };
        unsafe {
            let _selected = Selection::select(self.dc, font.raw());
            (GetTextExtentPoint32W(
                self.dc,
                units.as_ptr(),
                (units.len() - 1) as i32,
                &mut measured,
            ) != 0)
                .then_some(measured.cx)
        }
    }
    pub(super) fn count_width(&mut self, text: &str) -> i32 {
        if self.dc == 0 {
            return 0;
        }
        let px = self.style.size(12);
        self.text_width(&wide(text), px, false, true)
            .map_or(px * text.len() as i32, |v| {
                (v as f64 / self.s).ceil() as i32 + 2
            })
    }
    // Only compact controls reduce the chosen UI size. Measure the actual
    // face at this DPI; never shrink list text or the user's editor font.
    pub(super) fn fit(&mut self, b: B, text: &str, size: i32, color: u32, bold: bool, align: u32) {
        if self.dc == 0 || b.2 <= 0 || text.is_empty() {
            return;
        }
        let mut px = self.style.size(size);
        let rect = b.rect(self.s);
        let units = wide(text);
        while px > 12
            && self
                .text_width(&units, px, bold, false)
                .is_some_and(|width| width > rect.right - rect.left - 2)
        {
            px -= 1;
        }
        self.paint_label(b, text, (px, bold, false, false), color, align);
    }
    fn paint_label(
        &mut self,
        b: B,
        text: &str,
        key: (i32, bool, bool, bool),
        color: u32,
        align: u32,
    ) {
        let (size, bold, symbol, digits) = key;
        let s = self.s;
        unsafe {
            let font = self.fonts.entry(key).or_insert_with(|| {
                if symbol {
                    Object::from_raw(CreateFontW(
                        -(s * size.abs() as f64).round().max(1.) as i32,
                        0,
                        0,
                        0,
                        400,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET.into(),
                        0,
                        0,
                        CLEARTYPE_QUALITY.into(),
                        0,
                        w!("Segoe MDL2 Assets"),
                    ))
                } else {
                    self.style.font(s, size, bold, digits)
                }
            });
            let _select = Selection::select(self.dc, font.raw());
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, rgb(self.tone(color)));
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut b.rect(s),
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
            );
        }
    }
    pub(super) fn prose(&self, b: B, text: &str, size: i32, color: u32, flags: u32) {
        if self.dc == 0 || b.2 <= 0 || b.3 <= 0 || text.is_empty() {
            return;
        }
        let font = self.style.font(self.s, size, false, false);
        unsafe {
            let _select = Selection::select(self.dc, font.raw());
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, rgb(self.tone(color)));
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut b.rect(self.s),
                DT_NOPREFIX | DT_END_ELLIPSIS | flags,
            );
        }
    }
    pub(super) fn paragraph(&self, b: B, text: &str, base: i32, color: u32) {
        self.prose(b, text, self.style.size(base), color, DT_WORDBREAK);
    }
    pub(super) fn reading(&self, b: B, text: &str) {
        self.prose(b, text, self.style.reading, INK, DT_SINGLELINE | DT_VCENTER);
    }
    pub(super) fn text(&mut self, b: B, t: &str, px: i32, c: u32, bold: bool) {
        self.label(b, t, px, c, bold, DT_LEFT);
    }
    pub(super) fn center(&mut self, b: B, t: &str, px: i32, c: u32, bold: bool) {
        self.label(b, t, px, c, bold, DT_CENTER);
    }
    pub(super) fn icon(&mut self, b: B, t: &str, size: i32, color: u32) {
        self.center(b, t, -size, color, false);
    }
    pub(super) fn hit(&mut self, b: B, op: Op) -> bool {
        self.hits.push((b, op));
        self.hot == Some(op)
    }
    pub(super) fn drawer(&self, x: i32, y: i32, radius: i32) {
        if self.dc == 0 {
            return;
        }
        if let Some(g) = unsafe { Graphics::new(self.dc) } {
            let k = self.s as f32;
            view::wenxia::drawer(
                &g,
                self.palette,
                (x as f32 * k).round(),
                (y as f32 * k).round(),
                radius as f32 * k,
                None,
            );
        }
    }

    pub(super) fn label_badge(&mut self, b: B, badge: space_core::snippets::Badge, surface: u32) {
        if self.dc == 0 {
            return;
        }
        let (ink, tile) = view::wenxia::colors(self.palette, badge);
        self.rect(b, tile, b.2 / 4);
        self.icon(
            B(b.0 - 1, b.1 - 1, b.2, b.3),
            badge.glyph(),
            (b.2 * 3 + 2) / 5,
            ink,
        );
        if let Some(g) = unsafe { Graphics::new(self.dc) } {
            let r = b.rect(self.s);
            let edge = (r.right - r.left) as f32;
            view::wenxia::drawer(
                &g,
                self.palette,
                (r.right as f32 - edge * 0.105).round(),
                (r.bottom as f32 - edge * 0.13).round(),
                (edge * 0.245).max(5.5),
                Some(self.tone(surface)),
            );
        }
    }

    pub(super) fn window_pin(&mut self, b: B, pinned: bool) {
        let hot = self.hit(b, Op::Pin);
        if self.dc == 0 {
            return;
        }
        if hot {
            self.rect(b, HOVER, 7);
        }
        if let Some(g) = unsafe { Graphics::new(self.dc) } {
            let ink = if pinned || hot {
                self.palette.strong
            } else {
                self.palette.soft
            };
            g.pin(
                ((b.0 + b.2 / 2) as f32, (b.1 + b.3 / 2) as f32),
                self.s as f32,
                1.,
                pinned,
                ink,
            );
        }
    }
    pub(super) fn glyph(&mut self, area: B, op: Op, glyph: &str, color: u32) {
        if self.hit(area, op) {
            self.rect(area, if op == Op::Hide { DANGER } else { SELECT }, 7);
        }
        self.icon(area, glyph, 15, color);
    }
    pub(super) fn button(&mut self, area: B, op: Op, t: &str, main: bool) {
        let hot = self.hit(area, op);
        if self.palette.tactile() {
            self.rect(B(area.0 + 1, area.1 + 2, area.2, area.3), RULE, 8);
            self.finish(
                area,
                if main {
                    Finish::Teal
                } else if hot {
                    Finish::Mint
                } else {
                    Finish::Ivory
                },
                8,
            );
            if main && hot {
                self.rect(B(area.0 + 10, area.1 + 2, area.2 - 20, 2), SELECT, 1);
            }
        } else if main {
            self.rect(area, if hot { TEAL } else { PRIMARY }, 8);
        } else {
            self.border(area, if hot { SELECT } else { WHITE }, RULE, 8);
        }
        self.center(area, t, 14, if main { ON_PRIMARY } else { TEAL }, true);
    }
    pub(super) fn clip(&self, b: B) -> i32 {
        if self.dc == 0 {
            return 0;
        }
        unsafe {
            let r = b.rect(self.s);
            let old = SaveDC(self.dc);
            IntersectClipRect(self.dc, r.left, r.top, r.right, r.bottom);
            old
        }
    }
    pub(super) fn unclip(&self, old: i32) {
        if old != 0 {
            unsafe {
                RestoreDC(self.dc, old);
            }
        }
    }
    pub(super) fn scrollbar(&self, bar: &scroll::Bar, rail: Option<scroll::Rail>) {
        let Some(rail) = bar.visible(rail) else {
            return;
        };
        let active = bar.hover || bar.dragging();
        let B(x, y, w, h) = rail.thumb;
        if active {
            self.rect(rail.lane, RULE, 4);
        }
        let width = if active { 8 } else { 5 };
        self.rect(
            B(x + (w - width) / 2, y, width, h),
            if active { TEAL } else { MUTED },
            width / 2,
        );
    }

    pub(super) fn flow(
        &self,
        b: B,
        faces: &flow::Faces,
        text: &flow::Flow,
        skip: usize,
        paper: u32,
    ) {
        if self.dc == 0 {
            return;
        }
        let saved = self.clip(b);
        let r = b.rect(self.s);
        let paper = self.tone(paper);
        unsafe {
            for (i, line) in text.lines.iter().skip(skip).enumerate() {
                let y = r.top + (i as f64 * text.height as f64 * self.s).round() as i32;
                if y >= r.bottom {
                    break;
                }
                for run in line {
                    let s = run.style;
                    let x = r.left + run.x;
                    use crate::clip::rich::Decoration;
                    match s.decoration {
                        Decoration::Rule => {
                            let mid = y + (text.height as f64 * self.s / 2.).round() as i32;
                            let brush = Object::solid(rgb(self.tone(RIM)));
                            FillRect(
                                self.dc,
                                &RECT {
                                    left: x,
                                    top: mid,
                                    right: x + run.width,
                                    bottom: mid + self.s.round().max(1.) as i32,
                                },
                                brush.raw(),
                            );
                            continue;
                        }
                        Decoration::Chain => {
                            let side = (run.width as f64 / self.s).round() as i32;
                            self.kind_mark(
                                B(
                                    (x as f64 / self.s).round() as i32,
                                    (y as f64 / self.s).round() as i32 + (text.height - side) / 2,
                                    side,
                                    side,
                                ),
                                Kind::Link,
                                self.tone(LINK),
                            );
                            continue;
                        }
                        Decoration::None => {}
                    }
                    if let Some(color) = run.sample {
                        self.sample(
                            x,
                            y,
                            run.width,
                            (text.height as f64 * self.s).round() as i32,
                            color,
                        );
                        continue;
                    }
                    let fallback = self.tone(if s.link {
                        LINK
                    } else if s.heading {
                        TEAL
                    } else {
                        INK
                    });
                    let s = if s.code && s.fill.is_none() {
                        crate::clip::rich::Style {
                            fill: Some(crate::clip::rich::Color::solid(self.tone(SELECT))),
                            ..s
                        }
                    } else {
                        s
                    };
                    let (ink, background) = super::content::colors(s, fallback, paper);
                    if let Some(fill) = background {
                        let brush = Object::solid(rgb(fill));
                        FillRect(
                            self.dc,
                            &RECT {
                                left: x,
                                top: y,
                                right: x + run.width,
                                bottom: y + (text.height as f64 * self.s).ceil() as i32,
                            },
                            brush.raw(),
                        );
                    }
                    let _font = Selection::select(self.dc, faces.font(s));
                    SetBkMode(self.dc, TRANSPARENT as i32);
                    SetTextColor(self.dc, rgb(ink));
                    let top = y + self.s.round() as i32;
                    TextOutW(self.dc, x, top, run.text.as_ptr(), run.text.len() as i32);
                    if s.underline || s.link {
                        let brush = Object::solid(rgb(ink));
                        let under = y + (text.height as f64 * self.s).floor() as i32 - 2;
                        FillRect(
                            self.dc,
                            &RECT {
                                left: x,
                                top: under,
                                right: x + run.width,
                                bottom: under + 1,
                            },
                            brush.raw(),
                        );
                    }
                }
            }
        }
        self.unclip(saved);
    }
    pub(super) fn thumbnail(&self, b: B, image: &Pixels) {
        if self.dc == 0 {
            return;
        }
        let sx = b.2 as f64 / image.width as f64;
        let sy = b.3 as f64 / image.height as f64;
        let k = sx.min(sy);
        let width = ((image.width as f64 * k).round() as i32).max(1);
        let height = ((image.height as f64 * k).round() as i32).max(1);
        let x = b.0 + (b.2 - width) / 2;
        let y = b.1 + (b.3 - height) / 2;
        self.photo(B(x, y, width, height).rect(self.s), image, true);
    }
    pub(super) fn photo(&self, r: RECT, image: &Pixels, rounded: bool) {
        if self.dc == 0 {
            return;
        }
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = image.width;
            info.bmiHeader.biHeight = -image.height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let saved = SaveDC(self.dc);
            if rounded {
                let radius = (self.s * 18.) as i32;
                let region = Object::from_raw(CreateRoundRectRgn(
                    r.left,
                    r.top,
                    r.right + 1,
                    r.bottom + 1,
                    radius,
                    radius,
                ));
                ExtSelectClipRgn(self.dc, region.raw(), RGN_AND);
            }
            if image.transparent
                && Graphics::new(self.dc)
                    .is_some_and(|g| g.pargb(&image.bgra, image.width, image.height, r))
            {
                RestoreDC(self.dc, saved);
                return;
            }
            SetStretchBltMode(self.dc, HALFTONE);
            SetBrushOrgEx(self.dc, 0, 0, std::ptr::null_mut());
            StretchDIBits(
                self.dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                0,
                0,
                image.width,
                image.height,
                image.bgra.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            RestoreDC(self.dc, saved);
        }
    }
}
