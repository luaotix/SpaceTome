//! Animate cached decoration independently of application paints and I/O.
//! A frame is scoped to one memory DC. During normal painting the artist
//! marks the pristine background and we compare it with the finished image.
//! Only those pixels which survived unchanged are eligible for modulation.
mod clock;
mod pixels;
use super::*;
pub use clock::{allowed, invalidate_policy, TIMER};
use pixels::Patch;
pub use pixels::{Timing, Tint};
use std::cell::RefCell;
use std::collections::HashMap;
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};

const MAX_AREA: i64 = 1_400_000;
const MAX_PATCHES: usize = 5;

struct Scene {
    offset: [i32; 2],
    size: [i32; 2],
    level: u8,
    interval: u32,
    // Elapsed presentation time is local to this visible window. The
    // operating system clock is only used for timing consecutive frames.
    time: u64,
    last_tick: u64,
    frames: u64,
    patches: Vec<Patch>,
    spare: Vec<pixels::Mask>,
}

impl Scene {
    fn delay(&self, elapsed: u64) -> u32 {
        self.patches
            .iter()
            .filter_map(|p| p.cadence(elapsed))
            .min()
            .unwrap_or(self.interval)
            .clamp(33, 200)
    }
}
struct Drawing {
    dc: HDC,
    dirty: RECT,
    scene: Scene,
    touched: Vec<RECT>,
    retained: bool,
}
thread_local! {
    static SCENES: RefCell<HashMap<HWND,Scene>> = RefCell::new(HashMap::new());
    static DRAWING: RefCell<Option<Drawing>> = const {RefCell::new(None)};
}

fn same(a: RECT, b: RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}
fn overlap(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}
fn contains(a: RECT, b: RECT) -> bool {
    a.left <= b.left && a.right >= b.right && a.top <= b.top && a.bottom >= b.bottom
}

pub fn recording(dc: HDC) -> bool {
    DRAWING.with_borrow(|d| d.as_ref().is_some_and(|d| d.dc == dc))
}

/// Reapply the last displayed phase to a retained surface. Explicit
/// timestamps in the test harness are relative to the window opening.
pub fn present(h: HWND, dc: HDC, at: Option<u64>) {
    if dc == 0 || !allowed() {
        return;
    }
    SCENES.with_borrow_mut(|windows| {
        if let Some(scene) = windows.get_mut(&h) {
            for patch in &mut scene.patches {
                patch.paint(dc, scene.offset, at.unwrap_or(scene.time), scene.level);
            }
        }
    })
}

pub fn stop(h: HWND) {
    if h != 0 && SCENES.with_borrow_mut(|cache| cache.remove(&h).is_some()) {
        clock::disarm(h);
    }
}

/// Read-only counters for the isolated renderer harness. No pixels, strings
/// or handles leave the window's own thread.
pub fn activity(h: HWND) -> Option<(u64, u64, usize)> {
    SCENES.with_borrow(|cache| cache.get(&h).map(|s| (s.frames, s.time, s.patches.len())))
}

