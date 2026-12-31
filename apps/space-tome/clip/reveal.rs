//! UI-thread native registrations for the three application-scoped reveal commands.
//! A physical edge only nominates a target. WM_HOTKEY is the sole native launch
//! authority, so a queued hook message cannot race Windows or launch a second time.
use super::{Key, Settings, Stroke, MAIN, OPEN};
use crate::{
    activation::{Request as Intent, RequestSlot, Stamp, Trace},
    shortcuts::routing::REVEALS,
};
use std::{
    cell::Cell,
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT},
        WindowsAndMessaging::{GetForegroundWindow, PostMessageW},
    },
};

#[cfg(test)]
use crate::commands::{CLIP, CLIP_EMOJI};
const BASE: usize = 0x5300;
thread_local! { static ENABLED: Cell<bool> = const { Cell::new(false) }; }

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub intent: Intent,
    pub key: Key,
    pub id: u16,
    native: bool,
}
impl Request {
    fn ticket(self) -> usize {
        ((self.intent.trace.0 as usize) << 16) | self.id as usize
    }
}

// The UI is the only writer of registrations. In particular the hook
// must be able to offer an intent while a Windows registration is in flight.
struct Slot {
    key: AtomicU32,
    pending: RequestSlot<Request>,
}

impl Slot {
    const fn new() -> Self {
        Self {
            key: AtomicU32::new(0),
            pending: RequestSlot::new(),
        }
    }
    fn registered(&self) -> Option<Key> {
        let code = self.key.load(Ordering::Acquire);
        (code != 0).then_some(Key {
            mods: (code >> 16) as u8,
            vk: code as u16,
        })
    }
    fn publish(&self, key: Option<Key>) {
        self.key.store(
            key.map_or(0, |k| u32::from(k.mods) << 16 | u32::from(k.vk)),
            Ordering::Release,
        );
    }
}
static SLOTS: [Slot; REVEALS.len()] = [const { Slot::new() }; REVEALS.len()];

fn bindings(prefs: &Settings, app: &str) -> [Option<Key>; REVEALS.len()] {
    if matches!(app, "" | "unknown" | "spacetome") || prefs.excludes(app) {
        return [None; REVEALS.len()];
    }
    REVEALS.map(|(i, _)| {
        let key = prefs.key(i);
        (key.valid(false) && prefs.open_binding(key).is_some()).then_some(key)
    })
}

pub(crate) fn control(enabled: bool) {
    ENABLED.set(enabled);
    if enabled {
        foreground_changed();
    } else if MAIN.get() != 0 {
        sync(MAIN.get(), [None; REVEALS.len()]);
    }
}

pub(super) fn enabled() -> bool {
    ENABLED.get()
}

pub(crate) fn foreground_changed() {
    if enabled() && MAIN.get() != 0 && !space_storage::isolated_station() {
        let h = unsafe { GetForegroundWindow() };
        let prefs = super::resolved();
        let (keys, local) = crate::focus::with_app(h, |app| {
            let keys = prefs
                .as_ref()
                .map_or([None; REVEALS.len()], |p| bindings(p, app));
            (keys, (app == "spacetome").then_some(h))
        });
        change_bindings(keys, local, |i, key| register(MAIN.get(), i, key));
    }
}

// Release all changed bindings before acquiring any, including a two-way swap.
// A failed registration retains the application-scoped hook path.
fn sync(main: HWND, keys: [Option<Key>; REVEALS.len()]) {
    change_bindings(keys, None, |i, key| register(main, i, key));
}

fn register(main: HWND, i: usize, key: Option<Key>) -> bool {
    let token = (BASE + i) as i32;
    if let Some(key) = key {
        let k = key.chord(false);
        unsafe { RegisterHotKey(main, token, k.mods | MOD_NOREPEAT, k.key_code) != 0 }
    } else {
        unsafe { UnregisterHotKey(main, token) != 0 }
    }
}

fn change_bindings(
    keys: [Option<Key>; REVEALS.len()],
    local: Option<HWND>,
    mut update: impl FnMut(usize, Option<Key>) -> bool,
) {
    for (i, slot) in SLOTS.iter().enumerate() {
        if slot.registered().is_some_and(|old| Some(old) != keys[i]) {
            // Until Windows confirms the next registration, a physical edge
            // can still take the internal route. Never hold the request lock.
            slot.publish(None);
            update(i, None);
        }
        // A key may already be in flight when the focus notification catches
        // up with our own window. Keep that single ticket across unregister.
        // Delivery still validates the owner, binding, state and click stamp.
        if let Some(r) = slot
            .pending
            .take_if(|r| Some(r.key) != keys[i] && Some(r.intent.origin.target) != local)
        {
            r.intent.trace.mark("注册状态已变化");
        }
    }
    for (i, slot) in SLOTS.iter().enumerate() {
        if keys[i].is_some() && slot.registered().is_none() && update(i, keys[i]) {
            slot.publish(keys[i]);
        }
    }
}

