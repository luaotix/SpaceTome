//! Own the statistics child independently of keyboard capture. Only launch a
//! browser after verifying the child, profile and loopback authority together.
use crate::recorder::Checkpoint;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use space_protocol::WEB_GENERATION_HEADER;
use space_transport as ipc;
use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddrV4, TcpStream},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, WAIT_FAILED},
    System::Threading::{WaitForMultipleObjects, WaitForSingleObject, INFINITE},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const HOST_NOTICE: u32 = WM_APP + 111;
pub fn module_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    if RT.get().is_none() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .ok()?;
        let _ = RT.set(rt);
    }
    RT.get()
}

// Register only modules with a real notification use case.
const NOTICE_SENDERS: &[(space_storage::install::Module, &str)] = &[(
    space_storage::install::Module::SpaceMonitor,
    "SpaceTome · 机况提醒",
)];
pub struct HostNotices {
    pub messages: mpsc::Receiver<ipc::HostNotice>,
    clicks: Option<tokio::task::JoinHandle<()>>,
    task: tokio::task::JoinHandle<()>,
}
impl HostNotices {
    pub fn listen(profile: PathBuf, main: HWND) -> Result<Self> {
        let rt = module_runtime().context("通知线程不可用")?;
        let clicks = {
            let root = profile.clone();
            Some(rt.spawn(async move {
                let mut listener = ipc::Listener::new(&root, ipc::Pipe::MonitorClick);
                loop {
                    let mut pipe = listener.accept().await;
                    if let Ok(action) = ipc::read_click(&mut pipe).await {
                        let id = match action {
                            ipc::ReadoutClick::Network => crate::view::TOGGLE_NETWORK,
                            ipc::ReadoutClick::Settings => crate::view::SYS_SETTINGS,
                        };
                        // This ACK covers admission to the UI queue only. The
                        // receiving window confirms activation independently.
                        let delivered = crate::activation::forward(main, id);
                        let ack = if delivered {
                            ipc::Ack::Confirmed
                        } else {
                            ipc::Ack::Unconfirmed
                        };
                        ipc::write_ack(&mut pipe, ack).await;
                    }
                }
            }))
        };
        let (tx, messages) = mpsc::sync_channel(8);
        let task = rt.spawn(async move {
            let mut listener = ipc::Listener::new(&profile, ipc::Pipe::HostNotice);
            loop {
                let mut pipe = listener.accept().await;
                if let Ok(text) = ipc::read_host_notice(&mut pipe, NOTICE_SENDERS).await {
                    ipc::write_ack(&mut pipe, enqueue_notice(&tx, text, main)).await;
                }
            }
        });
        Ok(Self {
            messages,
            task,
            clicks,
        })
    }
}
fn enqueue_notice(
    tx: &mpsc::SyncSender<ipc::HostNotice>,
    message: ipc::HostNotice,
    main: HWND,
) -> ipc::Ack {
    if tx.try_send(message).is_err() {
        return ipc::Ack::Unconfirmed;
    }
    // The timer also drains the queue. Lost wakeups must not cause duplicates.
    if main != 0 {
        unsafe {
            PostMessageW(main, HOST_NOTICE, 0, 0);
        }
    }
    ipc::Ack::Confirmed
}

#[test]
fn notice_backpressure_is_explicit() {
    let (tx, rx) = mpsc::sync_channel(1);
    let item = || ipc::HostNotice {
        title: "test",
        text: "fixture".into(),
    };
    assert_eq!(enqueue_notice(&tx, item(), 0), ipc::Ack::Confirmed);
    assert_eq!(enqueue_notice(&tx, item(), 0), ipc::Ack::Unconfirmed);
    assert_eq!(rx.try_iter().count(), 1);
    assert_eq!(enqueue_notice(&tx, item(), 0), ipc::Ack::Confirmed);
}
impl Drop for HostNotices {
    fn drop(&mut self) {
        self.task.abort();
        if let Some(clicks) = self.clicks.take() {
            clicks.abort();
        }
    }
}

