//! The input thread owns Totals. While one checkpoint awaits staging, later
//! increments stay in Totals instead of queuing individual input events.
use crate::hooks::{HostSender, DRAIN};
use space_core::{
    aggregate::{Moment, Totals},
    stats::Batch,
};
use space_platform::random_id;
use space_storage::delivery::{self, DrainStatus};
use space_transport::{self as ipc, Ack};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};
use tokio::{
    net::windows::named_pipe::NamedPipeServer,
    sync::{oneshot, watch, Notify},
    time::timeout,
};
use windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW;

type CheckpointReply = oneshot::Sender<Vec<Batch>>;
pub type SaveResult = Result<(), &'static str>;
// Distance is a daily total. Cache only the calendar for consecutive moves,
// never a trajectory, and bypass the cache in the last second of each day.
#[derive(Default)]
struct MotionClock(Option<Moment>);
impl MotionClock {
    fn at(&mut self, ms: u64, calendar: impl FnOnce() -> (u32, usize, u32)) -> Moment {
        if let Some(last) = self.0 {
            if ms.wrapping_sub(last.ms) < 100 {
                return Moment { ms, ..last };
            }
        }
        let (date, hour, second) = calendar();
        let t = Moment { date, hour, ms };
        self.0 = (second < 86399).then_some(t);
        t
    }
}

#[test]
fn movement_cache_never_extends_past_midnight_or_clock_reset() {
    let mut clock = MotionClock::default();
    let day = 20261231;
    assert_eq!(clock.at(900, || (day, 23, 86398)).date, day);
    assert_eq!(clock.at(999, || panic!("redundant calendar read")).ms, 999);
    assert_eq!(clock.at(1000, || (day, 23, 86399)).date, day);
    assert_eq!(clock.at(1001, || (20270101, 0, 0)).date, 20270101);
    assert_eq!(clock.at(800, || (day, 22, 81000)).date, day);
}

const CHECKPOINT: Duration = Duration::from_secs(5);

// Only the input thread starts or clears a batch. Publish a deadline once,
// never an event stream. A manual flush clears the same deadline as a timer.
struct BatchClock {
    dirty: bool,
    due: watch::Sender<Option<Instant>>,
}
impl BatchClock {
    fn new() -> (Self, watch::Receiver<Option<Instant>>) {
        let (due, rx) = watch::channel(None);
        (Self { dirty: false, due }, rx)
    }
    fn touch(&mut self) {
        if !self.dirty {
            self.dirty = true;
            self.due.send_replace(Some(Instant::now() + CHECKPOINT));
        }
    }
    fn drained(&mut self) {
        if std::mem::take(&mut self.dirty) {
            self.due.send_replace(None);
        }
    }
}

// One bounded request queue per actual recording session. A caller that
// times out drops only its reply. The worker still owns every drained batch.
#[derive(Clone)]
pub(crate) struct Checkpoint(tokio::sync::mpsc::Sender<oneshot::Sender<Ack>>);
type LocalRequests = tokio::sync::mpsc::Receiver<oneshot::Sender<Ack>>;

impl Checkpoint {
    fn channel() -> (Self, LocalRequests) {
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        (Self(tx), rx)
    }

    pub(crate) async fn confirm(&self) -> bool {
        let (tx, rx) = oneshot::channel();
        self.0.send(tx).await.is_ok() && matches!(rx.await, Ok(Ack::Confirmed))
    }
}

