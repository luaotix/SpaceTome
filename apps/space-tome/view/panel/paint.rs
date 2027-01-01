//! Anti-aliased panel surfaces and transparent symbols. The panel owns the
//! GDI+ session and all graphics contexts are local to the current paint.
use super::*;
use space_platform::gdiplus::Path;
use space_theme::Finish;
use windows_sys::Win32::Graphics::GdiPlus as gp;

pub(super) fn pin(
    c: &Canvas,
    skin: space_theme::Palette,
    x: i32,
    y: i32,
    size: f32,
    pinned: bool,
    hot: bool,
) {
    if let Some(g) = c.graphics() {
        g.pin(
            (x as f32, y as f32),
            c.s as f32,
            size,
            pinned,
            if pinned || hot {
                skin.strong
            } else {
                skin.soft
            },
        );
    }
}

impl Canvas {
    /// Light and rim use the local bounds, including during a partial repaint.
    pub(in crate::view) fn finish(&self, area: Box2, material: Finish, radius: i32) {
        if !self.visible(area) {
            return;
        }
        if material == Finish::Maple && radius == 0 {
            space_platform::gdi::texture(self.dc, area.rect(self.s), Finish::veneer());
            return;
        }
        let (top, bottom) = material.edges();
        let r = area.rect(self.s);
        let px = (radius as f64 * self.s).round() as i32;
        if space_platform::gdi::bevel(self.dc, r, material.mesh(), (top, bottom), px) {
            return;
        }
        self.plate_pixels(area, Some(bottom), top, bottom, radius);
        space_platform::gdi::gradient(self.dc, r, material.mesh(), px);
    }
    pub(in crate::view) fn keycap(&self, area: Box2, material: Finish, radius: i32) {
        let Box2(x, y, w, h) = area;
        self.overlay(Box2(x + 1, y + 2, w, h), 0x633211, radius, 0.19);
        self.finish(area, material, radius);
    }
    /// Pressed segments sit in the rail. Unselected keys cast a short shadow.
    pub(super) fn press_key(&self, area: Box2, selected: bool, hot: bool, radius: i32) {
        if selected {
            self.finish(area, Finish::Mint, radius);
            self.plate_pixels(area, None, 0x628b7b, 0xf9ffea, radius);
        } else {
            self.keycap(
                area,
                if hot { Finish::Amber } else { Finish::Ivory },
                radius,
            );
        }
    }
    pub(super) fn slide_switch(&self, x: i32, y: i32, on: bool, active: u32) {
        self.finish(Box2(x - 2, y - 1, 41, 23), Finish::Inset, 11);
        self.surface(
            Box2(x, y + 1, 37, 19),
            if on { active } else { 0x998469 },
            9,
        );
        let thumb = x + if on { 17 } else { 0 };
        self.keycap(Box2(thumb, y, 20, 20), Finish::Ivory, 10);
        for dx in [7, 10, 13] {
            self.surface(Box2(thumb + dx, y + 6, 1, 8), 0xc4a47f, 0);
        }
    }
    pub(in crate::view) fn ring(&self, x: i32, y: i32) {
        for cx in [x - 11, x + 11] {
            self.plate(Box2(cx - 5, y - 5, 10, 11), 0x966347, 0xfdf3cd, 5);
        }
        self.keycap(Box2(x - 14, y - 4, 28, 8), Finish::Brass, 4);
    }
    pub(in crate::view) fn graph_paper(&self, area: Box2) {
        if !self.visible(area) {
            return;
        }
        let Box2(x, y, w, h) = area;
        self.surface(area, 0xfffbef, 0);
        for i in (0..w).step_by(15) {
            self.surface(Box2(x + i, y, 1, h), 0xd8e3d7, 0);
        }
        for j in (0..h).step_by(15) {
            self.surface(Box2(x, y + j, w, 1), 0xd8e3d7, 0);
        }
    }
    pub(super) fn instrument(&self, width: i32, height: i32, header: i32, bar: u32) {
        self.finish(Box2(0, 0, width + 1, height + 1), Finish::Maple, 0);
        self.plate(Box2(5, 0, width - 10, height - 5), 0xecd5b2, 0xb6885e, 8);
        self.surface(Box2(5, 0, width - 10, header), bar, 6);
    }
    pub(super) fn screws(&self, width: i32, y: i32) {
        for x in [6, width - 13] {
            self.finish(Box2(x, y - 3, 7, 7), Finish::Brass, 4);
            self.surface(Box2(x + 2, y, 3, 1), 0x65361f, 0);
        }
    }
    pub(super) fn visible(&self, area: Box2) -> bool {
        self.dc != 0 && unsafe { RectVisible(self.dc, &area.rect(self.s)) != 0 }
    }
    pub(super) fn surface(&self, area: Box2, color: u32, radius: i32) {
        self.overlay(area, color, radius, 1.);
    }
    pub(super) fn overlay(&self, area: Box2, color: u32, radius: i32, opacity: f64) {
        if opacity <= 0. {
            return;
        }
        if !self.visible(area) {
            return;
        }
        if radius == 0 && opacity >= 1. {
            // At 125/150% two adjacent dividers used to alternate between
            // one and two pixels depending on their fractional origin.
            let mut r = area.rect(self.s);
            if area.2 == 1 {
                r.right = r.left + 1;
            }
            if area.3 == 1 {
                r.bottom = r.top + 1;
            }
            unsafe {
                self.fill(&r, color);
            }
            return;
        }
        if opacity >= 1.
            && area.2 > 130
            && area.3 >= 32
            && self.plate_pixels(area, Some(color), color, color, radius)
        {
            return;
        }
        let r = area.rect(self.s);
        let (x, y) = (r.left as f32 - 0.5, r.top as f32 - 0.5);
        let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let d = (2. * radius as f32 * self.s as f32).min(w).min(h);
        unsafe {
            let (Some(g), Some(path)) = (self.graphics(), Path::new()) else {
                self.block(area, color, radius);
                return;
            };
            for (a, b, start) in [
                (x, y, 180.),
                (x + w - d, y, 270.),
                (x + w - d, y + h - d, 0.),
                (x, y + h - d, 90.),
            ] {
                gp::GdipAddPathArc(path.raw(), a, b, d, d, start, 90.);
            }
            gp::GdipClosePathFigure(path.raw());
            let alpha = (opacity.clamp(0., 1.) * 255.).round() as u32;
            gp::GdipSetSolidFillColor(g.brush(), (alpha << 24) | color);
            gp::GdipFillPath(g.graphics(), g.brush(), path.raw());
        }
    }
}

