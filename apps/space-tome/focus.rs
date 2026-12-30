//! Foreground image lookup runs on the UI thread. The input path never waits
//! for it or asks an application for its window title or document text.
use crate::native;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        RwLock,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};
struct App {
    window: HWND,
    pid: u32,
    name: String,
}
static CURRENT: RwLock<Option<App>> = RwLock::new(None);
static MISSED: AtomicBool = AtomicBool::new(false);
pub struct Watch {
    hook: Option<space_platform::hooks::EventHook>,
    last_check: Instant,
}
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    h: HWND,
    _: i32,
    _: i32,
    _: u32,
    time: u32,
) {
    crate::popup::foreground(h, time);
    update(h);
}
pub(crate) fn update(h: HWND) {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut pid);
    }
    if CURRENT.read().is_ok_and(|cache| {
        cache
            .as_ref()
            .is_some_and(|a| a.window == h && a.pid == pid && !a.name.is_empty())
    }) {
        return;
    }
    let plain = if pid == std::process::id() {
        // Even a renamed host hands its own chords to the UI queue.
        "spacetome".to_string()
    } else {
        native::image(h)
            .and_then(|p| Some(p.file_name()?.to_str()?.to_lowercase()))
            .unwrap_or_default()
    };
    let name = plain.strip_suffix(".exe").unwrap_or(&plain);
    if let Ok(mut slot) = CURRENT.write() {
        *slot = Some(App {
            window: h,
            pid,
            name: if name.encode_utf16().count() <= 256 {
                name.into()
            } else {
                String::new()
            },
        });
    }
    // Publish only after releasing CURRENT. The UI owns RegisterHotKey.
    crate::clip::foreground_changed();
}
impl Watch {
    pub fn start() -> Self {
        unsafe {
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                0,
                Some(changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            MISSED.store(false, Ordering::Relaxed);
            update(GetForegroundWindow());
            Self {
                hook: (hook != 0).then(|| space_platform::hooks::EventHook::from_raw(hook)),
                last_check: Instant::now(),
            }
        }
    }
    pub fn refresh(&mut self) {
        if MISSED.swap(false, Ordering::Relaxed)
            || self.hook.is_none()
            || self.last_check.elapsed() >= Duration::from_secs(15)
        {
            self.last_check = Instant::now();
            update(unsafe { GetForegroundWindow() });
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        drop(self.hook.take());
        if let Ok(mut slot) = CURRENT.write() {
            *slot = None;
        }
    }
}
pub fn with_app<R>(h: HWND, read: impl FnOnce(&str) -> R) -> R {
    if let Ok(cache) = CURRENT.try_read() {
        if let Some(app) = cache.as_ref() {
            if h != 0 && app.window == h && !app.name.is_empty() {
                return read(&app.name);
            }
        }
    }
    // Ask the main thread to repair a missed notification on the next
    // health check. Never inspect another process on the input thread.
    if h != 0 {
        MISSED.store(true, Ordering::Relaxed);
    }
    read("unknown")
}
