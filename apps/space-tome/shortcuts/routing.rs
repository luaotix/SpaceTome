//! One policy for native hotkeys, space chords and host queue messages.
//! Only the UI thread inspects window state. The hook uses cached identity.
use super::{is_prefix, Shortcut, GLOBALS, NONE, PIN, SPACE};
use crate::{activation, clip, commands, native, view};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Global,
    Window,
    Panel,
    ExternalInput,
}

pub(crate) fn host_scope(id: u8) -> Scope {
    if GLOBALS.contains(&id) {
        Scope::Global
    } else if id == PIN {
        Scope::Window
    } else {
        Scope::Panel
    }
}

// Indices are the on-disk SpaceClip key positions, never statistics IDs.
pub(crate) const REVEALS: [(usize, u16); 4] = [
    (0, commands::CLIP),
    (9, commands::CLIP_EMOJI),
    (10, commands::CLIP_SYMBOLS),
    (11, commands::CLIP_KAOMOJI),
];
pub(crate) fn clip_scope(index: usize) -> Scope {
    if REVEALS.iter().any(|&(i, _)| i == index) {
        Scope::Global
    } else {
        Scope::ExternalInput
    }
}

pub(crate) fn conflict(id: u8, host: Shortcut, index: usize, clip: Shortcut) -> bool {
    if host == NONE || clip == NONE || host.mods & SPACE != 0 || host.mods != clip.mods {
        return false;
    }
    if host_scope(id) != Scope::Global && clip_scope(index) == Scope::ExternalInput {
        return false;
    }
    host == clip
        || (is_prefix(id) && (48..=57).contains(&clip.key_code))
        || (index == 1 && (48..=57).contains(&host.key_code))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Window {
    External,
    Panel,
    Clip,
    Color,
    Mixer,
    Network,
    Guide,
    Practice,
    Exclusive,
}

impl Window {
    fn from_class(class: &str) -> Self {
        match class {
            // The isolated launch fixture simulates a different application
            // using a second HWND on the test process's own input queue.
            #[cfg(test)]
            "SpaceTome.TestFocus" => Self::External,
            "SpaceTome.Launcher" => Self::Panel,
            "SpaceTome.Clip" => Self::Clip,
            "SpaceTome.ColorStudio" => Self::Color,
            "SpaceSound.Panel" => Self::Mixer,
            "SpaceMonitor.Network" => Self::Network,
            "SpaceTome.Help" => Self::Guide,
            "SpaceTome.Picker" => Self::Exclusive,
            crate::frame::MAIN => Self::Practice,
            // Includes native modal dialogs and non-interactive surfaces.
            _ => Self::Exclusive,
        }
    }

    pub(crate) fn at(h: HWND) -> Self {
        let mut pid = 0;
        if h == 0
            || unsafe { GetWindowThreadProcessId(h, &mut pid) } == 0
            || pid != std::process::id()
        {
            return Self::External;
        }
        Self::from_class(&native::class(h))
    }

    pub(crate) fn accepts_text(self) -> bool {
        matches!(self, Self::Panel | Self::Color)
    }

    fn available(self, h: HWND, panel_busy: Option<bool>) -> bool {
        if space_platform::picker::active() {
            return false;
        }
        if self == Self::External {
            return true;
        }
        if self == Self::Exclusive || unsafe { IsWindowEnabled(h) == 0 || GetCapture() != 0 } {
            return false;
        }
        // Native menus and a system move/size loop can dispatch WM_HOTKEY
        // from their own nested pump, outside the window's usual handlers.
        let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let tid = unsafe { GetWindowThreadProcessId(h, std::ptr::null_mut()) };
        if tid != 0
            && unsafe { GetGUIThreadInfo(tid, &mut info) } != 0
            && info.flags
                & (GUI_INMENUMODE | GUI_SYSTEMMENUMODE | GUI_POPUPMENUMODE | GUI_INMOVESIZE)
                != 0
        {
            return false;
        }
        // Window state must be queried before taking the destination borrow.
        // The launcher's native WM_HOTKEY path already owns its state.
        let busy = match self {
            Self::Panel => panel_busy.unwrap_or_else(view::panel::launcher::shortcut_busy),
            Self::Clip => clip::shortcut_busy(),
            _ => false,
        };
        !busy
            && !crate::popup::has_ime_composition(h)
            && (space_storage::isolated_station() || cfg!(test) || !native::is_composing(h))
    }
}

pub(crate) fn allowed(origin: HWND, panel_busy: Option<bool>) -> bool {
    Window::at(origin).available(origin, panel_busy)
}

// Called before TranslateMessage. Consume only a matching enabled key. An
// editor recording a binding must receive its real key, including Alt+letter.
pub(crate) fn filter(msg: &MSG) -> bool {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
        || !matches!(msg.wParam, 13 | 48..=57 | 65..=90 | 112..=123)
        || msg.hwnd == 0
    {
        return false;
    }
    let vk = msg.wParam as u16;
    let pin = view::panel::pin_shortcut(vk);
    let binding = clip::local_binding(vk);
    if !pin && binding.is_none() {
        return false;
    }
    let root = unsafe { GetAncestor(msg.hwnd, GA_ROOT) };
    let source = Window::at(root);
    if source == Window::External || !source.available(root, None) {
        return false;
    }
    let repeated = msg.lParam & (1 << 30) != 0;
    if pin {
        let toggle: fn(HWND) = match source {
            Window::Panel => view::panel::launcher::toggle_pin,
            Window::Color => view::picker::editor::toggle_pin,
            Window::Mixer => view::panel::space_sound::toggle_pin,
            Window::Network => view::panel::network::toggle_pin,
            Window::Clip => clip::toggle_pin,
            Window::Guide | Window::Practice | Window::External | Window::Exclusive => {
                return false
            }
        };
        if !repeated
            && space_platform::activation::can_focus(
                root,
                space_storage::isolated_station() || cfg!(test),
            )
        {
            toggle(root);
        }
        return true;
    }
    if let Some(id) = binding.filter(|_| !repeated) {
        if let Some(request) = activation::Request::from_message(activation::CLIP) {
            if request.origin.target == root
                || (request.origin.target == 0 && space_storage::isolated_station())
            {
                request.toggle().deliver(|| clip::from_host(root, id));
            } else {
                request.trace.mark("前台已变化");
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::{key, RECENT, WEB};
    #[test]
    fn matching_in_both_editors_respects_simultaneous_scopes() {
        let alt_v = key(1, 86);
        for (i, id) in REVEALS {
            assert_eq!(activation::View::command(id), Some(activation::CLIP));
            for host in [PIN, WEB, commands::SNIPPETS as u8] {
                assert!(conflict(host, alt_v, i, alt_v));
                assert!(!conflict(host, NONE, i, alt_v));
                assert!(!conflict(host, key(2, 86), i, alt_v));
            }
            assert!(conflict(RECENT, key(2, 0), i, key(2, 49)));
        }
        for index in 1..=8 {
            assert!(!conflict(PIN, alt_v, index, alt_v));
            assert!(conflict(0, alt_v, index, alt_v));
        }
        assert!(conflict(0, key(3, 48), 1, key(3, 0)));
        assert!(!conflict(0, key(SPACE | 3, 48), 1, key(3, 0)));
        assert!(!conflict(0, key(3, 65), 1, key(3, 0)));
    }
    #[test]
    fn auxiliary_windows_never_receive_an_editor_or_implicit_paste() {
        for name in ["SpaceTome.Picker", "#32770", "undeclared"] {
            assert_eq!(Window::from_class(name), Window::Exclusive);
        }
        for w in [
            Window::Guide,
            Window::Mixer,
            Window::Network,
            Window::Clip,
            Window::Exclusive,
        ] {
            assert!(!w.accepts_text());
        }
        assert!(Window::Color.accepts_text() && Window::Panel.accepts_text());
    }
}
