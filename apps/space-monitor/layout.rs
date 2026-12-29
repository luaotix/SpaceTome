//! The tray is the anchor. Explorer's buttons only limit the height we can use.
//! An incomplete accessibility reply is not a measurement of free space.
use super::{buttons, wide, Settings};
use space_monitor_core::config::{DisplayMode, Spacing};
mod events;
mod space;
pub(super) use events::Watch;
#[cfg(test)]
pub(super) mod tests;
use std::{
    mem::zeroed,
    ptr::null,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

pub(super) const PAGE_SECONDS: u64 = 6;
// A good measurement is reusable until invalidated. An event or a new probe
// starts the short grace period. Repeated failures cannot extend that grace.
const PROBE_INTERVAL: Duration = Duration::from_secs(30);
const DEGRADED: Duration = Duration::from_millis(3750);
const REPLY_LIMIT: Duration = Duration::from_secs(2);
// A second shell notification may invalidate the first measurement.
// Keep enough time for the coalesced event and its UIA reply.
const REFLOW: Duration = Duration::from_millis(350);
const CONFIRM_RESERVE: Duration = Duration::from_millis(60);
const SETTLE: Duration = Duration::from_millis(400);
const HOLD: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ValidUntil(Instant);
impl ValidUntil {
    fn confirmed(now: Instant) -> Self {
        Self(now + PROBE_INTERVAL + HOLD)
    }
    fn pending(now: Instant) -> Self {
        Self(now + HOLD)
    }
    fn invalidate(&mut self, now: Instant) {
        self.0 = self.0.min(now + HOLD);
    }
    fn expired(self, now: Instant) -> bool {
        now > self.0
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Slot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub rows: usize,
    pub dpi: i32,
}

impl Slot {
    pub fn pages(&self, total: usize) -> usize {
        total.div_ceil(self.rows)
    }

    pub fn items<'a>(&self, order: &'a [usize], page: usize) -> &'a [usize] {
        let start = (page % self.pages(order.len())) * self.rows;
        &order[start..(start + self.rows).min(order.len())]
    }
}

// Physical coordinates. Never mix data across monitors, DPI changes or Explorer restarts.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bar {
    hwnd: HWND,
    tray_hwnd: HWND,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    start: i32,
    start_end: i32,
    tray: i32,
    dpi: i32,
}
impl Bar {
    fn same_tray(self, other: Self) -> bool {
        Self {
            start: other.start,
            start_end: other.start_end,
            ..self
        } == other
    }

    fn height_for(&self, n: usize, padding: i32, c: &Settings) -> i32 {
        let logical = (n as i32 * (c.size * 2 + padding + c.spacing * 2) + 1) / 2;
        (logical * self.dpi + 48) / 96
    }
    fn fit(&self, edge: Option<i32>, c: &Settings) -> Option<Slot> {
        if self.width >= self.height
            || self.dpi <= 0
            || self.start < 0
            || self.start_end <= self.start
            || self.tray < self.start_end
            || self.tray > self.height
        {
            return None;
        }
        let px = |v: i32| (v * self.dpi + 48) / 96;
        let w = self.width.min(px(54));
        if w < px(38) {
            return None;
        }
        let gap = px(c.gap);
        let top = c.place == 2;
        let available = if top {
            self.start - 3 * gap
        } else {
            self.tray - edge.filter(|&e| e >= self.start_end && e <= self.tray)? - 2 * gap
        };
        let height = |n: usize, padding: i32| self.height_for(n, padding, c);
        let count = c.order.len();
        // First remove extra line padding. Never shrink an entire list into
        // unreadable type or let it cross the last application button.
        let rows = (1..=count).rev().find(|&n| height(n, 1) <= available)?;
        if rows < count && c.place != 0 {
            return None;
        }
        let h = height(rows, 5).min(available);
        Some(Slot {
            x: (self.width - w) / 2,
            y: if top { 2 * gap } else { self.tray - gap - h },
            w,
            h,
            rows,
            dpi: self.dpi,
        })
    }

