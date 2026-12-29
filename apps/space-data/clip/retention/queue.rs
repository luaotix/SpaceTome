//! One coalesced request. When the queue is empty there is no timer.
use super::*;
use space_storage::protection::{CLEANUP_IDLE_SECONDS, CLEANUP_MAX_WAIT_SECONDS};

#[derive(Clone, Copy)]
struct Pending {
    first: Instant,
    last: Instant,
}
impl Pending {
    fn deadline(self) -> Instant {
        (self.last + Duration::from_secs(CLEANUP_IDLE_SECONDS))
            .min(self.first + Duration::from_secs(CLEANUP_MAX_WAIT_SECONDS))
    }
}

#[derive(Clone)]
pub(super) struct Queue(watch::Sender<Option<Pending>>);
impl Default for Queue {
    fn default() -> Self {
        Self(watch::channel(None).0)
    }
}
impl Queue {
    pub(super) fn set(&self, needed: bool) {
        self.0.send_if_modified(|pending| {
            if pending.is_some() == needed {
                return false;
            }
            let now = Instant::now();
            *pending = needed.then_some(Pending {
                first: now,
                last: now,
            });
            true
        });
    }
    pub(super) fn activity(&self) {
        self.0.send_if_modified(|pending| {
            let Some(p) = pending else { return false };
            p.last = Instant::now();
            true
        });
    }
    pub(super) fn take(&self, now: Instant) -> bool {
        self.0.send_if_modified(|pending| {
            if pending.is_some_and(|p| p.deadline() <= now) {
                *pending = None;
                true
            } else {
                false
            }
        })
    }
}

impl Maintenance {
    pub(crate) async fn worker(
        self,
        profile: PathBuf,
        mut stop: watch::Receiver<bool>,
        job: crate::jobs::Job,
    ) {
        let mut rx = self.queue.0.subscribe();
        let mut startup = true;
        loop {
            if *stop.borrow() {
                break;
            }
            if !startup {
                let deadline = rx.borrow_and_update().map(Pending::deadline);
                let idle = self.requests.load(Ordering::Acquire) % 2 == 0;
                tokio::select! {
                    biased;
                    _ = stop.changed() => break,
                    _ = rx.changed() => continue,
                    _ = async {
                        match deadline.filter(|_| idle) {
                            Some(due) => tokio::time::sleep_until(due.into()).await,
                            None => std::future::pending().await,
                        }
                    } => {}
                }
            }
            job.start(
                self.clone()
                    .scheduled(profile.clone(), stop.clone(), startup),
            );
            job.wait().await;
            startup = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_has_no_deadline_and_bursts_share_a_bounded_wait() {
        let q = Queue::default();
        let mut rx = q.0.subscribe();
        q.activity();
        assert!(!rx.has_changed().unwrap());
        q.set(true);
        let p = rx.borrow_and_update().unwrap();
        for _ in 0..100 {
            q.set(true);
        }
        assert!(!rx.has_changed().unwrap());
        assert_eq!(p.deadline(), p.first + Duration::from_secs(5));
        let busy = Pending {
            last: p.first + Duration::from_secs(58),
            ..p
        };
        assert_eq!(busy.deadline(), p.first + Duration::from_secs(60));
        assert!(!q.take(p.first));
        assert!(q.take(p.deadline()));
        assert!(!q.take(p.deadline()));
        assert!(rx.borrow_and_update().is_none());
        q.activity();
        assert!(!rx.has_changed().unwrap());
    }
}
