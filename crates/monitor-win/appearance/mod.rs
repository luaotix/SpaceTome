//! Taskbar appearance does not depend on the readout, spacing or sampling.
#[path = "../glass/contract.rs"]
mod contract;
mod events;
mod shell;
#[cfg(test)]
mod tests;
use contract::*;
use space_monitor_core::config::{Appearance, AppearanceStatus as Status};
use space_platform::process::{mutex_present, Wake};
use space_platform::window::{Window, WindowClass};
use std::{
    mem::zeroed,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        Gdi::*,
    },
    System::{
        LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount,
        Threading::GetCurrentProcessId,
    },
    UI::WindowsAndMessaging::*,
};

// Per-session single-instance name in TranslucentTB 2026.4, Common/constants.hpp.
// Open only for the length of the check so a restart is never held up.
const TRANSLUCENT_TB: &str = "344635E9-9AE4-4E60-B128-D53E25AB70A7";
const ORIGINAL: u8 = 5;
const RENEW: Duration = Duration::from_millis(600);
const RECHECK: Duration = Duration::from_secs(10);
const _: () = assert!(2 * RENEW.as_millis() < LEASE as u128);
use std::sync::mpsc::{self, Receiver, Sender};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
fn compatible(value: isize) -> bool {
    value != 0 && value == revision()
}
unsafe fn pid(h: HWND) -> u32 {
    let mut id = 0;
    GetWindowThreadProcessId(h, &mut id);
    id
}
unsafe fn class(h: HWND, buf: &mut [u16; 128]) -> &[u16] {
    let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32);
    &buf[..n.max(0) as usize]
}
fn matches_class(cls: &[u16], ascii: &str) -> bool {
    cls.len() == ascii.len() && cls.iter().copied().eq(ascii.bytes().map(u16::from))
}
fn app(cls: &[u16], ex: u32, owned: bool) -> bool {
    const EXCLUDED: &[&str] = &[
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "TaskListThumbnailWnd",
        "Progman",
        "WorkerW",
        "Windows.UI.Core.CoreWindow",
        "XamlExplorerHostIslandWindow",
        "Shell_InputSwitchTopLevelWindow",
        "SpaceTome.Stats.Monitor",
        "SpaceMonitor.Readings",
        "#32768",
        "tooltips_class32",
        "MultitaskingViewFrame",
        "Windows.UI.Input.InputSite.WindowClass",
        "TaskSwitcherWnd",
        "Windows.UI.Composition.DesktopWindowContentBridge",
    ];
    ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
        && (!owned || ex & WS_EX_APPWINDOW != 0)
        && !EXCLUDED.iter().any(|name| matches_class(cls, name))
}
struct Windows {
    explorer: u32,
    ignore: u32,
    edge: i32,
    preview: HWND,
    window: HWND,
    best: usize,
    others: Vec<HWND>,
}
fn thumbnail(cls: &[u16], r: &RECT, edge: i32, height: i32) -> bool {
    if r.right <= r.left + 1 || r.bottom <= r.top + 1 {
        return false;
    }
    matches_class(cls, "TaskListThumbnailWnd")
        || (matches_class(cls, "XamlExplorerHostIslandWindow")
            && r.right.abs_diff(edge) <= 48
            && r.left < edge
            && r.bottom - r.top < height - 4)
}
// The taskbar and Task View both use a screen-sized XAML host. The visible
// thumbnail is a small window-relative region on the taskbar thread.
unsafe fn shell_bounds(h: HWND) -> Option<RECT> {
    let mut r = zeroed::<RECT>();
    if GetWindowRect(h, &mut r) == 0 {
        return None;
    }
    let mut region = zeroed::<RECT>();
    match GetWindowRgnBox(h, &mut region) {
        NULLREGION => return None,
        SIMPLEREGION | COMPLEXREGION => {
            region.left += r.left;
            region.right += r.left;
            region.top += r.top;
            region.bottom += r.top;
            r = region;
        }
        _ => {} // No explicit region on a normal Task View window.
    }
    Some(r)
}
fn task_view_island(bounds: &RECT, bar_thread: bool, width: i32, height: i32) -> bool {
    // Do not promote the taskbar's host while Explorer is replacing its region.
    !bar_thread
        && bounds.left <= 4
        && bounds.top <= 4
        && bounds.right >= width - 4
        && bounds.bottom >= height - 4
}

