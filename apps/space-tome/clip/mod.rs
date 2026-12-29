mod catalog;
mod files;
mod media;
mod native;
mod qc;
mod settings;
mod tools;
mod transfer;
mod ui;
#[cfg(test)]
pub(crate) use ui::exercise_popup;
mod worker;
pub(crate) use worker::reload_limits;

use native::{Output, Target};
use settings::{Key, Settings};
use space_core::clip::{Pick, Query};
use std::{
    cell::{Cell, RefCell},
    sync::{atomic::Ordering, Arc, RwLock},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, PostMessageW, MSG, WM_APP},
};
use worker::{Action, Job, Notice, Queue, Worker};

pub const WAKE: u32 = WM_APP + 126;
pub const OPEN: u32 = WM_APP + 322;
struct Route {
    queue: Queue,
    settings: Arc<Settings>,
}
static ROUTE: RwLock<Option<Route>> = RwLock::new(None);
static ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
thread_local! {
    static MAIN:Cell<HWND>=const{Cell::new(0)};
    static SERVICE:RefCell<Option<Worker>>=const{RefCell::new(None)};
    static HELD:Cell<[bool;256]>=const{Cell::new([false;256])};
    static PREFS:RefCell<Settings>=RefCell::new(Settings::default());
    static ERROR:Cell<Option<&'static str>>=const{Cell::new(None)};
}
fn active() -> Option<Arc<Settings>> {
    ROUTE
        .read()
        .ok()?
        .as_ref()
        .filter(|r| r.settings.recording)
        .map(|r| r.settings.clone())
}
fn settings() -> Settings {
    PREFS.with(|s| s.borrow().clone())
}
fn configure(prefs: Settings, save: bool) -> Output<()> {
    let main = MAIN.get();
    if main == 0 {
        return Err("该模式下剪藏不可用");
    }
    SERVICE.with(|service| {
        let mut worker = service.borrow_mut();
        if worker.is_none() {
            *worker = Some(Worker::start(main)?);
        }
        let w = worker.as_mut().unwrap();
        let previous = settings();
        w.listen(prefs.recording)?;
        if save {
            if let Err(e) = prefs.save() {
                let _ = w.listen(previous.recording);
                return Err(e);
            }
        }
        ACTIVE.store(prefs.active(), Ordering::Release);
        *ROUTE.write().map_err(|_| "快捷键暂不可用")? = Some(Route {
            queue: w.queue.clone(),
            settings: Arc::new(prefs.clone()),
        });
        PREFS.with(|s| *s.borrow_mut() = prefs);
        Ok(())
    })
}
fn send(job: Job) -> bool {
    ROUTE
        .read()
        .ok()
        .and_then(|r| r.as_ref().map(|r| r.queue.jobs.try_send(job).is_ok()))
        .unwrap_or(false)
}
fn request(q: Query) -> bool {
    let Ok(lock) = ROUTE.read() else { return false };
    let Some(r) = lock.as_ref() else { return false };
    let seq = r.queue.list.fetch_add(1, Ordering::Relaxed) + 1;
    r.queue.jobs.try_send(Job::List(q, seq)).is_ok()
}
fn preview(id: i64) {
    if let Ok(lock) = ROUTE.read() {
        if let Some(r) = lock.as_ref() {
            let seq = r.queue.detail.fetch_add(1, Ordering::Relaxed) + 1;
            if id > 0 {
                let _ = r.queue.jobs.try_send(Job::Preview(id, seq));
            }
        }
    }
}
pub struct Session;
pub fn init(main: HWND) -> Session {
    MAIN.set(main);
    let profile = space_storage::profile();
    // One startup pass, even when clipboard history is turned off. Use
    // the host's blocking pool and never wait for I/O in the window thread.
    if let Some(rt) = crate::service::module_runtime() {
        rt.spawn_blocking(move || transfer::recover(&profile));
    }
    let result = Settings::load().and_then(|settings| {
        if settings.recording || settings.active() {
            configure(settings, false)
        } else {
            PREFS.with(|s| *s.borrow_mut() = settings);
            Ok(())
        }
    });
    if let Err(e) = result {
        ERROR.set(Some(e));
    }
    Session
}
impl Drop for Session {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
        if let Ok(mut r) = ROUTE.write() {
            *r = None;
        }
        MAIN.set(0);
        ui::close();
        SERVICE.with(|s| drop(s.borrow_mut().take()));
    }
}
pub fn open(target: HWND) {
    launch(target, crate::commands::CLIP)
}
pub(crate) fn key_overlap(mods: u32, code: u32) -> Option<&'static str> {
    settings().overlap(mods, code)
}
pub fn toggle_collection(target: HWND) {
    if !ui::toggle_collection(target) {
        launch(target, crate::commands::SNIPPETS);
    }
}
pub fn open_label(target: HWND, id: u32) {
    open_view(target, crate::commands::SNIPPETS, Some(id));
}
pub fn legacy(target: HWND, action: usize, label: isize) {
    use crate::commands::*;
    match action {
        0 => launch(target, SNIPPETS),
        1 => launch(target, NEW_SNIPPET),
        2 => launch(target, FAVORITES),
        3 => launch(target, SNIPPET_PREFS),
        4 if label > 0 => open_label(target, label as u32),
        _ => {}
    }
}
pub fn launch(target: HWND, id: u16) {
    open_view(target, id, None);
}
fn open_view(target: HWND, id: u16, label: Option<u32>) {
    if MAIN.get() == 0 {
        return;
    }
    if SERVICE.with(|s| s.borrow().is_none()) {
        if let Err(error) = configure(settings(), false) {
            crate::activation::finish("剪藏服务未就绪");
            crate::native::notify(MAIN.get(), error);
            return;
        }
    }
    if let Err(e) = ui::open(target, ERROR.take(), id, label) {
        crate::activation::finish("剪藏打开失败");
        crate::native::notify(MAIN.get(), e);
    }
}
// Resolve a foreground-cache miss on the UI thread. Only opening a panel
// can use this path. Paste and slot actions still require a known app in the hook.
pub(crate) fn dispatched(wp: usize, target: HWND) {
    use crate::commands::{CLIP, CLIP_EMOJI, CLIP_SYMBOLS};
    let id = wp as u16;
    if !matches!(id, CLIP | CLIP_EMOJI | CLIP_SYMBOLS) {
        return;
    }
    let trace = crate::activation::Trace((wp >> 16) as u32);
    trace.delivered(|| {
        if target == 0 || unsafe { GetForegroundWindow() } != target {
            crate::activation::finish("前台已变化");
            return;
        }
        let prefs = settings();
        crate::focus::update(target);
        let rejected = crate::focus::with_app(target, |app| {
            if app == "unknown" || app.is_empty() {
                Some("前台应用未识别")
            } else if app == "spacetome" || prefs.excludes(app) {
                Some("应用范围排除")
            } else {
                None
            }
        });
        if let Some(reason) = rejected {
            crate::activation::finish(reason);
        } else if !prefs.hotkeys || (id == CLIP && !prefs.recording) {
            crate::activation::finish("快捷键已停用");
        } else {
            launch(target, id);
        }
    });
}

