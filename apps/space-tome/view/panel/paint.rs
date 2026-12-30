//! Anti-aliased panel surfaces and transparent symbols. The panel owns the
//! GDI+ session and all graphics contexts are local to the current paint.
use super::*;
use space_platform::gdiplus::Path;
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
    if c.dc == 0 {
        return;
    }
    let s = c.s as f32;
    let color = 0xff000000
        | if pinned || hot {
            skin.strong
        } else {
            skin.soft
        };
    // The loose pin leans to the right. An upright, solid head marks a pinned window.
    let (cos, sin) = if pinned { (1., 0.) } else { (0.8, 0.6) };
    let point = |a: f32, b: f32| {
        (
            (x as f32 + size * (cos * a - sin * b)) * s,
            (y as f32 + size * (sin * a + cos * b)) * s,
        )
    };
    let outline = [
        (-4.5, -8.),
        (4.5, -8.),
        (4.5, -6.5),
        (3.3, -6.),
        (3.8, -0.8),
        (6.4, 1.6),
        (6.4, 2.6),
        (-6.4, 2.6),
        (-6.4, 1.6),
        (-3.8, -0.8),
        (-3.3, -6.),
        (-4.5, -6.5),
    ];
    unsafe {
        let (Some(g), Some(path)) = (c.graphics(), Path::new()) else {
            return;
        };
        gp::GdipSetPenWidth(g.pen(), 1.55 * s * size.sqrt());
        gp::GdipSetPenColor(g.pen(), color);
        for pair in outline.windows(2) {
            let (x, y) = point(pair[0].0, pair[0].1);
            let (u, w) = point(pair[1].0, pair[1].1);
            gp::GdipAddPathLine(path.raw(), x, y, u, w);
        }
        gp::GdipClosePathFigure(path.raw());
        if pinned {
            gp::GdipSetSolidFillColor(g.brush(), color);
            gp::GdipFillPath(g.graphics(), g.brush(), path.raw());
        }
        gp::GdipDrawPath(g.graphics(), g.pen(), path.raw());
        let (x, y) = point(0., 2.6);
        let (u, w) = point(0., 9.);
        gp::GdipDrawLine(g.graphics(), g.pen(), x, y, u, w);
    }
}

impl Canvas {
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
