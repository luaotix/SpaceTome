//! The STA owns the hooks. Callbacks can re-enter during a shell COM call,
//! so only flag a change here and classify windows after dispatch.
use super::*;
use space_platform::hooks::EventHook;
use std::cell::Cell;
use windows_sys::Win32::{
    System::Power::{
        RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
    },
    UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK},
};

thread_local! {
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    static OBSERVED: Cell<Observed> = const { Cell::new(Observed { window:0, preview:0, foreground:0, base:0 }) };
}

// Only one ordinary (or maximized) window is needed to justify that scene.
// Destruction notifications often arrive after a hidden helper HWND is gone.
#[derive(Clone, Copy)]
pub(super) struct Observed {
    pub window: HWND,
    pub preview: HWND,
    pub foreground: HWND,
    pub base: usize,
}
impl Observed {
    pub fn remember(self) {
        OBSERVED.set(self);
    }
    fn relevant(self, h: HWND) -> bool {
        h != 0 && (h == self.window || h == self.preview || h == self.foreground)
    }
}

// Only the appearance worker owns these observations. While all eligible
// windows are normal, any one of them can maximize without a WinEvent. Once
// one is maximized, it alone is sufficient evidence for that scene.
#[derive(Default)]
pub(super) struct Geometry {
    anchor: HWND,
    foreground: HWND,
    zoomed: [Option<bool>; 2],
    others: Vec<HWND>,
}
impl Geometry {
    fn state(hwnd: HWND) -> Option<bool> {
        if hwnd == 0 {
            return None;
        }
        unsafe { (on_screen(hwnd) && has_area(hwnd)).then(|| IsZoomed(hwnd) != 0) }
    }
    pub fn capture(anchor: HWND, foreground: HWND, others: Vec<HWND>) -> Self {
        let foreground = if foreground == anchor { 0 } else { foreground };
        Self {
            anchor,
            foreground,
            zoomed: [Self::state(anchor), Self::state(foreground)],
            others,
        }
    }
    pub fn changed(&self) -> bool {
        self.zoomed != [Self::state(self.anchor), Self::state(self.foreground)]
            || self.others.iter().any(|&h| unsafe {
                // A cached window may now be hidden, minimized or on another
                // desktop. Only pay for classification/DWM on a positive hint.
                IsZoomed(h) != 0 && on_screen(h) && application(h, class(h, &mut [0; 128]))
            })
    }
}

unsafe extern "system" fn notify(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if event >= EVENT_OBJECT_CREATE || event == EVENT_SYSTEM_MOVESIZEEND {
        if object != OBJID_WINDOW || child != 0 || h == 0 {
            return;
        }
        let previous = OBSERVED.get();
        if event == EVENT_OBJECT_DESTROY {
            if previous.relevant(h) {
                DIRTY.set(true);
            }
            return;
        }
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        if style & WS_CHILD != 0 {
            return;
        }
        let mut buf = [0; 128];
        let cls = class(h, &mut buf);
        let shell = [
            "XamlExplorerHostIslandWindow",
            "TaskListThumbnailWnd",
            "Windows.UI.Core.CoreWindow",
            "MultitaskingViewFrame",
        ]
        .iter()
        .any(|s| matches_class(cls, s));
        if matches!(event, EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED) {
            if !shell && !previous.relevant(h) {
                return;
            }
        } else if !shell {
            if !visible(h)
                || IsIconic(h) != 0
                || !app(
                    cls,
                    GetWindowLongW(h, GWL_EXSTYLE) as u32,
                    GetWindow(h, GW_OWNER) != 0,
                )
            {
                return;
            }
            // Dragging and resizing inside this monitor cannot change the
            // scene unless the window becomes maximized or leaves the screen.
            if event == EVENT_SYSTEM_MOVESIZEEND
                && previous.window != 0
                && (IsZoomed(h) != 0) == (previous.base == 2)
                && MonitorFromWindow(h, MONITOR_DEFAULTTONULL) != 0
            {
                let mut rect = zeroed::<RECT>();
                if GetWindowRect(h, &mut rect) != 0
                    && rect.right - rect.left > 1
                    && rect.bottom - rect.top > 1
                {
                    return;
                }
            }
        }
    }
    DIRTY.set(true);
}

pub(super) unsafe extern "system" fn control_proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if m == WM_POWERBROADCAST {
        DIRTY.set(true);
        return 1;
    }
    DefWindowProcW(h, m, w, l)
}

