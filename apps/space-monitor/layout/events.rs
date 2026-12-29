//! The readout needs visibility changes even with taskbar coloring disabled.
//! Only Explorer's taskbar thread needs a location subscription. The foreground
//! thread also reports pointer motion, even when its window does not move.
use super::*;
use space_platform::hooks::EventHook;
use std::cell::Cell;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};

thread_local! {
    static BAR: Cell<HWND> = const { Cell::new(0) };
    static VISIBILITY: Cell<bool> = const { Cell::new(false) };
    static GEOMETRY: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn visibility(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    VISIBILITY.set(true);
}

unsafe extern "system" fn geometry(
    _: HWINEVENTHOOK,
    _: u32,
    h: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let bar = BAR.get();
    if h != 0
        && bar != 0
        && matches!(object, OBJID_WINDOW | OBJID_CLIENT)
        && (bar == h || IsChild(bar, h) != 0)
    {
        GEOMETRY.set(true);
    }
}

unsafe fn hook(
    first: u32,
    last: u32,
    callback: unsafe extern "system" fn(HWINEVENTHOOK, u32, HWND, i32, i32, u32, u32),
    thread: u32,
) -> Option<EventHook> {
    let raw = SetWinEventHook(
        first,
        last,
        0,
        Some(callback),
        0,
        thread,
        WINEVENT_OUTOFCONTEXT,
    );
    (raw != 0).then(|| EventHook::from_raw(raw))
}

#[derive(Default)]
pub(crate) struct Watch {
    foreground: Option<EventHook>,
    move_end: Option<EventHook>,
    bar: Vec<EventHook>,
}
impl Watch {
    pub(crate) unsafe fn attach(&mut self, bar: HWND) {
        if bar == 0 {
            *self = Self::default();
            BAR.set(0);
            return;
        }
        if BAR.replace(bar) != bar || self.bar.is_empty() {
            self.bar.clear();
            let tid = GetWindowThreadProcessId(bar, std::ptr::null_mut());
            if tid != 0 {
                self.bar
                    .extend(hook(EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER, geometry, tid));
                self.bar.extend(hook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    geometry,
                    tid,
                ));
            }
        }
        if self.foreground.is_none() {
            self.foreground = hook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                visibility,
                0,
            );
        }
        if self.move_end.is_none() {
            // Programmatic size changes can omit MOVESIZEEND. The existing
            // display maintenance also rechecks the actual fullscreen bounds.
            self.move_end = hook(
                EVENT_SYSTEM_MOVESIZEEND,
                EVENT_SYSTEM_MOVESIZEEND,
                visibility,
                0,
            );
        }
    }

    pub(crate) fn tracks_layout(&self) -> bool {
        self.bar.len() == 2
    }

    // WinEvent callbacks run during message dispatch. Never borrow the view
    // from a callback, even if Explorer moves multiple buttons at once.
    pub(crate) fn take(&self) -> (bool, bool) {
        (VISIBILITY.replace(false), GEOMETRY.replace(false))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        BAR.set(0);
    }
}
