//! Auto contrast samples the background, never the taskbar border or our glyphs.
use super::*;
use std::time::{Duration, Instant};

const DARK: u32 = 0x10181e;
const WHITE: u32 = 0xffffff;
const CENTER: u32 = 122;
const BAND: u32 = 10;
const STABLE: Duration = Duration::from_secs(3);
const CONFIRM: Duration = Duration::from_millis(500);
type Points = [Option<usize>; 9];

#[derive(Default)]
pub struct Contrast {
    confirmed: Option<u32>,
    pending: Option<Instant>,
    points: Option<Points>,
    next: Option<Instant>,
    no_sample: bool,
}
impl Contrast {
    // Keep the last good color across window recreation, even during a menu.
    pub fn reset_frame(&mut self) {
        self.points = None;
        self.next = None;
        self.pending = None;
        self.no_sample = false;
    }
    pub fn status(&self, ink: usize) -> space_monitor_core::config::ContrastMode {
        use space_monitor_core::config::ContrastMode::*;
        if ink != 0 {
            Manual
        } else if self.next.is_none() {
            Idle
        } else if self.no_sample {
            NoSample
        } else if self.pending.is_some() {
            Checking
        } else if self.confirmed == Some(WHITE) {
            LightText
        } else {
            DarkText
        }
    }
    pub fn due(&self) -> bool {
        self.due_at(Instant::now())
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.next
    }
    pub(super) fn due_at(&self, now: Instant) -> bool {
        self.next.is_none_or(|at| now >= at)
    }
    fn observe(&mut self, light: Option<u32>, now: Instant) -> u32 {
        let Some(level) = light else {
            self.pending = None;
            return self.confirmed.unwrap_or(DARK);
        };
        let Some(current) = self.confirmed else {
            let initial = if level > CENTER { DARK } else { WHITE };
            self.confirmed = Some(initial);
            return initial;
        };
        let change = if current == DARK {
            level <= CENTER - BAND
        } else {
            level >= CENTER + BAND
        };
        if !change {
            self.pending = None;
            return current;
        }
        let first = *self.pending.get_or_insert(now);
        if now.duration_since(first) < CONFIRM {
            return current;
        }
        let next = if current == DARK { WHITE } else { DARK };
        self.pending = None;
        self.confirmed = Some(next);
        next
    }

    pub(super) fn choose(
        &mut self,
        c: &Settings,
        now: Instant,
        sample: impl FnOnce(Option<Points>) -> Option<u32>,
    ) -> u32 {
        if c.ink != 0 {
            self.confirmed = None;
            self.pending = None;
            self.next = None;
            self.no_sample = false;
            return match c.ink {
                1 => WHITE,
                2 => DARK,
                _ => c.color,
            };
        }
        if !self.due_at(now) {
            return self.confirmed.unwrap_or(DARK);
        }
        let light = sample(self.points);
        let first_miss = light.is_none() && !self.no_sample;
        self.no_sample = light.is_none();
        let color = self.observe(light, now);
        self.next = Some(
            now + if first_miss || self.pending.is_some() {
                CONFIRM
            } else {
                STABLE
            },
        );
        color
    }

    pub(super) fn remember(&mut self, data: &[u32], w: usize, h: usize, stride: usize) {
        self.points = Some(points(w, h, stride, |i| data[i] >> 24 == 0));
    }
}