pub(super) fn press(main: HWND, target: HWND, key: Key, id: u16, trace: Trace) -> Option<Stroke> {
    let i = REVEALS.iter().position(|&(_, a)| a == id)?;
    let slot = &SLOTS[i];
    let request = Request {
        intent: Intent::from_trace(trace, Stamp::at(target)).toggle(),
        key,
        id,
        native: slot.registered() == Some(key),
    };
    match slot.pending.offer(request) {
        Ok(Some(old)) => old.intent.trace.mark("已被新请求替代"),
        Ok(None) => {}
        Err(()) => {
            trace.mark("请求队列忙");
            return None;
        }
    }
    if request.native {
        trace.mark("等待系统热键");
        Some(Stroke::System)
    } else if unsafe { PostMessageW(main, OPEN, request.ticket(), target) } != 0 {
        Some(Stroke::Consume)
    } else {
        slot.pending.discard_if(|r| r.ticket() == request.ticket());
        trace.mark("请求投递失败");
        None
    }
}

fn take_native(i: usize, lp: isize) -> Option<Request> {
    let slot = SLOTS.get(i)?;
    slot.pending.take_if(|r| {
        let k = r.key.chord(false);
        r.native && lp as u32 & !MOD_NOREPEAT == ((k.key_code << 16) | k.mods)
    })
}

pub(crate) fn hotkey(token: usize, lp: isize) -> bool {
    let i = token.wrapping_sub(BASE);
    if i >= REVEALS.len() {
        return false;
    }
    if let Some(request) = take_native(i, lp) {
        request.intent.trace.mark("系统热键");
        super::deliver(request);
    }
    true
}

pub(super) fn fallback(ticket: usize, target: HWND) -> Option<Request> {
    let i = REVEALS.iter().position(|&(_, a)| a == ticket as u16)?;
    let r = SLOTS[i]
        .pending
        .take_if(|r| !r.native && ticket == r.ticket() && target == r.intent.origin.target)?;
    r.intent.trace.mark("备用唤出");
    Some(r)
}

