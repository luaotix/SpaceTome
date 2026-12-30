//! Read-only, on-demand popup. No database reads or process scans on the UI
//! thread. The existing monitor pipe authenticates the sibling executables.
use super::*;
use space_monitor_core::{
    apps::{Network, Row, Status},
    config::{Action, Link, Reply},
};
use space_platform::window::FileIcon;
use space_sound::worker::assets::Cache;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
mod history;
mod paint;
mod pins;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) unsafe fn exercise(render: impl Fn(HWND, &str)) {
    tests::exercise(render)
}

const WIDTH: i32 = W;
const READY: u32 = WM_APP + 310;
const HEIGHT: i32 = H;
const CAP: usize = 8;
const TOP: i32 = 245;
const STEP: i32 = 34;
const TRAFFIC_STEP: i32 = 29;
const SUMMARY_HEIGHT: i32 = 32;
const SUMMARY_GAP: i32 = 3;
const EDGE: [i32; 4] = [22, 168, 269, 374];
const TABS: [&str; 3] = ["实时网速", "应用流量", "代理转发"];
const CLOSE: Box2 = Box2(351, 6, 34, 32);
const HISTORY: Box2 = Box2(14, 529, 126, 32);
const PREV: Box2 = Box2(272, 529, 32, 32);
const NEXT: Box2 = Box2(350, 529, 32, 32);
const PIN: Box2 = Box2(303, 6, 34, 32);
const OPTIONS: Box2 = Box2(266, 6, 34, 32);
const PERIODS: [&str; 5] = ["今日", "7 日", "一月", "今年", "总计"];
pub(super) const INTERVALS: [u64; 6] = [0, 1000, 2000, 3000, 5000, 10000];
fn period_box(i: usize) -> Box2 {
    Box2(22 + 71 * i as i32, 218, 68, 28)
}
pub(super) fn interval() -> Option<u64> {
    pins::interval(&editor::root())
}
pub(super) fn set_interval(old: u64, ms: u64) -> bool {
    if !pins::set_interval(&editor::root(), old, ms) {
        return false;
    }
    VIEW.with(|cell| {
        if let Some(v) = cell.borrow_mut().as_mut() {
            v.refresh_ms = ms;
            v.next = Instant::now();
            unsafe {
                PostMessageW(HANDLE.with(Cell::get), READY, 0, 0);
            }
        }
    });
    true
}
struct Press {
    hit: Hit,
    id: String,
    pinned: bool,
    y: i32,
    dragged: bool,
}
impl Hit {
    fn slot(self) -> Option<usize> {
        match self {
            Self::App(i) | Self::Unpin(i) => Some(i),
            _ => None,
        }
    }
}
fn tab(i: usize) -> Box2 {
    Box2(19 + 120 * i as i32, 169, 118, 34)
}
fn column(i: usize, y: i32, height: i32) -> Box2 {
    Box2(EDGE[i], y, EDGE[i + 1] - EDGE[i], height)
}
fn metric(tab: usize, col: usize) -> usize {
    if tab == 1 && col > 0 {
        col + 2
    } else {
        col
    }
}

thread_local! {
    static FRAME:buffer::PopupFrame=buffer::PopupFrame::default();
    static HANDLE:Cell<HWND>=const{Cell::new(0)};
    static VIEW:RefCell<Option<View>>=const{RefCell::new(None)};
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Tab(usize),
    Sort(usize),
    Prev,
    Next,
    Close,
    History,
    Pin,
    App(usize),
    Unpin(usize),
    Period(usize),
    Settings,
}
fn hit(x: i32, y: i32, v: &View) -> Option<Hit> {
    let active = v.tab;
    for (area, cmd) in [
        (CLOSE, Hit::Close),
        (OPTIONS, Hit::Settings),
        (HISTORY, Hit::History),
        (PIN, Hit::Pin),
        (PREV, Hit::Prev),
        (NEXT, Hit::Next),
    ] {
        if matches!(cmd, Hit::Prev | Hit::Next) && v.pages() == 1 {
            continue;
        }
        if area.hit(x, y) {
            return Some(cmd);
        }
    }
    if active == 1 {
        if let Some(i) = (0..PERIODS.len()).find(|&i| period_box(i).hit(x, y)) {
            return Some(Hit::Period(i));
        }
    }
    if let Some(i) = (0..3).find(|&i| tab(i).hit(x, y)) {
        return Some(Hit::Tab(i));
    }
    if active == 2
        && y >= TOP
        && y < TOP + STEP * 2 * v.visible().count() as i32
        && (y - TOP) % (STEP * 2) >= STEP
    {
        if let Some(i) = (1..3).find(|&i| x >= EDGE[i] && x < EDGE[i + 1]) {
            return Some(Hit::Sort(i + 2));
        }
    }
    if (20..376).contains(&x) && y >= v.top() {
        let offset = y - v.top();
        let slot = (offset / v.step()) as usize;
        return v.visible().nth(slot).map(|_| {
            if v.is_pinned(slot)
                && (147..169).contains(&x)
                && (v.icon_offset()..v.icon_offset() + 22).contains(&(offset % v.step()))
            {
                Hit::Unpin(slot)
            } else {
                Hit::App(slot)
            }
        });
    }
    (0..3)
        .find(|&i| column(i, v.header_end() - 32, 32).hit(x, y))
        .map(|i| Hit::Sort(metric(active, i)))
}

