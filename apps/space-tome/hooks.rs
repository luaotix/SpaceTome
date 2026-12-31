//! The installed host starts the input thread only for keyboard control or recording.
//! The hook makes only a bounded decision. It posts actions (never raw text or
//! key history); window inspection and editor automation run after it returns.
mod health;
mod windows;
use crate::{
    focus, native,
    recorder::{Checkpoint, Recorder, SaveResult},
};
use health::{Device, Hooks};
use space_core::{
    aggregate::{Moment, Physical},
    engine::{Action, Binding, Engine, Gesture, Modes, Tool},
};
use space_keys::output;
use std::{
    cell::RefCell,
    collections::VecDeque,
    mem::zeroed,
    sync::{
        atomic::{AtomicIsize, AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::*,
    System::Threading::GetCurrentThreadId,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub const DRAIN: u32 = WM_APP + 103;
const DISPATCH: u32 = WM_APP + 101;
pub const UPDATE: u32 = WM_APP + 102;
const CHECK: u32 = WM_APP + 104;
/// Only these actions leave the input thread. A tool command uses the modes
/// *after* that key press. Selection and candidate actions expire on new input.
pub enum Event {
    Command {
        tool: Tool,
        modes: Modes,
        request: Option<crate::activation::Request>,
    },
    Candidate {
        target: HWND,
        input_epoch: u64,
    },
    WrapSelection {
        target: HWND,
        input_epoch: u64,
        symbols: &'static str,
    },
    Notice(String),
    Restored(&'static str),
    KeyboardRefreshed,
}
/// Queue data before waking the window. Recorder and hook messages use the
/// same channel and the same wakeup.
#[derive(Clone)]
pub struct HostSender {
    main: HWND,
    sender: mpsc::Sender<Event>,
}
impl HostSender {
    pub fn send(&self, event: Event) {
        if self.sender.send(event).is_ok() {
            unsafe {
                PostMessageW(self.main, UPDATE, 0, 0);
            }
        }
    }
    pub fn alert(&self, message: &str) {
        self.send(Event::Notice(message.into()));
    }
}

fn paste_edge(engine: &Engine, vk: u16, down: bool) -> bool {
    down && matches!(vk, 86 | VK_INSERT)
        && !engine.down(vk)
        && matches!((vk, engine.modifiers()), (86, 2 | 6) | (VK_INSERT, 4))
}

#[test]
fn clipboard_shortcuts_ignore_repeats_releases_and_extra_modifiers() {
    let mut engine = Engine::new(Modes::default());
    assert!(!paste_edge(&engine, 86, true));
    engine.observe(VK_LCONTROL, true);
    assert!(paste_edge(&engine, 86, true));
    engine.observe(86, true);
    assert!(!paste_edge(&engine, 86, true));
    assert!(!paste_edge(&engine, 86, false));
    engine.observe(86, false);
    engine.observe(VK_SHIFT, true);
    assert!(paste_edge(&engine, 86, true));
    assert!(!paste_edge(&engine, VK_INSERT, true));
    engine.observe(VK_LCONTROL, false);
    assert!(paste_edge(&engine, VK_INSERT, true));
    engine.observe(VK_LMENU, true);
    assert!(!paste_edge(&engine, VK_INSERT, true));
}

enum PendingOutput {
    PasteKey(HWND),
    Mask(u16),
    Send {
        action: Action,
        target: HWND,
        count: Option<(Moment, Gesture)>,
    },
}
struct HookState {
    control: bool,
    engine: Engine,
    panel: crate::view::panel::launcher::Keys,
    host: HostSender,
    thread: u32,
    notes: Arc<AtomicIsize>,
    input_epoch: Arc<AtomicU64>,
    pending: VecDeque<PendingOutput>,
    wake_failed: bool,
    win_mask: u8,
    recorder: Option<Recorder>,
}
impl HookState {
    fn new(
        host: HostSender,
        modes: Modes,
        input_epoch: Arc<AtomicU64>,
        notes: Arc<AtomicIsize>,
        recorder: Option<Recorder>,
        control: bool,
    ) -> Self {
        Self {
            control,
            recorder,
            host,
            thread: unsafe { GetCurrentThreadId() },
            engine: Engine::new(modes),
            panel: Default::default(),
            notes,
            input_epoch,
            pending: VecDeque::new(),
            wake_failed: false,
            win_mask: 0,
        }
    }

    fn key(&mut self, target: HWND, key: Physical, down: bool) -> bool {
        let vk = key.vk;
        let now = self.recorder.as_ref().map(|_| space_keys::now());
        if let (Some(r), Some(t)) = (&mut self.recorder, now) {
            focus::with_app(target, |name| {
                r.counts().edge(t, name, &self.engine, key, down)
            });
        }
        if !down {
            self.engine
                .recover_modifiers(vk, |k| unsafe { GetAsyncKeyState(k as i32) < 0 });
        }
        let paste = paste_edge(&self.engine, vk, down);
        if !self.control {
            if paste {
                self.enqueue(PendingOutput::PasteKey(target));
            }
            self.engine.observe(vk, down);
            return false;
        }
        let repeat = down && self.engine.down(vk);
        // A physical space key belongs to SpaceTome's existing number layer.
        // Still release keys already claimed before that layer was entered.
        let clip_edge = !down
            || (!self.engine.down(VK_SPACE)
                && (!self.engine.modes.split || !self.engine.down(VK_F13)));
        if let Some(stroke) = clip_edge
            .then(|| crate::clip::shortcut(target, vk, down, repeat))
            .flatten()
        {
            self.engine.observe(vk, down);
            if down && !repeat {
                self.input_epoch.fetch_add(1, Ordering::Relaxed);
            }
            // A registered chord must reach Windows to produce WM_HOTKEY.
            return stroke == crate::clip::Stroke::Consume;
        }
        let action = self.panel.edge(&mut self.engine, target, vk, down, repeat);
        if paste && action == Action::Pass {
            self.enqueue(PendingOutput::PasteKey(target));
        }
        if down && !(repeat && action == Action::Consume) {
            self.input_epoch.fetch_add(1, Ordering::Relaxed);
        }
        if let Action::Command(tool @ (Tool::PageUp | Tool::PageDown)) = action {
            let notes = self.notes.load(Ordering::Relaxed);
            let sent = unsafe {
                notes != 0
                    && IsIconic(notes) == 0
                    && IsWindowVisible(notes) != 0
                    && IsWindowEnabled(notes) != 0
                    && PostMessageW(
                        notes,
                        native::PAGE,
                        if tool == Tool::PageUp { usize::MAX } else { 1 },
                        0,
                    ) != 0
            };
            if sent {
                if let (Some(r), Some(g), Some(t)) = (&mut self.recorder, self.engine.gesture, now)
                {
                    r.counts().action(t, g);
                }
            }
            return true;
        }
        // Both recording states use the same authoritative executable check.
        // Only a completed delivery earns a restricted shortcut its action count.
        let mut deferred = None;
        if let (Some(r), Some(g), Some(t)) = (&mut self.recorder, self.engine.gesture, now) {
            if Binding::excluded_executable(action).is_some() {
                deferred = Some((t, g));
            } else {
                r.counts().action(t, g);
            }
        }
        if !down && matches!(vk, VK_LWIN | VK_RWIN) {
            let bit = if vk == VK_LWIN { 1 } else { 2 };
            if self.win_mask & bit != 0 {
                self.win_mask &= !bit;
                if self.win_mask == 0 {
                    self.opacity(0);
                }
                self.enqueue(PendingOutput::Mask(vk));
                return true;
            }
        }
        self.route_action(action, target, deferred)
    }
    fn enqueue(&mut self, item: PendingOutput) {
        self.pending.push_back(item);
        if self.pending.len() == 1 {
            self.wake_failed = unsafe { PostThreadMessageW(self.thread, DISPATCH, 0, 0) == 0 };
        }
    }

    // Only a pass-through key belongs to the foreground application. All
    // output work is queued until after Windows returns from the hook.
    fn route_action(
        &mut self,
        action: Action,
        target: HWND,
        count: Option<(Moment, Gesture)>,
    ) -> bool {
        match action {
            Action::Pass => return false,
            Action::Consume => {}
            Action::Command(tool) => self.host.send(Event::Command {
                tool,
                modes: self.engine.modes,
                request: crate::activation::View::tool(tool)
                    .map(|view| crate::activation::Request::new(view, target).toggle()),
            }),
            Action::Candidate => self.host.send(Event::Candidate {
                target,
                input_epoch: self.input_epoch.load(Ordering::Relaxed),
            }),
            Action::Pair(symbols) => self.host.send(Event::WrapSelection {
                target,
                input_epoch: self.input_epoch.load(Ordering::Relaxed),
                symbols,
            }),
            Action::Chord(_) | Action::Text(..) | Action::Backspace { .. } | Action::Stamp => {
                self.enqueue(PendingOutput::Send {
                    target,
                    action,
                    count,
                });
            }
        }
        true
    }
    fn opacity(&self, delta: i32) -> bool {
        let notes = self.notes.load(Ordering::Relaxed);
        notes != 0 && unsafe { PostMessageW(notes, native::OPACITY, delta as usize, 0) != 0 }
    }
    fn wheel(&mut self, point: POINT, delta: i32) -> bool {
        let notes = self.notes.load(Ordering::Relaxed);
        if !self.control
            || notes == 0
            || delta == 0
            || !self.engine.win()
            || self.engine.other_mods()
        {
            return false;
        }
        unsafe {
            if GetForegroundWindow() != notes
                || IsWindowEnabled(notes) == 0
                || GetAncestor(WindowFromPoint(point), GA_ROOT) != notes
                || !self.opacity(delta)
            {
                return false;
            }
        }
        self.win_mask |=
            u8::from(self.engine.down(VK_LWIN)) | (u8::from(self.engine.down(VK_RWIN)) << 1);
        true
    }
}
// Drive the desktop input path on the private test desktop, without installing
// a hook. A panel chord must never enqueue output for the foreground app.
#[cfg(test)]
pub(crate) fn panel_input(target: HWND) -> impl FnMut(u16, bool) -> bool {
    let (sender, events) = mpsc::channel();
    let mut state = HookState::new(
        HostSender { main: 0, sender },
        Modes::default(),
        Arc::default(),
        Arc::default(),
        None,
        true,
    );
    state.engine = Engine::for_split(Modes::default());
    move |vk, down| {
        let key = Physical {
            vk,
            scan: 0,
            extended: vk == VK_RCONTROL,
        };
        let handled = state.key(target, key, down);
        assert!(state.pending.is_empty() && events.try_recv().is_err());
        handled
    }
}
thread_local! {static HOOK_STATE:RefCell<Option<HookState>>=const{RefCell::new(None)};}

unsafe extern "system" fn keyboard(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n == HC_ACTION as i32 {
        Device::Keyboard.pulse();
        let k = &*(l as *const KBDLLHOOKSTRUCT);
        let down = k.flags & LLKHF_UP == 0;
        if HOOK_STATE.with(|cell| {
            let Ok(mut slot) = cell.try_borrow_mut() else {
                return false;
            };
            let Some(st) = slot.as_mut() else {
                return false;
            };
            if k.flags & LLKHF_INJECTED != 0 {
                if down {
                    if let Some(r) = st.recorder.as_mut() {
                        r.counts().injected(space_keys::now(), 1);
                    }
                }
                return false;
            }
            if k.vkCode == 0 || k.vkCode >= 255 || k.vkCode == 232 {
                return false;
            }
            st.key(
                GetForegroundWindow(),
                Physical {
                    vk: k.vkCode as u16,
                    scan: k.scanCode,
                    extended: k.flags & LLKHF_EXTENDED != 0,
                },
                down,
            )
        }) {
            return 1;
        }
    }
    CallNextHookEx(0, n, w, l)
}
unsafe extern "system" fn mouse(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n != HC_ACTION as i32 {
        return CallNextHookEx(0, n, w, l);
    }
    Device::Mouse.pulse();
    if matches!(
        w as u32,
        WM_MOUSEMOVE
            | WM_MOUSEHWHEEL
            | WM_MOUSEWHEEL
            | WM_LBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN
    ) {
        let m = &*(l as *const MSLLHOOKSTRUCT);
        crate::popup::observe(w as u32, m);
        if m.flags & LLMHF_INJECTED == 0
            && HOOK_STATE.with(|cell| {
                let Ok(mut state) = cell.try_borrow_mut() else {
                    return false;
                };
                let Some(st) = state.as_mut() else {
                    return false;
                };
                if let Some(r) = &mut st.recorder {
                    if w as u32 == WM_MOUSEMOVE {
                        r.motion(m.pt.x, m.pt.y);
                        return false;
                    }
                    let t = space_keys::now();
                    focus::with_app(GetForegroundWindow(), |app| {
                        let delta = m.mouseData as i32 >> 16;
                        match w as u32 {
                            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                                r.counts().wheel(t, app, delta as f64 / 120.0)
                            }
                            WM_LBUTTONDOWN => r.counts().click(t, app, 0),
                            WM_RBUTTONDOWN => r.counts().click(t, app, 1),
                            WM_MBUTTONDOWN => r.counts().click(t, app, 2),
                            WM_XBUTTONDOWN => {
                                r.counts().click(t, app, if delta == 1 { 3 } else { 4 })
                            }
                            _ => {}
                        }
                    });
                }
                if matches!(w as u32, WM_MOUSEMOVE | WM_MOUSEHWHEEL) {
                    return false;
                }
                if w as u32 == WM_MOUSEWHEEL {
                    return st.wheel(m.pt, m.mouseData as i32 >> 16);
                }
                st.input_epoch.fetch_add(1, Ordering::Relaxed);
                false
            })
        {
            return 1;
        }
    }
    CallNextHookEx(0, n, w, l)
}

fn emit(action: Action, target: HWND) -> Result<bool, String> {
    if !matches!(action, Action::Backspace { up: true })
        && (target == 0 || unsafe { GetForegroundWindow() } != target)
    {
        return Ok(false);
    }
    if Binding::excluded_executable(action).is_some() {
        let path = native::image(target).ok_or("无法判断前台应用，未发送该组合。")?;
        let file = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("无法确认前台应用名称。")?;
        if !Binding::allowed(action, file) || unsafe { GetForegroundWindow() } != target {
            return Ok(false);
        }
    }
    match action {
        Action::Backspace { up } => output::backspace(up),
        Action::Chord(keys) => output::chord(keys),
        Action::Text(s, left) => output::text(s, left),
        Action::Stamp => output::text(&native::stamp(), false),
        _ => return Ok(false),
    }?;
    if matches!(action, Action::Chord("Ctrl+V" | "Shift+Insert")) {
        crate::clip::system_paste(target, false);
    }
    Ok(true)
}
impl PendingOutput {
    fn deliver(
        self,
        send: impl FnOnce(Action, HWND) -> Result<bool, String>,
    ) -> Result<Option<(Moment, Gesture)>, String> {
        match self {
            Self::PasteKey(target) => {
                crate::clip::system_paste(target, true);
                Ok(None)
            }
            Self::Mask(vk) => output::mask_win(vk).map(|()| None),
            Self::Send {
                action,
                target,
                count,
            } => Ok(if send(action, target)? { count } else { None }),
        }
    }
}
// Never borrow the hook state across delivery. Output can synchronously
// reenter the hook. A single notification drains all queued requests, even
// if one failed. Preserve the order of masked Windows-key releases.
fn dispatch_output() {
    while let Some(item) = HOOK_STATE.with(|slot| slot.borrow_mut().as_mut()?.pending.pop_front()) {
        let outcome = item.deliver(emit);
        HOOK_STATE.with(|slot| {
            let mut slot = slot.borrow_mut();
            let Some(state) = slot.as_mut() else {
                return;
            };
            match outcome {
                Ok(Some((time, gesture))) => {
                    if let Some(r) = &mut state.recorder {
                        r.counts().action(time, gesture);
                    }
                }
                Err(error) => state.host.send(Event::Notice(error)),
                Ok(None) => {}
            }
        });
    }
}

fn reset_after_gap(device: Device) {
    let release = HOOK_STATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(state) = slot.as_mut() else {
            return false;
        };
        if let Some(recorder) = &mut state.recorder {
            match device {
                Device::Mouse => recorder.forget_position(),
                Device::Keyboard => recorder.forget_keyboard(),
            }
        }
        if device == Device::Mouse {
            return false;
        }
        state.input_epoch.fetch_add(1, Ordering::SeqCst);
        state.pending.clear();
        state.wake_failed = false;
        state.panel = Default::default();
        if state.win_mask != 0 {
            state.opacity(0);
            state.win_mask = 0;
        }
        state.engine.reset()
    });
    if release {
        let _ = output::backspace(true);
    }
}

unsafe fn run_input_loop(hooks: &mut Hooks) {
    let mut message: MSG = zeroed();
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        // A full Windows message queue already has wakeups. Drain on the
        // next one if the explicit notification could not be posted.
        if message.message == DISPATCH
            || HOOK_STATE.with(|slot| {
                slot.borrow_mut()
                    .as_mut()
                    .is_some_and(|s| std::mem::take(&mut s.wake_failed))
            })
        {
            dispatch_output();
            if message.message == DISPATCH {
                continue;
            }
        }
        match message.message {
            CHECK => hooks.check(message.wParam as u8),
            DRAIN => HOOK_STATE.with(|slot| {
                if let Some(recorder) = slot
                    .borrow_mut()
                    .as_mut()
                    .and_then(|state| state.recorder.as_mut())
                {
                    recorder.checkpoint();
                }
            }),
            _ => {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

pub struct InputThread {
    companions: Option<windows::Watch>,
    thread: u32,
    pub(crate) checkpoint: Option<Checkpoint>,
    worker: Option<JoinHandle<SaveResult>>,
    events: mpsc::Receiver<Event>,
    focus: Option<focus::Watch>,
    activity: u8,
}
impl InputThread {
    pub fn recording(&self) -> bool {
        self.checkpoint.is_some() && !self.finished()
    }
    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }
    pub fn next_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    pub fn observe_device(&mut self, message: &MSG) {
        self.activity = health::merge_activity(self.activity, health::activity(message));
    }

    pub fn notes_changed(&mut self) {
        if let Some(watch) = &mut self.companions {
            watch.refresh_notes();
        }
    }

    pub fn check_companions(&mut self) -> bool {
        self.companions
            .as_mut()
            .is_some_and(windows::Watch::conflict)
    }

    pub fn check_health(&mut self) {
        if unsafe { PostThreadMessageW(self.thread, CHECK, self.activity as usize, 0) } != 0 {
            self.activity = 0;
        }
        if let Some(focus) = &mut self.focus {
            focus.refresh();
        }
    }

    pub fn start(
        main: HWND,
        modes: Modes,
        input_epoch: Arc<AtomicU64>,
        control: bool,
    ) -> Result<Self, String> {
        Self::start_with(main, modes, input_epoch, control, |thread, host| {
            if !space_storage::daily_mode() || crate::space_input::paused() {
                return None;
            }
            Recorder::start(space_storage::profile(), thread, host.clone())
                .inspect_err(|_| host.alert("键迹记录未能启动，请检查资料目录并重载。"))
                .ok()
        })
    }

    fn start_with(
        main: HWND,
        modes: Modes,
        input_epoch: Arc<AtomicU64>,
        control: bool,
        record: impl FnOnce(u32, &HostSender) -> Option<Recorder> + Send + 'static,
    ) -> Result<Self, String> {
        let focus = space_storage::daily_mode().then(focus::Watch::start);
        let (tx, rx) = mpsc::channel();
        let (started, ready) = mpsc::sync_channel(1);
        let companions = control.then(windows::Watch::start);
        let notes_window = companions
            .as_ref()
            .map(|w| w.notes.clone())
            .unwrap_or_default();
        let host = HostSender { main, sender: tx };
        let worker = thread::Builder::new()
            .name("shortcut-dispatch".into())
            .spawn(move || unsafe {
                let thread = GetCurrentThreadId();
                let mut msg: MSG = zeroed();
                PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);
                let recorder = record(thread, &host);
                let checkpoint = recorder.as_ref().map(|r| r.checkpoint_request.clone());
                if !control && checkpoint.is_none() {
                    let _ = started.send(Err("键迹记录未能启动，请检查资料目录并重载。".into()));
                    return Ok(());
                }
                let mut hooks = match Hooks::install(host.clone()) {
                    Ok(hooks) => hooks,
                    Err(reason) => {
                        let _ = started.send(Err(reason));
                        return Ok(());
                    }
                };
                HOOK_STATE.with(|slot| {
                    *slot.borrow_mut() = Some(HookState::new(
                        host,
                        modes,
                        input_epoch,
                        notes_window,
                        recorder,
                        control,
                    ))
                });
                if started.send(Ok((thread, checkpoint))).is_ok() {
                    run_input_loop(&mut hooks);
                }
                drop(hooks);
                if let Some(mut state) = HOOK_STATE.with(|slot| slot.borrow_mut().take()) {
                    if state.engine.reset() {
                        let _ = output::backspace(true);
                    }
                    if state.win_mask != 0 {
                        state.opacity(0);
                    }
                    if let Some(recorder) = &mut state.recorder {
                        return recorder.stop();
                    }
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        let (thread, checkpoint) = ready.recv().map_err(|e| e.to_string())??;
        Ok(Self {
            companions,
            thread,
            checkpoint,
            worker: Some(worker),
            events: rx,
            activity: 0,
            focus,
        })
    }
    pub fn stop(&mut self) -> SaveResult {
        if let Some(worker) = self.worker.take() {
            if !worker.is_finished() {
                unsafe {
                    PostThreadMessageW(self.thread, WM_QUIT, 0, 0);
                }
            }
            return worker
                .join()
                .unwrap_or(Err("输入线程意外结束，最后一批计数可能未保存。"));
        }
        Ok(())
    }
}
#[test]
fn clipboard_shortcuts_split_backspace_includes_the_first_and_every_repeat() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_F14, VK_F15};

    for split in [false, true] {
        let (sender, _rx) = mpsc::channel();
        let mut input = HookState::new(
            HostSender { main: 0, sender },
            Modes {
                split,
                ..Default::default()
            },
            Arc::default(),
            Arc::default(),
            None,
            true,
        );
        for vk in [VK_F15, VK_F14] {
            for down in [true, true, true, false] {
                let key = Physical {
                    vk,
                    scan: 0,
                    extended: false,
                };
                assert_eq!(input.key(0, key, down), split);
                if split {
                    assert!(matches!(
                        input.pending.pop_front(),
                        Some(PendingOutput::Send { action: Action::Backspace { up }, .. }) if up != down
                    ));
                }
                assert!(input.pending.is_empty());
            }
        }
    }
}

#[test]
fn recording_without_control_never_captures_input() {
    let (sender, events) = mpsc::channel();
    let mut state = HookState::new(
        HostSender { main: 0, sender },
        Modes {
            split: true,
            word: true,
            third: true,
        },
        Arc::new(AtomicU64::new(0)),
        Arc::new(AtomicIsize::new(0)),
        None,
        false,
    );
    for chord in [
        &[0x20, 0x4a][..],
        &[0x20, 0x72],
        &[0x7c, 0x47],
        &[0x7d],
        &[0x7e],
        &[0x5b, 0x20],
        &[0xa2, 0x41],
    ] {
        for (&vk, down) in chord
            .iter()
            .map(|k| (k, true))
            .chain(chord.iter().rev().map(|k| (k, false)))
        {
            assert!(!state.key(
                0,
                Physical {
                    vk,
                    scan: 0,
                    extended: false
                },
                down
            ));
            assert_eq!(state.engine.down(vk), down);
            assert!(!state.engine.prefix());
            assert!(state.pending.is_empty());
        }
    }
    assert_eq!(state.input_epoch.load(Ordering::SeqCst), 0);
    assert!(events.try_recv().is_err());
}

impl Drop for InputThread {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[test]
fn excluded_or_stale_targets_never_count() {
    let time = Moment {
        date: 20240101,
        hour: 3,
        ms: 0,
    };
    let hit = Gesture {
        id: 1,
        side: 1,
        binding: "V",
    };
    let item = || PendingOutput::Send {
        target: 1,
        action: Action::Chord("Ctrl+V"),
        count: Some((time, hit)),
    };
    for (exe, expected) in [("PotPlayerMini64.exe", false), ("fixture.exe", true)] {
        let actual = item().deliver(|a, _| Ok(Binding::allowed(a, exe))).unwrap();
        assert_eq!(actual.is_some(), expected);
    }
    assert!(item().deliver(|_, _| Ok(false)).unwrap().is_none());
    assert!(item().deliver(|_, _| Err("offline".into())).is_err());
}
#[test]
fn failed_recorder_cannot_leave_idle_hooks() {
    assert!(InputThread::start_with(
        0,
        Default::default(),
        Arc::new(AtomicU64::new(0)),
        false,
        |_, _| None
    )
    .is_err());
}
