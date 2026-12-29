//! Layered hints keep premultiplied pixels, unlike ordinary client DCs.
//! Animate the opaque bottom padding once, then retire the timer.
use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Weak};

pub(super) const TIMER: usize = 0x5348415A;
struct Pulse {
    image: Weak<render::Image>,
    start: Instant,
    level: u8,
}
thread_local! {
    static PULSES: RefCell<HashMap<HWND, Pulse>> = RefCell::new(HashMap::new());
}

pub(super) fn stop(h: HWND) {
    if PULSES.with_borrow_mut(|s| s.remove(&h)).is_some() {
        unsafe {
            KillTimer(h, TIMER);
        }
    }
}
pub(super) fn begin(h: HWND, image: &Rc<render::Image>, style: Style<'_>) {
    if style.motion == 0
        || style.wash.and_then(|mesh| mesh.2).is_none()
        || !crate::gdi::motion::allowed()
        || unsafe { IsWindowVisible(h) } == 0
    {
        return;
    }
    if unsafe { SetTimer(h, TIMER, 80, None) } != 0 {
        PULSES.with_borrow_mut(|s| {
            s.insert(
                h,
                Pulse {
                    image: Rc::downgrade(image),
                    start: Instant::now(),
                    level: style.motion,
                },
            )
        });
    }
}
pub(super) fn tick(h: HWND) {
    let Some((image, age, level)) = PULSES.with_borrow(|s| {
        let p = s.get(&h)?;
        Some((p.image.upgrade()?, p.start.elapsed().as_secs_f32(), p.level))
    }) else {
        stop(h);
        return;
    };
    if unsafe { IsWindowVisible(h) } == 0 {
        stop(h);
        return;
    }
    let done = age >= 1.08 || !crate::gdi::motion::allowed();
    if done {
        stop(h);
    }
    if image.reflect(if done { 0. } else { age / 1.08 }, level) {
        unsafe {
            UpdateLayeredWindow(
                h,
                0,
                null(),
                &image.size,
                image.dc(),
                &POINT { x: 0, y: 0 },
                0,
                &BLEND,
                ULW_ALPHA,
            );
        }
    }
}

pub(super) struct Strip {
    pub(super) offset: usize,
    pub(super) stride: usize,
    pub(super) width: usize,
    pub(super) original: Vec<u32>,
}
impl Strip {
    pub(super) fn apply(&self, dst: &mut [u32], t: f32, level: u8) {
        let strength = if level == 2 { 1. } else { 0.68 };
        let gain = (std::f32::consts::PI * t).sin() * strength;
        let height = self.original.len() / self.width;
        for (i, &p) in self.original.iter().enumerate() {
            if p >> 24 != 255 {
                continue;
            }
            let (x, y) = (i % self.width, i / self.width);
            let u = (x as f32 + 0.5) / self.width as f32;
            let v = (y as f32 + 0.5) / height as f32;
            let z = (u + 0.08 - t * 1.16) * 3.9;
            let a = (v - 0.42 - z * 0.10) * 2.;
            let k = gain * (1. - z * z).max(0.) * (1. - a * a).max(0.);
            let ch = |shift: u32, scale: f32| {
                let base = (p >> shift) & 255;
                ((base as f32 - scale * k).max(0.) as u32) << shift
            };
            dst[self.offset + y * self.stride + x] =
                0xff000000 | ch(16, 36.) | ch(8, 13.) | ch(0, 23.);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_every_pixel_and_keeps_the_alpha_edge() {
        let mut dst = vec![0xffeef8e0; 11 * 7];
        dst[37] = 0xc0808080;
        let original = dst.clone();
        let strip = Strip {
            offset: 35,
            stride: 11,
            width: 7,
            original: dst[35..42].to_vec(),
        };
        strip.apply(&mut dst, 0.5, 2);
        assert_ne!(dst[38], original[38]);
        assert_eq!(dst[37], original[37]);
        assert_eq!(dst[..35], original[..35]);
        assert_eq!(dst[42..], original[42..]);
        strip.apply(&mut dst, 0., 2);
        assert_eq!(dst, original);
    }
}