/// Both the readout and scene selection need the visible XAML island bounds.
/// A taskbar flyout can have a monitor-sized client even when its clip is tiny.
///
/// # Safety
/// Pass the XAML host and its taskbar on the same desktop, with monitor
/// coordinates in the calling thread's DPI context.
pub unsafe fn fullscreen_island(h: HWND, bar: HWND, screen: RECT) -> bool {
    let bar_thread =
        GetWindowThreadProcessId(h, null_mut()) == GetWindowThreadProcessId(bar, null_mut());
    shell_bounds(h).is_some_and(|mut bounds| {
        OffsetRect(&mut bounds, -screen.left, -screen.top);
        task_view_island(
            &bounds,
            bar_thread,
            screen.right - screen.left,
            screen.bottom - screen.top,
        )
    })
}
unsafe fn cloaked(h: HWND) -> bool {
    let mut cloak = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4) >= 0
        && cloak != 0
}
unsafe fn visible(h: HWND) -> bool {
    // IsWindowVisible includes the invisible desktop of the test station.
    #[cfg(test)]
    if space_platform::noninteractive_station() {
        return GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0;
    }
    IsWindowVisible(h) != 0
}
unsafe fn on_screen(h: HWND) -> bool {
    visible(h) && IsIconic(h) == 0 && MonitorFromWindow(h, MONITOR_DEFAULTTONULL) != 0
}
unsafe fn has_area(h: HWND) -> bool {
    let mut r = zeroed::<RECT>();
    GetWindowRect(h, &mut r) != 0 && r.right - r.left > 1 && r.bottom - r.top > 1
}
unsafe fn application(h: HWND, cls: &[u16]) -> bool {
    app(
        cls,
        GetWindowLongW(h, GWL_EXSTYLE) as u32,
        GetWindow(h, GW_OWNER) != 0,
    ) && has_area(h)
        && !cloaked(h)
}
unsafe extern "system" fn visit(h: HWND, l: LPARAM) -> BOOL {
    let state = &mut *(l as *mut Windows);
    if !on_screen(h) || h == GetShellWindow() || pid(h) == state.ignore {
        return 1;
    }
    let mut buf = [0; 128];
    let cls = class(h, &mut buf);
    if (matches_class(cls, "TaskListThumbnailWnd")
        || matches_class(cls, "XamlExplorerHostIslandWindow"))
        && pid(h) == state.explorer
        && shell_bounds(h)
            .is_some_and(|b| thumbnail(cls, &b, state.edge, GetSystemMetrics(SM_CYSCREEN)))
        && !cloaked(h)
    {
        state.preview = h;
        return 1;
    }
    if !application(h, cls) {
        return 1;
    }
    if IsZoomed(h) != 0 {
        state.others.clear();
        state.best = 2;
        state.window = h;
        return 0;
    }
    if state.window == 0 {
        state.window = h;
    } else {
        state.others.push(h);
    }
    state.best = 1;
    1
}
unsafe fn overlay(shell: &shell::Shell, bar: HWND, fg: HWND, c: Appearance) -> Option<usize> {
    let mut power = zeroed::<SYSTEM_POWER_STATUS>();
    if c.modes[6] != 0 && GetSystemPowerStatus(&mut power) != 0 && power.SystemStatusFlag == 1 {
        return Some(6);
    }
    let mut buf = [0; 128];
    let cls = class(fg, &mut buf);
    if matches_class(cls, "MultitaskingViewFrame")
        || (matches_class(cls, "XamlExplorerHostIslandWindow")
            && pid(fg) == pid(bar)
            && fullscreen_island(
                fg,
                bar,
                RECT {
                    left: 0,
                    top: 0,
                    right: GetSystemMetrics(SM_CXSCREEN),
                    bottom: GetSystemMetrics(SM_CYSCREEN),
                },
            ))
    {
        return Some(5);
    }
    shell.menu(fg)
}

