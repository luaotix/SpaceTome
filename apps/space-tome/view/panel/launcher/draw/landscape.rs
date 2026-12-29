//! One camera and one device bitmap for both the home window and its
//! native EDIT. Geometry is shared by all themes that supply a panorama.
use super::*;
use space_theme::{Art, Framing};
use std::hash::{BuildHasher, RandomState};

// One bag per piece of artwork on this launcher's UI thread. Only a real
// animated paint draws an entry. Repainting, searching, changing level and
// restoring a subpage must not choose a different opening in this visit.
#[derive(Default)]
struct Openings {
    bag: Vec<usize>,
    last: Option<usize>,
    current: Option<usize>,
    seed: u16,
}
impl Openings {
    fn choose(&mut self, count: usize) -> usize {
        if let Some(i) = self.current {
            return i;
        }
        let random = RandomState::new().hash_one(self.last) as usize;
        self.seed = (random.rotate_right(17)) as u16;
        let first = self.bag.is_empty();
        if first {
            self.bag.extend(0..count);
        }
        // When refilling, choose uniformly from all but the last item.
        let slot = match self.last {
            Some(last) if first && count > 1 => (last + 1 + random % (count - 1)) % count,
            _ => random % self.bag.len(),
        };
        let index = self.bag.swap_remove(slot);
        self.last = Some(index);
        self.current = Some(index);
        index
    }
}

thread_local! {
    static OPENINGS: RefCell<Vec<(Art, Openings)>> = const {RefCell::new(Vec::new())};
    static HOME: RefCell<Option<(Art,Framing,buffer::Dib)>> = const {RefCell::new(None)};
}
pub(in super::super) fn end_opening() {
    OPENINGS.with_borrow_mut(|items| {
        for (_, openings) in items {
            openings.current = None;
        }
    });
}

fn opening(art: Art, count: usize) -> (usize, u16) {
    OPENINGS.with_borrow_mut(|items| {
        if let Some((_, order)) = items.iter_mut().find(|(key, _)| *key == art) {
            return (order.choose(count), order.seed);
        }
        let mut order = Openings::default();
        let choice = (order.choose(count), order.seed);
        items.push((art, order));
        choice
    })
}

#[cfg(test)]
pub(in super::super) fn active_opening(art: Art) -> Option<usize> {
    OPENINGS.with_borrow(|items| items.iter().find(|(key, _)| *key == art)?.1.current)
}

pub(super) fn release() {
    HOME.with(|v| v.take());
}

pub(in super::super) fn camera(p: Palette, state: &State) -> Option<(Art, Framing)> {
    if !state.quick() || !p.continuous() {
        return None;
    }
    let layout = state.layout();
    let frame = layout.framing(p, state.has_more(layout, layout.pins.is_some()))?;
    p.art.panorama().map(|_| (p.art, frame))
}

/// Draw the entire backing bitmap even when the DC clips to the hint or
/// a hover target. No rescaling, readback or fractional origin drift.
pub(in super::super) fn scenery(c: &Canvas, (art, view): (Art, Framing)) -> bool {
    let area = Box2(0, 0, view.width, view.height);
    if c.dc == 0 || !c.visible(area) {
        return true;
    }
    let Some(image) = art.panorama() else {
        return false;
    };
    let r = area.rect(c.s);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    HOME.with_borrow_mut(|entry| {
        if entry.as_ref().is_none_or(|(key, frame, dib)| {
            *key != art || *frame != view || dib.width != w || dib.height != h
        }) {
            let Some(dib) =
                buffer::Dib::pixels(w, h, |out| image.paint(view, w as usize, h as usize, out))
            else {
                return false;
            };
            *entry = Some((art, view, dib));
        }
        unsafe {
            let copied = BitBlt(
                c.dc,
                r.left,
                r.top,
                w,
                h,
                entry.as_ref().unwrap().2.raw(),
                0,
                0,
                SRCCOPY,
            ) != 0;
            if copied && image.opening_count() > 0 && space_platform::gdi::motion::recording(c.dc) {
                let (index, seed) = opening(art, image.opening_count());
                for (i, mut exposure) in image
                    .exposures(view, w, h, index, seed)
                    .into_iter()
                    .enumerate()
                {
                    let [left, top, right, bottom] = exposure.bounds;
                    // Never reuse a retained mask with another artist's callback.
                    let key = (u64::from(seed) << 48)
                        | (view.horizon as u64) << 32
                        | (view.center as u64) << 16
                        | (index as u64) << 8
                        | (art as u64) << 4
                        | i as u64;
                    space_platform::gdi::motion::field(
                        c.dc,
                        RECT {
                            left,
                            top,
                            right,
                            bottom,
                        },
                        key,
                        exposure.cadence,
                        move |t, level, width, base, out| {
                            exposure.paint(t, level, width, base, out)
                        },
                    );
                }
            }
            copied
        }
    })
}

/// Reuse the same colour treatment and proportions, but with a separate
/// bounded cache entry so hovering the gallery never replaces the home image.
pub(super) fn miniature(c: &Canvas, area: Box2, p: Palette, image: &space_theme::Panorama) {
    let Box2(_, _, w, h) = area;
    art::cached(c, area, p.art, 4, || {
        let view = space_theme::Framing {
            width: w,
            height: h,
            center: w * 3 / 4,
            horizon: h * 57 / 100,
            span: w,
            clear: h / 8,
            sky: p.sky(),
        };
        let (width, height) = ((w * 2) as usize, (h * 2) as usize);
        let mut bitmap = vec![0; width * height];
        image.paint(view, width, height, &mut bitmap);
        (width, height, bitmap)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_bags_cover_all_choices_and_never_repeat_at_the_join() {
        for n in 1..=10 {
            let mut sequence = Openings::default();
            let mut previous = None;
            for _ in 0..32 {
                let mut bag = vec![false; n];
                for _ in 0..n {
                    let index = sequence.choose(n);
                    assert!(!bag[index]);
                    assert!(n == 1 || previous != Some(index));
                    let seed = sequence.seed;
                    assert_eq!(index, sequence.choose(n));
                    assert_eq!(seed, sequence.seed);
                    bag[index] = true;
                    previous = Some(index);
                    sequence.current = None;
                }
                assert!(bag.into_iter().all(|flag| flag));
            }
        }
    }
}