    unsafe fn read() -> Option<Self> {
        let hwnd = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        if hwnd == 0 || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        let bounds = |id: HWND| {
            let mut r = zeroed::<RECT>();
            (id != 0 && GetWindowRect(id, &mut r) != 0).then_some(r)
        };
        let r = bounds(hwnd)?;
        if r.right - r.left >= r.bottom - r.top {
            return None;
        }
        let child = |name: &str| {
            let id = FindWindowExW(hwnd, 0, wide(name).as_ptr(), null());
            bounds(id)
                .filter(|a| {
                    a.left < r.right && a.right > r.left && a.bottom > a.top && a.bottom <= r.bottom
                })
                .map(|a| (id, a))
        };
        let (_, first) = child("Start")?;
        let (tray_hwnd, tray) = child("TrayNotifyWnd")?;
        Some(Self {
            hwnd,
            tray_hwnd,
            left: r.left,
            top: r.top,
            width: r.right - r.left,
            height: r.bottom - r.top,
            start: first.top - r.top,
            start_end: first.bottom - r.top,
            tray: tray.top - r.top,
            dpi: GetDpiForWindow(hwnd) as i32,
        })
    }
    unsafe fn measure(self) -> Option<buttons::Buttons> {
        let rect = RECT {
            left: self.left,
            top: self.top,
            right: self.left + self.width,
            bottom: self.top + self.height,
        };
        let m = buttons::measure(self.hwnd, rect, self.tray + self.top)?;
        (m.end >= self.top + self.start_end && m.end <= self.top + self.tray).then_some(m)
    }
}

// Requests and replies are bounded. A modal dialog must not leave a queue
// of obsolete measurements to be replayed as the user returns.
#[derive(Clone, Copy)]
struct Request {
    bar: Bar,
    at: Instant,
}

#[derive(Default)]
struct Stable {
    last: Option<(Bar, i32, ValidUntil)>,
    candidate: Option<(Bar, i32)>,
    ignore_before: Option<Instant>,
}
impl Stable {
    fn update(
        &mut self,
        now: Instant,
        bar: Bar,
        menu: bool,
        sample: Option<(Request, Option<i32>)>,
    ) -> Option<i32> {
        if self.last.is_some_and(|(b, edge, _)| {
            b != bar && !(menu && b.same_tray(bar) && edge >= bar.start_end)
        }) {
            self.last = None;
            self.candidate = None;
        }
        if menu {
            self.ignore_before = Some(now);
            self.candidate = None;
            // No stale reply from the menu may move or paginate the overlay.
            if let Some((_, edge, at)) = &mut self.last {
                *at = ValidUntil::pending(now);
                return Some(*edge);
            }
            return None;
        }
        if self.last.is_some_and(|(_, _, t)| t.expired(now)) {
            self.last = None;
            self.candidate = None;
        }
        if let Some((request, edge)) = sample {
            let valid = request.bar == bar
                && now.duration_since(request.at) < REPLY_LIMIT
                && self.ignore_before.is_none_or(|t| request.at > t);
            if let Some(edge) = edge.filter(|&e| valid && e >= bar.start_end && e <= bar.tray) {
                // A flyout or animation can temporarily report an extra button
                // or just the Start button. Confirm a change before reflowing.
                if self.last.is_none_or(|(_, old, _)| old == edge)
                    || self.candidate == Some((bar, edge))
                {
                    self.last = Some((bar, edge, ValidUntil::confirmed(now)));
                    self.candidate = None;
                } else {
                    self.candidate = Some((bar, edge));
                }
            } else {
                self.candidate = None;
            }
        }
        self.last.map(|(_, edge, _)| edge)
    }
}

// Only our own margin change can move the tray frame without moving
// the first real icon. Never extrapolate across a new monitor or tray.
#[derive(Clone, Copy)]
struct Anchor {
    bar: Bar,
    icons: i32,
    moving_to: Option<(i32, Instant)>,
}
impl Anchor {
    fn matches(self, bar: Bar, now: Instant) -> bool {
        self.bar.same_tray(bar)
            || self.moving_to.is_some_and(|(y, until)| {
                now < until
                    && (y - bar.tray).abs() <= 3
                    && Bar {
                        tray: bar.tray,
                        ..self.bar
                    }
                    .same_tray(bar)
            })
    }
}

