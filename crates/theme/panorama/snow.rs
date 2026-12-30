//! Wind carries small crystals across the pass. The rotating lens lights
//! a fan of mist and breaks into short reflections below the island.
//! Coordinates follow the uniform central portion of the painted panorama.
use super::{lerp, Framing};
use std::f32::consts::TAU;

pub(super) const ANCHOR: f64 = 0.743;
pub(super) const SHORE: f64 = 0.634;
pub(super) fn waterline(frame: Framing) -> f64 {
    frame.horizon as f64 + frame.span as f64 * 0.009
}

// East and west winds, catching the lens from either side. A visit keeps
// its direction and starting angle when the panel is merely repainted.
const VIEWS: [(f32, f32); 4] = [(1., 0.11), (-1., 0.48), (0.65, 0.75), (-0.7, 0.9)];
pub(super) const OPENINGS: usize = VIEWS.len();

pub(super) fn interval(ms: u64) -> u32 {
    if ms < 3200 {
        42
    } else {
        72
    }
}

struct Crystal {
    x: f32,
    phase: f32,
    period: u64,
    size: f32,
}
pub(super) struct Fjord {
    scale: f32,
    lens: [f32; 2],
    water: f32,
    wind: f32,
    start: f32,
    flakes: Vec<Crystal>,
}

// A bounded ellipse, evaluated only inside its bounding box. Surviving
// foreground pixels, including antialiased edges, are never written.
struct Light<'a> {
    base: &'a [u32],
    out: &'a mut [u32],
    w: usize,
    gain: f32,
}

impl Light<'_> {
    fn spot(&mut self, x: f32, y: f32, rx: f32, ry: f32, tint: u32, opacity: f32) {
        let rx = rx.max(0.95);
        let ry = ry.max(0.95);
        let x0 = (x - rx) as usize;
        let x1 = ((x + rx).ceil() as usize).min(self.w);
        let y0 = (y - ry) as usize;
        let y1 = ((y + ry).ceil() as usize).min(self.base.len() / self.w);
        let intensity = 256. * opacity * self.gain;
        for j in y0..y1 {
            let dy = (j as f32 + 0.5 - y) / ry;
            let top = 1. - dy * dy;
            for i in x0..x1 {
                let k = j * self.w + i;
                let dx = (i as f32 + 0.5 - x) / rx;
                let a = top - dx * dx;
                if a > 0. && self.base[k] <= 0xffffff {
                    self.out[k] = lerp(self.out[k], tint, (a * a * intensity) as u32);
                }
            }
        }
    }
}

impl Fjord {
    pub(super) fn new(
        frame: Framing,
        width: i32,
        height: i32,
        index: usize,
        seed: u16,
    ) -> Option<([i32; 4], Self)> {
        let &(wind, start) = VIEWS.get(index)?;
        let dpi = width as f64 / frame.width as f64;
        let s = frame.span as f64 * dpi;
        let water = waterline(frame) * dpi;
        // These are optical landmarks in the original 1942 by 809 artwork.
        let lamp_x = frame.center as f64 * dpi + (1443.5 / 1942. - ANCHOR) * s;
        let lamp_y = water + (445.5 - SHORE * 809.) / 1942. * s;
        let bottom = ((water + 0.076 * s).ceil() as i32).min(height);
        let top = ((water - 0.174 * s).floor() as i32)
            .max((frame.clear as f64 * dpi).ceil() as i32)
            .max(bottom - 1_400_000 / width);
        if bottom <= top || lamp_y < top as f64 {
            return None;
        }
        let mut key = u32::from(seed) + 1;
        let mut rnd = || {
            key = key.wrapping_mul(1664525).wrapping_add(1013904223);
            (key >> 8) as f32 / 16777216.
        };
        let flakes = (0..((frame.width as f64 * (bottom - top) as f64 / dpi / 1370.) as i32)
            .clamp(32, 140))
            .map(|_| {
                let depth = rnd();
                Crystal {
                    x: rnd(),
                    phase: rnd(),
                    period: 3900 + ((1. - depth) * 4800.) as u64,
                    size: 0.74 + 1.19 * depth * depth,
                }
            })
            .collect();
        Some((
            [0, top, width, bottom],
            Self {
                scale: (s / 758.) as f32,
                lens: [lamp_x as f32, (lamp_y - top as f64) as f32],
                water: (water - top as f64) as f32,
                wind,
                start,
                flakes,
            },
        ))
    }

