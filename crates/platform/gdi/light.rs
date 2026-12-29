//! A small decorative light layer for a window-wide gradient. The renderer
//! accepts only RGB values and pixels. Native controls and the WebView use
//! the same drawing at their own scale, including fractional display DPIs.
use super::*;
use std::cell::RefCell;
use windows_sys::Win32::Foundation::RECT;

#[derive(PartialEq, Eq, Clone, Copy)]
pub struct Light {
    pub width: i32,
    pub height: i32,
    colors: [u32; 3],
}

struct Ribbon {
    image: Layer,
    // Coverage from the exact same filaments used to paint the static edge.
    alpha: Vec<u8>,
}
impl Light {
    /// One aspect ratio, including in very wide, shallow flyouts. Always
    /// anchored at bottom right. Never expand a small bitmap to a large DC.
    pub fn new(width: i32, height: i32, colors: [u32; 3]) -> Option<Self> {
        let width = (width.min(3072) * 7 / 8).min(height.min(2048) * 3 / 2);
        (width >= 60).then_some(Self {
            width,
            height: width / 5,
            colors,
        })
    }

    pub fn rgba(self) -> Vec<u8> {
        let w = self.width as usize;
        let h = self.height as usize;
        let mut rgba = vec![0; w * h * 4];
        for col in 0..w {
            let x = (col as f32 + 0.5) / w as f32;
            let rays = Rays::new(x, self.colors);
            for row in 0..h {
                let y = 1. - (row as f32 + 0.5) / h as f32;
                let at = 4 * (row * w + col);
                rgba[at..at + 4].copy_from_slice(&rays.sample(y));
            }
        }
        rgba
    }

