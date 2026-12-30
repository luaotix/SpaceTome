mod catalog;
mod files;
mod media;
mod native;
mod qc;
mod reveal;
#[cfg(test)]
pub(crate) use reveal::exercise_registrations;
pub(crate) use reveal::{control, foreground_changed, hotkey};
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
    UI::WindowsAndMessaging::{MSG, WM_APP},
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
    static HELD:Cell<[Option<Stroke>;256]>=const{Cell::new([None;256])};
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
    })?;
    foreground_changed();
    Ok(())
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
        control(false);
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
pub fn open_label(target: HWND, id: u32) {
    open_view(target, crate::commands::SNIPPETS, Some(id));
}
pub fn legacy(action: usize, label: isize) {
    use crate::commands::*;
    let Some(request) = crate::activation::Request::from_message(crate::activation::CLIP) else {
        return;
    };
    let target = request.origin.target;
    request.deliver(|| match action {
        0 => launch(target, SNIPPETS),
        1 => launch(target, NEW_SNIPPET),
        2 => launch(target, FAVORITES),
        3 => launch(target, SNIPPET_PREFS),
        4 if label > 0 => open_label(target, label as u32),
        _ => {}
    });
}
pub fn launch(target: HWND, id: u16) {
    open_view(target, id, None);
}
fn open_view(target: HWND, id: u16, label: Option<u32>) {
    crate::activation::scoped(crate::activation::CLIP, || open_current(target, id, label));
}
fn open_current(target: HWND, id: u16, label: Option<u32>) {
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
    if let Some(request) = reveal::fallback(wp, target) {
        deliver(request);
    }
}
fn deliver(request: reveal::Request) {
    let target = request.intent.origin.target;
    request.intent.deliver(|| {
        if target == 0 {
            crate::activation::finish("无前台窗口");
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
        } else if prefs.open_binding(request.key) != Some(request.id) {
            crate::activation::finish("快捷键已变更");
        } else {
            open_view(target, request.id, None);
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

// The engine observes both edges even when Windows owns the physical chord.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stroke {
    System,
    Consume,
}
pub(crate) fn shortcut(hwnd: HWND, vk: u16, down: bool, repeat: bool) -> Option<Stroke> {
    if vk >= 256 {
        return None;
    }
    let index = vk as usize;
    if let Some(stroke) = HELD.get()[index] {
        if !down {
            let mut held = HELD.get();
            held[index] = None;
            HELD.set(held);
        }
        return Some(if down { Stroke::Consume } else { stroke });
    }
    if !down || repeat || !ACTIVE.load(Ordering::Acquire) || !matches!(vk,48..=57|65..=90|112..=123)
    {
        return None;
    }
    let key = Key {
        mods: settings::modifiers(),
        vk,
    };
    if key.mods & 3 == 0 || hwnd == 0 || ui::owns(hwnd) {
        return None;
    }
    let Ok(lock) = ROUTE.try_read() else {
        return None;
    };
    let route = lock.as_ref()?;
    let stroke = if let Some(id) = route.settings.open_binding(key) {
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
            return None;
        }
        reveal::press(route.queue.post.main, hwnd, key, id, trace)?
    } else {
        let index_key = crate::focus::with_app(hwnd, |name| route.settings.lookup(key, name))?;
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
            .ok()?;
        Stroke::Consume
    };
    let mut held = HELD.get();
    held[index] = Some(stroke);
    HELD.set(held);
    Some(stroke)
}