    pub(super) fn paint(&self, ms: u64, level: u8, w: usize, base: &[u32], dst: &mut [u32]) {
        // Restore the immutable underlay before every pass, including
        // repeated times, jumps, and the end of a crystal's trajectory.
        for (&p, q) in base.iter().zip(dst.iter_mut()) {
            if p <= 0xffffff {
                *q = p;
            }
        }
        if level == 0 {
            return;
        }
        let mut light = Light {
            base,
            out: dst,
            w,
            gain: if level == 1 { 0.57 } else { 1. },
        };
        let s = self.scale;
        let width = w as f32;
        let [cx, cy] = self.lens;
        let phase = |period: u64| (ms % period) as f32 / period as f32;
        let angle = TAU * (phase(6800) + self.start);
        let (side, front) = angle.sin_cos();
        let face = (0.5 + 0.5 * front).powi(6);
        // A horizontal beam foreshortens as the lantern turns towards
        // the viewer. The light on the near side then catches the water.
        let fog = 0.55 + 0.45 * front;
        for k in 1..=32 {
            let t = k as f32 / 32.;
            let x = cx + side * 142. * s * t;
            let y = cy + s * t * (3.8 + 6.8 * front);
            light.spot(
                x,
                y,
                (5.8 + 6.2 * t) * s,
                (1.6 + 9.4 * t) * s,
                0xffebbf,
                fog * side.abs() * (1. - t) * 0.39,
            );
        }
        light.spot(
            cx,
            cy,
            (12. + 14. * face) * s,
            (8. + 5. * face) * s,
            0xffdf9a,
            0.35 + 0.48 * face,
        );
        light.spot(cx, cy, (4. + 12. * face) * s, 2.9 * s, 0xfff4d4, 0.76);
        light.spot(cx, cy, 2.1 * s, 2.1 * s, 0xfffcde, 1.);

        // Successive ridges catch and lose the same beam. Wavelength
        // increases towards the viewer; the shoreline itself stays fixed.
        let wave = phase(3600) * TAU;
        for i in 0..19 {
            let k = i as f32;
            let f = (k + phase(1720)) / 19.;
            let depth = 1.7 + 50. * f * f;
            let y = self.water + s * depth;
            let energy =
                (0.5 + 0.5 * (wave * 2. - depth * 1.42).cos()) * (1. - f * f) * (9. * f).min(1.);
            let x = cx + s * (side * depth * 0.42 + (depth * 1.7 - wave).sin() * 2.3);
            light.spot(
                x,
                y,
                s * (4. + 11. * f),
                s * (0.69 + 0.82 * f),
                0xffebbd,
                energy * (0.47 + 0.48 * face),
            );
        }
        for i in 0..38 {
            let k = i as f32;
            let age = (phase(5370) + 0.382 * k).fract();
            let u = (0.08 + (k * 0.618).fract() * 0.83) * width;
            let x = u + (age - 0.5) * s * 54. * self.wind;
            let y = self.water + s * (3. + (k * 0.277).fract().powi(2) * 32. + age * 4.);
            let flash = (age * std::f32::consts::PI).sin().powi(2);
            light.spot(
                x,
                y,
                s * (7. + 14. * flash),
                s * 1.24,
                0xf3fbff,
                0.54 * flash,
            );
        }
        // A gust, then quieter drifting snow. Lifetimes wrap only where
        // the flake is transparent. Cloud and caption pixels never move.
        let gust = (TAU * phase(9100)).sin();
        for p in &self.flakes {
            let age = (phase(p.period) + p.phase).fract();
            let fade = (age.min(1. - age) * 6.).min(1.);
            let y = age * (self.water + s * 6.);
            let drift = age * 83. + 7. * (TAU * (age + p.x)).sin() + 6. * gust;
            let x = (p.x * width + s * self.wind * drift).rem_euclid(width);
            let radius = s * p.size;
            if p.size > 1.35 {
                light.spot(x, y, radius * 2.2, radius * 2.2, 0xf7fcff, 0.22 * fade);
            }
            light.spot(x, y, radius, radius * 1.23, 0xf9fdff, 0.96 * fade);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beam_snow_and_water_follow_the_camera_and_restore_the_underlay() {
        let image = crate::Art::Snow.panorama().unwrap();
        assert_eq!(image.opening_count(), 4);
        for (width, height, horizon, center, span, scale) in [
            (630, 232, 104, 389, 460, 1.),
            (828, 434, 248, 621, 758, 1.5),
            (1116, 482, 248, 837, 758, 2.),
            (630, 376, 248, 404, 617, 1.25),
        ] {
            let frame = Framing {
                width,
                height,
                horizon,
                center,
                span,
                clear: 68,
                sky: 0xbfcfe0,
            };
            let w = (width as f64 * scale) as i32;
            let h = (height as f64 * scale) as i32;
            let mut background = vec![0; (w * h) as usize];
            image.paint(frame, w as usize, h as usize, &mut background);
            let mut openings = Vec::new();
            for index in 0..OPENINGS {
                let mut fields = image.exposures(frame, w, h, index, 519);
                assert_eq!(fields.len(), 1);
                let field = &mut fields[0];
                let [left, top, right, bottom] = field.bounds;
                assert!(top as f64 >= 68. * w as f64 / width as f64);
                assert_eq!((left, right), (0, w));
                assert!(bottom <= h && (bottom - top) * w <= 1_400_000);
                let mut under = background[(top * w) as usize..(bottom * w) as usize].to_vec();
                // Dense alternating foreground probes include bright text, hairlines and icons.
                for x in under.iter_mut().step_by(7) {
                    *x |= 0xff000000;
                }
                let initial: Vec<_> = under
                    .iter()
                    .map(|&p| if p > 0xffffff { 0x183450 } else { p })
                    .collect();
                let mut out = initial.clone();
                field.paint(0, 2, w as usize, &under, &mut out);
                assert!(!openings.contains(&out));
                let first = out.clone();
                let energy = |pixels: &[u32]| {
                    pixels
                        .iter()
                        .zip(&initial)
                        .map(|(&a, &b)| (a >> 16).abs_diff(b >> 16) as u64)
                        .sum::<u64>()
                };
                let full = energy(&out);
                field.paint(0, 1, w as usize, &under, &mut out);
                assert!(energy(&out) > 0 && energy(&out) < full);
                field.paint(250, 2, w as usize, &under, &mut out);
                let mut changed = [0; 3];
                let water = (waterline(frame) * w as f64 / width as f64) as i32 - top;
                let cx = center * w / width;
                for (i, (&before, &after)) in first.iter().zip(&out).enumerate() {
                    if i % 7 == 0 {
                        assert_eq!((before, after), (0x183450, 0x183450));
                    }
                    if (before >> 16).abs_diff(after >> 16) < 3 {
                        continue;
                    }
                    let y = i as i32 / w;
                    let offset = (i as i32 % w - cx).abs();
                    let area = if y >= water {
                        2
                    } else if offset < w / 7 {
                        1
                    } else {
                        0
                    };
                    changed[area] += 1;
                }
                assert!(
                    changed.iter().all(|&n| n >= 3),
                    "{frame:?} {index} {changed:?}"
                );
                field.paint(0, 2, w as usize, &under, &mut out);
                assert!(out == first);
                field.paint(53_000, 0, w as usize, &under, &mut out);
                assert!(out == initial);
                openings.push(first);
            }
            assert!(image.exposures(frame, w, h, OPENINGS, 519).is_empty());
        }
    }
}
