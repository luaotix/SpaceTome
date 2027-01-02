//! Modeless native clipboard window on the existing SpaceTome UI thread.
//!
//! Start here for host entry points. Window lifetime and child controls live in
//! window, persistent page state in state, geometry in layout. Events translate
//! user input into actions. Only history accepts asynchronous query results.
//! Paint reads the current state and returns hit regions for those same shapes.
//! See docs/native-ui.md for boundaries shared with other SpaceTome windows.
mod actions;
mod batch;
mod cards;
mod collection;
mod edit;
mod events;
mod faces;
mod flow;
mod handoff;
mod history;
mod layout;
mod menu;
mod open;
mod paint;
mod picker;
mod preferences;
mod preview;
mod reorder;
mod resume;
mod scroll;
mod state;
mod typography;
mod window;

use super::{
    catalog::Tab,
    kaomoji::{self, Manage},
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
use window::{read, CHOOSE_DIR, HINT, REDRAW};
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
pub(crate) fn shortcut_busy() -> bool {
    with(|s| s.protected()).unwrap_or(true)
}
pub(crate) fn toggle_pin(h: HWND) {
    if owns(h) {
        with(|s| s.run(Op::Pin));
    }
}
pub(super) fn switch(id: u16) {
    with(|s| {
        if s.invoke(id, None) {
            crate::activation::finish("已切换页面");
        }
    });
}
pub(super) fn close() {
    crate::activation::cancel(HANDLE.swap(0, Ordering::AcqRel));
    VIEW.with(|v| drop(v.borrow_mut().take()));
}
pub(super) fn receive(event: Notice) {
    if !visible() {
        return;
    }
    if let Notice::Drag(seq, result) = event {
        batch::drag(seq, result);
    } else {
        with(|s| s.receive(event));
    }
}
pub(super) fn open(
    target: HWND,
    message: Option<&'static str>,
    id: u16,
    label: Option<u32>,
) -> Output<()> {
    // Capture while the invoking control still owns focus. Creating the
    // chooser or changing its page can synchronously move that focus.
    let field = handoff::Field::capture(target);
    if HANDLE.load(Ordering::Acquire) == 0 {
        let state = unsafe { State::create(target)? };
        HANDLE.store(state.hwnd(), Ordering::Release);
        VIEW.with(|v| v.replace(Some(state)));
    }
    // First creation can load fonts and GDI+. Never transfer a later click
    // or a newly selected application into the old paste session.
    if !crate::activation::ready() {
        return Ok(());
    }
    let h = HANDLE.load(Ordering::Acquire);
    let Some(Some((fixed, focus))) = with(|s| {
        let editing = s.editor.prompt.is_some() || s.gestures() || s.editor.writing;
        if !s.invoke(id, label) {
            return None;
        }
        // A local page change never makes the clipboard its own paste target.
        if target != h && !editing {
            s.set_destination(target, field);
        }
        if let Some(msg) = message {
            s.note(msg);
        }
        let focus = if s.editor.prompt.is_some_and(Prompt::has_field) {
            s.controls.field
        } else {
            h
        };
        Some((s.pinned, focus))
    }) else {
        return Ok(());
    };
    if crate::activation::show(
        h,
        crate::activation::CLIP,
        fixed,
        space_platform::activation::Focus::Control(focus),
    ) {
        unsafe {
            PostMessageW(h, REDRAW, 0, 0);
        }
    } else {
        with(|s| {
            s.take_editor();
        });
    }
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
    if with(|s| s.preview_alt(msg)).unwrap_or(false) {
        return true;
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
    let history = Key { mods: 2, vk: 86 };
    let remapped = Key { mods: 5, vk: 75 };
    let emoji = Key { mods: 3, vk: 69 };
    let symbols = Key { mods: 6, vk: 83 };
    let old_preferences = super::PREFS.replace(settings::Settings {
        recording: true,
        panels: [emoji, symbols],
        ..Default::default()
    });
    let was_enabled = super::reveal::enabled();
    super::control(false);
    assert!(super::host_binding(history).is_none());
    assert!(super::host_binding(emoji).is_none());
    super::control(true);
    let local = |key, repeat: bool| {
        let Some(id) = super::host_binding(key) else {
            return false;
        };
        if !repeat {
            crate::activation::Request::from_message(crate::activation::CLIP)
                .unwrap()
                .toggle()
                .deliver(|| super::from_host(h, id));
        }
        true
    };
    assert!(local(history, true) && visible(), "held key must not close");
    with(|s| s.shelf(Shelf::Slots)).unwrap();
    assert!(local(history, false) && visible());
    assert!(with(|s| s.history.query.shelf == Shelf::History).unwrap());
    with(|s| s.shelf(Shelf::Group(42))).unwrap();
    assert!(local(history, false) && !visible());
    show();
    assert!(local(emoji, false) && visible());
    assert!(with(|s| s.picker.as_ref().unwrap().tab == Tab::Emoji).unwrap());
    assert!(local(symbols, false) && visible());
    assert!(with(|s| s.picker.as_ref().unwrap().tab == Tab::Symbols).unwrap());
    assert!(local(symbols, true) && visible());
    assert!(local(symbols, false) && !visible());
    show();
    show();
    assert!(visible(), "explicit open is idempotent");
    with(|s| s.editor.prompt = Some(Prompt::Phrase(0))).unwrap();
    assert!(local(history, false) && visible());
    with(|s| {
        assert!(matches!(s.editor.prompt.take(), Some(Prompt::Phrase(0))));
        s.pin(true);
    })
    .unwrap();
    super::PREFS.with_borrow_mut(|p| p.set_key(0, remapped));
    assert!(!local(history, false) && visible());
    assert!(local(remapped, false) && !visible());
    let collection = || {
        crate::activation::Request::new(
            crate::activation::CLIP,
            space_platform::activation::foreground(),
        )
        .toggle()
        .deliver(|| open(target, None, crate::commands::SNIPPETS, None).unwrap())
        .unwrap();
    };
    show();
    collection();
    assert!(visible() && with(|s| s.history.query.shelf.collection()).unwrap());
    collection();
    assert!(!visible());
    super::control(was_enabled);
    super::PREFS.set(old_preferences);
    println!("PASS clip mapped history, emoji, symbols, snippets, pin, repeat, rebind, editor and explicit open");
    show();
    unsafe {
        let mut outer = zeroed();
        let mut inner = zeroed();
        assert_ne!(GetWindowRect(h, &mut outer), 0);
        for active in [0, 1, 0, 1] {
            SendMessageW(h, WM_NCACTIVATE, active, 0);
            SendMessageW(h, WM_NCPAINT, 1, 0);
            assert_ne!(GetClientRect(h, &mut inner), 0);
            assert_eq!(inner.right, outer.right - outer.left);
            assert_eq!(inner.bottom, outer.bottom - outer.top);
        }
    }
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