    fn layer(self, dc: HDC) -> Option<Ribbon> {
        let memory = MemoryDc::new(dc);
        if memory.raw() == 0 {
            return None;
        }
        let mut info: BITMAPINFO = unsafe { zeroed() };
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = self.width;
        info.bmiHeader.biHeight = -self.height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        unsafe {
            let bitmap = Object::from_raw(CreateDIBSection(
                memory.raw(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                0,
                0,
            ));
            if bitmap.raw() == 0 || bits.is_null() {
                return None;
            }
            // A top-down, tightly packed 32-bit DIB is exactly width*height
            // words. AlphaBlend consumes premultiplied BGRA. Fill before use.
            let pixels = std::slice::from_raw_parts_mut(
                bits.cast::<u32>(),
                self.width as usize * self.height as usize,
            );
            let source = self.rgba();
            for (dst, src) in pixels.iter_mut().zip(source.chunks_exact(4)) {
                let a = src[3] as u32;
                let chan = |v: u8| (v as u32 * a + 127) / 255;
                *dst = a << 24 | chan(src[0]) << 16 | chan(src[1]) << 8 | chan(src[2]);
            }
            let selected = Selection::select(memory.raw(), bitmap.raw());
            selected.valid().then(|| Ribbon {
                alpha: source.chunks_exact(4).map(|v| v[3]).collect(),
                image: Layer {
                    _selected: selected,
                    _bitmap: bitmap,
                    dc: memory,
                },
            })
        }
    }
}

fn ease(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Distinct folded crests. A narrow lower rim and much longer upper rays
// keep the light legible without a blur pass. Vary ray lengths and slope
// continuously, so that neighboring columns never form hard stripes.
struct Rays {
    near: f32,
    far: f32,
    height: f32,
    intensity: f32,
    hue: [f32; 3],
    fringe: [f32; 3],
    drift: f32,
}
impl Rays {
    fn new(x: f32, [mint, ice, blue]: [u32; 3]) -> Self {
        let t = 13. * x;
        let grain = (x * 171. + 2. * (t * 1.1).cos()).sin() * 0.36
            + (x * 351. + (x * 25.).cos() * 6.).cos() * 0.23
            + (x * 46. + (x * 19.).sin()).sin() * 0.41;
        let k = ease((x - 0.825) * 4.4);
        let color = |a: u32, b: u32, t: f32| {
            [16u32, 8, 0].map(|s| {
                let ch = |c: u32| ((c >> s) & 255) as f32;
                ch(a) + (ch(b) - ch(a)) * t
            })
        };
        // The first curtain folds back on itself. The second rises
        // towards the right corner, clear of the page counter.
        let ridge = -0.024 + 0.151 * x + 0.114 * ease((x - 0.395) * 4.2)
            - 0.133 * ease((x - 0.603) * 10.)
            + 0.119 * ease((x - 0.69) * 8.25)
            + 0.253 * ease((x - 0.889) * 6.1)
            + 0.018 * (x * 24.5 - 3.6).cos()
            + 0.010 * (x * 58. + 1.6).cos();
        Self {
            near: ridge + 0.0023 * grain,
            far: -0.061
                + 0.204 * x
                + 0.057 * ease((x - 0.53) * 8.5)
                + 0.051 * (x * 22. - 1.05).cos()
                + 0.11 * ease((x - 0.87) * 6.5),
            height: 0.242 + 0.047 * (t * 1.24).cos() + 0.021 * grain,
            intensity: ease((x - 0.06) * 1.94) * (0.77 + 0.17 * (t - 2.72).sin() + 0.06 * grain),
            hue: color(mint, blue, k),
            fringe: color(ice, blue, ease((x - 0.5) * 2.75)),
            drift: x * 617. + (x * 41.).cos() * 6.6 + 2.2 * (x * 103.).sin(),
        }
    }
    fn sample(&self, y: f32) -> [u8; 4] {
        let d = y - 0.71 * self.near;
        let z = y - 0.59 * self.far;
        if d > self.height * 1.84 && z > 0.25 {
            return [0; 4];
        }
        let fringe = ease((d + 0.05) * 12.) * ease(1. - d / (self.height * 1.84));
        // Rays sweep sideways as they rise from the fold. Fine threads
        // modulate brightness rather than displacing the crest vertically.
        let phase = self.drift - d * (82. - d * 146.);
        let threads = 0.76
            + 0.135 * phase.sin()
            + 0.075 * (2.43 * phase + 35. * d).cos()
            + 0.03 * (3.94 * phase).sin();
        let crest = ease(1. - d.abs() / if d < 0. { 0.018 } else { 0.068 });
        let seam = ease(1. - (d - 0.005).abs() / 0.012);
        let under = ease(1. - z.abs() / if z < 0. { 0.026 } else { 0.143 });
        let soft = ease(1. - d.abs() / 0.178);
        // Most of the energy stays below the text baseline. Let the faint
        // tips reach up behind controls, even on a short dialog.
        let lift = 1. - 0.63 * ease((y - 0.074) * 11.05);
        let ink = (0.105 * soft
            + 0.352 * fringe * threads
            + 0.153 * crest
            + 0.149 * seam
            + 0.171 * under * threads)
            * self.intensity
            * lift;
        if ink < 1. / 255. {
            return [0; 4];
        }
        let t = (0.35 * soft + 0.85 * crest + 0.87 * under).min(1.);
        let c = |i: usize| (self.fringe[i] + t * (self.hue[i] - self.fringe[i])) as u8;
        // Overlapping folds should never make an action label fade out.
        // Keep the bright rim within the bottom 15% of the light layer.
        let limit = 0.49 - 0.331 * ease((y - 0.065) * 12.2);
        [c(0), c(1), c(2), (ink.min(limit) * 255.) as u8]
    }
}

pub(super) fn paint(dc: HDC, bounds: RECT, colors: [u32; 3]) {
    let Some(light) = Light::new(
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        colors,
    ) else {
        return;
    };
    let rect = RECT {
        left: bounds.right - light.width,
        top: bounds.bottom - light.height,
        ..bounds
    };
    if unsafe { RectVisible(dc, &rect) } == 0 {
        return;
    }
    // The mixer, graph and menu may all repaint on the same thread. Bound
    // both the number of cached DIBs and the total working set during resize.
    thread_local! {
        static CACHE: RefCell<Vec<(Light, Ribbon)>> = const {RefCell::new(Vec::new())};
    }
    CACHE.with_borrow_mut(|layers| {
        if let Some(i) = layers.iter().position(|(key, _)| *key == light) {
            layers[..=i].rotate_right(1);
        } else {
            let Some(layer) = light.layer(dc) else {
                return;
            };
            layers.insert(0, (light, layer));
            let mut used = 0;
            let n = layers
                .iter()
                .take(6)
                .take_while(|(item, _)| {
                    used += item.width * item.height;
                    used <= 2_100_000
                })
                .count();
            layers.truncate(n);
        }
        unsafe {
            GdiAlphaBlend(
                dc,
                rect.left,
                rect.top,
                light.width,
                light.height,
                layers[0].1.image.raw(),
                0,
                0,
                light.width,
                light.height,
                BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as _,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as _,
                },
            );
        }
        if motion::recording(dc) {
            let alpha = &layers[0].1.alpha;
            let key = colors
                .iter()
                .fold(0x52494d_u64, |k, v| k.rotate_left(19) ^ u64::from(*v));
            let band = RECT {
                left: rect.left.max(0),
                top: (rect.bottom - light.height * 47 / 100).max(0),
                ..rect
            };
            // Stay on the existing filaments. The crest travels from
            // the strongest fold towards the corner, then eases off.
            let timing = motion::Timing {
                periods: [6841, 4787],
                glide_ms: 1370,
                delay_ms: 0,
            };
            motion::layer(dc, band, key, timing, 125, |x, y, _| {
                let dx = x - rect.left;
                let dy = y - rect.top;
                let a = alpha[(dy * light.width + dx) as usize];
                if a < 9 {
                    return None;
                }
                let u = dx as f32 / light.width as f32;
                let v = 1. - dy as f32 / light.height as f32;
                // A faint, predominantly lateral current. Keep tips under
                // captions still, especially near the muted-volume value.
                let falloff = ease((0.176 + 0.267 * ease((u - 0.80) * 5.) - v) * 12.);
                let k = f32::from(a) * falloff / (78. + 0.38 * f32::from(a));
                if k < 0.06 {
                    return None;
                }
                let first = 445. * u - 96. * v + 64. * u * u - 147.;
                let second = 957. * u + 137. * v + 0.83 * f32::from(a);
                Some(motion::Tint {
                    peak: [(23. * k) as u8, (43. * k) as u8, (38. * k) as u8],
                    phase: [first as i32 as u8, second as i32 as u8],
                })
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn light_is_bounded_and_fades_to_the_surface() {
        for (w, h) in [(400, 92), (251, 206), (392, 608), (896, 724), (12000, 8800)] {
            let layer = Light::new(w, h, [0xaaffde, 0x68dfe6, 0x9aa7ff]).unwrap();
            assert!(layer.width <= w && layer.height <= h * 3 / 10);
            assert!(layer.width * layer.height < 2_100_000);
            let data = layer.rgba();
            let alpha: Vec<_> = data.iter().skip(3).step_by(4).copied().collect();
            let width = layer.width as usize;
            assert!(alpha[..width].iter().all(|&a| a == 0));
            assert!(alpha.chunks_exact(width).all(|r| r[0] == 0));
            // Preserve contrast over the brighter tips beneath controls.
            let top = (layer.height as usize * 85 / 100) * width;
            assert!(alpha[..top].iter().all(|&a| a <= 41));
            assert!(alpha
                .iter()
                .copied()
                .max()
                .is_some_and(|a| (95..=136).contains(&a)));
            assert!(alpha.iter().filter(|&&a| a > 45).count() > alpha.len() / 40);
        }
    }
}