pub struct Recorder {
    pub(crate) checkpoint_request: Checkpoint,
    counts: Totals,
    clock: BatchClock,
    motion: MotionClock,
    requests: mpsc::Receiver<CheckpointReply>,
    final_batches: Option<CheckpointReply>,
    cancel_delivery: Arc<Notify>,
    worker: Option<thread::JoinHandle<SaveResult>>,
}
impl Recorder {
    pub fn start(profile: PathBuf, thread_id: u32, host: HostSender) -> anyhow::Result<Self> {
        let counts = Totals::new(random_id()?, space_keys::local_offset);
        let (send, requests) = mpsc::channel();
        let (final_batches, finish) = oneshot::channel();
        let cancel_delivery = Arc::new(Notify::new());
        let closing = cancel_delivery.clone();
        let (clock, due) = BatchClock::new();
        let (checkpoint_request, local) = Checkpoint::channel();
        // Share the host's async I/O driver. Keep synchronous staging and
        // fsync on this dedicated owner, away from both input and the reactor.
        let runtime = crate::service::module_runtime()
            .ok_or_else(|| anyhow::anyhow!("统计通信线程不可用"))?;
        let worker = thread::Builder::new()
            .name("statistics-checkpoint".into())
            .spawn(move || {
                runtime.block_on(run_checkpoints(
                    &profile, thread_id, host, send, finish, closing, due, local,
                ))
            })?;
        Ok(Self {
            checkpoint_request,
            counts,
            clock,
            motion: MotionClock::default(),
            requests,
            final_batches: Some(final_batches),
            cancel_delivery,
            worker: Some(worker),
        })
    }
    pub fn counts(&mut self) -> &mut Totals {
        self.clock.touch();
        &mut self.counts
    }
    pub fn forget_position(&mut self) {
        self.counts.forget_position();
    }
    pub fn forget_keyboard(&mut self) {
        self.counts.forget_keyboard();
    }
    pub fn motion(&mut self, x: i32, y: i32) {
        let tick = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
        let t = self.motion.at(tick, space_platform::local_calendar);
        self.counts().motion(t, x, y);
    }
    pub fn checkpoint(&mut self) {
        while let Ok(response) = self.requests.try_recv() {
            if !response.is_closed() {
                self.clock.drained();
                let _ = response.send(self.counts.drain());
            }
        }
    }
    pub fn stop(&mut self) -> SaveResult {
        let Some(worker) = self.worker.take() else {
            return Ok(());
        };
        let failed = "统计线程意外结束，最后一批计数可能未保存。";
        if let Some(tx) = self.final_batches.take() {
            if tx.send(self.counts.drain()).is_err() {
                let _ = worker.join();
                return Err(failed);
            }
        }
        // Interrupt only the pipe wait. The worker still persists the final batches.
        self.cancel_delivery.notify_one();
        worker.join().unwrap_or(Err(failed))
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn stage_checkpoint(profile: &Path, unstaged: &mut Vec<Batch>) -> Result<(), &'static str> {
    delivery::stage(profile, unstaged)
        .map_err(|_| "本机统计目录无法写入，正在重试。请检查磁盘空间和目录权限。")?;
    // Disk now owns retries, including earlier passes and previous sessions.
    unstaged.clear();
    Ok(())
}

async fn deliver_checkpoint(
    profile: &Path,
    unstaged: &mut Vec<Batch>,
    cancel_delivery: &Notify,
) -> Result<(), &'static str> {
    stage_checkpoint(profile, unstaged)?;
    const UNCONFIRMED: &str = "迹录暂未确认，汇总已保存在本机，稍后会自动补交。";
    tokio::select! {
        result = ipc::drain_pending(profile) => match result {
            Ok(DrainStatus::Complete) => Ok(()),
            Ok(DrainStatus::Retained) | Err(_) => Err(UNCONFIRMED),
        },
        _ = cancel_delivery.notified() => Err(UNCONFIRMED),
    }
}

async fn finish_recording(profile: &Path, batches: &[Batch]) -> SaveResult {
    if delivery::stage(profile, batches).is_ok() {
        let _ = timeout(Duration::from_millis(900), ipc::drain_pending(profile)).await;
        return Ok(());
    }
    // Removable media may be waking up. After an initial staging failure,
    // recover the local files and leave transport to the next session.
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(180)).await;
        if delivery::stage(profile, batches).is_ok() {
            return Ok(());
        }
    }
    Err("最后一批统计未能写入，部分计数可能丢失。请检查磁盘空间和目录权限。")
}

fn warn(host: &HostSender, last: &mut Option<Instant>, message: &str) {
    if last.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
        host.alert(message);
        *last = Some(Instant::now());
    }
}

enum Flush {
    Timer,
    Browser(NamedPipeServer),
    Host(oneshot::Sender<Ack>),
}
impl Flush {
    async fn reply(self, ack: Ack) {
        match self {
            Self::Timer => {}
            Self::Browser(mut pipe) => ipc::write_ack(&mut pipe, ack).await,
            Self::Host(tx) => {
                let _ = tx.send(ack);
            }
        }
    }
}

enum Snapshot {
    Counts(Vec<Batch>),
    Stopped(Vec<Batch>),
    Missing,
}

