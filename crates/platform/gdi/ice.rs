//! Refraction along the lower edge. Intersecting shallow facets are fixed
//! to the surface. Only the light passing through them moves.
use super::*;
use windows_sys::Win32::Foundation::RECT;

fn facet(u: f32, v: f32, peak: [u8; 3]) -> Option<motion::Tint> {
    let prism = |x: f32, slope: f32| {
        let d = (u - x).abs() * slope;
        let line = (v + d - 0.53).abs();
        (1. - d).max(0.) * (1. - line * 8.).max(0.).powi(2)
    };
    let seam = prism(0.42, 1.6) + prism(0.8, 2.7) + prism(0.94, 1.9);
    let fold = (u * 3.9 + v * 0.39).fract();
    let falloff = (1. - v).max(0.).powi(2) * (u * 2.6).min(1.);
    let power = (falloff * (0.45 + 0.52 * fold) + 0.44 * seam).min(1.);
    if power < 0.09 {
        return None;
    }
    Some(motion::Tint {
        peak: peak.map(|p| (p as f32 * power).round() as u8),
        phase: [
            ((u * 1.15 + v * 0.48 + 0.1 * fold) * 256.) as i32 as u8,
            ((1. - u + v * 0.36 - seam * 0.12) * 256.) as i32 as u8,
        ],
    })
}

pub(super) fn paint(dc: HDC, r: RECT, peak: [u8; 3]) {
    if !motion::recording(dc) {
        return;
    }
    let w = r.right - r.left;
    let h = ((r.bottom - r.top) / 8).min(w / 10).min(96);
    if w < 8 || h < 4 {
        return;
    }
    let bounds = RECT {
        top: (r.bottom - h).max(0),
        left: r.left.max(0),
        ..r
    };
    motion::layer(
        dc,
        bounds,
        0x49434500_00000000 | u64::from(u32::from_be_bytes([0, peak[0], peak[1], peak[2]])),
        motion::Timing {
            periods: [9539, 6719],
            glide_ms: 740,
            delay_ms: 0,
        },
        125,
        |x, y, _| {
            facet(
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
    fn refraction_fades_out_and_does_not_flash_in_unison() {
        let sample = |u, v| facet(u, v, [13, 9, 6]);
        for x in 0..100 {
            assert!(sample(x as f32 / 100., 1.).is_none());
        }
        let a = sample(0.42, 0.13).unwrap();
        let b = sample(0.8, 0.13).unwrap();
        assert_ne!(a.phase, b.phase);
        assert!(a.peak[0] > a.peak[2] && b.peak[0] <= 13);
    }
}
