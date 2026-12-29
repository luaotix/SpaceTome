//! A snapshot for synchronous paints and modal menus. Never borrow launcher
//! state from a nested window procedure or read a file during painting.
use space_theme::{Module, Palette, Settings};
use std::cell::RefCell;
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::*,
};

thread_local! {static ACTIVE:RefCell<Settings>=RefCell::new(Settings::default());}
pub(crate) fn install(s: &Settings) {
    ACTIVE.with_borrow_mut(|v| v.clone_from(s))
}
pub(crate) fn resolved(m: Module) -> space_theme::Resolved {
    ACTIVE.with_borrow(|s| s.resolve(m))
}
pub(crate) fn colors(m: Module) -> Palette {
    resolved(m).theme.palette
}
pub(crate) fn host() -> Palette {
    colors(Module::Host)
}
pub(crate) fn repaint() {
    // Invalidate only. A synchronous paint here could re-enter a mutably borrowed view.
    unsafe extern "system" fn invalidate(h: HWND, _: LPARAM) -> BOOL {
        if GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
            RedrawWindow(h, std::ptr::null(), 0, RDW_INVALIDATE | RDW_ALLCHILDREN);
        }
        1
    }
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(invalidate), 0);
    }
    super::picker::refresh_theme();
}
