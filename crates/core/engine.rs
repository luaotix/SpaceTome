//! Keyboard state is transient. Never record key order or selection text.
use crate::{bindings::BINDINGS, function_keys::FunctionKeys};
use serde::{Deserialize, Serialize};
// Virtual-key numbers form the input vocabulary of the engine. No Win32
// types or APIs are needed to replay these events.
const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;
const VK_SPACE: u16 = 0x20;
const VK_A: u16 = b'A' as u16;
const VK_D: u16 = b'D' as u16;
const VK_S: u16 = b'S' as u16;
const VK_LWIN: u16 = 0x5B;
const VK_RWIN: u16 = 0x5C;
const VK_F13: u16 = 0x7C;
const VK_F14: u16 = 0x7D;
const VK_F15: u16 = 0x7E;
const VK_LSHIFT: u16 = 0xA0;
const VK_RSHIFT: u16 = 0xA1;
const VK_LCONTROL: u16 = 0xA2;
const VK_RCONTROL: u16 = 0xA3;
const VK_LMENU: u16 = 0xA4;
const VK_RMENU: u16 = 0xA5;

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modes {
    /// Derived from the separately validated keyboard profile. Never enabled by old mode files.
    #[serde(skip)]
    pub split: bool,
    pub word: bool,
    pub third: bool,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Tool {
    Help,
    Jilu,
    SpaceNotes,
    SpaceLayout,
    Snippets,
    Mixer,
    PickColor,
    Monitor,
    AppNetwork,
    Settings,
    PageUp,
    PageDown,
    ToggleWordMode,
    ToggleThirdCandidate,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Action {
    Pass,
    Consume,
    Chord(&'static str),
    Text(&'static str, bool),
    Stamp,
    Pair(&'static str),
    Command(Tool),
    Backspace { up: bool },
    Candidate,
}

#[derive(Debug, Clone, Copy)]
pub struct Binding {
    pub id: u8,
    /// A/S/D before the trigger, or zero for a direct space shortcut.
    pub leader: u16,
    pub vk: u16,
    pub keys: &'static str,
    pub label: &'static str,
    pub action: Action,
    pub(crate) once: bool,
    pub(crate) word_id: u8,
    /// When both spaces are held, attribute this action to the most recent press.
    pub(crate) explicit_side: bool,
}

/// The action ID follows the current mode, but the trigger stays physical.
/// For example, J in word mode records action 11 with binding "J".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gesture {
    pub id: u8,
    pub side: u8,
    pub binding: &'static str,
}

impl Binding {
    fn for_trigger(leader: Option<u16>, vk: u16) -> Option<&'static Self> {
        let find = |prefix| {
            BINDINGS
                .iter()
                .find(|b| vk != 0 && b.leader == prefix && b.vk == vk)
        };
        // A leader only overrides keys it binds. D+C still means Ctrl+C.
        leader.and_then(find).or_else(|| find(0))
    }

    pub fn by_id(id: u8) -> Option<&'static Self> {
        BINDINGS.get(id.checked_sub(1)? as usize)
    }

    pub fn mapped(&self, modes: Modes) -> &Self {
        if modes.word {
            Self::by_id(self.word_id).unwrap_or(self)
        } else {
            self
        }
    }

    /// The same executable exception applies to dispatch and action counts.
    pub fn excluded_executable(action: Action) -> Option<&'static str> {
        match action {
            Action::Chord("Ctrl+V") => Some("potplayermini64.exe"),
            _ => None,
        }
    }

    pub fn allowed(action: Action, app: &str) -> bool {
        !Self::excluded_executable(action).is_some_and(|exe| app.eq_ignore_ascii_case(exe))
    }
}

/// Who owns the matching key-up? Only a pending space can still become a tap.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum KeyState {
    #[default]
    Released,
    Forwarded,
    Captured,
    PendingSpace,
}

/// Stable side codes in Gesture and the statistics protocol.
#[derive(Clone, Copy)]
#[repr(u8)]
enum SpaceSide {
    Left = 1,
    Right = 2,
}

pub struct Engine {
    keys: [KeyState; 256],
    active_leader: Option<u16>,
    last_held_space: Option<SpaceSide>,
    /// Set only for the current physical edge. Read before calling edge again.
    pub gesture: Option<Gesture>,
    pub modes: Modes,
    pub functions: FunctionKeys,
}