async fn snapshot(
    mut reply: oneshot::Receiver<Vec<Batch>>,
    finish: &mut oneshot::Receiver<Vec<Batch>>,
) -> Snapshot {
    tokio::select! {
        biased;
        tail = finish => {
            // The input thread sends its tail *after* its last checkpoint.
            // If both are ready, that snapshot is no longer in the tail.
            let mut all = reply.try_recv().unwrap_or_default();
            all.extend(tail.unwrap_or_default());
            Snapshot::Stopped(all)
        },
        data = &mut reply => match data {
            Ok(data) => Snapshot::Counts(data),
            Err(_) => Snapshot::Missing,
        },
    }
}

// A full Windows message queue is not a shutdown. Keep exactly one reply
// outstanding and retry only the wake. Stop or an already delivered snapshot
// can finish immediately, including while we are waiting to retry.
async fn request_snapshot(
    reply: oneshot::Receiver<Vec<Batch>>,
    finish: &mut oneshot::Receiver<Vec<Batch>>,
    retry: Duration,
    mut wake: impl FnMut() -> bool,
) -> Snapshot {
    let response = snapshot(reply, finish);
    tokio::pin!(response);
    while !wake() {
        if let Ok(result) = timeout(retry, &mut response).await {
            return result;
        }
    }
    response.await
}

