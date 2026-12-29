//! Projected curtains of light and wind-driven reflections. Each pixel
//! starts at its original colour. No sampling of neighbouring artwork.

// One scene second now takes 1.5 seconds on the window clock. Stretch the
// motion itself, keeping the sampling cadence independent of playback speed.
fn scene_seconds(ms: u64) -> f64 {
    (ms % 129_600_000) as f64 / 1500.
}

// Increase the cadence only while the wave front is inside the view.
pub(super) fn interval(elapsed: u64) -> u32 {
    let x = Wind::at(scene_seconds(elapsed), 1, Path::East).crest;
    if (110.0..=1910.).contains(&x) {
        41
    } else {
        83
    }
}
use super::phase_table;
fn unit(x: f32) -> f32 {
    x.clamp(0., 1.)
}
fn soft(x: f32) -> f32 {
    let x = unit(x);
    x * x * (3. - 2. * x)
}
fn bell(x: f32) -> f32 {
    let b = (1. - x * x).max(0.);
    b * b * b
}
fn lobe(x: f32) -> f32 {
    let a = 1. / (1. + x * x);
    a * a
}

// Path is the propagation of light across the two curtains, not the
// camera. Each path uses the same wave envelope and sampling cadence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Path {
    East,
    Unfold,
    West,
    Gather,
}
pub(super) const PATHS: [Path; 4] = [Path::East, Path::Unfold, Path::West, Path::Gather];

impl Path {
    // Give each arrival its own continuous undercurrent. Never change
    // that phase as the next front takes over in an open window.
    fn phase(self) -> f32 {
        match self {
            Self::East => 0.,
            Self::Unfold => 3.9,
            Self::West => 7.1,
            Self::Gather => 11.5,
        }
    }

    fn position(self, x: f32) -> f32 {
        // Round the centre of the two radial paths so the folds do not
        // acquire a sharp crease when both sides meet.
        let radius = |d: f32| d * d / (d.abs() + 68.);
        match self {
            Self::East => x,
            Self::West => 1835. - x,
            Self::Unfold => 635. + 1.45 * radius(x - 854.),
            Self::Gather => 1170. - 1.34 * radius(x - 978.),
        }
    }
}

#[derive(Clone, Copy)]
struct Wind {
    path: Path,
    time: f32,
    crest: f32,
    power: f32,
    gain: f32,
}
impl Wind {
    fn at(t: f64, level: u8, opening: Path) -> Self {
        // Reorient only while the front is clear of the picture. The
        // underlying drift and the capillary waves continue uninterrupted.
        let cycle = (t + 0.31 * (t * 0.76).sin()) / 5.1;
        let travel = (cycle + 0.12).fract() - 0.12;
        let time = (t % 3000.) as f32 + opening.phase();
        let turn = (cycle + 0.12).floor() as usize;
        let path = PATHS[(opening as usize + turn) % PATHS.len()];
        // The first gust starts in view. Halve its displacement and flare,
        // leaving the underlying drift intact. Turns change off-screen.
        let power = if turn == 0 {
            0.5
        } else {
            0.86 + 0.14 * (turn as f32 * 2.4).cos()
        };
        let crest = 312. + travel as f32 * 3740.;
        Self {
            time,
            path,
            crest,
            power: power * soft(crest / 300.),
            gain: if level == 2 { 1.24 } else { 1. },
        }
    }
    fn gust(&self, x: f32) -> f32 {
        bell((self.path.position(x) - self.crest) / 415.) * self.power
    }
}
fn rgb(rgb: u32) -> [f32; 3] {
    [
        (rgb >> 16 & 255) as f32,
        (rgb >> 8 & 255) as f32,
        (rgb & 255) as f32,
    ]
}
fn color(r: f32, g: f32, b: f32) -> u32 {
    let c = |x: f32| x as u8 as u32;
    c(r + 0.5) << 16 | c(g + 0.5) << 8 | c(b + 0.5)
}
fn noise(i: i32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x8da6b343);
    h ^= h >> 16;
    h = h.wrapping_mul(0x9e3779b9);
    (h >> 16) as f32 / 65536.
}
fn grain(x: f32) -> f32 {
    let i = x as i32 - i32::from(x < (x as i32) as f32);
    let f = soft(x - i as f32);
    noise(i) * (1. - f) + noise(i + 1) * f
}

