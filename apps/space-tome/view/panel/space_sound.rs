//! SpaceSound controls playback on demand. It shares the panel's DPI, fonts and palette,
//! but owns its window so that editing a setting can be resumed unchanged.
mod paint;
pub(super) mod worker;
use super::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use worker::{Change, Row, Worker};

const WIDTH: i32 = 280;
const SAMPLE_READY: u32 = WM_APP + 309;
const CAP: usize = 8;
const MASTER: i32 = 29;
const STEP: i32 = 34;
const TOP: i32 = 72;
const FOOT: i32 = 6;
const DETAIL: i32 = 23;
const MAX_HEIGHT: i32 = TOP + DETAIL + STEP * CAP as i32 + FOOT;
const TRACK: i32 = 47;
const END: i32 = 229;
const CLOSE: Box2 = Box2(249, 2, 28, 28);
const PREV: Box2 = Box2(175, 2, 24, 28);
const NEXT: Box2 = Box2(224, 2, 24, 28);

fn scale(h: HWND) -> f64 {
    width_scale(h, WIDTH)
}
unsafe fn position(h: HWND, pt: POINT, height: i32) -> bool {
    place(h, pt, WIDTH, height, MAX_HEIGHT, 10)
}

#[cfg(test)]
pub(crate) unsafe fn exercise(h: HWND, expanded: impl Fn(HWND)) {
    let scale = scale(h);
    let point = |x: i32, y: i32| {
        ((x as f64 * scale).round() as isize) | (((y as f64 * scale).round() as isize) << 16)
    };
    let level = || VIEW.with(|slot| slot.borrow().as_ref().unwrap().rows[1].level);
    let y = TOP + STEP / 2;
    let old_height = VIEW.with(|v| v.borrow().as_ref().unwrap().height());
    for open in [true, false] {
        SendMessageW(h, WM_LBUTTONDOWN, 1, point(110, 15));
        SendMessageW(h, WM_LBUTTONUP, 0, point(110, 15));
        VIEW.with(|v| {
            let v = v.borrow();
            let view = v.as_ref().unwrap();
            assert_eq!(view.expanded, open);
            assert_eq!(view.height(), old_height + if open { DETAIL } else { 0 });
            assert_eq!(view.hit(TRACK, view.app_top() + 17), Some(Hit::Bar(1)));
        });
        if open {
            expanded(h);
        }
    }
    VIEW.with(|v| assert!(v.borrow().as_ref().unwrap().rows[1].system));
    SendMessageW(h, WM_MOUSEMOVE, 0, point(TRACK, y));
    VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().selected(), Some(1)));
    SendMessageW(h, WM_LBUTTONDOWN, 1, point(TRACK, y));
    assert_eq!(level().percent, 0);
    SendMessageW(h, WM_XBUTTONUP, 1 << 16, 0);
    VIEW.with(|v| assert!(!v.borrow().as_ref().unwrap().expanded));
    SendMessageW(h, WM_MOUSEMOVE, 1, point(END + 10, y + STEP));
    VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().selected(), Some(1)));
    assert_eq!(level().percent, 100);
    SendMessageW(h, WM_LBUTTONUP, 0, point((TRACK + END) / 2, y));
    assert_eq!(level().percent, 50);
    SendMessageW(h, WM_LBUTTONDOWN, 1, point(23, y));
    SendMessageW(h, WM_LBUTTONUP, 0, point(23, y));
    assert!(level().muted);
    for (button, expanded) in [(1, true), (2, false)] {
        SendMessageW(h, WM_XBUTTONUP, button << 16, 0);
        VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().expanded, expanded));
        assert!(level().muted);
        assert_eq!(level().percent, 50);
    }
    let mut pt = POINT {
        x: (130. * scale) as i32,
        y: (y as f64 * scale) as i32,
    };
    ClientToScreen(h, &mut pt);
    let wheel = (pt.x as u16 as isize) | ((pt.y as u16 as isize) << 16);
    for n in [50, 52] {
        SendMessageW(h, WM_MOUSEWHEEL, 60 << 16, wheel);
        assert_eq!(level().percent, n);
    }
    VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().rows[2].level.percent, 35));
    test_ctrl_d(h, false);
    show();
    SendMessageW(h, WM_ACTIVATE, 0, 0);
    crate::popup::flush_blur(h);
    assert!(shown(h));
    VIEW.with(|v| assert!(!v.borrow().as_ref().unwrap().expanded));
    test_d(h, false, false);
    VIEW.with(|v| assert!(v.borrow().as_ref().unwrap().expanded));
    expanded(h);
    test_ctrl_d(h, false);
    assert!(shown(h));
    SendMessageW(h, WM_ACTIVATE, 0, 0);
    crate::popup::flush_blur(h);
    assert!(!shown(h));
    VIEW.with(|v| assert!(v.borrow().is_none()));
    show();
    let stale = crate::popup::fixture_down(h, true).unwrap();
    show();
    DispatchMessageW(&stale);
    assert!(shown(h));
    DispatchMessageW(&crate::popup::fixture_down(h, true).unwrap());
    assert!(!shown(h));
    assert!(crate::popup::fixture_down(h, true).is_none());
}

