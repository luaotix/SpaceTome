//! Stable Win32 values exchanged between SpaceTome processes. The receiver
//! must check the class, executable path and applicable mode before use.
const WM_APP: u32 = 0x8000;
pub const HOST: &str = "SpaceTome.Host";
pub const SPACE_NOTES: &str = "SpaceNotes.Window";
pub const SPACE_LAYOUT: &str = "SpaceLayout.Window";
/// Host window property shared with SpaceLayout. Zero means an older host.
/// Store the virtual key in the low word and modifiers in the high word,
/// with an offset so a deliberately disabled shortcut differs from absence.
pub const PIN_CHORD: &str = "SpaceTome.PinChord";
pub const DEFAULT_PIN: (u32, u32) = (2, 68);
pub const DESKTOP_MARK: &str = "SpaceTome.Desktop.Enabled";
pub const PAUSED_MARK: &str = "SpaceTome.KeyControl.Paused";
pub const RECORDER_PAUSED_MARK: &str = "SpaceTome.Recorder.Paused";
pub const LAYOUT_MODE: &str = "SpaceLayout.Window.Mode";

#[repr(isize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    Example = 1,
    Desktop = 2,
}
impl LayoutMode {
    pub const fn for_desktop(desktop: bool) -> Self {
        if desktop {
            Self::Desktop
        } else {
            Self::Example
        }
    }
}

pub const CMD: u32 = WM_APP + 1;
#[repr(u16)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostCommand {
    Help = 3,
    SpaceNotes = 40,
    SpaceLayout = 41,
    Jilu = 42,
    Exit = 108,
}

/// Reload the local layout file. No window or path is accepted from the sender.
pub const START_LAYOUT: u32 = WM_APP + 113;
pub const LAYOUT_PROGRESS: u32 = WM_APP + 114;
pub const LAYOUT_REQUEST: &str = "SpaceLayout.PendingLaunch";
pub const RELOAD_LAYOUT: u32 = WM_APP + 112;
/// Cache invalidation only. Do not accept a caller-supplied window.
/// Open a collection view. Only legacy action code and numeric tag ID cross this boundary.
pub const OPEN_COLLECTION: u32 = WM_APP + 127;
pub const NOTES_CHANGED: u32 = WM_APP + 115;
/// Invalidation only. The host re-reads its own local counters over the pipe.
pub const CLIP_CLEANED: u32 = WM_APP + 131;
/// The Notes clipboard owner is about to release delayed formats (lParam =
/// Notes window), or has finished (zero). wParam is its initial sequence.
/// No clipboard text, document path or target window crosses this boundary.
pub const NOTES_CLIPBOARD_EXIT: u32 = WM_APP + 130;
/// An optional reveal ticket and foreground HWND accompany TOGGLE. Zeroes
/// retain the legacy local contract. Replies are diagnostic only.
pub const TOGGLE: u32 = WM_APP + 31;
pub const REVEAL_RESULT: u32 = WM_APP + 128;
/// Explicit navigation uses the same ticket and foreground contract as
/// TOGGLE, but may never close a window already in the foreground.
pub const REVEAL_ONLY: u32 = WM_APP + 129;
pub const PAGE: u32 = WM_APP + 32;
pub const OPACITY: u32 = WM_APP + 33;

/// wParam carries the last acceptable GetTickCount64 time to start stopping.
pub const STOP_FOR_TRANSFER: u32 = WM_APP + 108;