const ICON_SIZE: usize = 128;
const ICON_COUNT: usize = 10;
// Preserve transparency over gradients, badges and hover backgrounds.
pub(super) fn symbol(c: &Canvas, index: usize, area: Box2, paper: u32) {
    if !c.visible(area) {
        return;
    }
    static DATA: OnceLock<Vec<u8>> = OnceLock::new();
    let src = DATA.get_or_init(|| {
        let image = space_theme::Raster::decode(include_bytes!("art.webp"));
        assert_eq!(
            (image.width, image.height, image.channels),
            (ICON_SIZE * ICON_COUNT, ICON_SIZE, 4)
        );
        image.data
    });
    let mut pixels = Vec::with_capacity(ICON_SIZE * ICON_SIZE);
    let first = index * ICON_SIZE * 4;
    for line in src.chunks_exact(ICON_SIZE * ICON_COUNT * 4) {
        for px in line[first..first + ICON_SIZE * 4].chunks_exact(4) {
            pixels.push(u32::from_be_bytes([px[3], px[0], px[1], px[2]]));
        }
    }
    if c.graphics()
        .is_some_and(|g| g.symbol(&mut pixels, ICON_SIZE as i32, area.rect(c.s)))
    {
        return;
    }
    // If this HDC cannot use GDI+, retain the solid-colour fallback.
    for px in &mut pixels {
        let alpha = *px >> 24;
        let channel = |shift: u32| {
            ((((*px >> shift) & 255) * alpha + ((paper >> shift) & 255) * (255 - alpha) + 127)
                / 255)
                << shift
        };
        *px = channel(16) | channel(8) | channel(0);
    }
    raster(c, area, ICON_SIZE, ICON_SIZE, &pixels);
}
pub(super) fn raster(c: &Canvas, area: Box2, width: usize, height: usize, pixels: &[u32]) {
    assert_eq!(pixels.len(), width * height);
    unsafe {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        info.bmiHeader.biWidth = width as i32;
        info.bmiHeader.biHeight = -(height as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let r = area.rect(c.s);
        StretchDIBits(
            c.dc,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            0,
            0,
            width as i32,
            height as i32,
            pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}
