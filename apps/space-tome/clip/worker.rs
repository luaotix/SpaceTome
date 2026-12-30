//! A bounded pipeline. Never await storage, reread files, decode thumbnails
//! or replay a clipboard operation on the host's input or UI threads.
use super::{
    catalog::Tab,
    media::{self, Pixels},
    native::{self, Observation, Output, Target},
    qc::transient::{ClipboardObservation, TransientClipboardFilter},
    tools::{self, Loaded},
    transfer::{self, Method, Payload, Scratch},
    WAKE,
};
use anyhow::Context;
use space_core::clip::*;
use space_platform::clipboard::Owner;
use space_transport as ipc;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

pub(super) enum Job {
    Observed(Observation, Instant, i64),
    List(Query, u64),
    Preview(i64, u64),
    Transfer(Query, Vec<i64>, Method),
    Dragged(Vec<i64>, Option<Scratch>),
    Selection(Query, Option<(i64, i64)>, u64),
    Update(Edit),
    Action(Action, u32),
    LoadTools(Tab),
    ClearRecent(Tab),
    ToolText(Tab, String, Option<Target>, u32),
    UsedTool(Tab, String),
    Quit,
}
#[derive(Clone, Copy)]
pub(super) enum Action {
    Copy(i64),
    Paste(Pick, Target),
    Plain(Target),
    Store(u8, Target),
}
pub(super) enum Notice {
    Insert(usize, Vec<i64>, String),
    Selected(Query, u64, Vec<i64>),
    Drag(u64, Vec<i64>, Payload),
    Exported(usize),
    Saved(i64),
    SaveFailed(&'static str),
    Listed(Query, Page, Vec<(i64, Pixels)>),
    ListFailed(Query),
    Detail(Entry, Option<Pixels>),
    Tools(Tab, Output<Loaded>),
    Changed,
    Status(&'static str),
    Error(&'static str),
}
#[derive(Clone)]
pub(super) struct Post {
    pub main: HWND,
    tx: SyncSender<Notice>,
}
impl Post {
    pub fn notify(&self, event: Notice) -> bool {
        self.tx.try_send(event).is_ok() && unsafe { PostMessageW(self.main, WAKE, 0, 0) != 0 }
    }
}
#[derive(Clone)]
pub(super) struct Queue {
    pub jobs: SyncSender<Job>,
    pub post: Post,
    pub list: Arc<AtomicU64>,
    pub detail: Arc<AtomicU64>,
    bytes: Arc<AtomicUsize>,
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
        let (jobs, rx) = mpsc::sync_channel(32);
        let (tx, notices) = mpsc::sync_channel(32);
        let queue = Queue {
            jobs,
            post: Post { main, tx },
            bytes: Default::default(),
            list: Default::default(),
            detail: Default::default(),
        };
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
                        let Some(shot) = native::observe(&owner, &prefs, current) else {
                            continue;
                        };
                        if super::active().is_none() {
                            continue;
                        }
                        let size = shot.bytes();
                        let reserved = reserve(&queue.bytes, size);
                        if !reserved
                            || queue
                                .jobs
                                .try_send(Job::Observed(shot, observed, stamp))
                                .is_err()
                        {
                            if reserved {
                                queue.bytes.fetch_sub(size, Ordering::AcqRel);
                            }
                            queue
                                .post
                                .notify(Notice::Error("剪藏队列已满，本次复制未记录"));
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
        let _ = self.queue.jobs.try_send(Job::Quit);
        if let Some(t) = self.thread.take() {
            finish(t);
        }
    }
}
struct Writer {
    owner: Owner,
    root: PathBuf,
    q: Queue,
    pending: TransientClipboardFilter,
    leases: Vec<Scratch>,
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
            Ok((Reply::Failed, _)) => Err("剪藏数据库操作失败，请检查分组名称或本地数据"),
            Ok(reply) => Ok(reply),
            Err(_) => Err("未能连接 SpaceData，剪藏暂时不可用"),
        }
    }
    fn save(&self, data: (Command, Parts)) -> Output<()> {
        self.request(data.0, data.1)?;
        self.q.post.notify(Notice::Changed);
        Ok(())
    }
    fn commit(&self, items: Vec<super::qc::capture::CapturedClipboard>) {
        for item in items {
            let stamp = item.observed_ms;
            if let Some(record) = media::record(item, 0, stamp) {
                if let Err(e) = self.save(record) {
                    self.q.post.notify(Notice::Error(e));
                }
            }
        }
    }
    fn flush(&mut self, now: Instant) {
        let items = self.pending.take_ready(now);
        self.commit(items);
    }
    fn action(&mut self, action: Action, expected: u32) -> Output<()> {
        match action {
            Action::Plain(target) => native::paste(&self.owner, target, None, expected)?,
            Action::Store(slot, target) => {
                let prefs = super::active().ok_or("剪藏已暂停")?;
                let shot = native::select(&self.owner, target, &prefs, expected)?;
                let record = media::record(shot, slot, chrono::Utc::now().timestamp_millis())
                    .ok_or("选区没有可存储的内容")?;
                self.save(record)?;
                self.q.post.notify(Notice::Status("已存入独立存储"));
            }
            Action::Paste(..) | Action::Copy(_) => {
                let pick = match action {
                    Action::Paste(p, _) => p,
                    Action::Copy(id) => Pick::Id(id),
                    _ => unreachable!(),
                };
                let (Reply::Item(entry), parts) = self.request(Command::Read(pick), vec![])? else {
                    return Err("对应位置还没有内容");
                };
                if let Action::Paste(_, target) = action {
                    native::paste(&self.owner, target, Some((entry.kind, &parts)), expected)?;
                } else {
                    native::copy(&self.owner, entry.kind, &parts, expected)?;
                    self.q.post.notify(Notice::Status("已复制到剪贴板"));
                }
                self.request(Command::Update(Edit::Used(entry.id)), vec![])?;
                self.q.post.notify(Notice::Changed);
            }
        }
        Ok(())
    }
    fn batch(&mut self, q: Query, mut ids: Vec<i64>, method: Method) -> Output<()> {
        const CHANGED: &str = "列表已变化，请重新选择";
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
            self.q.post.notify(Notice::Exported(count));
            return Ok(());
        }
        if let Method::Insert(token) = method {
            let [id] = ids.as_slice() else {
                return Err("原输入框只接受一条文字");
            };
            let (item, _) = read(*id)?;
            if matches!(item.kind, Kind::Image | Kind::Files) {
                return Err("原输入框只接受文字");
            }
            let text = if item.body.is_empty() {
                item.link
            } else {
                item.body
            };
            self.q.post.notify(Notice::Insert(token, ids, text));
            return Ok(());
        }
        let data = transfer::prepare(&self.root, &ids, read)?;
        match method {
            Method::Drag(seq) => {
                self.q.post.notify(Notice::Drag(seq, ids, data));
                return Ok(());
            }
            Method::Paste(target, stamp) => {
                let payload = data
                    .formats
                    .iter()
                    .map(|(id, bytes)| {
                        space_platform::clipboard::Data::bytes(*id, bytes).ok_or("所选内容无法粘贴")
                    })
                    .collect::<Output<Vec<_>>>()?;
                native::deliver(&self.owner, target, stamp, payload)?;
                self.leases.extend(data.scratch);
            }
            Method::Copy(stamp) => {
                if data.scratch.is_some() {
                    return Err("多张图片请直接拖出、批量粘贴或导出");
                }
                if data.formats[0].0 == 15 {
                    let (_, text) = data.formats.get(1).ok_or(CHANGED)?;
                    native::copy(
                        &self.owner,
                        Kind::Files,
                        &vec![(FILE_PATHS.into(), text.clone())],
                        stamp,
                    )?;
                } else {
                    let value = media::wide(&data.formats[0].1);
                    native::tool_text(&self.owner, None, false, &value, stamp)?;
                }
                self.q.post.notify(Notice::Status("已按列表顺序合并复制"));
            }
            Method::Insert(_) | Method::Export(_) => unreachable!(),
        }
        self.request(Command::Update(Edit::UsedMany(ids)), vec![])?;
        self.q.post.notify(Notice::Changed);
        Ok(())
    }
    fn job(&mut self, job: Job) -> Output<()> {
        match job {
            Job::Transfer(q, ids, method) => self.batch(q, ids, method)?,
            Job::Dragged(ids, temp) => {
                self.leases.extend(temp);
                self.request(Command::Update(Edit::UsedMany(ids)), vec![])?;
                self.q.post.notify(Notice::Changed);
            }
            Job::Selection(q, ends, seq) => {
                let (Reply::Selected(ids), _) =
                    self.request(Command::Selection(q.clone(), ends), vec![])?
                else {
                    return Err("选择已变化，请重新选择");
                };
                self.q.post.notify(Notice::Selected(q, seq, ids));
            }
            Job::Observed(shot, time, stamp) => {
                self.q.bytes.fetch_sub(shot.bytes(), Ordering::AcqRel);
                match shot {
                    Observation::Formats(mut captured) => {
                        captured.observed_ms = stamp;
                        let ready = self.pending.observe(ClipboardObservation {
                            captured,
                            observed_at: time,
                            recordable: true,
                        });
                        self.commit(ready);
                    }
                    Observation::Files(source, paths) => {
                        self.flush(Instant::now() + Duration::from_secs(1));
                        if let Some(record) = super::files::record(&paths, &source, stamp) {
                            self.save(record)?;
                        }
                        let photos: Vec<_> = paths
                            .iter()
                            .filter(|p| media::candidate(p))
                            .take(20)
                            .collect();
                        for path in photos.into_iter().rev() {
                            if let Some(record) = media::file(path, &source, stamp) {
                                self.save(record)?;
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
                    .filter_map(|(id, bytes)| Some((id.parse().ok()?, Pixels::thumbnail(bytes)?)))
                    .collect();
                if request == self.q.list.load(Ordering::Relaxed) {
                    self.q.post.notify(Notice::Listed(query, page, images));
                }
            }
            Job::Preview(id, request) => {
                if request != self.q.detail.load(Ordering::Relaxed) {
                    return Ok(());
                }
                if let (Reply::Item(e), parts) =
                    self.request(Command::Read(Pick::Id(id)), vec![])?
                {
                    let image = if e.kind == Kind::Image {
                        Pixels::preview(&parts)
                    } else {
                        None
                    };
                    if request == self.q.detail.load(Ordering::Relaxed) {
                        self.q.post.notify(Notice::Detail(e, image));
                    }
                }
            }
            Job::LoadTools(tab) => {
                self.q
                    .post
                    .notify(Notice::Tools(tab, tools::load(&self.root, tab)));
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
                if tab.find(&value).is_none() {
                    return Err("请重新选择字符");
                }
                native::tool_text(&self.owner, target, true, &value, seq)?;
                if target.is_none() {
                    self.q.post.notify(Notice::Status("已复制到剪贴板"));
                }
                self.q.post.notify(Notice::Tools(
                    tab,
                    tools::remember(&self.root, tab, Some(&value)),
                ));
            }
            Job::Update(edit) => {
                let dialog = matches!(
                    edit,
                    Edit::Phrase { .. }
                        | Edit::Label(..)
                        | Edit::Create(..)
                        | Edit::Rename(..)
                        | Edit::Remove(..)
                        | Edit::DropLabel(_)
                        | Edit::DropGroup(_)
                );
                match self.request(Command::Update(edit), vec![]) {
                    Ok((Reply::Saved(id), _)) if dialog => {
                        self.q.post.notify(Notice::Saved(id));
                    }
                    Ok(_) => {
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
        q,
        pending: TransientClipboardFilter::new(None),
        leases: vec![],
    };
    loop {
        writer.leases.retain(|temp| temp.until > Instant::now());
        let deadline = writer
            .pending
            .next_deadline()
            .into_iter()
            .chain(writer.leases.iter().map(|temp| temp.until))
            .min();
        let job = match deadline {
            Some(deadline) => {
                match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Err(RecvTimeoutError::Timeout) => {
                        writer.flush(Instant::now());
                        continue;
                    }
                    Err(_) => break,
                    Ok(job) => job,
                }
            }
            None => match rx.recv() {
                Ok(job) => job,
                Err(_) => break,
            },
        };
        if matches!(job, Job::Quit) {
            break;
        }
        if let Err(e) = writer.job(job) {
            writer.q.post.notify(Notice::Error(e));
        }
        writer.flush(Instant::now());
    }
    writer.flush(Instant::now() + Duration::from_secs(1));
}
