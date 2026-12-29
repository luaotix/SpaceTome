use super::{
    book::Book,
    config::{Alarms, Live, Readings},
    meter::Meter,
    *,
};
use anyhow::{ensure, Result};
use chrono::Local;
use space_monitor_core::apps::{Observation, Status};
use space_platform::process::Wake;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
    time::{Duration, Instant},
};
fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

mod sensors;
use sensors::next_sample;

pub type Shared = Arc<Mutex<State>>;
const REFRESH: u32 = WM_APP + 3;
pub(super) fn wake(thread: u32) {
    if thread != 0 {
        unsafe {
            PostThreadMessageW(thread, REFRESH, 0, 0);
        }
    }
}
pub struct State {
    ui: u32,
    sampler: Option<std::thread::Thread>,
    notify: Option<Wake>,
    pub settings: Settings,
    pub live: Live,
    link: Option<config::Link>,
    observation: Observation,
    app_epoch: u64,
    trend: std::collections::VecDeque<(Instant, [f64; 2])>,
    pub book: Book,
    pub folder: PathBuf,
    pub hidden: bool,
    dashboard_until: Option<Instant>,
    dashboard_ready: Option<tokio::sync::oneshot::Sender<()>>,
    display: config::DisplayStatus,
    appearance: config::AppearanceStatus,
    pub status: String,
    pub warning: Option<String>,
    alerts: Alarms,
    notified: Option<String>,
    pub stamp: u64,
}
impl State {
    fn notify_service(&self) {
        if let Some(event) = &self.notify {
            event.signal();
        }
    }
    fn changed(&mut self) {
        self.stamp += 1;
        wake(self.ui);
    }
    fn apply_settings(&mut self, next: Settings) {
        let before = self.sensor_plan(Instant::now());
        let interval_changed = next.interval != self.settings.interval;
        if self.settings.adapter != next.adapter {
            self.link = None;
            self.live.sample.speed = None;
            self.trend.clear();
        }
        if self.settings.app_network != next.app_network {
            // Even an off/on pair between two timer ticks invalidates both
            // app and tunnel deltas. Never bridge a paused interval.
            self.app_epoch = self.app_epoch.wrapping_add(1);
            self.observation = Observation {
                status: if next.app_network {
                    Status::Starting
                } else {
                    Status::Paused
                },
                ..Default::default()
            };
        }
        self.settings = next;
        self.demand_changed(before, interval_changed);
        self.notify_service();
        self.changed();
    }
}
// One consumer, at most one wake-up queued. New samples accumulate in a
// different batch while SpaceData syncs its journal and commits the old one.
fn submit(shared: &Shared, control: &Control, delivery: &mut book::Delivery) -> Result<()> {
    let (send, has_samples, notified) = {
        let mut state = shared.lock().unwrap();
        (
            state.book.send.clone(),
            !state.book.pending.empty(),
            state.notified.take(),
        )
    };
    let marker = notified.map_or(Ok(()), |day| {
        let result = send(book::Update::Notified(day.clone()));
        if result.is_err() {
            shared.lock().unwrap().notified.get_or_insert(day);
        }
        result
    });
    if !has_samples && !delivery.awaiting_ack() {
        return marker;
    }
    let result = delivery.flush(&send, || {
        std::mem::take(&mut shared.lock().unwrap().book.pending)
    });
    let mut st = shared.lock().unwrap();
    if control
        .0
        .saving_failed
        .swap(result.is_err(), Ordering::AcqRel)
        != result.is_err()
    {
        st.notify_service();
    }
    if let Err(e) = &result {
        if st.status.is_empty() {
            st.warning = Some("流量暂时无法写入，正在保留增量并重试。".into());
        }
        st.status = format!("保存失败  {e}");
    } else {
        st.status.clear();
    }
    st.changed();
    result.and(marker)
}
fn sample(shared: Shared, control: Control, notices: Notifier) -> Result<()> {
    let (wake, rx) = std::sync::mpsc::sync_channel(1);
    let writer = {
        let state = shared.clone();
        let ctrl = control.clone();
        std::thread::Builder::new()
            .name("SpaceMonitor-writer".into())
            .spawn(move || book::Delivery::run(rx, |delivery| submit(&state, &ctrl, delivery)))?
    };
    let result = collect(shared, control, notices, wake);
    writer
        .join()
        .map_err(|_| anyhow::anyhow!("机况提交线程异常"))??;
    result
}
fn collect(
    shared: Shared,
    control: Control,
    notices: Notifier,
    wake: std::sync::mpsc::SyncSender<()>,
) -> Result<()> {
    let mut m = Meter::default();
    let mut processes = process_network::Collector::new();
    let mut hw = hardware::Collector::default();
    let mut sync = Instant::now();
    let mut prev_day = today();
    let mut last: Option<Instant> = None;
    let mut previous_epoch = 0;
    shared.lock().unwrap().sampler = Some(std::thread::current());
    loop {
        let (c, epoch, ending, at) = next_sample(&shared, &control, last, |at, plan, trigger| {
            hw.update(at, plan, trigger)
        });
        last = Some(at);
        let (values, relay) = m.sample(&c);
        let now = chrono::Local::now().naive_local();
        let app_ms = if previous_epoch == epoch {
            values.ms
        } else {
            0
        };
        previous_epoch = epoch;
        let mut observation = processes.sample(c.app_network, app_ms);
        if let Some(bytes) = relay {
            observation.meta_tunnel(bytes);
        }
        let day = now.date().to_string();
        let mut state = shared.lock().unwrap();
        let st = &mut *state;
        // Demand may have changed while the meter ran outside the lock.
        st.expire(Instant::now());
        st.live.sample = values;
        if c.adapter == st.settings.adapter {
            st.link = m.link.clone();
        } else {
            // A save can finish during sampling. Don't label the old
            // adapter's speed with the newly saved selection.
            st.live.sample.speed = None;
        }
        if let Some(speed) = st.live.sample.speed {
            let t = at;
            while st
                .trend
                .front()
                .is_some_and(|(at, _)| t.duration_since(*at) > Duration::from_secs(60))
            {
                st.trend.pop_front();
            }
            st.trend.push_back((t, speed));
        } else {
            st.trend.clear();
        }
        if epoch == st.app_epoch {
            st.observation = observation;
        }
        {
            let mut status = control.0.apps.lock().unwrap();
            if *status != st.observation.status {
                *status = st.observation.status;
                st.notify_service();
            }
        }
        let changes = (st.settings.app_network && st.observation.status == Status::Active)
            .then_some(&st.observation.delta);
        st.book
            .record_selected(now, &st.live, changes, st.settings.sensor_history);
        st.live.day = st.book.days.get(&day).copied().unwrap_or_default();
        st.changed();
        if ending {
            return Ok(());
        }
        if sync.elapsed().as_secs() >= 15 || prev_day != day {
            if let Err(std::sync::mpsc::TrySendError::Disconnected(_)) = wake.try_send(()) {
                anyhow::bail!("机况提交线程已退出");
            }
            sync = Instant::now();
        }
        prev_day = day.clone();
        let (notes, traffic_day) = st
            .alerts
            .check(&st.settings, &st.live, &day, Instant::now());
        drop(state);
        if !notes.is_empty() {
            let receipt = traffic_day.map(|day| TrafficReceipt {
                day,
                state: shared.clone(),
                wake: wake.clone(),
            });
            notices.send(notes.join("\n"), receipt);
        }
    }
}

