//! Theme-owned light fields projected with the same camera as the background.
use super::*;
#[derive(Clone, Copy)]
pub(super) struct Camera {
    pub left: f64,
    pub top: f64,
    pub scale: f64,
    pub dpi: f64,
}
impl Camera {
    pub fn new(image: &Panorama, frame: Framing, w: usize) -> Self {
        const LAMP: f64 = 0.738;
        const SHORE: f64 = 0.58;
        let dpi = w as f64 / frame.width as f64;
        let horizon = dpi * frame.horizon as f64;
        let anchor = (w as f64 * LAMP).min(frame.center as f64 * dpi);
        let scale = ((w as f64 - anchor) / ((1. - LAMP) * image.width as f64))
            .max(horizon / (SHORE * image.height as f64));
        let left = LAMP * image.width as f64 - anchor / scale;
        let top = SHORE * image.height as f64 - horizon / scale;
        Self {
            left,
            top,
            scale,
            dpi,
        }
    }
}

enum Field {
    Snow(snow::Fjord),
    Valley(lake::Valley),
    Curtain(surge::Path, surge::Sky),
    Mirror(surge::Path, surge::Water),
    Beacon { x: f32, y: f32, step: f32 },
}

/// Underlay is the original RGB, with the high byte set on covered pixels.
pub struct Exposure {
    pub bounds: [i32; 4],
    pub cadence: fn(u64) -> u32,
    field: Field,
}

impl Panorama {
    pub fn opening_count(&self) -> usize {
        match self.kind {
            crate::Art::Aurora => surge::PATHS.len(),
            crate::Art::Lake => lake::OPENINGS.len(),
            crate::Art::Snow => snow::OPENINGS,
            _ => 0,
        }
    }

    pub fn exposures(
        &self,
        frame: Framing,
        w: i32,
        h: i32,
        index: usize,
        seed: u16,
    ) -> Vec<Exposure> {
        if index >= self.opening_count() || w <= 0 || h <= 0 {
            return Vec::new();
        }
        if self.kind == crate::Art::Snow {
            return snow::Fjord::new(frame, w, h, index, seed)
                .map(|(bounds, ice)| Exposure {
                    bounds,
                    cadence: snow::interval,
                    field: Field::Snow(ice),
                })
                .into_iter()
                .collect();
        }
        if self.kind == crate::Art::Lake {
            return lake::Valley::new(frame, w, h, index, seed)
                .map(|(bounds, valley)| Exposure {
                    bounds,
                    cadence: lake::interval,
                    field: Field::Valley(valley),
                })
                .into_iter()
                .collect();
        }
        let c = Camera::new(self, frame, w as usize);
        let x = |v: f64| ((v - c.left) * c.scale).round().clamp(0., w as f64) as i32;
        let y = |v: f64| ((v - c.top) * c.scale).round().clamp(0., h as f64) as i32;
        let clear = (frame.clear as f64 * c.dpi).ceil() as i32;
        let mut out = Vec::with_capacity(3);
        let mut add = |[l, t, r, b]: [f64; 4], make: fn(surge::Path, f32, f32, f32) -> Field| {
            let [left, top, right, bottom] = [x(l), y(t).max(clear), x(r), y(b)];
            if right <= left || bottom <= top {
                return;
            }
            let px = (c.left + (left as f64 + 0.5) / c.scale) as f32;
            let py = (c.top + (top as f64 + 0.5) / c.scale) as f32;
            out.push(Exposure {
                bounds: [left, top, right, bottom],
                cadence: surge::interval,
                field: make(surge::PATHS[index], px, py, (1. / c.scale) as f32),
            });
        };
        add([344., 0., 1620., 401.], |path, x, y, s| {
            Field::Curtain(path, surge::Sky::new(x, y, s))
        });
        add([243., 530., 1550., 825.], |path, x, y, s| {
            Field::Mirror(path, surge::Water::new(x, y, s))
        });
        add([1250., 459., 1300., 514.], |_, x, y, step| Field::Beacon {
            x,
            y,
            step,
        });
        out
    }
}
impl Exposure {
    pub fn paint(&mut self, ms: u64, level: u8, w: usize, base: &[u32], dst: &mut [u32]) {
        match &mut self.field {
            Field::Snow(s) => s.paint(ms, level, w, base, dst),
            Field::Valley(valley) => valley.paint(ms, level, w, base, dst),
            Field::Curtain(path, s) => s.paint(*path, ms, level, w, base, dst),
            Field::Mirror(path, s) => s.paint(*path, ms, level, w, base, dst),
            Field::Beacon { x, y, step } => {
                let t = (ms % 36_000) as f32 * std::f32::consts::TAU / 36_000.;
                let glow = ((6. * t).sin() * 0.7 + (11. * t).sin() * 0.3)
                    * if level == 1 { 17. } else { 27. };
                for (j, (row, out)) in base
                    .chunks_exact(w)
                    .zip(dst.chunks_exact_mut(w))
                    .enumerate()
                {
                    let dy = *y + j as f32 * *step - 485.;
                    for (i, (&p, d)) in row.iter().zip(out).enumerate() {
                        if p > 0xffffff {
                            continue;
                        }
                        let dx = *x + i as f32 * *step - 1278.;
                        let k = (1. - (dx * dx + dy * dy) / 430.).max(0.);
                        let strength = glow * k * k * (3. - 2. * k);
                        let channel = |shift: u32, weight: f32| {
                            let v = (p >> shift & 255) as i32;
                            ((v + (strength * weight).round() as i32).clamp(0, 255) as u32) << shift
                        };
                        *d = channel(16, 1.) | channel(8, 0.78) | channel(0, 0.35);
                    }
                }
            }
        }
    }
}