#[cfg(test)]
#[test]
fn pages_and_keyboard_use_visible_targets() {
    let mut view = View::new(POINT { x: 0, y: 0 });
    assert_eq!((WIDTH, view.height()), (280, 282));
    assert_eq!(view.hit(22, 46), Some(Hit::Mute(0)));
    assert_eq!(view.hit(150, 46), Some(Hit::Bar(0)));
    assert!(view.rows[1].system);
    assert_eq!(view.hit(END + 1, MASTER + STEP - 1), Some(Hit::Bar(0)));
    assert_eq!(view.hit(END + 1, MASTER + STEP), None);
    assert_eq!(view.hit(END + 1, TOP + STEP), Some(Hit::Bar(2)));
    assert_eq!(view.hit(265, 15), Some(Hit::Close));
    let mut rows = worker::sample();
    rows.extend_from_within(1..5);
    view.update(rows, false);
    assert_eq!(view.height(), 350);
    assert_eq!(view.hit(235, 15), Some(Hit::Next));
    view.page(true);
    assert_eq!(view.height(), 146);
    assert_eq!(view.hit(183, 15), Some(Hit::Prev));
    assert_eq!(view.hit(TRACK, TOP + 17), Some(Hit::Bar(9)));
    assert_eq!(view.hit(TRACK, TOP + STEP + 17), Some(Hit::Bar(10)));
    let previous = view.rows[10].level.percent;
    view.scroll(TRACK, TOP + STEP + 17, -120);
    assert_eq!(view.rows[10].level.percent, previous - 2);
    assert_eq!(view.rows[1].level.percent, 10);
    view.key(VK_UP);
    assert_eq!(view.focus, Some(view.rows.len() - 1));
    view.key(VK_DOWN);
    assert_eq!(view.first, 0);
    view.key(VK_SPACE);
    assert!(view.rows[0].level.muted);
    view.update(vec![], false);
    assert_eq!(view.hit(TRACK, TOP + 17), None);
}
#[cfg(test)]
#[test]
fn unrelated_exit_preserves_keyboard_target_and_decay() {
    let mut view = View::new(POINT { x: 0, y: 0 });
    view.focus = Some(3);
    let mut rows = worker::sample();
    rows[2].level.peak = 0.;
    rows.remove(1);
    view.sampled = std::time::Instant::now();
    view.update(rows, false);
    view.key(VK_RIGHT);
    assert_eq!(view.rows[0].level.percent, 58);
    assert_eq!(view.focus, Some(2));
    assert_eq!(view.rows[2].level.percent, 26);
    assert!(view.meters[2] > 0);
}
#[cfg(test)]
#[test]
fn active_first_respects_hover_and_partial_wheel() {
    let mut view = View::new(POINT { x: 0, y: 0 });
    let y = TOP + STEP + 17;
    let mut rows = worker::sample();
    rows[1].active = false;
    view.scroll(TRACK, y, 60);
    view.update(rows.clone(), false);
    assert_eq!(view.hover, Some(Hit::Bar(2)));
    assert_eq!(view.rows[2].level.percent, 35);
    view.scroll(TRACK, y, 60);
    assert_eq!(view.rows[2].level.percent, 37);
    view.hover = None;
    view.update(rows.clone(), false);
    assert!(view.rows[1].system);
    assert_eq!(view.rows[2].level.percent, 24);
    view.scroll(TRACK, y, 60);
    rows.remove(2);
    view.update(rows, false);
    assert_eq!(view.hover, None);
    view.scroll(TRACK, y, 60);
    assert_eq!(view.rows[2].level.percent, 35);
}
#[cfg(test)]
#[test]
fn missing_selection_never_edits_master() {
    let mut view = View::new(POINT { x: 0, y: 0 });
    view.focus = Some(3);
    let mut rows = worker::sample();
    rows.remove(2);
    view.update(rows, false);
    view.key(VK_LEFT);
    view.key(VK_SPACE);
    assert_eq!(view.rows[0].level.percent, 58);
    assert!(!view.rows[0].level.muted);
    assert_eq!(view.focus, None);
}
#[cfg(test)]
#[test]
fn system_is_first_in_the_app_list_only() {
    let mut view = View::new(POINT { x: 0, y: 0 });
    let mut rows = worker::sample();
    let system = rows.remove(5);
    rows[1].label = "系统声音".into();
    view.update(rows.clone(), false);
    assert!(!view.rows[1].system);
    assert_eq!(view.hit(TRACK, TOP + 17), Some(Hit::Bar(1)));
    rows.push(system.clone());
    view.update(rows, false);
    assert_eq!(view.rows[1].target, system.target);
    assert!(!view.rows[2].system);
    view.update(vec![view.rows[0].clone(), system], false);
    assert_eq!(view.apps(), 1);
    assert_eq!(view.height(), 112);
}
#[cfg(test)]
#[test]
fn quiet_peaks_use_the_whole_meter_without_changing_volume() {
    let level = |peak| worker::Level {
        percent: 24,
        muted: false,
        peak,
    };
    assert_eq!(meter(level(0.), 0, 0.08), 0);
    assert_eq!(meter(level(0.001), 0, 0.08), 17);
    assert_eq!(meter(level(0.01), 0, 0.08), 44);
    assert_eq!(meter(level(0.032), 0, 0.08), 58);
    assert_eq!(meter(level(1.), 0, 0.08), 100);
    assert_eq!(meter(level(0.), 58, 0.08), 35);
    assert_eq!(meter(level(0.), 58, 0.35), 0);
    let mut view = View::new(POINT { x: 0, y: 0 });
    assert_eq!(view.rows[3].level.percent, 24);
    assert_eq!(view.meters[3], 58);
    view.mute(3);
    assert_eq!(view.meters[3], 0);
    assert_eq!(view.rows[3].level.percent, 24);
}
thread_local! {
    static FRAME:buffer::PopupFrame=buffer::PopupFrame::default();
    static HANDLE:Cell<HWND>=const{Cell::new(0)};
    static VIEW:RefCell<Option<View>>=const{RefCell::new(None)};
    static BLURRED:Cell<u64>=const{Cell::new(0)};
    static LAST:Cell<u64>=const{Cell::new(0)};
}

