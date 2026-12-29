//! Input-thread boundary. No window queries, settings reads or file work on
//! the hook. An editor generation makes a delayed release harmless after a
//! switch of query, result page, foreground window or IME composition.
use super::prefs::Shortcut;
use space_core::engine::{Action, Engine};
use std::sync::atomic::{
    AtomicBool, AtomicIsize, AtomicU32, AtomicUsize,
    Ordering::{Acquire, Release},
};
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub(super) const CHORD: u32 = WM_APP + 317;
pub(super) const HOLD: u32 = WM_APP + 318;
pub(super) const PREFIX_SPACE: u32 = WM_APP + 320;
pub(super) const CAPTURE: u32 = WM_APP + 308;
// Bit m in slot vk enables modifier mask m + Space + vk. Slot zero
// collects the prefixes. The hook never reads configuration or locks.
static CHORDS: [AtomicU32; 124] = [const { AtomicU32::new(0) }; 124];
pub(super) fn chords(keys: impl Iterator<Item = Shortcut>) {
    let mut mask = [0u32; 124];
    for k in keys.filter(|k| k.mods > super::prefs::SPACE) {
        let bit = 1 << (k.mods & 7);
        mask[0] |= bit;
        mask[k.key_code as usize] |= bit;
    }
    for (entry, m) in CHORDS.iter().zip(mask) {
        entry.store(m, Release);
    }
}
struct SpacePress {
    target: HWND,
    window: HWND,
    space: u16,
    recording: bool,
    route: SpaceRoute,
}
#[derive(Clone, Copy)]
enum SpaceRoute {
    Pending,
    System,
    Chord { mods: u32, short: bool },
}
impl SpacePress {
    // A pending space and the modifier can arrive in either order. Only
    // combinations owned by the input engine wait here for the final key.
    fn resolve(&mut self, mods: u32, editor: bool, numbers: bool) {
        if !(1..=7).contains(&mods) {
            return;
        }
        // Adding a modifier can complete a more specific chord. Releasing
        // one must never turn a completed chord into a different binding.
        if let SpaceRoute::Chord { mods: held, .. } = self.route {
            if mods & held != held || mods == held {
                return;
            }
        }
        let short = self.recording
            || SPACE_MODS.load(Acquire) == mods
            || EXTRA.load(Acquire) & (1 << mods) != 0
            || editor && LOCAL_SPACES.load(Acquire) & (1 << mods) != 0;
        let shared = CHORDS[0].load(Acquire) & (1 << mods) != 0;
        if self.recording
            || shared
            || short && (numbers || super::prefs::key(mods, 32).input_fallback())
        {
            self.route = SpaceRoute::Chord { mods, short };
        } else if short && self.pending() {
            self.route = SpaceRoute::System;
        }
        if self.recording {
            unsafe {
                PostMessageW(self.window, HOLD, mods as usize, 0);
            }
        }
    }

    fn pending(&self) -> bool {
        !matches!(self.route, SpaceRoute::Chord { .. })
    }

    fn current(&self, target: HWND) -> bool {
        target == self.target
            && self.window == WINDOW.load(Acquire)
            && self.recording == (target == self.window && RECORDING.load(Acquire))
    }

    // Space release must still reach Engine::edge to clear its physical
    // state. Only a matching third key ends processing on this edge.
    fn finish(self, engine: &mut Engine, target: HWND, vk: u16) -> bool {
        let SpaceRoute::Chord { mods, short } = self.route else {
            return false;
        };
        if !engine.prefix() {
            return false;
        }
        if vk == self.space {
            if short {
                engine.claim_panel_chord(vk);
                self.send(mods, 32, target);
            }
        } else if engine.modifiers() == mods
            && matches!(vk,48..=57|65..=90|112..=123)
            && (self.recording || CHORDS[vk as usize].load(Acquire) & (1 << mods) != 0)
        {
            engine.claim_panel_chord(vk);
            self.send(mods | super::prefs::SPACE, vk, target);
            return true;
        } else if short {
            engine.claim_panel_chord(self.space);
        }
        false
    }

