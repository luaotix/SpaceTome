//! Shared activation for interactive tools. One foreground request per reveal,
//! no polling, synthetic input, attached input queues or permanent topmost flag.
mod request;
use request::CURRENT;
pub(crate) use request::{
    current_target, forward, ready, routed, scoped, Posted, Request, RequestSlot, Stamp,
};
use space_platform::activation::{self as native, Focus, Outcome};
pub(crate) use space_platform::activation::{Intent, Transition};
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{Input::KeyboardAndMouse::GetFocus, WindowsAndMessaging::*},
};

pub(crate) const CHECK: u32 = WM_APP + 323;
pub(crate) const CAPACITY: usize = 32;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum View {
    Panel,
    Clip,
    Mixer,
    Network,
    Guide,
    Color,
    Picker,
    Notes,
    Layout,
    Browser,
    Shortcut,
}
impl View {
    fn name(self) -> &'static str {
        match self {
            Self::Panel => "主面板",
            Self::Clip => "剪藏",
            Self::Mixer => "混音",
            Self::Network => "应用网络",
            Self::Guide => "操作表",
            Self::Color => "调色",
            Self::Picker => "屏幕取色",
            Self::Notes => "便笺",
            Self::Layout => "窗序",
            Self::Browser => "迹录",
            Self::Shortcut => "组合键",
        }
    }

    pub fn command(id: u16) -> Option<Self> {
        use crate::{commands, frame, view};
        match id {
            0 | view::panel::OPEN | view::SYS_SETTINGS | view::SYS_ALERTS | view::APPEARANCE => {
                Some(Self::Panel)
            }
            view::TOGGLE_NETWORK => Some(Self::Network),
            view::MONITOR | view::APP_HISTORY | view::KEY_VIEW => Some(Self::Browser),
            commands::CLIP
            | commands::CLIP_EMOJI
            | commands::CLIP_SYMBOLS
            | commands::CLIP_KAOMOJI => Some(Self::Clip),
            commands::COLOR_STUDIO => Some(Self::Color),
            frame::TOOLS_HELP => Some(Self::Guide),
            _ => commands::tool(id).and_then(Self::tool),
        }
    }

    pub fn tool(tool: space_core::engine::Tool) -> Option<Self> {
        use space_core::engine::Tool;
        Some(match tool {
            Tool::Help => Self::Guide,
            Tool::Snippets => Self::Clip,
            Tool::Mixer => Self::Mixer,
            Tool::Monitor | Tool::Settings => Self::Panel,
            Tool::AppNetwork => Self::Network,
            Tool::PickColor => Self::Picker,
            Tool::Jilu => Self::Browser,
            Tool::SpaceLayout => Self::Layout,
            Tool::SpaceNotes => Self::Notes,
            Tool::ToggleWordMode | Tool::ToggleThirdCandidate | Tool::PageUp | Tool::PageDown => {
                return None
            }
        })
    }
}
pub(crate) use View::{Clip as CLIP, Panel as PANEL};
const RETRY_WINDOW: Duration = Duration::from_millis(400);

#[derive(Clone, Copy)]
pub(crate) struct Trace(pub u32);
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    id: u32,
    pub name: &'static str,
    start: Instant,
    pub wait: Option<u32>,
    recheck: bool,
    pub total: u32,
    pub result: &'static str,
    pub close: &'static str,
}
impl Entry {
    pub fn age(&self) -> String {
        let seconds = self.start.elapsed().as_secs();
        match seconds {
            0..=59 => format!("{seconds} 秒前"),
            60..=3599 => format!("{} 分前", seconds / 60),
            _ => format!("{} 小时前", seconds / 3600),
        }
    }
}
static NEXT: AtomicU32 = AtomicU32::new(1);
static HISTORY: Mutex<[Option<Entry>; CAPACITY]> = Mutex::new([None; CAPACITY]);