pub const STATUS: u32 = WM_APP + 107;
pub const PANEL_READY: u32 = WM_APP + 110;
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum InputSync {
    #[default]
    Inactive,
    Confirmed,
    Unconfirmed,
}

#[derive(Deserialize, Clone, Default)]
pub struct Totals {
    pub day: String,
    pub keys: Option<u64>,
    pub chars: Option<u64>,
    // "stale" in the panel response describes only WindInput collection.
    #[serde(rename = "stale")]
    pub wind_pending: bool,
    #[serde(skip)]
    pub input: InputSync,
    #[serde(skip)]
    pub read_failed: bool,
    #[serde(rename = "todayKeys")]
    pub today_keys: Option<u64>,
    #[serde(default)]
    pub clicks: [Option<u64>; 2],
    #[serde(default)]
    pub writing: [Option<u64>; 2],
    #[serde(rename = "totalChars")]
    pub total_chars: Option<u64>,
    pub hours: [[Option<[u64; 24]>; 2]; 2],
    #[serde(default)]
    pub mean: [Option<[f64; 24]>; 2],
}

impl Totals {
    pub fn input_pending(&self) -> bool {
        self.input == InputSync::Unconfirmed
    }

    pub fn warning(&self, today: &str) -> Option<&'static str> {
        if self.read_failed {
            return Some("统计读取失败");
        }
        if self.day != today {
            return Some("等待今日统计");
        }
        match (self.input_pending(), self.wind_pending) {
            (true, true) => Some("键鼠待确认，清风待同步"),
            (true, false) => Some("键鼠待确认"),
            (false, true) => Some("清风待同步"),
            _ => None,
        }
    }
}

pub enum Page {
    Home,
    SpaceInput,
    SpaceMonitor,
    Network,
    Writing,
    Sound,
    Clipboard,
    Storage,
}
pub(crate) mod overview;
mod session;
use session::Session;
mod tabs;
mod traffic;
// The supervisor may be busy saving counts or reconnecting. Carry the UI
// request through that wait; never select a tab for a later foreground.
#[derive(Clone, Copy)]
pub(crate) struct Visit {
    trace: crate::activation::Trace,
    origin: crate::activation::Stamp,
    after_hide: Option<HWND>,
    start: Instant,
}
impl Visit {
    pub(crate) fn new(after_hide: Option<HWND>) -> Self {
        let origin = crate::activation::Stamp::at(crate::activation::current_target());
        let trace = crate::activation::take_trace(crate::activation::View::Browser);
        trace.mark("等待迹录");
        Self {
            trace,
            origin,
            after_hide,
            start: Instant::now(),
        }
    }
    fn allowed(self, browser: Option<HWND>) -> bool {
        let fg = space_platform::activation::foreground();
        self.start.elapsed() < Duration::from_secs(6)
            && self.origin.down == crate::popup::down_sequence()
            && (fg == self.origin.target || self.after_hide == Some(fg) || browser == Some(fg))
    }
}

pub enum Request {
    Traffic {
        start: chrono::NaiveDate,
        end: chrono::NaiveDate,
        reply: mpsc::Sender<space_monitor_core::apps::Totals>,
        wake: (HWND, u32),
    },
    Recorder(Option<Checkpoint>),
    Panel(mpsc::Sender<Option<Totals>>),
    Overview(overview::Job),
    Show {
        visit: Visit,
        checkpoint: bool,
        page: Page,
    },
    Save,
    Stop,
}
// Wake even on failure. A disconnected receiver must be observable before
// posting, otherwise the UI sees an empty channel and waits for its timer.
fn complete_report<T>(reply: mpsc::Sender<T>, result: Option<T>, wake: (HWND, u32)) {
    if let Some(data) = result {
        let _ = reply.send(data);
    }
    drop(reply);
    unsafe {
        PostMessageW(wake.0, wake.1, 0, 0);
    }
}

