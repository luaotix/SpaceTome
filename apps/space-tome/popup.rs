//! Modified from QcClip (Apache-2.0), window_visibility.rs, main/mod.rs and
//! platform/{input,window}.rs. See vendor/qcclip/ORIGIN.md for the revision.
//! SpaceTome has two native views, one UI queue and an existing input hook.
//! A reveal owns its subscription until hidden, pinned or superseded.
use crate::activation::{Trace, View};
use std::{
    cell::Cell,
    sync::atomic::{AtomicIsize, AtomicUsize, Ordering},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    System::SystemInformation::GetTickCount64,
    UI::{
        Input::{
            Ime::*,
            KeyboardAndMouse::{GetCapture, GetFocus, IsWindowEnabled},
        },
        WindowsAndMessaging::*,
    },
};

pub(crate) const DOWN: u32 = WM_APP + 324;
pub(crate) const SWITCH: u32 = WM_APP + 325;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OutsideClickAction {
    Ignore,
    Hide,
}

fn outside_click_action(fixed: bool, visible: bool) -> OutsideClickAction {
    if fixed || !visible {
        OutsideClickAction::Ignore
    } else {
        OutsideClickAction::Hide
    }
}

fn point_in_client_bounds(position: POINT, bounds: RECT) -> bool {
    position.x >= bounds.left
        && position.x < bounds.right
        && position.y >= bounds.top
        && position.y < bounds.bottom
}

// The hook only reads published handles and posts the original physical point.
// No HWND inspection, disk, blocking calls or pointer tracking on mouse move.
struct Listener {
    window: AtomicIsize,
    ticket: AtomicUsize,
}
static LISTENERS: [Listener; 2] = [const {
    Listener {
        window: AtomicIsize::new(0),
        ticket: AtomicUsize::new(0),
    }
}; 2];
static DOWN_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn down_sequence() -> usize {
    DOWN_SEQUENCE.load(Ordering::Relaxed)
}

fn pack(p: POINT) -> LPARAM {
    ((p.x as u32 as u64) | ((p.y as u32 as u64) << 32)) as LPARAM
}
fn unpack(l: LPARAM) -> POINT {
    POINT {
        x: l as i32,
        y: ((l as u64) >> 32) as i32,
    }
}

// Observe without consuming. Windows-promoted pen/touch arrives as mouse
// input too. Ignore ordinary programmatic clicks just as the recorder does.
pub(crate) fn observe(message: u32, m: &MSLLHOOKSTRUCT) {
    if matches!(
        message,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
    ) && (m.flags & LLMHF_INJECTED == 0 || (m.dwExtraInfo & 0xffffff00) == 0xff515700)
    {
        mouse_down(m.pt);
    }
}

