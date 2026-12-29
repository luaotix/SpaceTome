use super::*;
use std::future::Future;
use tokio::sync::watch;
#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Idle,
    Busy,
    Failed,
    SegmentationFailed,
}
#[derive(Clone)]
pub struct Job(watch::Sender<State>);
impl Default for Job {
    fn default() -> Self {
        Self(watch::channel(State::Idle).0)
    }
}
impl Job {
    pub fn busy(&self) -> bool {
        *self.0.borrow() == State::Busy
    }
    pub fn failed(&self) -> bool {
        matches!(*self.0.borrow(), State::Failed | State::SegmentationFailed)
    }
    pub fn state(&self) -> State {
        *self.0.borrow()
    }
    pub fn start(&self, work: impl Future<Output = Result<()>> + Send + 'static) {
        self.try_start(work);
    }
    // A directory notification racing with a manual refresh must not mark
    // its snapshot as consumed if another job already owns the slot.
    pub fn try_start(&self, work: impl Future<Output = Result<()>> + Send + 'static) -> bool {
        if !self.0.send_if_modified(|s| {
            if *s == State::Busy {
                false
            } else {
                *s = State::Busy;
                true
            }
        }) {
            return false;
        }
        let tx = self.0.clone();
        tokio::spawn(async move {
            let result = tokio::spawn(work).await;
            tx.send_replace(match result {
                Ok(Ok(())) => State::Idle,
                Ok(Err(e)) if e.is::<words::SegmentationFailed>() => State::SegmentationFailed,
                _ => State::Failed,
            });
        });
        true
    }
    pub async fn wait(&self) {
        let mut rx = self.0.subscribe();
        let _ = rx.wait_for(|s| *s != State::Busy).await;
    }
}
#[derive(Clone, Default)]
pub struct Jobs {
    pub wind: Job,
    pub words: Job,
    pub icons: Job,
    pub backup: Job,
    pub personal: Job,
    pub cleanup: Job,
}
impl Jobs {
    pub fn warning(&self) -> &'static str {
        if self.wind.failed() {
            "输入法统计采集失败，保留上次结果。"
        } else if self.icons.failed() {
            "此次未能更新应用图标。"
        } else if self.backup.failed() || self.personal.failed() {
            "自动备份未完成，已保留之前的备份。"
        } else if self.cleanup.failed() {
            "剪藏自动清理未完成，请检查剪藏库与清理设置。"
        } else {
            ""
        }
    }
    pub async fn wait(&self) {
        tokio::join!(
            self.wind.wait(),
            self.words.wait(),
            self.icons.wait(),
            self.backup.wait(),
            self.personal.wait(),
            self.cleanup.wait()
        );
    }
}

#[tokio::test]
async fn manual_refresh_does_not_consume_a_concurrent_file_change() {
    let job = Job::default();
    let (release, held) = tokio::sync::oneshot::channel();
    job.start(async move { Ok(held.await?) });
    assert!(!job.try_start(async { panic!("two simultaneous imports") }));
    release.send(()).unwrap();
    job.wait().await;
    assert!(job.try_start(async { Ok(()) }));
    job.wait().await;
    assert!(!job.failed());
}
