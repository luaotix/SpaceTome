//! Keep the card, monitor and fit fixed throughout a gesture. Track the
//! long side in logical pixels, including fractional wheel input. Only the
//! final drawing rectangle and the percentage shown to the user are rounded.
use super::B;
use space_theme::Motion;
use std::time::Instant;
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::WHEEL_DELTA};

const STEP: f64 = 48.0;
const PADDING: (i32, i32) = (36, 140);

pub(super) struct Zoom {
    work: B,
    anchor: B,
    aspect: (f64, f64),
    base: f64,
    ceiling: f64,
    current: f64,
    target: f64,
    easing: Option<Easing>,
}
struct Easing {
    from: f64,
    start: Instant,
    millis: f64,
}
pub(super) struct Frame {
    pub origin: (i32, i32),
    pub size: (i32, i32),
    pub image: RECT,
    pub percent: i32,
}

impl Zoom {
    pub fn new(work: B, anchor: B, width: i32, height: i32) -> Self {
        let long = width.max(height) as f64;
        let aspect = (width as f64 / long, height as f64 / long);
        let fit = |w: i32, h: i32| {
            ((w - PADDING.0).max(1) as f64 / aspect.0).min((h - PADDING.1).max(1) as f64 / aspect.1)
        };
        let base = fit(anchor.2, anchor.3);
        let ceiling = fit(work.2 - 16, work.3 - 16).clamp(base, base * 5.);
        Self {
            work,
            anchor,
            aspect,
            base,
            ceiling,
            current: base,
            target: base,
            easing: None,
        }
    }

    pub fn moving(&self) -> bool {
        self.easing.is_some()
    }

    pub fn wheel(&mut self, delta: i16, motion: Motion, now: Instant) -> bool {
        if delta == 0 {
            return false;
        }
        let step = STEP.min(self.base * 0.15) * f64::from(delta) / WHEEL_DELTA as f64;
        let bounded = |v: f64| v.clamp(self.base / 4., self.ceiling);
        let mut next = bounded(self.target + step);
        // A reversal must not keep enlarging a still-moving image, even
        // when multiple input messages arrived between two frames.
        if (next - self.current) * step < 0. {
            next = bounded(self.current + step);
        }
        if next == self.target {
            return false;
        }
        self.target = next;
        if motion == Motion::Off || next == self.current {
            self.finish();
        } else {
            self.easing = Some(Easing {
                from: self.current,
                start: now,
                millis: if motion == Motion::Natural { 104. } else { 76. },
            });
        }
        true
    }

    pub fn advance(&mut self, now: Instant) {
        let Some(t) = &self.easing else { return };
        let elapsed = now.saturating_duration_since(t.start).as_secs_f64() * 1000.;
        // Even a subpixel step must join the running timer. Otherwise a
        // precision wheel can force hundreds of synchronous repaints.
        if elapsed >= t.millis || elapsed > 0. && (self.target - self.current).abs() <= 0.5 {
            self.finish();
        } else {
            // Show a small change on the input event itself. Slow frames skip
            // ahead by elapsed time instead of queuing a backlog of frames.
            let left = (t.millis - elapsed) / (t.millis + 10.);
            self.current = self.target + (t.from - self.target) * left * left;
        }
    }

    pub fn finish(&mut self) {
        self.current = self.target;
        self.easing = None;
    }