fn value(row: &Row, col: usize) -> Option<f64> {
    match col {
        1 | 2 => row.speed.map(|s| s[2 - col]),
        3 | 4 => Some(row.totals.bytes[4 - col] as f64),
        _ => None,
    }
}
fn order(rows: &[Row], tab: usize, sort: usize, descending: bool) -> Vec<usize> {
    let mut indices: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let show = match tab {
                0 => !r.totals.relay && r.speed.is_some_and(|s| s[0] > 0. || s[1] > 0.),
                1 => !r.totals.relay,
                _ => r.totals.relay,
            };
            show.then_some(i)
        })
        .collect();
    indices.sort_by(|&a, &b| {
        let (a, b) = (&rows[a], &rows[b]);
        let cmp = if sort == 0 {
            a.totals.name.cmp(&b.totals.name)
        } else {
            match (value(a, sort), value(b, sort)) {
                (Some(u), Some(v)) => u.total_cmp(&v),
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (Some(_), None) => return std::cmp::Ordering::Less,
                _ => std::cmp::Ordering::Equal,
            }
        };
        (if descending { cmp.reverse() } else { cmp })
            .then_with(|| b.totals.bytes[1].cmp(&a.totals.bytes[1]))
            .then_with(|| a.totals.name.cmp(&b.totals.name))
    });
    indices
}

#[derive(Clone, Copy, PartialEq)]
struct Location {
    tab: usize,
    period: usize,
    sort: usize,
    descending: bool,
    page: usize,
}

