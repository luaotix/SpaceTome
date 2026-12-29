//! Stretch the straight edges of small anti-aliased corner tiles. Large
//! opaque cards need only a solid centre and one physical pixel of trim.
use super::*;
use buffer::Dib;

#[derive(Eq, PartialEq, Clone, Copy)]
struct Edge {
    fill: Option<u32>,
    top: u32,
    bottom: u32,
    corner: i32,
}
thread_local! {
    static EDGES: RefCell<Vec<(Edge,Dib)>>=const{RefCell::new(Vec::new())};
}

fn premultiplied(ink: u32, alpha: f64) -> u32 {
    let a = (alpha.clamp(0., 1.) * 255.).round() as u32;
    let ch = |n: u32| ((((ink >> n) & 255) * a + 127) / 255) << n;
    (a << 24) | ch(0) | ch(8) | ch(16)
}
impl Edge {
    fn tile(self) -> Option<Dib> {
        let r = self.corner;
        let d = 2 * r + 1;
        Dib::pixels(d, d, |out| {
            for y in 0..d {
                let dy = ((y - r).abs() as f64 - 0.5).max(0.);
                let color = print::mix(self.top, self.bottom, y as f64 / (d - 1) as f64);
                for x in 0..d {
                    let dx = ((x - r).abs() as f64 - 0.5).max(0.);
                    let depth = r as f64 - dx.hypot(dy);
                    let (ink, opacity) = if let Some(fill) = self.fill {
                        (print::mix(color, fill, depth - 0.5), depth + 0.5)
                    } else {
                        (color, (1.0 - (depth - 0.55).abs()).max(0.))
                    };
                    out[(y * d + x) as usize] = premultiplied(ink, opacity);
                }
            }
        })
    }
}

impl Canvas {
    pub(super) fn plate(&self, area: Box2, fill: u32, stroke: u32, radius: i32) {
        if !self.plate_pixels(area, Some(fill), stroke, stroke, radius) {
            self.block(area, fill, radius);
        }
    }
    pub(super) fn plate_pixels(
        &self,
        area: Box2,
        fill: Option<u32>,
        top: u32,
        bottom: u32,
        radius: i32,
    ) -> bool {
        self.tinted_plate(area, fill, top, bottom, radius, 255)
    }
    pub(super) fn tinted_plate(
        &self,
        area: Box2,
        fill: Option<u32>,
        top: u32,
        bottom: u32,
        radius: i32,
        opacity: u8,
    ) -> bool {
        if !self.visible(area) {
            return true;
        }
        let rect = area.rect(self.s);
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let r = ((radius as f64 * self.s).round() as i32)
            .min(w / 2)
            .min(h / 2);
        if !(1..=80).contains(&r) {
            return false;
        }
        let key = Edge {
            fill,
            top,
            bottom,
            corner: r,
        };
        EDGES.with(|slot| unsafe {
            let mut list = slot.borrow_mut();
            let tile = if let Some((_, dib)) = list.iter().find(|(k, _)| k == &key) {
                dib
            } else {
                let Some(dib) = key.tile() else { return false };
                if list.len() >= 64 {
                    list.clear();
                }
                list.push((key, dib));
                &list.last().unwrap().1
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: opacity,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            for (y, height, v, sh) in [(0, r, 0, r), (r, h - r * 2, r, 1), (h - r, r, r + 1, r)] {
                for (x, width, u, sw) in [(0, r, 0, r), (r, w - r * 2, r, 1), (w - r, r, r + 1, r)]
                {
                    if width <= 0 || height <= 0 {
                        continue;
                    }
                    let (a, b) = (rect.left + x, rect.top + y);
                    if u == r && v == r && opacity == 255 {
                        if let Some(color) = fill {
                            self.fill(
                                &RECT {
                                    left: a,
                                    top: b,
                                    right: a + width,
                                    bottom: b + height,
                                },
                                color,
                            );
                        }
                    } else if GdiAlphaBlend(
                        self.dc,
                        a,
                        b,
                        width,
                        height,
                        tile.raw(),
                        u,
                        v,
                        sw,
                        sh,
                        blend,
                    ) == 0
                    {
                        return false;
                    }
                }
            }
            true
        })
    }
}
