//! Source badges in mixed launcher views, in physical pixels.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus as gp;

pub(super) enum Mark {
    Website,
    Drawer,
}

impl Painter<'_> {
    // Keep the badge legible over the exact cell surface during hover and selection.
    pub(super) fn source_badge(&self, icon: Box2, surface: u32, mark: Mark) {
        let Some(g) = self.c.graphics() else { return };
        let px = icon.rect(self.c.s);
        let edge = (px.right - px.left) as f32;
        let drawer = matches!(mark, Mark::Drawer);
        let radius = (edge * if drawer { 0.216 } else { 0.20 }).max(if drawer { 6. } else { 5. });
        let x = (px.right as f32 - edge * 0.105).round();
        let y = (px.bottom as f32 - edge * 0.13).round();
        let width = (radius * 0.135).max(1.);
        let (fill, ink) = if self.p.dark && drawer {
            (self.p.strong, self.p.on_accent())
        } else if self.p.dark {
            (
                art::blend(self.p.on_accent(), 0x09576c, 0.48),
                art::blend(self.p.strong, 0xffffff, 0.34),
            )
        } else {
            (self.p.accent, self.p.on_accent())
        };
        unsafe {
            let (ctx, brush, pen) = (g.graphics(), g.brush(), g.pen());
            let disk = |r: f32, color: u32| {
                gp::GdipSetSolidFillColor(brush, 0xff000000 | color);
                gp::GdipFillEllipse(ctx, brush, x - r, y - r, 2. * r, 2. * r);
            };
            disk(radius + width * 1.15, surface);
            disk(radius, fill);
            if drawer {
                let bar = |color, half: f32, top: f32, bottom: f32| {
                    gp::GdipSetSolidFillColor(brush, 0xff000000 | color);
                    let w = (radius * half).round();
                    gp::GdipFillRectangle(
                        ctx,
                        brush,
                        x - w - 0.5,
                        y + top - 0.5,
                        w * 2.,
                        bottom - top,
                    );
                };
                let h = (radius * 0.16).max(1.);
                let mid = (radius * 0.30).round();
                let top = (radius * 0.60).round();
                bar(ink, 0.40, -top, -top + h);
                bar(ink, 0.56, -mid, -mid + h);
                bar(ink, 0.68, 0., top);
                bar(fill, 0.18, h, 2. * h);
                return;
            }
            let r = radius * 0.77;
            gp::GdipSetPenWidth(pen, width);
            gp::GdipSetPenColor(pen, 0xff000000 | ink);
            gp::GdipDrawEllipse(ctx, pen, x - r, y - r, r * 2., r * 2.);
            gp::GdipDrawEllipse(ctx, pen, x - r * 0.43, y - r, r * 0.86, r * 2.);
            if radius < 8. {
                gp::GdipDrawLine(ctx, pen, x - r, y, x + r, y);
            } else {
                // The two parallels bow toward the equator near the poles.
                for side in [-1., 1.] {
                    let end = y + side * r * 0.46;
                    let mid = y + side * r * 0.245;
                    gp::GdipDrawBezier(
                        ctx,
                        pen,
                        x - r * 0.88,
                        end,
                        x - r * 0.4,
                        mid,
                        x + r * 0.4,
                        mid,
                        x + r * 0.88,
                        end,
                    );
                }
            }
        }
    }
}