pub(super) unsafe fn create() -> Result<Popup, String> {
    let (popup, h) = popup(
        "SpaceSound.Panel",
        "SpaceTome · 混音 SpaceSound",
        Some(proc),
    )?;
    HANDLE.with(|slot| slot.set(h));
    Ok(popup)
}
pub(crate) fn available() -> bool {
    HANDLE.with(Cell::get) != 0
}
unsafe fn shown(h: HWND) -> bool {
    // Like the main panel, check the popup itself even on a hidden station.
    GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0
}
pub(crate) unsafe fn tray() {
    // Shell may report one click as both RBUTTONUP and CONTEXTMENU.
    const GUARD_MS: u64 = 180;
    let now = GetTickCount64();
    if now.saturating_sub(LAST.with(Cell::get)) < GUARD_MS {
        return;
    }
    LAST.with(|v| v.set(now));
    let h = HANDLE.with(Cell::get);
    if shown(h) {
        ShowWindow(h, SW_HIDE);
    } else if now.saturating_sub(BLURRED.with(Cell::get)) >= GUARD_MS {
        show();
    }
}
pub(crate) unsafe fn show() {
    let h = HANDLE.with(Cell::get);
    if h == 0 {
        return;
    }
    use crate::activation::{self, Transition};
    let pinned = VIEW.with(|v| v.borrow().as_ref().is_some_and(|s| s.pinned));
    let next = activation::transition(h, true, GetCapture() == h);
    match next {
        Transition::Dismiss => return activation::dismiss(h),
        Transition::Busy => return,
        _ => {}
    }
    if next == Transition::Recall || shown(h) && pinned {
        crate::activation::show(
            h,
            crate::activation::View::Mixer,
            pinned,
            space_platform::activation::Focus::Control(h),
        );
        return;
    }
    let mut anchor = zeroed();
    GetCursorPos(&mut anchor);
    let view = View::new(anchor);
    if !position(h, anchor, view.height()) {
        return;
    }
    VIEW.with(|slot| slot.replace(Some(view)));
    if crate::activation::show(
        h,
        crate::activation::View::Mixer,
        false,
        space_platform::activation::Focus::Control(h),
    ) {
        frame::invalidate(h);
    } else if !shown(h) {
        VIEW.with(|slot| slot.take());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Mute(usize),
    Bar(usize),
    Device,
    Close,
    Prev,
    Next,
}
struct View {
    visits: space_platform::navigation::History<(usize, bool)>,
    anchor: POINT,
    worker: Option<Worker>,
    rows: Vec<Row>,
    meters: Vec<u8>,
    sampled: std::time::Instant,
    waiting: bool,
    failed: bool,
    expanded: bool,
    pinned: bool,
    first: usize,
    focus: Option<usize>,
    drag: Option<usize>,
    hover: Option<Hit>,
    wheel: i32,
    edited: bool,
}
// Map -72..0 dBFS to the full meter. This never feeds back into Change::Level.
// Attack immediately, then fall by a full scale in about 350 ms.
fn meter(level: worker::Level, previous: u8, elapsed: f32) -> u8 {
    if level.muted || level.percent == 0 {
        return 0;
    }
    let db = 20. * level.peak.max(f32::MIN_POSITIVE).log10();
    let signal = ((1. + db / 72.).clamp(0., 1.) * 100.).round() as u8;
    signal.max(previous.saturating_sub((elapsed * 285.).ceil() as u8))
}
impl View {
    fn new(anchor: POINT) -> Self {
        // The isolated station must never write to the user's audio endpoints.
        let worker = if !cfg!(test) && space_storage::daily_mode() && space_platform::interactive()
        {
            Worker::start(HANDLE.with(Cell::get))
        } else {
            None
        };
        let mut v = Self {
            visits: Default::default(),
            anchor,
            waiting: worker.is_some(),
            worker,
            rows: vec![],
            meters: vec![],
            sampled: std::time::Instant::now(),
            failed: false,
            expanded: false,
            pinned: false,
            first: 0,
            focus: None,
            drag: None,
            hover: None,
            wheel: 0,
            edited: false,
        };
        if let Some(worker) = &v.worker {
            if let Some((rows, failed)) = worker.take() {
                v.update(rows, failed);
            }
        }
        #[cfg(test)]
        v.update(worker::sample(), false);
        v
    }
    fn detail(&self) -> i32 {
        if self.expanded {
            DETAIL
        } else {
            0
        }
    }
    fn app_top(&self) -> i32 {
        TOP + self.detail()
    }
    // Only master volume is outside the scrollable session list.
    fn apps(&self) -> usize {
        self.rows.len().saturating_sub(1)
    }
    fn count(&self) -> usize {
        self.apps().saturating_sub(self.first).min(CAP)
    }
    fn height(&self) -> i32 {
        self.app_top() + STEP * self.count().max(1) as i32 + FOOT
    }
    fn selected(&self) -> Option<usize> {
        self.drag.or(match self.hover {
            Some(Hit::Bar(i) | Hit::Mute(i)) => Some(i),
            _ => self.focus,
        })
    }
    fn update(&mut self, mut rows: Vec<Row>, failed: bool) -> bool {
        // IsSystemSoundsSession is authoritative, even if an application
        // uses the same display name. Freeze app order during interaction.
        if let Some(index) = rows.iter().position(|r| r.system) {
            if index > 1 {
                rows[1..=index].rotate_right(1);
            }
        }
        let start = 1 + usize::from(rows.get(1).is_some_and(|r| r.system));
        if let Some(apps) = rows.get_mut(start..) {
            if self.focus.is_some() || self.hover.is_some() || self.first != 0 {
                apps.sort_by_key(|r| {
                    self.rows
                        .iter()
                        .position(|o| o.target == r.target)
                        .unwrap_or(usize::MAX)
                });
            } else {
                apps.sort_by_key(|r| !r.active);
            }
        }
        let different = rows.len() != self.rows.len()
            || rows
                .iter()
                .zip(&self.rows)
                .any(|(a, b)| a.target != b.target || a.system != b.system);
        if different {
            let old_first = self.first;
            self.focus = self
                .focus
                .and_then(|i| rows.iter().position(|r| r.target == self.rows[i].target));
            if let Some(i) = self.focus.filter(|i| *i > 0) {
                self.first = (i - 1) / CAP * CAP;
            } else {
                self.first = self.first.min(rows.len().saturating_sub(2) / CAP * CAP);
            }
            // Hover and partial wheel deltas belong to a physical location.
            // Keep them only if that location still refers to the same target.
            if let Some(Hit::Bar(i) | Hit::Mute(i)) = self.hover {
                if self.first != old_first
                    || !rows.get(i).is_some_and(|r| r.target == self.rows[i].target)
                {
                    self.hover = None;
                    self.wheel = 0;
                }
            }
            self.meters = rows
                .iter()
                .map(|r| {
                    self.rows
                        .iter()
                        .position(|o| o.target == r.target)
                        .map_or(0, |i| self.meters[i])
                })
                .collect();
        }
        let now = std::time::Instant::now();
        let elapsed = now.duration_since(self.sampled).as_secs_f32();
        self.sampled = now;
        let mut moved = false;
        for (value, row) in self.meters.iter_mut().zip(&rows) {
            let next = meter(row.level, *value, elapsed);
            moved |= next != *value;
            *value = next;
        }
        let changed = different
            || moved
            || self.waiting
            || failed != self.failed
            || rows.iter().zip(&self.rows).any(|(a, b)| {
                a.level.percent != b.level.percent
                    || a.level.muted != b.level.muted
                    || a.label != b.label
                    || a.icon.as_ref().map(|i| i.raw()) != b.icon.as_ref().map(|i| i.raw())
            });
        self.rows = rows;
        self.failed = failed;
        self.waiting = false;
        changed
    }
    fn row_top(&self, i: usize) -> i32 {
        if i == 0 {
            MASTER + self.detail()
        } else {
            self.app_top() + STEP * (i - 1 - self.first) as i32
        }
    }
    fn title_end(&self) -> i32 {
        if self.apps() > CAP {
            PREV.0
        } else {
            CLOSE.0
        }
    }
    fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        if CLOSE.hit(x, y) {
            return Some(Hit::Close);
        }
        if !self.rows.is_empty() && Box2(6, 2, self.title_end() - 6, 26).hit(x, y) {
            return Some(Hit::Device);
        }
        if self.apps() > CAP {
            if PREV.hit(x, y) && self.first > 0 {
                return Some(Hit::Prev);
            }
            if NEXT.hit(x, y) && self.first + CAP < self.apps() {
                return Some(Hit::Next);
            }
        }
        if self.rows.is_empty() || !(6..WIDTH - 6).contains(&x) {
            return None;
        }
        let master = self.row_top(0);
        let i = if (master..master + STEP).contains(&y) {
            0
        } else if (self.app_top()..self.app_top() + STEP * self.count() as i32).contains(&y) {
            self.first + 1 + ((y - self.app_top()) / STEP) as usize
        } else {
            return None;
        };
        if x < TRACK - 10 {
            Some(Hit::Mute(i))
        } else if x <= END + 10 {
            Some(Hit::Bar(i))
        } else {
            None
        }
    }
    fn edit(&mut self, i: usize, change: Change) {
        if let Some(row) = self.rows.get_mut(i) {
            self.edited = true;
            row.adjust(change);
            if row.level.muted || row.level.percent == 0 {
                self.meters[i] = 0;
            }
            if let Some(worker) = self.worker.as_mut() {
                worker.edit(row.target.clone(), change);
            }
        }
    }
    fn set(&mut self, i: usize, x: i32) {
        let p =
            (((x - TRACK).clamp(0, END - TRACK) * 100 + (END - TRACK) / 2) / (END - TRACK)) as u8;
        if self.rows[i].level.percent != p {
            self.edit(i, Change::Level(p));
        }
    }
    fn step(&mut self, i: usize, delta: i32) {
        let p = (self.rows[i].level.percent as i32 + delta).clamp(0, 100) as u8;
        if self.rows[i].level.percent != p {
            self.edit(i, Change::Level(p));
        }
    }
    fn mute(&mut self, i: usize) {
        self.edit(i, Change::Mute(!self.rows[i].level.muted));
    }
    fn travel(&mut self, direction: space_platform::navigation::Direction) {
        if self.drag.is_some() {
            return;
        }
        if let Some((first, expanded)) = self.visits.travel(direction, (self.first, self.expanded))
        {
            self.first = first.min(self.apps().saturating_sub(1) / CAP * CAP);
            self.expanded = expanded;
            // Audio sessions may have disappeared while on another page.
            self.focus = None;
            self.hover = None;
            self.wheel = 0;
        }
    }
    fn page(&mut self, next: bool) {
        if next {
            if self.first + CAP < self.apps() {
                self.first += CAP;
            }
        } else {
            self.first = self.first.saturating_sub(CAP);
        }
        self.hover = None;
        self.focus = None;
        self.wheel = 0;
    }
    fn scroll(&mut self, x: i32, y: i32, delta: i32) {
        if self.drag.is_some() {
            return;
        }
        let hit = self.hit(x, y);
        if hit != self.hover {
            self.hover = hit;
            self.wheel = 0;
        }
        self.wheel += delta;
        let steps = self.wheel / 120;
        self.wheel %= 120;
        if steps == 0 {
            return;
        }
        if let Some(Hit::Bar(i)) = hit {
            self.step(i, steps * 2);
        } else {
            self.page(steps < 0);
        }
    }
    fn key(&mut self, key: u16) {
        if self.rows.is_empty() || self.drag.is_some() {
            return;
        }
        match key {
            VK_TAB | VK_UP | VK_DOWN => {
                let n = self.rows.len();
                let reverse =
                    key == VK_UP || (key == VK_TAB && unsafe { GetKeyState(VK_SHIFT as i32) } < 0);
                let to = match (self.focus, reverse) {
                    (None, true) => n - 1,
                    (None, false) => 0,
                    (Some(at), true) => (at + n - 1) % n,
                    (Some(at), false) => (at + 1) % n,
                };
                self.first = to.saturating_sub(1) / CAP * CAP;
                self.focus = Some(to);
                self.hover = None;
            }
            VK_LEFT | VK_RIGHT | VK_SPACE | VK_RETURN => {
                let Some(at) = self.focus else { return };
                self.hover = None;
                if matches!(key, VK_LEFT | VK_RIGHT) {
                    self.step(at, if key == VK_LEFT { -2 } else { 2 });
                } else {
                    self.mute(at);
                }
            }
            VK_D if !self.rows.is_empty() => self.expanded = !self.expanded,
            VK_PRIOR | VK_NEXT => self.page(key == VK_NEXT),
            _ => {}
        }
    }
}

