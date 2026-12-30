//! Input-thread boundary. No window queries, settings reads or file work on
//! the hook. An editor generation makes a delayed release harmless after a
//! switch of query, result page, foreground window or IME composition.
use super::prefs::Shortcut;
use crate::activation::{Posted, Request, RequestSlot, Stamp, View};
use space_core::engine::{Action, Engine};
use std::sync::atomic::{
    AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicUsize,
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
// collects the prefixes. The hook never loads settings or waits on the UI.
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
    origin: Stamp,
    generation: u32,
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
        if self.recording || shared || short && numbers {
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

    // Whether release has an owner is fixed by the current mapping. A
    // number hint appearing while this chord is held cannot revoke it.
    fn bound_release(&self) -> bool {
        matches!(self.route, SpaceRoute::Chord { short: true, .. })
    }

    fn pending(&self) -> bool {
        !matches!(self.route, SpaceRoute::Chord { .. })
    }

    fn current(&self, target: HWND) -> bool {
        self.origin.matches(target)
            && self.generation == GENERATION.load(Acquire)
            && self.window == WINDOW.load(Acquire)
            && self.recording == (target == self.window && RECORDING.load(Acquire))
    }

    // Space release must still reach Engine::edge to clear its physical
    // state. Only a matching third key ends processing on this edge.
    fn finish(&self, engine: &mut Engine, target: HWND, vk: u16) -> bool {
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
            // Leave the unbound key to its normal destination. This is a
            // cancelled prefix, not an unsuccessful window activation.
            engine.claim_panel_chord(self.space);
            if !self.recording && self.window != self.origin.target {
                crate::activation::Trace::start(View::Shortcut).mark("其他按键取消短按");
            }
        }
        false
    }

    fn send(&self, mods: u32, key: u16, target: HWND) {
        if self.recording {
            if self.current(target) {
                unsafe {
                    PostMessageW(self.window, CAPTURE, mods as usize, key as isize);
                }
            }
            return;
        }
        let request =
            Request::from_trace(crate::activation::Trace::start(View::Shortcut), self.origin);
        if !self.current(target) {
            request.trace.mark("按键期间窗口或映射变化");
            return;
        }
        post(self.window, mods, key, self.generation, request);
    }
}

static GENERATION: AtomicU32 = AtomicU32::new(1);
static QUEUE: Posted<(u32, u32, u16)> = Posted::new();

fn post(window: HWND, mods: u32, key: u16, generation: u32, request: Request) {
    let binding = (generation, mods, key);
    let Some(ticket) = QUEUE.put(request.toggle(), binding) else {
        return;
    };
    if unsafe { PostMessageW(window, CHORD, mods as usize | (ticket << 8), key as isize) } == 0 {
        QUEUE.discard(ticket);
        request.trace.mark("请求投递失败");
    }
}

pub(super) fn receive(wp: usize, lp: isize) -> Option<Request> {
    let key = u8::try_from(lp).ok()?;
    let binding = (GENERATION.load(Acquire), wp as u32 & 255, u16::from(key));
    QUEUE.take(wp >> 8, binding)
}

// The noninteractive host has neither a global keyboard hook nor native
// registrations. Drive the real reducer after a restart without simulating
// system input or admitting an unticketed CHORD. No key leaves this process.
pub(super) const FIXTURE_EDGE: u32 = WM_APP + 622;
pub(super) fn fixture_edge(h: HWND, key: usize, down: isize) -> isize {
    if !space_storage::isolated_station() || !(1..=254).contains(&key) || !matches!(down, 0 | 1) {
        return 0;
    }
    thread_local! {
        static INPUT: std::cell::RefCell<(Keys, Engine)> =
            std::cell::RefCell::new((Keys::default(), Engine::new(Default::default())));
    }
    let active = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() };
    let target = if space_platform::activation::visible(h) {
        h
    } else {
        active
    };
    INPUT.with(|input| {
        let Ok(mut value) = input.try_borrow_mut() else {
            return 0;
        };
        let (keys, engine) = &mut *value;
        let repeat = down == 1 && engine.down(key as u16);
        let action = keys.edge(engine, target, key as u16, down == 1, repeat);
        if matches!(action, Action::Command(space_core::engine::Tool::Snippets)) {
            Request::new(View::Clip, target).toggle().deliver(|| {
                if crate::shortcuts::routing::allowed(target, None) {
                    unsafe {
                        crate::frame::queue(crate::commands::SNIPPETS);
                    }
                }
            });
        }
        1
    })
}