fn editor_request(
    shared: &Shared,
    profile: &std::path::Path,
    action: config::Action,
) -> config::Reply {
    let mut st = shared.lock().unwrap();
    match action {
        config::Action::Read | config::Action::Link => (),
        config::Action::Live | config::Action::Dashboard => {
            let live = st.live.clone();
            let settings = st.settings.clone();
            let appearance = st.appearance;
            let link = st.link.clone();
            drop(st);
            return Ok(config::Snapshot {
                values: live.display(&settings),
                appearance,
                link,
                ..Default::default()
            });
        }
        config::Action::Network => {
            let mut network = st.observation.snapshot(&st.book.apps, st.live.sample.ms);
            network.day = st.book.app_day.clone();
            network.physical = st.live.sample.speed;
            if let Some((last, _)) = st.trend.back() {
                network.trend = st
                    .trend
                    .iter()
                    .map(|(at, s)| (last.duration_since(*at).as_millis() as u32, *s))
                    .collect();
            }
            return Ok(config::Snapshot {
                link: st.link.clone(),
                network: Some(network),
                settings: st.settings.clone(),
                ..Default::default()
            });
        }
        config::Action::Display(hidden) => {
            if let Some(hidden) = hidden {
                if st.hidden != hidden {
                    st.display = Default::default();
                    let before = st.sensor_plan(Instant::now());
                    st.hidden = hidden;
                    st.demand_changed(before, false);
                    st.notify_service();
                    st.changed();
                }
            }
            return Ok(config::Snapshot {
                hidden: st.hidden,
                display: Some(st.display),
                ..Default::default()
            });
        }
        config::Action::TestAlert => {
            drop(st);
            tokio::runtime::Handle::current()
                .block_on(space_transport::host_notice(
                    profile,
                    "机况测试通知 · 提醒已就绪",
                ))
                .map_err(|_| "SpaceTome 未确认提醒".to_string())?;
            return Ok(config::Snapshot::default());
        }
        config::Action::ExportCsv => {
            let history = st.book.history();
            let folder = st.folder.clone();
            drop(st);
            export_csv(history, &folder).map_err(|_| "流量导出失败，请稍后重试".to_string())?;
            return Ok(config::Snapshot::default());
        }
        config::Action::Save { previous, next } => {
            if previous != st.settings && next != st.settings {
                return Err("机况设置已有变化，请返回后重新打开".into());
            }
            if next != st.settings {
                // listen() processes exactly one authenticated edit at a time.
                next.validate().map_err(|e| e.to_string())?;
                let send = st.book.send.clone();
                drop(st);
                let value = serde_json::to_string(&next).map_err(|e| e.to_string())?;
                send(book::Update::Settings(value)).map_err(|e| e.to_string())?;
                st = shared.lock().unwrap();
                st.apply_settings(next);
            }
        }
    }
    let settings = st.settings.clone();
    let appearance = st.appearance;
    let hidden = st.hidden;
    let values = st.live.display(&settings);
    let link = st.link.clone();
    drop(st);
    let adapters = if space_storage::isolated_station() {
        vec![]
    } else {
        meter::adapters()
    };
    Ok(config::Snapshot {
        display: None,
        appearance,
        link,
        network: None,
        hidden,
        settings,
        adapters,
        values,
    })
}
enum Response {
    Now(Vec<u8>),
    FirstDashboard(tokio::sync::oneshot::Receiver<()>),
}