struct View {
    visits: space_platform::navigation::History<Location>,
    settings_ahead: Option<launcher::NetworkTrail>,
    data: Network,
    link: Option<Link>,
    tab: usize,
    sort: usize,
    descending: bool,
    page: usize,
    order: Vec<usize>,
    chart_x: Option<i32>,
    chart: RefCell<Option<paint::Plot>>,
    hover: Option<Hit>,
    pinned: bool,
    pin_root: std::path::PathBuf,
    app_pins: Vec<pins::App>,
    top_rows: Vec<Row>,
    pressed: Option<Press>,
    refresh_ms: u64,
    sample_ms: u64,
    history: history::History,
    traffic: Option<[i128; 2]>,
    pin_error: Option<&'static str>,
    pending: Option<mpsc::Receiver<Reply>>,
    next: Instant,
    offline: bool,
    icons: HashMap<String, Arc<FileIcon>>,
    cache: Option<Cache>,
    wheel: i32,
}
impl View {
    fn new() -> Self {
        Self {
            visits: Default::default(),
            settings_ahead: None,
            data: Default::default(),
            link: None,
            tab: 0,
            sort: 1,
            descending: true,
            page: 0,
            order: Vec::new(),
            chart_x: None,
            chart: RefCell::new(None),
            hover: None,
            pinned: false,
            pin_root: Default::default(),
            app_pins: Vec::new(),
            top_rows: Vec::new(),
            pressed: None,
            refresh_ms: 0,
            sample_ms: 0,
            history: Default::default(),
            traffic: None,
            pin_error: None,
            pending: None,
            next: Instant::now(),
            offline: false,
            icons: HashMap::new(),
            cache: None,
            wheel: 0,
        }
    }
    fn header_end(&self) -> i32 {
        TOP + if self.tab == 1 { STEP } else { 0 }
    }
    fn top(&self) -> i32 {
        self.header_end()
            + if self.tab == 1 {
                SUMMARY_HEIGHT + SUMMARY_GAP
            } else {
                0
            }
    }
    fn line_height(&self) -> i32 {
        if self.tab == 1 {
            TRAFFIC_STEP
        } else {
            STEP
        }
    }
    fn icon_offset(&self) -> i32 {
        (self.line_height() - 22) / 2
    }
    fn step(&self) -> i32 {
        self.line_height() * if self.tab == 2 { 2 } else { 1 }
    }
    fn is_pinned(&self, slot: usize) -> bool {
        let first = if self.sticky() == 0 {
            self.page * self.capacity()
        } else {
            0
        };
        first + slot < self.top_rows.len()
    }
    fn interval(&self) -> Duration {
        Duration::from_millis(if self.refresh_ms != 0 {
            self.refresh_ms
        } else if self.sample_ms != 0 {
            self.sample_ms
        } else {
            1000
        })
    }
    fn capacity(&self) -> usize {
        if self.tab == 1 {
            CAP - 1
        } else if self.tab == 2 {
            CAP / 2
        } else {
            CAP
        }
    }
    fn total(&self) -> usize {
        self.order.len() + self.top_rows.len()
    }
    // Repeat pinned rows on every page while there is space for other apps.
    // Once pins occupy a full page, paginate the entire ordered list.
    fn sticky(&self) -> usize {
        if self.top_rows.len() < self.capacity() {
            self.top_rows.len()
        } else {
            0
        }
    }
    fn pages(&self) -> usize {
        let n = self.sticky();
        (self.total() - n).div_ceil(self.capacity() - n).max(1)
    }
    fn visible(&self) -> impl Iterator<Item = &Row> {
        let n = self.sticky();
        let rows = self.history.rows(&self.data, self.tab);
        let count = self.capacity() - n;
        self.top_rows.iter().take(n).chain(
            self.top_rows
                .iter()
                .skip(n)
                .chain(self.order.iter().map(|&i| &rows[i]))
                .skip(self.page * count)
                .take(count),
        )
    }
    fn reorder(&mut self) {
        self.history.sync(&self.data, self.tab);
        let rows = self.history.rows(&self.data, self.tab);
        self.order = order(rows, self.tab, self.sort, self.descending);
        // Sum the filtered history once, before pins and page slicing.
        self.traffic = (self.tab == 1
            && (!self.order.is_empty()
                || (self.data.status == Status::Active
                    && self.data.ms > 0
                    && self.history.message(1).is_none())))
        .then(|| {
            self.order.iter().fold([0i128; 2], |[up, down], &i| {
                let [u, d] = rows[i].totals.bytes;
                [up + i128::from(u), down + i128::from(d)]
            })
        });
        self.arrange_pins();
        self.page = self.page.min(self.pages() - 1);
    }
    fn location(&self) -> Location {
        Location {
            tab: self.tab,
            period: self.history.period,
            sort: self.sort,
            descending: self.descending,
            page: self.page,
        }
    }
    fn travel(&mut self, direction: space_platform::navigation::Direction) -> Option<Hit> {
        if self.pressed.is_some() {
            return None;
        }
        let Some(at) = self.visits.travel(direction, self.location()) else {
            return (self.settings_ahead.is_some()
                && direction == space_platform::navigation::Direction::Forward)
                .then_some(Hit::Settings);
        };
        self.tab = at.tab;
        self.history.period = at.period;
        self.sort = at.sort;
        self.descending = at.descending;
        self.page = at.page;
        self.chart_x = None;
        self.hover = None;
        self.wheel = 0;
        self.reorder();
        None
    }
    fn act(&mut self, cmd: Hit) {
        if let Some(press) = &mut self.pressed {
            if !press.pinned || !matches!(cmd, Hit::Prev | Hit::Next) {
                return;
            }
            press.dragged = true;
            if self.sticky() == 0 {
                let last = self.top_rows.len().saturating_sub(1) / self.capacity();
                self.page = if cmd == Hit::Next {
                    (self.page + 1).min(last)
                } else {
                    self.page.saturating_sub(1)
                };
            }
            return;
        }
        let from = self.location();
        match cmd {
            Hit::Period(i) => {
                self.history.period = i;
                self.page = 0;
                self.reorder();
            }
            Hit::Tab(i) => {
                self.tab = i;
                self.sort = metric(i, 1);
                self.descending = true;
                self.page = 0;
                self.reorder();
            }
            Hit::Sort(i) => {
                self.descending = if i == self.sort {
                    !self.descending
                } else {
                    i != 0
                };
                self.sort = i;
                self.page = 0;
                self.reorder();
            }
            Hit::Prev => self.page = self.page.saturating_sub(1),
            Hit::Next => self.page = (self.page + 1).min(self.pages() - 1),
            Hit::Pin => self.pinned = !self.pinned,
            Hit::App(slot) if !self.is_pinned(slot) => self.toggle_app(slot),
            Hit::Unpin(slot) if self.is_pinned(slot) => self.toggle_app(slot),
            _ => (),
        }
        if matches!(cmd, Hit::Tab(_) | Hit::Period(_) | Hit::Prev | Hit::Next)
            && self.location() != from
        {
            self.visits.visit(from);
            self.settings_ahead = None;
        }
    }
    fn delay(&self, now: Instant) -> Duration {
        // While a request is in flight its reply wakes the popup. Never spin
        // on an overdue sample while a drag or a slow connection blocks it.
        let fallback = Duration::from_secs(1);
        if self.pressed.is_some() {
            return fallback;
        }
        let mut delay = if self.pending.is_some() {
            fallback
        } else {
            self.next.saturating_duration_since(now)
        };
        if let Some(wait) = self.history.delay(now) {
            delay = delay.min(wait);
        }
        delay
    }
    fn tick(&mut self) -> bool {
        if self.pressed.is_some() {
            return false;
        }
        let mut dirty = self.history.poll();
        if dirty {
            self.reorder();
        }
        // All three producers share READY. An outstanding network query
        // must not consume the wake for a completed icon or history reply.
        dirty |= self.collect_network();
        if self.pending.is_none() && self.next <= Instant::now() {
            self.next = Instant::now() + self.interval();
            self.pending = Some(editor::query(
                &Action::Network,
                (HANDLE.with(Cell::get), READY),
            ));
        }
        let wanted: Vec<_> = self
            .visible()
            .filter(|r| !self.icons.contains_key(&r.id))
            .filter_map(|r| Some((r.id.clone(), r.pid?)))
            .collect();
        if let Some(cache) = &mut self.cache {
            cache.collect();
            for (id, pid) in wanted {
                if let Some(icon) = cache.process(&id, pid) {
                    self.icons.insert(id, icon);
                    dirty = true;
                }
            }
        }
        dirty
    }
    fn collect_network(&mut self) -> bool {
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(Ok(s)) => s
                    .network
                    .map(|data| (data, s.link, s.settings.millis() as u64)),
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => None,
                Err(mpsc::TryRecvError::Empty) => return false,
            };
            self.pending = None;
            self.offline = result.is_none();
            if let Some((data, link, ms)) = result {
                if self.sample_ms != ms {
                    self.sample_ms = ms;
                    if self.refresh_ms == 0 {
                        self.next = Instant::now() + self.interval();
                    }
                }
                self.data = data;
                self.link = link;
                self.reorder();
            } else {
                self.data.physical = None;
                self.data.trend.clear();
                for row in &mut self.data.rows {
                    row.speed = None;
                }
                self.reorder();
            }
            return true;
        }
        false
    }
}