#[derive(Default)]
struct Scene {
    base: usize,
    current: usize,
    preview: HWND,
    geometry: events::Geometry,
    empty_since: Option<Instant>,
    config: Option<Appearance>,
    scans: usize,
}
impl Scene {
    fn select(&mut self, best: usize, preview: HWND, now: Instant) {
        self.preview = preview;
        if preview != 0 {
            self.geometry = events::Geometry::default();
        }
        // Peek can cloak the real windows for the whole thumbnail interaction.
        // Only keep a previously observed window scene, never Start/Search.
        if self.base != 0 && preview != 0 {
            self.empty_since = None;
        } else if best == 0 && self.base != 0 {
            // Confirm an empty desktop once after transient hide/show sequences.
            if now.duration_since(*self.empty_since.get_or_insert(now))
                >= Duration::from_millis(150)
            {
                self.base = 0;
                self.empty_since = None;
            }
        } else {
            self.base = best;
            self.empty_since = None;
        }
        self.current = self.base;
    }
    unsafe fn refresh(
        &mut self,
        shell: &shell::Shell,
        bar: HWND,
        c: Appearance,
        schedule: &mut events::Schedule,
    ) {
        self.config = Some(c);
        let fg = GetForegroundWindow();
        if let Some(i) = overlay(shell, bar, fg, c) {
            self.geometry = events::Geometry::default();
            events::Observed {
                window: 0,
                preview: 0,
                foreground: fg,
                base: 0,
            }
            .remember();
            self.current = i;
            self.preview = 0;
            self.empty_since = None;
            return;
        }
        let mut rect = zeroed::<RECT>();
        GetWindowRect(bar, &mut rect);
        // A foreground island is not always returned by EnumWindows. A click
        // on its media buttons must retain the last underlying window scene.
        if self.keep_flyout(fg, bar, rect.left, GetSystemMetrics(SM_CYSCREEN)) {
            return;
        }
        self.scan(pid(bar), rect.left, GetCurrentProcessId(), schedule);
    }
    unsafe fn keep_flyout(&mut self, fg: HWND, bar: HWND, edge: i32, height: i32) -> bool {
        if self.base == 0 || fg == 0 || pid(fg) != pid(bar) || !visible(fg) || cloaked(fg) {
            return false;
        }
        let mut buf = [0; 128];
        let cls = class(fg, &mut buf);
        if !matches_class(cls, "XamlExplorerHostIslandWindow") {
            return false;
        }
        // A media button can briefly clear the clip of the already identified
        // thumbnail. Never extend that exception to a different XAML host.
        let same_preview = self.preview == fg
            && GetWindowThreadProcessId(fg, null_mut())
                == GetWindowThreadProcessId(bar, null_mut());
        if !same_preview && !shell_bounds(fg).is_some_and(|b| thumbnail(cls, &b, edge, height)) {
            return false;
        }
        events::Observed {
            window: 0,
            preview: fg,
            foreground: fg,
            base: self.base,
        }
        .remember();
        self.select(self.base, fg, Instant::now());
        true
    }
    unsafe fn scan(
        &mut self,
        explorer: u32,
        edge: i32,
        ignore: u32,
        schedule: &mut events::Schedule,
    ) {
        let mut state = Windows {
            explorer,
            edge,
            ignore,
            preview: 0,
            window: 0,
            best: 0,
            others: Vec::new(),
        };
        self.scans = self.scans.wrapping_add(1);
        let ok = EnumWindows(Some(visit), (&mut state as *mut Windows) as LPARAM);
        if ok == 0 && state.best != 2 {
            // Enumeration failure is not evidence that the desktop is empty.
            return;
        }
        let foreground = GetForegroundWindow();
        self.geometry = events::Geometry::capture(state.window, foreground, state.others);
        events::Observed {
            window: state.window,
            preview: state.preview,
            foreground,
            base: state.best,
        }
        .remember();
        let now = Instant::now();
        self.select(state.best, state.preview, now);
        if self.empty_since.is_some() {
            schedule.confirm(now);
        }
    }
}
unsafe fn supported(bar: HWND) -> bool {
    let mut r = zeroed::<RECT>();
    GetSystemMetrics(SM_CMONITORS) == 1
        && bar != 0
        && GetWindowRect(bar, &mut r) != 0
        && r.bottom - r.top >= 600
        && r.bottom - r.top > r.right - r.left
        && (r.right - GetSystemMetrics(SM_CXSCREEN)).abs() <= 2
}
struct Session {
    bar: HWND,
    link: HWND,
    owner: u32,
    watch: events::Watch,
    scene: Scene,
    control: Window,
    _class: WindowClass,
    last: u8,
    confirmed: Instant,
}
impl Session {
    unsafe fn open(bar: HWND, rx: &Receiver<()>) -> Result<Self, Status> {
        let owner = crate::xaml::shell(bar).ok_or(Status::Failed)?;
        let thread = GetWindowThreadProcessId(bar, null_mut());
        let link = crate::xaml::connect(bar, owner, LINK, REVISION, |wait| stopped(rx, wait))
            .map_err(|_| Status::Failed)?;
        if !compatible(GetPropW(link, REVISION.as_ptr())) {
            return Err(Status::Incompatible);
        }
        if link == 0
            || pid(link) != owner
            || GetWindowThreadProcessId(link, null_mut()) != thread
            || crate::xaml::shell(bar) != Some(owner)
            || FindWindowExW(HWND_MESSAGE, 0, CONTROL.as_ptr(), null()) != 0
        {
            return Err(Status::Failed);
        }
        let mut wc: WNDCLASSW = zeroed();
        wc.hInstance = GetModuleHandleW(null());
        wc.lpszClassName = CONTROL.as_ptr();
        wc.lpfnWndProc = Some(events::control_proc);
        let class = WindowClass::register(&wc).map_err(|_| Status::Failed)?;
        let control = Window::from_raw(CreateWindowExW(
            0,
            CONTROL.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            0,
            wc.hInstance,
            null(),
        ));
        if control.raw() == 0
            || FindWindowExW(HWND_MESSAGE, 0, CONTROL.as_ptr(), null()) != control.raw()
        {
            return Err(Status::Failed);
        }
        Ok(Self {
            bar,
            link,
            owner,
            watch: events::Watch::new(control.raw()),
            scene: Scene::default(),
            control,
            _class: class,
            last: 0,
            confirmed: Instant::now(),
        })
    }
    unsafe fn update(
        &mut self,
        shell: &shell::Shell,
        c: Appearance,
        schedule: &mut events::Schedule,
    ) -> Status {
        let now = Instant::now();
        let preview = self.scene.preview;
        let observed = schedule.refresh(now)
            || self.scene.config != Some(c)
            || (preview != 0 && (!visible(preview) || cloaked(preview)));
        if observed {
            self.scene.refresh(shell, self.bar, c, schedule);
            schedule.observed(now, &self.scene.geometry, c, self.watch.needs_fallback(c));
            // Local diagnostics: counters only, no window identities or contents.
            SetPropW(
                self.control.raw(),
                windows_sys::w!("Glass.Scans"),
                self.scene.scans as isize,
            );
            SetPropW(
                self.control.raw(),
                windows_sys::w!("Glass.Scene"),
                self.scene.current as isize + 1,
            );
            SetPropW(
                self.control.raw(),
                windows_sys::w!("Glass.Preview"),
                (self.scene.preview != 0) as isize,
            );
        }
        let i = self.scene.current;
        self.apply(i, c.modes[i], observed)
    }
    unsafe fn apply(&mut self, i: usize, mode: u8, observed: bool) -> Status {
        if !(1..=5).contains(&mode)
            || pid(self.link) != self.owner
            || pid(self.bar) != self.owner
            || pid(GetShellWindow()) != self.owner
            || GetWindowThreadProcessId(self.bar, null_mut())
                != GetWindowThreadProcessId(self.link, null_mut())
            || !compatible(GetPropW(self.link, REVISION.as_ptr()))
        {
            return Status::Failed;
        }
        self.exchange(i, mode, observed, TRANSLUCENT_TB)
    }
    unsafe fn exchange(&mut self, i: usize, mode: u8, observed: bool, marker: &str) -> Status {
        let h = self.control.raw();
        // The installed Glass component restores the original brush and kills
        // its timer on a withdrawn request. Keep watching window events here,
        // without keeping a live lease for a scene with no custom paint.
        if mode == ORIGINAL {
            if self.last != ORIGINAL {
                RemovePropW(h, MODE.as_ptr());
                RemovePropW(h, BEAT.as_ptr());
                if PostMessageW(self.link, START, 0, 0) == 0 {
                    return Status::Failed;
                }
                self.last = ORIGINAL;
                self.confirmed = Instant::now();
            }
            return match GetPropW(self.link, APPLIED.as_ptr()) {
                0 => {
                    self.confirmed = Instant::now();
                    Status::Active(i)
                }
                -2 => Status::Failed,
                _ if self.confirmed.elapsed() > Duration::from_secs(8) => Status::Failed,
                _ => Status::Connecting,
            };
        }
        let now = GetTickCount();
        let age = now.wrapping_sub(GetPropW(self.link, PING.as_ptr()) as u32);
        let repaint = self.last != mode || age >= LEASE;
        // Reuse scene decisions (including the existing quiet resync) or a
        // fresh paint. A routine lease renewal needs no conflict lookup.
        if (observed || repaint) && mutex_present(marker) {
            return Status::Conflict;
        }
        if SetPropW(h, BEAT.as_ptr(), now as isize) == 0 {
            return Status::Failed;
        }
        if repaint {
            if SetPropW(h, MODE.as_ptr(), mode as isize) == 0
                || PostMessageW(self.link, START, 0, 0) == 0
            {
                return Status::Failed;
            }
            if self.last == ORIGINAL {
                self.confirmed = Instant::now();
            }
            self.last = mode;
        }
        let reply = GetPropW(self.link, APPLIED.as_ptr());
        if age < LEASE && reply == mode as isize {
            self.confirmed = Instant::now();
            Status::Active(i)
        } else if (age < LEASE && reply == -2) || self.confirmed.elapsed() > Duration::from_secs(8)
        {
            Status::Failed
        } else {
            Status::Connecting
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            RemovePropW(self.control.raw(), MODE.as_ptr());
            RemovePropW(self.control.raw(), BEAT.as_ptr());
            if pid(self.link) == self.owner {
                PostMessageW(self.link, START, 0, 0);
            }
        }
    }
}

