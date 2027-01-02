mod activity;
pub(crate) use activity::system_paste;
mod catalog;
mod files;
mod kaomoji;
mod media;
mod native;
mod original;
pub(crate) use native::{copy_color, notes_exit, ColorSource};
mod qc;
mod reveal;
mod rich;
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
pub const REPORT: u32 = WM_APP + 327;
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
fn resolved() -> Option<Arc<Settings>> {
    ROUTE.read().ok()?.as_ref().map(|r| r.settings.clone())
}
pub(crate) fn bindings_changed() {
    if MAIN.get() == 0 {
        return;
    }
    let prefs = PREFS.with_borrow(Settings::resolved);
    if let Ok(mut guard) = ROUTE.write() {
        if let Some(route) = guard.as_mut() {
            ACTIVE.store(prefs.active(), Ordering::Release);
            route.settings = Arc::new(prefs);
        }
    }
    foreground_changed();
    ui::refresh_fonts();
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
        let live = prefs.resolved();
        ACTIVE.store(live.active(), Ordering::Release);
        *ROUTE.write().map_err(|_| "快捷键暂不可用")? = Some(Route {
            queue: w.queue.clone(),
            settings: Arc::new(live),
        });
        if previous.recording != prefs.recording
            || previous.statistics != prefs.statistics
            || previous.excluded != prefs.excluded
        {
            let _ = w.queue.jobs.try_send(Job::ResetSource);
        }
        PREFS.with(|s| *s.borrow_mut() = prefs);
        Ok(())
    })?;
    foreground_changed();
    Ok(())
}
fn delivery_failed(msg: &str) {
    if let Some(route) = ROUTE
        .read()
        .ok()
        .and_then(|r| r.as_ref().map(|v| v.queue.post.clone()))
    {
        route.notify(Notice::DeliveryFailed(msg.into()));
    }
}
fn send(job: Job) -> bool {
    ROUTE
        .read()
        .ok()
        .and_then(|r| r.as_ref().map(|r| r.queue.jobs.try_send(job).is_ok()))
        .unwrap_or(false)
}
// Follow the same flush-before-open path as the footer when a clipboard
// worker exists. The launcher can still open historical stats if it doesn't.
pub(crate) fn report() -> bool {
    send(Job::Report)
}
fn request(q: Query) -> bool {
    let Ok(lock) = ROUTE.read() else { return false };
    let Some(r) = lock.as_ref() else { return false };
    let seq = r.queue.list.fetch_add(1, Ordering::Relaxed) + 1;
    r.queue.jobs.try_send(Job::List(q, seq)).is_ok()
}
fn card(id: i64) -> Option<u64> {
    let lock = ROUTE.read().ok()?;
    let r = lock.as_ref()?;
    let ticket = r.queue.card.fetch_add(1, Ordering::Relaxed) + 1;
    if id > 0 {
        r.queue.jobs.try_send(Job::Card(id, ticket)).ok()?;
    }
    Some(ticket)
}
fn preview(id: i64) -> bool {
    let Ok(lock) = ROUTE.read() else {
        return false;
    };
    let Some(r) = lock.as_ref() else {
        return false;
    };
    let seq = r.queue.detail.fetch_add(1, Ordering::Relaxed) + 1;
    id <= 0 || r.queue.jobs.try_send(Job::Preview(id, seq)).is_ok()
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
pub(crate) fn key_overlap(id: u8, chord: crate::shortcuts::Shortcut) -> Option<String> {
    PREFS.with_borrow(|s| s.overlap(id, chord))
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
// Normal keyboard messages and a late fallback after a focus-cache miss
// resolve the exact same preferences. A page change keeps the return path.
fn host_binding(key: Key) -> Option<u16> {
    if key.mods & 3 == 0 || !reveal::enabled() {
        return None;
    }
    let prefs = resolved();
    #[cfg(test)]
    let prefs = prefs.or_else(|| Some(Arc::new(settings().resolved())));
    let prefs = prefs?;
    let id = prefs.open_binding(key)?;
    (!prefs.excludes("spacetome")).then_some(id)
}
pub(crate) fn local_binding(vk: u16) -> Option<u16> {
    if MAIN.get() == 0 || !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    host_binding(Key {
        mods: settings::local_modifiers(),
        vk,
    })
}
pub(crate) fn from_host(root: HWND, id: u16) {
    if ui::owns(root) {
        ui::switch(id);
    } else {
        launch(root, id);
    }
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
        use crate::shortcuts::routing::{self, Window};
        if !routing::allowed(target, None) {
            crate::activation::finish("当前操作占用");
            return;
        }
        if Window::at(target) != Window::External {
            if host_binding(request.key) == Some(request.id) {
                from_host(target, request.id);
            } else {
                crate::activation::finish("快捷键已变更");
            }
            return;
        }
        let Some(prefs) = resolved() else { return };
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

pub(crate) fn cleaned() {
    ui::receive(Notice::StorageChanged);
}

pub fn drain(mut alert: impl FnMut(&str)) {
    let events: Vec<_> = SERVICE.with(|s| {
        s.borrow()
            .as_ref()
            .map(|w| w.queue.post.drain(&w.notices))
            .unwrap_or_default()
    });
    let mut refresh = false;
    for event in events {
        match event {
            Notice::Changed => refresh = true,
            Notice::DeliveryFailed(msg) => alert(&msg),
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
pub(crate) use ui::{record_registered, refresh_fonts, shortcut_busy, toggle_pin};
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
    if key.mods & 3 == 0 || hwnd == 0 {
        return None;
    }
    let Ok(lock) = ROUTE.try_read() else {
        return None;
    };
    let route = lock.as_ref()?;
    let stroke = if let Some(id) = route.settings.open_binding(key) {
        // The message loop owns this chord. Let the key through without
        // emitting a misleading "excluded" trace for every local reveal.
        let (trace, allowed) = crate::focus::with_app(hwnd, |app| {
            if app == "spacetome" {
                return None;
            }
            let trace = crate::activation::Trace::start(crate::activation::CLIP);
            if app == "unknown" {
                trace.mark("待核对应用");
                Some((trace, true))
            } else {
                Some((trace, !route.settings.excludes(app)))
            }
        })?;
        if !allowed {
            trace.mark("应用范围排除");
            return None;
        }
        reveal::press(route.queue.post.main, hwnd, key, id, trace)?
    } else {
        let index_key = crate::focus::with_app(hwnd, |name| route.settings.lookup(key, name))?;
        use crate::shortcuts::routing::{clip_scope, Scope};
        if clip_scope(index_key) != Scope::ExternalInput {
            return None;
        }
        let target = Target::new(hwnd);
        let action = match index_key {
            1 => Action::Paste(
                Pick::Rank(if vk == 48 { 10 } else { vk as u8 - 48 }),
                target,
                activity::Via::History,
            ),
            2 => Action::Plain(target),
            _ => match settings::slot_action(index_key)? {
                (pos, true) => Action::Store(pos, target),
                (pos, false) => Action::Paste(Pick::Slot(pos), target, activity::Via::Slot),
            },
        };
        if route
            .queue
            .jobs
            .try_send(Job::Action(action, native::sequence()))
            .is_err()
        {
            route
                .queue
                .post
                .notify(Notice::DeliveryFailed("剪藏暂时繁忙，请稍后再试".into()));
        }
        Stroke::Consume
    };
    let mut held = HELD.get();
    held[index] = Some(stroke);
    HELD.set(held);
    Some(stroke)
}

#[cfg(test)]
fn sample(name: &str) -> Vec<u8> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let (_, data) = include_str!("../../../tests/clip_images.txt")
        .lines()
        .filter_map(|l| l.split_once(' '))
        .find(|(n, _)| *n == name)
        .unwrap();
    STANDARD.decode(data).unwrap()
}
