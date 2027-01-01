//! The two ridges are hourly profiles. Shading below each ridge has no data
//! meaning. Dashes show the 30-day reference on the same scale as each solid line.
use super::*;

const W: i32 = 828;
const TOP: i32 = 138;
const HEIGHT: i32 = 177;
pub(super) const PLOT: Box2 = Box2(0, TOP, W, HEIGHT);
// Keep peaks below the reference key and clock. Both series have their own
// baseline. Each uses the same scale for today's marks and its reference.
const BASELINE: [f64; 2] = [155., 130.];
const RISE: [f64; 2] = [84., 96.];
const MARGIN: f64 = 42.;
const STEP: f64 = (W as f64 - 2. * MARGIN) / 24.;
fn position(hour: f64) -> f64 {
    MARGIN + STEP * hour
}
pub(super) const COLORS: [u32; 2] = [0x095e55, 0x405f80];
pub(super) fn series(p: launcher::Palette) -> [u32; 2] {
    if p.continuous() {
        p.series()
    } else if p.dark {
        [p.strong, p.blue]
    } else {
        COLORS
    }
}
const LIGHT: [u32; 2] = [0x539e8d, 0x819db6];

pub(super) fn hour_at(x: f64, y: f64) -> Option<usize> {
    if !(TOP as f64..(TOP + HEIGHT) as f64).contains(&y) || !(0.0..W as f64).contains(&x) {
        return None;
    }
    Some(((x - MARGIN) / STEP).floor().clamp(0., 23.) as usize)
}
type Lines = [Option<[f64; 24]>; 2];
#[derive(Clone, Copy, PartialEq)]
struct Input {
    values: Lines,
    mean: Lines,
    minute: Option<usize>,
    focus: Option<usize>,
    surface: (i32, i32),
}
pub(super) struct Reading {
    pub values: [[Option<u64>; 2]; 2],
}
impl Input {
    fn from_data(
        data: Option<&Totals>,
        row: usize,
        focus: Option<usize>,
        surface: (i32, i32),
    ) -> Self {
        let mut v = data
            .map_or([None; 2], |t| t.hours[row])
            .map(|s| s.map(|a| a.map(|n| n as f64)));
        let time = (row == 0).then(minute);
        if let Some(t) = time {
            for a in v.iter_mut().flatten() {
                a[t.div_ceil(60)..].fill(0.)
            }
        }
        Self {
            values: v,
            mean: if row == 0 {
                data.map_or([None; 2], |t| t.mean)
            } else {
                [None; 2]
            },
            minute: time,
            focus,
            surface,
        }
    }
    fn cutoff(&self) -> f64 {
        position(self.minute.unwrap_or(1440) as f64 / 60.)
    }
    fn night(&self) -> bool {
        self.minute.is_some_and(|t| !(6 * 60..19 * 60).contains(&t))
    }
    fn scale(&self, j: usize) -> f64 {
        self.values[j]
            .iter()
            .chain(self.mean[j].iter())
            .flatten()
            .copied()
            .fold(1., f64::max)
    }
    fn top(&self, j: usize, avg: bool, x: f64, scale: f64) -> Option<f64> {
        let line = if avg {
            self.mean[j].as_ref()
        } else {
            self.values[j].as_ref()
        }?;
        let mut z = (x - MARGIN) / STEP - 0.5;
        if !avg {
            if self.minute.is_some() && (x > self.cutoff() || self.minute == Some(0)) {
                return None;
            }
            // The last partial bucket ends at the progress marker, not at a future midpoint.
            if let Some(t) = self.minute {
                let last = t.div_ceil(60) - 1;
                let span = (t - last * 60) as f64 / 60.;
                if z > last as f64 - 1. {
                    z = (last as f64 - 1. + (z + 1. - last as f64) / (0.5 + span).min(1.))
                        .min(last as f64);
                }
            }
        }
        Some(BASELINE[j] - RISE[j] * curve(line, z) / scale)
    }
    fn read(&self, h: usize) -> Reading {
        let live = h * 60 < self.minute.unwrap_or(1440);
        let bins = |v: &Lines| v.map(|s| s.map(|a| a[h].round() as u64));
        Reading {
            values: [
                if live { bins(&self.values) } else { [None; 2] },
                bins(&self.mean),
            ],
        }
    }
}
// Shape-preserving cubic interpolation hits the exact hourly sample at each
// center. Local extrema get flat tangents, so no negative or inflated peaks.
pub(super) fn curve(v: &[f64], z: f64) -> f64 {
    let end = v.len() - 1;
    let z = z.clamp(0., end as f64);
    let i = z.floor() as usize;
    let u = z - i as f64;
    let at = |k: usize| v[k.min(end)];
    let tangent = |a: f64, b: f64| {
        if a * b <= 0. {
            0.
        } else {
            2. * a * b / (a + b)
        }
    };
    let a = at(i);
    let b = at(i + 1);
    let d0 = tangent(a - at(i.saturating_sub(1)), b - a);
    let d1 = tangent(b - a, at(i + 2) - b);
    a + (b - a) * u * u * (3. - 2. * u) + u * (1. - u) * ((1. - u) * d0 - u * d1)
}
pub(super) fn mix(bg: u32, fg: u32, f: f64) -> u32 {
    let a = (f.clamp(0., 1.) * 256.) as u32;
    let ch = |n: u32| ((((bg >> n) & 255) * (256 - a) + ((fg >> n) & 255) * a) >> 8) << n;
    ch(0) | ch(8) | ch(16)
}
fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
struct Print {
    width: usize,
    height: usize,
    sx: f64,
    sy: f64,
    input: Input,
    palette: launcher::Palette,
    pixels: Vec<u32>,
}

