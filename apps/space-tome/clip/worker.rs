//! A bounded pipeline. Never await storage, reread files, decode thumbnails
//! or replay a clipboard operation on the host's input or UI threads.
use super::{
    activity::{self, Via, Volume},
    catalog::Tab,
    media::{self, Pixels},
    native::{self, Observation, Output, Target},
    qc::transient::{ClipboardObservation, TransientClipboardFilter},
    tools::{self, Loaded},
    transfer::{self, Method, Payload, Scratch},
    WAKE,
};
use anyhow::Context;
use space_core::{clip::*, clipboard_stats::Content};
use space_platform::clipboard::Owner;
use space_transport as ipc;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

/// Only the paired control knows whether it actually accepted the insertion.
/// These counters travel with the payload and return only after that check.
pub(super) struct Inserted {
    ids: Vec<i64>,
    content: Content,
    via: Via,
    plain: bool,
}
pub(super) enum Job {
    Inserted(Inserted, Option<(i64, &'static str)>),
    Observed(Observation, Instant, i64, Option<u32>),
    Color(native::ColorSource, String, i64, Option<u32>),
    SystemPaste {
        target: Target,
        sequence: u32,
        app: String,
        inferred: bool,
        stamp: i64,
    },
    Report,
    Storage,
    StatsReady,
    ResetSource,
    List(Query, u64),
    Preview(i64, u64),
    Card(i64, u64),
    Transfer(Query, Vec<i64>, Method, bool),
    Dragged(Vec<i64>, Option<Scratch>, Option<i64>),
    Selection(Query, Option<(i64, i64)>, u64),
    Update(Edit, Option<space_core::snippets::Badge>),
    Action(Action, u32),
    LoadTools(Tab),
    ClearRecent(Tab),
    ForgetFace(String),
    ToolText(Tab, String, Option<Target>, u32),
    UsedTool(Tab, String),
    Quit,
}
impl Job {
    // The UI has confirmed the delivery. Sample the policy and time now.
    // A mode change or orderly exit can clear ROUTE before the queue drains.
    pub fn inserted(data: Inserted, target: &'static str) -> Self {
        Self::Inserted(
            data,
            activity::self_enabled(target).then(|| (chrono::Utc::now().timestamp_millis(), target)),
        )
    }
    pub fn dragged(ids: Vec<i64>, scratch: Option<Scratch>) -> Self {
        Self::Dragged(
            ids,
            scratch,
            activity::enabled().then(|| chrono::Utc::now().timestamp_millis()),
        )
    }
}
#[derive(Clone, Copy)]
pub(super) enum Action {
    Copy(i64),
    Paste(Pick, Target, Via),
    Plain(Target),
    Store(u8, Target),
}
pub(super) enum Notice {
    Today([i64; 2]),
    Storage(Option<Storage>),
    StorageChanged,
    Insert(usize, Inserted, String),
    Selected(Query, u64, Vec<i64>),
    Drag(u64, Output<(Vec<i64>, Payload)>),
    Exported(transfer::Exported),
    DeliveryFailed(String),
    Saved(i64),
    SaveFailed(&'static str),
    Listed(
        Query,
        Page,
        Vec<(i64, Pixels)>,
        Arc<crate::view::wenxia::Badges>,
    ),
    ListFailed(Query),
    Detail(
        Entry,
        Option<Pixels>,
        super::rich::Preview,
        Option<Arc<Vec<u8>>>,
    ),
    Card(i64, u64, Option<Pixels>, Option<super::rich::Document>),
    Tools(Tab, Output<Loaded>),
    Returned(Target),
    Promoted {
        from: i64,
        to: i64,
    },
    Reordered(Query, i64, usize),
    Changed,
    Status(&'static str),
    Error(&'static str),
}
// A full thumbnail/list channel must not strand the settings page in
// "loading". Keep only the latest reply and coalesce invalidations. A
// failure reply (Some(None)) is also a completion. No waiting or polling.
#[derive(Default)]
struct Pending {
    storage: Option<Option<Storage>>,
    storage_changed: bool,
    changed: bool,
    failure: Option<String>,
}

#[derive(Clone)]
pub(super) struct Post {
    pub main: HWND,
    tx: SyncSender<Notice>,
    pending: Arc<Mutex<Pending>>,
}
impl Post {
    fn enqueue(&self, event: Notice) -> bool {
        let event = match event {
            Notice::Storage(_) | Notice::Changed | Notice::StorageChanged => event,
            other => match self.tx.try_send(other) {
                Ok(()) => return true,
                Err(mpsc::TrySendError::Full(error @ Notice::DeliveryFailed(_))) => error,
                Err(_) => return false,
            },
        };
        let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
        match event {
            Notice::Storage(data) => pending.storage = Some(data),
            Notice::StorageChanged => pending.storage_changed = true,
            Notice::Changed => pending.changed = true,
            Notice::DeliveryFailed(msg) => pending.failure = Some(msg),
            _ => unreachable!(),
        }
        true
    }
    pub fn notify(&self, event: Notice) -> bool {
        self.enqueue(event) && unsafe { PostMessageW(self.main, WAKE, 0, 0) != 0 }
    }
    pub fn drain(&self, rx: &Receiver<Notice>) -> Vec<Notice> {
        let mut events: Vec<_> = rx.try_iter().collect();
        let pending = std::mem::take(&mut *self.pending.lock().unwrap_or_else(|p| p.into_inner()));
        if let Some(reply) = pending.storage {
            events.push(Notice::Storage(reply));
        }
        if pending.changed {
            events.push(Notice::Changed);
        } else if pending.storage_changed {
            events.push(Notice::StorageChanged);
        }
        if let Some(msg) = pending.failure {
            events.push(Notice::DeliveryFailed(msg));
        }
        events
    }
}
#[derive(Clone)]
pub(super) struct Queue {
    pub jobs: SyncSender<Job>,
    pub post: Post,
    pub list: Arc<AtomicU64>,
    pub detail: Arc<AtomicU64>,
    pub card: Arc<AtomicU64>,
    bytes: Arc<AtomicUsize>,
    stopping: Arc<AtomicBool>,
    receipt: Arc<AtomicU8>,
}

impl Queue {
    const CONFIRMED: u8 = 1;
    const RETRY: u8 = 2;

    pub(super) fn settled(&self, confirmed: bool) {
        // Store before waking. A full channel guarantees another job will
        // run, and a failure must still schedule a retry if results overlap.
        let status = if confirmed {
            Self::CONFIRMED
        } else {
            Self::RETRY
        };
        self.receipt.fetch_max(status, Ordering::Release);
        let _ = self.jobs.try_send(Job::StatsReady);
    }

    fn take_receipt(&self) -> Option<bool> {
        // One consumer. Avoid an atomic write in the common case.
        if self.receipt.load(Ordering::Acquire) == 0 {
            return None;
        }
        Some(self.receipt.swap(0, Ordering::Acquire) == Self::CONFIRMED)
    }

    fn stop(&self) {
        // The writer holds a sender for checkpoint receipts. A full channel
        // cannot accept Quit and will never disconnect on its own.
        self.stopping.store(true, Ordering::Release);
        let _ = self.jobs.try_send(Job::Quit);
    }

    fn next(&self, rx: &Receiver<Job>, deadline: Option<Instant>) -> Result<Job, RecvTimeoutError> {
        if self.stopping.load(Ordering::Acquire) {
            return Ok(rx.try_recv().unwrap_or(Job::Quit));
        }
        match deadline {
            Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        }
    }
}
pub(super) struct Worker {
    pub queue: Queue,
    pub notices: Receiver<Notice>,
    thread: Option<JoinHandle<()>>,
    monitor: Option<(clipboard_win::monitor::Shutdown, JoinHandle<()>)>,
}
fn reserve(bytes: &AtomicUsize, size: usize) -> bool {
    bytes
        .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            current
                .checked_add(size)
                .filter(|&total| total <= MAX_CONTENT)
        })
        .is_ok()
}
#[test]
fn observation_budget_cannot_overshoot_or_wrap() {
    let bytes = AtomicUsize::new(MAX_CONTENT - 1);
    assert!(!reserve(&bytes, 2));
    assert!(!reserve(&bytes, usize::MAX));
    assert!(reserve(&bytes, 1));
    assert!(!reserve(&bytes, 1));
    assert_eq!(bytes.load(Ordering::Acquire), MAX_CONTENT);
}
fn finish(task: JoinHandle<()>) {
    // An unrelated delayed renderer can stop servicing window messages. Never
    // let that process hold up a SpaceTome exit or a profile transfer.
    let started = Instant::now();
    while !task.is_finished() && started.elapsed() < Duration::from_millis(900) {
        thread::sleep(Duration::from_millis(8));
    }
    if task.is_finished() {
        let _ = task.join();
    }
}
impl Worker {
    pub fn start(main: HWND) -> Output<Self> {
        let (queue, rx, notices) = channels(main);
        let running = queue.clone();
        let root = space_storage::profile();
        let thread = thread::Builder::new()
            .name("SpaceClip".into())
            .spawn(move || run(root, rx, running))
            .map_err(|_| "无法启动剪藏")?;
        Ok(Self {
            queue,
            notices,
            thread: Some(thread),
            monitor: None,
        })
    }
    pub fn listen(&mut self, on: bool) -> Output<()> {
        if !on {
            if let Some((stop, task)) = self.monitor.take() {
                drop(stop);
                finish(task);
            }
        } else if self.monitor.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            let queue = self.queue.clone();
            let task = thread::Builder::new()
                .name("SpaceClip.Listener".into())
                .spawn(move || {
                    let Ok(mut monitor) = clipboard_win::Monitor::new() else {
                        return;
                    };
                    let Some(owner) = Owner::new() else { return };
                    let mut seen = native::sequence();
                    let mut captured = None;
                    if tx.send(monitor.shutdown_channel()).is_err() {
                        return;
                    }
                    while let Ok(true) = monitor.recv() {
                        let current = native::sequence();
                        if current == seen {
                            continue;
                        }
                        seen = current;
                        let observed = Instant::now();
                        let stamp = chrono::Utc::now().timestamp_millis();
                        let Some(prefs) = super::active() else {
                            continue;
                        };
                        let Some((shot, read_through)) =
                            native::observe(&owner, &prefs, current, captured)
                        else {
                            continue;
                        };
                        if super::active().is_none() {
                            continue;
                        }
                        seen = read_through;
                        let size = shot.bytes();
                        let reserved = reserve(&queue.bytes, size);
                        if !reserved
                            || queue
                                .jobs
                                .try_send(Job::Observed(
                                    shot,
                                    observed,
                                    stamp,
                                    prefs.statistics.then_some(read_through),
                                ))
                                .is_err()
                        {
                            if reserved {
                                queue.bytes.fetch_sub(size, Ordering::AcqRel);
                            }
                            queue
                                .post
                                .notify(Notice::Error("剪藏队列已满，本次复制未记录"));
                        } else {
                            captured = Some(read_through);
                        }
                    }
                })
                .map_err(|_| "无法启动剪贴板监听")?;
            let control = rx
                .recv_timeout(Duration::from_millis(1200))
                .map_err(|_| "剪贴板监听不可用")?;
            self.monitor = Some((control, task));
        }
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.listen(false);
        self.queue.stop();
        if let Some(t) = self.thread.take() {
            finish(t);
        }
    }
}
#[test]
fn storage_and_failed_deliveries_survive_a_full_ui_queue() {
    let (queue, _jobs, notices) = channels(0);
    let post = &queue.post;
    for _ in 0..32 {
        assert!(post.enqueue(Notice::Status("忙")));
    }
    assert!(!post.enqueue(Notice::Status("忙")));
    let budget = Budget {
        used: 5,
        limit: None,
    };
    let data = Storage {
        images: budget,
        text: budget,
        disk: 15,
        backup: None,
    };
    for _ in 0..100 {
        assert!(post.enqueue(Notice::Storage(None)));
        assert!(post.enqueue(Notice::StorageChanged));
        assert!(post.enqueue(Notice::Changed));
    }
    assert!(post.enqueue(Notice::Storage(Some(data.clone()))));
    assert!(post.enqueue(Notice::DeliveryFailed("粘贴失败".into())));
    let events = post.drain(&notices);
    assert_eq!(events.len(), 35);
    assert!(
        matches!(&events[32..],[Notice::Storage(Some(d)),Notice::Changed,Notice::DeliveryFailed(e)] if *d==data && e=="粘贴失败")
    );
    assert!(post.drain(&notices).is_empty());
    assert!(post.enqueue(Notice::Storage(None)));
    assert!(post.enqueue(Notice::StorageChanged));
    assert!(matches!(
        &post.drain(&notices)[..],
        [Notice::Storage(None), Notice::StorageChanged]
    ));
}

fn channels(main: HWND) -> (Queue, Receiver<Job>, Receiver<Notice>) {
    let (jobs, rx) = mpsc::sync_channel(32);
    let (tx, notices) = mpsc::sync_channel(32);
    let queue = Queue {
        jobs,
        post: Post {
            main,
            tx,
            pending: Default::default(),
        },
        bytes: Default::default(),
        list: Default::default(),
        detail: Default::default(),
        card: Default::default(),
        stopping: Default::default(),
        receipt: Default::default(),
    };
    (queue, rx, notices)
}

#[test]
fn statistics_receipts_survive_a_full_queue_and_idle_wakeup() {
    let (queue, rx, _) = channels(0);
    assert_eq!(queue.take_receipt(), None);
    while queue.jobs.try_send(Job::ResetSource).is_ok() {}
    queue.settled(false);
    queue.settled(true);
    assert!(matches!(queue.next(&rx, None), Ok(Job::ResetSource)));
    assert_eq!(queue.take_receipt(), Some(false));
    assert_eq!(queue.take_receipt(), None);
    rx.try_iter().for_each(drop);
    queue.settled(true);
    assert!(matches!(rx.try_recv(), Ok(Job::StatsReady)));
    assert_eq!(queue.take_receipt(), Some(true));
    assert_eq!(queue.take_receipt(), None);
}

#[test]
fn shutdown_drains_even_a_full_queue_without_waiting_for_another_wakeup() {
    let (queue, rx, _) = channels(0);
    let mut queued = 0;
    while queue.jobs.try_send(Job::ResetSource).is_ok() {
        queued += 1;
    }
    queue.stop();
    for _ in 0..queued {
        assert!(matches!(queue.next(&rx, None), Ok(Job::ResetSource)));
    }
    assert!(matches!(
        queue.next(&rx, Some(Instant::now())),
        Ok(Job::Quit)
    ));
}

struct Writer {
    owner: Owner,
    pastes: native::PasteSeries,
    root: PathBuf,
    q: Queue,
    pending: TransientClipboardFilter,
    changed: bool,
    leases: Vec<(Instant, Scratch)>,
    book: activity::Book,
    badges: Option<Arc<crate::view::wenxia::Badges>>,
}
async fn exchange(
    root: &std::path::Path,
    cmd: Command,
    parts: Parts,
) -> anyhow::Result<(Reply, Parts)> {
    let buf = encode(&cmd, &parts)?;
    drop(cmd);
    drop(parts);
    let answer = tokio::time::timeout(Duration::from_secs(12), async {
        let mut pipe = ipc::clip_client(root).await?;
        ipc::clip_write(&mut pipe, &buf).await?;
        let data = ipc::clip_read(&mut pipe).await?;
        let _ = pipe.write_u8(1).await;
        Ok::<_, anyhow::Error>(data)
    })
    .await??;
    decode(&answer)
}

pub(crate) fn reload_limits(root: PathBuf) {
    if let Some(rt) = crate::service::module_runtime() {
        rt.spawn(async move {
            for attempt in 0..3 {
                if matches!(
                    exchange(&root, Command::ReloadLimits, vec![]).await,
                    Ok((Reply::Empty, _))
                ) {
                    if let Ok(r) = super::ROUTE.read() {
                        if let Some(r) = r.as_ref() {
                            r.queue.post.notify(Notice::StorageChanged);
                        }
                    }
                    return;
                }
                if attempt < 2 {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
        });
    }
}

impl Writer {
    fn request(&self, cmd: Command, parts: Parts) -> Output<(Reply, Parts)> {
        fn call(
            root: &std::path::Path,
            cmd: Command,
            parts: Parts,
        ) -> anyhow::Result<(Reply, Parts)> {
            let rt = crate::service::module_runtime().context("SpaceData")?;
            rt.block_on(exchange(root, cmd, parts))
        }
        match call(&self.root, cmd, parts) {
            Ok((Reply::ImageUnreadable, _)) => Err("无法读取原始图片，已取消操作"),
            Ok((Reply::Failed, _)) => Err("剪藏数据库操作失败，请检查分组名称或本地数据"),
            Ok(reply) => Ok(reply),
            Err(_) => Err("未能连接 SpaceData，剪藏暂时不可用"),
        }
    }
    fn summary(&mut self) {
        if !super::ui::visible() || !activity::enabled() {
            return;
        }
        let date = chrono::Local::now().format("%Y-%m-%d").to_string();
        if !self.book.footer.as_ref().is_some_and(|f| f.0 == date) {
            let provisional = self.book.checkpoint_pending();
            if let Ok((Reply::Today(day, n), _)) = self.request(Command::Today, vec![]) {
                self.book.seed(day, n, provisional);
            }
        }
        if let Some((_, n)) = &self.book.footer {
            self.q.post.notify(Notice::Today(*n));
        }
    }
    fn save(&mut self, mut data: (Command, Parts), seq: Option<u32>) -> Output<i64> {
        if let Command::Save { policy, .. } = &mut data.0 {
            *policy = super::resolved().map(|p| p.history).unwrap_or_default();
        }
        let tally = match (&data.0, seq) {
            (Command::Save { entry: e, .. }, Some(token)) => {
                let content = Content::from(e.kind);
                let v = Volume::item(e);
                Some((token, e.stamp, e.source.clone(), content, v))
            }
            _ => None,
        };
        let (reply, _) = self.request(data.0, data.1)?;
        if let Some((token, stamp, source, content, v)) = tally {
            self.book.classify(token, content);
            if !matches!(reply, Reply::Saved(0)) {
                self.book.copy(stamp, &source, content, v);
            }
        }
        self.changed |= !matches!(reply, Reply::Saved(0));
        match reply {
            Reply::Saved(id) => Ok(id),
            _ => Err("剪藏未确认收录结果"),
        }
    }
    fn commit(&mut self, items: Vec<super::qc::capture::CapturedClipboard>) {
        for item in items {
            let stamp = item.observed_ms;
            let seq = item.statistics_sequence;
            if let Some(record) = media::record(item, 0, stamp) {
                if let Err(e) = self.save(record, seq) {
                    self.q.post.notify(Notice::Error(e));
                }
            }
        }
    }
    fn flush(&mut self, now: Instant) {
        let items = self.pending.take_ready(now);
        self.commit(items);
        // One file copy can save a list and twenty images. Publish once
        // after the batch, including any successful prefix on error.
        if std::mem::take(&mut self.changed) {
            self.q.post.notify(Notice::Changed);
        }
    }
    fn save_badge(&mut self, key: u32, badge: Option<space_core::snippets::Badge>) -> Output<()> {
        if self.badges.as_ref().and_then(|m| m.get(&key)).copied() != badge {
            self.badges = Some(Arc::new(crate::view::wenxia::save(&self.root, key, badge)?));
        }
        Ok(())
    }
    fn action(&mut self, action: Action, expected: u32) -> Output<()> {
        match action {
            Action::Plain(target) => {
                let known = self.book.current.is_some_and(|(seq, _)| seq == expected);
                native::deliver(
                    &self.owner,
                    target,
                    expected,
                    native::Delivery::Plain,
                    || self.book.restored(expected),
                )?;
                if known {
                    self.book
                        .delivered(target, Content::Text, Via::Plain, 0, true);
                    self.summary();
                }
            }
            Action::Store(slot, target) => {
                let prefs = super::active().ok_or("剪藏已暂停")?;
                let shot = native::select(&self.owner, target, &prefs, expected, || {
                    self.book.restored(expected)
                })?;
                let record = media::record(shot, slot, chrono::Utc::now().timestamp_millis())
                    .ok_or("选区没有可存储的内容")?;
                self.save(record, None)?;
                self.q.post.notify(Notice::Status("已存入独立存储"));
            }
            Action::Paste(..) | Action::Copy(_) => {
                let pick = match action {
                    Action::Paste(p, _, _) => p,
                    Action::Copy(id) => Pick::Id(id),
                    _ => unreachable!(),
                };
                let (Reply::Item(entry), mut parts) = self.request(Command::Read(pick), vec![])?
                else {
                    return Err("对应位置还没有内容");
                };
                let mut legacy = None;
                if entry.kind == Kind::Image {
                    let info = super::original::info(&entry, &parts)
                        .ok_or("无法读取原始图片，已取消操作")?;
                    parts.swap(0, info.position);
                    if info.animated {
                        parts.truncate(1);
                    }
                    if entry.image().is_none() {
                        legacy = Some(Box::new(info));
                    }
                }
                if let Action::Paste(_, target, via) = action {
                    let expected = self.pastes.resolve(&self.owner, expected);
                    let delivery = native::Delivery::history(entry.kind, &parts, &mut self.pastes)?;
                    native::deliver(&self.owner, target, expected, delivery, || {
                        self.book.restored(expected)
                    })?;
                    if matches!(pick, Pick::Id(_)) {
                        self.q.post.notify(Notice::Returned(target));
                    }
                    self.book
                        .delivered(target, entry.kind.into(), via, 1, false);
                    // Number pastes must never move their own targets.
                    self.request(Command::Update(Edit::Used(entry.id)), vec![])?;
                } else {
                    native::copy(&self.owner, entry.kind, &parts, expected)?;
                    self.book.published(entry.kind.into(), Volume::item(&entry));
                    self.q.post.notify(Notice::Status("已复制到剪贴板"));
                    // Our own clipboard notifications are filtered out. Apply
                    // the history policy once, after publication succeeds.
                    let policy = super::active()
                        .filter(|p| !native::source::excluded(p, native::source::CLIP))
                        .map(|p| p.history);
                    let edit = match (policy, legacy) {
                        (Some(p), Some(info)) => Edit::CopiedLegacyImage(entry.id, p, info),
                        (Some(p), None) => Edit::Copied(entry.id, p),
                        (None, _) => Edit::Used(entry.id),
                    };
                    let (reply, _) = self.request(Command::Update(edit), vec![])?;
                    if let Reply::Saved(to) = reply {
                        if to > 0 {
                            self.q.post.notify(Notice::Promoted { from: entry.id, to });
                        }
                    }
                }
                self.summary();
            }
        }
        Ok(())
    }
    fn batch(&mut self, q: Query, mut ids: Vec<i64>, method: Method, reverse: bool) -> Output<()> {
        const CHANGED: &str = "列表已变化，请重新选择";
        let via = Via::shelf(&q.shelf);
        if ids.len() > 1 {
            let (Reply::Selected(order), _) = self.request(Command::Selection(q, None), vec![])?
            else {
                return Err(CHANGED);
            };
            let requested: std::collections::HashSet<_> = ids.into_iter().collect();
            ids = order
                .into_iter()
                .filter(|id| requested.contains(id))
                .collect();
            if reverse {
                ids.reverse();
            }
            if ids.len() != requested.len() {
                return Err(CHANGED);
            }
        }
        let read = |id| match self.request(Command::Read(Pick::Id(id)), vec![])? {
            (Reply::Item(entry), parts) => Ok((entry, parts)),
            _ => Err(CHANGED),
        };
        if let Method::Export(dir) = method {
            let count = transfer::export(&dir, &ids, read)?;
            if count.failed > 0 {
                self.q.post.notify(Notice::DeliveryFailed(count.summary()));
            } else {
                self.q.post.notify(Notice::Exported(count));
            }
            return Ok(());
        }
        if let Method::Insert(token, plain) = method {
            // This route is restricted to our own single-line editor controls.
            // Keep each single line verbatim and separate selected rows with a space.
            let mut text = String::new();
            let mut kind = None;
            for &id in &ids {
                let (item, _) = read(id)?;
                let ty = Content::from(item.kind);
                kind = Some(if kind.is_some_and(|old| old != ty) {
                    Content::Mixed
                } else {
                    ty
                });
                if matches!(item.kind, Kind::Image | Kind::Files) {
                    return Err("原输入框只接受文字");
                }
                let part = if item.body.is_empty() {
                    item.link
                } else {
                    item.body
                };
                if part.is_empty()
                    || part.contains(['\n', '\r', '\0'])
                    || text.len().saturating_add(part.len()).saturating_add(1) > MAX_TEXT
                {
                    return Err("原输入框只接受长度合适的单行文字");
                }
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&part);
            }
            let inserted = Inserted {
                ids,
                content: kind.ok_or(CHANGED)?,
                via,
                plain,
            };
            self.q.post.notify(Notice::Insert(token, inserted, text));
            return Ok(());
        }
        let plain = matches!(method, Method::Paste(_, _, true));
        let data = transfer::prepare(&self.root, &ids, &method, read)?;
        let convert = |(id, bytes): &(u16, Vec<u8>)| {
            space_platform::clipboard::Data::bytes(*id, bytes).ok_or("所选内容无法粘贴")
        };
        match method {
            Method::Drag(seq) => {
                self.q.post.notify(Notice::Drag(seq, Ok((ids, data))));
                return Ok(());
            }
            Method::Paste(target, stamp, _) => {
                let mut payload = data
                    .formats
                    .iter()
                    .map(convert)
                    .collect::<Output<Vec<_>>>()?;
                payload.sort_by_key(|v| u8::from(v.format() < 0xc000));
                native::deliver(
                    &self.owner,
                    target,
                    stamp,
                    native::Delivery::Prepared(payload),
                    || self.book.restored(stamp),
                )?;
                self.q.post.notify(Notice::Returned(target));
                self.book
                    .delivered(target, data.content, via, ids.len(), plain);
                self.hold(data.scratch);
            }
            Method::Copy(stamp) => {
                debug_assert!(data.scratch.is_none());
                let mut payload = data
                    .formats
                    .iter()
                    .map(convert)
                    .collect::<Output<Vec<_>>>()?;
                payload.sort_by_key(|v| u8::from(v.format() < 0xc000));
                native::publish_selection(&self.owner, payload, stamp)?;
                self.book.published(data.content, data.volume);
                self.q.post.notify(Notice::Status("已合并复制所选内容"));
            }
            Method::Insert(..) | Method::Export(_) => unreachable!(),
        }
        self.summary();
        self.request(Command::Update(Edit::UsedMany(ids)), vec![])?;
        Ok(())
    }
    // A slow drag or clipboard restore must not consume the destination's
    // time to read the files. Start this lease after the hand-off.
    fn hold(&mut self, temp: Option<Scratch>) {
        if let Some(files) = temp {
            self.leases
                .push((Instant::now() + Duration::from_secs(180), files));
        }
    }
    fn retry_files(&mut self, closing: bool) {
        match self.pastes.retry(&self.owner, closing) {
            Ok(Some(before)) => self.book.restored(before),
            Ok(None) => {}
            Err(error) => {
                self.q.post.notify(Notice::DeliveryFailed(error.into()));
            }
        }
    }
    fn job(&mut self, job: Job) -> Output<()> {
        if let Some(confirmed) = self.q.take_receipt() {
            if !confirmed {
                self.book.failed();
            } else if self.book.reconcile() {
                self.summary();
            }
        }
        match job {
            Job::Transfer(q, ids, method @ Method::Drag(seq), reverse) => {
                if let Err(msg) = self.batch(q, ids, method, reverse) {
                    // Cancellation and re-entry invalidate errors as well as payloads.
                    self.q.post.notify(Notice::Drag(seq, Err(msg)));
                }
            }
            Job::Transfer(q, ids, method, reverse) => self.batch(q, ids, method, reverse)?,
            Job::Storage => {
                let data = match self.request(Command::Storage, vec![]) {
                    Ok((Reply::Storage(s), _)) => Some(s),
                    _ => None,
                };
                self.q.post.notify(Notice::Storage(data));
            }
            Job::StatsReady => {}
            Job::ResetSource => self.book.current = None,
            Job::Report => {
                self.flush(Instant::now() + Duration::from_secs(1));
                self.book.checkpoint(&self.root, &self.q, true);
                unsafe {
                    PostMessageW(self.q.post.main, super::REPORT, 0, 0);
                }
            }
            Job::SystemPaste {
                sequence,
                target,
                app,
                inferred,
                stamp,
            } => {
                // Resolve the friendly name off the input thread. Keep the captured
                // key for a window already closed by the time we handle this event.
                let Some(prefs) = super::active().filter(|p| p.statistics && !p.excludes(&app))
                else {
                    return Ok(());
                };
                let Some(name) = target.application(&prefs, Some(&app)) else {
                    return Ok(());
                };
                self.book.by_key(sequence, &name, stamp, inferred);
                self.summary();
            }
            Job::Inserted(selection, stamp) => {
                if let Some((stamp, target)) = stamp {
                    self.book.paste(
                        stamp,
                        target,
                        selection.content,
                        selection.via,
                        selection.ids.len(),
                        selection.plain,
                    );
                    self.summary();
                }
                self.request(Command::Update(Edit::UsedMany(selection.ids)), vec![])?;
            }
            Job::Dragged(ids, temp, stamp) => {
                if let Some(stamp) = stamp {
                    self.book.dropped(stamp, ids.len());
                }
                self.hold(temp);
                self.request(Command::Update(Edit::UsedMany(ids)), vec![])?;
            }
            Job::Selection(q, ends, seq) => {
                let (Reply::Selected(ids), _) =
                    self.request(Command::Selection(q.clone(), ends), vec![])?
                else {
                    return Err("选择已变化，请重新选择");
                };
                self.q.post.notify(Notice::Selected(q, seq, ids));
            }
            Job::Color(source, text, stamp, seq) => {
                // A completed native copy cannot be a transient selection.
                // Commit earlier observations first so history keeps its order.
                self.flush(Instant::now() + Duration::from_secs(1));
                self.book.current = seq.map(|s| (s, Content::Text));
                if let Some(record) = media::color(&text, source, stamp) {
                    self.save(record, seq)?;
                }
            }
            Job::Observed(shot, time, stamp, seq) => {
                self.q.bytes.fetch_sub(shot.bytes(), Ordering::AcqRel);
                self.book.current = seq.map(|s| (s, Content::Unknown));
                match shot {
                    Observation::Formats(mut captured) => {
                        captured.statistics_sequence = seq;
                        captured.observed_ms = stamp;
                        let ready = self.pending.observe(ClipboardObservation {
                            captured,
                            observed_at: time,
                            recordable: true,
                        });
                        self.commit(ready);
                    }
                    Observation::Picture(source, path, native) => {
                        self.flush(Instant::now() + Duration::from_secs(1));
                        match media::paired(&path, &source, stamp, native) {
                            Ok(record) => {
                                self.save(record, seq)?;
                            }
                            Err(error) => {
                                if let Some(mut record) =
                                    super::files::record(&[path], &source, stamp)
                                {
                                    if let Command::Save { entry, .. } = &mut record.0 {
                                        let mut report = FileReport::default();
                                        error.report(&mut report);
                                        entry.attachment =
                                            Some(Box::new(Attachment::Files(report)));
                                    }
                                    self.save(record, seq)?;
                                }
                            }
                        }
                    }
                    Observation::Files(source, paths) => {
                        self.flush(Instant::now() + Duration::from_secs(1));
                        if let Some(record) = super::files::record(&paths, &source, stamp) {
                            let id = self.save(record, seq)?;
                            let mut report = FileReport::default();
                            let mut photos = Vec::new();
                            for path in &paths {
                                let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
                                if media::candidate(path) {
                                    if photos.len() < MAX_PHOTOS {
                                        photos.push(path)
                                    } else {
                                        report.skipped += 1
                                    }
                                } else if super::qc::capture::image_format(ext).is_some() {
                                    report.unavailable += 1;
                                } else if matches!(
                                    ext.to_ascii_lowercase().as_str(),
                                    "svg" | "heic" | "heif" | "jxl" | "psd"
                                ) {
                                    report.unsupported += 1;
                                }
                            }
                            for path in photos.into_iter().rev() {
                                match media::file(path, &source, stamp) {
                                    Ok(record) => {
                                        self.save(record, None)?;
                                        report.saved += 1;
                                    }
                                    Err(error) => error.report(&mut report),
                                }
                            }
                            if id > 0 && report != FileReport::default() {
                                self.request(
                                    Command::Update(Edit::FileReport(id, report)),
                                    vec![],
                                )?;
                            }
                        }
                    }
                }
            }
            Job::List(query, request) => {
                if request != self.q.list.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let Ok((Reply::Page(page), thumbs)) =
                    self.request(Command::List(query.clone()), vec![])
                else {
                    if request == self.q.list.load(Ordering::Relaxed) {
                        self.q.post.notify(Notice::ListFailed(query));
                    }
                    return Ok(());
                };
                let images = thumbs
                    .iter()
                    // A new search may overtake the storage reply or any
                    // individual decode. Don't decode the rest of this page.
                    .take_while(|_| request == self.q.list.load(Ordering::Relaxed))
                    .filter_map(|(id, bytes)| Some((id.parse().ok()?, Pixels::thumbnail(bytes)?)))
                    .collect();
                if request == self.q.list.load(Ordering::Relaxed) {
                    // Read the shared style once, on the first listing with
                    // labels. Searches and redraws only share a map.
                    if self.badges.is_none() && !page.labels.is_empty() {
                        self.badges = Some(Arc::new(crate::view::wenxia::load(&self.root)));
                    }
                    self.q.post.notify(Notice::Listed(
                        query,
                        page,
                        images,
                        self.badges.clone().unwrap_or_default(),
                    ));
                    self.summary();
                }
            }
            Job::Card(id, ticket) => {
                if self.q.card.load(Ordering::Relaxed) != ticket {
                    return Ok(());
                }
                let mut image = None;
                let mut rich = None;
                match self.request(Command::Card(id), vec![]) {
                    Ok((Reply::ImageChoices(choices), _)) => {
                        for &(ref name, index) in media::ranked_images(&choices) {
                            // Once we have a still, never read a second large
                            // Windows bitmap. Only encoded data can animate.
                            if image.is_some() && super::original::bitmap(name) {
                                break;
                            }
                            if self.q.card.load(Ordering::Relaxed) != ticket {
                                return Ok(());
                            }
                            if let Ok((Reply::Item(_), part)) =
                                self.request(Command::CardImage(id, index), vec![])
                            {
                                if self.q.card.load(Ordering::Relaxed) != ticket {
                                    return Ok(());
                                }
                                if let Some(card) = Pixels::card(&part) {
                                    if card.animated {
                                        image = Some(card);
                                        break;
                                    }
                                    // Older libraries lack the selected format. Keep
                                    // the best still while checking animation candidates.
                                    if image.is_none() {
                                        image = Some(card);
                                    }
                                }
                            }
                        }
                    }
                    Ok((Reply::Item(e), parts)) => {
                        if self.q.card.load(Ordering::Relaxed) != ticket {
                            return Ok(());
                        }
                        if e.kind == Kind::Image {
                            image = Pixels::card(&parts)
                        } else {
                            rich = super::rich::Document::display(&parts, &e.link, 9600);
                        }
                    }
                    _ => {}
                }
                if self.q.card.load(Ordering::Relaxed) == ticket {
                    self.q.post.notify(Notice::Card(id, ticket, image, rich));
                }
            }
            Job::Preview(id, request) => {
                if request != self.q.detail.load(Ordering::Relaxed) {
                    return Ok(());
                }
                if let (Reply::Item(mut e), mut parts) =
                    self.request(Command::Read(Pick::Id(id)), vec![])?
                {
                    if request != self.q.detail.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    if e.kind == Kind::Files {
                        e.paths = e.body.lines().count()
                    } else if e.kind != Kind::Image {
                        e.characters = e.body.chars().count()
                    }
                    let image = if e.kind == Kind::Image {
                        e.attachment = super::original::info(&e, &parts)
                            .map(|i| Box::new(Attachment::Image(i)));
                        e.image()
                            .and_then(|i| parts.get(i.position))
                            .and_then(|part| Pixels::single(part))
                    } else {
                        None
                    };
                    if request == self.q.detail.load(Ordering::Relaxed) {
                        let formats = super::rich::Preview::new(&e, &parts);
                        if request == self.q.detail.load(Ordering::Relaxed) {
                            let animation = e
                                .image()
                                .filter(|i| image.is_some() && i.animated && i.format != "AVIF")
                                .and_then(|i| {
                                    (i.position < parts.len())
                                        .then(|| Arc::new(parts.swap_remove(i.position).1))
                                });
                            self.q
                                .post
                                .notify(Notice::Detail(e, image, formats, animation));
                        }
                    }
                } else if request == self.q.detail.load(Ordering::Relaxed) {
                    return Err("条目已移除，请重新选择");
                }
            }
            Job::LoadTools(tab) => {
                self.q
                    .post
                    .notify(Notice::Tools(tab, tools::load(&self.root, tab)));
            }
            Job::ForgetFace(face) => {
                self.q.post.notify(Notice::Tools(
                    Tab::Kaomoji,
                    tools::forget(&self.root, &face),
                ));
            }
            Job::ClearRecent(tab) => {
                let data = tools::remember(&self.root, tab, None)?;
                self.q.post.notify(Notice::Tools(tab, Ok(data)));
            }
            Job::UsedTool(tab, value) => {
                self.q.post.notify(Notice::Tools(
                    tab,
                    tools::remember(&self.root, tab, Some(&value)),
                ));
            }
            Job::ToolText(tab, value, target, seq) => {
                if !tools::valid(tab, &value) {
                    return Err("请重新选择字符");
                }
                native::tool_text(&self.owner, target, true, &value, seq)?;
                if let Some(target) = target {
                    self.q.post.notify(Notice::Returned(target));
                } else {
                    self.book.published(
                        Content::Text,
                        Volume {
                            characters: value.chars().count() as i64,
                            ..Default::default()
                        },
                    );
                    self.summary();
                    self.q.post.notify(Notice::Status("已复制到剪贴板"));
                }
                self.q.post.notify(Notice::Tools(
                    tab,
                    tools::remember(&self.root, tab, Some(&value)),
                ));
            }
            Job::Update(edit, badge) => {
                let moved = match &edit {
                    Edit::Reorder { view, .. } => Some(view.clone()),
                    _ => None,
                };
                let reorder_label = matches!(edit, Edit::ReorderLabel { .. });
                let promote = matches!(edit, Edit::Promote(_));
                let collected = matches!(edit, Edit::Collect(..));
                let label = match edit {
                    Edit::Label(..) | Edit::CollectNew(..) => Some(0),
                    Edit::DropLabel(id) => Some(id),
                    _ => None,
                };
                let dialog = matches!(
                    edit,
                    Edit::Phrase { .. }
                        | Edit::Label(..)
                        | Edit::CollectNew(..)
                        | Edit::Create(..)
                        | Edit::Rename(..)
                        | Edit::Remove(..)
                        | Edit::DropLabel(_)
                        | Edit::DropGroup(_)
                );
                match self.request(Command::Update(edit), vec![]) {
                    Ok((Reply::Reordered { first, position }, _)) => {
                        if let Some(view) = moved {
                            self.q.post.notify(Notice::Reordered(view, first, position));
                        }
                    }
                    Err(_) if moved.is_some() || reorder_label => {
                        self.q
                            .post
                            .notify(Notice::Error("未能调整顺序，请刷新后重试"));
                        self.q.post.notify(Notice::Changed);
                    }
                    Ok((Reply::Saved(id), _)) if promote => {
                        self.q.post.notify(Notice::Promoted { from: id, to: id });
                        self.q.post.notify(Notice::Status("已移到历史最前"));
                    }
                    Ok((Reply::Saved(id), _)) if dialog => {
                        // The database decides the stable ID. Never edit the
                        // shared appearance on cancel or a failed transaction.
                        let style = label.map(|removed| {
                            let key = if removed == 0 { id as u32 } else { removed };
                            self.save_badge(key, if removed == 0 { badge } else { None })
                        });
                        self.q.post.notify(Notice::Saved(id));
                        if matches!(style, Some(Err(_))) {
                            self.q
                                .post
                                .notify(Notice::Status("分组操作已完成，图标设置未能保存"));
                        }
                    }
                    Ok(_) => {
                        if collected {
                            self.q.post.notify(Notice::Status("已加入文匣"));
                        }
                        self.q.post.notify(Notice::Changed);
                    }
                    Err(e) if dialog => {
                        self.q.post.notify(Notice::SaveFailed(e));
                    }
                    Err(e) => return Err(e),
                }
            }
            Job::Action(action, stamp) => {
                self.flush(Instant::now() + Duration::from_secs(1));
                self.action(action, stamp)?;
            }
            Job::Quit => {}
        }
        Ok(())
    }
}
fn run(root: PathBuf, rx: Receiver<Job>, q: Queue) {
    let Some(owner) = Owner::new() else {
        q.post.notify(Notice::Error("无法创建剪贴板窗口"));
        return;
    };
    let mut writer = Writer {
        root,
        owner,
        pastes: Default::default(),
        q,
        pending: TransientClipboardFilter::new(None),
        changed: false,
        leases: vec![],
        book: Default::default(),
        badges: None,
    };
    loop {
        if writer
            .pastes
            .deadline()
            .is_some_and(|t| t <= Instant::now())
        {
            writer.retry_files(false);
        }
        if writer.book.deadline.is_some_and(|t| t <= Instant::now()) {
            writer.book.checkpoint(&writer.root, &writer.q, false);
        }
        writer.leases.retain(|(until, _)| *until > Instant::now());
        let deadline = writer
            .pending
            .next_deadline()
            .into_iter()
            .chain(writer.pastes.deadline())
            .chain(writer.book.deadline)
            .chain(writer.leases.iter().map(|(until, _)| *until))
            .min();
        let job = match writer.q.next(&rx, deadline) {
            Ok(job) => job,
            Err(RecvTimeoutError::Timeout) => {
                writer.flush(Instant::now());
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if matches!(job, Job::Quit) {
            break;
        }
        let delivery = matches!(
            job,
            Job::Action(Action::Paste(..) | Action::Plain(..) | Action::Copy(..), _)
                | Job::Transfer(..)
                | Job::ToolText(..)
        );
        if let Err(e) = writer.job(job) {
            writer.q.post.notify(if delivery {
                Notice::DeliveryFailed(e.into())
            } else {
                Notice::Error(e)
            });
        }
        writer.flush(Instant::now());
    }
    writer.retry_files(true);
    writer.flush(Instant::now() + Duration::from_secs(1));
    if writer.book.deadline.is_some() {
        writer.book.checkpoint(&writer.root, &writer.q, true);
    }
}
