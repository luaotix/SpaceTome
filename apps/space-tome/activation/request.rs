//! Carry intent across queued work. Never keep a HWND, key or text in history.
//! The hook copies a previously sampled target and never waits for the UI.
use super::{native, Trace, View, CAPACITY, RETRY_WINDOW};
use std::{cell::Cell, sync::Mutex, time::Instant};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

#[derive(Clone, Copy)]
pub(crate) struct Stamp {
    pub target: HWND,
    pub down: usize,
}
impl Stamp {
    pub fn at(target: HWND) -> Self {
        Self {
            target,
            down: crate::popup::down_sequence(),
        }
    }
    pub fn matches(self, target: HWND) -> bool {
        self.target == target && self.down == crate::popup::down_sequence()
    }
    pub fn current(self) -> bool {
        let fg = native::foreground();
        self.matches(fg)
            || (fg == 0
                && (cfg!(test) || space_storage::isolated_station())
                && self.down == crate::popup::down_sequence())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Request {
    pub trace: Trace,
    pub origin: Stamp,
    pub intent: native::Intent,
    when: Instant,
}
thread_local! {
    pub(super) static CURRENT: Cell<Option<Request>> = const { Cell::new(None) };
}

impl Request {
    pub fn new(view: View, target: HWND) -> Self {
        Self::from_trace(Trace::start(view), Stamp::at(target))
    }
    // A system hotkey and an old instance's zero-ticket command both
    // originate outside our queue. Never timestamp a stale message as new.
    pub fn from_message(view: View) -> Option<Self> {
        let request = Self::new(view, native::foreground());
        if !cfg!(test) && !space_storage::isolated_station() && !crate::popup::current_message() {
            request.trace.mark("消息过期或已切换");
            return None;
        }
        Some(request)
    }
    pub fn from_trace(trace: Trace, origin: Stamp) -> Self {
        Self {
            trace,
            origin,
            intent: native::Intent::Open,
            when: Instant::now(),
        }
    }
    pub fn toggle(mut self) -> Self {
        self.intent = native::Intent::Toggle;
        self
    }

    fn valid(self) -> bool {
        let failure = if self.when.elapsed() > RETRY_WINDOW {
            "请求已过期"
        } else if self.origin.down != crate::popup::down_sequence() {
            "用户已点击"
        } else if !self.origin.current() {
            "前台已变化"
        } else {
            return true;
        };
        self.trace.mark(failure);
        false
    }
    pub fn deliver<T>(self, run: impl FnOnce() -> T) -> Option<T> {
        self.trace.mark("已送达");
        if !self.valid() {
            return None;
        }
        let old = CURRENT.replace(Some(self));
        let result = run();
        if CURRENT.replace(old).is_some() && self.origin.current() {
            self.trace.mark("当前操作占用");
        }
        Some(result)
    }
}

/// Check immediately before changing visible state after a potentially slow
/// construction. An accepted cold start is allowed to finish if still wanted.
pub(crate) fn ready() -> bool {
    if let Some(r) = CURRENT.get().filter(|r| !r.origin.current()) {
        r.trace
            .mark(if r.origin.down == crate::popup::down_sequence() {
                "前台已变化"
            } else {
                "用户已点击"
            });
        // Keep the rejected request until the owner unwinds. A nested show
        // must not silently fall back to a fresh request for the new target.
        return false;
    }
    true
}

pub(crate) fn current_target() -> HWND {
    CURRENT
        .get()
        .map_or_else(native::foreground, |r| r.origin.target)
}

/// The hook never waits for its reader. No OS operation or handler runs
/// inside the slot, only a copy and comparisons of already sampled values.
pub(crate) struct RequestSlot<T>(Mutex<Option<T>>);
impl<T: Copy> RequestSlot<T> {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }
    pub fn offer(&self, value: T) -> Result<Option<T>, ()> {
        self.0
            .try_lock()
            .map(|mut slot| slot.replace(value))
            .map_err(|_| ())
    }
    pub fn take_if(&self, matches: impl FnOnce(T) -> bool) -> Option<T> {
        let mut slot = self.0.lock().ok()?;
        if !matches((*slot)?) {
            return None;
        }
        slot.take()
    }
    pub fn discard_if(&self, matches: impl FnOnce(T) -> bool) {
        if let Ok(mut slot) = self.0.try_lock() {
            if slot.is_some_and(matches) {
                slot.take();
            }
        }
    }
}

/// A token is single-use even across message replay or a queue wrap. Use
/// the full generation and binding, not a truncated copy of either.
pub(crate) struct Posted<B = u16>([RequestSlot<(Request, B)>; CAPACITY]);
impl<B: Copy + Eq> Posted<B> {
    pub const fn new() -> Self {
        Self([const { RequestSlot::new() }; CAPACITY])
    }
    pub fn put(&self, request: Request, binding: B) -> Option<usize> {
        let ticket = request.trace.0 as usize;
        match self.0[ticket % CAPACITY].offer((request, binding)) {
            Err(()) => {
                request.trace.mark("请求队列忙");
                return None;
            }
            Ok(Some((old, _))) => old.trace.mark("请求队列已替换"),
            Ok(None) => {}
        }
        Some(ticket)
    }
    pub fn take(&self, ticket: usize, binding: B) -> Option<Request> {
        self.0[ticket % CAPACITY]
            .take_if(|(r, actual)| r.trace.0 as usize == ticket && actual == binding)
            .map(|(r, _)| r)
    }
    pub fn discard(&self, ticket: usize) {
        self.0[ticket % CAPACITY].discard_if(|(r, _)| r.trace.0 as usize == ticket);
    }
}

static COMMANDS: Posted = Posted::new();

/// Transfer, rather than restart, the request when switching to the host
/// queue. Mode toggles and all non-window commands retain their old delivery.
pub(crate) fn forward(h: HWND, id: u16) -> bool {
    let tool = View::command(id);
    let ticket = if let Some(view) = tool {
        let r = CURRENT
            .take()
            .unwrap_or_else(|| Request::new(view, native::foreground()));
        r.trace.identify(view);
        let Some(ticket) = COMMANDS.put(r, id) else {
            return false;
        };
        ticket
    } else {
        0
    };
    let sent =
        unsafe { h != 0 && PostMessageW(h, crate::frame::CMD, id as usize, ticket as isize) != 0 };
    if !sent && ticket != 0 {
        if let Some(r) = COMMANDS.take(ticket, id) {
            r.trace.mark("请求投递失败");
        }
    }
    sent
}

pub(crate) fn scoped(view: View, run: impl FnOnce()) {
    if let Some(r) = CURRENT.get() {
        r.trace.identify(view);
        if ready() {
            run();
        }
    } else {
        Request::new(view, native::foreground()).deliver(run);
    }
}

pub(crate) fn routed<T>(id: u16, token: isize, run: impl FnOnce() -> T) -> Option<T> {
    if token == 0 {
        return if let Some(view) = View::command(id) {
            // Pre-ticket callers used these three commands as toggles.
            // Menu/page commands queued by this host carry an explicit Open.
            let request = Request::from_message(view)?;
            if matches!(view, View::Guide | View::Notes | View::Layout) {
                request.toggle().deliver(run)
            } else {
                request.deliver(run)
            }
        } else {
            Some(run())
        };
    }
    COMMANDS.take(token as usize, id)?.deliver(run)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_queue_preserves_each_intent_without_leaking_into_the_next_request() {
        use native::Intent;
        let queue = Posted::new();
        let open = Request::new(View::Mixer, native::foreground());
        let key = Request::new(View::Mixer, native::foreground()).toggle();
        let a = queue.put(key, 1).unwrap();
        let b = queue.put(open, 1).unwrap();
        assert_eq!(queue.take(b, 1).unwrap().intent, Intent::Open);
        assert_eq!(queue.take(a, 1).unwrap().intent, Intent::Toggle);
        assert!(queue.take(a, 1).is_none());
        assert_eq!(super::super::intent(), Intent::Open);
    }

    #[test]
    fn full_generation_is_checked_even_after_low_bits_wrap() {
        let queue = Posted::new();
        let request = Request::new(View::Shortcut, native::foreground());
        let token = queue.put(request, (0xffff_0001u32, 2, 32)).unwrap();
        assert!(queue.take(token, (1, 2, 32)).is_none());
        assert!(queue.take(token, (0xffff_0001, 2, 32)).is_some());
        assert!(queue.take(token, (0xffff_0001, 2, 32)).is_none());
    }
    #[test]
    fn replay_wrong_binding_and_expiry_do_not_dispatch() {
        let queue = Posted::new();
        let mut request = Request::new(View::Panel, native::foreground());
        request.when -= RETRY_WINDOW + std::time::Duration::from_millis(1);
        let token = queue.put(request, 17).unwrap();
        assert!(queue.take(token + CAPACITY, 17).is_none());
        assert!(queue.take(token, 18).is_none());
        assert!(queue
            .take(token, 17)
            .unwrap()
            .deliver(|| panic!("expired"))
            .is_none());
        assert!(queue.take(token, 17).is_none());
    }
}