/// Bind to the window's buffer before painting and drop before its final
/// blit. Never bind a print DC, a desktop DC, or a web capture.
#[must_use]
pub struct Frame {
    h: HWND,
    previous: Option<Drawing>,
    changed: bool,
}
impl Frame {
    pub fn begin(h: HWND, dc: HDC, dirty: RECT, level: u8) -> Self {
        Self::at(h, dc, dirty, level, [0; 2])
    }
    /// A retained window presents the same clean back buffer on exposure.
    pub fn retained(h: HWND, dc: HDC, dirty: RECT, level: u8) -> Self {
        report_level(h, level);
        let frame = Self::begin(h, dc, dirty, level);
        if frame.h != 0 {
            DRAWING.with_borrow_mut(|d| d.as_mut().unwrap().retained = true);
        }
        frame
    }
    pub fn at(h: HWND, dc: HDC, dirty: RECT, level: u8, offset: [i32; 2]) -> Self {
        let skip = Self {
            h: 0,
            previous: None,
            changed: false,
        };
        if h == 0 || dc == 0 {
            return skip;
        }
        if level == 0 || !clock::watch(h) || !allowed() {
            stop(h);
            return skip;
        }
        let mut bounds: RECT = unsafe { zeroed() };
        if unsafe { GetClientRect(h, &mut bounds) } == 0 {
            return skip;
        }
        let size = [bounds.right, bounds.bottom];
        let old = SCENES.with_borrow_mut(|m| m.remove(&h));
        let changed = old
            .as_ref()
            .is_none_or(|s| s.size != size || s.offset != offset);
        let mut scene = old.unwrap_or_else(|| Scene {
            offset,
            size,
            level,
            interval: 125,
            time: 0,
            last_tick: 0,
            frames: 0,
            patches: vec![],
            spare: vec![],
        });
        if changed {
            // Preserve just one panorama's immutable weights while switching
            // pages. Drop all actual foreground pixels and GDI surfaces.
            if scene.interval < 100 {
                scene.spare = scene.patches.drain(..).map(Patch::mask).collect();
            } else {
                scene.patches.clear();
            }
            scene.offset = offset;
            scene.size = size;
            scene.interval = 125;
        }
        if clock::interval(h) == 0 {
            scene.time = 0;
        }
        scene.level = level;
        let previous = DRAWING.with(|slot| {
            slot.replace(Some(Drawing {
                dc,
                dirty,
                scene,
                touched: Vec::new(),
                retained: false,
            }))
        });
        Self {
            h,
            previous,
            changed,
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        if self.h == 0 {
            return;
        }
        let Some(mut draw) = DRAWING.with(|f| f.replace(self.previous.take())) else {
            return;
        };
        let scene = &mut draw.scene;
        scene.patches.retain_mut(|patch| {
            if !overlap(patch.rect, draw.dirty) {
                return true;
            }
            let phase = (!draw.retained).then_some((scene.time, scene.level));
            draw.touched.iter().any(|r| same(patch.rect, *r))
                && patch.update(draw.dc, draw.dirty, phase)
        });
        if scene.patches.is_empty() {
            clock::disarm(self.h);
            return;
        }
        let h = self.h;
        let interval = scene.delay(scene.time);
        SCENES.with_borrow_mut(|m| m.insert(h, draw.scene));
        if self.changed || clock::interval(h) != interval {
            clock::arm(h, interval);
        }
    }
}

/// Register a bounded rectangle in local back-buffer coordinates. Rebuild its
/// static mask only when geometry or the artist's immutable key changes.
pub fn layer(
    dc: HDC,
    rect: RECT,
    key: u64,
    timing: Timing,
    interval: u32,
    sample: impl FnMut(i32, i32, u32) -> Option<Tint>,
) {
    register(dc, rect, key, interval, false, |input, area| {
        pixels::Brush::tints(input, area, timing, sample)
    });
}

/// A theme can shade a dense region in a single pass. The callback receives
/// the immutable underlay with a nonzero high byte wherever a control painted.
/// It must leave those destinations alone, even when the window is retained.
pub fn field(
    dc: HDC,
    rect: RECT,
    key: u64,
    cadence: fn(u64) -> u32,
    paint: impl FnMut(u64, u8, usize, &[u32], &mut [u32]) + 'static,
) {
    register(dc, rect, key, cadence(0), true, |input, _| {
        Some(pixels::Brush::field(input, cadence, paint))
    });
}

fn register(
    dc: HDC,
    requested: RECT,
    key: u64,
    interval: u32,
    exact: bool,
    make: impl FnOnce(&[u32], RECT) -> Option<pixels::Brush>,
) {
    DRAWING.with_borrow_mut(|current| {
        let Some(draw) = current.as_mut().filter(|d| d.dc == dc) else {
            return;
        };
        let s = &mut draw.scene;
        let rect = requested;
        let rect = RECT {
            left: rect.left.max(0).max(-s.offset[0]),
            top: rect.top.max(0).max(-s.offset[1]),
            right: rect.right.min(s.size[0] - s.offset[0]),
            bottom: rect.bottom.min(s.size[1] - s.offset[1]),
        };
        if (exact && !same(rect, requested))
            || rect.left >= rect.right
            || rect.top >= rect.bottom
            || !overlap(draw.dirty, rect)
        {
            return;
        }
        let fresh = draw.touched.is_empty();
        if fresh
            && draw.dirty.left <= 0
            && draw.dirty.top <= 0
            && draw.dirty.right >= s.size[0]
            && draw.dirty.bottom >= s.size[1]
        {
            s.interval = 125;
        }
        s.interval = s.interval.min(interval.clamp(33, 200));
        draw.touched.push(rect);
        if s.patches.iter().any(|p| p.key == key && same(p.rect, rect)) {
            return;
        }
        s.patches.retain(|p| !overlap(p.rect, rect));
        // Never learn a new baseline from partially updated storage.
        if !contains(draw.dirty, rect) || s.patches.len() >= MAX_PATCHES {
            return;
        }
        let area = |r: RECT| i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
        if area(rect) + s.patches.iter().map(|p| area(p.rect)).sum::<i64>() > MAX_AREA {
            return;
        }
        if let Some(patch) = Patch::new(dc, rect, key, &mut s.spare, make) {
            s.patches.push(patch);
        }
    });
}

/// A native dialog erases straight into the client. Stage its own painted
/// background first. Controls remain separate HWNDs and keep their own DCs.
pub fn dialog(h: HWND, out: HDC, rect: RECT, gradient: Gradient, level: u8) {
    if h != 0
        && level != 0
        && (gradient.1.is_some() || gradient.2.is_some() || gradient.3.is_some())
        && clock::watch(h)
        && allowed()
    {
        if let Some(layer) = Layer::new(out, rect.right, rect.bottom) {
            let frame = Frame::begin(h, layer.raw(), rect, level);
            super::gradient(layer.raw(), rect, gradient, 0);
            drop(frame);
            unsafe {
                BitBlt(
                    out,
                    0,
                    0,
                    rect.right,
                    rect.bottom,
                    layer.raw(),
                    0,
                    0,
                    SRCCOPY,
                );
            }
            return;
        }
    }
    if h != 0 {
        stop(h);
    }
    super::gradient(out, rect, gradient, 0);
}

/// The private (non-interactive) station has no visible DC. Report the
/// strength selected by the real renderer without starting an invisible
/// timer. The separate desktop test measures actual WM_TIMER dispatch.
pub fn report_level(h: HWND, level: u8) {
    if crate::noninteractive_station() {
        let value = if allowed() { isize::from(level) + 1 } else { 4 };
        unsafe {
            SetPropW(h, windows_sys::w!("SpaceTome.Motion.Level"), value);
        }
    }
}
