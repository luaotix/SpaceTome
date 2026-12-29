//! Brief events are rasterised only inside their moving bounds.
//! The caller's mask protects the search cue, glyphs, buttons and icons.
use super::*;

struct Canvas<'a> {
    w: usize,
    h: usize,
    base: &'a [u32],
    out: &'a mut [u32],
    scale: f32,
    shore: f32,
}
impl Canvas<'_> {
    fn region(&mut self, rect: [f32; 4], mut draw: impl FnMut(f32, f32, u32) -> u32) {
        let px = |v: f32| (v * self.scale).round().clamp(0., self.w as f32) as usize;
        let py = |v: f32| {
            ((v + self.shore) * self.scale)
                .round()
                .clamp(0., self.h as f32) as usize
        };
        let [l, t, r, b] = rect;
        let (left, right) = (px(l), px(r));
        let step = 1. / self.scale;
        for j in py(t)..py(b) {
            let y = (j as f32 + 0.5) * step - self.shore;
            for i in left..right {
                let k = j * self.w + i;
                if self.base[k] <= 0xffffff {
                    self.out[k] = draw((i as f32 + 0.5) * step, y, self.out[k]);
                }
            }
        }
    }

    // Two sides of a small gravity wave catch the light in opposing
    // directions. Neighbouring crests decelerate, widen and disperse.
    fn ripple(&mut self, x: f32, y: f32, t: f32, size: f32, strength: f32, fish: bool) {
        let life = if fish { 2.88 } else { 1.78 };
        if !(0.0..life).contains(&t) {
            return;
        }
        let amount = strength * soft(t * 14.) * soft((life - t) / 1.24);
        let ratio = 0.171 + 0.00125 * y;
        let radius = size * (1. - (-t * 1.12).exp());
        let edge = 0.8 + 0.64 * t + 0.5 / self.scale;
        let step = 7.5 + t * 5.2;
        let extent = radius + edge * 3.4;
        let y_extent = extent * ratio;
        let x = x + t * 2.8;
        let fade = amount * (1. - 0.23 * t);
        let table = super::super::phase_table();
        let wave =
            |angle: f32| table[((angle * (8192. / std::f32::consts::TAU)) as i32 & 8191) as usize];
        self.region(
            [
                x - extent - 1.,
                y - y_extent - 1.,
                x + extent + 1.,
                y + y_extent + 1.,
            ],
            |u, v, p| {
                let dx = u - x;
                let dy = (v - y) / ratio;
                let r = (dx * dx + dy * dy).sqrt();
                let d = r - radius;
                if d > edge * 2.9 || d < -2.45 * step {
                    return p;
                }
                let side = dy / (r + 1.);
                let width = edge * (0.76 + 1.94 * side.abs());
                let glint = |gap: f32| {
                    let signed = gap / width;
                    plume(signed) * 66. - plume(signed - 1.28) * 43.
                };
                let trail = soft((radius - step) / 9.);
                let inner = if fish {
                    0.29 * soft((radius - step * 2.) / 10.) * glint(d + 2. * step)
                } else {
                    0.
                };
                let swell = wave(dx * 0.086 + side * 5.9 + t * 1.6);
                let shimmer =
                    (0.56 + 0.34 * swell + 0.24 * wave(dx * 0.193 - t * 2.8 + side * 4.7)).max(0.);
                let d = d + 0.74 * swell;
                let z = (glint(d) + trail * 0.53 * glint(d + step) + inner) * shimmer * fade;
                tint(p, z.round() as i32)
            },
        );
    }

    // A short antialiased tapered stroke. Both wing joints and the tip
    // are articulated, with a delayed wrist on the upstroke.
    fn stroke(&mut self, a: [f32; 2], b: [f32; 2], radius: [f32; 2], ink: u32, amount: f32) {
        let [x0, y0] = a;
        let [x1, y1] = b;
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).max(0.00001);
        let aa = 0.66 / self.scale;
        let pad = radius[0].max(radius[1]) + aa + 0.8;
        let bounds = [
            x0.min(x1) - pad,
            y0.min(y1) - pad,
            x0.max(x1) + pad,
            y0.max(y1) + pad,
        ];
        self.region(bounds, |x, y, p| {
            let u = (((x - x0) * dx + (y - y0) * dy) / len).clamp(0., 1.);
            let ex = x - x0 - u * dx;
            let ey = y - y0 - u * dy;
            let half = radius[0] + (radius[1] - radius[0]) * u;
            let k = soft((half + aa - (ex * ex + ey * ey).sqrt()) / (2. * aa)) * amount;
            super::super::lerp(p, ink, (k * 256.).clamp(0., 256.) as u32)
        });
    }

    fn bird(&mut self, x: f32, y: f32, s: f32, beat: f32, alpha: f32, bank: f32) {
        if alpha <= 0.001 {
            return;
        }
        let point = |u: f32, v: f32| [x + s * u, y + s * (v + bank * u)];
        let ink = 0x18554e;
        let wing = beat.sin();
        let wrist = (beat - 0.77).sin();
        for dir in [1., -1.] {
            // Shorten the far wing and let the visible span change
            // through each stroke. The shoulders lead the flexible tips.
            let span = if dir < 0. { 1. } else { 0.79 };
            let lift = 1.58 + wing * 3.47;
            let bend = 0.8 + 1.9 * wrist;
            let extension = span * (1. - 0.24 * wing.abs());
            let root = point(0.05, 0.);
            let elbow = point(dir * 3.35 * extension, -lift);
            let joint = point(dir * 6.25 * extension - 0.5, -lift - bend);
            let tip = point(dir * 9.82 * extension - 1.04, -lift - 1.8 * bend + 1.36);
            let shade = if dir < 0. { alpha } else { alpha * 0.79 };
            self.stroke(root, elbow, [0.83 * s, 0.99 * s], ink, shade);
            self.stroke(elbow, joint, [0.97 * s, 0.65 * s], ink, shade);
            self.stroke(joint, tip, [0.66 * s, 0.055 * s], ink, shade);
        }
        self.stroke(
            point(-3.6, 1.2),
            point(0., 0.35),
            [0.22 * s, 1.03 * s],
            ink,
            alpha,
        );
        self.stroke(
            point(0., 0.35),
            point(3.7, -0.58),
            [0.91 * s, 0.58 * s],
            ink,
            alpha,
        );
        self.stroke(
            point(3.5, -0.58),
            point(5.9, -0.35),
            [0.45 * s, 0.03 * s],
            ink,
            alpha,
        );
    }
}

