//! GDI implementation for page layout. Fonts and short text widths live
//! with the window, never with an individual frame or hit-test pass.
use super::*;
use layout::{Glyph, Surface};
use std::collections::HashMap;
mod art;

#[derive(Default)]
pub(super) struct Fonts {
    dpi: i32,
    objects: HashMap<(i32, bool), Object>,
    symbols: HashMap<i32, Object>,
    widths: HashMap<(i32, bool), HashMap<String, i32>>,
    #[cfg(test)]
    pub(super) allocations: usize,
    #[cfg(test)]
    pub(super) measurements: usize,
}

impl Fonts {
    fn scale(&mut self, dpi: i32) {
        if self.dpi != dpi {
            self.objects.clear();
            self.symbols.clear();
            self.widths.clear();
            self.dpi = dpi;
        }
    }

    fn select(&mut self, dc: HDC, size: i32, bold: bool) -> Selection {
        let f = self.objects.entry((size, bold)).or_insert_with(|| {
            #[cfg(test)]
            {
                self.allocations += 1;
            }
            unsafe { font(Viewport::pixel(self.dpi, size), bold) }
        });
        unsafe { Selection::select(dc, f.raw()) }
    }

    fn width(&mut self, dc: HDC, text: &str, size: i32, bold: bool) -> i32 {
        let key = (size, bold);
        if let Some(&width) = self.widths.get(&key).and_then(|c| c.get(text)) {
            return width;
        }
        let utf16 = wide(text);
        let selected = self.select(dc, size, bold);
        let mut sz: SIZE = unsafe { zeroed() };
        if !selected.valid()
            || unsafe { GetTextExtentPoint32W(dc, utf16.as_ptr(), utf16.len() as i32 - 1, &mut sz) }
                == 0
        {
            return 0;
        }
        #[cfg(test)]
        {
            self.measurements += 1;
        }
        let width = (sz.cx * 96 + self.dpi - 1) / self.dpi;
        // Status strings and plan names can change on every drag or key.
        if text.len() <= 256 {
            let widths = self.widths.entry(key).or_default();
            if widths.len() >= 32 {
                widths.clear();
            }
            widths.insert(text.to_owned(), width);
        }
        width
    }
}

struct Metrics<'a> {
    dc: HDC,
    fonts: &'a mut Fonts,
}
impl Surface for Metrics<'_> {
    fn measure(&mut self, text: &str, size: i32, bold: bool) -> i32 {
        self.fonts.width(self.dc, text, size, bold)
    }
}

pub(super) fn measure(
    view: &layout::View<'_>,
    viewport: Viewport,
    dc: HDC,
    fonts: &mut Fonts,
) -> Layout {
    fonts.scale(viewport.dpi);
    layout::compose(view, viewport, &mut Metrics { dc, fonts })
}

pub(super) fn render(
    view: &layout::View<'_>,
    viewport: Viewport,
    dc: HDC,
    fonts: &mut Fonts,
    icons: &icons::Ready,
    zoomed: bool,
) -> Layout {
    fonts.scale(viewport.dpi);
    let mut canvas = Canvas {
        p: Palette::get(view.state.theme),
        d: viewport.dpi,
        dc,
        fonts,
        icons,
        zoomed,
    };
    layout::compose(view, viewport, &mut canvas)
}

struct Canvas<'a> {
    p: Palette,
    dc: HDC,
    d: i32,
    fonts: &'a mut Fonts,
    icons: &'a icons::Ready,
    zoomed: bool,
}
pub(super) fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
fn r(x: i32, y: i32, w: i32, h: i32) -> R {
    R::new(x, y, w, h)
}
impl Canvas<'_> {
    fn px(&self, n: i32) -> i32 {
        Viewport::pixel(self.d, n)
    }
    fn sample(&self, x: i32, y: i32) -> u32 {
        rgb(unsafe { GetPixel(self.dc, self.px(x), self.px(y)) })
    }
}