    fn send(&self, mods: u32, key: u16, target: HWND) {
        // A completed launcher tap is the only chord carrying a trace. Never
        // record unrelated keys, keyboard configuration or a partial gesture.
        let trace = (!self.recording && key == 32 && SPACE_MODS.load(Acquire) == mods)
            .then(|| crate::activation::Trace::start(crate::activation::PANEL));
        if !self.current(target) {
            if let Some(t) = trace {
                t.mark("按键期间窗口变化");
            }
            return;
        }
        let ticket = trace.map_or(0, |t| t.0 as usize);
        let posted = unsafe {
            PostMessageW(
                self.window,
                if self.recording { CAPTURE } else { CHORD },
                mods as usize | (ticket << 8),
                key as isize,
            ) != 0
        };
        if !posted {
            if let Some(t) = trace {
                t.mark("请求投递失败");
            }
        }
    }
}
pub(super) const CHOOSE: u32 = WM_APP + 302;
pub(super) const LAYER: u32 = WM_APP + 319;
// Two prefix masks and one delay, published as a single snapshot. A digit
// addresses a slot in group 0 (recent/results) or group 1 (pinned).
static PICKS: AtomicU32 = AtomicU32::new(16 | 180 << 16);
pub(super) fn numbers(masks: [u32; 2], delay: u32) {
    PICKS.store(masks[0] | (masks[1] << 8) | (delay << 16), Release);
}
fn slot(map: u32, mods: u32) -> Option<usize> {
    (0..2).find(|i| (map >> (*i * 8)) & 255 == (mods | super::prefs::SPACE))
}

struct NumberPress {
    window: HWND,
    generation: usize,
    map: u32,
    started: Instant,
    active: Option<usize>,
    armed: bool,
}
impl NumberPress {
    fn current(&self, target: HWND) -> bool {
        self.window == target
            && target == WINDOW.load(Acquire)
            && self.generation == EDITOR.load(Acquire)
    }
    fn notify(&self, slot: Option<usize>) {
        unsafe {
            PostMessageW(
                self.window,
                LAYER,
                slot.map_or(0, |i| i + 1),
                self.generation as isize,
            );
        }
    }
    fn long(&self) -> bool {
        self.armed && self.started.elapsed().as_millis() >= (self.map >> 16) as u128
    }
}

// Only the foreground digit editor can take these events. The generation
// rejects a late release or key press queued for a different row.
static PREFIX_EDITOR: AtomicUsize = AtomicUsize::new(0);
pub(super) fn prefix_editor(generation: usize) {
    PREFIX_EDITOR.store(generation, Release);
}
static RECORDING: AtomicBool = AtomicBool::new(false);
pub(super) fn recording(value: bool) {
    RECORDING.store(value, Release);
}
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static LAUNCH_FN: AtomicU32 = AtomicU32::new(0);
static EXTRA: AtomicU32 = AtomicU32::new(0);
static LOCAL_SPACES: AtomicU32 = AtomicU32::new(0);
pub(super) fn extra_spaces(
    global: impl Iterator<Item = Shortcut>,
    local: impl Iterator<Item = Shortcut>,
) {
    fn mask(keys: impl Iterator<Item = Shortcut>) -> u32 {
        keys.filter(|k| k.key_code == 32)
            .fold(0, |bits, k| bits | (1 << k.mods))
    }
    EXTRA.store(mask(global), Release);
    LOCAL_SPACES.store(mask(local), Release);
}
static SPACE_MODS: AtomicU32 = AtomicU32::new(0);

// Let Windows see a real registered Ctrl+Space down. The OS notification is
// only an acknowledgement: release/third-key handling still owns the action.
// Low byte = actual registration token, high bytes = pending acknowledgements.
// A missing OS notification cannot delay a tap or consume a different binding.
static NATIVE_CTRL: AtomicU32 = AtomicU32::new(0);
pub(super) fn native_ctrl(token: u32) {
    if NATIVE_CTRL.load(Acquire) & 255 != token {
        NATIVE_CTRL.store(token, Release);
    }
}
fn hand_off_ctrl() -> bool {
    NATIVE_CTRL
        .try_update(Release, Acquire, |n| {
            if n & 255 == 0 || n >> 8 >= 8 {
                None
            } else {
                Some(n + 256)
            }
        })
        .is_ok()
}
pub(super) fn acknowledged(token: i32, lp: isize) -> bool {
    token > 0
        && lp as u32 & 0xffff_000f == (32 << 16 | 2)
        && NATIVE_CTRL
            .try_update(Release, Acquire, |n| {
                (n & 255 == token as u32 && n >= 256).then(|| n - 256)
            })
            .is_ok()
}
// Keep panel numbers isolated from normal SpaceTome shortcuts while the
// IME owns the edit, without choosing any result until composition ends.
pub(super) const IME: usize = usize::MAX;
static EDITOR: AtomicUsize = AtomicUsize::new(0);

