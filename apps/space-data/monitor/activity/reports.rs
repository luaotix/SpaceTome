//! One subscription while the readout needs reports. File operations have a
//! bounded job, and waiting for the next change occupies no blocking worker.
use super::*;
use crate::{wait::Directory, wind};
use std::path::PathBuf;

const RECHECK: Duration = Duration::from_secs(120);
const RETRY: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_millis(500);

pub(super) struct Watch(tokio::task::JoinHandle<()>);
impl Drop for Watch {
    fn drop(&mut self) {
        self.0.abort();
    }
}
impl Watch {
    pub(super) fn start(store: &db::Store, profile: &Path, job: &jobs::Job) -> Self {
        Self(tokio::spawn(observe(
            store.clone(),
            profile.to_owned(),
            job.clone(),
        )))
    }
}

struct Subscription {
    path: PathBuf,
    directory: Directory,
    since: Instant,
}
impl Subscription {
    fn bind(previous: Option<Self>, path: &Path) -> Option<Self> {
        if let Some(sub) = previous.filter(|s| s.path == path && s.since.elapsed() < RECHECK) {
            return Some(sub);
        }
        // Also rebind a directory replaced at the same path without a signal.
        Some(Self {
            path: path.to_owned(),
            directory: Directory::open(path, true).ok()?,
            since: Instant::now(),
        })
    }
}

async fn observe(store: db::Store, profile: PathBuf, job: jobs::Job) {
    let mut last = None;
    let mut next_change = Instant::now();
    let mut watch = None;
    loop {
        let root = profile.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            let path = wind::stats_dir(&root).ok()?;
            // Bind before reading, so any save during this snapshot will wake us.
            let subscription = Subscription::bind(watch, &path);
            let files = wind::inventory(&path).ok().map(|v| (path, v));
            Some((subscription, files))
        })
        .await;
        let (subscription, files) = snapshot.ok().flatten().unwrap_or_default();
        watch = subscription;
        let mut retry = files.is_none() || job.busy();
        if let Some(files) = files {
            if last.as_ref() != Some(&files) || job.failed() {
                if job.try_start(wind::collect(store.clone(), profile.clone())) {
                    // Do not let the initial snapshot delay the first real save.
                    if last.is_some() {
                        next_change = Instant::now() + RETRY;
                    }
                    last = Some(files);
                }
                retry = true;
            }
        }
        let Some(sub) = &mut watch else {
            tokio::time::sleep(RETRY).await;
            continue;
        };
        let refresh = RECHECK.saturating_sub(sub.since.elapsed());
        let limit = if retry { refresh.min(RETRY) } else { refresh };
        match tokio::time::timeout(limit, sub.directory.changed()).await {
            Err(_) => {}
            Ok(Ok(())) => {
                let delay = next_change
                    .saturating_duration_since(Instant::now())
                    .max(SETTLE);
                tokio::time::sleep(delay).await;
            }
            Ok(Err(_)) => {
                watch = None;
                tokio::time::sleep(RETRY).await;
            }
        }
    }
}
