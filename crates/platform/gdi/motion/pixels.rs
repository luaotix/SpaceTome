//! Non-accumulating modulation of uncovered background pixels.
//! No readback from the display, no displacement or interpolation of UI.
use super::*;

#[derive(Clone, Copy)]
pub struct Tint {
    /// Maximum change per channel in natural mode, in 8-bit sRGB steps.
    pub peak: [u8; 3],
    pub phase: [u8; 2],
}

// The two unused high bytes store phase offsets. Keep the hot loop's
// working set at twelve bytes per moving pixel, including its occlusion.
struct Point {
    index: u32,
    base: u32,
    peak: u32,
}
impl Point {
    fn new(index: u32, base: u32, tint: Tint) -> Self {
        // Limit once at construction so adding any signed wave never
        // carries into the next channel, even in the white lamp core.
        let [r, g, b] = std::array::from_fn(|i| {
            let value = (base >> (16 - 8 * i)) as u8;
            tint.peak[i].min(value).min(255 - value)
        });
        Self {
            index,
            base: (base & 0xffffff) | u32::from(tint.phase[0]) << 24,
            peak: u32::from_be_bytes([tint.phase[1], r, g, b]),
        }
    }
}

pub(super) struct Mask {
    key: u64,
    bounds: RECT,
    brush: Brush,
}

/// Per-layer timing, independent of any theme or specific colour scheme.
/// Periods and delays are in milliseconds. A zero glide gives steady motion.
#[derive(Clone, Copy)]
pub struct Timing {
    pub periods: [u32; 2],
    pub glide_ms: u16,
    pub delay_ms: u16,
}
impl Timing {
    fn phase(self, elapsed: u64) -> (u64, f32) {
        let ms = elapsed.saturating_sub(u64::from(self.delay_ms));
        let span = u64::from(self.glide_ms);
        if span == 0 {
            return (ms, 1.);
        }
        // Integrate a linear slowdown from 4x to 1x. The phase and
        // velocity both join the steady wave without a cut or restart.
        // Compute once per patch, never in the pixel loop.
        let x = ms.min(span) as f32 / span as f32;
        let travel = (1.5 * span as f32 * x * (2. - x)).round() as u64;
        let gain = 1. - 0.34 * x * x * (3. - 2. * x);
        (ms.saturating_add(travel), gain)
    }
}

struct Waves {
    first: [i16; 256],
    second: [i16; 256],
}
impl Waves {
    fn new(elapsed: u64, timing: Timing, level: u8) -> Self {
        let (ms, gain) = timing.phase(elapsed);
        let periods = timing.periods;
        let wave = |period: u32, weight: f32| {
            // Reduce the clock before converting to float. The period of
            // one fold must not drift or lose resolution after days of use.
            let p = period.max(1000) as u64;
            let offset = (ms % p) as f32 / p as f32;
            std::array::from_fn(|i| {
                let phase = i as f32 / 256. - offset;
                (weight * (phase * std::f32::consts::TAU).sin()).round() as i16
            })
        };
        let gain = gain
            * match level {
                1 => 144.,
                2 => 256.,
                _ => 0.,
            };
        Self {
            first: wave(periods[0], gain * 0.69),
            second: wave(periods[1], gain * 0.31),
        }
    }
    #[inline(always)]
    fn color(&self, p: &Point) -> u32 {
        let k =
            i32::from(self.first[(p.base >> 24) as usize] + self.second[(p.peak >> 24) as usize]);
        let magnitude = k.unsigned_abs();
        // Packed red and blue lanes have eight spare bits each.
        let rb = (((p.peak & 0xff00ff) * magnitude + 0x800080) >> 8) & 0xff00ff;
        let g = (((p.peak >> 8) & 255) * magnitude + 128) & 0xff00;
        let sign = (k >> 31) as u32;
        (p.base & 0xffffff).wrapping_add(((rb | g) ^ sign).wrapping_sub(sign))
    }
}