// Hook callbacks may drop a diagnostic if the reader is busy. They never wait
// on the UI, allocate strings or retain a key, HWND, title or application name.
impl Trace {
    pub fn start(view: View) -> Self {
        // Zero identifies legacy, unticketed deliveries in the window protocol.
        let id = loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            if n != 0 {
                break n;
            }
        };
        if let Ok(mut history) = HISTORY.try_lock() {
            history[id as usize % CAPACITY] = Some(Entry {
                id,
                name: view.name(),
                start: Instant::now(),
                wait: None,
                recheck: false,
                total: 0,
                result: "等待界面响应",
                close: "—",
            });
        }
        Self(id)
    }
    pub fn mark(self, result: &'static str) {
        if let Ok(mut history) = HISTORY.try_lock() {
            if let Some(e) = history[self.0 as usize % CAPACITY]
                .as_mut()
                .filter(|e| e.id == self.0)
            {
                e.total = e.start.elapsed().as_millis().min(u32::MAX as u128) as u32;
                if result == "已送达" && e.wait.is_none() {
                    e.wait = Some(e.total);
                }
                if result == "待核对应用" {
                    e.recheck = true;
                }
                match result {
                    "系统热键" => e.name = "剪藏·键",
                    "备用唤出" => e.name = "剪藏·备",
                    _ => {}
                }
                e.result = match (result, e.recheck) {
                    ("已置前并聚焦", true) => "核对应用后已置前",
                    _ => result,
                };
            }
        }
    }
    // Keep the original activation outcome and latency even after dismissal.
    pub fn close(self, reason: &'static str) {
        if let Ok(mut history) = HISTORY.try_lock() {
            if let Some(e) = history[self.0 as usize % CAPACITY]
                .as_mut()
                .filter(|e| e.id == self.0)
            {
                e.close = reason;
            }
        }
    }
    pub fn identify(self, view: View) {
        if let Ok(mut history) = HISTORY.try_lock() {
            if let Some(e) = history[self.0 as usize % CAPACITY]
                .as_mut()
                .filter(|e| e.id == self.0)
            {
                if e.name == View::Shortcut.name() {
                    e.name = view.name();
                }
            }
        }
    }
}

/// Only an in-flight handoff holds a process identity. A reply can complete
/// its own trace once; it never triggers a launch, focus change or toggle.
#[derive(Clone, Copy)]
struct Peer {
    trace: Trace,
    pid: u32,
    sent: Instant,
}
thread_local! {
    static PEERS: Cell<[Option<Peer>; 2]> = const { Cell::new([None; 2]) };
}
pub(crate) fn take_trace(view: View) -> Trace {
    let trace = CURRENT
        .take()
        .map_or_else(|| Trace::start(view), |r| r.trace);
    trace.identify(view);
    trace
}

pub(crate) fn sent(view: View, trace: Trace, pid: u32, granted: bool) {
    let mut peers = PEERS.get();
    let i = usize::from(view == View::Layout);
    if let Some(old) = peers[i].replace(Peer {
        trace,
        pid,
        sent: Instant::now(),
    }) {
        old.trace.mark("已被新请求替代");
    }
    PEERS.set(peers);
    trace.mark(if granted {
        "已发送·待窗口确认"
    } else {
        "未获授权·待窗口确认"
    });
}

const PEER_TIMEOUT: Duration = Duration::from_secs(6);
pub(crate) fn peer_result(reply: usize, h: HWND) {
    let Some((ticket, outcome)) = Outcome::decode(reply) else {
        return;
    };
    let mut peers = PEERS.get();
    let Some(slot) = peers
        .iter_mut()
        .find(|s| s.is_some_and(|p| p.trace.0 == ticket))
    else {
        return;
    };
    let Some(peer) = *slot else { return };
    let mut pid = 0;
    if h == 0 || unsafe { GetWindowThreadProcessId(h, &mut pid) } == 0 || pid != peer.pid {
        return;
    }
    *slot = None;
    PEERS.set(peers);
    if peer.sent.elapsed() > PEER_TIMEOUT {
        peer.trace.mark("未收到窗口确认");
        return;
    }
    if space_storage::isolated_station() {
        // The synthetic station can verify a real round trip without
        // inspecting any process memory or keeping a production property.
        unsafe {
            SetPropW(
                h,
                crate::native::wide("SpaceTome.Test.RevealReply").as_ptr(),
                reply as isize,
            );
        }
    }
    peer.trace.mark(match outcome {
        Outcome::Focused if native::foreground() == h => "已置前并聚焦",
        Outcome::Focused => "聚焦后前台变化",
        Outcome::Foreground => "已置前·自管焦点",
        Outcome::Hidden => "窗口未显示",
        Outcome::Background => "已显示·未取得前台",
        Outcome::Unfocused => "输入焦点未就绪",
        Outcome::Closing => "已请求收起",
        Outcome::Superseded => "前台变化或请求过期",
        Outcome::Busy => "窗口正在处理操作",
    });
}

