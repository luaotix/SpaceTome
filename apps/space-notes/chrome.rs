//! The SpaceNotes artwork is drawn on a 20-unit canvas. Keep paths in
//! those units and let GDI+ apply the per-monitor scale, including pen widths.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus as gp;

pub const SHEET: u32 = 0xe5e9f0;
pub const TILE: u32 = 0xc4d7e3;
pub const HOVER: u32 = 0xd6e1eb;
pub const INK: u32 = 0x46566a;
pub const FROST: u32 = 0xe9f2f6;
pub const LINE: u32 = 0xb2bece;
pub const ACCENT: u32 = 0x426384;
pub const MUTED: u32 = 0x5e6f83;
pub const DANGER: u32 = 0xbf616a;
pub const TEXT: u32 = 0x2e3440;
pub const BLUE: u32 = 0x5e81ac;

pub struct Font(space_platform::gdi::Object);
impl Font {
    pub unsafe fn ui(dpi: i32, pt: f32, bold: bool) -> Self {
        // WinForms UI fonts round the em up at fractional point sizes.
        Self::pixels(
            "Microsoft YaHei UI",
            (dpi as f32 * pt / 72.).ceil() as i32,
            bold,
        )
    }
    pub unsafe fn new(family: &str, dpi: i32, pt: f32, bold: bool) -> Self {
        Self::pixels(family, (dpi as f32 * pt / 72.).round() as i32, bold)
    }
    unsafe fn pixels(family: &str, height: i32, bold: bool) -> Self {
        Self(space_platform::gdi::Object::from_raw(CreateFontW(
            -height.max(1),
            0,
            0,
            0,
            if bold { 700 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide(family).as_ptr(),
        )))
    }
    pub fn raw(&self) -> HFONT {
        self.0.raw()
    }
    pub fn into_raw(self) -> HFONT {
        self.0.into_raw()
    }
}

pub struct Fonts {
    pub normal: Font,
    pub strong: Font,
    pub numbers: Font,
}
impl Fonts {
    pub unsafe fn new(dpi: i32) -> Self {
        Self {
            normal: Font::ui(dpi, 9.5, false),
            strong: Font::ui(dpi, 9.5, true),
            numbers: Font::new("Consolas", dpi, 9., false),
        }
    }
}
pub unsafe fn measure(dc: HDC, font: HFONT, value: &str) -> SIZE {
    let old = SelectObject(dc, font);
    let data = wide(value);
    let mut size = zeroed();
    GetTextExtentPoint32W(dc, data.as_ptr(), (data.len() - 1) as i32, &mut size);
    SelectObject(dc, old);
    size
}
pub unsafe fn words(dc: HDC, font: HFONT, mut r: RECT, value: &str, color: u32, flags: u32) {
    let old = SelectObject(dc, font);
    SetTextColor(dc, rgb(color));
    DrawTextW(
        dc,
        wide(value).as_mut_ptr(),
        -1,
        &mut r,
        flags | DT_NOPREFIX,
    );
    SelectObject(dc, old);
}
pub unsafe fn center(dc: HDC, font: HFONT, r: RECT, value: &str, color: u32) {
    words(
        dc,
        font,
        r,
        value,
        color,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    )
}
pub fn area(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
pub fn inside(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
/// Keep the menu's native row height and the space reserved for check marks.
pub unsafe fn paper_menu(dc: HDC, r: RECT, hot: bool, unit: impl Fn(i32) -> i32) {
    use space_theme::Finish;
    let Some(p) = crate::skin::controls().filter(|p| p.tactile()) else {
        return;
    };
    let x = r.left + unit(5);
    let px = unit(1).max(1);
    fill(dc, area(x, r.top, x + px, r.bottom), 0xd99c85);
    fill(dc, area(x + px, r.bottom - px, r.right, r.bottom), p.paper);
    if hot {
        finish(
            dc,
            area(x + px, r.top + px, r.right - unit(3), r.bottom - px),
            Finish::Mint,
            unit(5),
        );
    }
}

pub unsafe fn finish(dc: HDC, r: RECT, material: space_theme::Finish, radius: i32) {
    if space_platform::gdi::bevel(dc, r, material.mesh(), material.edges(), radius) {
        return;
    }
    let (_, edge) = material.edges();
    if let Some(v) = Vector::new(dc) {
        v.rounded(r, radius as f32, edge, None);
    }
    space_platform::gdi::gradient(dc, r, material.mesh(), radius);
}
pub unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    SetDCBrushColor(dc, rgb(color));
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
}

pub use space_platform::gdiplus::Startup;
use space_platform::gdiplus::{Graphics, Path as DrawingPath};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Single,
    Dual,
    Plus,
    Split,
    Swap,
    Font,
    Background,
    Clean,
    More,
    Help,
    Pin,
    Minimize,
    Previous,
    Next,
    Close,
    Check,
}

pub struct Vector(Graphics);
impl Vector {
    pub unsafe fn new(dc: HDC) -> Option<Self> {
        Graphics::new(dc).map(Self)
    }
    unsafe fn ink(&self, color: u32, width: f32) {
        gp::GdipSetPenColor(self.0.pen(), 0xff000000 | color);
        gp::GdipSetPenWidth(self.0.pen(), width);
        gp::GdipSetSolidFillColor(self.0.brush(), 0xff000000 | color);
    }
    pub unsafe fn line(&self, x: f32, y: f32, x2: f32, y2: f32, width: f32, color: u32) {
        self.ink(color, width);
        gp::GdipDrawLine(self.0.graphics(), self.0.pen(), x, y, x2, y2);
    }
    pub unsafe fn rule(&self, left: i32, right: i32, y: i32, color: u32) {
        gp::GdipSetPenStartCap(self.0.pen(), gp::LineCapFlat);
        gp::GdipSetPenEndCap(self.0.pen(), gp::LineCapFlat);
        self.line(left as f32, y as f32, right as f32, y as f32, 1., color);
        gp::GdipSetPenStartCap(self.0.pen(), gp::LineCapRound);
        gp::GdipSetPenEndCap(self.0.pen(), gp::LineCapRound);
    }
    pub unsafe fn tint(&self, r: RECT, color: u32, alpha: u8) {
        gp::GdipSetSmoothingMode(self.0.graphics(), gp::SmoothingModeNone);
        gp::GdipSetSolidFillColor(self.0.brush(), (u32::from(alpha) << 24) | color);
        gp::GdipFillRectangleI(
            self.0.graphics(),
            self.0.brush(),
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
        );
        gp::GdipSetSmoothingMode(self.0.graphics(), gp::SmoothingModeAntiAlias);
    }
    unsafe fn path(&self, bounds: [f32; 4], radius: f32, fill: Option<u32>, border: Option<u32>) {
        self.path_with_stripe(bounds, radius, fill, border, None);
    }
    unsafe fn path_with_stripe(
        &self,
        bounds: [f32; 4],
        radius: f32,
        fill: Option<u32>,
        border: Option<u32>,
        stripe: Option<i32>,
    ) {
        let [x, y, w, h] = bounds;
        let d = (2.0 * radius).min(w).min(h);
        if d <= 0.0 {
            return;
        }
        let Some(owner) = DrawingPath::new() else {
            return;
        };
        let path = owner.raw();
        for (a, b, angle) in [
            (x, y, 180.),
            (x + w - d, y, 270.),
            (x + w - d, y + h - d, 0.),
            (x, y + h - d, 90.),
        ] {
            gp::GdipAddPathArc(path, a, b, d, d, angle, 90.);
        }
        gp::GdipClosePathFigure(path);
        if let Some(color) = fill {
            gp::GdipSetSolidFillColor(self.0.brush(), 0xff000000 | color);
            gp::GdipFillPath(self.0.graphics(), self.0.brush(), path);
        }
        if let Some(width) = stripe {
            let mut saved = 0;
            gp::GdipSaveGraphics(self.0.graphics(), &mut saved);
            gp::GdipSetClipPath(self.0.graphics(), path, gp::CombineModeIntersect);
            gp::GdipSetSolidFillColor(
                self.0.brush(),
                0xff000000 | skin::controls().map_or(0x81a1c1, |p| p.accent),
            );
            gp::GdipFillRectangle(
                self.0.graphics(),
                self.0.brush(),
                x,
                y,
                width as f32,
                h + 1.,
            );
            gp::GdipRestoreGraphics(self.0.graphics(), saved);
        }
        if let Some(color) = border {
            gp::GdipSetPenColor(self.0.pen(), 0xff000000 | color);
            gp::GdipDrawPath(self.0.graphics(), self.0.pen(), path);
        }
    }
    pub unsafe fn code_box(&self, r: RECT, radius: f32, base: u32, accent: i32) {
        gp::GdipSetPenWidth(self.0.pen(), 1.);
        self.path_with_stripe(
            [
                r.left as f32,
                r.top as f32,
                (r.right - r.left - 1) as f32,
                (r.bottom - r.top - 1) as f32,
            ],
            radius,
            Some(canvas::blend(base, skin::page_color(0x4c566a), 0.08)),
            Some(canvas::blend(base, skin::page_color(0x4c566a), 0.24)),
            Some(accent),
        );
    }
    pub unsafe fn rounded(&self, r: RECT, radius: f32, fill: u32, border: Option<u32>) {
        gp::GdipSetPenWidth(self.0.pen(), 1.);
        let edge = i32::from(border.is_some());
        self.path(
            [
                r.left as f32,
                r.top as f32,
                (r.right - r.left - edge) as f32,
                (r.bottom - r.top - edge) as f32,
            ],
            radius,
            Some(fill),
            border,
        );
    }
    pub unsafe fn outline(&self, r: RECT, radius: f32, color: u32) {
        gp::GdipSetPenWidth(self.0.pen(), 1.);
        self.path(
            [
                r.left as f32,
                r.top as f32,
                (r.right - r.left - 1) as f32,
                (r.bottom - r.top - 1) as f32,
            ],
            radius,
            None,
            Some(color),
        );
    }
    pub unsafe fn field(&self, r: RECT, radius: f32, edge: u32) {
        gp::GdipSetPenWidth(self.0.pen(), 1.);
        self.path(
            [
                r.left as f32 + 0.5,
                r.top as f32 + 0.5,
                (r.right - r.left - 1) as f32,
                (r.bottom - r.top - 1) as f32,
            ],
            radius,
            Some(skin::ui().frost),
            Some(edge),
        );
    }
    pub unsafe fn diamond(&self, x: f32, y: f32, radius: f32) {
        let points = [
            (x, y - radius),
            (x + radius, y),
            (x, y + radius),
            (x - radius, y),
        ]
        .map(|(x, y)| gp::PointF { X: x, Y: y });
        self.ink(
            skin::controls().map_or(0xd08770, |p| p.warning(0xd08770)),
            1.,
        );
        gp::GdipFillPolygon2(self.0.graphics(), self.0.brush(), points.as_ptr(), 4);
    }
    pub unsafe fn tile(&self, r: RECT, u: f32, color: u32) {
        self.path(
            [
                r.left as f32 + 2. * u,
                r.top as f32 + 4. * u,
                (r.right - r.left) as f32 - 4. * u,
                (r.bottom - r.top) as f32 - 8. * u,
            ],
            5. * u,
            Some(color),
            None,
        );
    }
    pub unsafe fn badge(&self, r: RECT, u: f32) {
        let x = r.right as f32 - 9. * u;
        let y = r.top as f32 + 5. * u;
        self.ink(skin::ui().danger, u);
        gp::GdipFillEllipse(self.0.graphics(), self.0.brush(), x, y, 5. * u, 5. * u);
        self.ink(skin::ui().sheet, u);
        gp::GdipDrawEllipse(self.0.graphics(), self.0.pen(), x, y, 5. * u, 5. * u);
    }
    pub unsafe fn glyph(&self, r: RECT, u: f32, glyph: Glyph, color: u32, active: bool) {
        let g = self.0.graphics();
        let pen = self.0.pen();
        let prepend = gp::MatrixOrderPrepend;
        let cx = (r.left + r.right) as f32 / 2.;
        let cy = (r.top + r.bottom) as f32 / 2.;
        gp::GdipTranslateWorldTransform(g, cx, cy, prepend);
        gp::GdipScaleWorldTransform(g, u, u, prepend);
        if glyph == Glyph::Pin && !active {
            gp::GdipRotateWorldTransform(g, 35., prepend);
        }
        gp::GdipTranslateWorldTransform(g, -10., -10., prepend);
        self.ink(color, 1.5);
        let line = |x, y, a, b| {
            gp::GdipDrawLine(g, pen, x, y, a, b);
        };
        let lines = |points: &[(f32, f32)]| {
            let mut pts = [gp::PointF { X: 0., Y: 0. }; 7];
            for (pt, &(x, y)) in pts.iter_mut().zip(points) {
                *pt = gp::PointF { X: x, Y: y };
            }
            gp::GdipDrawLines(g, pen, pts.as_ptr(), points.len().min(pts.len()) as i32);
        };
        match glyph {
            Glyph::Single | Glyph::Dual => {
                self.path([2., 2., 16., 16.], 2., None, Some(color));
                if glyph == Glyph::Dual {
                    line(10., 3., 10., 17.)
                } else {
                    line(6., 7., 14., 7.);
                    line(6., 11., 11., 11.);
                }
            }
            Glyph::Plus => {
                line(4., 10., 16., 10.);
                line(10., 4., 10., 16.);
            }
            Glyph::Split => {
                for x in [2., 11.5] {
                    self.path([x, 3., 6.5, 14.], 1.5, None, Some(color));
                }
            }
            Glyph::Swap => {
                line(3., 6., 17., 6.);
                line(13., 2., 17., 6.);
                line(3., 14., 17., 14.);
                line(3., 14., 7., 18.);
            }
            Glyph::Font => {
                let x = (r.right - r.left) as f32 / (2. * u) + 1.;
                lines(&[(x - 3., 9.), (x, 12.), (x + 3., 9.)]);
            }
            Glyph::Background => {
                gp::GdipDrawEllipse(g, pen, 3., 3., 14., 14.);
                gp::GdipFillPie(g, self.0.brush(), 3., 3., 14., 14., 90., 180.);
            }
            Glyph::Clean => {
                lines(&[
                    (3., 12.),
                    (12., 3.),
                    (18., 9.),
                    (10., 17.),
                    (8., 17.),
                    (3., 12.),
                ]);
                line(7., 8., 13., 14.);
                line(9., 17., 18., 17.);
            }
            Glyph::More => {
                for x in [3.7, 8.7, 13.7] {
                    gp::GdipFillEllipse(g, self.0.brush(), x, 8.7, 2.6, 2.6);
                }
            }
            Glyph::Help => {
                if let Some(path) = DrawingPath::new() {
                    let p = path.raw();
                    gp::GdipAddPathArc(p, 6.5, 3.8, 7., 6.4, 185., 220.);
                    gp::GdipAddPathLine(p, 10., 10.8, 10., 12.4);
                    gp::GdipDrawPath(g, pen, p);
                }
                gp::GdipFillEllipse(g, self.0.brush(), 8.8, 14.8, 2.4, 2.4);
            }
            Glyph::Pin => {
                line(5., 3., 15., 3.);
                lines(&[
                    (7., 3.),
                    (7., 9.),
                    (4., 13.),
                    (16., 13.),
                    (13., 9.),
                    (13., 3.),
                ]);
                line(10., 13., 10., 18.);
            }
            Glyph::Minimize => line(4., 13., 16., 13.),
            Glyph::Previous => lines(&[(5., 12.), (10., 7.), (15., 12.)]),
            Glyph::Next => lines(&[(5., 8.), (10., 13.), (15., 8.)]),
            Glyph::Close => {
                line(6., 6., 14., 14.);
                line(14., 6., 6., 14.);
            }
            Glyph::Check => lines(&[(6., 10.), (9., 13.), (15., 6.)]),
        }
        gp::GdipResetWorldTransform(g);
    }
}
