//! Content badges and literal color samples share an origin with text but
//! never change the text, the stored formats or the clipboard.
use super::*;
use crate::clip::rich::{Color, Style};
use space_theme::icons::{contrast_pole, contrast_ratio};
use windows_sys::Win32::Graphics::GdiPlus as gp;

pub(super) fn colors(s: Style, fallback: u32, paper: u32) -> (u32, Option<u32>) {
    if s.fill.is_none() && s.ink.is_none() {
        return (fallback, None);
    }
    let fill = s.fill.map(|c| c.on(paper));
    let card = fill.unwrap_or(paper);
    let requested = s.ink.map_or(fallback, |c| c.on(card));
    // Correct only the preview, including when the source specified both
    // colors or when the same fragment is shown in a different theme.
    let ink = if contrast_ratio(requested, card) >= 4.5 {
        requested
    } else if contrast_ratio(fallback, card) >= 4.5 {
        fallback
    } else {
        contrast_pole(card)
    };
    (ink, fill)
}

impl Canvas {
    pub(super) fn kind(&self, b: B, kind: Kind, markdown: bool) {
        if self.dc == 0 {
            return;
        }
        let role = if markdown {
            LINK
        } else {
            match kind {
                Kind::Text => TEAL,
                Kind::Rich => AMBER,
                Kind::Image => LINK,
                Kind::Link => TEAL,
                Kind::Files => AMBER,
            }
        };
        self.rect(b, role, 6);
        self.draw_mark(b, kind, contrast_pole(self.tone(role)), markdown);
    }
    pub(super) fn kind_mark(&self, b: B, kind: Kind, ink: u32) {
        self.draw_mark(b, kind, ink, false);
    }
    fn draw_mark(&self, b: B, kind: Kind, ink: u32, markdown: bool) {
        if self.dc == 0 {
            return;
        }
        let ink = 0xff000000 | ink;
        unsafe {
            let Some(g) = Graphics::new(self.dc) else {
                return;
            };
            let (dc, pen) = (g.graphics(), g.pen());
            let k = (self.s * b.2 as f64 / 24.) as f32;
            let x = |v: f32| b.0 as f32 * self.s as f32 + v * k;
            let y = |v: f32| b.1 as f32 * self.s as f32 + v * k;
            gp::GdipSetPenWidth(pen, 1.9 * k);
            gp::GdipSetPenColor(pen, ink);
            gp::GdipSetSolidFillColor(g.brush(), ink);
            let line = |a, b, c, d| {
                gp::GdipDrawLine(dc, pen, x(a), y(b), x(c), y(d));
            };
            if markdown {
                // M and a down arrow, scaled with the other content badges.
                gp::GdipSetPenWidth(pen, 2.2 * k);
                line(4., 17.5, 4., 6.5);
                line(4., 6.5, 8.25, 12.5);
                line(8.25, 12.5, 12.5, 6.5);
                line(12.5, 6.5, 12.5, 17.5);
                line(18., 6.5, 18., 16.5);
                line(15., 13.5, 18., 17.);
                line(18., 17., 21., 13.5);
                return;
            }
            match kind {
                Kind::Text => {
                    gp::GdipSetPenWidth(pen, 2.35 * k);
                    line(5.5, 6., 18.5, 6.);
                    line(12., 6., 12., 18.5);
                }
                Kind::Rich => {
                    line(7., 15., 11.5, 5.);
                    line(11.5, 5., 16., 15.);
                    line(8.5, 12., 14.5, 12.);
                    gp::GdipSetPenWidth(pen, 2.5 * k);
                    line(6., 18.5, 18., 18.5);
                    gp::GdipFillEllipse(dc, g.brush(), x(16.), y(5.), 3.5 * k, 3.5 * k);
                }
                Kind::Image => {
                    gp::GdipDrawRectangle(dc, pen, x(4.5), y(5.5), 15. * k, 13. * k);
                    gp::GdipFillEllipse(dc, g.brush(), x(7.), y(8.), 3.3 * k, 3.3 * k);
                    line(5., 16., 9., 13.);
                    line(9., 13., 11.5, 15.);
                    line(11.5, 15., 15.5, 10.5);
                    line(15.5, 10.5, 19., 14.);
                }
                Kind::Link => {
                    gp::GdipDrawArc(dc, pen, x(4.), y(10.), 10. * k, 10. * k, -30., 240.);
                    gp::GdipDrawArc(dc, pen, x(10.), y(4.), 10. * k, 10. * k, 150., 240.);
                    line(9., 15., 15., 9.);
                }
                Kind::Files => {
                    line(5., 6., 10., 6.);
                    line(10., 6., 12., 8.);
                    line(12., 8., 19., 8.);
                    line(19., 8., 19., 18.);
                    line(19., 18., 5., 18.);
                    line(5., 18., 5., 6.);
                    line(5., 10.5, 19., 10.5);
                }
            }
        }
    }

