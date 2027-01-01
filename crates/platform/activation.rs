//! Foreground transitions for interactive windows. A request, visibility,
//! foreground ownership and keyboard focus are four different observations.
//! Never attach queues or send artificial input to acquire the foreground.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    System::SystemInformation::GetTickCount,
    UI::{
        Input::KeyboardAndMouse::{
            GetActiveWindow, GetFocus, GetLastInputInfo, IsWindowEnabled, SetFocus, LASTINPUTINFO,
        },
        WindowsAndMessaging::*,
    },
};

/// A native editor needs the exact control. A self-managed window or another process
/// owns its own input queue, so we can only confirm its top-level window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Control(HWND),
    Managed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Outcome {
    Hidden = 1,
    Background,
    Foreground,
    Unfocused,
    Focused,
    Closing,
    Superseded,
    Busy,
}

impl Outcome {
    pub fn reply(self, ticket: WPARAM) -> WPARAM {
        (ticket << 8) | self as usize
    }

    pub fn decode(reply: WPARAM) -> Option<(u32, Self)> {
        let outcome = [
            Self::Hidden,
            Self::Background,
            Self::Foreground,
            Self::Unfocused,
            Self::Focused,
            Self::Closing,
            Self::Superseded,
            Self::Busy,
        ]
        .into_iter()
        .find(|v| *v as u8 == reply as u8)?;
        Some((u32::try_from(reply >> 8).ok()?, outcome))
    }
}

/// A new child can take time to construct. Carry the same ticket and
/// original foreground through the process-local launch environment.
/// A late child may show without stealing input or raising itself.
const START: &str = "SPACE_WINDOW_REQUEST";
#[derive(Clone, Copy, Default)]
pub struct Launch {
    pub ticket: WPARAM,
    origin: HWND,
    tick: u32,
}
impl Launch {
    pub fn prepare(command: &mut std::process::Command, ticket: WPARAM) {
        let now = unsafe { GetTickCount() };
        command.env(START, format!("{ticket} {} {now}", foreground()));
    }
    pub fn read() -> Self {
        // A companion can itself launch other programs. Its one-time
        // request must not leak to those descendants.
        let value = std::env::var(START);
        std::env::remove_var(START);
        value
            .ok()
            .and_then(|value| Self::parse(&value))
            .unwrap_or_default()
    }
    fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split_ascii_whitespace();
        let ticket = fields.next()?.parse::<u32>().ok()? as usize;
        let origin = fields.next()?.parse().ok()?;
        let tick = fields.next()?.parse().ok()?;
        (ticket != 0 && fields.next().is_none()).then_some(Self {
            ticket,
            origin,
            tick,
        })
    }
    pub fn show(self, h: HWND, focus: Focus, isolated: bool) -> Outcome {
        if self.ticket != 0
            && (foreground() != self.origin
                || unsafe { GetTickCount().wrapping_sub(self.tick) } > 5000)
        {
            unsafe {
                ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            return Outcome::Superseded;
        }
        present_companion(h, focus, isolated)
    }
}

/// The sender owns the intent. Only the UI thread that owns the destination
/// can decide whether it is still safe to dismiss the current view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Intent {
    Open,
    Toggle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transition {
    Open,
    Recall,
    Dismiss,
    Busy,
}

impl Intent {
    fn decide(self, shown: bool, front: bool, same: bool, protected: bool) -> Transition {
        if !shown {
            return Transition::Open;
        }
        if protected {
            return if front {
                Transition::Busy
            } else {
                Transition::Recall
            };
        }
        if self == Self::Open || !same {
            Transition::Open
        } else if front {
            Transition::Dismiss
        } else {
            Transition::Recall
        }
    }

    /// A minimized window still owns its page. An edit or a drag may be
    /// recalled without navigating or discarding it. A disabled owner waits
    /// for its dialog. No foreground is expected only on a private station.
    pub fn resolve(self, h: HWND, same: bool, protected: bool, isolated: bool) -> Transition {
        if h == 0 || unsafe { IsWindowEnabled(h) == 0 } {
            return Transition::Busy;
        }
        let shown = unsafe { GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 };
        let mut fg = foreground();
        if isolated && fg == 0 {
            fg = unsafe { GetActiveWindow() };
        }
        let front = fg == h && unsafe { IsIconic(h) == 0 };
        self.decide(shown, front, same, protected)
    }
}