pub(super) struct Locator {
    query: mpsc::SyncSender<Request>,
    reply: mpsc::Receiver<(Request, Option<buttons::Buttons>)>,
    space: space::Space,
    pub mode: DisplayMode,
    pub spacing: Spacing,
    missing_icons: bool,
    enabled: bool,
    stable: Stable,
    watched: bool,
    next: Instant,
    probes: usize,
    requested: Option<Bar>,
    anchor: Option<Anchor>,
    reflow: Option<(Bar, i32, Instant)>,
}
impl Locator {
    pub fn new(enabled: bool) -> Self {
        let ui = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        let (query, jobs) = mpsc::sync_channel::<Request>(1);
        let (done, reply) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let Ok(_apartment) = space_platform::com::Apartment::multithreaded() else {
                return;
            };
            for job in jobs {
                let edge = unsafe {
                    if job.at.elapsed() > REPLY_LIMIT || buttons::menu_open(job.bar.hwnd) {
                        None
                    } else {
                        let edge = job.bar.measure();
                        edge.filter(|_| !buttons::menu_open(job.bar.hwnd))
                    }
                };
                if done.send((job, edge)).is_err() {
                    break;
                }
                super::runtime::wake(ui);
            }
        });
        Self {
            query,
            reply,
            stable: Stable::default(),
            watched: false,
            space: space::Space::default(),
            mode: Default::default(),
            spacing: Default::default(),
            missing_icons: false,
            enabled,
            next: Instant::now(),
            probes: 0,
            requested: None,
            anchor: None,
            reflow: None,
        }
    }
    pub fn take_warning(&mut self) -> Option<&'static str> {
        self.space.warning.take()
    }
    pub fn subscribed(&mut self, ready: bool, now: Instant) {
        self.watched = ready;
        if !ready {
            self.next = self.next.min(now + DEGRADED);
        }
    }
    fn interval(&self, auto: bool) -> Duration {
        if !self.watched || (auto && (self.missing_icons || !self.space.verified())) {
            DEGRADED
        } else {
            PROBE_INTERVAL
        }
    }
    fn invalidate(&mut self, now: Instant) {
        if let Some((_, _, validity)) = &mut self.stable.last {
            validity.invalidate(now);
        }
        self.space.invalidate(now);
    }
    pub fn recheck(&mut self, now: Instant) {
        self.invalidate(now);
        self.stable.ignore_before = Some(now);
        // Coalesce a burst without deferring the first check indefinitely.
        self.next = self.next.min(now + Duration::from_millis(150));
    }
    pub fn bar(&self) -> HWND {
        self.requested.map_or(0, |b| b.hwnd)
    }
    pub fn probes(&self) -> usize {
        self.probes
    }
    pub fn deadline(&self, now: Instant) -> Instant {
        // A granted margin expires after 1.8 seconds. Renew it independently
        // of UI Automation. With no lease only a slow repair is needed.
        let repair = if self.space.has_lease() {
            Duration::from_millis(700)
        } else {
            Duration::from_secs(2)
        };
        if self.requested.is_some() {
            self.next
                .min(now + repair)
                .min(self.reflow.map_or(self.next, |(_, _, until)| until))
        } else {
            now + repair
        }
    }
    pub fn reset(&mut self) {
        self.space.reset();
        self.anchor = None;
        self.reflow = None;
        self.missing_icons = false;
        self.mode = DisplayMode::NoBar;
        self.spacing = Spacing::Idle;
        self.stable = Stable::default();
        self.watched = false;
        self.requested = None;
    }
    pub unsafe fn position(&mut self, c: &Settings) -> Option<(HWND, Slot)> {
        let now = Instant::now();
        let reply = self.reply.try_recv().ok();
        let Some(bar) = Bar::read() else {
            self.reset();
            return None;
        };
        if c.place == 2 {
            self.reset();
            self.spacing = Spacing::Fixed;
            return self.place(bar, None, c);
        }
        let menu = buttons::menu_open(bar.hwnd);
        let auto = self.enabled
            && c.place == 0
            && c.auto_space
            && bar.height >= 600
            && (bar.left + bar.width - GetSystemMetrics(SM_CXSCREEN)).abs() <= 2;
        if self.requested.is_none_or(|last| !last.same_tray(bar)) {
            self.missing_icons = false;
        }
        if auto {
            self.space.maintain(bar, now, menu);
        } else {
            self.space.reset();
        }
        let connecting = self.space.connecting();
        let reply = reply.map(|(job, measurement)| {
            let valid = job.bar == bar
                && !menu
                && now.duration_since(job.at) < REPLY_LIMIT
                && self.stable.ignore_before.is_none_or(|t| job.at > t);
            let edge = measurement.filter(|_| valid).map(|m| {
                let end = m.end - bar.top;
                let icons = m.icons.map(|y| y - bar.top);
                let before = self.space.requested();
                if auto {
                    self.missing_icons = icons.is_none();
                    if let Some(top) = icons {
                        self.space.observe(bar, c, end, top, job.at, now);
                    }
                }
                let top = icons
                    .filter(|&top| {
                        auto && top >= bar.tray
                            && top - bar.tray
                                <= space_monitor_win::xaml::MAX_GAP + bar.padding_limit() + 3
                    })
                    .unwrap_or(bar.tray);
                let delta = self.space.requested() - before;
                self.anchor = Some(Anchor {
                    bar,
                    icons: top,
                    moving_to: (delta != 0).then_some((bar.tray - delta, now + REPLY_LIMIT)),
                });
                end
            });
            (job, edge)
        });
        let previous = self.stable.last;
        let edge = self.stable.update(now, bar, menu, reply);
        if menu {
            self.next = now + SETTLE;
        } else {
            if let Some((_, measured)) = reply {
                // Never postpone an unsatisfied invalidation on a late reply.
                // Confirm a new reservation and collect a warm connection
                // promptly. Slow connections keep the normal settle cadence.
                if (!connecting && self.space.starting_reserve())
                    || (measured.is_none() && self.reflow.is_some())
                {
                    self.next = self.next.min(now + CONFIRM_RESERVE);
                } else if self.space.settling()
                    || self.stable.candidate.is_some()
                    || (measured.is_none() && self.stable.last.is_some())
                {
                    self.next = self.next.min(now + SETTLE);
                } else if measured.is_some() {
                    self.next = now + self.interval(auto);
                } else if self.next > now {
                    self.next = self.next.min(now + DEGRADED);
                }
            }
            if self.requested != Some(bar) || now >= self.next {
                self.invalidate(now);
                if self.query.try_send(Request { bar, at: now }).is_ok() {
                    self.probes = self.probes.wrapping_add(1);
                    self.requested = Some(bar);
                    // A slow or stuck UIA call never buys a full quiet interval.
                    self.next = now + REPLY_LIMIT;
                } else {
                    self.next = now + SETTLE;
                }
            }
        }
        let anchor = self
            .anchor
            .filter(|a| auto && a.matches(bar, now))
            .map(|a| a.icons)
            .unwrap_or(bar.tray);
        let fit = Bar {
            tray: anchor,
            ..bar
        };
        self.spacing = if c.place != 0 || !c.auto_space || !self.enabled {
            Spacing::Disabled
        } else if !auto {
            Spacing::Ineligible
        } else if self.missing_icons {
            Spacing::MissingIcons
        } else {
            self.space.status(now)
        };
        let edge = self.reserved_edge(now, bar, anchor, edge, previous, c);
        self.place(fit, edge, c)
    }

    // A changed Start or margin invalidates the UIA job. Keep a full
    // page only until a fresh measurement arrives or the grace expires.
    fn reserved_edge(
        &mut self,
        now: Instant,
        bar: Bar,
        anchor: i32,
        edge: Option<i32>,
        previous: Option<(Bar, i32, ValidUntil)>,
        c: &Settings,
    ) -> Option<i32> {
        if edge.is_some()
            || !matches!(
                self.spacing,
                Spacing::Applied(_) | Spacing::Idle | Spacing::Adjusting
            )
            || !self.anchor.is_some_and(|a| a.matches(bar, now))
        {
            self.reflow = None;
            return edge;
        }
        if let Some((old, end, valid)) = previous {
            if old != bar
                && self.anchor.is_some_and(|a| a.bar.same_tray(old))
                && !valid.expired(now)
            {
                // Before a margin is active, a growing centred group may
                // need some of the line padding. Check the projected edge.
                let projected =
                    if old.start == bar.start || matches!(self.spacing, Spacing::Applied(_)) {
                        end
                    } else if (old.start + end - old.height).abs() <= 1 {
                        end.max(bar.height - bar.start)
                    } else {
                        return None;
                    };
                self.reflow = Some((bar, projected, now + REFLOW));
            }
        }
        let (old, end, until) = self.reflow?;
        let fit = Bar {
            tray: anchor,
            ..bar
        };
        if now >= until
            || old != bar
            || end > bar.tray
            || !fit
                .fit(Some(end), c)
                .is_some_and(|s| s.rows == c.order.len())
        {
            self.reflow = None;
            return None;
        }
        Some(end)
    }
    fn place(&mut self, bar: Bar, edge: Option<i32>, c: &Settings) -> Option<(HWND, Slot)> {
        let mut slot = bar.fit(edge, c);
        // Keep the reserved page stationary when a button is removed:
        // UIA may report the shorter list before Explorer recentres it.
        if let Some(s) = slot
            .as_mut()
            .filter(|s| s.rows == c.order.len() && self.space.requested() > 0)
        {
            let height = s.h.min(bar.height_for(s.rows, 1, c) + 1);
            s.y += s.h - height;
            s.h = height;
        }
        self.mode = match slot {
            None if edge.is_none() && c.place != 2 => DisplayMode::Measuring,
            None => DisplayMode::NoRoom,
            Some(s) if s.pages(c.order.len()) > 1 => DisplayMode::Rotating,
            Some(_) => DisplayMode::Visible,
        };
        Some((bar.hwnd, slot?))
    }
}
