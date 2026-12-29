use super::*;
use crate::Art;

fn view() -> Framing {
    Framing {
        width: 828,
        height: 434,
        horizon: 248,
        center: 621,
        span: 758,
        clear: 68,
        sky: 0xebf7f3,
    }
}

#[test]
fn six_arrivals_preserve_the_foreground_and_settle() {
    let image = Art::Lake.panorama().unwrap();
    let frame = view();
    let (w, h) = (frame.width as usize, frame.height as usize);
    let mut under = vec![0; w * h];
    image.paint(frame, w, h, &mut under);
    assert_eq!(image.opening_count(), 6);
    let mut seen = vec![];
    for (i, visit) in OPENINGS.iter().enumerate() {
        let mut exposure = image
            .exposures(frame, w as _, h as _, i, 37458)
            .pop()
            .unwrap();
        let [x0, y0, x1, y1] = exposure.bounds.map(|n| n as usize);
        assert!(x0 == 0 && x1 == w && y0 >= frame.clear as usize && y1 <= h);
        let mut base = under[w * y0..w * y1].to_vec();
        for p in base.iter_mut().step_by(37) {
            *p |= 1 << 31;
        }
        let mut draw = |ms, level| {
            let mut out = vec![0x135791; base.len()];
            exposure.paint(ms, level, w, &base, &mut out);
            assert!(out.iter().step_by(37).all(|&p| p == 0x135791));
            assert!(out.iter().all(|&p| p <= 0xffffff));
            out
        };
        let a = draw(0, 1);
        let b = draw(500, 1);
        let c = draw(1000, 1);
        let diff = |a: &[u32], b: &[u32], limit: u8| {
            a.iter()
                .zip(b)
                .filter(|(x, y)| ((**x >> 16) as u8).abs_diff((**y >> 16) as u8) >= limit)
                .count()
        };
        let start = diff(&a, &b, 7);
        let move_on = diff(&b, &c, 7);
        let quiet = diff(&draw(5700, 1), &draw(6200, 1), 7);
        println!("LAKE {visit:?} first={start} second={move_on} quiet={quiet}");
        assert!(start > 2500 && move_on > 2500);
        assert!(quiet > 50 && quiet < start);
        assert!(a == draw(0, 1));
        assert!(draw(700, 1) != draw(700, 2));
        assert!(diff(&draw(11199, 1), &draw(11200, 1), 4) < 45);
        assert!(diff(&draw(13800, 1), &draw(13900, 1), 3) > 50);
        seen.push((b, c));
    }
    for (i, (a, b)) in seen.iter().enumerate() {
        for (c, d) in &seen[..i] {
            assert!(a != c && b != d);
        }
    }
}

#[test]
fn timing_clipping_and_wide_views() {
    assert!(interval(250) < interval(5700));
    for (width, horizon, dpi) in [(400, 104, 1), (828, 248, 2), (1116, 248, 3), (1296, 248, 4)] {
        let frame = Framing {
            width,
            horizon,
            center: width * 3 / 4,
            height: horizon + 193,
            ..view()
        };
        let w = width * dpi;
        let h = frame.height * dpi;
        let mut sample = Valley::new(frame, w, h, 0, 65535).unwrap();
        assert!(sample.0[1] >= 68 * dpi && sample.0[3] <= h);
        let area = ((sample.0[3] - sample.0[1]) * w) as usize;
        assert!(area <= 1_400_000);
        let base = vec![0xabe7da; area];
        let mut dst = vec![0; area];
        for &event in &OPENINGS {
            sample.1.start = event;
            sample.1.paint(610, 2, w as usize, &base, &mut dst);
            assert!(base != dst);
        }
    }
}