type Paint = Box<dyn FnMut(u64, u8, usize, &[u32], &mut [u32])>;
pub(super) struct Brush(Kind);
enum Kind {
    Sparse(Timing, Vec<Point>),
    Dense {
        base: Vec<u32>,
        cadence: fn(u64) -> u32,
        paint: Paint,
    },
}
impl Brush {
    pub fn field(
        input: &[u32],
        cadence: fn(u64) -> u32,
        paint: impl FnMut(u64, u8, usize, &[u32], &mut [u32]) + 'static,
    ) -> Self {
        Self(Kind::Dense {
            base: input.iter().map(|p| p & 0xffffff).collect(),
            cadence,
            paint: Box::new(paint),
        })
    }
    pub fn tints(
        input: &[u32],
        rect: RECT,
        timing: Timing,
        mut sample: impl FnMut(i32, i32, u32) -> Option<Tint>,
    ) -> Option<Self> {
        let w = rect.right - rect.left;
        let mut points = Vec::with_capacity(input.len() / 3);
        for (y, row) in input.chunks_exact(w as usize).enumerate() {
            for (x, &base) in row.iter().enumerate() {
                let base = base & 0x00ffffff;
                if let Some(tint) = sample(rect.left + x as i32, rect.top + y as i32, base) {
                    if tint.peak != [0; 3] {
                        points.push(Point::new((y * w as usize + x) as u32, base, tint));
                    }
                }
            }
        }
        if points.is_empty() {
            return None;
        }
        Some(Self(Kind::Sparse(timing, points)))
    }
}

pub(super) struct Patch {
    pub rect: RECT,
    pub key: u64,
    _selection: Selection,
    _bitmap: Object,
    memory: MemoryDc,
    bits: *mut u32,
    width: usize,
    n: usize,
    brush: Brush,
}