// Store finished, display-sized layers, never a copy per hour. One slot per
// period and highlighted series avoids evicting Today on a brief hover.
struct Cached {
    input: Input,
    palette: launcher::Palette,
    pixels: buffer::Dib,
}
thread_local! {static CACHE:RefCell<[Option<Cached>;6]>=const{RefCell::new([const {None};6])};}
pub(super) fn clear() {
    CACHE.with(|v| v.replace(Default::default()));
}

fn plot(c: &Canvas, input: Input, palette: launcher::Palette, hour: Option<usize>) {
    if !c.visible(PLOT) {
        return;
    }
    let r = PLOT.rect(c.s);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let slot = usize::from(input.minute.is_none()) * 3 + input.focus.map_or(0, |i| i + 1);
    // Bound the retained memory for high DPI even if all six views are used.
    let retain = (24 * 1024 * 1024 / (w.max(1) as usize * h.max(1) as usize * 4)).clamp(1, 6);
    CACHE.with(|cache| unsafe {
        let mut layers = cache.borrow_mut();
        if layers[slot].as_ref().is_none_or(|l| {
            l.input != input || l.palette != palette || l.pixels.width != w || l.pixels.height != h
        }) {
            layers[slot] = None;
            for layer in layers.iter_mut() {
                if layer.as_ref().is_some_and(|l| {
                    l.palette != palette || l.pixels.width != w || l.pixels.height != h
                }) {
                    *layer = None;
                }
            }
            while layers.iter().flatten().count() >= retain {
                let i = layers.iter().rposition(Option::is_some).unwrap();
                layers[i] = None;
            }
            let art = Print::new(input, palette, w as usize, h as usize);
            let Some(image) = buffer::Dib::pixels(w, h, |dst| dst.copy_from_slice(&art.pixels))
            else {
                raster(c, PLOT, art.width, art.height, &art.pixels);
                return;
            };
            layers[slot] = Some(Cached {
                input,
                palette,
                pixels: image,
            });
        }
        let layer = layers[slot].as_ref().unwrap();
        let margin = if palette.tactile() {
            (16. * c.s).round() as i32
        } else {
            0
        };
        BitBlt(
            c.dc,
            r.left + margin,
            r.top,
            w - 2 * margin,
            h,
            layer.pixels.raw(),
            margin,
            0,
            SRCCOPY,
        );
    });
    if let Some(hour) = hour {
        cursor(c, input, hour, palette);
    }
}
fn cursor(c: &Canvas, input: Input, hour: usize, palette: launcher::Palette) {
    use windows_sys::Win32::Graphics::GdiPlus as gp;
    let s = c.s as f32;
    let at = position(hour as f64 + 0.5).min(if hour * 60 < input.minute.unwrap_or(1440) {
        input.cutoff()
    } else {
        W as f64
    });
    let x = at as f32 * s;
    unsafe {
        let Some(g) = c.graphics() else { return };
        let ctx = g.graphics();
        gp::GdipSetPenColor(g.pen(), if palette.dark { 0xdfeceff4 } else { 0xdf183632 });
        gp::GdipSetPenWidth(g.pen(), s.max(1.));
        for y in (TOP + 1..TOP + HEIGHT - 1).step_by(5) {
            gp::GdipDrawLine(ctx, g.pen(), x, y as f32 * s, x, (y + 2) as f32 * s);
        }
        for j in [1, 0] {
            for reference in [true, false] {
                let Some(y) = input.top(j, reference, at, input.scale(j)) else {
                    continue;
                };
                let y = (TOP as f32 + y as f32) * s;
                for (radius, color) in [
                    (4.4, palette.on_accent()),
                    (3.3, series(palette)[j]),
                    (if reference { 1.85 } else { 0. }, palette.on_accent()),
                ] {
                    if radius > 0. {
                        let r = radius * s;
                        gp::GdipSetSolidFillColor(g.brush(), 0xff000000 | color);
                        gp::GdipFillEllipse(ctx, g.brush(), x - r, y - r, 2. * r, 2. * r);
                    }
                }
            }
        }
    }
}
impl Print {
    fn new(input: Input, palette: launcher::Palette, width: usize, height: usize) -> Self {
        let mut p = Self {
            input,
            palette,
            width,
            height,
            sx: width as f64 / W as f64,
            sy: height as f64 / HEIGHT as f64,
            pixels: vec![palette.paper; width * height],
        };
        p.sky();
        for j in [1, 0] {
            p.mountain(j, true);
            p.mountain(j, false);
        }
        for j in [1, 0] {
            p.reference(j)
        }
        if input.minute.is_some() {
            let x = input.cutoff();
            p.guide(
                x,
                if palette.continuous() { 24. } else { 31. },
                if palette.continuous() {
                    palette.accent
                } else if palette.dark {
                    if input.night() {
                        0xc9d6ee
                    } else {
                        0xebcb8b
                    }
                } else if input.night() {
                    0x606da2
                } else {
                    0xc0843d
                },
                0.54,
            );
            for j in [1, 0] {
                if input.focus.is_none_or(|m| m == j) {
                    if let Some(y) = input.top(j, false, x, input.scale(j)) {
                        p.bead(x, y, series(palette)[j], false)
                    }
                }
            }
        }
        p
    }
    fn sky(&mut self) {
        if self.palette.tactile() {
            // Half an hour per square. Draw with the plot so a cursor or
            // change of DPI reuses exactly the same alignment as the series.
            let sq = STEP * 0.5;
            for py in 0..self.height {
                let y = (py as f64 + 0.5) / self.sy;
                let horizontal = (y - BASELINE[0] + 0.5 / self.sy).rem_euclid(sq) < 1. / self.sy;
                for px in 0..self.width {
                    let x = (px as f64 + 0.5) / self.sx;
                    let slot = x - MARGIN + 0.5 / self.sx;
                    let vertical = slot.rem_euclid(sq) < 1. / self.sx;
                    let major = slot.rem_euclid(6. * STEP) < 1. / self.sx;
                    self.pixels[py * self.width + px] = if major {
                        0xc4d7ce
                    } else if horizontal || vertical {
                        0xe3e8db
                    } else {
                        0xfff9e9
                    };
                }
            }
            return;
        }
        let sun = self
            .input
            .minute
            .filter(|_| !self.palette.continuous())
            .map(|_| (self.input.cutoff(), 18.));
        let night = self.input.night();
        let (glow, upper, lower) = if night && self.palette.dark {
            (0x859ed4, 0xf4f8ff, 0xb2d9ff)
        } else if night {
            (0xc9d6ee, 0x536e9b, 0x91b1cf)
        } else {
            (0xffe1ad, 0xe89d51, 0xffcf80)
        };
        let mut seed = 513u32;
        let columns = (0..self.width)
            .map(|px| {
                let x = (px as f64 + 0.5) / self.sx;
                (
                    x,
                    (x - MARGIN + 0.5 / self.sx).rem_euclid(6. * STEP) < 1. / self.sx,
                )
            })
            .collect::<Vec<_>>();
        for py in 0..self.height {
            let y = (py as f64 + 0.5) / self.sy;
            let horizon = (y / HEIGHT as f64 * std::f64::consts::PI).sin().powi(2);
            let sky = mix(
                self.palette.paper,
                mix(self.palette.paper, 0x88aca9, 0.19),
                horizon,
            );
            let alpha = 0.16 * smooth((y - 30.) / 60.);
            let (top, bottom) = self.input.surface;
            let v = ((TOP - top) as f64 + y) / (bottom - top) as f64;
            let mut scanline = self.palette.scanline(v, self.width, bottom - top);
            for (px, &(x, guide)) in columns.iter().enumerate() {
                let mut value = scanline.as_mut().and_then(Iterator::next).unwrap_or(sky);
                if let Some((sx, sy)) = sun {
                    let dd = (x - sx).powi(2) + (y - sy).powi(2);
                    if dd < 4096. {
                        value = mix(
                            value,
                            glow,
                            0.58 * (1. - dd / 4096.).powi(4) * smooth(y / 17.),
                        );
                        if dd < 121. {
                            let mask = if night {
                                let r = (x - sx - 4.8).hypot(y - sy + 4.6);
                                ((r - 9.6) * 3.).clamp(0., 1.)
                            } else {
                                1.
                            };
                            value = mix(
                                value,
                                mix(upper, lower, (y - 7.) / 20.),
                                ((10.6 - dd.sqrt()) * 3.).clamp(0., 1.) * mask,
                            )
                        }
                    }
                }
                if guide && y > 30. {
                    value = mix(value, 0x739990, alpha)
                }
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                self.pixels[py * self.width + px] = mix(
                    value,
                    if seed >> 31 == 0 { 0x132c34 } else { 0xffffff },
                    0.011 * horizon,
                );
            }
        }
        if self.palette.dark {
            let mut noise = || {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed as f64 / u32::MAX as f64
            };
            for _ in 0..44 {
                let x = 3. + noise() * 822.;
                let y = 6. + noise() * 82.;
                if (y < 34. && !(192.0..660.).contains(&x))
                    || sun.is_some_and(|(u, v)| (x - u).hypot(y - v) < 19.)
                {
                    continue;
                }
                let r = 0.3 + 0.65 * noise();
                for px in ((x - r) * self.sx) as usize
                    ..(((x + r) * self.sx).ceil() as usize).min(self.width)
                {
                    let dx = (px as f64 + 0.5) / self.sx - x;
                    self.stroke(px, y, (r * r - dx * dx).max(0.).sqrt(), 0xe5f6ff, 0.6 * r);
                }
            }
        }
    }
    fn stroke(&mut self, px: usize, y: f64, r: f64, color: u32, a: f64) {
        let mid = y * self.sy;
        let half = r * self.sy;
        for py in
            (mid - half).floor().max(0.) as usize..((mid + half).ceil() as usize).min(self.height)
        {
            let dest = &mut self.pixels[py * self.width + px];
            *dest = mix(
                *dest,
                color,
                a * ((mid + half).min(py as f64 + 1.) - (mid - half).max(py as f64)).clamp(0., 1.),
            )
        }
    }
    fn guide(&mut self, x: f64, y: f64, color: u32, a: f64) {
        let x = (x * self.sx).round() as usize;
        let half = (self.sx * 0.59).round().max(1.) as usize;
        for py in ((y * self.sy) as usize)..self.height {
            if (py as f64 / self.sy) % 4. > 2. {
                continue;
            }
            for px in x.saturating_sub(half)..(x + half).min(self.width) {
                let dst = &mut self.pixels[py * self.width + px];
                *dst = mix(*dst, color, a)
            }
        }
    }
    fn bead(&mut self, x: f64, y: f64, color: u32, hollow: bool) {
        let x = x.clamp(4.5, W as f64 - 4.5);
        for px in ((x - 4.5) * self.sx) as usize..(((x + 4.5) * self.sx) as usize).min(self.width) {
            let dx = (px as f64 + 0.5) / self.sx - x;
            for (r, ink) in [
                (4.4, self.palette.on_accent()),
                (3.3, color),
                (if hollow { 1.85 } else { 0. }, self.palette.on_accent()),
            ] {
                if dx.abs() < r {
                    self.stroke(px, y, (r * r - dx * dx).sqrt(), ink, 1.)
                }
            }
        }
    }
    fn mountain(&mut self, j: usize, avg: bool) {
        let peak = self.input.scale(j);
        let emphasis = if self.input.focus.is_some_and(|m| m != j) {
            0.15
        } else {
            1.
        };
        let mut last = [0.; 7];
        let edge = self.input.cutoff();
        if (if avg {
            self.input.mean[j]
        } else {
            self.input.values[j]
        })
        .is_none()
        {
            return;
        }
        let base = BASELINE[j];
        let (tint, crest) = if self.palette.continuous() {
            (
                mix(series(self.palette)[j], self.palette.selected, 0.65),
                series(self.palette)[j],
            )
        } else if self.palette.dark {
            ([0x428d91, 0x637abc][j], series(self.palette)[j])
        } else if j == 1 {
            (0x7699b1, 0x345d7c)
        } else {
            (0x399381, 0x086257)
        };
        let cap = if self.palette.continuous() || self.palette.tactile() {
            mix(self.palette.paper, crest, if avg { 0.09 } else { 0.35 })
        } else if avg {
            mix(self.palette.paper, tint, 0.34)
        } else {
            mix(tint, crest, if self.palette.dark { 0.12 } else { 0.72 })
        };
        let gradient = std::array::from_fn::<_, 512, _>(|i| {
            let u = i as f64 / 511.;
            (
                mix(cap, self.palette.paper, 0.14 + 0.86 * smooth(u)),
                1. - smooth((u - 0.62) / 0.38),
            )
        });
        for px in 0..self.width {
            let x = (px as f64 + 0.5) / self.sx;
            let Some(y) = self.input.top(j, avg, x, peak) else {
                break;
            };
            let high = smooth((base - y) / 20.);
            let depth = HEIGHT as f64 - y;
            let falloff = if !avg && self.input.minute.is_some() {
                smooth((edge - x) / 13.)
            } else {
                1.
            };
            let strength = emphasis
                * falloff
                * (0.12 + 0.88 * high)
                * if self.palette.tactile() { 0.32 } else { 1. };
            let scale = 511. / (self.sy * depth);
            let start = (y * self.sy).round() as usize;
            for py in start..self.height {
                let idx = ((py as f64 + 0.5 - y * self.sy) * scale + 0.5) as usize;
                let (ink, fade) = gradient[idx.min(511)];
                let dst = &mut self.pixels[py * self.width + px];
                *dst = mix(*dst, ink, strength * fade);
            }
            if avg {
                continue;
            }
            let ridges = if self.palette.continuous() || self.palette.tactile() {
                1
            } else {
                last.len()
            };
            for (index, prev) in last.iter_mut().take(ridges).enumerate() {
                let u = index as f64 / 7.;
                let wave =
                    (x * 0.037 + u * 3. + j as f64).sin() + (x * 0.091 - u * 4.8).cos() * 0.47;
                let trail =
                    y + depth * (u * 0.76 + 0.072 * wave * (std::f64::consts::PI * u).sin());
                let slope = if px == 0 {
                    0.
                } else {
                    (trail - *prev) * self.sx
                };
                *prev = trail;
                if index == 0 {
                    if self.palette.dark {
                        self.stroke(px, trail, 3.4, crest, 0.10 * strength);
                    }
                    self.stroke(
                        px,
                        trail,
                        0.92 * (1. + slope * slope).sqrt(),
                        crest,
                        emphasis * (0.6 + 0.4 * high),
                    )
                } else {
                    self.stroke(
                        px,
                        trail,
                        0.36 * (1. + slope * slope).sqrt(),
                        if self.palette.dark { crest } else { 0xffffff },
                        strength * (0.92 - 0.52 * u),
                    )
                }
            }
        }
    }
    fn reference(&mut self, j: usize) {
        let peak = self.input.scale(j);
        let color = if self.palette.dark {
            [0x72b6b2, 0x8ba4d2][j]
        } else if self.palette.continuous() {
            mix(self.palette.series()[j], self.palette.paper, 0.30)
        } else {
            LIGHT[j]
        };
        let fade = if self.input.focus.is_some_and(|m| m != j) {
            0.18
        } else {
            1.
        };
        let mut last = 0.;
        let mut length = 0.;
        for px in 0..self.width {
            let x = (px as f64 + 0.5) / self.sx;
            let Some(y) = self.input.top(j, true, x, peak) else {
                break;
            };
            let slope = if px == 0 { 0. } else { (y - last) * self.sx };
            last = y;
            length += (1. + slope * slope).sqrt() / self.sx;
            if length % 6.0 < 3.5 {
                self.stroke(
                    px,
                    y,
                    1.1 * (1. + slope * slope).sqrt(),
                    self.palette.paper,
                    0.65 * fade,
                );
                self.stroke(px, y, 0.58 * (1. + slope * slope).sqrt(), color, fade)
            }
        }
    }
}
#[cfg(test)]
thread_local! {pub(super) static CLOCK:Cell<usize>=const{Cell::new(690)};}
#[cfg(test)]
fn minute() -> usize {
    CLOCK.with(Cell::get)
}
#[cfg(not(test))]
fn minute() -> usize {
    use chrono::Timelike;
    Local::now().num_seconds_from_midnight() as usize / 60
}
pub(super) fn draw(
    c: &Canvas,
    row: usize,
    focus: Option<usize>,
    hour: Option<usize>,
    data: Option<&Totals>,
    palette: launcher::Palette,
    surface: (i32, i32),
) -> Option<Reading> {
    if c.dc == 0 {
        return None;
    }
    let sub = palette.soft;
    let input = Input::from_data(data, row, focus, surface);
    let reference = input.mean.iter().any(Option::is_some);
    let values = data.map_or([None; 2], |t| t.hours[row]);
    let partial = values
        .iter()
        .zip(row_values(data, &Local::now().date_naive().to_string())[row])
        .any(|(v, n)| {
            v.as_ref()
                .and_then(|b| b.iter().try_fold(0u64, |s, x| s.checked_add(*x)))
                != n
        });
    if input.values == [None; 2] && !reference {
        label(
            c,
            Box2(0, TOP + 64, W, 44),
            if WAIT.with(|v| v.borrow().is_some()) {
                "正在读取…"
            } else if data.is_some_and(|t| t.read_failed) {
                "统计读取失败"
            } else {
                "暂无分时记录"
            },
            14,
            sub,
            DT_CENTER,
            false,
        );
        return None;
    }
    plot(c, input, palette, hour);
    let st = style();
    if let Some(h) = hour {
        let end = match input.minute {
            Some(t) if t / 60 == h && t % 60 != 0 => format!("{:02}:{:02}", t / 60, t % 60),
            _ => format!("{:02}:00", h + 1),
        };
        preferences::ink(
            c,
            Box2(0, TOP + HEIGHT, W, 30),
            &format!("{:02}:00 – {end}", h),
            st.secondary,
            palette.ink,
            DT_CENTER,
            true,
            &st.digits,
        );
        return Some(input.read(h));
    }
    let caption = if data.is_some_and(|t| t.read_failed) {
        "上次数据"
    } else if data.is_some_and(|t| t.input_pending() || t.wind_pending) {
        "已入账"
    } else if partial {
        "部分时段"
    } else {
        ""
    };
    if !caption.is_empty() {
        label(
            c,
            Box2(79, TOP + HEIGHT, 78, 29),
            caption,
            12,
            palette.warning(0x8b6230),
            DT_CENTER,
            false,
        );
    }
    for i in 0..5 {
        let x = position((6 * i) as f64).round() as i32;
        preferences::ink(
            c,
            Box2(x - 23, TOP + HEIGHT, 46, 29),
            &format!("{:02}", i * 6),
            st.secondary,
            sub,
            DT_CENTER,
            st.bold,
            &st.digits,
        );
    }
    if reference {
        let x = if input.cutoff() > W as f64 / 2. {
            34
        } else {
            W - 181
        };
        for dx in [0, 8, 16] {
            c.block(Box2(x + dx, TOP + 16, 5, 2), sub, 0);
        }
        label(
            c,
            Box2(x + 26, TOP, 127, 32),
            "近 30 天均值",
            12,
            sub,
            DT_LEFT,
            false,
        );
    } else if row == 1 {
        label(
            c,
            Box2(34, TOP, 178, 32),
            "累计分时",
            12,
            sub,
            DT_LEFT,
            false,
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graph_samples_ticks_and_pointer_share_one_time_axis() {
        let y = (TOP + 50) as f64;
        assert!(position(0.) > 11. && position(24.) < W as f64 - 11.);
        assert_eq!(hour_at(-1., y), None);
        assert_eq!(hour_at(0., y), Some(0));
        assert_eq!(hour_at(W as f64 - 1., y), Some(23));
        assert_eq!(hour_at(W as f64, y), None);
        for i in 0..24 {
            assert_eq!(hour_at(position(i as f64), y), Some(i));
            assert_eq!(hour_at(position(i as f64 + 0.99), y), Some(i));
        }
    }
    #[test]
    fn ridge_preserves_samples_and_range() {
        let a: [f64; 24] = std::array::from_fn(|i| ((i * i * 589) % 37) as f64);
        for i in 0..23 {
            assert_eq!(curve(&a, i as f64), a[i]);
            for k in 0..100 {
                let v = curve(&a, i as f64 + k as f64 / 100.);
                assert!((a[i].min(a[i + 1])..=a[i].max(a[i + 1])).contains(&v))
            }
        }
    }
    #[test]
    fn future_readout_exposes_reference_only() {
        let mut input = Input {
            values: [Some([100.; 24]); 2],
            mean: [Some([22.; 24]); 2],
            minute: Some(630),
            focus: None,
            surface: (69, 640),
        };
        assert_eq!(input.read(10).values, [[Some(100); 2], [Some(22); 2]]);
        assert_eq!(input.read(11).values, [[None; 2], [Some(22); 2]]);
        assert!(input.top(0, false, input.cutoff() + 0.01, 100.).is_none());
        input.minute = Some(0);
        assert!(input.top(0, false, 0., 100.).is_none());
        assert_eq!(input.read(0).values[0], [None; 2]);
    }
}
