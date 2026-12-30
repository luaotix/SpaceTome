use super::*;
use space_theme::icons::{Brand, Role, Style as IconStyle};
use windows_sys::Win32::Graphics::GdiPlus as gp;

pub(crate) fn blend(a: u32, b: u32, t: f64) -> u32 {
    let ch = |shift: u32| {
        let x = f64::from((a >> shift) & 255);
        let y = f64::from((b >> shift) & 255);
        (x + (y - x) * t).round() as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

// The backdrop is a small, bounded texture. Keep the native edit on a solid
// patch of exactly the same colour as its parent, including at fractional DPI.
thread_local! {
    static BACKDROPS: RefCell<[Option<(space_theme::Art,buffer::Dib)>;5]>=const{RefCell::new([const{None};5])};
}
pub(in super::super) fn release() {
    BACKDROPS.with(|v| v.replace(Default::default()));
    landscape::release();
}
pub(super) fn wash(c: &Canvas, area: Box2, key: space_theme::Art, slot: usize) {
    if !c.visible(area) {
        return;
    }
    const W: usize = 224;
    const H: usize = 144;
    let Some(colors) = key.backdrop(slot == 2) else {
        return;
    };
    let texture = || {
        let mut image = Vec::with_capacity(W * H);
        let glass = key == space_theme::Art::Frost;
        for iy in 0..H {
            let y = iy as f64 / H as f64;
            for ix in 0..W {
                let x = ix as f64 / W as f64;
                let mut v = colors[0];
                for (i, (u, t, a, b)) in [
                    (0.04, 0.13, 0.54, 0.92),
                    (0.89, 0.15, 0.55, 0.95),
                    (0.40, 0.58, 0.78, 0.67),
                    (0.77, 1.08, 0.69, 0.51),
                ]
                .into_iter()
                .enumerate()
                {
                    let q = (1. - ((x - u) / a).powi(2) - ((y - t) / b).powi(2)).clamp(0., 1.);
                    v = blend(v, colors[i + 1], q * q * (3. - 2. * q));
                }
                if glass && slot != 2 {
                    let arc = y + 0.23 * (x * 5.6 + 1.1).cos() - 0.22;
                    v = blend(v, 0xffffff, 0.25 * (-(arc * 7.).powi(2)).exp());
                    v = blend(
                        v,
                        0x8ed9f3,
                        0.36 * (1. - ((x - 0.12) * 3.).powi(2) - ((y - 0.9) * 2.).powi(2)).max(0.),
                    );
                }
                image.push(v)
            }
        }
        image
    };
    cached(c, area, key, slot, || (W, H, texture()));
}

pub(super) fn cached(
    c: &Canvas,
    area: Box2,
    key: space_theme::Art,
    slot: usize,
    texture: impl FnOnce() -> (usize, usize, Vec<u32>),
) {
    let r = area.rect(c.s);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    BACKDROPS.with(|cache| unsafe {
        let mut cache = cache.borrow_mut();
        let entry = &mut cache[slot];
        if entry
            .as_ref()
            .is_none_or(|(theme, dib)| *theme != key || dib.width != w || dib.height != h)
        {
            let (sw, sh, pixels) = texture();
            let Some(image) = buffer::Dib::new(w, h) else {
                raster(c, area, sw, sh, &pixels);
                return;
            };
            let canvas = Canvas::new(image.raw(), 1., false);
            SetStretchBltMode(canvas.dc, HALFTONE);
            SetBrushOrgEx(canvas.dc, 0, 0, std::ptr::null_mut());
            raster(&canvas, Box2(0, 0, w, h), sw, sh, &pixels);
            *entry = Some((key, image));
        }
        let image = &entry.as_ref().unwrap().1;
        BitBlt(c.dc, r.left, r.top, w, h, image.raw(), 0, 0, SRCCOPY);
    });
}
// Render the mist once at 2x. Matching the trial's 3 families of contour
// lines at full resolution keeps mouse movement independent of the artwork.
pub(super) fn mountains(c: &Canvas, r: Box2) {
    if !c.visible(r) {
        return;
    }
    static IMAGE: OnceLock<Vec<u32>> = OnceLock::new();
    let data = IMAGE.get_or_init(|| {
        let mut image = vec![0xf9fcfa; 880 * 116];
        // A warm sun and three contour families give Mist its own skyline.
        for py in 0..116 {
            for px in 0..880 {
                let d = (px as f64 - 492.).hypot((py as f64 - 29.) * 1.43);
                if d < 60. {
                    let tint = blend(0xf9fcfa, 0xf6c474, 0.28 * (1. - d / 60.).powi(2));
                    image[py * 880 + px] = blend(tint, 0xedab56, (13. - d).clamp(0., 1.) * 0.95);
                }
            }
        }
        for layer in 0..3 {
            for line in 0..23 {
                let f = line as f64 / 23.;
                for px in 0..880 {
                    let x = px as f64 * 0.5;
                    let l = layer as f64;
                    let v = x
                        + f * 13.
                        + 1.6 * (x * 0.095 + f * 4. + l).sin()
                        + 0.45 * (x * 0.61 + f).sin();
                    let peak = |at: f64, w: f64| (-(v - at).abs() / w).exp();
                    let ridge = match layer {
                        0 => 31. * peak(303., 46.) + 17. * peak(218., 56.) + 9. * peak(133., 28.),
                        1 => {
                            19. * peak(170., 34.)
                                + 34. * peak(285., 40.)
                                + 13. * peak(347., 22.)
                                + 9. * peak(108., 23.)
                        }
                        _ => 16. * peak(220., 30.) + 15. * peak(316., 37.) + 6. * peak(145., 29.),
                    };
                    let y = (39. + 5. * l + 8. * f - (1. - 0.71 * f) * ridge
                        + (v * 0.11 + l).sin() * 0.78
                        + (v * 0.037 + l * 4.).sin() * 1.65)
                        * 2.;
                    let alpha = (if layer == 1 { 0.69 } else { 0.38 })
                        * (1. - f * 0.96)
                        * (x / 270.).min((440. - x) / 140.).clamp(0., 1.);
                    if y >= 0. && y < 115. {
                        for (dy, weight) in [(0, 1. - y.fract()), (1, y.fract())] {
                            let i = (y as usize + dy) * 880 + px;
                            image[i] = blend(
                                image[i],
                                [0x4d91a0, 0x147c70, 0x51a99b][layer],
                                alpha * weight,
                            );
                        }
                    }
                }
            }
        }
        image
    });
    raster(c, r, 880, 116, data);
}
#[derive(Clone, Copy)]
pub(super) enum Symbol<'a> {
    Action(&'a str),
    Brand(Brand),
    Product,
}
impl Symbol<'_> {
    pub(super) fn role(self) -> Role {
        match self {
            Self::Action(_) => Role::Action,
            Self::Brand(brand) => Role::Brand(brand),
            Self::Product => Role::Product,
        }
    }
}

pub(super) fn icon(c: &Canvas, r: Box2, symbol: Symbol<'_>, style: IconStyle) {
    match symbol {
        Symbol::Brand(brand) => brand_mark(c, r, brand, style),
        Symbol::Product => draw_glyph(c, r, "s", style.ink, style.scale),
        Symbol::Action(name) => draw_glyph(c, r, name, style.ink, style.scale),
    }
}

fn brand_mark(c: &Canvas, r: Box2, brand: Brand, style: IconStyle) {
    let Some(g) = c.graphics() else { return };
    let (ctx, pen) = (g.graphics(), g.pen());
    let scale = c.s as f32;
    let d = scale * r.2 as f32 * style.scale / 24.;
    let x = |v: f32| (r.0 as f32 + r.2 as f32 / 2.) * scale + (v - 12.) * d;
    let y = |v: f32| (r.1 as f32 + r.3 as f32 / 2.) * scale + (v - 12.) * d;
    let colors = brand.colors();
    // One pass at a fixed weight, including intermediate hover frames.
    let width = Brand::STROKE_WIDTH;
    unsafe {
        let color = |i: usize| {
            gp::GdipSetPenColor(pen, 0xff000000 | style.tone(colors[i]));
        };
        gp::GdipSetPenWidth(pen, (d * width).max(1.));
        match brand {
            Brand::Everything => {
                color(0);
                gp::GdipDrawEllipse(ctx, pen, x(6.), y(2.5), 15.5 * d, 15.5 * d);
                gp::GdipDrawLine(ctx, pen, x(8.25), y(15.75), x(2.6), y(21.4));
            }
            Brand::Google => {
                gp::GdipSetPenStartCap(pen, gp::LineCapFlat);
                gp::GdipSetPenEndCap(pen, gp::LineCapFlat);
                for (i, (start, sweep)) in [(152., 56.), (206., 114.), (45., 109.), (0., 48.)]
                    .into_iter()
                    .enumerate()
                {
                    color(i);
                    gp::GdipDrawArc(ctx, pen, x(2.7), y(2.7), 18.6 * d, 18.6 * d, start, sweep);
                }
                gp::GdipDrawLine(ctx, pen, x(11.6), y(12.), x(21.3 + width / 2.), y(12.));
                gp::GdipSetPenStartCap(pen, gp::LineCapRound);
                gp::GdipSetPenEndCap(pen, gp::LineCapRound);
            }
        }
    }
}

pub(super) fn glyph(c: &Canvas, r: Box2, kind: &str, color: u32) {
    draw_glyph(c, r, kind, color, 1.);
}
fn draw_glyph(c: &Canvas, r: Box2, kind: &str, color: u32, zoom: f32) {
    if !c.visible(r) {
        return;
    }
    unsafe {
        let Some(g) = c.graphics() else { return };
        let (ctx, pen) = (g.graphics(), g.pen());
        let scale = c.s as f32;
        let d = scale * r.2 as f32 * zoom / 24.;
        let inset = scale * r.2 as f32 * (1. - zoom) / 2.;
        let x = |v: f32| r.0 as f32 * scale + inset + v * d;
        let y = |v: f32| r.1 as f32 * scale + inset + v * d;
        let style = |col: u32, w: f32| {
            gp::GdipSetPenColor(pen, 0xff000000 | col);
            gp::GdipSetPenWidth(pen, (d * w).max(1.));
        };
        style(color, 1.65);
        let line = |a, b, e, f| {
            gp::GdipDrawLine(ctx, pen, x(a), y(b), x(e), y(f));
        };
        let arc = |a, b, w: f32, h: f32, u, v| {
            gp::GdipDrawArc(ctx, pen, x(a), y(b), w * d, h * d, u, v);
        };
        let ring = |a, b, w: f32, h: f32| {
            gp::GdipDrawEllipse(ctx, pen, x(a), y(b), w * d, h * d);
        };
        let rect = |a, b, w: f32, h: f32| {
            gp::GdipDrawRectangle(ctx, pen, x(a), y(b), w * d, h * d);
        };
        let path = |points: &[(i32, i32)]| {
            for a in points.windows(2) {
                line(a[0].0 as f32, a[0].1 as f32, a[1].0 as f32, a[1].1 as f32);
            }
        };
        match kind {
            "chevron-down" => path(&[(5, 9), (12, 16), (19, 9)]),
            "chevron-up" => path(&[(5, 15), (12, 8), (19, 15)]),
            "next" => path(&[(9, 5), (16, 12), (9, 19)]),
            "back" => path(&[(14, 5), (7, 12), (14, 19)]),
            "pause" => {
                style(color, 2.2);
                line(8., 5., 8., 19.);
                line(16., 5., 16., 19.);
            }
            "resume" => path(&[(6, 4), (19, 12), (6, 20), (6, 4)]),
            "more" => {
                for x in [5., 12., 19.] {
                    ring(x - 1., 11., 2., 2.);
                }
            }
            "close" => {
                line(5., 5., 19., 19.);
                line(5., 19., 19., 5.);
            }
            "check" => path(&[(4, 12), (10, 18), (20, 6)]),
            "s" => {
                style(color, 3.1);
                line(20., 4., 8., 4.);
                arc(4., 4., 8., 8., 90., 180.);
                path(&[(8, 12), (16, 12), (20, 15), (20, 20), (4, 20), (4, 16)]);
            }
            "search" => {
                ring(2., 2., 15., 15.);
                line(15., 15., 22., 22.);
            }
            "clock" | "history" => {
                if kind == "clock" {
                    ring(2., 2., 20., 20.);
                } else {
                    arc(2., 2., 20., 20., -156., 296.);
                    path(&[(2, 4), (2, 10), (7, 10)]);
                }
                path(&[
                    (12, 6),
                    (12, 12),
                    (17, if kind == "clock" { 12 } else { 15 }),
                ]);
            }
            "world" => {
                ring(2., 2., 20., 20.);
                ring(7., 2., 10., 20.);
                line(4., 8., 20., 8.);
                line(4., 16., 20., 16.);
            }
            "pin" => path(&[
                (2, 22),
                (10, 14),
                (4, 8),
                (11, 9),
                (16, 4),
                (15, 2),
                (22, 9),
                (20, 8),
                (15, 13),
                (16, 20),
                (10, 14),
            ]),
            "mix" => {
                style(color, 2.1);
                for (x, h) in [(2., 2.), (7., 7.), (12., 10.), (17., 6.), (22., 3.)] {
                    line(x, 12. - h, x, 12. + h);
                }
            }
            "network" => {
                for (x, y) in [(12., 5.), (5., 19.), (19., 19.)] {
                    ring(x - 3., y - 3., 6., 6.);
                }
                line(10., 8., 6., 16.);
                line(14., 8., 18., 16.);
                line(8., 19., 16., 19.);
            }
            "options" => {
                line(2., 6., 7., 6.);
                ring(7., 3.5, 5., 5.);
                line(12., 6., 22., 6.);
                line(2., 18., 13., 18.);
                ring(13., 15.5, 5., 5.);
                line(18., 18., 22., 18.);
            }
            "bars" => {
                line(2., 22., 22., 22.);
                line(5., 18., 5., 12.);
                line(11., 18., 11., 6.);
                line(17., 18., 17., 2.);
                line(22., 18., 22., 10.);
            }
            "monitor" => {
                rect(2., 3., 20., 15.);
                line(8., 22., 16., 22.);
                path(&[(3, 11), (7, 11), (10, 6), (14, 14), (16, 11), (21, 11)]);
            }
            "today" => {
                rect(3., 4., 18., 17.);
                line(7., 2., 7., 6.);
                line(17., 2., 17., 6.);
                line(3., 9., 21., 9.);
                path(&[(8, 14), (11, 17), (16, 12)]);
            }
            "drawer" => {
                line(5., 3., 19., 3.);
                line(3., 7., 21., 7.);
                rect(2., 11., 20., 10.);
                line(10., 15., 14., 15.);
            }
            "tag" => {
                path(&[(3, 3), (13, 3), (22, 12), (12, 22), (3, 13), (3, 3)]);
                ring(6., 6., 4., 4.);
            }
            "note" => {
                path(&[(3, 2), (20, 2), (20, 15), (14, 22), (3, 22), (3, 2)]);
                path(&[(14, 22), (14, 15), (20, 15)]);
                line(8., 7., 15., 7.);
                line(8., 11., 12., 11.);
            }
            "folder" => path(&[(2, 4), (9, 4), (12, 7), (22, 7), (22, 20), (2, 20), (2, 4)]),
            "grid" => {
                for x in [3., 14.] {
                    for y in [3., 14.] {
                        rect(x, y, 7., 7.);
                    }
                }
            }
            "layout" => {
                rect(2., 3., 20., 18.);
                line(9., 3., 9., 21.);
                line(9., 11., 22., 11.);
            }
            "control" => {
                for (k, y) in [(16., 5.), (8., 12.), (14., 19.)] {
                    line(2., y, k - 2.5, y);
                    line(k + 2.5, y, 22., y);
                    ring(k - 2.5, y - 2.5, 5., 5.);
                }
            }
            "keys" => {
                rect(1., 5., 22., 14.);
                for y in [9., 12.] {
                    for x in [5., 9., 13., 17.] {
                        line(x, y, x + 0.6, y);
                    }
                }
                line(8., 15., 16., 15.);
            }
            "type" => path(&[
                (4, 7),
                (4, 3),
                (20, 3),
                (20, 7),
                (20, 3),
                (12, 3),
                (12, 21),
                (8, 21),
                (16, 21),
            ]),
            "mouse" => {
                arc(5., 1.5, 14., 14., 180., 180.);
                arc(5., 8.5, 14., 14., 0., 180.);
                line(5., 8.5, 5., 15.5);
                line(19., 8.5, 19., 15.5);
                line(12., 5., 12., 9.);
            }
            "pen" => {
                path(&[(2, 22), (3, 16), (17, 2), (22, 7), (8, 21), (2, 22)]);
                line(5., 14., 10., 19.);
                line(13., 21., 22., 21.);
            }
            "up" => {
                path(&[(5, 10), (12, 3), (19, 10)]);
                line(12., 3., 12., 19.);
                line(3., 22., 21., 22.);
            }
            "down" => {
                path(&[(5, 11), (12, 18), (19, 11)]);
                line(12., 2., 12., 18.);
                line(3., 22., 21., 22.);
            }
            "database" => {
                ring(4., 2., 16., 6.);
                for y in [9., 15.] {
                    arc(4., y, 16., 6., 0., 180.);
                }
                line(4., 5., 4., 18.);
                line(20., 5., 20., 18.);
            }
            "palette" => {
                arc(2., 2., 20., 20., 75., 265.);
                path(&[(21, 8), (20, 12), (14, 13), (12, 16), (14, 21)]);
                for (x, y) in [(7., 9.), (12., 6.), (7., 15.)] {
                    ring(x - 1., y - 1., 2., 2.);
                }
            }
            "refresh" => {
                arc(3., 3., 18., 18., -150., 293.);
                path(&[(3, 3), (3, 9), (9, 9)]);
            }
            _ => {
                ring(2., 2., 20., 20.);
                line(12., 10., 12., 17.);
                line(12., 6., 12., 6.5);
            }
        }
    }
}