pub(crate) fn recent() -> Vec<Entry> {
    let mut peers = PEERS.get();
    for slot in &mut peers {
        if let Some(p) = slot.filter(|p| p.sent.elapsed() > PEER_TIMEOUT) {
            p.trace.mark("未收到窗口确认");
            *slot = None;
        }
    }
    PEERS.set(peers);
    let Ok(history) = HISTORY.lock() else {
        return Vec::new();
    };
    let snapshot = *history;
    drop(history);
    let mut entries: Vec<_> = snapshot.into_iter().flatten().collect();
    entries.sort_unstable_by_key(|e| std::cmp::Reverse(e.start));
    entries
}

#[derive(Clone, Copy)]
struct Check {
    trace: Trace,
    window: HWND,
    previous: HWND,
    focus: Focus,
    focused: bool,
    shown: Instant,
    acquired: bool,
    was_front: bool,
    down: usize,
    // Only a failed recovery can own a one-shot verification timer.
    settling: bool,
}

thread_local! {
    static PENDING: Cell<Option<Check>> = const { Cell::new(None) };
    // Only the guide and the two standalone popups lack their own navigation
    // target. Never put a return address in history or keep one while hidden.
    static RETURNS: std::cell::RefCell<Vec<(HWND, native::ReturnTo)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn intent() -> Intent {
    CURRENT.get().map_or(Intent::Open, |r| r.intent)
}

/// Resolve only on the owner thread and before resetting the page or editor.
/// A recall keeps the live view. Each owner still controls how it closes.
pub(crate) fn transition(h: HWND, same: bool, protected: bool) -> Transition {
    if !ready() {
        return Transition::Busy;
    }
    let next = intent().resolve(
        h,
        same,
        protected,
        cfg!(test) || space_storage::isolated_station(),
    );
    match next {
        Transition::Dismiss => finish("再次按键收起"),
        Transition::Busy => finish("当前操作占用"),
        Transition::Open | Transition::Recall => {}
    }
    next
}

pub(crate) fn finish(reason: &'static str) {
    if let Some(request) = CURRENT.take() {
        request.trace.mark(reason);
    }
}
pub(crate) fn dismiss(h: HWND) {
    let previous = RETURNS.with_borrow(|views| views.iter().find(|v| v.0 == h).map(|v| v.1));
    previous.unwrap_or_default().dismiss(h);
}

pub(crate) fn cancel(h: HWND) {
    RETURNS.with_borrow_mut(|views| views.retain(|v| v.0 != h));
    crate::popup::hidden(h, "主动收起");
    if let Some(check) = PENDING.get().filter(|c| c.window == h) {
        PENDING.set(None);
        check.disarm();
        check.trace.mark("窗口已收起");
    }
}

fn shown(h: HWND) -> bool {
    native::visible(h)
}

// The caller chooses an exact control before presenting a window. Never
// learn the destination from the result of a possibly failed SetFocus.
pub(crate) fn show(h: HWND, view: View, fixed: bool, focus: Focus) -> bool {
    if !ready() {
        return false;
    }
    let request = CURRENT
        .take()
        .unwrap_or_else(|| Request::new(view, native::foreground()));
    let trace = request.trace;
    trace.identify(view);
    if let Some(old) = PENDING.take() {
        old.disarm();
        old.trace.mark("已被新请求替代");
    }
    let started = Instant::now();
    let down = request.origin.down;
    if matches!(view, View::Guide | View::Mixer | View::Network) && native::foreground() != h {
        let back = native::ReturnTo::capture(h);
        RETURNS.with_borrow_mut(|views| {
            views.retain(|v| v.0 != h);
            views.push((h, back));
        });
    }
    crate::popup::shown(h, view, trace, fixed);
    let attempt = native::present(
        h,
        focus,
        cfg!(test) || space_storage::isolated_station(),
        || {
            down == crate::popup::down_sequence()
                && (request.origin.current() || native::foreground() == h)
        },
    );
    if attempt.outcome == Outcome::Hidden {
        RETURNS.with_borrow_mut(|views| views.retain(|v| v.0 != h));
        crate::popup::hidden(h, "显示失败");
        trace.mark("窗口未显示");
        return false;
    }
    if PENDING.get().is_some() {
        trace.mark("已被新请求替代");
        return true;
    }
    trace.mark(if attempt.accepted {
        "等待焦点确认"
    } else {
        "首次置前未成功"
    });
    PENDING.set(Some(Check {
        trace,
        window: h,
        previous: attempt.previous,
        focus,
        focused: attempt.outcome == Outcome::Focused,
        shown: started,
        acquired: attempt.accepted,
        was_front: attempt.was_front,
        down,
        settling: false,
    }));
    if unsafe { PostMessageW(h, CHECK, trace.0 as usize, 0) } == 0 {
        PENDING.set(None);
        trace.mark("确认投递失败");
    }
    true
}

pub(crate) fn message(h: HWND, msg: u32, w: usize) -> bool {
    match msg {
        CHECK => {
            confirm(h, w);
            true
        }
        WM_TIMER => settled(h, w),
        WM_SHOWWINDOW if w == 0 => {
            cancel(h);
            false
        }
        WM_DESTROY => {
            cancel(h);
            false
        }
        _ => false,
    }
}

fn may_retry(previous: HWND, current: HWND, elapsed: Duration) -> bool {
    elapsed <= RETRY_WINDOW && current != 0 && current == previous
}

impl Check {
    fn timer(self) -> usize {
        0x4000_0000 | (self.trace.0 as usize & 0x3fff_ffff)
    }
    fn disarm(self) {
        if self.settling {
            unsafe {
                KillTimer(self.window, self.timer());
            }
        }
    }
}

// HWND_TOP alone is still subject to foreground restrictions. Change bands
// only for this failed reveal. Never demote a window already marked topmost.
fn raise_once(h: HWND) -> bool {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
    unsafe {
        let topmost = || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        if topmost() {
            return true;
        }
        if SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, flags) == 0 {
            return false;
        }
        // Always restore the ordinary band without activating on the way back.
        SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
        if topmost() {
            SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
        }
        !topmost()
    }
}