    pub fn frame(&self, dpi: f64) -> Frame {
        let (dw, dh) = PADDING;
        let pw = (self.aspect.0 * self.current).round().max(1.) as i32;
        let ph = (self.aspect.1 * self.current).round().max(1.) as i32;
        let w = (pw + dw).max(self.anchor.2.min(380)).min(self.work.2);
        let h = (ph + dh).max(self.anchor.3.min(260)).min(self.work.3);
        // Center directly in physical coordinates. Rounding the origin and
        // both edges separately moves the image back and forth at 125/150%.
        let a = self.anchor.rect(dpi);
        let r = self.work.rect(dpi);
        let s = B(0, 0, w, h).rect(dpi);
        let x = (a.left + (a.right - a.left - s.right).div_euclid(2))
            .clamp(r.left, (r.right - s.right).max(r.left));
        let y = (a.top + (a.bottom - a.top - s.bottom).div_euclid(2))
            .clamp(r.top, (r.bottom - s.bottom).max(r.top));
        // The picture is already aspect-fitted. Fitting in logical units and
        // then fitting the rounded short side again can make a panorama
        // shrink while the window grows. Round each pixel dimension once.
        let scaled = |v: f64| (v * self.current * dpi).round().max(1.) as i32;
        let iw = scaled(self.aspect.0);
        let ih = scaled(self.aspect.1);
        let offset = (8. * dpi).round() as i32; // top 74, bottom 66
        let axis = |center: i32, origin: i32, extent: i32, side: i32, extra: i32| {
            // Compensate for a half pixel lost in the window origin. At
            // the work-area edge the content follows the clamped window.
            let shift = (center - 2 * origin - extent).clamp(0, 1);
            (extent + shift + extra - side).div_euclid(2)
        };
        let left = axis(a.left + a.right, x, s.right, iw, 0);
        let top = axis(a.top + a.bottom, y, s.bottom, ih, offset);
        let image = RECT {
            left,
            top,
            right: left + iw,
            bottom: top + ih,
        };
        Frame {
            origin: (x, y),
            size: (w, h),
            image,
            percent: (self.current * 100. / self.base).round() as i32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn view() -> Zoom {
        Zoom::new(B(-1920, 0, 1920, 1080), B(-1320, 250, 516, 444), 480, 300)
    }

    #[test]
    fn high_resolution_wheel_accumulates_stops_and_reverses() {
        let now = Instant::now();
        let mut z = view();
        for _ in 0..4 {
            z.wheel(30, Motion::Off, now);
        }
        assert_eq!(z.frame(1.).percent, 110);
        let img = z.frame(1.).image;
        assert_eq!(img.right - img.left, 528);
        z.wheel(-360, Motion::Off, now);
        assert_eq!(z.frame(1.).percent, 80);
        assert!(!z.moving());
        for delta in [i16::MAX, -i16::MAX] {
            assert!(z.wheel(delta, Motion::Off, now));
            assert!(!z.wheel(delta, Motion::Natural, now));
            assert!(z.wheel(-delta.signum() * 120, Motion::Off, now));
        }
        assert!(!z.wheel(0, Motion::Natural, now));
        assert_eq!(z.frame(1.).percent, 35);
    }

    #[test]
    fn minimum_deltas_accumulate_before_the_next_frame() {
        let now = Instant::now();
        let mut z = view();
        for _ in 0..120 {
            let ticking = z.moving();
            assert!(z.wheel(1, Motion::Natural, now));
            if !ticking {
                z.advance(now);
            }
            assert!(z.moving());
            assert_eq!(z.frame(1.5).percent, 100);
        }
        z.advance(now + Duration::from_millis(110));
        assert!(!z.moving());
        assert_eq!(z.frame(1.5).percent, 110);
        assert!(z.wheel(-1, Motion::Natural, now));
        z.advance(now + Duration::from_millis(16));
        assert!(!z.moving());
    }
    #[test]
    fn one_deadline_stable_center_and_bounded_frames_on_scaled_desktops() {
        let now = Instant::now();
        for dpi in [1., 1.25, 1.5, 1.75, 2.] {
            let mut z = view();
            let initial = z.frame(dpi);
            let center = |f: &Frame| {
                let r = B(0, 0, f.size.0, f.size.1).rect(dpi);
                (2 * f.origin.0 + r.right, 2 * f.origin.1 + r.bottom)
            };
            assert!(z.wheel(240, Motion::Natural, now));
            let goal = (576. * dpi).round() as i32;
            let mut last = initial.image.right - initial.image.left;
            for t in [0, 16, 32, 51, 72, 95, 109] {
                z.advance(now + Duration::from_millis(t));
                let f = z.frame(dpi);
                let iw = f.image.right - f.image.left;
                assert!(iw >= last && iw <= goal);
                last = iw;
                assert!((center(&initial).0 - center(&f).0).abs() <= 1);
                assert!((center(&initial).1 - center(&f).1).abs() <= 1);
            }
            assert!(!z.moving());
            assert_eq!(last, goal);
            z.wheel(1200, Motion::Subtle, now);
            z.advance(now);
            let prior = z.current;
            z.wheel(-120, Motion::Subtle, now);
            z.advance(now);
            assert!(z.current < prior);
            z.advance(now + Duration::from_secs(1));
            assert!(!z.moving());
        }
    }

    #[test]
    fn panoramas_keep_their_long_side_and_center_at_fractional_dpi() {
        for dpi in [1., 1.25, 1.5, 1.75, 2.] {
            for dims in [(1600, 1), (1, 1200), (1600, 39), (9, 700), (573, 361)] {
                let mut z = Zoom::new(B(0, 0, 1600, 1200), B(610, 470, 380, 260), dims.0, dims.1);
                let center = |f: &Frame| {
                    (
                        f.origin.0 * 2 + f.image.left + f.image.right,
                        f.origin.1 * 2 + f.image.top + f.image.bottom,
                    )
                };
                let at = center(&z.frame(dpi));
                for _ in 0..80 {
                    z.wheel(12, Motion::Off, Instant::now());
                    let f = z.frame(dpi);
                    let p = f.image;
                    assert_eq!(
                        (p.right - p.left).max(p.bottom - p.top),
                        (z.current * dpi).round() as i32
                    );
                    assert!((center(&f).0 - at.0).abs() <= 1 && (center(&f).1 - at.1).abs() <= 1);
                }
            }
        }
    }

    #[test]
    fn zoom_grows_beyond_the_side_gap_without_cropping_or_leaving_work_area() {
        for work in [B(-1600, 0, 1600, 920), B(0, -760, 1040, 760)] {
            let anchor = B(work.0, work.1 + 40, 416, 400);
            for (iw, ih) in [(480, 300), (300, 480), (1, 1200), (1600, 1)] {
                let mut z = Zoom::new(work, anchor, iw, ih);
                let mut before = z.frame(1.);
                for _ in 0..45 {
                    z.wheel(120, Motion::Off, Instant::now());
                    let f = z.frame(1.);
                    assert!(f.size.0 >= before.size.0 && f.size.1 >= before.size.1);
                    let (x, y) = f.origin;
                    let (w, h) = f.size;
                    let p = f.image;
                    assert!(p.left >= 18 && p.top >= 74 && p.right <= w - 18 && p.bottom <= h - 66);
                    assert!(
                        x >= work.0
                            && x + w <= work.0 + work.2
                            && y >= work.1
                            && y + h <= work.1 + work.3
                    );
                    before = f;
                }
                assert!(before.size.0 > anchor.2 || before.size.1 > anchor.3);
            }
        }
    }
}