fn prepare_request(shared: &Shared, root: &Path, action: config::Action) -> Result<Response> {
    if matches!(action, config::Action::Dashboard) {
        if let Some(ready) = shared.lock().unwrap().open_dashboard(Instant::now()) {
            return Ok(Response::FirstDashboard(ready));
        }
    }
    Ok(Response::Now(serde_json::to_vec(&editor_request(
        shared, root, action,
    ))?))
}

/// The runtime owns this listener and cancels idle reads at shutdown.
fn listen(rt: &tokio::runtime::Runtime, profile: PathBuf, shared: Shared) -> Result<()> {
    use space_transport::{serve_monitor, server, Pipe};
    let mut pipe = {
        let _enter = rt.enter();
        server(&profile, Pipe::SpaceMonitor, true)?
    };
    rt.spawn(async move {
        while pipe.connect().await.is_ok() {
            let Ok(next) = server(&profile, Pipe::SpaceMonitor, false) else {
                break;
            };
            let state = shared.clone();
            let root = profile.clone();
            let result = serve_monitor(pipe, move |raw| {
                prepare_request(&state, &root, serde_json::from_slice(raw)?)
            })
            .await;
            pipe = next;
            match result {
                Ok((client, Response::Now(bytes))) => {
                    let _ = client.send(&bytes).await;
                }
                Ok((client, Response::FirstDashboard(ready))) => {
                    // Only defer this read-only reply. Keep accepting settings
                    // commands in order even if the sensor driver is slow.
                    let state = shared.clone();
                    let root = profile.clone();
                    tokio::spawn(async move {
                        sensors::wait_first(ready).await;
                        let response = editor_request(&state, &root, config::Action::Live);
                        if let Ok(bytes) = serde_json::to_vec(&response) {
                            let _ = client.send(&bytes).await;
                        }
                    });
                }
                Err(_) => (),
            }
        }
    });
    Ok(())
}
// Keep the writer alive until the last in-flight traffic notice has a result.
struct TrafficReceipt {
    day: String,
    state: Shared,
    wake: std::sync::mpsc::SyncSender<()>,
}
impl TrafficReceipt {
    fn finish(self, accepted: bool) {
        let mut st = self.state.lock().unwrap();
        if st
            .alerts
            .finish_traffic(&self.day, accepted, Instant::now())
        {
            st.notified = Some(self.day);
            drop(st);
            let _ = self.wake.try_send(());
        }
    }
}

#[derive(Clone)]
struct Notifier {
    rt: tokio::runtime::Handle,
    profile: PathBuf,
}
impl Notifier {
    fn send(&self, text: String, receipt: Option<TrafficReceipt>) {
        let root = self.profile.clone();
        self.rt.spawn(async move {
            let mut result = space_transport::host_notice(&root, &text).await;
            if result.is_err() {
                tokio::time::sleep(Duration::from_millis(500)).await;
                result = space_transport::host_notice(&root, &text).await;
            }
            if let Some(receipt) = receipt {
                receipt.finish(result.is_ok());
            }
        });
    }
}
fn dispatch_click(
    rt: &tokio::runtime::Runtime,
    profile: &Path,
    action: space_transport::ReadoutClick,
) {
    let profile = profile.to_owned();
    rt.spawn(async move {
        let _ = space_transport::readout_click(&profile, action).await;
    });
}