// Only the producer writes the DIB, on its own window thread. An unflagged
// index means the background pixel survived painting the controls.
const OCCLUDED: u32 = 1 << 31;
impl Patch {
    pub fn cadence(&self, ms: u64) -> Option<u32> {
        match &self.brush.0 {
            Kind::Dense { cadence, .. } => Some(cadence(ms)),
            Kind::Sparse(..) => None,
        }
    }
    pub fn mask(self) -> Mask {
        Mask {
            key: self.key,
            bounds: self.rect,
            brush: self.brush,
        }
    }
    pub fn new(
        dc: HDC,
        rect: RECT,
        key: u64,
        spare: &mut Vec<Mask>,
        make: impl FnOnce(&[u32], RECT) -> Option<Brush>,
    ) -> Option<Self> {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > MAX_AREA {
            return None;
        }
        let n = (w * h) as usize;
        let memory = MemoryDc::new(dc);
        if memory.raw() == 0 {
            return None;
        }
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            let head = &mut info.bmiHeader;
            head.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as _;
            head.biWidth = w;
            head.biHeight = -h;
            head.biPlanes = 1;
            head.biBitCount = 32;
            let mut raw = std::ptr::null_mut();
            let bitmap = Object::from_raw(CreateDIBSection(
                memory.raw(),
                &info,
                DIB_RGB_COLORS,
                &mut raw,
                0,
                0,
            ));
            if bitmap.raw() == 0 || raw.is_null() {
                return None;
            }
            let selection = Selection::select(memory.raw(), bitmap.raw());
            if !selection.valid() {
                return None;
            }
            if let Some(i) = spare
                .iter()
                .position(|m| m.key == key && same(m.bounds, rect))
            {
                let brush = spare.swap_remove(i).brush;
                return Some(Self {
                    rect,
                    key,
                    _selection: selection,
                    _bitmap: bitmap,
                    memory,
                    bits: raw.cast(),
                    width: w as usize,
                    n,
                    brush,
                });
            }
            if BitBlt(memory.raw(), 0, 0, w, h, dc, rect.left, rect.top, SRCCOPY) == 0
                || GdiFlush() == 0
            {
                return None;
            }
            let bits = raw.cast::<u32>();
            let input = std::slice::from_raw_parts(bits, n);
            let brush = make(input, rect)?;
            Some(Self {
                rect,
                key,
                _selection: selection,
                _bitmap: bitmap,
                memory,
                bits,
                width: w as usize,
                n,
                brush,
            })
        }
    }

    /// Refresh only the invalid part of the final, fully composited buffer.
    /// Text, anti-aliasing, icons, charts and selection backgrounds win.
    pub fn update(&mut self, dc: HDC, dirty: RECT, phase: Option<(u64, u8)>) -> bool {
        unsafe {
            let mut r = zeroed();
            if IntersectRect(&mut r, &self.rect, &dirty) == 0 {
                return true;
            }
            let x0 = (r.left - self.rect.left) as usize;
            let x1 = (r.right - self.rect.left) as usize;
            let y0 = (r.top - self.rect.top) as usize;
            let y1 = (r.bottom - self.rect.top) as usize;
            if BitBlt(
                self.memory.raw(),
                x0 as _,
                y0 as _,
                r.right - r.left,
                r.bottom - r.top,
                dc,
                r.left,
                r.top,
                SRCCOPY,
            ) == 0
                || GdiFlush() == 0
            {
                return false;
            }
            let data = std::slice::from_raw_parts_mut(self.bits, self.n);
            match &mut self.brush.0 {
                Kind::Dense { base, paint, .. } => {
                    for y in y0..y1 {
                        let range = y * self.width + x0..y * self.width + x1;
                        for (src, &pixel) in base[range.clone()].iter_mut().zip(&data[range]) {
                            *src &= 0xffffff;
                            if *src != pixel & 0xffffff {
                                *src |= OCCLUDED;
                            }
                        }
                    }
                    if let Some((ms, level)) = phase {
                        paint(ms, level, self.width, base, data);
                    }
                }
                Kind::Sparse(timing, points) => {
                    let waves = phase.map(|(ms, level)| Waves::new(ms, *timing, level));
                    let start = points
                        .partition_point(|p| ((p.index & !OCCLUDED) as usize) < y0 * self.width);
                    let whole = x0 == 0 && x1 == self.width;
                    for point in &mut points[start..] {
                        let n = (point.index & !OCCLUDED) as usize;
                        if n >= y1 * self.width {
                            break;
                        }
                        if whole || (x0..x1).contains(&(n % self.width)) {
                            point.index = n as u32;
                            if (data[n] ^ point.base) & 0x00ffffff != 0 {
                                point.index |= OCCLUDED;
                            } else if let Some(ref waves) = waves {
                                data[n] = waves.color(point);
                            }
                        }
                    }
                }
            }
            if phase.is_some() {
                BitBlt(
                    dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    self.memory.raw(),
                    x0 as i32,
                    y0 as i32,
                    SRCCOPY,
                );
            }
            true
        }
    }

    pub fn paint(&mut self, target: HDC, offset: [i32; 2], ms: u64, level: u8) {
        let r = self.rect;
        if target == 0 || unsafe { GdiFlush() } == 0 {
            return;
        }

        // The buffer always starts from the exact original RGB for this
        // phase. In particular, a paused frame can never compound the tint.
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, self.n) };
        match &mut self.brush.0 {
            Kind::Dense { base, paint, .. } => paint(ms, level, self.width, base, pixels),
            Kind::Sparse(timing, points) => {
                let waves = Waves::new(ms, *timing, level);
                for p in points {
                    if p.index & OCCLUDED == 0 {
                        pixels[p.index as usize] = waves.color(p);
                    }
                }
            }
        }
        unsafe {
            BitBlt(
                target,
                r.left + offset[0],
                r.top + offset[1],
                r.right - r.left,
                r.bottom - r.top,
                self.memory.raw(),
                0,
                0,
                SRCCOPY,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn entrance_is_fast_then_continuous_and_delay_is_local() {
        let sky = Timing {
            periods: [6067, 4507],
            glide_ms: 1600,
            delay_ms: 0,
        };
        let water = Timing {
            delay_ms: 156,
            ..sky
        };
        assert_eq!(sky.phase(0), (0, 1.));
        assert_eq!(water.phase(155), sky.phase(0));
        assert!(sky.phase(500).0 > 3 * 500);
        let mut last = sky.phase(0);
        for now in 1..=3200 {
            let next = sky.phase(now);
            assert_eq!(water.phase(now + 156), next);
            assert!((1..=4).contains(&(next.0 - last.0)));
            assert!(next.1 <= last.1 + 1e-6 && next.1 >= 0.65);
            if now >= 1600 {
                assert_eq!(next.0 - last.0, 1);
                assert!((next.1 - 0.66).abs() < 1e-6);
            }
            last = next;
        }
        let timing = Timing {
            glide_ms: 0,
            delay_ms: 0,
            ..sky
        };
        assert_eq!(timing.phase(35_000), (35_000, 1.));
    }
    #[test]
    fn smooth_bounded_and_reversible() {
        for base in [0x000000, 0x143476, 0xfdfdff] {
            let p = Point::new(
                0,
                base,
                Tint {
                    peak: [16, 24, 18],
                    phase: [241, 73],
                },
            );
            let color = |ms, level| {
                Waves::new(
                    ms,
                    Timing {
                        periods: [17497, 8249],
                        glide_ms: 0,
                        delay_ms: 0,
                    },
                    level,
                )
                .color(&p)
            };
            let mut last = color(0, 1);
            for ms in (0..30000).step_by(66) {
                assert_eq!(color(ms, 0), base);
                let pixel = color(ms, 1);
                for s in [16, 8, 0] {
                    let delta = |q: u32| ((pixel >> s) as u8).abs_diff((q >> s) as u8);
                    assert!(delta(last) <= 1 && delta(base) <= 14);
                }
                last = pixel;
            }
            assert_eq!(color(15, 2), color(15 + 17497 * 8249 * 7703u64, 2));
        }
    }
}