pub fn visible(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 && IsIconic(h) == 0 }
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

/// Keyboard focus belongs to the foreground root. Only a non-interactive
/// station may have local input without a system foreground.
pub fn can_focus(h: HWND, isolated: bool) -> bool {
    let current = foreground();
    h != 0
        && (current == h || (isolated && current == 0))
        && visible(h)
        && unsafe { IsWindowEnabled(h) != 0 }
}

impl Focus {
    pub fn observe(self, h: HWND) -> Outcome {
        if !visible(h) {
            return Outcome::Hidden;
        }
        if foreground() != h {
            return Outcome::Background;
        }
        match self {
            Self::Managed => Outcome::Foreground,
            Self::Control(edit) if self.valid(h) && unsafe { GetFocus() } == edit => {
                Outcome::Focused
            }
            Self::Control(_) => Outcome::Unfocused,
        }
    }

    /// Check a control and its ancestors up to the owning window, without
    /// making it active or relying on the visibility of the window station.
    pub fn valid(self, h: HWND) -> bool {
        let Self::Control(edit) = self else {
            return false;
        };
        // Check the controls up to our own root. IsWindowVisible includes
        // the desktop itself, which is hidden on a private window station.
        unsafe {
            if edit == 0 || (edit != h && IsChild(h, edit) == 0) {
                return false;
            }
            let mut window = edit;
            loop {
                if !visible(window) || IsWindowEnabled(window) == 0 {
                    return false;
                }
                if window == h {
                    return true;
                }
                window = GetAncestor(window, GA_PARENT);
            }
        }
    }