fn mouse_down(position: POINT) {
    let mut counted = false;
    for listener in &LISTENERS {
        let ticket = listener.ticket.load(Ordering::Acquire);
        if ticket != 0 {
            if !counted {
                DOWN_SEQUENCE.fetch_add(1, Ordering::Relaxed);
                counted = true;
            }
            let h = listener.window.load(Ordering::Relaxed);
            unsafe {
                PostMessageW(h, DOWN, ticket, pack(position));
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Session {
    h: HWND,
    ticket: usize,
    trace: Trace,
    fixed: bool,
    since: u32,
    // An inline menu consumes the entire click, including a deferred blur
    // from the same transfer. The next outside down is still actionable.
    menu_consumed: bool,
}
thread_local! {
    static VIEWS: Cell<[Option<Session>; 2]> = const { Cell::new([None; 2]) };
    static NEXT: Cell<usize> = const { Cell::new(0) };
}

fn session(h: HWND) -> Option<Session> {
    VIEWS.get().into_iter().flatten().find(|s| s.h == h)
}

fn subscribe(index: usize, h: HWND, trace: Trace, fixed: bool) {
    let ticket = NEXT.get().wrapping_add(1).max(1);
    NEXT.set(ticket);
    let mut views = VIEWS.get();
    let listener = &LISTENERS[index];
    listener.ticket.store(0, Ordering::Release);
    views[index] = Some(Session {
        h,
        ticket,
        trace,
        fixed,
        since: unsafe { GetTickCount64() as u32 },
        menu_consumed: false,
    });
    VIEWS.set(views);
    if !fixed {
        listener.window.store(h, Ordering::Relaxed);
        listener.ticket.store(ticket, Ordering::Release);
    }
    trace.close(if fixed { "常驻" } else { "—" });
}

pub(crate) fn shown(h: HWND, view: View, trace: Trace, fixed: bool) {
    let i = view as usize;
    if let Some(old) = VIEWS.get()[i] {
        old.trace.close("再次唤出");
    }
    subscribe(i, h, trace, fixed);
}

pub(crate) fn pin(h: HWND, fixed: bool) {
    if let Some((i, s)) = VIEWS
        .get()
        .into_iter()
        .enumerate()
        .find_map(|(i, s)| s.filter(|s| s.h == h).map(|s| (i, s)))
    {
        subscribe(i, h, s.trace, fixed);
    }
}

pub(crate) fn hidden(h: HWND, reason: &'static str) {
    let mut views = VIEWS.get();
    for (i, slot) in views.iter_mut().enumerate() {
        if let Some(s) = slot.filter(|s| s.h == h) {
            LISTENERS[i].ticket.store(0, Ordering::Release);
            *slot = None;
            s.trace.close(reason);
        }
    }
    VIEWS.set(views);
}

pub(crate) fn menu_consumed(h: HWND, consumed: bool) {
    let mut views = VIEWS.get();
    for s in views.iter_mut().flatten().filter(|s| s.h == h) {
        s.menu_consumed = consumed;
    }
    VIEWS.set(views);
}

pub(crate) fn defer_blur(h: HWND, message: u32) {
    if let Some(s) = session(h) {
        unsafe {
            PostMessageW(h, message, s.ticket, 0);
        }
    }
}

// Only actual WinEvents reach here. A foreground cache refresh is not a switch.
pub(crate) fn foreground(h: HWND, time: u32) {
    for s in VIEWS.get().into_iter().flatten() {
        if !s.fixed && h != 0 && h != s.h && (time.wrapping_sub(s.since) as i32) > 0 {
            unsafe {
                PostMessageW(s.h, SWITCH, s.ticket, h);
            }
        }
    }
}

fn belongs(h: HWND, other: HWND) -> bool {
    other == h
        || other != 0
            && unsafe { GetAncestor(other, GA_ROOT) == h || GetAncestor(other, GA_ROOTOWNER) == h }
}

fn has_ime_composition(h: HWND) -> bool {
    unsafe {
        let focus = GetFocus();
        if !belongs(h, focus) {
            return false;
        }
        let himc = ImmGetContext(focus);
        if himc == 0 {
            return false;
        }
        let length = ImmGetCompositionStringW(himc, GCS_COMPSTR, std::ptr::null_mut(), 0);
        ImmReleaseContext(focus, himc);
        length > 0
    }
}

fn handle_global_mouse_down(h: HWND, position: POINT) -> OutsideClickAction {
    use OutsideClickAction::*;
    unsafe {
        let hit = WindowFromPoint(position);
        if belongs(h, hit) || belongs(h, GetCapture()) {
            return Ignore;
        }
        // Both views draw their own frame. The outer rect includes their sizing
        // bands. A real foreign hit overrides overlapping screen coordinates.
        let mut bounds: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut bounds) == 0
            || (hit == 0 && point_in_client_bounds(position, bounds))
        {
            return Ignore;
        }
        if hit != 0 {
            let root = GetAncestor(hit, GA_ROOT);
            match crate::native::class(root).as_str() {
                "WindInputCandidate" | "WindInputHostCandidateWnd" | "MSCTFIME Composition" => {
                    return Ignore
                }
                "Shell_TrayWnd"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                    if crate::frame::tray_icon_contains(position) =>
                {
                    return Ignore
                }
                _ => {}
            }
        }
        if has_ime_composition(h) {
            Ignore
        } else {
            Hide
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cause {
    Click,
    Switch,
    Blur,
}

impl Cause {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::Click => "外部点击",
            Self::Switch => "前台切换",
            Self::Blur => "窗口失活",
        }
    }
}

// Always classify before borrowing either view. Native hit testing can reenter
// the window procedure. A stale event must never close a reopened window.
pub(crate) fn event(h: HWND, msg: u32, ticket: WPARAM, data: LPARAM) -> Option<Cause> {
    let current = || session(h).filter(|s| s.ticket == ticket);
    let s = current()?;
    let cause = if msg == DOWN {
        if handle_global_mouse_down(h, unpack(data)) != OutsideClickAction::Hide {
            return None;
        }
        Cause::Click
    } else {
        let fg = unsafe { GetForegroundWindow() };
        if s.menu_consumed || belongs(h, fg) {
            return None;
        }
        if msg == SWITCH {
            if data == 0 || data != fg {
                return None;
            }
            Cause::Switch
        } else {
            Cause::Blur
        }
    };
    current()?;
    Some(cause)
}

pub(crate) fn dismiss(h: HWND, visible: bool, fixed: bool, busy: bool, cause: Cause) -> bool {
    if busy
        || outside_click_action(fixed, visible) != OutsideClickAction::Hide
        || unsafe { IsWindowEnabled(h) == 0 }
    {
        return false;
    }
    hidden(h, cause.reason());
    true
}

// Exercise the hook-to-HWND path on the private desktop. No SendInput,
// activation message, clipboard access or installed hook is involved.
#[cfg(test)]
pub(crate) fn fixture_down(h: HWND, outside: bool) -> Option<MSG> {
    unsafe {
        let mut bounds: RECT = std::mem::zeroed();
        assert_ne!(GetWindowRect(h, &mut bounds), 0);
        let mut m: MSLLHOOKSTRUCT = std::mem::zeroed();
        m.pt.x = if outside {
            bounds.left - 50
        } else {
            (bounds.left + bounds.right) / 2
        };
        m.pt.y = (bounds.top + bounds.bottom) / 2;
        let next = || {
            let mut msg: MSG = std::mem::zeroed();
            (PeekMessageW(&mut msg, h, DOWN, DOWN, PM_REMOVE) != 0).then_some(msg)
        };
        observe(WM_MOUSEMOVE, &m);
        observe(WM_MOUSEWHEEL, &m);
        m.flags = LLMHF_INJECTED;
        observe(WM_LBUTTONDOWN, &m);
        assert!(next().is_none());
        m.flags = 0;
        observe(WM_LBUTTONDOWN, &m);
        next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_in_client_bounds_uses_client_edges() {
        let bounds = RECT {
            left: 100,
            top: 200,
            right: 460,
            bottom: 720,
        };
        let inside = |x, y| point_in_client_bounds(POINT { x, y }, bounds);
        assert!(inside(100, 200) && inside(459, 719));
        assert!(!inside(460, 719) && !inside(99, 200) && !inside(101, 720));
    }

    #[test]
    fn fixed_and_hidden_are_never_temporary() {
        for (fixed, visible) in [(true, true), (true, false), (false, false)] {
            assert_eq!(
                outside_click_action(fixed, visible),
                OutsideClickAction::Ignore
            );
        }
        assert_eq!(outside_click_action(false, true), OutsideClickAction::Hide);
    }

    #[test]
    fn screen_coordinates_keep_both_signs_and_full_width() {
        for (x, y) in [(-71123, -300), (10, -90000), (82000, 46888)] {
            let p = unpack(pack(POINT { x, y }));
            assert_eq!((p.x, p.y), (x, y));
        }
    }
}