// Sample only the window centre. This is a hit-test, not a screenshot or
// an assertion that the entire window is unobstructed.
fn covered(h: HWND) -> bool {
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut rect) == 0 {
            return false;
        }
        let other = WindowFromPoint(POINT {
            x: rect.left + (rect.right - rect.left) / 2,
            y: rect.top + (rect.bottom - rect.top) / 2,
        });
        other != 0 && GetAncestor(other, GA_ROOT) != h && GetAncestor(other, GA_ROOTOWNER) != h
    }
}

fn focused(c: Check, success: &'static str) {
    let h = c.window;
    // A real click, a deliberate keyboard focus change or a different foreground
    // always wins. Only complete a focus transfer that never succeeded.
    let actual = unsafe { GetFocus() };
    if !c.settling
        && !c.focused
        && c.down == crate::popup::down_sequence()
        && c.shown.elapsed() <= RETRY_WINDOW
        && (actual == 0 || actual == h)
    {
        c.focus.apply(h, false);
    }
    c.trace.mark(match c.focus.observe(h) {
        Outcome::Hidden | Outcome::Closing => "窗口已收起",
        Outcome::Busy => "窗口正在处理操作",
        Outcome::Superseded => "前台已变化",
        Outcome::Background => "前台已变化",
        Outcome::Unfocused if c.focused => "输入焦点已变化",
        Outcome::Unfocused => "输入焦点未就绪",
        Outcome::Foreground => "已置前·自管焦点",
        Outcome::Focused if covered(h) => "已聚焦·中心被遮挡",
        Outcome::Focused => success,
    });
}