impl Engine {
    pub fn for_split(modes: Modes) -> Self {
        Self::new(Modes {
            split: true,
            ..modes
        })
    }
    pub fn new(mut modes: Modes) -> Self {
        if !modes.split {
            modes.third = false;
        }
        Self {
            functions: FunctionKeys::default(),
            keys: [KeyState::Released; 256],
            active_leader: None,
            last_held_space: None,
            gesture: None,
            modes,
        }
    }

    pub fn down(&self, vk: u16) -> bool {
        self.keys
            .get(vk as usize)
            .is_some_and(|state| *state != KeyState::Released)
    }

    pub fn win(&self) -> bool {
        self.down(VK_LWIN) || self.down(VK_RWIN)
    }

    pub fn label(&self, physical: &str, vk: u16) -> String {
        self.label_in(physical, vk, &mut String::new()).to_owned()
    }

    pub(crate) fn label_in<'a>(&self, physical: &'a str, vk: u16, s: &'a mut String) -> &'a str {
        if matches!(
            vk,
            VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN | VK_LSHIFT..=VK_RMENU
        ) {
            return physical;
        }
        s.clear();
        for (key, on) in [
            (
                "Ctrl+",
                self.down(VK_CONTROL) || self.down(VK_LCONTROL) || self.down(VK_RCONTROL),
            ),
            (
                "Alt+",
                self.down(VK_MENU) || self.down(VK_LMENU) || self.down(VK_RMENU),
            ),
            (
                "Shift+",
                self.down(VK_SHIFT) || self.down(VK_LSHIFT) || self.down(VK_RSHIFT),
            ),
            ("Win+", self.win()),
        ] {
            if on {
                s.push_str(key);
            }
        }
        if s.is_empty() {
            return physical;
        }
        s.push_str(physical);
        s
    }

    pub fn other_mods(&self) -> bool {
        [
            VK_CONTROL,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_MENU,
            VK_LMENU,
            VK_RMENU,
            VK_SHIFT,
            VK_LSHIFT,
            VK_RSHIFT,
        ]
        .iter()
        .any(|&k| self.down(k))
    }

    pub fn prefix(&self) -> bool {
        self.last_held_space.is_some()
    }

    /// A low-level key-up arrives before Windows updates the async state for
    /// that key. Use it as a witness, ignoring all-zero results on lock screens.
    pub fn recover_modifiers(&mut self, up: u16, pressed: impl Fn(u16) -> bool) {
        if (!self.win() && !self.other_mods())
            || matches!(
                up,
                VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN | VK_LSHIFT..=VK_RMENU
            )
            || !pressed(up)
        {
            return;
        }
        for key in [
            VK_SHIFT,
            VK_CONTROL,
            VK_MENU,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
        ] {
            if self.down(key) && !pressed(key) && pressed(up) {
                self.keys[key as usize] = KeyState::Released;
            }
        }
    }

    /// Return whether the caller needs to release the shared Backspace output.
    pub fn reset(&mut self) -> bool {
        let release = self.modes.split && (self.down(VK_F14) || self.down(VK_F15));
        let functions = self.functions;
        *self = Self::new(self.modes);
        self.functions = functions;
        release
    }

    pub fn modifiers(&self) -> u32 {
        let active = |keys: [u16; 3]| u32::from(keys.into_iter().any(|k| self.down(k)));
        active([VK_MENU, VK_LMENU, VK_RMENU])
            | active([VK_CONTROL, VK_LCONTROL, VK_RCONTROL]) << 1
            | active([VK_SHIFT, VK_LSHIFT, VK_RSHIFT]) << 2
            | u32::from(self.win()) << 3
    }
    /// A configured chord owns both key releases. Suppress leader actions
    /// and repeats while the last physical key is still held.
    pub fn claim_panel_chord(&mut self, vk: u16) {
        self.gesture = None;
        self.capture_shortcut(vk);
        self.last_held_space = None;
    }

    /// Reserve only a fresh space tap that matches the registered launcher
    /// chord. Keep the physical SpacePress count, but don't replay a second
    /// space if the user releases the modifier before the space bar.
    pub fn claim_launcher_space(&mut self, mods: u32) -> bool {
        if mods == 0 || self.keys[VK_SPACE as usize] != KeyState::PendingSpace {
            return false;
        }
        if self.modifiers() != mods {
            return false;
        }
        self.keys[VK_SPACE as usize] = KeyState::Forwarded;
        // The registered hotkey owns this space until key-up. The first
        // letter typed while it is being released must never act as a chord.
        self.last_held_space = (self.modes.split && self.down(VK_F13)).then_some(SpaceSide::Right);
        true
    }