// Page changes can shrink the last page. Never resize while holding the
// RefCell borrow; SetWindowPos may synchronously dispatch more messages.
unsafe fn navigate(h: HWND, f: impl FnOnce(&mut View)) {
    let mut released = false;
    let resize = VIEW.with(|slot| {
        let mut slot = slot.borrow_mut();
        let v = slot.as_mut()?;
        let state = |s: &View| (s.first, s.focus, s.drag, s.hover, s.expanded, s.pinned);
        let old = v.height();
        let before = state(v);
        v.edited = false;
        let dragging = v.drag.is_some();
        f(v);
        if v.pinned != before.5 {
            crate::popup::pin(h, v.pinned);
        }
        released = dragging && v.drag.is_none();
        if v.edited || before != state(v) {
            frame::invalidate(h);
        }
        (old != v.height()).then_some((v.anchor, v.height()))
    });
    if released {
        // A frame (including a terminal one) can arrive while dragging.
        PostMessageW(h, SAMPLE_READY, 0, 0);
    }
    if let Some((pt, height)) = resize {
        position(h, pt, height);
    }
}

// Record user page changes, never a background refresh or an audio edit.
unsafe fn interact(h: HWND, action: impl FnOnce(&mut View)) {
    navigate(h, |v| {
        let from = (v.first, v.expanded);
        action(v);
        if (v.first, v.expanded) != from {
            v.visits.visit(from);
        }
    });
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if crate::popup::transient(h, msg, wp, lp, || BLURRED.set(GetTickCount64())) {
        return 0;
    }
    if space_platform::navigation::handle(msg, wp, lp, |direction| {
        navigate(h, |v| v.travel(direction));
    }) {
        return 1;
    }
    match msg {
        WM_ERASEBKGND => return 1,
        WM_SHOWWINDOW if wp == 0 => {
            FRAME.with(|f| f.clear());
            VIEW.with(|slot| slot.take());
            if GetCapture() == h {
                ReleaseCapture();
            }
        }
        WM_DESTROY => {
            FRAME.with(|f| f.clear());
            VIEW.with(|slot| slot.take());
            worker::reap(std::time::Duration::from_millis(180));
            HANDLE.with(|slot| slot.set(0));
        }
        SAMPLE_READY => {
            navigate(h, |v| {
                if v.drag.is_some() {
                    return;
                }
                let Some((rows, failed)) = v.worker.as_ref().and_then(Worker::take) else {
                    return;
                };
                if v.update(rows, failed) {
                    frame::invalidate(h);
                }
            });
        }
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            return space_storage::fixture::paint(h, space_theme::Module::Sound, wp)
        }
        WM_PAINT | WM_PRINTCLIENT => {
            FRAME.with(|frame| {
                frame.draw(
                    h,
                    if msg == WM_PRINTCLIENT { wp as HDC } else { 0 },
                    scale(h),
                    space_theme::Module::Sound,
                    |c| {
                        VIEW.with(|slot| {
                            if let Some(v) = slot.borrow().as_ref() {
                                paint::draw(c, v);
                            }
                        });
                    },
                )
            });
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if pin_shortcut(wp as u16) => {
            if lp & (1 << 30) == 0 {
                navigate(h, |v| v.pinned = !v.pinned);
            }
        }
        WM_KEYDOWN if wp as u16 != VK_ESCAPE => {
            interact(h, |v| v.key(wp as u16));
        }
        WM_CLOSE | WM_KEYDOWN => {
            ShowWindow(h, SW_HIDE);
        }
        WM_CAPTURECHANGED | WM_CANCELMODE | 0x02a3 => {
            if msg == 0x02a3 {
                FRAME.with(|f| f.leave());
            }
            navigate(h, |v| {
                if msg != 0x02a3 {
                    v.drag = None;
                }
                v.hover = None;
            });
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL => {
            let mut pt = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            if msg == WM_MOUSEWHEEL {
                ScreenToClient(h, &mut pt);
            }
            let s = scale(h);
            let (x, y) = (
                (pt.x as f64 / s).round() as i32,
                (pt.y as f64 / s).round() as i32,
            );
            let mut close = false;
            let mut capture = false;
            let mut hand = false;
            interact(h, |v| {
                let hit = v.hit(x, y);
                hand = hit.is_some() || v.drag.is_some();
                if hit != v.hover {
                    v.wheel = 0;
                    v.hover = hit;
                }
                match msg {
                    WM_MOUSEWHEEL => v.scroll(x, y, (wp >> 16) as i16 as i32),
                    WM_LBUTTONDOWN if v.drag.is_none() => {
                        v.focus = match hit {
                            Some(Hit::Bar(i) | Hit::Mute(i)) => Some(i),
                            _ => None,
                        };
                        match hit {
                            Some(Hit::Bar(i)) => {
                                v.drag = Some(i);
                                v.set(i, x);
                                capture = true;
                            }
                            Some(Hit::Mute(i)) => v.mute(i),
                            Some(Hit::Device) => v.expanded = !v.expanded,
                            Some(Hit::Close) => close = true,
                            Some(Hit::Next) => v.page(true),
                            Some(Hit::Prev) => v.page(false),
                            None => {}
                        }
                    }
                    WM_MOUSEMOVE | WM_LBUTTONUP => {
                        if let Some(i) = v.drag {
                            v.set(i, x);
                        }
                        if msg == WM_LBUTTONUP {
                            v.drag = None;
                        }
                    }
                    _ => {}
                }
            });
            if capture {
                SetCapture(h);
            }
            if msg == WM_LBUTTONUP && GetCapture() == h {
                ReleaseCapture();
            }
            if hand {
                SetCursor(LoadCursorW(0, IDC_HAND));
            }
            if msg == WM_MOUSEMOVE {
                FRAME.with(|f| f.track(h));
            }
            if close {
                ShowWindow(h, SW_HIDE);
            }
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}