// The integration station has no Explorer. Render the same window against a
// private, synthetic bar; no desktop input, sensors or shell hooks are needed.
unsafe fn isolated_readout(
    control: Control,
    shared: Shared,
    rt: &tokio::runtime::Runtime,
    profile: PathBuf,
) -> Result<()> {
    ensure!(space_platform::noninteractive_station());
    let bar = space_platform::window::Window::from_raw(CreateWindowExW(
        WS_EX_NOACTIVATE,
        wide("STATIC").as_ptr(),
        null(),
        WS_POPUP | WS_VISIBLE,
        0,
        0,
        80,
        180,
        0,
        0,
        GetModuleHandleW(null()),
        null(),
    ));
    ensure!(bar.raw() != 0);
    let mut view = Display::default();
    let c = Settings {
        order: vec![0, 1, 3, 2],
        ink: 1,
        ..Default::default()
    };
    let mut live = Live::default();
    live.sample.speed = Some([240000., 26000000.]);
    view.refresh(
        || live.display(&c),
        &c,
        Some((
            bar.raw(),
            Slot {
                x: 0,
                y: 20,
                w: 80,
                h: 110,
                rows: 4,
                dpi: 96,
            },
        )),
        0,
    );
    let timer = SetTimer(0, 0, 2000, None);
    ensure!(timer != 0);
    // worker.rs already verified synthetic mode and staged the first delta.
    // Reuse the private window timer and real pipe/receipt path, never a meter.
    let recovery = std::env::var("SPACE_TEST_HTTP").as_deref() == Ok("recovery");
    let mut delivery = book::Delivery::default();
    let mut sync = Instant::now();
    if recovery {
        submit(&shared, &control, &mut delivery)?;
    }
    let mut msg = zeroed();
    while !control.0.stop.load(Ordering::Acquire) && GetMessageW(&mut msg, 0, 0, 0) > 0 {
        if recovery
            && msg.message == WM_TIMER
            && msg.wParam == timer
            && sync.elapsed().as_secs() >= 15
        {
            let mut value = Live::default();
            value.sample.ms = 1000;
            value.sample.speed = Some([11., 22.]);
            value.sample.delta = [11, 22];
            shared
                .lock()
                .unwrap()
                .book
                .record(Local::now().naive_local(), &value);
            submit(&shared, &control, &mut delivery)?;
            sync = Instant::now();
        }
        if msg.message == WM_TIMER || msg.message == REFRESH {
            // Only the private station exposes rendered synthetic values to its test.
            let st = shared.lock().unwrap();
            if st.settings.activity() == [true; 3] && st.live.activity != live.activity {
                live.activity = st.live.activity.clone();
                let mut trial = c.clone();
                trial.order = vec![0, config::KEYS, config::CHARS, config::SCORE];
                let values = live.display(&trial);
                let title = wide(&values[config::KEYS..].join(" "));
                drop(st);
                view.refresh(|| values, &trial, view.anchor, 0);
                SetWindowTextW(view.hwnd, title.as_ptr());
            }
        }
        if let Some(action) = view.click(&msg) {
            dispatch_click(rt, &profile, action);
        } else {
            DispatchMessageW(&msg);
        }
    }
    KillTimer(0, timer);
    view.clear();
    Ok(())
}

fn heartbeat_ms(paired: bool, activity: [bool; 3]) -> u32 {
    if paired {
        3000
    } else if activity.contains(&true) {
        1000
    } else {
        2000
    }
}

fn heartbeat(control: &Control, shared: Shared) {
    let state = control.0.clone();
    let peer = std::env::var(book::WAKE_ENV)
        .ok()
        .and_then(|key| Wake::open(&key).ok());
    let mut paired = peer.is_some();
    let mut event = peer.or_else(|| Wake::new().ok());
    shared.lock().unwrap().notify = event.clone();
    std::thread::spawn(move || {
        while !state.stop.load(Ordering::Acquire) {
            let activity = {
                let st = shared.lock().unwrap();
                if st.hidden {
                    [false; 3]
                } else {
                    st.settings.activity()
                }
            };
            let ping = book::Request::Heartbeat {
                activity,
                sampling: state.sampling.load(Ordering::Acquire),
                apps: *state.apps.lock().unwrap(),
                settings_ready: state.settings_ready.load(Ordering::Acquire),
                failed: state.saving_failed.load(Ordering::Acquire),
            };
            if let Ok((false, reading)) = call::<(bool, book::Activity)>(ping) {
                let mut st = shared.lock().unwrap();
                if st.live.activity != reading {
                    st.live.activity = reading;
                    st.changed();
                }
            } else {
                state.stop.store(true, Ordering::Release);
                wake(shared.lock().unwrap().ui);
                break;
            }
            // The parent signals after publishing a changed reading or asking
            // us to stop. The same auto-reset event covers local changes that
            // arrive while an earlier pipe transaction is in flight.
            let ms = heartbeat_ms(paired, activity);
            if let Some(wake) = &event {
                if wake.wait(ms).is_ok() {
                    continue;
                }
                paired = false;
                event = None;
            }
            std::thread::sleep(Duration::from_millis(heartbeat_ms(false, activity).into()));
        }
    });
}