pub(super) fn bind(h: HWND, key: Option<Shortcut>) {
    if h != 0 {
        WINDOW.store(h, Release);
    }
    LAUNCH_FN.store(
        key.filter(|k| k.mods == super::prefs::SPACE)
            .map_or(0, |k| k.key_code),
        Release,
    );
    SPACE_MODS.store(
        key.filter(|s| s.key_code == 32).map_or(0, |s| s.mods),
        Release,
    );
    if h == 0 {
        native_ctrl(0);
        WINDOW.store(0, Release);
    }
}
pub(super) fn editor(generation: usize) {
    EDITOR.store(generation, Release)
}
pub(super) fn digit(vk: u16) -> Option<usize> {
    match vk {
        0x30..=0x39 | 0x60..=0x69 => Some(((vk as usize & 15) + 9) % 10),
        _ => None,
    }
}
#[derive(Default)]
pub(crate) struct Keys {
    space: Option<SpacePress>,
    number: Option<NumberPress>,
    used: bool,
    native_space: bool,
}
impl Keys {
    pub(crate) fn edge(
        &mut self,
        engine: &mut Engine,
        target: HWND,
        vk: u16,
        down: bool,
        repeat: bool,
    ) -> Action {
        // Keep both sides of the physical event balanced even when a third
        // key consumed the prefix. Still run the normal release state machine.
        let forward_up = vk == 32 && !down && std::mem::take(&mut self.native_space);
        let action = self.route(engine, target, vk, down, repeat);
        if forward_up {
            Action::Pass
        } else {
            action
        }
    }