type Closing = tokio::sync::watch::Receiver<bool>;
#[derive(Clone)]
pub struct Commands {
    tx: mpsc::Sender<Request>,
    ready: space_platform::process::Wake,
}
impl Commands {
    pub(crate) fn new(tx: mpsc::Sender<Request>) -> std::io::Result<Self> {
        Ok(Self {
            tx,
            ready: space_platform::process::Wake::new()?,
        })
    }
    pub fn send(&self, request: Request) -> Result<(), mpsc::SendError<Request>> {
        if let Err(error) = self.tx.send(request) {
            if let Request::Show { visit, .. } = &error.0 {
                visit.trace.mark("请求投递失败");
            }
            return Err(error);
        }
        self.ready.signal();
        Ok(())
    }
}

struct Inbox {
    rx: mpsc::Receiver<Request>,
    ready: space_platform::process::Wake,
}
impl Inbox {
    // Drain queued requests before sleeping. Multiple sends can coalesce into
    // one wake, and the child can exit even while the UI is completely idle.
    fn next(&self, child: Option<&Child>, timeout: u32) -> Result<Request, mpsc::RecvTimeoutError> {
        match self.rx.try_recv() {
            Ok(cmd) => return Ok(cmd),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(mpsc::RecvTimeoutError::Disconnected)
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let handles = [
            self.ready.raw(),
            child.map_or(0, |p| p.as_raw_handle() as isize),
        ];
        let result = unsafe {
            WaitForMultipleObjects(1 + u32::from(child.is_some()), handles.as_ptr(), 0, timeout)
        };
        if result == WAIT_FAILED {
            return self.rx.recv_timeout(Duration::from_millis(1200));
        }
        self.rx.try_recv().map_err(|e| match e {
            mpsc::TryRecvError::Disconnected => mpsc::RecvTimeoutError::Disconnected,
            mpsc::TryRecvError::Empty => mpsc::RecvTimeoutError::Timeout,
        })
    }
}
#[test]
fn supervisor_waits_for_commands_and_process_exit() {
    use std::process::Stdio;
    let (tx, rx) = mpsc::channel();
    let tx = Commands::new(tx).unwrap();
    let inbox = Inbox {
        rx,
        ready: tx.ready.clone(),
    };
    let sender = tx.clone();
    let submit = thread::spawn(move || {
        thread::sleep(Duration::from_millis(30));
        sender.send(Request::Save).unwrap();
        sender.send(Request::Stop).unwrap();
    });
    assert!(matches!(inbox.next(None, 3000), Ok(Request::Save)));
    submit.join().unwrap();
    assert!(matches!(inbox.next(None, 0), Ok(Request::Stop)));
    // The second command may have set the event before the queue drained.
    let _ = inbox.next(None, 0);
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(matches!(
        inbox.next(Some(&child), 5000),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    assert!(child.try_wait().unwrap().is_some_and(|s| s.success()));
    drop(tx);
    assert!(matches!(
        inbox.next(None, 0),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

pub struct Service {
    stop: tokio::sync::watch::Sender<bool>,
    tx: Commands,
    events: mpsc::Receiver<(&'static str, bool)>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Service {
    pub fn new(profile: PathBuf, main: HWND) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let tx = Commands::new(tx)?;
        let inbox = Inbox {
            rx,
            ready: tx.ready.clone(),
        };
        let (updates, events) = mpsc::channel();
        ensure!(space_storage::daily_mode(), "需要从安装目录启动主程序");
        let binary = space_storage::install::Module::SpaceData.companion(&std::env::current_exe()?);
        let (stop, closing) = tokio::sync::watch::channel(false);
        let worker = thread::Builder::new()
            .name("activity-supervisor".into())
            .spawn(move || supervise(profile, main, binary, inbox, updates, closing))?;
        Ok(Self {
            stop,
            tx,
            events,
            thread: Some(worker),
        })
    }
    pub fn sender(&self) -> Commands {
        self.tx.clone()
    }
    pub fn request(&self, cmd: Request) -> Result<(), String> {
        self.tx.send(cmd).map_err(|_| "统计管理线程已退出".into())
    }
    pub fn notice(&self) -> Option<(&'static str, bool)> {
        self.events.try_recv().ok()
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.stop.send_replace(true);
        let _ = self.tx.send(Request::Stop);
        if let Some(t) = self.thread.take() {
            // Allow the child to finish its 7.5 s drain. An unresponsive
            // service must not trap the UI here forever. The child also
            // monitors the parent process independently.
            let deadline = Instant::now() + Duration::from_secs(9);
            while !t.is_finished() {
                if Instant::now() >= deadline {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _ = t.join();
        }
    }
}

// Wait on the existing recorder, never on the UI or input thread. A timeout
// does not cancel a write in progress and cannot confirm a later request.
fn flush_confirmed(recorder: Option<&Checkpoint>, closing: &mut Closing) -> bool {
    let Some(recorder) = recorder else {
        return false;
    };
    if *closing.borrow() {
        return false;
    }
    module_runtime().is_some_and(|rt| {
        rt.block_on(async {
            tokio::select! {
                biased;
                _=closing.changed()=>false,
                result=tokio::time::timeout(Duration::from_millis(1600), recorder.confirm())=>result.unwrap_or(false),
            }
        })
    })
}

fn panel_snapshot(
    closing: &Closing,
    active: bool,
    confirm: impl FnOnce() -> bool,
    read: impl FnOnce() -> Option<Totals>,
) -> Option<Totals> {
    let input = if !active {
        InputSync::Inactive
    } else if confirm() {
        InputSync::Confirmed
    } else {
        InputSync::Unconfirmed
    };
    if *closing.borrow() {
        return None;
    }
    let mut totals = read()?;
    totals.input = input;
    Some(totals)
}

// Startup ends at the first confirmed transaction on this child's input pipe.
// The supervisor still waits only for commands and child exit. Dropping the
// receiver on shutdown/replacement cancels even a sleeping retry.
fn check_recording(
    profile: PathBuf,
    pid: u32,
    wake: space_platform::process::Wake,
    notify: impl Fn(&'static str, bool) + Send + 'static,
) -> Option<tokio::sync::oneshot::Receiver<()>> {
    let Some(rt) = module_runtime() else {
        notify("无法检查统计写入，请重启本体后重试。", true);
        return None;
    };
    let (mut ready, checked) = tokio::sync::oneshot::channel();
    rt.spawn(async move {
        let started = Instant::now();
        let mut warned = false;
        let mut delay = Duration::from_millis(300);
        loop {
            let result = tokio::select! {
                biased;
                _ = ready.closed() => return,
                result = ipc::recording_ready(&profile, Some(pid)) => result,
            };
            if result.is_ok() {
                if ready.send(()).is_ok() {
                    wake.signal();
                    if warned {
                        notify("统计写入已恢复。", false);
                    }
                }
                return;
            }
            if !warned && started.elapsed() >= Duration::from_secs(6) {
                notify("数据服务已启动，但统计写入尚未就绪。请检查磁盘空间和目录权限，程序会自动重试。", true);
                warned = true;
            }
            tokio::select! {
                _ = ready.closed() => return,
                _ = tokio::time::sleep(delay) => {}
            }
            delay = (delay * 2).min(Duration::from_secs(30));
        }
    });
    Some(checked)
}

fn supervise(
    profile: PathBuf,
    main: HWND,
    binary: PathBuf,
    inbox: Inbox,
    updates: mpsc::Sender<(&'static str, bool)>,
    mut closing: Closing,
) {
    let notify = move |text: &'static str, error: bool| {
        if updates.send((text, error)).is_ok() {
            unsafe {
                PostMessageW(main, STATUS, 0, 0);
            }
        }
    };
    let mut child = None::<Arc<Session>>;
    let mut checking = None::<tokio::sync::oneshot::Receiver<()>>;
    let mut recorder: Option<Checkpoint> = None;
    let mut failures = 0usize;
    let mut retry = Instant::now();
    let mut request = None;
    let mut last = Instant::now();
    // Serialize browser requests without blocking child supervision or shutdown.
    let opened = std::sync::Arc::new(tokio::sync::Mutex::new(None));
    while !*closing.borrow() {
        if let Some(p) = &child {
            if !p.running() {
                child = None;
                checking = None;
                if failures == 1 || last.elapsed() > Duration::from_secs(60) {
                    notify(
                        "数据服务 SpaceData 已停止，稍后会自动重启。快捷键仍可使用。",
                        true,
                    );
                    last = Instant::now();
                }
            } else if checking.as_mut().is_some_and(|rx| rx.try_recv().is_ok()) {
                failures = 0;
                checking = None;
            }
        }
        if *closing.borrow() {
            break;
        }
        if child.is_none() && (retry <= Instant::now() || request.is_some()) {
            let result = launch(&binary, &profile);
            failures = (failures + 1).min(5);
            retry = Instant::now() + Duration::from_secs(1 << failures);
            match result {
                Ok(p) => {
                    checking = check_recording(
                        profile.clone(),
                        p.id(),
                        inbox.ready.clone(),
                        notify.clone(),
                    );
                    child = Some(Arc::new(Session::new(p, profile.clone())));
                }
                Err(_) if failures == 1 || last.elapsed() > Duration::from_secs(60) => {
                    notify(
                        "无法启动数据服务 SpaceData，请检查程序和统计库。快捷键可继续使用，计数会暂存本机。",
                        true,
                    );
                    last = Instant::now();
                }
                _ => {}
            }
        }
        if *closing.borrow() {
            break;
        }
        match request.take() {
            Some(Request::Show {
                visit,
                checkpoint,
                page,
            }) => {
                visit.trace.mark("已送达");
                if checkpoint
                    && !flush_confirmed(recorder.as_ref(), &mut closing)
                    && !*closing.borrow()
                {
                    notify("尚未确认最新计数，先显示已保存的统计。", true);
                }
                if let (Some(rt), Some(p)) = (module_runtime(), child.as_ref()) {
                    let (session, opened, stop, notify) =
                        (p.clone(), opened.clone(), closing.clone(), notify.clone());
                    rt.spawn(async move {
                        let mut guard = opened.lock_owned().await;
                        if *stop.borrow() {
                            return;
                        }
                        let _ = rt.spawn_blocking(move || {
                            match show(&session, page, &mut guard, &stop, visit) {
                                Ok(result) => visit.trace.mark(result),
                                Err(_) => {
                                    visit.trace.mark("迹录请求未完成");
                                    if !*stop.borrow() {
                                        notify("暂时无法打开迹录网页。请稍后重试，并检查 Chrome 或 Chromium 版 Edge。", true);
                                    }
                                }
                            }
                        }).await;
                    });
                } else {
                    visit.trace.mark("迹录服务未就绪");
                    notify("未能启动迹录，请检查本地统计服务。", true);
                }
            }
            Some(Request::Traffic {
                start,
                end,
                reply,
                wake,
            }) => {
                if let (Some(rt), Some(p)) = (module_runtime(), child.as_ref()) {
                    let session = p.clone();
                    rt.spawn_blocking(move || {
                        let result = traffic::read(&session, start, end).ok();
                        complete_report(reply, result, wake);
                    });
                } else {
                    complete_report(reply, None, wake);
                }
            }
            Some(Request::Overview(job)) => {
                if let (Some(rt), Some(p)) = (module_runtime(), child.as_ref()) {
                    let session = p.clone();
                    rt.spawn_blocking(move || job.run(&session));
                } else {
                    job.complete(None);
                }
            }
            Some(Request::Panel(reply)) => {
                if let (Some(rt), Some(p)) = (module_runtime(), child.as_ref()) {
                    let (session, stop) = (p.clone(), closing.clone());
                    let writer = recorder.clone();
                    let active = !crate::space_input::paused();
                    rt.spawn_blocking(move || {
                        if *stop.borrow() {
                            return;
                        }
                        let totals = panel_snapshot(
                            &stop,
                            active,
                            || flush_confirmed(writer.as_ref(), &mut stop.clone()),
                            || session.query("POST /api/activity/panel", 64 * 1024).ok(),
                        );
                        if !*stop.borrow() && reply.send(totals).is_ok() {
                            unsafe {
                                PostMessageW(main, PANEL_READY, 0, 0);
                            }
                        }
                    });
                } else if reply.send(None).is_ok() {
                    unsafe {
                        PostMessageW(main, PANEL_READY, 0, 0);
                    }
                }
            }
            Some(Request::Save) => {
                if flush_confirmed(recorder.as_ref(), &mut closing) {
                    notify("键鼠统计已保存。", false);
                } else {
                    notify(
                        "键鼠统计尚未确认保存。请保持程序运行，检查磁盘空间和目录权限后重试。",
                        true,
                    );
                }
            }
            _ => {}
        }
        let timeout = if child.is_none() {
            retry.saturating_duration_since(Instant::now()).as_millis() as u32 + 1
        } else {
            INFINITE
        };
        match inbox.next(child.as_ref().map(|p| &p.process), timeout) {
            Ok(Request::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Request::Recorder(next)) => recorder = next,
            Ok(cmd) => request = Some(cmd),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    drop(checking);
    if let Some(session) = child {
        if session.running() {
            let child = &session.process;
            let stop = profile
                .join("Runtime")
                .join(format!("activity-stop-{}", child.id()));
            let _ = fs::File::create_new(stop);
            unsafe {
                WaitForSingleObject(child.as_raw_handle() as isize, 7500);
            }
            // A slow write may still be draining. The service also watches
            // its parent handle and exits on its own after draining.
        }
    }
}
fn launch(binary: &Path, profile: &Path) -> Result<Child> {
    space_storage::check_file(binary)?;
    let file = profile.join("Data/SpaceData/SpaceData.db");
    space_storage::check_file(&file)?;
    ensure!(fs::metadata(file)?.len() > 0, "日用库缺失");
    Ok(Command::new(binary)
        .current_dir(binary.parent().unwrap())
        .creation_flags(0x08000000)
        .arg("--daily")
        .arg("--parent")
        .arg(std::process::id().to_string())
        .spawn()?)
}
#[derive(Deserialize, Clone, PartialEq, Eq)]
struct Endpoint {
    pid: u32,
    profile: String,
    url: String,
    generation: String,
}
fn publication(profile: &Path, pid: u32) -> Result<Endpoint> {
    let file = fs::File::open(profile.join("Runtime/activity.json"))?;
    let mut raw = Vec::new();
    file.take(1025).read_to_end(&mut raw)?;
    ensure!(raw.len() <= 1024, "无效端点");
    let ep: Endpoint = serde_json::from_slice(&raw)?;
    ensure!(
        ep.pid == pid
            && ep.profile == space_protocol::id(profile)
            && (1..=64).contains(&ep.generation.len())
            && ep.generation.bytes().all(|b| b.is_ascii_alphanumeric()),
        "实例标识不符"
    );
    let socket = ep
        .url
        .strip_prefix("http://")
        .context("无效地址")?
        .parse::<SocketAddrV4>()?;
    ensure!(
        *socket.ip() == std::net::Ipv4Addr::LOCALHOST
            && socket.port() != 0
            && format!("http://{socket}") == ep.url,
        "仅限回环地址"
    );
    Ok(ep)
}
fn health(ep: &Endpoint) -> Result<()> {
    let body: serde_json::Value = query(ep, "GET /health", 8192, Duration::from_millis(500))?;
    ensure!(
        body["engine"] == "rust"
            && body["pid"] == ep.pid
            && body["profile"] == ep.profile
            && body["generation"] == ep.generation,
        "健康检查标识不符"
    );
    Ok(())
}
fn query<T: serde::de::DeserializeOwned>(
    ep: &Endpoint,
    request: &str,
    limit: u64,
    timeout: Duration,
) -> Result<T> {
    let socket = ep
        .url
        .strip_prefix("http://")
        .context("无效统计端点")?
        .parse::<SocketAddrV4>()?;
    let started = Instant::now();
    let budget = || {
        timeout
            .checked_sub(started.elapsed())
            .context("统计请求超时")
    };
    let short = Duration::from_millis(500);
    let mut tcp = TcpStream::connect_timeout(&socket.into(), short.min(budget()?))?;
    tcp.set_write_timeout(Some(short.min(budget()?)))?;
    write!(
        tcp,
        "{request} HTTP/1.1\r\nHost: {socket}\r\nOrigin: {}\r\n{WEB_GENERATION_HEADER}: {}\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n",
        ep.url, ep.generation
    )?;
    tcp.set_read_timeout(Some(budget()?))?;
    let mut response = String::new();
    tcp.take(limit.saturating_add(1))
        .read_to_string(&mut response)?;
    ensure!((response.len() as u64) <= limit, "统计响应过大");
    ensure!(response.starts_with("HTTP/1.1 200 "), "无法读取统计");
    let (head, body) = response.split_once("\r\n\r\n").context("统计响应不完整")?;
    let mut generations = head.lines().filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(WEB_GENERATION_HEADER)
            .then(|| value.trim())
    });
    ensure!(
        generations.next() == Some(ep.generation.as_str()) && generations.next().is_none(),
        "迹录网页标识不符"
    );
    Ok(serde_json::from_str(body)?)
}
fn chromium_path() -> Option<PathBuf> {
    [
        "Google/Chrome/Application/chrome.exe",
        "Microsoft/Edge/Application/msedge.exe",
    ]
    .iter()
    .find_map(|file| {
        ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(file))
            .find(|p| p.is_file())
    })
}

// A same-origin tab reconnects every two seconds after the listener stops.
// Give it the same grace as a newly opened tab, but never wait for an old port.
fn opening_since(opened: Option<&(Endpoint, Instant)>, next: &Endpoint) -> Option<Instant> {
    let (previous, at) = opened?;
    if previous.url != next.url {
        return None;
    }
    Some(if previous == next {
        *at
    } else {
        Instant::now()
    })
}

#[test]
fn only_a_previous_tab_on_the_same_origin_gets_reconnection_time() {
    let mut endpoint = Endpoint {
        pid: 7,
        profile: "test".into(),
        url: "http://127.0.0.1:12345".into(),
        generation: "first".into(),
    };
    let at = Instant::now() - Duration::from_secs(10);
    let opened = (endpoint.clone(), at);
    assert_eq!(opening_since(None, &endpoint), None);
    assert_eq!(opening_since(Some(&opened), &endpoint), Some(at));
    endpoint.generation = "second".into();
    let restored = Instant::now();
    assert!(opening_since(Some(&opened), &endpoint).unwrap() >= restored);
    endpoint.url = "http://127.0.0.1:23456".into();
    assert_eq!(opening_since(Some(&opened), &endpoint), None);
}

fn show(
    session: &Session,
    page: Page,
    opened: &mut Option<(Endpoint, Instant)>,
    stop: &Closing,
    visit: Visit,
) -> Result<&'static str> {
    show_with(session, page, opened, stop, visit, |target| {
        launch_browser(session, target)
    })
}

fn show_with(
    session: &Session,
    page: Page,
    opened: &mut Option<(Endpoint, Instant)>,
    stop: &Closing,
    visit: Visit,
    launch: impl FnOnce(&str) -> Result<()>,
) -> Result<&'static str> {
    let until = Instant::now() + Duration::from_secs(3);
    let section = match page {
        Page::Home => "",
        Page::SpaceInput => "keyboard-overview",
        Page::SpaceMonitor => "monitor-overview",
        Page::Network => "monitor-apps",
        Page::Writing => "writing-history",
        Page::Sound => "sound-overview",
        Page::Clipboard => "clipboard-overview",
        Page::Storage => "activity-storage",
    };
    // Only the lookup may reconnect. Browser launch and navigation are final.
    loop {
        ensure!(!*stop.borrow(), "本体正在退出");
        if !visit.allowed(None) {
            return Ok("前台变化或请求过期");
        }
        ensure!(Instant::now() < until, "迹录启动超时");
        if let Ok(web) = session.web() {
            let since = opening_since(opened.as_ref(), web.endpoint());
            match tabs::activate(&web, section, since, stop, until, visit)? {
                tabs::Handoff::Reconnect => {}
                tabs::Handoff::Cancelled => return Ok("前台变化或请求过期"),
                state @ (tabs::Handoff::Activated | tabs::Handoff::Background) => {
                    *opened = Some((web.endpoint().clone(), Instant::now()));
                    return Ok(if matches!(state, tabs::Handoff::Activated) {
                        "已置前·自管焦点"
                    } else {
                        "已找到标签·未置前"
                    });
                }
                tabs::Handoff::Missing => {
                    let mut target = web.endpoint().url.clone();
                    if !section.is_empty() {
                        target.push_str("/#");
                        target.push_str(section);
                    }
                    ensure!(!*stop.borrow(), "本体正在退出");
                    if web.validate().is_ok() {
                        if !visit.allowed(None) {
                            return Ok("前台变化或请求过期");
                        }
                        launch(&target)?;
                        *opened = Some((web.endpoint().clone(), Instant::now()));
                        return Ok("已请求浏览器打开");
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(80));
    }
}

fn launch_browser(session: &Session, target: &str) -> Result<()> {
    let chrome = chromium_path();
    let private = space_storage::isolated_station();
    let Some(chrome) = chrome else {
        ensure!(!private, "隔离浏览器不可用");
        let status = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                0,
                crate::native::wide("open").as_ptr(),
                crate::native::wide(target).as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        ensure!(status > 32, "无法启动浏览器");
        return Ok(());
    };
    let mut cmd = Command::new(chrome);
    if private {
        let storage = session.profile.with_file_name("TrialBrowser");
        if storage.try_exists()? {
            space_storage::checked_dir(&storage)?;
        }
        cmd.arg(format!("--user-data-dir={}", storage.display()))
            .args([
                "--disable-sync",
                "--disable-background-mode",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
            ]);
    }
    cmd.arg("--new-tab").arg(target).spawn()?;
    Ok(())
}

#[cfg(test)]
pub(crate) fn modal_fixture() -> (
    Service,
    HostNotices,
    mpsc::Receiver<Request>,
    mpsc::Sender<(&'static str, bool)>,
    mpsc::SyncSender<ipc::HostNotice>,
) {
    let (tx, requests) = mpsc::channel();
    let (status, events) = mpsc::channel();
    let (notices, messages) = mpsc::sync_channel(8);
    let task = module_runtime().unwrap().spawn(async {});
    (
        Service {
            tx: Commands::new(tx).unwrap(),
            events,
            stop: tokio::sync::watch::channel(false).0,
            thread: None,
        },
        HostNotices {
            messages,
            task,
            clicks: None,
        },
        requests,
        status,
        notices,
    )
}

#[test]
fn panel_queries_committed_values_after_the_checkpoint_even_if_unconfirmed() {
    use std::cell::Cell;
    let (stop, closing) = tokio::sync::watch::channel(false);
    for (active, confirmed, expected) in [
        (false, false, InputSync::Inactive),
        (true, false, InputSync::Unconfirmed),
        (true, true, InputSync::Confirmed),
    ] {
        for wind_pending in [false, true] {
            let asked = Cell::new(false);
            let totals = panel_snapshot(
                &closing,
                active,
                || {
                    assert!(active);
                    asked.set(true);
                    confirmed
                },
                || {
                    assert_eq!(asked.get(), active);
                    Some(Totals {
                        day: "2026-12-25".into(),
                        today_keys: Some(0),
                        wind_pending,
                        ..Default::default()
                    })
                },
            )
            .unwrap();
            assert_eq!(totals.input, expected);
            assert_eq!(totals.today_keys, Some(0));
            assert_eq!(totals.wind_pending, wind_pending);
            assert_eq!(totals.warning("2026-12-26"), Some("等待今日统计"));
            let title = totals.warning("2026-12-25").unwrap_or_default();
            assert_eq!(title.contains("键鼠"), active && !confirmed);
            assert_eq!(title.contains("清风"), wind_pending);
        }
    }
    assert!(panel_snapshot(&closing, true, || true, || None).is_none());
    assert!(panel_snapshot(
        &closing,
        true,
        || {
            stop.send_replace(true);
            false
        },
        || panic!("shutdown must not start a new query")
    )
    .is_none());
}