// Nearest fully clear pixel to each cell center. On the first frame the
// overlay is still hidden and every interior pixel is eligible.
fn points(w: usize, h: usize, stride: usize, clear: impl Fn(usize) -> bool) -> Points {
    let inset = (w / 8).max(3).min(w / 4);
    let ypad = (h / 12).max(1).min(h / 4);
    std::array::from_fn(|n| {
        let x = |i| inset + (w - 2 * inset) * i / 3;
        let y = |i| ypad + (h - 2 * ypad) * i / 3;
        let (col, row) = (n % 3, n / 3);
        let (cx, cy) = ((x(col) + x(col + 1)) / 2, (y(row) + y(row + 1)) / 2);
        let mut best = None;
        let mut distance = usize::MAX;
        for yy in y(row)..y(row + 1) {
            for xx in x(col)..x(col + 1) {
                let index = yy * stride + xx;
                let d = xx.abs_diff(cx) + yy.abs_diff(cy);
                if d < distance && clear(index) {
                    if d == 0 {
                        return Some(index);
                    }
                    distance = d;
                    best = Some(index);
                }
            }
        }
        best
    })
}
fn median(data: &[u32], points: Points) -> Option<u32> {
    let mut values = [0; 9];
    let mut n = 0;
    for i in points.into_iter().flatten() {
        let &rgb = data.get(i)?;
        // Top-down 32-bit BI_RGB DIB stores blue in the low byte.
        values[n] = (54 * ((rgb >> 16) & 255) + 183 * ((rgb >> 8) & 255) + 19 * (rgb & 255)) >> 8;
        n += 1;
    }
    if n < 5 {
        return None;
    }
    values[..n].sort_unstable();
    Some((values[(n - 1) / 2] + values[n / 2]) / 2)
}