pub unsafe fn run(control: Control, book: Book, profile: PathBuf) -> Result<()> {
    // Create this thread's queue before publishing its ID to the workers.
    PeekMessageW(&mut zeroed(), 0, 0, 0, PM_NOREMOVE);
    let ui = windows_sys::Win32::System::Threading::GetCurrentThreadId();
    let folder = profile.join("Data/SpaceData/Exports");
    let c = book.settings()?;
    c.validate()?;
    let mut alerts = Alarms::default();
    alerts.notified = book.get("notified")?.unwrap_or_default();
    let state = Arc::new(Mutex::new(State {
        ui,
        sampler: None,
        notify: None,
        alerts,
        settings: c,
        book,
        live: Live::default(),
        link: None,
        observation: Default::default(),
        app_epoch: 0,
        trend: Default::default(),
        folder,
        hidden: false,
        dashboard_until: None,
        dashboard_ready: None,
        display: Default::default(),
        appearance: Default::default(),
        status: String::new(),
        warning: None,
        notified: None,
        stamp: 0,
    }));
    heartbeat(&control, state.clone());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let editor = listen(&rt, profile.clone(), state.clone());
    control
        .0
        .settings_ready
        .store(editor.is_ok(), Ordering::Release);
    state.lock().unwrap().notify_service();
    if space_storage::isolated_station() {
        editor?;
        return isolated_readout(control, state, &rt, profile);
    }
    let notices = Notifier {
        rt: rt.handle().clone(),
        profile,
    };
    if editor.is_err() {
        notices.send("暂时无法连接面板，机况仍在采样。".into(), None);
    }
    let mut locator = layout::Locator::new(space_monitor_win::xaml::ENABLED);
    let mut watch = layout::Watch::default();
    let sampler = {
        let flag = control.clone();
        let data = state.clone();
        let events = notices.clone();
        std::thread::Builder::new()
            .name("SpaceMonitor-counter".into())
            .spawn(move || {
                flag.0.sampling.store(true, Ordering::Release);
                data.lock().unwrap().notify_service();
                let result = sample(data, flag.clone(), events);
                flag.0.sampling.store(false, Ordering::Release);
                wake(ui);
                result
            })?
    };
    let mut view = Display::default();
    let mut glass = space_monitor_win::appearance::Controller::default();
    let mut position = None;
    let mut page = 0;
    let mut page_started = Instant::now();
    let mut order = Vec::new();
    let mut dimensions = None;
    let mut drawn = u64::MAX;
    let mut deadline = Instant::now();
    let mut published = (0, 0);
    let mut rendered = (0, 0);
    'pump: loop {
        // Drain bursts before taking a snapshot. Keep the old immediate
        // Z-order repair on presses, but a click never forces a remeasure.
        let mut msg = zeroed();
        for _ in 0..64 {
            if PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) == 0 {
                break;
            }
            if msg.message == WM_QUIT {
                break 'pump;
            } else if msg.hwnd == 0 && msg.message == REFRESH {
                deadline = Instant::now();
            } else if let Some(action) = view.click(&msg) {
                dispatch_click(&rt, &notices.profile, action);
            } else if !view.handle_bar_event(&msg) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if control.0.stop.load(Ordering::Acquire) || sampler.is_finished() {
            break;
        }
        let now = Instant::now();
        let (visibility, geometry) = watch.take();
        if geometry {
            locator.recheck(now);
            deadline = deadline.min(locator.deadline(now));
        }
        if visibility {
            deadline = deadline.min(now + Duration::from_millis(60));
        }
        if now < deadline {
            let ms = (deadline - now).as_millis() as u32 + 1;
            if MsgWaitForMultipleObjectsEx(0, null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                == WAIT_FAILED
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            continue;
        }
        {
            let (c, live, stamp, warning, hidden) = {
                let Ok(mut st) = state.try_lock() else {
                    deadline = now + Duration::from_millis(50);
                    continue;
                };
                (
                    st.settings.clone(),
                    st.live.clone(),
                    st.stamp,
                    st.warning.take(),
                    st.hidden,
                )
            };
            if let Some(s) = warning {
                notices.send(s, None);
            }
            let appearance = glass.update(c.appearance);
            let old = position;
            let size = (
                c.place,
                c.auto_space,
                c.order.len(),
                c.size,
                c.gap,
                c.spacing,
            );
            if dimensions.replace(size) != Some(size) {
                locator.recheck(now);
            }
            position = if hidden {
                locator.reset();
                None
            } else {
                locator.position(&c)
            };
            watch.attach(position.map_or_else(|| locator.bar(), |p| p.0));
            locator.subscribed(watch.tracks_layout(), now);
            if let Some(text) = locator.take_warning() {
                notices.send(text.into(), None);
            }
            let previous_page = page;
            if old != position || order != c.order {
                order.clone_from(&c.order);
                page = 0;
                page_started = Instant::now();
            } else if let Some((_, slot)) =
                position.filter(|(_, slot)| slot.pages(c.order.len()) > 1)
            {
                if page_started.elapsed().as_secs() >= layout::PAGE_SECONDS {
                    page = (page + 1) % slot.pages(c.order.len());
                    page_started = Instant::now();
                }
            }
            if old != position
                || page != previous_page
                || drawn != stamp
                || view.deferred
                || (position.is_some() && c.ink == 0 && view.contrast.due())
                || (!hidden && position.is_some()) != view.anchor.is_some()
            {
                if hidden {
                    view.clear()
                } else {
                    view.refresh(|| live.display(&c), &c, position, page);
                }

                drawn = stamp;
            } else {
                view.maintain();
            }
            deadline = locator.deadline(now);
            if let Some((_, slot)) = position {
                if slot.pages(c.order.len()) > 1 {
                    deadline =
                        deadline.min(page_started + Duration::from_secs(layout::PAGE_SECONDS));
                }
                if c.ink == 0 && !view.deferred {
                    if let Some(next) = view.contrast.deadline() {
                        deadline = deadline.min(next);
                    }
                }
            }
            // Diagnostic count only. Never expose readout values on the desktop.
            if view.hwnd != 0 && published != (view.hwnd, locator.probes()) {
                published = (view.hwnd, locator.probes());
                SetPropW(
                    view.hwnd,
                    windows_sys::w!("SpaceMonitor.Probes"),
                    published.1 as isize,
                );
            }
            if view.hwnd != 0 && rendered != (view.hwnd, view.frames) {
                rendered = (view.hwnd, view.frames);
                SetPropW(
                    view.hwnd,
                    windows_sys::w!("SpaceMonitor.Frames"),
                    rendered.1 as isize,
                );
            }
            // Do not publish a previous frame after a toggle or settings change.
            if let Ok(mut st) = state.try_lock() {
                st.appearance = appearance;
                if st.stamp == stamp && !hidden {
                    st.display = view.status(&locator, c.ink);
                }
            }
        }
    }
    drop(glass);
    view.clear();
    locator.reset();
    control.0.stop.store(true, Ordering::Release);
    sampler.thread().unpark();
    sampler
        .join()
        .map_err(|_| anyhow::anyhow!("流量线程异常"))??;
    Ok(())
}