    /// Let the recorder receive a full Space+Fn just like bare Fn without
    /// triggering a tool or replaying a space tap when the prefix is released.
    pub fn forward_recorded_function(&mut self, vk: u16) -> bool {
        if !self.prefix()
            || !(112..=123).contains(&vk)
            || self.keys[vk as usize] == KeyState::Captured
        {
            return false;
        }
        self.gesture = None;
        self.capture_shortcut(vk);
        self.keys[vk as usize] = KeyState::Forwarded;
        true
    }
    pub fn claim_panel_function(&mut self, vk: u16) -> bool {
        if !self.prefix()
            || !(112..=123).contains(&vk)
            || self.keys[vk as usize] == KeyState::Forwarded
        {
            return false;
        }
        self.gesture = None;
        self.capture_shortcut(vk);
        true
    }
    /// The focused editor resolves modifier combinations before claiming a digit.
    /// Close the prefix immediately so the newly focused app cannot receive
    /// an unintended Space shortcut while the physical keys are coming up.
    pub fn claim_panel_number(&mut self, vk: u16) -> bool {
        if !self.prefix()
            || self.win()
            || !matches!(vk, 0x30..=0x39 | 0x60..=0x69)
            || self.keys[vk as usize] != KeyState::Released
        {
            return false;
        }
        self.claim_panel_chord(vk);
        true
    }

    /// Only physical key events enter here. A repeat or release must not reuse
    /// the gesture from the previous event, even if the new key is unknown.
    pub fn edge(&mut self, vk: u16, down: bool) -> Action {
        self.gesture = None;
        if !(1..=254).contains(&vk) {
            return Action::Pass;
        }
        if down {
            self.key_down(vk)
        } else {
            self.key_up(vk)
        }
    }

    /// A recorder-only listener still needs real modifier and repeat state.
    /// Do not enter a prefix, capture an event, or synthesize a release.
    pub fn observe(&mut self, vk: u16, down: bool) {
        self.gesture = None;
        if (1..=254).contains(&vk) {
            self.keys[vk as usize] = if down {
                KeyState::Forwarded
            } else {
                KeyState::Released
            };
        }
    }

    fn key_down(&mut self, vk: u16) -> Action {
        let previous = self.keys[vk as usize];
        match vk {
            VK_F13 | VK_F14 | VK_F15 if !self.modes.split => {
                self.keys[vk as usize] = KeyState::Forwarded;
                return Action::Pass;
            }
            VK_F14 | VK_F15 => {
                self.keys[vk as usize] = KeyState::Captured;
                return Action::Backspace { up: false };
            }
            VK_SPACE | VK_F13 => {
                if previous == KeyState::Released {
                    self.press_space(vk);
                }
                return Action::Consume;
            }
            _ => {}
        }

        // Don't take over a key already forwarded to the app. A captured key
        // stays captured even if its space or leader is released mid-repeat.
        let unbound = match previous {
            KeyState::Forwarded => return Action::Pass,
            KeyState::Released => {
                self.keys[vk as usize] = KeyState::Forwarded;
                Action::Pass
            }
            _ => Action::Consume,
        };
        let Some(last_space) = self.last_held_space else {
            return unbound;
        };
        if matches!(vk, VK_A | VK_S | VK_D) {
            self.active_leader = Some(vk);
            self.capture_shortcut(vk);
            return Action::Consume;
        }

        let trigger = if (112..=123).contains(&vk) {
            self.functions
                .owner((vk - 111) as u8)
                .and_then(Binding::by_id)
        } else {
            Binding::for_trigger(self.active_leader, vk)
        };
        let Some(trigger) = trigger else {
            return unbound;
        };
        if !self.modes.split && trigger.action == Action::Command(Tool::ToggleThirdCandidate) {
            return unbound;
        }
        // A repeat still uses a newly pressed space, even for a one-shot action.
        self.capture_shortcut(vk);
        if previous == KeyState::Captured && trigger.once {
            return Action::Consume;
        }

        let mapped = trigger.mapped(self.modes);
        self.gesture = Some(Gesture {
            id: mapped.id,
            side: self.shortcut_side(last_space, mapped) as u8,
            binding: if (112..=123).contains(&vk) {
                self.functions.key(trigger.id)
            } else {
                trigger.keys
            },
        });
        match mapped.action {
            Action::Command(Tool::ToggleWordMode) => self.modes.word = !self.modes.word,
            Action::Command(Tool::ToggleThirdCandidate) => self.modes.third = !self.modes.third,
            _ => {}
        }
        mapped.action
    }

