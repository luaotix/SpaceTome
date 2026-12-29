//! Window-wide banks of haze with a few short reflections at the foot.
//! Geometry is compiled once into the same foreground-safe mask as the rim.
use super::*;
use windows_sys::Win32::Foundation::RECT;

fn bank(x: f32) -> f32 {
    let a = (1. - x * x).max(0.);
    a * a
}

fn sample(u: f32, v: f32, peak: [u8; 3]) -> Option<motion::Tint> {
    let edge = bank((u - 0.56) / 0.56);
    let curve = 0.30 + 0.135 * (u * 8.6 - 0.32).sin() + 0.055 * (u * 15.2).cos();
    let crest = v - curve;
    let air = bank(crest / 0.55);
    let water = bank((v - 0.093 - 0.035 * (u * 12.7).sin()) / 0.029) * bank((u - 0.57) / 0.29)
        + bank((v - 0.177 - 0.023 * (u * 16.2).sin()) / 0.026) * bank((u - 0.79) / 0.19)
        + bank((v - 0.245 - 0.019 * (u * 9.).sin()) / 0.021) * bank((u - 0.71) / 0.094);
    let power = ((0.71 * edge + 0.29 * bank((u - 0.92) / 0.32)) * air + 0.52 * water)
        * ((1. - u) * 19.).min(1.)
        * (v * 30.).min(1.);
    if power < 0.045 {
        return None;
    }
    let phase = |t: f32| (t * 256.).round() as i32 as u8;
    Some(motion::Tint {
        peak: peak.map(|v| (v as f32 * power.min(1.)).round() as u8),
        phase: [
            phase(1.32 * u + 0.27 * crest + 0.18 * water),
            phase(0.28 - 0.92 * u + 0.44 * v),
        ],
    })
}

pub(super) fn paint(dc: HDC, r: RECT, peak: [u8; 3]) {
    if !motion::recording(dc) {
        return;
    }
    let w = r.right - r.left;
    let h = ((r.bottom - r.top) * 15 / 100).min(w / 9).min(94);
    if h < 3 || w < 8 {
        return;
    }
    let rect = RECT {
        left: r.left.max(0),
        top: (r.bottom - h).max(0),
        ..r
    };
    let key = 0x4d495354_00000000 | u64::from(u32::from_be_bytes([0, peak[0], peak[1], peak[2]]));
    motion::layer(
        dc,
        rect,
        key,
        motion::Timing {
            periods: [7327, 5483],
            glide_ms: 1390,
            delay_ms: 0,
        },
        125,
        |x, y, _| {
            sample(
                (x - r.left) as f32 / w as f32,
                (r.bottom - y) as f32 / h as f32,
                peak,
            )
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn haze_tapers_before_content_and_has_crossing_waves() {
        let sample = |x, y| sample(x, y, [34, 19, 26]);
        for i in 0..100 {
            assert!(sample(i as f32 / 100., 1.).is_none());
        }
        let left = sample(0.38, 0.24).unwrap();
        let right = sample(0.76, 0.26).unwrap();
        assert_ne!(left.phase, right.phase);
        assert!(left.peak[0] > 10 && right.peak[0] > 10);
    }
}
