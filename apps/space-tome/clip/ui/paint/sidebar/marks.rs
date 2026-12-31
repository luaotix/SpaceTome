//! The short labels and the icon-only rail share these marks. Type filters
//! use the very same outlines as the badges on history cards.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus as gp;

impl Canvas {
    pub(super) fn nav_mark(&self, cx: i32, cy: i32, op: Op, ink: u32) {
        if self.dc == 0 {
            return;
        }
        if let Op::Tab(n) = op {
            let (kind, role) = match n {
                1 => (Kind::Text, TEAL),
                2 => (Kind::Image, LINK),
                3 => (Kind::Link, TEAL),
                _ => (Kind::Files, AMBER),
            };
            self.kind_mark(B(cx - 10, cy - 10, 20, 20), kind, self.tone(role));
            return;
        }
        let tone = self.tone(match op {
            Op::Slots => LINK,
            Op::Tools(Tab::Emoji) => AMBER,
            Op::Tools(_) => TEAL,
            _ => ink,
        });
        if matches!(op, Op::Slots | Op::Tools(_)) {
            self.rect(
                B(cx - 11, cy - 11, 22, 22),
                mix(self.tone(WHITE), tone, 0.12),
                7,
            );
        }
        let tint = mix(self.tone(WHITE), tone, 0.22);
        let s = self.s as f32;
        let x = |a: f32| (cx as f32 + a) * s;
        let y = |a: f32| (cy as f32 + a) * s;
        unsafe {
            let Some(g) = Graphics::new(self.dc) else {
                return;
            };
            let (dc, pen, brush) = (g.graphics(), g.pen(), g.brush());
            gp::GdipSetPenWidth(pen, 1.55 * s);
            gp::GdipSetPenColor(pen, 0xff000000 | tone);
            let line = |a, b, c, d| {
                gp::GdipDrawLine(dc, pen, x(a), y(b), x(c), y(d));
            };
            let dot = |a: f32, b: f32, r: f32, color| {
                gp::GdipSetSolidFillColor(brush, 0xff000000 | color);
                gp::GdipFillEllipse(dc, brush, x(a - r), y(b - r), 2. * r * s, 2. * r * s);
            };
            let arc = |a, b, w: f32, h: f32, from, sweep| {
                gp::GdipDrawArc(dc, pen, x(a), y(b), w * s, h * s, from, sweep);
            };
            let path = |points: &[(f32, f32)], color: Option<u32>| {
                let mut p = [gp::PointF { X: 0., Y: 0. }; 12];
                debug_assert!(points.len() <= p.len());
                for (dst, &(a, b)) in p.iter_mut().zip(points) {
                    *dst = gp::PointF { X: x(a), Y: y(b) };
                }
                let n = p.len().min(points.len()) as i32;
                if let Some(c) = color {
                    gp::GdipSetSolidFillColor(brush, 0xff000000 | c);
                    gp::GdipFillPolygon2(dc, brush, p.as_ptr(), n);
                }
                gp::GdipDrawLines(dc, pen, p.as_ptr(), n);
            };
            match op {
                Op::History => {
                    dot(0., 0., 7.7, tint);
                    arc(-7.7, -7.7, 15.4, 15.4, -160., 316.);
                    path(&[(-8., -6.), (-7.5, -1.8), (-3.8, -3.)], None);
                    path(&[(0., -4.), (0., 0.), (3.4, 2.1)], None);
                }
                Op::Favorites => {
                    // Lid and a recessed pull on the phrase drawer.
                    path(&[(-6.7, -3.), (-6., 7.), (6., 7.), (6.7, -3.)], Some(tint));
                    path(
                        &[(-8., -7.), (8., -7.), (8., -3.), (-8., -3.), (-8., -7.)],
                        Some(tint),
                    );
                    line(-2.1, 0.3, 2.1, 0.3);
                }
                Op::Slots => {
                    for y in [-6., 1.] {
                        path(
                            &[(-6., y), (6., y), (6., y + 5.), (-6., y + 5.), (-6., y)],
                            Some(tint),
                        );
                        line(-1.3, y + 2.35, 1.3, y + 2.35);
                    }
                }
                Op::Tools(Tab::Emoji) => {
                    arc(-6.8, -6.8, 13.6, 13.6, 0., 360.);
                    dot(-2.6, -1.7, 0.95, tone);
                    dot(2.6, -1.7, 0.95, tone);
                    arc(-3.6, -2.7, 7.2, 6.4, 26., 128.);
                }
                Op::Tools(Tab::Symbols) => {
                    arc(-6., -6.5, 12., 11.5, 65., -310.);
                    for k in [-1., 1.] {
                        path(&[(2.55 * k, 4.45), (2.55 * k, 6.1), (6.4 * k, 6.1)], None);
                    }
                }
                Op::Tools(Tab::Kaomoji) => {
                    arc(-8.3, -6., 8.5, 12., 123., 114.);
                    arc(-0.2, -6., 8.5, 12., -57., 114.);
                    for k in [-1., 1.] {
                        path(&[(1.5 * k, -0.5), (3. * k, -2.5), (4.5 * k, -0.5)], None);
                    }
                    arc(-2.1, 0.5, 4.2, 3., 15., 150.);
                }
                Op::Important => {
                    path(
                        &[
                            (0., -7.),
                            (2.1, -2.4),
                            (7.1, -1.7),
                            (3.45, 1.7),
                            (4.4, 6.5),
                            (0., 4.1),
                            (-4.4, 6.5),
                            (-3.45, 1.7),
                            (-7.1, -1.7),
                            (-2.1, -2.4),
                            (0., -7.),
                        ],
                        Some(tone),
                    );
                }
                Op::Untagged => {
                    path(
                        &[
                            (-7., 0.6),
                            (0., -6.4),
                            (6.3, -6.4),
                            (6.3, -0.1),
                            (-0.7, 6.9),
                            (-7., 0.6),
                        ],
                        Some(tint),
                    );
                    dot(3., -3., 1.15, tone);
                }
                Op::Label(_) => {
                    path(
                        &[
                            (-7., -5.6),
                            (-2., -5.6),
                            (0., -3.4),
                            (7., -3.4),
                            (7., 5.6),
                            (-7., 5.6),
                            (-7., -5.6),
                        ],
                        Some(tint),
                    );
                    line(-6.9, -1.6, 6.9, -1.6);
                }
                _ => {}
            }
        }
    }
}