#[cfg(test)]
fn test_state(book: Book) -> Shared {
    Arc::new(Mutex::new(State {
        ui: 0,
        sampler: None,
        notify: None,
        alerts: Alarms::default(),
        settings: Settings::default(),
        live: Live::default(),
        link: None,
        observation: Default::default(),
        app_epoch: 0,
        trend: Default::default(),
        book,
        folder: Default::default(),
        hidden: false,
        dashboard_until: None,
        dashboard_ready: None,
        display: Default::default(),
        appearance: Default::default(),
        status: String::new(),
        warning: None,
        notified: None,
        stamp: 0,
    }))
}

#[test]
fn heartbeat_uses_the_signal_with_a_bounded_unpaired_fallback() {
    for flag in [true, false] {
        assert_eq!(heartbeat_ms(true, [flag; 3]), 3000);
    }
    assert_eq!(heartbeat_ms(false, [false; 3]), 2000);
    assert_eq!(heartbeat_ms(false, [false, true, false]), 1000);
    let state = test_state(Book::new(
        book::Seed {
            app_day: Default::default(),
            apps: Default::default(),
            days: Default::default(),
            settings: None,
            notified: None,
        },
        |_| panic!("unexpected write"),
    ));
    let wake = Wake::new().unwrap();
    let mut st = state.lock().unwrap();
    st.notify = Some(wake.clone());
    st.changed();
    assert!(!wake.wait(0).unwrap());
    st.apply_settings(Settings::default());
    assert!(wake.wait(0).unwrap());
}

#[test]
fn sampler_wakes_for_shorter_interval_and_shutdown() {
    let state = test_state(Book::new(
        book::Seed {
            app_day: Default::default(),
            apps: Default::default(),
            days: Default::default(),
            settings: None,
            notified: None,
        },
        |_| panic!("no writes"),
    ));
    let control = Control::default();
    state.lock().unwrap().settings.interval = 3;
    let (tx, rx) = std::sync::mpsc::channel();
    let waiter = {
        let shared = state.clone();
        let ctrl = control.clone();
        std::thread::spawn(move || {
            shared.lock().unwrap().sampler = Some(std::thread::current());
            let next_meter = |last| next_sample(&shared, &ctrl, last, |_, _, _| None);
            let (first, _, _, _) = next_meter(None);
            tx.send(first.interval).unwrap();
            let (next, _, ending, _) = next_meter(Some(Instant::now()));
            assert!(!ending);
            tx.send(next.interval).unwrap();
            assert!(next_meter(Some(Instant::now())).2);
        })
    };
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 3);
    let mut settings = state.lock().unwrap().settings.clone();
    settings.interval = 0;
    state.lock().unwrap().apply_settings(settings);
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 0);
    control.0.stop.store(true, Ordering::Release);
    waiter.thread().unpark();
    waiter.join().unwrap();
}