pub(super) fn draw(view: &Valley, m: &Moment, w: usize, base: &[u32], out: &mut [u32]) {
    let mut canvas = Canvas {
        w,
        h: base.len() / w,
        base,
        out,
        scale: view.dpi,
        shore: view.shore,
    };
    let t = m.age;
    let k = m.amount * m.gain;
    let x = |p: f32| view.width * (p + m.offset);
    let s = (view.span / 758.).clamp(0.75, 1.14);
    let water = ((canvas.h as f32 / view.dpi - view.shore) / 100.).clamp(0.37, 1.);
    match m.visit {
        Rain => {
            for (i, (u, d, start, r)) in [
                (0.465, 21., -0.12, 46.),
                (0.69, 67., 0.17, 54.),
                (0.285, 48., 0.38, 35.),
                (0.56, 16., 0.94, 36.),
                (0.38, 71., 1.52, 62.),
                (0.776, 22., 1.97, 32.),
                (0.537, 38., 2.58, 40.),
            ]
            .into_iter()
            .enumerate()
            {
                let a = t - start;
                let p = x(u) + s * m.local * (if i % 2 == 0 { -13. } else { 16. });
                let y = d * water;
                if (-0.33..0.).contains(&a) {
                    let h = y + 113. * a;
                    let opacity = soft((0.33 + a) * 10.) * k * 0.69;
                    canvas.stroke([p + 1.2, h - 8.], [p, h], [0.09, 0.74], 0x659f98, opacity);
                    canvas.stroke(
                        [p + 0.9, h - 3.],
                        [p + 0.6, h],
                        [0.32, 0.66],
                        0xffffff,
                        opacity,
                    );
                }
                canvas.ripple(p, y, a, r * s, 1.23 * k, false);
            }
        }
        Fish => {
            let x = x(0.514);
            let y = 21. * water;
            canvas.ripple(x, y, t + 0.115, 99. * s, 1.74 * k, true);
            canvas.ripple(x + 27. * s, y + 3., t - 0.34, 63. * s, 0.92 * k, true);
            // A short glint just below the surface, then tiny airborne
            // droplets moving on ballistic arcs. The fish stays submerged.
            if t < 0.84 {
                let cx = x + 31. * s * t;
                let opacity = k * soft((0.84 - t) / 0.57);
                canvas.stroke(
                    [cx - 8., y + 0.2],
                    [cx + 4., y - 0.2],
                    [0.46, 1.4],
                    0x457d71,
                    opacity * 0.8,
                );
                canvas.stroke(
                    [cx - 5., y - 0.8],
                    [cx + 8., y - 1.3],
                    [0.55, 0.2],
                    0xffffff,
                    opacity,
                );
                for (start, vx, vy) in [
                    (-0.08, -23., 38.),
                    (-0.033, 9., 52.),
                    (0.005, 25., 34.),
                    (0.30, 5., 28.),
                ] {
                    let a = t - start;
                    let height = a * (vy - 110. * a);
                    if a > 0. && height > 0. {
                        let px = x + 31. * s * start + a * vx;
                        let py = y - height;
                        canvas.stroke(
                            [px, py],
                            [px + 0.17, py + 0.75],
                            [0.98, 0.76],
                            0x589785,
                            opacity,
                        );
                        canvas.stroke([px, py - 0.17], [px, py], [0.57, 0.48], 0xffffff, opacity);
                    }
                }
            }
        }
        Returning => {
            for (i, delay) in [0., 0.42].into_iter().enumerate() {
                let a = t - delay;
                let lead = i == 0;
                let q = (a / 4.17).clamp(-0.14, 1.);
                let p = x(0.30) + (view.island - x(0.30)) * q;
                let glide = 1.4 * (a * 2.4).sin() - q * 2.2;
                let altitude = (if lead { 23. } else { 15. }) * (view.shore / 40.).min(1.);
                let size = s * (if lead { 1.10 } else { 0.76 }) * (1. - 0.33 * soft(q));
                let strength = if lead { 0.88 } else { 0.67 };
                let phase = 1.12 + a * 8.7 + 0.58 * (a * 2.47).sin() + m.local;
                // A brief glide towards the island between strokes.
                let beat = phase - 5.9 * soft((a - 1.24) / 1.23);
                let y = -altitude + glide + 0.59 * beat.sin() + 3. * m.offset;
                let alpha = strength * k * soft((a + 0.70) / 0.66) * soft((0.96 - q) / 0.27);
                canvas.bird(p, y, size, beat, alpha, 0.19 * (a * 2.13).sin() - 0.095);
            }
        }
        _ => {}
    }
}