    fn press_space(&mut self, vk: u16) {
        let (side, binding) = if vk == VK_F13 {
            (SpaceSide::Right, "F13")
        } else {
            (SpaceSide::Left, "Space")
        };
        self.keys[vk as usize] = KeyState::PendingSpace;
        self.last_held_space = Some(side);
        self.gesture = Some(Gesture {
            id: 0,
            side: side as u8,
            binding,
        });
    }

    fn capture_shortcut(&mut self, vk: u16) {
        self.keys[vk as usize] = KeyState::Captured;
        // Both held spaces lose their tap. Only one side gets the action count.
        for space in [VK_SPACE, VK_F13] {
            if self.keys[space as usize] == KeyState::PendingSpace {
                self.keys[space as usize] = KeyState::Captured;
            }
        }
    }

    fn shortcut_side(&self, last_space: SpaceSide, mapped: &Binding) -> SpaceSide {
        // With both held, ordinary shortcuts prefer F13. Explicit-side actions
        // (e.g. F2) use the last physical space press, ignoring auto-repeat.
        if self.modes.split && !mapped.explicit_side && self.down(VK_F13) {
            SpaceSide::Right
        } else {
            last_space
        }
    }

    fn key_up(&mut self, vk: u16) -> Action {
        let previous = std::mem::take(&mut self.keys[vk as usize]);
        if matches!(previous, KeyState::Released | KeyState::Forwarded) {
            return Action::Pass;
        }
        if self.active_leader == Some(vk) {
            self.active_leader = None;
        }
        match vk {
            VK_SPACE | VK_F13 => self.release_space(vk, previous),
            // F14 and F15 share a single simulated Backspace.
            VK_F14 | VK_F15 if !self.down(VK_F14) && !self.down(VK_F15) => {
                Action::Backspace { up: true }
            }
            _ => Action::Consume,
        }
    }

    fn release_space(&mut self, vk: u16, previous: KeyState) -> Action {
        self.last_held_space = if self.modes.split && self.down(VK_F13) {
            Some(SpaceSide::Right)
        } else if self.down(VK_SPACE) && self.keys[VK_SPACE as usize] != KeyState::Forwarded {
            Some(SpaceSide::Left)
        } else {
            self.active_leader = None;
            None
        };

        if previous == KeyState::Captured {
            Action::Consume
        } else if vk == VK_F13 && self.modes.third && !self.other_mods() && !self.win() {
            Action::Candidate
        } else {
            Action::Chord("Space")
        }
    }
}