    pub(super) fn sample(&self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        let gap = (height / 4).max(3);
        let w = width - gap;
        let h = height - gap;
        if w < 5 || h < 5 {
            return;
        }
        // Draw raw RGB, even when the value equals a numeric theme role.
        let r = RECT {
            left: x,
            top: y + gap / 2,
            right: x + w,
            bottom: y + gap / 2 + h,
        };
        unsafe {
            let saved = SaveDC(self.dc);
            if saved == 0 {
                return;
            }
            let radius = (h / 3).max(2);
            let clip = Object::from_raw(CreateRoundRectRgn(
                r.left,
                r.top,
                r.right + 1,
                r.bottom + 1,
                radius,
                radius,
            ));
            ExtSelectClipRgn(self.dc, clip.raw(), RGN_AND);
            let border = Object::solid(rgb(self.tone(MUTED)));
            FillRect(self.dc, &r, border.raw());
            let inset = RECT {
                left: x + 1,
                top: r.top + 1,
                right: r.right - 1,
                bottom: r.bottom - 1,
            };
            let inner = Object::from_raw(CreateRoundRectRgn(
                inset.left,
                inset.top,
                inset.right + 1,
                inset.bottom + 1,
                radius - 1,
                radius - 1,
            ));
            ExtSelectClipRgn(self.dc, inner.raw(), RGN_AND);
            let base = Object::solid(rgb(color.on(0xffffff)));
            FillRect(self.dc, &inset, base.raw());
            if color.alpha < 255 {
                let alt = Object::solid(rgb(color.on(0xb9c0c9)));
                let tile = (h / 4).max(2);
                let mut y = inset.top;
                let mut row = 0;
                while y < inset.bottom {
                    let mut x = inset.left + row * tile;
                    while x < inset.right {
                        FillRect(
                            self.dc,
                            &RECT {
                                left: x,
                                top: y,
                                right: x + tile,
                                bottom: y + tile,
                            },
                            alt.raw(),
                        );
                        x += 2 * tile;
                    }
                    row ^= 1;
                    y += tile;
                }
            }
            RestoreDC(self.dc, saved);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rich_text_legible_even_with_two_explicit_dark_colors() {
        for (text, back, paper) in [
            (0x101316, 0, 0xffffff),
            (0xfffafa, 0xffffff, 0),
            (0x555555, 0x777777, 0xffffff),
        ] {
            let (fg, bg) = colors(
                Style {
                    ink: Some(Color::solid(text)),
                    fill: Some(Color::solid(back)),
                    ..Default::default()
                },
                0x161616,
                paper,
            );
            assert_eq!(bg, Some(back));
            assert!(contrast_ratio(fg, back) >= 4.5);
        }
        let s = Style {
            ink: Some(Color::solid(0xffffaa)),
            fill: Some(Color::solid(0x111122)),
            ..Default::default()
        };
        assert_eq!(colors(s, 0, 0xffffff), (0xffffaa, Some(0x111122)));
    }
}