pub(super) struct Watch {
    _hooks: Vec<EventHook>,
    power: HPOWERNOTIFY,
    degraded: bool,
}
impl Watch {
    pub unsafe fn new(h: HWND) -> Self {
        Self::install(h, WINEVENT_SKIPOWNPROCESS)
    }
    pub(super) unsafe fn install(h: HWND, flags: u32) -> Self {
        let mut hooks = Vec::new();
        let mut degraded = false;
        for (first, last) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            // LOCATIONCHANGE also queues a callback for each pointer move.
            // Filtering OBJID_CURSOR inside notify would still wake the STA.
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            let raw = SetWinEventHook(
                first,
                last,
                0,
                Some(notify),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | flags,
            );
            if raw == 0 {
                degraded = true;
            } else {
                hooks.push(EventHook::from_raw(raw));
            }
        }
        // GUID_POWER_SAVING_STATUS, delivered to our message-only window.
        let id = windows_sys::core::GUID::from_u128(0xe00958c0_c213_4ace_ac77_fecced2eeea5);
        let power = RegisterPowerSettingNotification(h, &id, 0);
        Self {
            _hooks: hooks,
            power,
            degraded,
        }
    }
    pub fn needs_fallback(&self, c: Appearance) -> bool {
        self.degraded || (self.power == 0 && c.modes[6] != 0)
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if self.power != 0 {
            unsafe {
                UnregisterPowerSettingNotification(self.power);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Schedule {
    first: Option<Instant>,
    settled: Option<Instant>,
    geometry: Option<(Instant, Duration)>,
    reconcile: Option<Instant>,
}
impl Schedule {
    const SHAPE: Duration = Duration::from_secs(2);
    const RESYNC: Duration = Duration::from_secs(30);
    const DEGRADED: Duration = Duration::from_secs(3);

    pub fn observed(&mut self, now: Instant, view: &Geometry, c: Appearance, degraded: bool) {
        // If maximizing cannot change the brush, the settings label can be
        // checked on the existing maintenance beat. Do not add a wake for it.
        let period = if c.modes[1] == c.modes[2] {
            RECHECK
        } else {
            Self::SHAPE
        };
        self.geometry =
            (view.anchor != 0 || view.foreground != 0).then_some((now + period, period));
        self.reconcile = Some(
            now + if degraded {
                Self::DEGRADED
            } else {
                Self::RESYNC
            },
        );
    }

    pub fn refresh(&mut self, now: Instant) -> bool {
        self.due(now) || self.reconcile.is_some_and(|t| now >= t)
    }

    // Keep the absolute maintenance / lease deadline even if a geometry
    // check finds no change. Only a real change may take us back to drive.
    pub(super) fn deadline(
        &mut self,
        now: Instant,
        beat: Instant,
        view: Option<&Geometry>,
    ) -> Instant {
        let until = self
            .first
            .into_iter()
            .chain(self.settled)
            .chain(self.reconcile)
            .fold(beat, Instant::min);
        let Some((at, period)) = &mut self.geometry else {
            return until;
        };
        if now >= *at {
            *at = now + *period;
            if view.is_some_and(Geometry::changed) {
                self.first = Some(now);
                return now;
            }
        }
        if *period == Self::SHAPE {
            until.min(*at)
        } else {
            until
        }
    }
    fn signal(&mut self, now: Instant) {
        // Bound latency even if windows keep moving. One trailing check covers
        // minimize animations and the Start -> Search visibility handoff.
        self.first.get_or_insert(now + Duration::from_millis(75));
        self.settled = Some(now + Duration::from_millis(350));
    }
    pub fn confirm(&mut self, now: Instant) {
        self.settled.get_or_insert(now + Duration::from_millis(180));
    }
    pub fn due(&mut self, now: Instant) -> bool {
        let mut ready = false;
        for time in [&mut self.first, &mut self.settled] {
            if time.is_some_and(|t| now >= t) {
                *time = None;
                ready = true;
            }
        }
        ready
    }
    pub unsafe fn wait(
        &mut self,
        rx: &Receiver<()>,
        wake: &Wake,
        beat: Instant,
        view: Option<&Geometry>,
    ) -> bool {
        loop {
            if rx.try_recv() != Err(mpsc::TryRecvError::Empty) {
                return false;
            }
            let mut msg = zeroed();
            for _ in 0..64 {
                if PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let now = Instant::now();
            if DIRTY.replace(false) {
                self.signal(now);
            }
            let until = self.deadline(now, beat, view);
            if now >= until {
                return true;
            }
            let ms = (until - now).as_millis() as u32 + 1;
            match MsgWaitForMultipleObjectsEx(1, &wake.raw(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            {
                WAIT_OBJECT_0 => {
                    // Explicit configuration change or shutdown.
                    self.first = Some(Instant::now());
                    return rx.try_recv() == Err(mpsc::TryRecvError::Empty);
                }
                WAIT_FAILED => return !stopped(rx, Duration::from_millis(100)),
                _ => {}
            }
        }
    }
}

#[test]
fn a_quiet_scene_is_eventually_reconciled_even_without_a_window_or_lease() {
    let t = Instant::now();
    for (degraded, delay) in [(false, Schedule::RESYNC), (true, Schedule::DEGRADED)] {
        let view = Geometry::default();
        let mut s = Schedule::default();
        s.observed(t, &view, Appearance::default(), degraded);
        assert!(!s.refresh(t + delay - Duration::from_millis(1)));
        assert!(s.refresh(t + delay));
    }
}

#[test]
fn coalesces_bursts_and_then_stays_idle() {
    let mut s = Schedule::default();
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    for i in 0..70 {
        s.signal(at(i));
    }
    assert!(!s.due(at(74)));
    assert!(s.due(at(75)));
    assert!(!s.due(at(410)));
    assert!(s.due(at(419)));
    for i in 1..3600 {
        assert!(!s.due(at(i * 1000)));
    }
}