#[test]
fn rapid_pause_resume_breaks_the_application_baseline_only() {
    let state = test_state(Book::new(
        book::Seed {
            app_day: Default::default(),
            apps: Default::default(),
            days: Default::default(),
            settings: None,
            notified: None,
        },
        |_| panic!("no writes"),
    ));
    let mut st = state.lock().unwrap();
    st.live.sample.speed = Some([42., 81.]);
    st.observation.status = Status::Active;
    st.observation.meta_tunnel([91, 150]);
    let initial = st.settings.clone();
    let epoch = st.app_epoch;
    let mut off = initial.clone();
    off.app_network = false;
    st.apply_settings(off);
    assert_eq!(st.observation.status, Status::Paused);
    assert!(st.observation.delta.is_empty());
    st.apply_settings(initial.clone());
    assert_ne!(st.app_epoch, epoch);
    assert_eq!(st.observation.status, Status::Starting);
    assert_eq!(st.live.sample.speed, Some([42., 81.]));
    let epoch = st.app_epoch;
    st.apply_settings(Settings {
        bits: !initial.bits,
        ..initial
    });
    assert_eq!(st.app_epoch, epoch);
}

#[test]
fn network_reply_matches_the_accounting_day_and_actual_interval() {
    let state = test_state(Book::new(
        book::Seed {
            app_day: "2026-01-01".into(),
            apps: Default::default(),
            days: Default::default(),
            settings: None,
            notified: None,
        },
        |_| panic!("network reads must not write"),
    ));
    for (index, ms) in [500, 1000, 2000, 5000].into_iter().enumerate() {
        state.lock().unwrap().settings.interval = index;
        let snap = editor_request(&state, Path::new(""), config::Action::Network).unwrap();
        assert_eq!(snap.settings.millis(), ms);
        assert_eq!(snap.network.unwrap().day, "2026-01-01");
    }
}

#[test]
fn status_read_is_volatile_and_does_not_expose_live_values() {
    let state = test_state(Book::new(
        book::Seed {
            app_day: Default::default(),
            apps: Default::default(),
            days: Default::default(),
            settings: None,
            notified: None,
        },
        |_| panic!("status reads must not write"),
    ));
    let status = config::DisplayStatus {
        mode: config::DisplayMode::Rotating,
        spacing: config::Spacing::MarginChanged,
        contrast: config::ContrastMode::DarkText,
    };
    {
        let mut st = state.lock().unwrap();
        st.settings.adapter = "private-network".into();
        st.live.sample.speed = Some([42., 81.]);
        st.display = status;
    }
    state.lock().unwrap().link = Some(config::Link {
        alias: "current".into(),
        ..Default::default()
    });
    state.lock().unwrap().settings.sensor_history = [false; 3];
    let live = editor_request(&state, Path::new(""), config::Action::Live).unwrap();
    assert_eq!(
        state.lock().unwrap().sensor_plan(Instant::now()),
        config::SensorPlan::default()
    );
    let Response::Now(bytes) =
        prepare_request(&state, Path::new(""), config::Action::Dashboard).unwrap()
    else {
        panic!("isolated station has no sampler");
    };
    let dashboard = serde_json::from_slice::<config::Reply>(&bytes)
        .unwrap()
        .unwrap();
    assert!(dashboard.adapters.is_empty());
    {
        let st = state.lock().unwrap();
        assert!(st.sensor_plan(Instant::now()).disk);
        assert_eq!(
            st.sensor_plan(st.dashboard_until.unwrap()),
            config::SensorPlan::default()
        );
    }
    assert_eq!(live.link.unwrap().alias, "current");
    assert!(!live.values[0].is_empty());
    assert!(live.adapters.is_empty() && live.settings.adapter.is_empty());
    let request =
        |hidden| editor_request(&state, Path::new(""), config::Action::Display(hidden)).unwrap();
    let snap = request(None);
    assert_eq!(snap.display, Some(status));
    assert_eq!(state.lock().unwrap().stamp, 0);
    assert!(snap.values.iter().all(String::is_empty));
    assert!(snap.adapters.is_empty() && snap.settings.adapter.is_empty());
    let mut raw = serde_json::to_value(snap).unwrap();
    assert!(raw["settings"].get("display").is_none());
    raw.as_object_mut().unwrap().remove("display");
    assert!(serde_json::from_value::<config::Snapshot>(raw)
        .unwrap()
        .display
        .is_none());
    assert!(request(Some(true)).hidden);
    assert_eq!(
        request(Some(false)).display.unwrap().mode,
        config::DisplayMode::Starting
    );
}