// Called only on the private desktop owned by window_tests. Exercise the
// Windows registration table without generating any keyboard input.
#[cfg(test)]
pub(crate) fn exercise_registrations(main: HWND, other: HWND) {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_HOTKEY_ALREADY_REGISTERED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE};
    // A private desktop can still share hotkey reservations with the daily
    // host. Use two available test chords and induce the conflict ourselves.
    let available = |mods, win_mods| unsafe {
        for vk in (65u16..=90).rev() {
            if RegisterHotKey(other, 0x5444, win_mods, vk.into()) != 0 {
                assert_ne!(UnregisterHotKey(other, 0x5444), 0);
                return (Key { mods, vk }, ((vk as isize) << 16) | win_mods as isize);
            }
            assert_eq!(GetLastError(), ERROR_HOTKEY_ALREADY_REGISTERED);
        }
        panic!("no free test chord for modifiers {win_mods}");
    };
    let mut prefs = Settings {
        recording: true,
        ..Default::default()
    };
    let (v, clip_msg) = available(6, 5); // Alt + Shift
    let (e, emoji_msg) = available(5, 6); // Ctrl + Shift
    prefs.set_key(0, v);
    prefs.set_key(9, e);
    let keys = bindings(&prefs, "explorer");
    let registered = || std::array::from_fn::<_, { REVEALS.len() }, _>(|i| SLOTS[i].registered());
    let trace = || Trace::start(crate::activation::CLIP);
    let next = || unsafe {
        let mut m: MSG = std::mem::zeroed();
        (PeekMessageW(&mut m, main, OPEN, OPEN, PM_REMOVE) != 0).then_some(m)
    };
    // Model the hook firing while RegisterHotKey is still returning to
    // the UI. The old implementation held the shared slot lock here.
    change_bindings(keys, None, |i, key| {
        let registered = register(main, i, key);
        if key == Some(v) {
            assert_eq!(press(main, other, v, CLIP, trace()), Some(Stroke::Consume));
        }
        registered
    });
    assert_eq!(registered(), [Some(v), Some(e), None, None]);
    let early = next().unwrap();
    assert!(take_native(0, clip_msg).is_none());
    assert!(fallback(early.wParam, other).is_some());
    assert!(fallback(early.wParam, other).is_none());
    assert!(next().is_none());
    assert_eq!(press(main, other, v, CLIP, trace()), Some(Stroke::System));
    assert!(next().is_none(), "native reveal also posted a fallback");
    assert!(take_native(0, clip_msg ^ 3).is_none()); // Ctrl is not Alt.
    assert!(take_native(1, clip_msg).is_none());
    let r = take_native(0, clip_msg).unwrap();
    assert_eq!((r.key, r.id, r.intent.origin.target), (v, CLIP, other));
    assert!(take_native(0, clip_msg).is_none());
    assert!(fallback(r.ticket(), other).is_none());
    assert!(r.intent.origin.matches(other));
    crate::popup::fixture_down(other, true);
    assert!(
        !r.intent.origin.matches(other),
        "a click supersedes an unshown request"
    );
    assert_eq!(
        press(main, other, e, CLIP_EMOJI, trace()),
        Some(Stroke::System)
    );
    sync(main, [Some(e), Some(v), None, None]);
    assert_eq!(registered(), [Some(e), Some(v), None, None]);
    assert!(take_native(1, emoji_msg).is_none());
    sync(main, bindings(&prefs, "keepass"));
    assert_eq!(registered(), [None; REVEALS.len()]);
    unsafe {
        assert_ne!(RegisterHotKey(other, 0x5444, 5, v.vk.into()), 0);
        sync(main, keys);
        assert_eq!(registered(), [None, Some(e), None, None]);
        assert_eq!(press(main, other, v, CLIP, trace()), Some(Stroke::Consume));
        let m = next().unwrap();
        assert_eq!(m.lParam, other);
        assert!(take_native(0, clip_msg).is_none());
        assert!(fallback(m.wParam, main).is_none());
        assert!(fallback(m.wParam, other).is_some());
        assert!(fallback(m.wParam, other).is_none());
        assert!(next().is_none());
        assert_ne!(UnregisterHotKey(other, 0x5444), 0);
    }
    sync(main, keys);
    assert_eq!(registered(), keys);
    assert_eq!(press(main, other, v, CLIP, trace()), Some(Stroke::System));
    let enter_host = || {
        change_bindings([None; REVEALS.len()], Some(other), |i, key| {
            register(main, i, key)
        })
    };
    enter_host();
    assert_eq!(registered(), [None; REVEALS.len()]);
    assert!(take_native(0, clip_msg ^ 3).is_none());
    assert!(take_native(0, clip_msg).is_some());
    assert!(take_native(0, clip_msg).is_none());
    assert_eq!(press(main, other, v, CLIP, trace()), Some(Stroke::Consume));
    enter_host();
    let m = next().unwrap();
    assert!(fallback(m.wParam, other).is_some());
    assert!(fallback(m.wParam, other).is_none());
    assert_eq!(press(main, main, v, CLIP, trace()), Some(Stroke::Consume));
    enter_host();
    assert!(fallback(next().unwrap().wParam, main).is_none());
    sync(main, [None; REVEALS.len()]);
    println!(
        "PASS scoped clipboard reveal registrations, swap, collision, fallback and cancellation"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_reveals_in_eligible_applications_register() {
        let mut prefs = Settings {
            recording: true,
            ..Default::default()
        };
        let v = prefs.key(0);
        assert_eq!((v.chord(false).mods, v.chord(false).key_code), (1, 86));
        for app in ["explorer", "spacenotes", "spacelayout"] {
            assert_eq!(bindings(&prefs, app), [Some(v), None, None, None]);
        }
        let a = Key { mods: 3, vk: 75 };
        let b = Key { mods: 6, vk: 87 };
        prefs.set_key(9, a);
        prefs.set_key(10, b);
        let c = Key { mods: 5, vk: 76 };
        prefs.set_key(11, c);
        assert_eq!(
            bindings(&prefs, "notepad"),
            [Some(v), Some(a), Some(b), Some(c)]
        );
        for app in ["", "spacetome", "unknown", "1password", "keepassxc"] {
            assert_eq!(bindings(&prefs, app), [None; REVEALS.len()]);
        }
        prefs.recording = false;
        assert_eq!(
            bindings(&prefs, "notepad"),
            [None, Some(a), Some(b), Some(c)]
        );
        prefs.hotkeys = false;
        assert_eq!(bindings(&prefs, "notepad"), [None; REVEALS.len()]);
    }
}
