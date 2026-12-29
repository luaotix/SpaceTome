//! Shared activation for the launcher and clipboard. One foreground request per reveal,
//! no polling, synthetic input, attached input queues or permanent topmost flag.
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
    UI::{
        Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled, SetFocus},
        WindowsAndMessaging::*,
    },
};

pub(crate) const CHECK: u32 = WM_APP + 323;
pub(crate) const CAPACITY: usize = 32;
#[derive(Clone, Copy)]
pub(crate) enum View {
    Panel,
    Clip,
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
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut history) = HISTORY.try_lock() {
            history[id as usize % CAPACITY] = Some(Entry {
                id,
                name: match view {
                    PANEL => "主面板",
                    CLIP => "剪藏",
                },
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
                if result == "已送达" {
                    e.wait = Some(e.total);
                }
                if result == "待核对应用" {
                    e.recheck = true;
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
    pub fn delivered(self, run: impl FnOnce()) {
        self.mark("已送达");
        let old = CURRENT.replace(Some(self));
        run();
        if CURRENT.replace(old).is_some() {
            self.mark("当前操作占用");
        }
    }
}

pub(crate) fn recent() -> Vec<Entry> {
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
    focus: HWND,
    shown: Instant,
    acquired: bool,
    was_front: bool,
    down: usize,
    // Only a failed recovery can own a one-shot verification timer.
    settling: bool,
}

thread_local! {
    static CURRENT: Cell<Option<Trace>> = const { Cell::new(None) };
    static PENDING: Cell<Option<Check>> = const { Cell::new(None) };
}

pub(crate) fn finish(reason: &'static str) {
    if let Some(trace) = CURRENT.take() {
        trace.mark(reason);
    }
}
pub(crate) fn cancel(h: HWND) {
    crate::popup::hidden(h, "主动收起");
    if let Some(check) = PENDING.get().filter(|c| c.window == h) {
        PENDING.set(None);
        check.disarm();
        check.trace.mark("窗口已收起");
    }
}

// Match the two views' own visibility state, even on an invisible test desktop.
// Foreground ownership is checked separately and never inferred from this bit.
fn shown(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 }
}

fn owns_focus(h: HWND, focus: HWND) -> bool {
    focus == h || (focus != 0 && unsafe { IsChild(h, focus) != 0 })
}

pub(crate) fn show(h: HWND, view: View, fixed: bool, focus: impl FnOnce(bool)) {
    let trace = CURRENT.take().unwrap_or_else(|| Trace::start(view));
    if let Some(old) = PENDING.take() {
        old.disarm();
        old.trace.mark("已被新请求替代");
    }
    let previous = unsafe { GetForegroundWindow() };
    let started = Instant::now();
    let down = crate::popup::down_sequence();
    crate::popup::shown(h, view, trace, fixed);
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        } else if !shown(h) {
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        let current = GetForegroundWindow();
        let acquired = current == h
            || (down == crate::popup::down_sequence()
                && (current == previous || current == 0)
                && SetForegroundWindow(h) != 0);
        // SetFocus can itself activate a window. Do not call it to defeat a
        // foreground denial. Test desktops have no system foreground.
        let foreground = GetForegroundWindow();
        focus(
            down == crate::popup::down_sequence()
                && (foreground == h
                    || (foreground == 0 && (cfg!(test) || space_storage::isolated_station()))),
        );
        let child = GetFocus();
        if !shown(h) {
            crate::popup::hidden(h, "显示失败");
            trace.mark("窗口未显示");
            return;
        }
        trace.mark(if acquired {
            "等待焦点确认"
        } else {
            "首次置前未成功"
        });
        PENDING.set(Some(Check {
            trace,
            window: h,
            previous,
            focus: child,
            shown: started,
            acquired,
            was_front: current == h || GetForegroundWindow() == h,
            down,
            settling: false,
        }));
        if PostMessageW(h, CHECK, trace.0 as usize, 0) == 0 {
            PENDING.set(None);
            trace.mark("确认投递失败");
        }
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
    unsafe {
        if GetForegroundWindow() != h {
            c.trace.mark("前台已变化");
            return;
        }
        if !c.settling
            && c.down == crate::popup::down_sequence()
            && !owns_focus(h, GetFocus())
            && c.shown.elapsed() <= RETRY_WINDOW
        {
            let target = if owns_focus(h, c.focus)
                && IsWindowVisible(c.focus) != 0
                && IsWindowEnabled(c.focus) != 0
            {
                c.focus
            } else {
                h
            };
            SetFocus(target);
        }
        c.trace.mark(if !owns_focus(h, GetFocus()) {
            "输入焦点未就绪"
        } else if covered(h) {
            "已聚焦·中心被遮挡"
        } else {
            success
        });
    }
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
