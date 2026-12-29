//! The original shoreline never moves. The mist follows the relief in
//! the background, while individual wave trains cross the reflection.
use super::Framing;

#[cfg(test)]
mod tests;
mod visitors;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Visit {
    Breeze,
    Rain,
    Clearing,
    Returning,
    Fish,
    Skylight,
}
use Visit::*;
pub(super) const OPENINGS: [Visit; 6] = [Breeze, Rain, Clearing, Returning, Fish, Skylight];
const PASS: u64 = 11_200;
pub(super) fn interval(ms: u64) -> u32 {
    if ms % PASS < 4300 {
        50
    } else {
        125
    }
}

fn soft(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn plume(x: f32) -> f32 {
    let z = (1. - x * x).max(0.);
    z * z
}
fn noise(x: u32) -> f32 {
    let h = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
    let v = (h ^ (h >> 15)).wrapping_mul(0x846ca68b);
    (v >> 8) as f32 / 16777216.
}

// Light and shade alternate on the same wave. Modulate the original
// colour; do not move, blur or read the neighbouring pixels under icons.
fn tint(p: u32, value: i32) -> u32 {
    let c = |k: u32, delta: i32| (((p >> k) & 255) as i32 + delta).clamp(0, 255) as u32;
    c(16, value) << 16 | c(8, value * 109 >> 8) << 8 | c(0, value * 147 >> 8)
}

pub(super) struct Valley {
    start: Visit,
    seed: u16,
    dpi: f32,
    shore: f32,
    island: f32,
    span: f32,
    width: f32,
    // Fixed scratch for a row of fog and a few columns of reflected light.
    air: Vec<Air>,
}
struct Moment {
    visit: Visit,
    age: f32,
    amount: f32,
    time: f32,
    local: f32,
    gain: f32,
    offset: f32,
}
impl Moment {
    fn at(ms: u64, seed: u16, opening: Visit, level: u8) -> Self {
        let turn = ms / PASS;
        let salt = u32::from(seed).wrapping_add((turn as u32).wrapping_mul(127));
        // Leave a long, quiet interval between visits. Birds and fish
        // appear only occasionally, interleaved with changes in weather.
        let visit = match turn {
            0 => opening,
            n if n % 3 == 0 => [Rain, Returning, Fish][(noise(salt.wrapping_add(1)) * 3.) as usize],
            _ => {
                let weather = [Breeze, Clearing, Skylight];
                let i = (noise(salt.wrapping_add(2)) * 3.) as usize;
                if weather[i] == opening {
                    weather[(i + 1) % 3]
                } else {
                    weather[i]
                }
            }
        };
        let age = (ms % PASS) as f32 * 0.001;
        let fade_in = if turn == 0 { 1. } else { soft(age / 0.55) };
        let amount = fade_in * soft((4.26 - age) * 0.78);
        let gain = if level == 2 { 1.26 } else { 1. };
        Self {
            visit,
            age,
            amount,
            gain,
            // These two clocks run straight through a change of weather.
            time: (ms % 3_600_000) as f32 * 0.001 + noise(seed as u32 + 7) * 7.,
            local: noise(salt.wrapping_add(3)),
            offset: (noise(salt.wrapping_add(4)) - 0.5) * 0.09,
        }
    }
    fn strength(&self, v: Visit) -> f32 {
        if self.visit == v {
            self.amount
        } else {
            0.
        }
    }
}

// The valleys are represented in screen fractions across the lake,
// the heights in device-independent units above its real waterline.
#[derive(Clone, Copy, Default)]
struct Air {
    crest: f32,
    low: f32,
    high: f32,
    mist: f32,
    gap: f32,
    light: f32,
}
impl Air {
    fn new(u: f32, m: &Moment) -> Self {
        let t = m.time;
        let a = m.age;
        let wind = u - 0.031 * t;
        let fine = (wind * 53. + 1.35 * (wind * 15.).cos()).sin();
        let low = 8.8 + 3.4 * (wind * 19. + 0.42 * fine).sin() + 1.2 * fine;
        let high = 24. + 7. * (u * 11. + t * 0.23).sin() + 2.9 * (u * 32. + t * 0.46).sin();
        let ridge = 21.
            + 7. * (u * 22.).cos()
            + 4. * (u * 41. + 0.35).sin()
            + 1.45 * (u * 76.).sin()
            + 0.65 * (u * 153.).sin();
        let p = u - m.offset;
        let gap = m.strength(Clearing) * plume((p - 0.435) / 0.34);
        let edge = 0.20 + 0.32 * (1. - (-a * 1.25).exp()) + 0.078 * a;
        let opening = soft((edge - p) * 7.8 + 0.54);
        let mist = 0.42
            + 0.30 * (wind * 14. + 1.72).sin()
            + 0.13 * fine
            + gap * (1.15 - 1.94 * opening)
            + m.strength(Rain) * 0.37
            + m.strength(Breeze) * 0.55 * plume((p - 0.14 - a * 0.235) / 0.25);
        let glow = plume((p - 0.226 - a * 0.209) / 0.266);
        Self {
            crest: ridge,
            low,
            high,
            mist,
            gap: gap * opening,
            light: m.strength(Skylight) * (30. * glow - 9.) + 3.5 * (u * 9. - 0.51 * t).sin(),
        }
    }
    fn shade(self, y: f32) -> f32 {
        let near = plume((y - self.low) * 0.068);
        let far = plume((y - self.high) * 0.036);
        let ridge = soft((self.crest - y) * 0.31) * soft((y - 1.) * 0.12);
        near * (self.mist * 29. - 7.)
            + far * (self.mist * 12. - 5.)
            + self.light * plume((y - 22.) / 55.)
            - self.gap * ridge * 30.
    }
}

impl Valley {
    pub(super) fn new(
        frame: Framing,
        w: i32,
        h: i32,
        index: usize,
        seed: u16,
    ) -> Option<([i32; 4], Self)> {
        if w <= 0 || h <= 0 || frame.width <= 0 {
            return None;
        }
        let dpi = w as f32 / frame.width as f32;
        let horizon = frame.horizon as f32 * dpi;
        // Bound the layer on high-DPI and ultra-wide desktops. Preserve
        // the original pixel scale; trim the empty far margins first.
        let reach = (1_360_000 / w / 2) as f32;
        let top = (horizon - (94. * dpi).min(reach))
            .max(frame.clear as f32 * dpi)
            .max(0.)
            .ceil() as i32;
        let bottom = ((horizon + (109. * dpi).min(reach)).floor() as i32).min(h);
        if bottom <= top {
            return None;
        }
        Some((
            [0, top, w, bottom],
            Self {
                start: *OPENINGS.get(index)?,
                seed,
                dpi,
                shore: (horizon - top as f32) / dpi,
                island: frame.center as f32,
                span: frame.span as f32,
                width: frame.width as f32,
                air: Vec::new(),
            },
        ))
    }

    pub(super) fn paint(&mut self, ms: u64, level: u8, w: usize, base: &[u32], dst: &mut [u32]) {
        let m = Moment::at(ms, self.seed, self.start, level);
        let step = 1. / self.dpi;
        let n = base.len() / w;
        let block = if self.dpi >= 1.4 { 8 } else { 4 };
        let count = w.div_ceil(block);
        let stride = step * block as f32;
        let du = stride / self.width;
        if self.air.len() != count + 1 {
            self.air.resize(count + 1, Air::default());
        }
        for (i, air) in self.air.iter_mut().enumerate() {
            *air = Air::new(i as f32 * du, &m);
        }
        let lookup = super::phase_table();
        let sine = |angle: f32| {
            let phase = angle * (8192. / std::f32::consts::TAU);
            lookup[(phase as i32 & 8191) as usize]
        };
        let ticks = m.time * 0.83;
        // The fan of wind reaches the island after crossing open water.
        let drift = if m.local < 0.5 {
            0.144 + m.age * 0.265
        } else {
            0.887 - m.age * 0.257
        };
        let channel = (self.span / 758.).clamp(0.64, 1.22);
        let shift = block.trailing_zeros();
        // Linger at reduced contrast after an arrival. The current
        // continues through the quiet passage and into the next visit.
        let strength = m.gain * (0.61 + 0.39 * m.amount);
        for (j, (src, out)) in base
            .chunks_exact(w)
            .zip(dst.chunks_exact_mut(w))
            .enumerate()
        {
            let y = (j as f32 + 0.5) * step - self.shore;
            let fade = soft(((j + 1).min(n - j) as f32) * step / 16.) * strength;
            // Irregular, short crests following the foreshortened surface.
            let depth = y.max(0.);
            let wave = 13.2 * (1. + depth * 0.135).ln();
            let row = (wave * 1.9 - 2.4 * ticks).sin();
            let slow = (wave - 1.76 * ticks).sin();
            let crest = (0.52 * row + 0.48 * slow).max(0.);
            let water = soft(depth / 3.) * soft((107. - depth) / 31.);
            let sample = |k: usize| {
                let u = k as f32 * du;
                let x = k as f32 * stride;
                let f = if y < 0. {
                    self.air[k].shade(-y) * soft(-y / 6.)
                } else {
                    let phase = x * 0.027 + wave * 1.34 - 1.66 * ticks;
                    let a = sine(phase + 1.42 * sine(u * 21. + wave * 0.67 + ticks * 0.72));
                    let b = sine(phase * 1.82 - wave * 3.76 + ticks * 4.35 + 1.13 * a);
                    let slope = 0.49 * a + 0.23 * b + 0.28 * row;
                    let rip = (slope + 0.06).max(0.);
                    let shine = 0.54 * slope + 1.15 * rip * rip + 0.18 * crest;
                    let front = plume((u - drift - 0.078 * slow + 0.026 * a) / 0.264);
                    let wind = m.strength(Breeze) * front * plume((depth - 34.) / 88.);
                    let beam = m.strength(Skylight)
                        * plume(
                            (u - 0.21 - m.offset - m.age * 0.209 + depth * 0.0007 + 0.043 * slope)
                                / 0.237,
                        );
                    let island = plume((x - self.island + 5. * slope) / (92. * channel))
                        * soft((43. - depth) / 35.);
                    let glints =
                        plume((u - 0.57 + 0.04 * slow) / 0.194) * plume((depth - 9.) / 18.);
                    let sky = self.air[k].light * 0.39;
                    water
                        * (sky
                            + shine * (5.5 + 58. * wind + 28. * island + 34. * glints)
                            + beam * (17. + shine * 34.)
                            - wind * 8.
                            + island * 12. * (slow + 0.36 * row)
                            + m.strength(Rain) * (4. * slope - 4.)
                            + 3.1 * sine(u * 9.2 + ticks * 0.76))
                };
                // Roll off the brightest crests. Keep a jade tint in
                // the reflection, even when two wave trains meet.
                let f = f * fade;
                ((f - (f - 13.).max(0.) * 0.37) * 256.) as i32
            };
            let mut left = sample(0);
            for (i, (row, out)) in src.chunks(block).zip(out.chunks_mut(block)).enumerate() {
                let right = sample(i + 1);
                let mut value = left;
                let delta = (right - left) >> shift;
                // The darker, more saturated silhouette belongs to the
                // pines. Let the mist pass behind them, never across them.
                let island = y <= 1. && (i as f32 * stride - self.island).abs() < 98. * channel;
                if !island && block == 8 && row.len() == 8 {
                    // Keep the common case a fixed-size run. The compiler
                    // can saturate and mask several channels together.
                    let input = &row[..8];
                    let output = &mut out[..8];
                    for j in 0..8 {
                        let p = input[j];
                        let brightness = (value + j as i32 * delta + 128) >> 8;
                        output[j] = if p <= 0xffffff {
                            tint(p, brightness)
                        } else {
                            output[j]
                        };
                    }
                    left = right;
                    continue;
                }
                for (&p, d) in row.iter().zip(out) {
                    if p <= 0xffffff {
                        let mut brightness = (value + 128) >> 8;
                        if island {
                            let chroma = ((p >> 8) & 255) as i32 - (p >> 16) as i32;
                            brightness = brightness * (69 - chroma).clamp(0, 40) / 40;
                        }
                        *d = tint(p, brightness);
                    }
                    value += delta;
                }
                left = right;
            }
        }
        if m.amount > 0. && matches!(m.visit, Rain | Fish | Returning) {
            visitors::draw(self, &m, w, base, dst);
        }
    }
}