#[test]
fn traffic_receipt_gates_and_retries_marker() {
    let (tx, rx) = std::sync::mpsc::channel();
    let failed = std::sync::atomic::AtomicBool::new(false);
    let book = Book::new(
        book::Seed {
            app_day: Default::default(),
            apps: Default::default(),
            days: Default::default(),
            settings: None,
            notified: None,
        },
        move |update| {
            let book::Update::Notified(day) = update else {
                panic!()
            };
            ensure!(failed.swap(true, Ordering::SeqCst), "first write failed");
            tx.send(day)?;
            Ok(())
        },
    );
    let state = test_state(book);
    let mut c = Settings::default();
    c.enabled[0] = true;
    c.mb = true;
    let live = Live {
        day: [50 * 1048576; 2],
        ..Default::default()
    };
    let (_, day) = state
        .lock()
        .unwrap()
        .alerts
        .check(&c, &live, "2026-01-01", Instant::now());
    let (wake, ready) = std::sync::mpsc::sync_channel(1);
    let receipt = TrafficReceipt {
        day: day.unwrap(),
        state: state.clone(),
        wake,
    };
    let ctrl = Control::default();
    let mut delivery = book::Delivery::default();
    submit(&state, &ctrl, &mut delivery).unwrap();
    receipt.finish(true);
    ready.try_recv().unwrap();
    assert!(submit(&state, &ctrl, &mut delivery).is_err());
    assert!(rx.try_recv().is_err());
    submit(&state, &ctrl, &mut delivery).unwrap();
    assert_eq!(rx.try_recv().unwrap(), "2026-01-01");
    submit(&state, &ctrl, &mut delivery).unwrap();
    assert!(rx.try_recv().is_err());
}

#[cfg(test)]
#[test]
fn slow_nack_preserves_concurrent_samples() {
    use std::sync::{atomic::AtomicUsize, mpsc::channel};
    // Bound both rendezvous so a lock regression fails instead of hanging CI.
    let (started, wait_start) = channel();
    let (release, wait_release) = channel();
    let wait_release = Mutex::new(wait_release);
    let timeout = Duration::from_secs(5);
    let attempts = Arc::new(AtomicUsize::new(0));
    let n = attempts.clone();
    let book = Book::new(
        book::Seed {
            app_day: Default::default(),
            apps: Default::default(),
            days: Default::default(),
            settings: None,
            notified: None,
        },
        move |update| {
            let book::Update::Delta { sequence, batch } = update else {
                panic!()
            };
            let attempt = n.fetch_add(1, Ordering::SeqCst);
            let expected = if attempt < 2 { 10 } else { 20 };
            let h = batch.hours.values().next().unwrap();
            assert_eq!(sequence, if attempt < 2 { 1 } else { 2 });
            assert_eq!(
                (h.bytes, h.ms, h.net_ms),
                ([expected, expected * 2], 1000, 1000)
            );
            assert_eq!(h.metrics["upload"].peak, expected as f64);
            assert_eq!(h.metrics["upload"].weighted, (expected * 1000) as f64);
            assert_eq!(batch.unplaced["2026-01-01"], [2, 3]);
            if attempt == 0 {
                started.send(()).unwrap();
                wait_release.lock().unwrap().recv_timeout(timeout).unwrap();
                return book::SaveAck {
                    sequence: Some(sequence),
                    committed: false,
                }
                .check(Some(sequence));
            }
            Ok(())
        },
    );
    let state = test_state(book);
    let add = |v: i64| {
        let mut s = state
            .try_lock()
            .expect("writer must release state during IPC");
        let mut live = Live::default();
        live.sample.ms = 1000;
        live.sample.delta = [v, v * 2];
        live.sample.speed = Some([v as f64, 2. * v as f64]);
        let t = "2026-01-01T01:01:01".parse().unwrap();
        s.book.record(t, &live);
        live.sample.ms = 11000;
        live.sample.delta = [2, 3];
        s.book.record(t, &live);
    };
    add(10);
    let ctrl = Control::default();
    let mut delivery = book::Delivery::default();
    std::thread::scope(|scope| {
        let job = scope.spawn(|| submit(&state, &ctrl, &mut delivery));
        wait_start.recv_timeout(timeout).unwrap();
        add(20);
        release.send(()).unwrap();
        assert!(job.join().unwrap().is_err());
    });
    assert!(ctrl.0.saving_failed.load(Ordering::Acquire));
    submit(&state, &ctrl, &mut delivery).unwrap();
    submit(&state, &ctrl, &mut delivery).unwrap();
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert_eq!(state.lock().unwrap().book.history().sum(""), [34, 66]);
    assert!(!ctrl.0.saving_failed.load(Ordering::Acquire));
}

fn export_csv(history: book::History, dir: &Path) -> Result<String> {
    use std::io::Write;
    let name = Local::now().format("流量-%Y%m%d-%H%M%S.csv").to_string();
    fs::create_dir_all(dir)?;
    space_storage::checked_dir(dir)?;
    let path = dir.join(name);
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    writeln!(f, "\u{feff}日期,上传字节,下载字节,合计字节")?;
    for (k, [a, b]) in &history.days {
        writeln!(f, "{k},{a},{b},{}", a + b)?;
    }
    f.sync_all()?;
    Ok(path.display().to_string())
}
