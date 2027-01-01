//! The centre of a moulded key has a constant horizontal colour. Cache two
//! curved ends and a single column, so adjacent keys and moving faders can
//! share one antialiased print independent of label length or x position.
use super::*;
use std::cell::RefCell;
use windows_sys::Win32::Foundation::RECT;

#[derive(PartialEq, Eq, Clone, Copy)]
struct Profile {
    stops: &'static [(u16, [u32; 5])],
    edges: (u32, u32),
    radius: i32,
    height: i32,
}
thread_local! {
    static PRINTS: RefCell<Vec<(Profile, Layer)>> = const { RefCell::new(Vec::new()) };
}

fn blend(a: u32, b: u32, t: f64) -> u32 {
    let f = (t.clamp(0., 1.) * 256.) as u32;
    let component = |i: u32| (((a >> i & 255) * (256 - f) + (b >> i & 255) * f + 128) >> 8) << i;
    component(16) | component(8) | component(0)
}
impl Profile {
    fn fill(self, dst: &mut [u32]) {
        let (r, h) = (self.radius, self.height);
        let w = 2 * r + 1;
        let mut stops = self.stops;
        for y in 0..h {
            let t = f64::from(y) / f64::from(h - 1);
            let at = t * 1000.;
            while stops.len() > 2 && at > f64::from(stops[1].0) {
                stops = &stops[1..];
            }
            let ((lo, a), (hi, b)) = (stops[0], stops[1]);
            let face = blend(
                a[2],
                b[2],
                (at - f64::from(lo)) / f64::from(hi.saturating_sub(lo).max(1)),
            );
            let dy = (r - y.min(h - 1 - y)) as f64 - 0.5;
            for x in 0..w {
                let dx = ((x - r).abs() as f64 - 0.5).max(0.);
                let depth = r as f64 - dx.hypot(dy.max(0.));
                let alpha = ((depth + 0.5).clamp(0., 1.) * 255.).round() as u32;
                let side = if x < r { 0.22 } else { 0.78 };
                let light = if dy > 0. {
                    let u = dx / (dx + dy);
                    (if y < h / 2 { 0. } else { 1. }) * (1. - u) + side * u
                } else {
                    side
                };
                let rim = blend(self.edges.0, self.edges.1, light);
                let color = blend(rim, face, (depth - 0.45) / 1.65);
                let channel = |bit: u32| (((color >> bit & 255) * alpha + 127) / 255) << bit;
                dst[(y * w + x) as usize] = alpha << 24 | channel(16) | channel(8) | channel(0);
            }
        }
    }
    fn print(self) -> Option<Layer> {
        let dc = MemoryDc::new(0);
        if dc.raw() == 0 {
            return None;
        }
        let w = 2 * self.radius + 1;
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as _;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -self.height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut data = std::ptr::null_mut();
            let bitmap = Object::from_raw(CreateDIBSection(
                dc.raw(),
                &info,
                DIB_RGB_COLORS,
                &mut data,
                0,
                0,
            ));
            if bitmap.raw() == 0 || data.is_null() {
                return None;
            }
            // The only write is to the fresh 32-bit DIB, before selection.
            self.fill(std::slice::from_raw_parts_mut(
                data.cast(),
                (w * self.height) as usize,
            ));
            let selected = Selection::select(dc.raw(), bitmap.raw());
            selected.valid().then_some(Layer {
                _selected: selected,
                _bitmap: bitmap,
                dc,
            })
        }
    }
}

/// False asks the caller to use its full mesh fallback (e.g. a wooden case,
/// a large panel, a device without alpha support, or an allocation failure).
pub fn bevel(dc: HDC, area: RECT, mesh: Gradient, edges: (u32, u32), radius: i32) -> bool {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let r = radius.min(w / 2).min(h / 2);
    if dc == 0
        || !(1..=64).contains(&r)
        || !(4..=192).contains(&h)
        || mesh.0.len() < 2
        || mesh.0.iter().any(|(_, cs)| cs.iter().any(|&v| v != cs[0]))
    {
        return false;
    }
    let key = Profile {
        stops: mesh.0,
        edges,
        radius: r,
        height: h,
    };
    PRINTS.with(|slot| {
        let mut cache = slot.borrow_mut();
        let layer = if let Some((_, layer)) = cache.iter().find(|(k, _)| *k == key) {
            layer
        } else {
            let Some(layer) = key.print() else {
                return false;
            };
            if cache.len() >= 32 {
                cache.remove(0);
            }
            cache.push((key, layer));
            &cache.last().unwrap().1
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as _,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as _,
        };
        for (x, width, src, n) in [(0, r, 0, r), (r, w - r * 2, r, 1), (w - r, r, r + 1, r)] {
            if width > 0
                && unsafe {
                    GdiAlphaBlend(
                        dc,
                        area.left + x,
                        area.top,
                        width,
                        h,
                        layer.raw(),
                        src,
                        0,
                        n,
                        h,
                        blend,
                    )
                } == 0
            {
                return false;
            }
        }
        true
    })
}

#[test]
fn edges_are_premultiplied_and_the_centre_stretches_without_seams() {
    for h in [21, 34, 70, 82] {
        let r = h / 3;
        let w = r * 2 + 1;
        let frame = Profile {
            stops: &[
                (0, [0xfff7e4; 5]),
                (970, [0xe7d8ae; 5]),
                (1000, [0xb49962; 5]),
            ],
            edges: (0xffffff, 0x8c6c57),
            radius: r,
            height: h,
        };
        let mut pixels = vec![0; (w * h) as usize];
        frame.fill(&mut pixels);
        assert_eq!(pixels[0], 0);
        assert!(pixels.iter().any(|p| (1..255).contains(&(p >> 24))));
        for row in pixels.chunks_exact(w as usize) {
            for pixel in row {
                let [a, r, g, b] = pixel.to_be_bytes();
                assert!(r <= a && g <= a && b <= a);
            }
            assert_eq!(row[r as usize] >> 24, 255);
        }
        let center = w as usize * (h / 2) as usize + r as usize;
        assert_eq!(pixels[center - 1], pixels[center]);
        assert_eq!(pixels[center + 1], pixels[center]);
    }
}
