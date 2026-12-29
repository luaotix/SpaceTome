//! Offline, resolution-independent marks. Match the URL, never the editable title.
//! See EXCEPTIONS.md at the repository root for third-party brand rights.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus as gp;

impl Painter<'_> {
    pub(super) fn web_icon(&mut self, name: &str, url: &str, r: Box2) {
        if !self.c.visible(r) {
            return;
        }
        let host = sites::host(url).to_ascii_lowercase();
        let paper = 0xffffff;
        let black = 0x191f2b;
        let (bg, fg) = match host.as_str() {
            "gemini.google.com" | "mail.google.com" => (paper, black),
            "grok.com" | "github.com" => {
                if self.p.dark {
                    (0xf2f5fa, black)
                } else {
                    (black, paper)
                }
            }
            "chatgpt.com" => (0x0b987d, paper),
            "youtube.com" => (0xf51d38, paper),
            "zhihu.com" => (0x1772f6, paper),
            _ => {
                // Use an initial instead of drawing a globe on a second globe.
                let initial = name
                    .chars()
                    .find(|c| c.is_alphanumeric())
                    .unwrap_or('W')
                    .to_ascii_uppercase();
                self.c
                    .surface(r, art::blend(self.p.card, self.p.accent, 0.17), r.2 / 4);
                return self.text(
                    r,
                    &initial.to_string(),
                    r.2 * 3 / 5,
                    self.p.strong,
                    true,
                    true,
                );
            }
        };
        self.c.surface(r, bg, r.2 / 4);
        unsafe {
            let Some(g) = self.c.graphics() else { return };
            let (ctx, pen, brush) = (g.graphics(), g.pen(), g.brush());
            let scale = self.c.s as f32;
            let unit = r.2 as f32 * scale / 24.;
            let x = |v: f32| r.0 as f32 * scale + v * unit;
            let y = |v: f32| r.1 as f32 * scale + v * unit;
            let fill = |c: u32| {
                gp::GdipSetSolidFillColor(brush, 0xff000000 | c);
            };
            let polygon = |c, points: &[(f32, f32)]| {
                fill(c);
                let p: Vec<_> = points
                    .iter()
                    .map(|&(a, b)| gp::PointF { X: x(a), Y: y(b) })
                    .collect();
                gp::GdipFillPolygon2(ctx, brush, p.as_ptr(), p.len() as i32);
            };
            let ellipse = |c, a, b, w: f32, h: f32| {
                fill(c);
                gp::GdipFillEllipse(ctx, brush, x(a), y(b), unit * w, unit * h);
            };
            let stroke = |c: u32, w: f32| {
                gp::GdipSetPenColor(pen, 0xff000000 | c);
                gp::GdipSetPenWidth(pen, w * unit);
            };
            let line = |a, b, u, v| {
                gp::GdipDrawLine(ctx, pen, x(a), y(b), x(u), y(v));
            };
            stroke(fg, 1.65);
            match host.as_str() {
                "gemini.google.com" => {
                    for (i, col) in [0x4b84fb, 0x4866df, 0x9758da, 0xf07776]
                        .into_iter()
                        .enumerate()
                    {
                        let turn = |mut a: f32, mut b: f32| {
                            for _ in 0..i {
                                (a, b) = (24. - b, a);
                            }
                            (a, b)
                        };
                        let mut p = vec![(12., 12.)];
                        for j in 0..=12 {
                            let a = std::f32::consts::FRAC_PI_2 * j as f32 / 12.;
                            p.push(turn(22. - 10. * a.cos(), 2. + 10. * a.sin()));
                        }
                        polygon(col, &p);
                    }
                    ellipse(0x716ae9, 8.5, 8.5, 7., 7.);
                }
                "chatgpt.com" => {
                    stroke(fg, 1.45);
                    for i in 0..6 {
                        let angle = i as f32 * std::f32::consts::FRAC_PI_3;
                        let (s, c) = angle.sin_cos();
                        let rot = |a: f32, b: f32| (12. + c * a - s * b, 12. + s * a + c * b);
                        let (a, b) = rot(0., -4.5);
                        gp::GdipDrawArc(
                            ctx,
                            pen,
                            x(a - 4.45),
                            y(b - 4.45),
                            8.9 * unit,
                            8.9 * unit,
                            180. + i as f32 * 60.,
                            142.,
                        );
                        let (a, b) = rot(-4.45, -4.5);
                        let (u, v) = rot(-4.45, 2.57);
                        let (e, f) = rot(0., 5.14);
                        line(a, b, u, v);
                        line(u, v, e, f);
                    }
                }
                "grok.com" => {
                    stroke(fg, 2.1);
                    gp::GdipDrawArc(ctx, pen, x(5.), y(5.), 14. * unit, 14. * unit, 148., 139.);
                    gp::GdipDrawArc(ctx, pen, x(5.), y(5.), 14. * unit, 14. * unit, -33., 140.);
                    polygon(fg, &[(2.5, 21.5), (10., 11.), (21.5, 2.5), (14., 13.)]);
                }
                "youtube.com" => polygon(fg, &[(9., 6.5), (18., 12.), (9., 17.5)]),
                "mail.google.com" => {
                    for (col, a) in [(0x4285f4, 3.), (0x34a853, 17.)] {
                        polygon(col, &[(a, 7.), (a + 4., 8.), (a + 4., 18.5), (a, 18.5)]);
                    }
                    polygon(
                        0xea4335,
                        &[
                            (3., 5.),
                            (12., 11.6),
                            (21., 5.),
                            (21., 10.),
                            (12., 16.5),
                            (3., 10.),
                        ],
                    );
                    polygon(0xfbbc04, &[(17., 8.), (21., 5.), (21., 10.), (17., 13.)]);
                    polygon(0xc5221f, &[(3., 5.), (7., 8.), (7., 13.), (3., 10.)]);
                }
                "github.com" => {
                    for a in [5., 14.] {
                        polygon(fg, &[(a, 4.5), (a + 5., 7.), (a + 0.6, 11.)]);
                    }
                    ellipse(fg, 4.6, 6.3, 14.8, 10.3);
                    ellipse(fg, 9., 15., 6., 9.);
                    gp::GdipDrawBezier(
                        ctx,
                        pen,
                        x(10.),
                        y(19.),
                        x(5.),
                        y(20.),
                        x(7.),
                        y(17.),
                        x(3.5),
                        y(16.5),
                    );
                }
                "zhihu.com" => {
                    line(6., 4.5, 4., 9.);
                    line(5.5, 6.5, 11., 6.5);
                    line(3.5, 12., 11.5, 12.);
                    gp::GdipDrawBezier(
                        ctx,
                        pen,
                        x(8.),
                        y(7.),
                        x(8.),
                        y(14.),
                        x(8.),
                        y(16.),
                        x(4.),
                        y(19.),
                    );
                    line(7.5, 14., 11., 18.);
                    gp::GdipDrawRectangle(ctx, pen, x(14.), y(6.5), 5.8 * unit, 10.8 * unit);
                    line(15.5, 17., 15., 19.);
                }
                _ => {}
            }
        }
    }
}