// Read the small slot once into the existing DIB before the glyph pass.
// Nothing is retained from the screen after calculating the median.
pub(super) unsafe fn sample(
    area: RECT,
    dc: HDC,
    bits: *const u32,
    stride: usize,
    previous: Option<Points>,
) -> Option<u32> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let screen = WindowDc::get(0);
    if screen.raw() == 0
        || BitBlt(dc, 0, 0, w, h, screen.raw(), area.left, area.top, SRCCOPY) == 0
        || GdiFlush() == 0
    {
        return None;
    }
    let data = std::slice::from_raw_parts(bits, stride * h as usize);
    let grid = previous.unwrap_or_else(|| points(w as usize, h as usize, stride, |_| true));
    median(data, grid)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gray(n: u32) -> u32 {
        n * 0x010101
    }

    #[test]
    fn right_menu_shadow_and_foreground_strokes_are_ignored() {
        let (w, h, stride) = (72, 99, 216);
        let mut screen = vec![0; stride * h];
        let centers = points(w, h, stride, |_| true);
        for row in screen.chunks_exact_mut(stride) {
            row[..w].fill(gray(223));
            row[..4].copy_from_slice(&[100, 120, 185, 209].map(gray));
        }
        // Even if every center was a stroke in the last frame, move
        // into the clear portion of its own cell instead of sampling ink.
        let mut old = vec![0u32; stride * h];
        for i in centers.into_iter().flatten() {
            old[i] = 0xff10181e;
            screen[i] = gray(20);
        }
        let mut ink = Contrast::default();
        ink.remember(&old, w, h, stride);
        let grid = ink.points.unwrap();
        for i in grid.into_iter().map(Option::unwrap) {
            assert!((9..63).contains(&(i % stride)));
            assert_eq!(old[i], 0);
        }
        assert_eq!(median(&screen, grid), Some(223));
        for p in grid.iter().take(4) {
            screen[p.unwrap()] = gray(8);
        }
        assert_eq!(median(&screen, grid), Some(223));
        assert_eq!(median(&screen, points(w, h, stride, |_| false)), None);
        let mut sparse = grid;
        sparse[..5].fill(None);
        assert_eq!(median(&screen, sparse), None);
    }

    #[test]
    fn menu_cancels_pending_change_and_keeps_confirmed_color() {
        let mut ink = Contrast::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(ink.observe(Some(180), t), DARK);
        assert_eq!(ink.observe(Some(100), at(500)), DARK);
        assert_eq!(ink.observe(None, at(1000)), DARK);
        assert!(ink.pending.is_none());
        ink.reset_frame();
        assert_eq!(ink.observe(None, at(6000)), DARK);
        assert_eq!(ink.observe(Some(100), at(6200)), DARK);
        assert_eq!(ink.observe(Some(180), at(6400)), DARK);
        assert!(ink.pending.is_none());
        for (i, v) in [121, 123, 114, 130, 115, 122].into_iter().enumerate() {
            assert_eq!(ink.observe(Some(v), at(7000 + i as u64 * 700)), DARK);
        }
    }

    #[test]
    fn sustained_background_change_works_in_both_directions() {
        let mut ink = Contrast::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(ink.observe(Some(35), t), WHITE);
        assert_eq!(ink.observe(Some(215), at(100)), WHITE);
        assert_eq!(ink.observe(Some(210), at(599)), WHITE);
        assert_eq!(ink.observe(Some(220), at(600)), DARK);
        assert_eq!(ink.observe(Some(55), at(1000)), DARK);
        assert_eq!(ink.observe(Some(50), at(1500)), WHITE);
        assert_eq!(ink.observe(None, at(2000)), WHITE);
        assert_eq!(ink.observe(Some(128), at(3000)), WHITE);
    }

    #[test]
    fn explicit_color_never_reads_the_screen() {
        let mut ink = Contrast::default();
        for (mode, color) in [(1, WHITE), (2, DARK), (3, 0x234567)] {
            let c = Settings {
                ink: mode,
                color: 0x234567,
                ..Settings::default()
            };
            assert_eq!(
                ink.choose(&c, Instant::now(), |_| panic!(
                    "manual mode must not sample"
                )),
                color
            );
        }
        assert_eq!(
            ink.choose(&Settings::default(), Instant::now(), |_| Some(200)),
            DARK
        );
    }

    #[test]
    fn diagnostics_do_not_trigger_sampling() {
        use space_monitor_core::config::ContrastMode::*;
        let mut ink = Contrast::default();
        let t = Instant::now();
        let c = Settings::default();
        assert_eq!(ink.status(1), Manual);
        ink.choose(&c, t, |_| None);
        assert_eq!(ink.status(0), NoSample);
        assert!(!ink.due_at(t));
        ink.choose(&c, t + CONFIRM, |_| Some(21));
        assert_eq!(ink.status(0), LightText);
        ink.choose(&c, t + CONFIRM + STABLE, |_| Some(200));
        assert_eq!(ink.status(0), Checking);
        ink.reset_frame();
        assert_eq!(ink.status(0), Idle);
    }
    #[test]
    fn repeated_failed_samples_keep_the_last_color_and_back_off() {
        let mut ink = Contrast::default();
        let t = Instant::now();
        let c = Settings::default();
        assert_eq!(ink.choose(&c, t, |_| Some(25)), WHITE);
        let first = t + STABLE;
        assert_eq!(ink.choose(&c, first, |_| None), WHITE);
        assert_eq!(ink.deadline(), Some(first + CONFIRM));
        let next = first + CONFIRM;
        assert_eq!(ink.choose(&c, next, |_| None), WHITE);
        assert_eq!(ink.deadline(), Some(next + STABLE));
        let recovered = next + STABLE;
        assert_eq!(ink.choose(&c, recovered, |_| Some(230)), WHITE);
        assert_eq!(ink.deadline(), Some(recovered + CONFIRM));
        assert_eq!(ink.choose(&c, recovered + CONFIRM, |_| Some(220)), DARK);
    }
    #[test]
    fn manual_frame_mask_and_auto_cadence() {
        let mut ink = Contrast::default();
        let t = Instant::now();
        let c = Settings::default();
        let manual = Settings {
            ink: 1,
            ..Settings::default()
        };
        let mut pixels = [0u32; 900];
        for i in points(30, 30, 30, |_| true).into_iter().flatten() {
            pixels[i] = 0xffffffff;
        }
        ink.choose(&manual, t, |_| panic!());
        ink.remember(&pixels, 30, 30, 30);
        let color = ink.choose(&c, t, |mask| median(&pixels, mask.unwrap()));
        assert_eq!(color, WHITE);
        assert!(!ink.due_at(t + STABLE - Duration::from_millis(1)));
        assert_eq!(
            ink.choose(&c, t + Duration::from_secs(1), |_| panic!()),
            WHITE
        );
        assert_eq!(ink.choose(&c, t + STABLE, |_| Some(200)), WHITE);
        assert!(ink.due_at(t + STABLE + CONFIRM));
        assert_eq!(ink.choose(&c, t + STABLE + CONFIRM, |_| Some(200)), DARK);
        ink.reset_frame();
        assert!(ink.due());
    }
}