// A queued acknowledgement is not proof of foreground ownership. After a
// failed attempt allow Windows one turn to finish. Never raise on a timer.
pub(crate) fn settled(h: HWND, timer: usize) -> bool {
    if timer & 0x4000_0000 == 0 {
        return false;
    }
    let Some(c) = PENDING
        .get()
        .filter(|c| c.window == h && c.settling && c.timer() == timer)
    else {
        return false;
    };
    PENDING.set(None);
    c.disarm();
    let fg = unsafe { GetForegroundWindow() };
    if !shown(h) || unsafe { IsIconic(h) != 0 } {
        c.trace.mark("窗口已收起");
    } else if fg == h {
        focused(c, "延后取得前台");
    } else if fg == 0 {
        c.trace.mark("无前台窗口");
    } else if fg != c.previous {
        c.trace.mark("前台已变化");
    } else {
        c.trace.mark(match (c.acquired, covered(h)) {
            (false, true) => "置前被拒·中心被遮挡",
            (false, false) => "置前被拒·未聚焦",
            (_, true) => "未取得前台·中心被遮挡",
            (_, false) => "未取得前台·未聚焦",
        });
    }
    true
}

pub(crate) fn confirm(h: HWND, token: usize) {
    let Some(mut c) = PENDING
        .get()
        .filter(|v| v.window == h && v.trace.0 as usize == token && !v.settling)
    else {
        return;
    };
    PENDING.set(None);
    unsafe {
        if !shown(h) || IsIconic(h) != 0 {
            c.trace.mark("窗口已收起");
            return;
        }
        let fg = GetForegroundWindow();
        if fg == h {
            focused(
                c,
                if c.acquired {
                    "已置前并聚焦"
                } else {
                    "延后取得前台"
                },
            );
            return;
        }
        let elapsed = c.shown.elapsed();
        if c.was_front || !may_retry(c.previous, fg, elapsed) {
            c.trace.mark(if fg == 0 {
                "无前台窗口"
            } else if elapsed > RETRY_WINDOW {
                "超过置前时限"
            } else {
                "前台已变化"
            });
            return;
        }
        // A click already queued for this reveal wins over any Z-order work.
        if c.down != crate::popup::down_sequence() {
            c.trace.mark("用户已点击");
            return;
        }
        let raised = !covered(h)
            || (GetForegroundWindow() == fg
                && c.down == crate::popup::down_sequence()
                && raise_once(h));
        if !shown(h) || IsIconic(h) != 0 || PENDING.get().is_some() {
            c.trace.mark("窗口已收起或替换");
            return;
        }
        let current = GetForegroundWindow();
        if current != h && current != fg {
            c.trace.mark("前台已变化");
            return;
        }
        if !raised && GetForegroundWindow() != h {
            c.trace.mark("窗口层级调整失败");
            return;
        }
        if GetForegroundWindow() == h {
            focused(c, "补偿后已置前");
            return;
        }
        c.settling = true;
        c.trace.mark("等待系统切换");
        PENDING.set(Some(c));
        if SetTimer(h, c.timer(), 50, None) == 0 {
            settled(h, c.timer());
        }
    }
}

#[cfg(test)]
pub(crate) fn exercise_recovery(h: HWND) {
    // A private desktop has no system foreground. Exercise the same band
    // changes directly and check both normal and already-topmost windows.
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let top = || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        assert!(!top() && shown(h));
        assert!(raise_once(h));
        assert!(!top() && shown(h));
        assert_ne!(SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, flags), 0);
        assert!(top() && raise_once(h) && top());
        assert_ne!(SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, flags), 0);
        assert!(!top());
        let mut c = PENDING.get().unwrap();
        assert_eq!(c.window, h);
        c.settling = true;
        PENDING.set(Some(c));
        assert_ne!(SetTimer(h, c.timer(), 50, None), 0);
        assert!(!settled(h, c.timer() + 1));
        cancel(h);
        assert!(!settled(h, c.timer()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_only_for_unchanged_foreground_and_fresh_request() {
        assert!(may_retry(42, 42, Duration::ZERO));
        assert!(!may_retry(42, 43, Duration::ZERO));
        assert!(!may_retry(0, 0, Duration::ZERO));
        assert!(!may_retry(42, 42, Duration::from_secs(1)));
    }
    #[test]
    fn dismissed_or_superseded_recovery_does_not_run() {
        assert!(!settled(0, 15));
        assert!(!settled(0, 0x4000_1234));
    }
    #[test]
    fn bounded_trace_ignores_late_results() {
        let stale = Trace::start(PANEL);
        for _ in 0..CAPACITY {
            Trace::start(CLIP);
        }
        stale.mark("stale");
        let e = recent();
        assert!(e.len() <= CAPACITY && e.iter().all(|v| v.result != "stale"));
    }
}