#[cfg(test)]
mod tests {
    const VK_F6: u16 = 0x75;
    const VK_J: u16 = b'J' as u16;
    use super::*;
    use Action::*;
    #[test]
    fn standard_desktop_keeps_function_keys_and_launcher_chords() {
        let mut engine = Engine::new(Modes {
            third: true,
            ..Default::default()
        });
        assert!(!engine.modes.third);
        for vk in [VK_F13, VK_F14, VK_F15, 8] {
            assert_eq!(engine.edge(vk, true), Pass);
            assert!(engine.gesture.is_none() && !engine.prefix());
            assert_eq!(engine.edge(vk, false), Pass);
            assert!(!engine.reset());
        }
        engine.edge(VK_F13, true);
        engine.edge(VK_SPACE, true);
        assert_eq!(engine.edge(VK_J, true), Chord("Left"));
        assert_eq!(engine.gesture.unwrap().side, 1);
        engine.edge(VK_SPACE, false);
        assert!(!engine.prefix());
        engine.reset();
        engine.edge(VK_SPACE, true);
        assert!(engine.claim_panel_number(0x31));
    }
    #[test]
    fn launcher_chords_keep_the_two_space_edges_in_the_same_engine() {
        let mut e = Engine::for_split(Modes::default());
        for prefix in [VK_SPACE, VK_F13] {
            for vk in (0x30..=0x39).chain(0x60..=0x69) {
                assert!(!e.claim_panel_number(vk));
                assert_eq!(e.edge(vk, true), Action::Pass);
                e.edge(prefix, true);
                assert!(!e.claim_panel_number(vk)); // already typing
                assert_eq!(e.edge(vk, false), Action::Pass);
                assert!(e.claim_panel_number(vk));
                assert!(!e.prefix());
                assert_eq!(e.edge(vk, true), Action::Consume);
                assert!(e.gesture.is_none());
                assert_eq!(e.edge(prefix, false), Action::Consume);
                assert_eq!(e.edge(vk, true), Action::Consume);
                assert_eq!(e.edge(vk, false), Action::Consume);
                assert!(!e.prefix());
            }
        }
        e.edge(VK_LSHIFT, true);
        e.edge(VK_SPACE, true);
        assert!(!e.claim_launcher_space(2));
        assert!(e.claim_launcher_space(4));
        assert_eq!(e.gesture.unwrap().id, 0);
        e.edge(VK_LSHIFT, false);
        assert!(!e.prefix());
        assert_eq!(e.edge(VK_J, true), Action::Pass);
        assert_eq!(e.edge(VK_J, false), Action::Pass);
        assert_eq!(e.edge(VK_SPACE, false), Action::Pass);
        e.edge(VK_SPACE, true);
        assert!(!e.claim_launcher_space(4));
        assert!(!e.claim_panel_number(0x49));
        assert_eq!(e.edge(0x49, true), Action::Chord("Up"));
        e.edge(0x49, false);
        e.edge(VK_SPACE, false);
    }

    #[test]
    fn all_bindings_both_spaces_and_modes() {
        let mut seen = std::collections::HashSet::new();
        for b in BINDINGS.iter().filter(|b| b.vk != 0) {
            assert!(seen.insert((b.leader, b.vk)));
            for prefix in [VK_SPACE, VK_F13] {
                for word in [true, false] {
                    let modes = Modes {
                        split: true,
                        word,
                        third: true,
                    };
                    let mut e = Engine::for_split(modes);
                    assert_eq!(e.edge(prefix, true), Consume);
                    if b.leader != 0 {
                        assert_eq!(e.edge(b.leader, true), Consume);
                    }
                    assert_eq!(e.edge(b.vk, true), b.mapped(modes).action);
                    if b.once {
                        assert_eq!(e.edge(b.vk, true), Consume);
                    }
                    assert_eq!(e.edge(prefix, false), Consume);
                    if b.leader != 0 {
                        assert_eq!(e.edge(b.leader, false), Consume);
                    }
                    assert_eq!(e.edge(b.vk, false), Consume);
                }
            }
        }
        assert_eq!(seen.len(), 50);
        assert_eq!(Binding::by_id(42).unwrap().vk, VK_F6);
    }
    #[test]
    fn physical_edges() {
        let mut e = Engine::for_split(Modes {
            split: true,
            word: false,
            third: true,
        });
        e.edge(VK_F13, true);
        assert_eq!(e.edge(VK_F13, true), Consume);
        assert_eq!(e.edge(VK_F13, false), Candidate);
        e.edge(VK_CONTROL, true);
        e.edge(VK_F13, true);
        assert_eq!(e.edge(VK_F13, false), Chord("Space"));
        e.edge(VK_CONTROL, false);
        for k in [VK_F14, VK_F14, VK_F15] {
            assert_eq!(e.edge(k, true), Backspace { up: false });
        }
        assert_eq!(e.edge(VK_F14, false), Consume);
        assert_eq!(e.edge(VK_F15, false), Backspace { up: true });
        e.edge(VK_SPACE, true);
        e.edge(VK_F13, true);
        assert_eq!(e.edge(VK_J, true), Chord("Left"));
        assert_eq!(e.edge(VK_SPACE, false), Consume);
        assert_eq!(e.edge(VK_F13, false), Consume);
        assert_eq!(e.edge(VK_J, false), Consume);
        e.edge(VK_SPACE, true);
        e.edge(VK_F14, true);
        assert!(e.reset());
        assert!(!e.prefix());
        assert_eq!(e.edge(VK_J, true), Pass);
        assert!(Binding::allowed(Chord("Ctrl+Up"), "Editor.exe"));
        assert!(!Binding::allowed(Chord("Ctrl+V"), "PotPlayerMini64.exe"));
        assert!(Binding::allowed(Chord("Ctrl+V"), "obsidian.exe"));
    }
}
