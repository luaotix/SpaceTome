//! Modeless native clipboard window on the existing SpaceTome UI thread.
//!
//! Start here for host entry points. Window lifetime and child controls live in
//! window, persistent page state in state, geometry in layout. Events translate
//! user input into actions. Only history accepts asynchronous query results.
//! Paint reads the current state and returns hit regions for those same shapes.
//! See docs/native-ui.md for boundaries shared with other SpaceTome windows.
mod actions;
mod batch;
mod collection;
mod edit;
mod events;
mod history;
mod layout;
mod menu;
mod paint;
mod picker;
mod preferences;
mod state;
mod typography;
mod window;

use super::{
    catalog::Tab,
    media::Pixels,
    native::{self, Output, Target},
    settings::{self, Key},
    transfer::Method,
    worker::{Action, Job, Notice},
};
use crate::{
    native::wide,
    view::{self, rgb, Box2 as B},
};
use actions::Op;
use picker::{Grid, Picker};
use preferences::{Section, Size};
use space_core::clip::*;
use space_platform::gdi::Object;
use state::{Prompt, State};
use std::{
    cell::RefCell,
    mem::zeroed,
    sync::atomic::{AtomicIsize, Ordering},
};
use typography::Typography;
use window::{read, CHOOSE_DIR, DEBOUNCE, HINT, REDRAW};
use windows_sys::{
    w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

static HANDLE: AtomicIsize = AtomicIsize::new(0);
thread_local! {static VIEW:RefCell<Option<State>>=const{RefCell::new(None)};}

// Synchronous window messages can re-enter. A nested callback skips a borrowed
// view. In particular, native drag and folder selection start outside with().
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    VIEW.with(|v| v.try_borrow_mut().ok()?.as_mut().map(f))
}
pub(super) fn owns(h: HWND) -> bool {
    HANDLE.load(Ordering::Acquire) == h
}
pub(super) fn visible() -> bool {
    let h = HANDLE.load(Ordering::Acquire);
    h != 0 && unsafe { GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 }
}
pub(super) fn close() {
    crate::activation::cancel(HANDLE.swap(0, Ordering::AcqRel));
    VIEW.with(|v| drop(v.borrow_mut().take()));
}
pub(super) fn receive(event: Notice) {
    if !visible() {
        return;
    }
    if let Notice::Drag(seq, ids, data) = event {
        batch::drag(seq, ids, data);
    } else {
        with(|s| s.receive(event));
    }
}
pub(super) fn toggle_collection(target: HWND) -> bool {
    visible()
        && with(|s| {
            if s.hwnd() == target
                && s.history.query.shelf.collection()
                && s.picker.is_none()
                && !s.settings
                && s.editor.prompt.is_none()
                && !s.pinned
                && !s.gestures()
            {
                s.hide(true);
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
}
pub(super) fn open(
    target: HWND,
    message: Option<&'static str>,
    id: u16,
    label: Option<u32>,
) -> Output<()> {
    if HANDLE.load(Ordering::Acquire) == 0 {
        let state = unsafe { State::create(target)? };
        HANDLE.store(state.hwnd(), Ordering::Release);
        VIEW.with(|v| v.replace(Some(state)));
    }
    let h = HANDLE.load(Ordering::Acquire);
    with(|s| {
        if target != h {
            s.target = Target::new(target);
        }
        s.enter(id, label);
        if let Some(msg) = message {
            s.note(msg);
        }
    });
    let fixed = with(|s| s.pinned).unwrap_or(false);
    crate::activation::show(h, crate::activation::CLIP, fixed, |activate| unsafe {
        let focus = with(|s| {
            if s.editor.prompt.is_some_and(Prompt::has_field) {
                s.controls.field
            } else {
                h
            }
        })
        .unwrap_or(h);
        if activate {
            SetFocus(focus);
        }
        PostMessageW(h, REDRAW, 0, 0);
    });
    Ok(())
}
pub(crate) fn refresh_fonts() {
    let h = HANDLE.load(Ordering::Acquire);
    if h != 0 {
        unsafe {
            PostMessageW(h, REDRAW, 0, 0);
        }
    }
}
pub(crate) fn record_registered(k: crate::shortcuts::Shortcut) -> bool {
    visible()
        && with(|s| {
            if !s.settings || s.prefs.capture().is_none() || unsafe { GetFocus() } != s.hwnd() {
                return false;
            }
            s.registered_key(k);
            true
        })
        .unwrap_or(false)
}
pub(super) fn filter(msg: &MSG) -> bool {
    let h = HANDLE.load(Ordering::Acquire);
    if h == 0
        || !matches!(
            msg.message,
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP
        )
        || (msg.hwnd != h && unsafe { IsChild(h, msg.hwnd) } == 0)
    {
        return false;
    }
    if matches!(msg.message, WM_KEYUP | WM_SYSKEYUP) {
        with(|s| {
            if s.prefs.capture().is_some() {
                s.invalidate();
            }
        });
        return false;
    }
    if msg.lParam & (1 << 30) != 0
        && with(|s| s.prefs.capture().is_some() || s.prefs.confirming()).unwrap_or(false)
    {
        return true;
    }
    with(|s| s.key(msg.wParam as u16, msg.hwnd)).unwrap_or(false)
}

#[cfg(test)]
pub(crate) fn exercise_popup(target: HWND) {
    use crate::popup::fixture_down;
    let show = || open(target, None, crate::commands::CLIP, None).unwrap();
    show();
    let h = HANDLE.load(Ordering::Acquire);
    let down = |outside| unsafe {
        DispatchMessageW(&fixture_down(h, outside).unwrap());
    };
    down(false);
    assert!(visible());
    let old = fixture_down(h, true).unwrap();
    with(|s| s.pin(true)).unwrap();
    assert!(fixture_down(h, true).is_none());
    with(|s| s.pin(false)).unwrap();
    unsafe {
        DispatchMessageW(&old);
    }
    assert!(visible(), "pinning ended the old subscription");

    with(|s| {
        s.open_menu(menu::KindOfMenu::Selection, (100, 100), None);
        assert!(s.menu.is_some());
    })
    .unwrap();
    down(true);
    assert!(visible() && with(|s| s.menu.is_none()).unwrap());
    with(|s| s.busy = true).unwrap();
    down(true);
    assert!(visible(), "do not interrupt a shell operation");
    with(|s| s.busy = false).unwrap();
    let late = fixture_down(h, true).unwrap();
    down(true);
    assert!(!visible(), "dismissal must not require WA_INACTIVE");
    assert!(fixture_down(h, true).is_none());
    show();
    unsafe {
        DispatchMessageW(&late);
    }
    assert!(visible(), "late click must not close a new reveal");
    // Another window covers the centre without activating. Its hit overrides
    // the physical clipboard rectangle while the clipboard remains locally active.
    unsafe {
        let mut rect: RECT = zeroed();
        assert_ne!(GetWindowRect(h, &mut rect), 0);
        let x = (rect.left + rect.right) / 2;
        let y = (rect.top + rect.bottom) / 2;
        let cover = space_platform::window::Window::from_raw(CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("BUTTON"),
            w!("Other"),
            WS_POPUP,
            x - 20,
            y - 20,
            40,
            40,
            0,
            0,
            0,
            std::ptr::null(),
        ));
        assert_ne!(cover.raw(), 0);
        assert_ne!(
            SetWindowPos(
                cover.raw(),
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
            ),
            0
        );
        assert_eq!(WindowFromPoint(POINT { x, y }), cover.raw());
        assert_eq!(GetActiveWindow(), h);
        down(false);
        assert!(!visible(), "foreign hit inside the physical bounds");
    }
    close();
}