async fn run_checkpoints(
    profile: &Path,
    thread_id: u32,
    host: HostSender,
    requests: mpsc::Sender<CheckpointReply>,
    mut finish: oneshot::Receiver<Vec<Batch>>,
    cancel_delivery: Arc<Notify>,
    mut due: watch::Receiver<Option<Instant>>,
    mut local: LocalRequests,
) -> SaveResult {
    // Replay previous sessions once on startup. Failures retain their own
    // deadline, even if the user provides no more input.
    let mut retry = Some(Instant::now());
    let mut unstaged = Vec::new();
    let mut warning = None::<Instant>;
    use std::os::windows::io::AsHandle;
    let caller = std::env::current_exe().ok().map(|exe| {
        // The isolated recorder test drives the real IPC loop from its own process.
        #[cfg(test)]
        {
            exe
        }
        #[cfg(not(test))]
        {
            space_storage::install::Module::SpaceData.companion(&exe)
        }
    });
    let mut listener = ipc::Listener::new(profile, ipc::Pipe::Flush);
    let tail = loop {
        let deadline = retry.or(*due.borrow_and_update());
        let flush = tokio::select! {
            biased;
            tail = &mut finish => break tail.unwrap_or_default(),
            Some(reply) = local.recv() => {
                if reply.is_closed() { continue; }
                Flush::Host(reply)
            }
            _ = async {
                if let Some(at) = deadline {
                    tokio::time::sleep_until(at.into()).await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => Flush::Timer,
            mut pipe = listener.accept() => {
                if caller.as_ref().is_none_or(|path| space_platform::pipe::verify_client(pipe.as_handle(),path).is_err())
                    || ipc::read_flush_request(&mut pipe).await.is_err() {
                    continue;
                }
                Flush::Browser(pipe)
            }
            _ = due.changed() => continue,
        };
        if !matches!(flush, Flush::Timer) {
            // Flush must take a fresh snapshot even when an older write failed.
            // Keep later counts in Totals until the old batch is safe on disk.
            if let Err(message) = stage_checkpoint(profile, &mut unstaged) {
                warn(&host, &mut warning, message);
                retry = Some(Instant::now() + CHECKPOINT);
                flush.reply(Ack::Unconfirmed).await;
                continue;
            }
        }
        // A timer tick may retry just the outstanding checkpoint.
        if unstaged.is_empty() {
            let (tx, rx) = oneshot::channel();
            if requests.send(tx).is_err() {
                flush.reply(Ack::Unconfirmed).await;
                break finish.await.unwrap_or_default();
            }
            let response = request_snapshot(rx, &mut finish, CHECKPOINT, || {
                let posted = unsafe { PostThreadMessageW(thread_id, DRAIN, 0, 0) } != 0;
                if !posted {
                    warn(
                        &host,
                        &mut warning,
                        "统计线程暂时无法通知输入线程，计数仍在内存中，将自动重试。",
                    );
                }
                posted
            })
            .await;
            match response {
                Snapshot::Counts(data) => unstaged = data,
                Snapshot::Stopped(all) => {
                    flush.reply(Ack::Unconfirmed).await;
                    break all;
                }
                Snapshot::Missing => {
                    retry = Some(Instant::now() + CHECKPOINT);
                    flush.reply(Ack::Unconfirmed).await;
                    continue;
                }
            }
        }
        let ack = match deliver_checkpoint(profile, &mut unstaged, &cancel_delivery).await {
            Ok(()) => {
                retry = None;
                Ack::Confirmed
            }
            Err(message) => {
                retry = Some(Instant::now() + CHECKPOINT);
                warn(&host, &mut warning, message);
                Ack::Unconfirmed
            }
        };
        flush.reply(ack).await;
    };
    unstaged.extend(tail);
    finish_recording(profile, &unstaged).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_input_arms_a_deadline_and_flush_cancels_it() {
        let (mut clock, mut due) = BatchClock::new();
        assert!(due.borrow_and_update().is_none());
        clock.touch();
        let first = due.borrow_and_update().unwrap();
        for _ in 0..10_000 {
            clock.touch();
        }
        assert!(!due.has_changed().unwrap());
        assert_eq!(*due.borrow(), Some(first));
        clock.drained();
        assert!(due.borrow_and_update().is_none());
        clock.drained();
        assert!(!due.has_changed().unwrap());
        clock.touch();
        assert!(due.has_changed().unwrap());
    }

    #[tokio::test]
    async fn stop_preserves_a_snapshot_already_sent_before_the_tail() {
        let (send, reply) = oneshot::channel();
        let (stop, mut finish) = oneshot::channel();
        let batch = |sequence| Batch {
            sequence,
            ..Default::default()
        };
        send.send(vec![batch(1)]).unwrap();
        stop.send(vec![batch(2)]).unwrap();
        let Snapshot::Stopped(all) = snapshot(reply, &mut finish).await else {
            panic!("shutdown should win when both replies are ready");
        };
        assert_eq!(all.iter().map(|b| b.sequence).collect::<Vec<_>>(), [1, 2]);
    }

    #[tokio::test]
    async fn failed_wake_retries_the_same_snapshot_and_stop_interrupts_it() {
        let (send, reply) = oneshot::channel();
        let (_stop, mut finish) = oneshot::channel();
        let mut send = Some(send);
        let mut attempts = 0;
        let result = request_snapshot(reply, &mut finish, Duration::from_millis(1), || {
            attempts += 1;
            if attempts == 1 {
                return false;
            }
            send.take()
                .unwrap()
                .send(vec![Batch {
                    sequence: 7,
                    ..Default::default()
                }])
                .unwrap();
            true
        })
        .await;
        assert_eq!(attempts, 2);
        assert!(
            matches!(result, Snapshot::Counts(data) if data.len() == 1 && data[0].sequence == 7)
        );

        let (_send, reply) = oneshot::channel();
        let (stop, mut finish) = oneshot::channel();
        stop.send(vec![Batch {
            sequence: 8,
            ..Default::default()
        }])
        .unwrap();
        let result = timeout(
            Duration::from_secs(1),
            request_snapshot(reply, &mut finish, CHECKPOINT, || false),
        )
        .await
        .unwrap();
        assert!(
            matches!(result, Snapshot::Stopped(data) if data.len() == 1 && data[0].sequence == 8)
        );
    }

    #[tokio::test]
    async fn missing_snapshot_is_not_an_empty_success() {
        let (send, reply) = oneshot::channel();
        let (_stop, mut finish) = oneshot::channel();
        drop(send);
        assert!(matches!(
            snapshot(reply, &mut finish).await,
            Snapshot::Missing
        ));
    }
}

#[tokio::test]
async fn cancelled_requests_cannot_confirm_a_later_checkpoint() {
    let (handle, mut worker) = Checkpoint::channel();
    let ask = || {
        let handle = handle.clone();
        tokio::spawn(async move { handle.confirm().await })
    };
    // Force the timeout after enqueueing, leaving a real late reply.
    assert!(
        tokio::time::timeout(Duration::from_millis(20), handle.confirm())
            .await
            .is_err()
    );
    let old = worker.try_recv().unwrap();
    let second = ask();
    assert!(old.send(Ack::Confirmed).is_err());
    Flush::Host(worker.recv().await.unwrap())
        .reply(Ack::Unconfirmed)
        .await;
    assert!(!second.await.unwrap());
    let third = ask();
    Flush::Host(worker.recv().await.unwrap())
        .reply(Ack::Confirmed)
        .await;
    assert!(third.await.unwrap());
    drop(worker);
    assert!(!handle.confirm().await);
}