    fn route(
        &mut self,
        engine: &mut Engine,
        target: HWND,
        vk: u16,
        down: bool,
        repeat: bool,
    ) -> Action {
        let window = WINDOW.load(Acquire);
        let recording = target != 0 && window == target && RECORDING.load(Acquire);
        let is_space = vk == 32 || vk == 124 && engine.modes.split;
        let right_down = engine.modes.split && engine.down(124);
        let modifier = matches!(vk,16..=18|160..=165);
        let generation = EDITOR.load(Acquire);
        let focused = target != 0 && window == target && generation != 0 && !recording;
        let editor = focused && generation != IME;
        let map = PICKS.load(Acquire);
        if !engine.down(32) && !right_down {
            self.used = false;
        }
        if target != 0 && window == target && (is_space || digit(vk).is_some()) {
            let draft = PREFIX_EDITOR.load(Acquire);
            if draft != 0 && !engine.win() {
                if down && !repeat {
                    self.space = None;
                    self.number = None;
                    engine.claim_panel_chord(vk);
                    if is_space {
                        unsafe {
                            PostMessageW(
                                window,
                                PREFIX_SPACE,
                                (engine.modifiers() | super::prefs::SPACE) as _,
                                draft as _,
                            );
                        }
                    }
                    return Action::Consume;
                }
                if !down
                    && is_space
                    && !(if vk == 32 {
                        right_down
                    } else {
                        engine.down(32)
                    })
                {
                    unsafe {
                        PostMessageW(window, PREFIX_SPACE, 0, draft as _);
                    }
                }
                return engine.edge(vk, down);
            }
        }
        if down && !repeat && is_space {
            self.space = None;
            let mods = engine.modifiers();
            let group = slot(map, mods);
            let local = editor && group.is_some();
            if let Some(old) = self.number.take() {
                old.notify(None);
            }
            if editor && (local || mods == 0 && map & 0x1010 != 0) && !self.used {
                let press = NumberPress {
                    window,
                    generation,
                    map,
                    started: Instant::now(),
                    active: group,
                    armed: local,
                };
                press.notify(group);
                self.number = Some(press);
            }
            let action = engine.edge(vk, true);
            if window != 0 && engine.prefix() && !engine.win() {
                let mut press = SpacePress {
                    target,
                    window,
                    space: vk,
                    recording,
                    route: SpaceRoute::Pending,
                };
                press.resolve(mods, editor, local);
                if matches!(press.route, SpaceRoute::System)
                    && vk == 32
                    && engine.claim_launcher_space(mods)
                {
                    // Only a fresh physical space can be handed to Windows.
                    return Action::Pass;
                }
                self.space = Some(press);
                if vk == 32
                    && mods == 2
                    && target != 0
                    && target != window
                    && !right_down
                    && action == Action::Consume
                    && SPACE_MODS.load(Acquire) == 2
                    && hand_off_ctrl()
                {
                    self.native_space = true;
                    return Action::Pass;
                }
            }
            return action;
        }
        // Capture a digit before the generic third-key handler. A completed
        // choice owns both releases even if launching it changes foreground.
        if down && self.used && digit(vk).is_some() && !repeat {
            engine.claim_panel_chord(vk);
            return Action::Consume;
        }
        if let Some(press) = &self.number {
            if !press.current(target) || !down && is_space {
                let press = self.number.take().unwrap();
                press.notify(None);
                if !press.current(target) || press.long() {
                    self.space = None;
                    if engine.prefix() {
                        engine.claim_panel_chord(if engine.down(32) { 32 } else { 124 });
                    }
                }
            } else if down && !repeat && !modifier && !is_space {
                let press = self.number.take().unwrap();
                press.notify(None);
                if vk == 27 && engine.prefix() {
                    self.space = None;
                    self.used = true;
                    engine.claim_panel_chord(vk);
                    return Action::Consume;
                }
                if let (Some(i), Some(group)) = (digit(vk), slot(press.map, engine.modifiers())) {
                    if engine.claim_panel_number(vk) {
                        self.used = true;
                        self.space = None;
                        unsafe {
                            PostMessageW(window, CHOOSE, i + 10 * group, generation as isize);
                        }
                        return Action::Consume;
                    }
                }
            }
        }
        if let Some(press) = &self.space {
            let released = !down && vk == press.space;
            let next = down && !is_space && !modifier && (!repeat || press.pending());
            if (released || next) && self.space.take().unwrap().finish(engine, target, vk) {
                return Action::Consume;
            }
        }
        // Empty, disabled or IME-owned selections must never fall through
        // to the normal Space+6 (timestamp), Space+7/8, etc.
        if focused
            && down
            && digit(vk).is_some()
            && engine.prefix()
            && (engine.modifiers() == 0
                || generation == IME
                || slot(map, engine.modifiers()).is_some())
            && engine.claim_panel_number(vk)
        {
            self.space = None;
            return Action::Consume;
        }
        if down && (112..=123).contains(&vk) {
            if RECORDING.load(Acquire)
                && target != 0
                && target == WINDOW.load(Acquire)
                && engine.forward_recorded_function(vk)
            {
                return Action::Pass;
            }
            let launch = LAUNCH_FN.load(Acquire);
            let window = WINDOW.load(Acquire);
            if window != 0 && launch == vk as u32 && engine.claim_panel_function(vk) {
                if !repeat {
                    unsafe {
                        PostMessageW(
                            window,
                            windows_sys::Win32::UI::WindowsAndMessaging::WM_HOTKEY,
                            33,
                            0,
                        );
                    }
                }
                return Action::Consume;
            }
            engine.functions = crate::host::FUNCTIONS.get();
        }
        let action = engine.edge(vk, down);
        if modifier && !repeat {
            let mods = engine.modifiers();
            if let Some(press) = &mut self.space {
                if down && engine.prefix() && press.current(target) {
                    press.resolve(mods, editor, editor && slot(map, mods).is_some());
                } else if press.pending() {
                    self.space = None;
                }
            }
            if let Some(press) = &mut self.number {
                let active = slot(press.map, mods);
                if active != press.active {
                    press.active = active;
                    if active.is_some() && !press.armed {
                        press.armed = true;
                        press.started = Instant::now();
                    }
                    press.notify(active);
                }
            }
        }
        action
    }
}