// Lower edge of a pleated sheet in projection. Heights are in original
// painting coordinates, independent of the viewport or font scale.
fn edge(profile: &[f32], x: f32) -> f32 {
    let p = ((x - 300.) / 100.).clamp(1., profile.len() as f32 - 2.001);
    let i = p as usize;
    let (a, b, c, d) = (profile[i - 1], profile[i], profile[i + 1], profile[i + 2]);
    let f = p - i as f32;
    b + 0.5 * f * ((c - a) + f * (2. * a - 5. * b + 4. * c - d + f * (3. * (b - c) + d - a)))
}
#[derive(Clone, Copy, Default)]
struct Ray {
    base: f32,
    emission: f32,
    hue: f32,
    thickness: f32,
}
impl Ray {
    fn new(x: f32, wind: Wind, back: bool, table: &[f32; 8192]) -> Self {
        let sin = |a: f32| table[(a * (8192. / std::f32::consts::TAU)) as i32 as usize & 8191];
        let cos = |a: f32| sin(a + std::f32::consts::FRAC_PI_2);
        let t = wind.time;
        let z = if back { 1. } else { 0. };
        let front = wind.crest - 154. * z;
        let delta = (wind.path.position(x) - front) / 349.;
        let gust = wind.power * bell(delta);
        let theta = x * 0.0127 - 1.52 * t + z * 2.76;
        // A rolling fold, a lifting fan, a receding back curtain and
        // a pair of convergent arches. Direction only affects the gust.
        let arc = match wind.path {
            Path::East => delta * 3.42 + z * 2.56,
            Path::West => delta * 3.16 + z * 1.82 - 0.48,
            Path::Unfold => delta * 2.42 + z * 1.7 - 0.92,
            Path::Gather => delta * 2.86 + z * 2.2 + 0.72,
        };
        let fold = wind.gain
            * (12. * sin(theta)
                + 6. * sin(1.83 * theta + 0.77 * t)
                + gust * (65. * sin(arc) + 12. * sin(2.57 * arc + 0.8)));
        let bend = wind.gain * (14. * cos(theta * 0.76) + gust * 34. * sin(arc + 1.27));
        let u = x + bend;
        let (height, side) = if back {
            (
                edge(
                    &[
                        284., 295., 279., 252., 224., 196., 180., 119., 149., 240., 278., 260.,
                        231., 190., 130., 113.,
                    ],
                    u,
                ),
                soft((x - 360.) / 280.) * soft((1620. - x) / 231.),
            )
        } else {
            (
                edge(
                    &[
                        255., 263., 304., 303., 347., 284., 249., 248., 183., 137., 105., 76., 34.,
                        10., 0., 0.,
                    ],
                    u,
                ),
                soft((x - 506.) / 210.) * soft((1387. - x) / 233.),
            )
        };
        let height = height + fold;
        // Fibres appear and subside in bundles. Their phase follows the
        // depth of the fold; their footprint stays a few source pixels wide.
        let w = u - 11. * t + z * 521.;
        let filament = 0.39 + 0.48 * grain(w / 2.4) + 0.38 * grain(w / 9.6) + 0.22 * grain(w / 24.);
        let energy = 0.79 + 0.22 * cos(theta + 0.5) + 0.22 * grain(w / 53.);
        let gain = if back { 0.68 } else { 1. };
        let emission = side * filament * energy * gain * (53. + gust * 80.) * wind.gain;
        Self {
            base: height + 1.2 * grain(w / 11.),
            emission,
            hue: soft((x - 894. + z * 47.) / 385.),
            thickness: 0.9 + 0.3 * grain(w / 37.),
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Strand {
    height: i32,
    softness: i32,
    green: i32,
    ice: i32,
}
impl Strand {
    fn from_ray(r: Ray) -> Self {
        Self {
            height: (r.base * 8.) as i32,
            softness: (r.thickness * 128.) as i32,
            green: (r.emission * 4.) as i32,
            ice: (r.emission * r.hue * 4.) as i32,
        }
    }
}
fn dim(x: u32, d: i32) -> u32 {
    let v = |shift: u32, k: i32| (((x >> shift & 255) as i32 - d * k / 256).max(0) as u32) << shift;
    v(16, 220) | v(8, 256) | v(0, 200)
}
fn brighten(base: u32, flux: i32, ice: i32) -> u32 {
    // 8-bit factors, radiance in 10-bit fixed point.
    let r = (base >> 16) + ((flux * 138 - ice * 5 + (1 << 17)) >> 18) as u32;
    let g = (base >> 8 & 255) + ((flux * 248 - ice * 82 + (1 << 17)) >> 18) as u32;
    let b = (base & 255) + ((flux * 197 + ice * 82 + (1 << 17)) >> 18) as u32;
    r.min(255) << 16 | g.min(255) << 8 | b.min(255)
}
pub(super) struct Sky {
    x0: f32,
    y0: f32,
    step: f32,
    rays: Vec<[Strand; 2]>,
    night: Vec<u32>,
}
impl Sky {
    pub fn new(x0: f32, y0: f32, step: f32) -> Self {
        Self {
            x0,
            y0,
            step,
            rays: Vec::new(),
            night: Vec::new(),
        }
    }
    pub fn paint(
        &mut self,
        opening: Path,
        ms: u64,
        level: u8,
        w: usize,
        base: &[u32],
        dst: &mut [u32],
    ) {
        static PROFILE: std::sync::OnceLock<[u16; 2048]> = std::sync::OnceLock::new();
        let table = PROFILE.get_or_init(|| {
            std::array::from_fn(|i| {
                let v = (i as f32 - 512.) * 0.25;
                let shaft = if v > 0. { lobe(v / 115.) } else { lobe(v / 9.) };
                ((0.77 * shaft + 0.30 * lobe((v - 5.) / 13.) + 0.14 * lobe(v / 49.)) * 256. + 0.5)
                    as u16
            })
        });
        let wind = Wind::at(scene_seconds(ms), level, opening);
        let pad = (96. / self.step).ceil() as usize;
        self.rays.resize(w + pad * 2, [Strand::default(); 2]);
        let sine = phase_table();
        for (i, rays) in self.rays.iter_mut().enumerate() {
            let x = self.x0 + (i as f32 - pad as f32) * self.step;
            *rays = [
                Strand::from_ray(Ray::new(x, wind, false, sine)),
                Strand::from_ray(Ray::new(x, wind, true, sine)),
            ];
        }
        if self.night.len() != base.len() {
            self.night.clear();
            self.night.reserve(base.len());
            for (j, row) in base.chunks_exact(w).enumerate() {
                let y = self.y0 + j as f32 * self.step;
                let fade = soft((y - self.y0) / 38.) * soft((401. - y) / 48.);
                let baseline = 54. + 0.047 * y;
                self.night.extend(row.iter().enumerate().map(|(i, &p)| {
                    let x = self.x0 + i as f32 * self.step;
                    let fade = fade * soft((x - 344.) / 72.) * soft((1620. - x) / 100.);
                    let [_, g, b] = rgb(p);
                    let d = ((g - baseline).max(0.) * 0.49 + (b - baseline - 21.).max(0.) * 0.075)
                        * fade;
                    dim(p, (d + 0.5) as i32)
                }));
            }
        }
        for (j, ((row, out), night)) in base
            .chunks_exact(w)
            .zip(dst.chunks_exact_mut(w))
            .zip(self.night.chunks_exact(w))
            .enumerate()
        {
            let y = self.y0 + j as f32 * self.step;
            let fade = (soft((y - self.y0) / 38.) * soft((401. - y) / 48.) * 256.) as i32;
            let shift = (0.22 * (y - 247.) - 0.00085 * (y - 247.) * (y - 247.)).clamp(-91., 91.)
                / self.step;
            let first = (pad as f32 + shift) as usize;
            let y = (y * 8.) as i32;
            let light = |s: &Strand| {
                let idx = (((s.height - y) * s.softness >> 8) + 512).clamp(0, 2047);
                table[idx as usize] as i32
            };
            for (((&src, target), &color), pair) in
                row.iter().zip(out).zip(night).zip(&self.rays[first..])
            {
                if src > 0xffffff {
                    continue;
                }
                let [a, c] = pair;
                let fg = light(a);
                let bg = light(c);
                let ice = (fg * a.ice + bg * c.ice) * fade >> 8;
                let flux = (fg * a.green + bg * c.green) * fade >> 8;
                *target = brighten(color, flux, ice);
            }
        }
    }
}

// Two intersecting trains of capillary waves over a longer swell. Evaluate
// the surface normals at short horizontal intervals. Depth increases towards
// the viewer: ripples grow wider, travel faster and break up the two reflections.
pub(super) struct Water {
    x0: f32,
    y0: f32,
    step: f32,
}
impl Water {
    pub fn new(x0: f32, y0: f32, step: f32) -> Self {
        Self { x0, y0, step }
    }
    pub fn paint(
        &self,
        opening: Path,
        ms: u64,
        level: u8,
        w: usize,
        base: &[u32],
        dst: &mut [u32],
    ) {
        let now = scene_seconds(ms);
        let t = (now % 3000.) as f32 + opening.phase();
        let table = phase_table();
        let sin = |a: f32| table[(a * (8192. / std::f32::consts::TAU)) as i32 as usize & 8191];
        let wind = Wind::at((now - 0.152).max(0.), level, opening);
        // Follow the same projected front a little later. Extend the
        // reflection for a fan, and narrow it as the curtains converge.
        let storm = wind.gust(917.);
        let (shift, spread) = match wind.path {
            Path::East => (33. * ((wind.crest - 970.) / 112.).sin(), 38.),
            Path::West => (-33. * ((wind.crest - 920.) / 112.).sin(), 32.),
            Path::Unfold => (-10., 82.),
            Path::Gather => (23., -22.),
        };
        let origin = 864. + 12. * (1.42 * t).sin() + storm * shift;
        let width = 103. + storm * spread;
        let block: usize = if self.step > 1.6 {
            4
        } else if self.step < 0.67 {
            16
        } else {
            8
        };
        for (j, (row, out)) in base
            .chunks_exact(w)
            .zip(dst.chunks_exact_mut(w))
            .enumerate()
        {
            let d = (self.y0 + j as f32 * self.step - 530.).max(0.);
            let fade = soft(d / 12.)
                * soft((284. - d) / 98.)
                * (1. - 0.49 * unit(d / 232.))
                * (1. - 0.45 * bell((d - 181.) / 32.));
            let depth = unit(d / 210.);
            let theta = 41. * (1. + 0.031 * d).ln();
            let tide = (theta * 0.58 - t * 2.66).sin();
            let sample = |x: f32| {
                let a = sin(x * 0.027 + theta - 4.67 * t
                    + 1.1 * sin(x * 0.017 + 0.83 * t + std::f32::consts::FRAC_PI_2));
                let b = sin(x * 0.059 - 1.73 * theta
                    + 7.46 * t
                    + 1.8 * sin(theta * 0.18 + x * 0.012 - t * 0.46));
                let c = sin(x * 0.011 + theta * 2.24 - 5.28 * t + 1.8 * a);
                let slope = 0.51 * a + 0.28 * b + 0.21 * c + 0.12 * tide;
                let crest = (slope + 0.07).max(0.);
                let sky = lobe(
                    (x - origin + (17. + depth * 34.) * (a + 0.62 * b)) / (width + 46. * depth),
                );
                let band = lobe((x - 852.) / 315.);
                let small = wind.gust(x);
                let flux = (12. + 7. * small) * slope
                    + (0.56 + storm * 0.65)
                        * sky
                        * (65. * slope + 69. * crest * crest + 6. + 19. * storm)
                    + band * (21. + 11. * small) * crest * crest;
                let lamp = 1278. + (4. + 11. * depth) * (0.74 * a + 0.7 * b);
                let gold = lobe((x - lamp) / (5.1 + 11. * depth))
                    * soft((157. - d) / 70.)
                    * (66. + 73. * slope + 52. * crest * crest);
                let edge = soft((x - 243.) / 191.) * soft((1550. - x) / 158.) * wind.gain * fade;
                [
                    ((flux.max(0.) + flux.min(0.) * 0.57) * edge * 65536.) as i32,
                    (gold * edge * 65536.) as i32,
                ]
            };
            let shift = block.trailing_zeros();
            let mut l = sample(self.x0);
            for (k, (src, chunk)) in row.chunks(block).zip(out.chunks_mut(block)).enumerate() {
                let right = sample(self.x0 + ((k + 1) * block) as f32 * self.step);
                let x = self.x0 + (k * block) as f32 * self.step;
                let mut light = l[0];
                let step = (right[0] - light) >> shift;
                if (x - 1278.).abs() < 58. && d < 162. {
                    let mut gold = l[1];
                    let spec = (right[1] - gold) >> shift;
                    for (&p, to) in src.iter().zip(chunk) {
                        if p <= 0xffffff {
                            let [r, g, b] = rgb(p);
                            let cool = light as f32 / 65536.;
                            let warm = gold as f32 / 65536.;
                            let old = (r - b).max(0.) * 0.75 * fade;
                            *to = color(
                                r + 0.51 * cool + warm - old,
                                g + cool + 0.72 * warm - 0.60 * old,
                                b + 0.94 * cool + 0.29 * warm - 0.11 * old,
                            );
                        }
                        light += step;
                        gold += spec;
                    }
                } else {
                    for (&p, to) in src.iter().zip(chunk) {
                        if p <= 0xffffff {
                            let delta = (light + 32768) >> 16;
                            let r = ((p >> 16) as i32 + ((light + 65536) >> 17)).clamp(0, 255);
                            let g = ((p >> 8 & 255) as i32 + delta).clamp(0, 255);
                            let b =
                                ((p & 255) as i32 + ((light * 15 + 524288) >> 20)).clamp(0, 255);
                            *to = ((r << 16) | (g << 8) | b) as u32;
                        }
                        light += step;
                    }
                }
                l = right;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_handoffs_are_invisible_and_visit_every_path() {
        for opening in PATHS {
            let mut last = Wind::at(0., 1, opening);
            assert_eq!(last.path, opening);
            let mut visited = vec![opening];
            for tick in 1..=6000 {
                let wind = Wind::at(tick as f64 * 0.01, 1, opening);
                if last.path != wind.path {
                    for x in (243..=1620).step_by(9) {
                        assert_eq!(last.gust(x as f32), 0.);
                        assert_eq!(wind.gust(x as f32), 0.);
                    }
                    if visited.len() < PATHS.len() {
                        assert!(!visited.contains(&wind.path));
                        visited.push(wind.path);
                    }
                }
                last = wind;
            }
            assert_eq!(visited.len(), PATHS.len());
        }
    }

    #[test]
    fn first_gust_is_gentler_without_slowing_the_timer() {
        assert_eq!(scene_seconds(1500), 1.);
        assert_eq!(scene_seconds(7650), 5.1);
        let first = Wind::at(scene_seconds(990), 1, Path::East);
        let second = Wind::at(scene_seconds(9030), 1, Path::East);
        assert_eq!(first.power, 0.5);
        assert!(first.power < second.power);
        assert!((850.0..950.).contains(&first.crest));
        assert!(interval(990) < interval(4365));
    }
}