    /// SetFocus can activate the parent itself. In a non-interactive fixture
    /// only, the desktop has no system foreground and tests use local focus.
    pub fn apply(self, h: HWND, isolated: bool) {
        if let Self::Control(edit) = self {
            if self.valid(h) && unsafe { GetFocus() } != edit && can_focus(h, isolated) {
                unsafe {
                    SetFocus(edit);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Attempt {
    pub previous: HWND,
    pub accepted: bool,
    pub was_front: bool,
    pub outcome: Outcome,
}

/// Show without implicitly activating first, then ask Windows exactly once.
/// Recheck after synchronous show/activation callbacks, which can pump messages.
pub fn present(h: HWND, focus: Focus, isolated: bool, current: impl Fn() -> bool) -> Attempt {
    let previous = foreground();
    if current() && !visible(h) {
        unsafe {
            ShowWindow(h, SW_SHOWNOACTIVATE);
            // A launcher's STARTUPINFO can override the first ShowWindow.
            if !visible(h) && current() && (foreground() == previous || foreground() == h) {
                ShowWindow(h, SW_SHOWNOACTIVATE);
            }
        }
    }
    let before = foreground();
    let accepted = before == h
        || (before == previous
            && current()
            && visible(h)
            && unsafe { IsWindowEnabled(h) != 0 && SetForegroundWindow(h) != 0 });
    let was_front = before == h || foreground() == h;
    if current() {
        focus.apply(h, isolated);
    }
    Attempt {
        previous,
        accepted,
        was_front,
        outcome: focus.observe(h),
    }
}

fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    (unsafe { GetLastInputInfo(&mut info) } != 0).then_some(info.dwTime)
}

fn can_raise(
    attempt: Attempt,
    current: HWND,
    elapsed: u32,
    input: Option<u32>,
    now: Option<u32>,
) -> bool {
    attempt.outcome == Outcome::Background
        && !attempt.was_front
        && current != 0
        && current == attempt.previous
        && elapsed <= 400
        && input.is_some()
        && input == now
}

/// Both companion windows own their controls and Z order. If activation failed,
/// reveal an obscured window without repeating the toggle or stealing focus.
pub fn present_companion(h: HWND, focus: Focus, isolated: bool) -> Outcome {
    let start = unsafe { GetTickCount() };
    let input = last_input();
    let attempt = present(h, focus, isolated, || true);
    if attempt.outcome != Outcome::Background || isolated {
        return attempt.outcome;
    }
    // WindowFromPoint can run hit testing. Recheck the original foreground,
    // input stamp and window state after that call, just before changing order.
    if covered(h)
        && visible(h)
        && unsafe { IsWindowEnabled(h) != 0 }
        && can_raise(
            attempt,
            foreground(),
            unsafe { GetTickCount() }.wrapping_sub(start),
            input,
            last_input(),
        )
    {
        raise_once(h);
    }
    // A layer change alone does not confer keyboard focus.
    focus.observe(h)
}

// HWND_TOP alone is still subject to foreground restrictions. Change bands
// only for this failed reveal. Never demote a window already marked topmost.
pub fn raise_once(h: HWND) -> bool {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
    unsafe {
        let topmost = || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        // Notes starts pinned. Move it above other pinned windows without
        // ever moving it to the ordinary band.
        let pinned = topmost();
        if SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, flags) == 0 {
            return false;
        }
        if pinned {
            return topmost();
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
pub fn covered(h: HWND) -> bool {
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

/// A return address lives only for the current reveal. Do not follow a
/// recycled handle into an unrelated process or reactivate a minimized app.
#[derive(Clone, Copy, Default)]
pub struct ReturnTo {
    h: HWND,
    pid: u32,
    tid: u32,
}

impl ReturnTo {
    pub fn capture(owner: HWND) -> Self {
        let h = foreground();
        if h == 0 || h == owner {
            return Self::default();
        }
        let mut pid = 0;
        let tid = unsafe { GetWindowThreadProcessId(h, &mut pid) };
        Self { h, pid, tid }
    }

    pub fn dismiss(self, owner: HWND) {
        let mut pid = 0;
        let valid = self.tid != 0
            && unsafe { GetWindowThreadProcessId(self.h, &mut pid) } == self.tid
            && pid == self.pid;
        leave(owner, valid.then_some(self.h), true);
    }
}

/// Explicit Esc or paste can return focus to the original application. A
/// background close, implicit blur or outside click must never reclaim it.
pub fn leave(h: HWND, target: Option<HWND>, hide: bool) {
    let restore = target.filter(|&other| other != 0 && other != h && foreground() == h);
    unsafe {
        if hide {
            ShowWindow(h, SW_HIDE);
        }
        if let Some(other) = restore {
            if visible(other) && foreground() != other {
                SetForegroundWindow(other);
            }
        }
    }
}

/// Bring back a verified window owned by another thread. Restore
/// asynchronously. The bounded WM_NULL barrier waits for its activation
/// messages, never for another user action. Do not call this on a hook.
pub fn external(h: HWND, allowed: impl Fn() -> bool) -> Outcome {
    let before = foreground();
    unsafe {
        if IsWindow(h) == 0 || !allowed() {
            return Outcome::Superseded;
        }
        if !visible(h) {
            ShowWindowAsync(h, SW_SHOWNOACTIVATE);
            barrier(h);
        }
        let now = foreground();
        if now != h {
            if now != before || !allowed() {
                return Outcome::Superseded;
            }
            if SetForegroundWindow(h) != 0 && foreground() != h {
                barrier(h);
            }
        }
    }
    Focus::Managed.observe(h)
}

unsafe fn barrier(h: HWND) {
    let mut ignored = 0;
    SendMessageTimeoutW(
        h,
        WM_NULL,
        0,
        0,
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        100,
        &mut ignored,
    );
}

/// The sender must have already validated the peer's identity and mode.
/// A denied grant never converts a toggle into a second launch.
pub fn grant(pid: u32) -> bool {
    pid != 0 && pid != u32::MAX && unsafe { AllowSetForegroundWindow(pid) != 0 }
}

/// The path and mode have been checked by the caller. Confirm ownership
/// again on the actual HWND before granting foreground eligibility. A
/// successful post and the foreground grant are deliberately separate.
pub fn post_reveal(h: HWND, pid: u32, message: u32, w: WPARAM, l: LPARAM) -> std::io::Result<bool> {
    let mut owner = 0;
    unsafe {
        if pid == 0
            || pid == u32::MAX
            || GetWindowThreadProcessId(h, &mut owner) == 0
            || owner != pid
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "目标窗口已变化",
            ));
        }
        let granted = grant(pid);
        if PostMessageW(h, message, w, l) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(granted)
    }
}

pub fn post_toggle(h: HWND, pid: u32, message: u32, token: WPARAM) -> std::io::Result<bool> {
    post_reveal(h, pid, message, token, foreground())
}

/// Zero is the legacy toggle with no foreground context. Keep old companion
/// binaries and explicit local actions compatible. GetMessageTime is a DWORD.
pub fn current_toggle(origin: LPARAM) -> bool {
    origin == 0
        || (foreground() == origin
            && unsafe { GetTickCount().wrapping_sub(GetMessageTime() as u32) <= 400 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_uninterrupted_failed_reveal_can_raise_a_companion() {
        let failed = Attempt {
            previous: 7,
            accepted: false,
            was_front: false,
            outcome: Outcome::Background,
        };
        let allowed = |attempt| can_raise(attempt, 7, 400, Some(10), Some(10));
        assert!(allowed(failed));
        assert!(allowed(Attempt {
            accepted: true,
            ..failed
        }));
        assert!(!allowed(Attempt {
            was_front: true,
            ..failed
        }));
        for outcome in [
            Outcome::Focused,
            Outcome::Hidden,
            Outcome::Superseded,
            Outcome::Closing,
            Outcome::Busy,
            Outcome::Unfocused,
            Outcome::Foreground,
        ] {
            assert!(!allowed(Attempt { outcome, ..failed }));
        }
        assert!(!can_raise(failed, 7, 401, Some(10), Some(10)));
        assert!(!can_raise(failed, 8, 1, Some(10), Some(10)));
        assert!(!can_raise(failed, 7, 1, Some(10), Some(11)));
        assert!(!can_raise(failed, 7, 1, None, None));
        assert!(!can_raise(
            Attempt {
                previous: 0,
                ..failed
            },
            0,
            1,
            Some(10),
            Some(10)
        ));
    }

    #[test]
    fn only_an_explicit_toggle_of_the_active_destination_can_dismiss() {
        use Transition::*;
        for intent in [Intent::Open, Intent::Toggle] {
            for same in [false, true] {
                for front in [false, true] {
                    assert_eq!(intent.decide(false, front, same, false), Open);
                    assert_eq!(
                        intent.decide(true, front, same, true),
                        if front { Busy } else { Recall }
                    );
                }
            }
        }
        for front in [false, true] {
            assert_eq!(Intent::Open.decide(true, front, true, false), Open);
            assert_eq!(Intent::Toggle.decide(true, front, false, false), Open);
        }
        assert_eq!(Intent::Toggle.decide(true, false, true, false), Recall);
        assert_eq!(Intent::Toggle.decide(true, true, true, false), Dismiss);
    }

    #[test]
    fn launch_and_reply_are_bounded_and_compatible() {
        assert!(Launch::parse("0 5 2").is_none());
        assert!(Launch::parse("88 bad 19").is_none());
        assert!(Launch::parse("88 5 19 extra").is_none());
        assert_eq!(Launch::parse("88 5 19").unwrap().ticket, 88);
        assert_eq!(
            Outcome::decode(Outcome::Focused.reply(88)),
            Some((88, Outcome::Focused))
        );
        assert!(Outcome::decode(255).is_none());
    }
    #[test]
    fn invalid_targets_and_broadcast_grants_are_never_successes() {
        assert_eq!(Focus::Control(0).observe(0), Outcome::Hidden);
        assert_eq!(Focus::Managed.observe(0), Outcome::Hidden);
        assert!(!can_focus(0, true) && !can_focus(0, false));
        assert!(!grant(0) && !grant(u32::MAX));
        assert!(post_toggle(0, 0, WM_NULL, 0).is_err());
        assert!(post_reveal(0, std::process::id(), WM_NULL, 0, 0).is_err());
        assert!(current_toggle(0));
    }
}