impl Surface for Canvas<'_> {
    fn measure(&mut self, text: &str, size: i32, bold: bool) -> i32 {
        self.fonts.width(self.dc, text, size, bold)
    }
    fn fill(&self, b: R, color: u32) {
        unsafe {
            SetDCBrushColor(self.dc, rgb(color));
            FillRect(self.dc, &b.dip(self.d), GetStockObject(DC_BRUSH));
        }
    }
    fn tile(&self, b: R, c: u32, border: u32, rad: i32) {
        unsafe {
            let _pen = Selection::select(self.dc, GetStockObject(DC_PEN));
            let _brush = Selection::select(self.dc, GetStockObject(DC_BRUSH));
            SetDCBrushColor(self.dc, rgb(c));
            SetDCPenColor(self.dc, rgb(border));
            let z = b.dip(self.d);
            let n = self.px(rad * 2);
            RoundRect(self.dc, z.left, z.top, z.right, z.bottom, n, n);
        }
    }
    fn label(&mut self, b: R, text: &str, size: i32, bold: bool, color: u32, center: bool) {
        if b.w <= 0 || b.h <= 0 || text.is_empty() {
            return;
        }
        unsafe {
            let _sel = self.fonts.select(self.dc, size, bold);
            SetTextColor(self.dc, rgb(color));
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut b.dip(self.d),
                DT_NOPREFIX
                    | DT_SINGLELINE
                    | DT_END_ELLIPSIS
                    | DT_VCENTER
                    | if center { DT_CENTER } else { 0 },
            );
        }
    }
    fn paragraph(&mut self, b: R, text: &str) {
        unsafe {
            let _sel = self.fonts.select(self.dc, 14, false);
            SetTextColor(self.dc, rgb(self.p.ink));
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut b.dip(self.d),
                DT_NOPREFIX | DT_WORDBREAK | DT_END_ELLIPSIS,
            );
        }
    }
    fn focus(&self, b: R) {
        unsafe {
            DrawFocusRect(self.dc, &b.dip(self.d));
        }
    }
    fn gradient(&self, b: R, stops: space_theme::Mesh, radius: i32) {
        space_platform::gdi::gradient(self.dc, b.dip(self.d), stops, self.px(radius));
    }
    fn finish(&self, b: R, material: space_theme::Finish, radius: i32) {
        let (light, edge) = material.edges();
        if !space_platform::gdi::bevel(
            self.dc,
            b.dip(self.d),
            material.mesh(),
            (light, edge),
            self.px(radius),
        ) {
            self.tile(b, light, edge, radius);
            self.gradient(b, material.mesh(), radius);
        }
    }
    fn veneer(&self, b: R) {
        space_platform::gdi::texture(self.dc, b.dip(self.d), space_theme::Finish::veneer());
    }
    fn begin_clip(&self, b: R) {
        unsafe {
            let c = b.dip(self.d);
            SaveDC(self.dc);
            IntersectClipRect(self.dc, c.left, c.top, c.right, c.bottom);
        }
    }
    fn end_clip(&self) {
        unsafe {
            RestoreDC(self.dc, -1);
        }
    }
    fn symbol(&self, b: R, glyph: Glyph, ink: u32, sample: (i32, i32)) {
        self.glyph(b, glyph, ink, self.sample(sample.0, sample.1))
    }
    fn window_icon(&mut self, b: R, action: Act, pinned: bool, ink: u32) {
        unsafe {
            if action == Act::Pin {
                let (x, y) = b.center();
                if let Some(g) = space_platform::gdiplus::Graphics::new(self.dc) {
                    g.pin((x as f32, y as f32), self.d as f32 / 96., 1., pinned, ink);
                }
                return;
            }
            let (text, size) = match action {
                Act::Menu(Menu::Themes) => ("\u{e713}", 16),
                Act::Min => ("\u{e921}", 13),
                Act::Maximize if self.zoomed => ("\u{e923}", 13),
                Act::Maximize => ("\u{e922}", 13),
                Act::Close => ("\u{e8bb}", 13),
                _ => return,
            };
            let px = self.px(size);
            let font = self
                .fonts
                .symbols
                .entry(px)
                .or_insert_with(|| face(px, false, "Segoe MDL2 Assets"));
            let _sel = Selection::select(self.dc, font.raw());
            SetTextColor(self.dc, rgb(ink));
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut b.dip(self.d),
                DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_CENTER,
            );
        }
    }
    fn landscape(&self, b: R) {
        self.background(b)
    }
    fn overlay(&self, b: R, color: u32, alpha: u8) {
        if b.w < 1 || b.h < 1 {
            return;
        }
        let t = b.dip(self.d);
        unsafe {
            if let Some(layer) = Layer::new(self.dc, 1, 1) {
                SetPixelV(layer.raw(), 0, 0, rgb(color));
                AlphaBlend(
                    self.dc,
                    t.left,
                    t.top,
                    t.right - t.left,
                    t.bottom - t.top,
                    layer.raw(),
                    0,
                    0,
                    1,
                    1,
                    BLENDFUNCTION {
                        BlendOp: 0,
                        BlendFlags: 0,
                        SourceConstantAlpha: alpha,
                        AlphaFormat: 0,
                    },
                );
            }
        }
    }
    fn icon(&mut self, x: i32, y: i32, size: i32, path: &str, exe: &str) {
        if let Some(Some(value)) = self.icons.get(path) {
            let icon = value.raw();
            unsafe {
                DrawIconEx(
                    self.dc,
                    self.px(x),
                    self.px(y),
                    icon,
                    self.px(size),
                    self.px(size),
                    0,
                    0,
                    DI_NORMAL,
                );
            }
            return;
        }
        let fallback = match exe {
            "Obsidian" => Some(Glyph::Note),
            "浏览器" => Some(Glyph::Browser),
            "便笺" | "SpaceNotes.exe" => Some(Glyph::Paper),
            _ => None,
        };
        if let Some(symbol) = fallback {
            self.glyph(
                r(x, y, size, size),
                symbol,
                self.p.ink,
                self.sample(x + size / 2, y + size / 2),
            );
            return;
        }
        let col = self.p.strong;
        self.tile(r(x, y, size, size), col, col, 5);
        self.label(
            r(x, y, size, size),
            &exe.chars().take(1).collect::<String>(),
            (size * 2 / 3).max(11),
            true,
            self.p.on_accent(),
            true,
        )
    }
}
