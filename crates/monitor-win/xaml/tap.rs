//! Windows 11 x64, UWP XAML only. The controller can request only a bounded
//! margin on the shell's primary right-hand taskbar. No files, network or hooks.
#![allow(non_snake_case)]
#[cfg(test)]
#[path = "apartment_tests.rs"]
mod apartment_tests;
mod contract;
#[path = "../glass/glass.rs"]
mod glass;
#[path = "../glass/contract.rs"]
mod glass_contract;
mod layout;
mod recovery;

const WORKER: &str = "SpaceMonitor.Layout";
include!("tap_core.rs");

unsafe fn named(fe: &Com) -> bool {
    let read: unsafe extern "system" fn(Obj, *mut Obj) -> Hr = slot(fe.0, 33);
    let mut name = null_mut();
    if read(fe.0, &mut name) < 0 {
        return false;
    }
    let idx = layout::target(WindowsGetStringRawBuffer(name, null_mut()));
    WindowsDeleteString(name);
    idx
}

unsafe fn observe(el: &Element) {
    // Publish both control points on the first taskbar callback. Neither
    // feature needs a second diagnostics attachment when enabled later.
    layout::bind();
    glass::bind();
    if glass::is_frame(el.kind, el.name) {
        if let Some(item) = element(el.handle) {
            glass::candidate(&item);
        }
    }
    let index = layout::target(el.name);
    if !index && !layout::grid(el.kind) {
        return;
    }
    let Some(fe) = element(el.handle).and_then(|item| Com::query(item.0, &FRAMEWORK)) else {
        return;
    };
    if index || named(&fe) {
        if let Some(weak) = fe.weak() {
            layout::remember(weak)
        }
    }
}