pub fn drain(mut alert: impl FnMut(&str)) {
    let events: Vec<_> = SERVICE.with(|s| {
        s.borrow()
            .as_ref()
            .map(|w| w.notices.try_iter().collect())
            .unwrap_or_default()
    });
    let mut refresh = false;
    for event in events {
        match event {
            Notice::Changed => refresh = true,
            Notice::Error(msg) if !ui::visible() => {
                ERROR.set(Some(msg));
                alert(msg);
            }
            e => ui::receive(e),
        }
    }
    if refresh {
        ui::receive(Notice::Changed);
    }
}
pub(crate) use ui::{record_registered, refresh_fonts};
pub fn filter(msg: &MSG) -> bool {
    ui::filter(msg)
}

// Existing low-level hook. No clipboard content, process lookup, blocking lock or disk
// access on this path. If delivery is impossible, let the application have it.
pub fn shortcut(hwnd: HWND, vk: u16, down: bool, repeat: bool) -> bool {
    if vk >= 256 {
        return false;
    }
    let index = vk as usize;
    if HELD.get()[index] {
        if !down {
            let mut held = HELD.get();
            held[index] = false;
            HELD.set(held);
        }
        return true;
    }
    if !down || repeat || !ACTIVE.load(Ordering::Acquire) || !matches!(vk,48..=57|65..=90|112..=123)
    {
        return false;
    }
    let key = Key {
        mods: settings::modifiers(),
        vk,
    };
    if key.mods & 3 == 0 || hwnd == 0 || ui::owns(hwnd) {
        return false;
    }
    let Ok(lock) = ROUTE.try_read() else {
        return false;
    };
    let Some(route) = lock.as_ref() else {
        return false;
    };
    // Never queue a user-initiated reveal behind thumbnails or database notices.
    let sent = if let Some(id) = route.settings.open_binding(key) {
        let trace = crate::activation::Trace::start(crate::activation::CLIP);
        let allowed = crate::focus::with_app(hwnd, |app| {
            if app == "unknown" {
                trace.mark("待核对应用");
                true
            } else {
                app != "spacetome" && !route.settings.excludes(app)
            }
        });
        if !allowed {
            trace.mark("应用范围排除");
            return false;
        }
        let sent = unsafe {
            PostMessageW(
                route.queue.post.main,
                OPEN,
                ((trace.0 as usize) << 16) | id as usize,
                hwnd,
            ) != 0
        };
        if !sent {
            trace.mark("请求投递失败");
        }
        sent
    } else {
        let Some(index_key) = crate::focus::with_app(hwnd, |name| route.settings.lookup(key, name))
        else {
            return false;
        };
        let target = Target::new(hwnd);
        let action = match index_key {
            1 => Action::Paste(
                Pick::Rank(if vk == 48 { 10 } else { vk as u8 - 48 }),
                target,
            ),
            2 => Action::Plain(target),
            3..=5 => Action::Paste(Pick::Slot(index_key as u8 - 2), target),
            _ => Action::Store(index_key as u8 - 5, target),
        };
        route
            .queue
            .jobs
            .try_send(Job::Action(action, native::sequence()))
            .is_ok()
    };
    if sent {
        let mut held = HELD.get();
        held[index] = true;
        HELD.set(held);
    }
    sent
}