pub(super) const CHOOSE: u32 = WM_APP + 302;
pub(super) const LAYER: u32 = WM_APP + 319;
// Publish the two digit prefixes, hint delay (80..600 ms) and the plain
// tap action together. A home tap does not depend on the digit bindings.
const OPEN_SELECTED: u32 = 1 << 31;
static PICKS: AtomicU32 = AtomicU32::new(16 | 180 << 16);
pub(super) fn numbers(masks: [u32; 2], delay: u32, confirm: bool) {
    let map = masks[0] | (masks[1] << 8) | (delay << 16);
    PICKS.store(if confirm { map | OPEN_SELECTED } else { map }, Release);
}
fn slot(map: u32, mods: u32) -> Option<usize> {
    (0..2).find(|i| (map >> (*i * 8)) & 255 == (mods | super::prefs::SPACE))
}

// A released tap belongs only to the originating edit. Keep it separate
// from window activation and never convert it into a synthetic Enter.
pub(super) const CONFIRM: u32 = WM_APP + 327;
#[derive(Clone, Copy)]
struct Tap {
    id: usize,
    origin: Stamp,
    generation: usize,
    third: bool,
}
static TAP: RequestSlot<Tap> = RequestSlot::new();
static NEXT_TAP: AtomicUsize = AtomicUsize::new(1);
fn post_tap(origin: Stamp, generation: usize, third: bool) {
    let id = NEXT_TAP.fetch_add(1, Release);
    let tap = Tap {
        id,
        origin,
        generation,
        third,
    };
    if TAP.offer(tap).is_ok()
        && unsafe { PostMessageW(origin.target, CONFIRM, id, generation as isize) } == 0
    {
        TAP.discard_if(|tap| tap.id == id);
    }
}
pub(super) fn take_tap(h: HWND, id: usize, generation: usize) -> Option<bool> {
    let tap = TAP.take_if(|tap| tap.id == id && tap.generation == generation)?;
    (tap.origin.matches(h) && EDITOR.load(Acquire) == generation).then_some(tap.third)
}