pub(super) unsafe fn create() -> Result<Popup, String> {
    let (window, h) = popup("SpaceMonitor.Network", "SpaceTome · 应用网络", Some(proc))?;
    HANDLE.with(|v| v.set(h));
    Ok(window)
}
fn pinned() -> bool {
    VIEW.with(|v| v.borrow().as_ref().is_some_and(|s| s.pinned))
}
pub(crate) unsafe fn dismiss() {
    if pinned() {
        return;
    }
    let h = HANDLE.with(Cell::get);
    if h != 0 && GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
        ShowWindow(h, SW_HIDE);
    }
}
pub(crate) unsafe fn toggle(service: Option<&Service>) -> Result<(), String> {
    let h = HANDLE.with(Cell::get);
    if h != 0 && GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
        crate::activation::finish("再次点击收起");
        ShowWindow(h, SW_HIDE);
        return Ok(());
    }
    show_at(true, service)
}
pub(crate) unsafe fn show(service: Option<&Service>) -> Result<(), String> {
    use crate::activation::{self, Transition};
    let h = HANDLE.with(Cell::get);
    if h == 0 {
        return Err("无法显示应用网络".into());
    }
    let next = activation::transition(h, true, GetCapture() == h);
    match next {
        Transition::Dismiss => {
            activation::dismiss(h);
            return Ok(());
        }
        Transition::Busy => return Ok(()),
        _ => {}
    }
    if next == Transition::Recall || pinned() {
        crate::activation::show(
            h,
            crate::activation::View::Network,
            pinned(),
            space_platform::activation::Focus::Control(h),
        );
        return Ok(());
    }
    show_at(false, service)
}
unsafe fn show_at(readout: bool, service: Option<&Service>) -> Result<(), String> {
    let h = HANDLE.with(Cell::get);
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    if h == 0 || !place(h, pt, WIDTH, HEIGHT, HEIGHT, 16) {
        return Err("无法显示应用网络".into());
    }
    if readout {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as _;
        let mut r = zeroed();
        if GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi) != 0
            && GetWindowRect(h, &mut r) != 0
        {
            let margin = (width_scale(h, WIDTH) * 12.).round() as i32;
            let height = r.bottom - r.top;
            let y = (pt.y - height / 2)
                .min(mi.rcWork.bottom - height - margin)
                .max(mi.rcWork.top + margin);
            SetWindowPos(
                h,
                0,
                r.left,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
    let mut v = View::new();
    v.history.service = service.map(Service::sender);
    if !cfg!(test) {
        v.load_pins(editor::root());
        v.cache = Some(Cache::with_wake(Some((h, READY))));
    }
    VIEW.with(|s| s.replace(Some(v)));
    present(h);
    Ok(())
}
// The caller owns the suspended view. Closing settings releases its cache,
// channels and sort state. Only Back restores the exact view and placement.
pub(crate) struct ReturnView {
    view: View,
    rect: RECT,
}
impl ReturnView {
    pub(super) fn take_settings(&mut self) -> Option<launcher::NetworkTrail> {
        self.view.settings_ahead.take()
    }
    pub(super) unsafe fn resume(mut self: Box<Self>, onward: Option<launcher::NetworkTrail>) {
        let h = HANDLE.with(Cell::get);
        if h == 0 || IsWindowVisible(h) != 0 {
            return;
        }
        let r = self.rect;
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as _;
        if GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
            let work = info.rcWork;
            let w = (r.right - r.left).min(work.right - work.left);
            let height = (r.bottom - r.top).min(work.bottom - work.top);
            SetWindowPos(
                h,
                0,
                r.left.clamp(work.left, work.right - w),
                r.top.clamp(work.top, work.bottom - height),
                w,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        if let Some(ms) = interval() {
            self.view.refresh_ms = ms
        }
        self.view.settings_ahead = onward;
        self.view.hover = None;
        self.view.pressed = None;
        self.view.chart_x = None;
        self.view.next = Instant::now();
        VIEW.with(|s| s.replace(Some(self.view)));
        present(h);
    }
}
unsafe fn present(h: HWND) {
    SetWindowTextW(h, wide("SpaceTome · 应用网络").as_ptr());
    if !crate::activation::show(
        h,
        crate::activation::View::Network,
        pinned(),
        space_platform::activation::Focus::Control(h),
    ) {
        if !space_platform::activation::visible(h) {
            VIEW.with(|v| v.take());
        }
        return;
    }
    if !cfg!(test) {
        PostMessageW(h, READY, 0, 0);
        SetTimer(h, TIMER, 1000, None);
    }
    frame::invalidate(h);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if crate::popup::transient(h, msg, wp, lp, || {}) {
        return 0;
    }
    let scale = width_scale(h, WIDTH);
    let mut command = None;
    let mut redraw = false;
    let side = space_platform::navigation::handle(msg, wp, lp, |direction| {
        VIEW.with(|v| {
            if let Some(s) = v.borrow_mut().as_mut() {
                command = s.travel(direction);
                redraw = true;
            }
        });
    });
    match msg {
        _ if side => {}
        WM_ERASEBKGND => return 1,
        WM_DESTROY | WM_SHOWWINDOW if msg == WM_DESTROY || wp == 0 => {
            KillTimer(h, TIMER);
            FRAME.with(|f| f.clear());
            VIEW.with(|v| v.take());
            if msg == WM_DESTROY {
                HANDLE.with(|s| s.set(0));
            }
        }
        WM_CLOSE => command = Some(Hit::Close),
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            return space_storage::fixture::paint(h, space_theme::Module::Network, wp)
        }
        WM_PAINT | WM_PRINTCLIENT => {
            FRAME.with(|frame| {
                frame.draw(
                    h,
                    if msg == WM_PRINTCLIENT { wp as HDC } else { 0 },
                    scale,
                    space_theme::Module::Network,
                    |c| {
                        VIEW.with(|v| {
                            if let Some(state) = v.borrow().as_ref() {
                                paint::draw(c, state)
                            }
                        });
                    },
                )
            });
        }
        READY | WM_TIMER if msg == READY || wp == TIMER => {
            if !cfg!(test) {
                KillTimer(h, TIMER);
                redraw = VIEW.with(|v| {
                    v.borrow_mut().as_mut().is_some_and(|state| {
                        let changed = state.tick();
                        let delay = state.delay(Instant::now()).as_millis() as u32;
                        SetTimer(h, TIMER, delay.max(10), None);
                        changed
                    })
                });
                if redraw {
                    let title = VIEW.with(|v| {
                        v.borrow().as_ref().map(|s| {
                            if s.offline {
                                "SpaceTome · 应用网络 · 等待连接".to_owned()
                            } else if s.tab == 1
                                && s.history.period != 0
                                && s.history.message(s.tab).is_none()
                            {
                                format!(
                                    "SpaceTome · 应用网络 · {} {} 项",
                                    PERIODS[s.history.period],
                                    space_monitor_core::grouped(s.total())
                                )
                            } else {
                                format!(
                                    "SpaceTome · 应用网络 · 今日 {} 项",
                                    space_monitor_core::grouped(s.data.rows.len())
                                )
                            }
                        })
                    });
                    if let Some(title) = title {
                        SetWindowTextW(h, wide(&title).as_ptr());
                    }
                }
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if pin_shortcut(wp as u16) => {
            if lp & (1 << 30) == 0 {
                command = Some(Hit::Pin);
            }
        }
        WM_KEYDOWN => {
            let tab = VIEW.with(|v| v.borrow().as_ref().map_or(0, |s| s.tab));
            command = match wp as u16 {
                VK_ESCAPE if GetCapture() == h => {
                    ReleaseCapture();
                    None
                }
                VK_ESCAPE => Some(Hit::Close),
                VK_TAB | VK_RIGHT => Some(Hit::Tab((tab + 1) % 3)),
                VK_LEFT => Some(Hit::Tab((tab + 2) % 3)),
                VK_NEXT | VK_DOWN => Some(Hit::Next),
                VK_PRIOR | VK_UP => Some(Hit::Prev),
                0x31..=0x33 => Some(Hit::Sort(metric(tab, wp - 0x31))),
                0x34..=0x35 if tab == 2 => Some(Hit::Sort(wp - 0x31)),
                VK_P if lp & (1 << 30) == 0 => Some(Hit::Pin),
                VK_RETURN => Some(Hit::History),
                _ => None,
            };
        }
        WM_MOUSEWHEEL => {
            VIEW.with(|v| {
                if let Some(state) = v.borrow_mut().as_mut() {
                    state.wheel += (wp >> 16) as i16 as i32;
                    while state.wheel.abs() >= 120 {
                        let page = state.page;
                        state.act(if state.wheel < 0 {
                            Hit::Next
                        } else {
                            Hit::Prev
                        });
                        state.wheel -= state.wheel.signum() * 120;
                        redraw |= page != state.page;
                    }
                }
            });
        }
        WM_CANCELMODE | WM_CAPTURECHANGED => {
            VIEW.with(|v| {
                if let Some(s) = v.borrow_mut().as_mut() {
                    redraw = s.pressed.take().is_some();
                }
            });
            if msg == WM_CANCELMODE && GetCapture() == h {
                ReleaseCapture();
            }
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | 0x02a3 => {
            let x = (lp as i16 as f64 / scale).round() as i32;
            let y = ((lp >> 16) as i16 as f64 / scale).round() as i32;
            let over = if msg == 0x02a3 {
                FRAME.with(|f| f.leave());
                None
            } else {
                VIEW.with(|v| v.borrow().as_ref().and_then(|s| hit(x, y, s)))
            };
            if msg == WM_LBUTTONUP {
                command = VIEW.with(|v| {
                    let mut slot = v.borrow_mut();
                    let state = slot.as_mut()?;
                    let pressed = state.pressed.take()?;
                    redraw = true;
                    if pressed.pinned && (pressed.dragged || (y - pressed.y).abs() >= 5) {
                        if let Some(i) = over.and_then(Hit::slot).filter(|&i| state.is_pinned(i)) {
                            state.move_pin(&pressed.id, i);
                        }
                        return None;
                    }
                    let i = pressed.hit.slot()?;
                    (over == Some(pressed.hit)
                        && state.visible().nth(i).is_some_and(|r| r.id == pressed.id))
                    .then_some(pressed.hit)
                });
                if GetCapture() == h {
                    ReleaseCapture();
                }
            } else if msg == WM_LBUTTONDOWN {
                if let Some(i) = over.and_then(Hit::slot) {
                    SetCapture(h);
                    VIEW.with(|v| {
                        if let Some(s) = v.borrow_mut().as_mut() {
                            let pressed = s.visible().nth(i).map(|r| Press {
                                hit: over.unwrap(),
                                id: r.id.clone(),
                                pinned: s.is_pinned(i),
                                y,
                                dragged: false,
                            });
                            s.pressed = pressed;
                        }
                    });
                    return 0;
                }
                command = over;
                if over.is_none() && y < 43 {
                    ReleaseCapture();
                    SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                }
            } else {
                VIEW.with(|v| {
                    if let Some(state) = v.borrow_mut().as_mut() {
                        let chart_x = (msg == WM_MOUSEMOVE && paint::on_chart(x, y)).then_some(x);
                        let selected = |x: Option<i32>| {
                            x.and_then(|p| paint::nearest(&state.data, p)).map(|p| p.0)
                        };
                        redraw =
                            state.hover != over || selected(state.chart_x) != selected(chart_x);
                        if let Some(press) = state.pressed.as_mut() {
                            if press.pinned && !press.dragged && (y - press.y).abs() >= 5 {
                                press.dragged = true;
                                redraw = true;
                            }
                        }
                        state.chart_x = chart_x;
                        state.hover = over;
                    }
                });
                if msg == WM_MOUSEMOVE {
                    if over.is_some() {
                        SetCursor(LoadCursorW(0, IDC_HAND));
                    } else if paint::on_chart(x, y) {
                        SetCursor(LoadCursorW(0, IDC_CROSS));
                    }
                    FRAME.with(|f| f.track(h));
                }
            }
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    if let Some(cmd) = command {
        match cmd {
            Hit::Close => {
                ShowWindow(h, SW_HIDE);
            }
            Hit::Settings => {
                let mut rect = zeroed();
                if GetWindowRect(h, &mut rect) != 0 {
                    if let Some(mut view) = VIEW.with(|slot| slot.take()) {
                        view.visits.branch();
                        if !side {
                            view.settings_ahead = None;
                        }
                        let source = Box::new(ReturnView { view, rect });
                        ShowWindow(h, SW_HIDE);
                        launcher::network_settings(source);
                    }
                }
            }
            Hit::History => {
                dismiss();
                frame::queue(APP_HISTORY);
            }
            _ => {
                VIEW.with(|v| {
                    if let Some(s) = v.borrow_mut().as_mut() {
                        let before = s.pinned;
                        s.act(cmd);
                        if before != s.pinned {
                            crate::popup::pin(h, s.pinned);
                        }
                    }
                });
                redraw = true;
            }
        }
    }
    if matches!(
        msg,
        WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE | WM_MOUSEWHEEL
    ) && !cfg!(test)
        && IsWindowVisible(h) != 0
    {
        PostMessageW(h, READY, 0, 0);
    }
    if redraw {
        frame::invalidate(h);
    }
    isize::from(side)
}