// Independent STA: shell COM and XAML discovery must never block sampling or the readout.
struct State {
    config: Appearance,
    status: Status,
}
type Shared = Arc<Mutex<State>>;
fn stopped(rx: &Receiver<()>, wait: Duration) -> bool {
    !matches!(rx.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Timeout))
}
struct Worker {
    data: Shared,
    wake: Wake,
    stop: Option<Sender<()>>,
    handle: std::thread::JoinHandle<()>,
}
#[derive(Default)]
pub struct Controller {
    worker: Option<Worker>,
}
impl Drop for Controller {
    fn drop(&mut self) {
        if let Some(mut worker) = self.worker.take() {
            worker.stop.take();
            worker.wake.signal();
            // Give Session::drop time to restore the shell, but an unresponsive
            // external COM server must not prevent normal process shutdown.
            let until = Instant::now() + Duration::from_millis(600);
            while !worker.handle.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            if worker.handle.is_finished() {
                let _ = worker.handle.join();
            }
        }
    }
}
impl Controller {
    pub fn update(&mut self, c: Appearance) -> Status {
        if let Some(worker) = self.worker.as_mut() {
            if !c.enabled {
                worker.stop.take();
                worker.wake.signal();
            }
            if worker.handle.is_finished() {
                if let Some(done) = self.worker.take() {
                    let _ = done.handle.join();
                }
            } else if worker.stop.is_none() {
                return if c.enabled {
                    Status::Connecting
                } else {
                    Status::Off
                };
            }
        }
        if !c.enabled {
            return Status::Off;
        }
        if !crate::xaml::ENABLED || space_platform::noninteractive_station() {
            return Status::Unsupported;
        }
        if self.worker.is_none() {
            let state = Arc::new(Mutex::new(State {
                config: c,
                status: Status::Connecting,
            }));
            let data = state.clone();
            let (stop, rx) = mpsc::channel();
            let Ok(wake) = Wake::new() else {
                return Status::Failed;
            };
            let worker_wake = wake.clone();
            let Ok(handle) = std::thread::Builder::new()
                .name("SpaceMonitor-appearance".into())
                .spawn(move || unsafe { drive(data, rx, worker_wake) })
            else {
                return Status::Failed;
            };
            self.worker = Some(Worker {
                data: state,
                wake,
                stop: Some(stop),
                handle,
            });
        }
        let Some(Worker {
            data: state, wake, ..
        }) = &self.worker
        else {
            return Status::Failed;
        };
        let Ok(mut data) = state.lock() else {
            return Status::Failed;
        };
        let changed = data.config != c;
        data.config = c;
        let status = data.status;
        drop(data);
        if changed {
            wake.signal();
        }
        status
    }
}
unsafe fn drive(data: Shared, rx: std::sync::mpsc::Receiver<()>, wake: Wake) {
    let mut shell = None;
    let mut identity = (0, 0, 0);
    let mut failed = Status::Failed;
    let mut session: Option<Session> = None;
    let mut next = Instant::now();
    let mut schedule = events::Schedule::default();
    loop {
        if rx.try_recv() != Err(std::sync::mpsc::TryRecvError::Empty) {
            break;
        }
        let started = Instant::now();
        let bar = FindWindowW(windows_sys::w!("Shell_TrayWnd"), null());
        let key = (bar, pid(bar), GetWindowThreadProcessId(bar, null_mut()));
        if identity != key {
            identity = key;
            session = None;
            shell = None;
            schedule = events::Schedule::default();
            next = Instant::now();
            failed = Status::Failed;
        }
        let attach = session.is_none() && Instant::now() >= next;
        let status = if mutex_present("Local\\SpaceTome.TaskbarGlass.Trial") {
            Status::Conflict
        } else if !supported(bar) {
            Status::Unsupported
        } else if attach && mutex_present(TRANSLUCENT_TB) {
            Status::Conflict
        } else {
            if attach {
                // The STA must exist before diagnostics initialization.
                shell.get_or_insert_with(|| shell::Shell::new());
                match Session::open(bar, &rx) {
                    Ok(s) => session = Some(s),
                    Err(reason) => failed = reason,
                }
                next = Instant::now() + Duration::from_secs(30);
                if rx.try_recv() != Err(std::sync::mpsc::TryRecvError::Empty) {
                    break;
                }
            }
            if let Some(s) = session.as_mut().filter(|s| s.bar == bar) {
                let c = match data.lock() {
                    Ok(v) => v.config,
                    Err(_) => break,
                };
                let shell = shell.get_or_insert_with(|| shell::Shell::new());
                s.update(shell, c, &mut schedule)
            } else {
                failed
            }
        };
        if !matches!(status, Status::Active(_) | Status::Connecting) {
            schedule = events::Schedule::default();
            if session.take().is_some() {
                failed = Status::Failed;
                shell = None;
                next = Instant::now() + Duration::from_secs(2);
            }
        }
        if let Ok(mut v) = data.lock() {
            v.status = status;
        }
        let until = match &session {
            Some(s) if s.last == ORIGINAL && matches!(status, Status::Active(_)) => {
                let mut due = started + RECHECK;
                if s.scene.preview != 0 {
                    due = due.min(started + RENEW);
                }
                due
            }
            Some(_) => started + RENEW,
            None if status == Status::Conflict => started + RECHECK,
            None if next > started => next.min(started + Duration::from_secs(3)),
            None => started + Duration::from_secs(3),
        };
        let view = session.as_ref().map(|s| &s.scene.geometry);
        if !schedule.wait(&rx, &wake, until, view) {
            break;
        }
    }
}
#[test]
fn filter_tools_and_owned_windows() {
    let app = |s: &str, ex, owned| app(&s.encode_utf16().collect::<Vec<_>>(), ex, owned);
    assert!(app("Notepad", 0, false));
    for name in ["WorkerW", "SpaceMonitor.Readings", "Shell_TrayWnd"] {
        assert!(!app(name, 0, false));
    }
    assert!(!app("Other", WS_EX_TOOLWINDOW, false));
    assert!(!app("Other", 0, true));
}

#[test]
fn closing_interrupts_link_wait_and_rejects_old_revision() {
    let (tx, rx) = mpsc::channel();
    assert!(!stopped(&rx, Duration::ZERO));
    drop(tx);
    assert!(stopped(&rx, Duration::from_secs(7)));
    assert!(!compatible(0));
    assert!(!compatible(revision() ^ 1));
    assert_eq!(compatible(revision()), revision() != 0);
}