struct NumberPress {
    window: HWND,
    generation: usize,
    map: u32,
    started: Instant,
    active: Option<usize>,
    armed: bool,
    confirm: bool,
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
    fn suppress_space_tap(&self) -> bool {
        let delay = (self.map & !OPEN_SELECTED) >> 16;
        (self.armed || self.confirm) && self.started.elapsed().as_millis() >= u128::from(delay)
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

// One owner per registered prefix. The low-level engine resolves the tap,
// the third key or cancellation. Windows can grant foreground eligibility
// on the real physical down, but that notification never commits a second
// action. No pending counter can outlive a missed notification or a rebind.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static NATIVE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn control(enabled: bool) {
    ACTIVE.store(enabled, Release);
    GENERATION.fetch_add(1, Release);
}
pub(super) fn registrations(keys: impl Iterator<Item = (u32, i32)>) {
    let mut slots = 0u64;
    for (mods, token) in keys {
        if (1..=7).contains(&mods) && (1..=32).contains(&token) {
            slots |= (token as u64) << (8 * mods);
        }
    }
    NATIVE.store(slots, Release);
}
fn managed(mods: u32) -> i32 {
    if !ACTIVE.load(Acquire)
        || !(1..=7).contains(&mods)
        || CHORDS[0].load(Acquire) & (1 << mods) == 0
    {
        return 0;
    }
    ((NATIVE.load(Acquire) >> (8 * mods)) & 255) as i32
}
pub(super) fn acknowledged(token: i32, lp: isize) -> bool {
    let key = lp as u32;
    token > 0 && key >> 16 == 32 && managed(key & 15) == token
}
// Keep panel numbers isolated from normal SpaceTome shortcuts while the
// IME owns the edit, without choosing any result until composition ends.
pub(super) const IME: usize = usize::MAX;
static EDITOR: AtomicUsize = AtomicUsize::new(0);

pub(super) fn bind(h: HWND, key: Option<Shortcut>) {
    GENERATION.fetch_add(1, Release);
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
        registrations(std::iter::empty());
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
            let confirm = mods == 0 && map & OPEN_SELECTED != 0 && !engine.down(32) && !right_down;
            if editor && (local || mods == 0 && map & 0x1010 != 0 || confirm) && !self.used {
                let press = NumberPress {
                    window,
                    generation,
                    map,
                    started: Instant::now(),
                    active: group,
                    armed: local,
                    confirm,
                };
                press.notify(group);
                self.number = Some(press);
            }
            let action = engine.edge(vk, true);
            if window != 0 && engine.prefix() && !engine.win() {
                let mut press = SpacePress {
                    origin: Stamp::at(target),
                    generation: GENERATION.load(Acquire),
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
                    && target != 0
                    && target != window
                    && !right_down
                    && action == Action::Consume
                    && managed(mods) != 0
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
        let mut tap = None;
        if let Some(press) = &self.number {
            if !press.current(target) || !down && is_space {
                let press = self.number.take().unwrap();
                press.notify(None);
                // The delay only distinguishes a plain space tap from viewing
                // numbers. A real binding waits for a choice, a third key,
                // cancellation or release, independent of the hint timer.
                let bound = self.space.as_ref().is_some_and(SpacePress::bound_release);
                if !press.current(target) || (!bound && press.suppress_space_tap()) {
                    self.space = None;
                    if engine.prefix() {
                        engine.claim_panel_chord(if engine.down(32) { 32 } else { 124 });
                    }
                } else if press.confirm && !bound {
                    if let Some(space) = &self.space {
                        if space.space == vk
                            && space.current(target)
                            && matches!(space.route, SpaceRoute::Pending)
                        {
                            tap = Some((space.origin, press.generation));
                        } else if engine.prefix() {
                            engine.claim_panel_chord(vk);
                        }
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
        // A function mapping uses the same initial target as a third key.
        // Do not silently restart a pending gesture on a different window.
        let mut prefix = None;
        if let Some(press) = &self.space {
            let released = !down && vk == press.space;
            let next = down && !is_space && !modifier && (!repeat || press.pending());
            if released || next {
                let press = self.space.take().unwrap();
                if press.finish(engine, target, vk) {
                    return Action::Consume;
                }
                if next {
                    prefix = Some(press);
                }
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
                    if let Some(press) = prefix {
                        press.send(super::prefs::SPACE, vk, target);
                    } else {
                        post(
                            window,
                            super::prefs::SPACE,
                            vk,
                            GENERATION.load(Acquire),
                            Request::new(View::Panel, target),
                        );
                    }
                }
                return Action::Consume;
            }
            engine.functions = crate::host::FUNCTIONS.get();
        }
        let action = engine.edge(vk, down);
        if let Some((origin, generation)) = tap {
            // Let the engine balance the physical release and decide whether
            // the tap survived a captured prefix before giving it to the UI.
            if matches!(action, Action::Chord("Space") | Action::Candidate) {
                post_tap(origin, generation, action == Action::Candidate);
                return Action::Consume;
            }
        }
        if let (Some(press), Action::Command(tool)) = (prefix, action) {
            if !press.current(target) {
                if let Some(view) = View::tool(tool) {
                    crate::activation::Trace::start(view).mark("按键期间窗口或映射变化");
                    return Action::Consume;
                }
            }
        }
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
                press.confirm = false;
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
