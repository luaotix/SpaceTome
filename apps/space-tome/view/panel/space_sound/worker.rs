//! Only this worker owns COM interfaces. Rebuild the session list at a lower
//! rate than the meters, and publish at most one unread frame to the window.
pub(super) use space_platform::com::audio::{Change, Level};
use space_platform::{
    com::{
        audio::{Playback, Volume},
        Apartment, Result,
    },
    window::FileIcon,
};
use std::{
    collections::HashMap,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

pub(in crate::view::panel) mod assets;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Target {
    device: String,
    // Zero denotes the endpoint. A new generation cannot inherit old edits.
    generation: u64,
}
#[derive(Clone)]
pub(super) struct Row {
    pub target: Target,
    pub system: bool,
    pub active: bool,
    pub label: String,
    pub icon: Option<Arc<FileIcon>>,
    pub level: Level,
}
impl Row {
    pub fn master(&self) -> bool {
        self.target.generation == 0
    }
    pub fn adjust(&mut self, change: Change) {
        match change {
            Change::Level(v) => self.level.percent = v,
            Change::Mute(m) => self.level.muted = m,
        }
    }
}

struct Group {
    key: String,
    members: Vec<String>,
    image: Option<std::path::PathBuf>,
    icon_path: String,
    indirect: Option<String>,
    row: Row,
    volumes: Vec<Volume>,
}

// Compare consecutive enumerations, even during a drag. A -> A+B -> B
// is continuous. A -> B, even at the same path, is not.
fn bind(groups: &mut [Group], previous: &[Group]) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    for group in groups.iter_mut() {
        let prior = previous.iter().find(|old| {
            old.row.target.device == group.row.target.device
                && old.key == group.key
                && old.members.iter().any(|id| group.members.contains(id))
        });
        group.row.target.generation = prior.map_or_else(
            || NEXT.fetch_add(1, Ordering::Relaxed),
            |old| old.row.target.generation,
        );
    }
    groups.sort_by_key(|g| {
        previous
            .iter()
            .position(|p| p.row.target == g.row.target)
            .unwrap_or(usize::MAX)
    });
}
struct Source {
    device: Playback,
    groups: Vec<Group>,
    refresh: Instant,
}
fn combined(levels: impl Iterator<Item = Level>) -> Option<Level> {
    levels.reduce(|a, b| Level {
        percent: a.percent.max(b.percent),
        peak: a.peak.max(b.peak),
        muted: a.muted && b.muted,
    })
}

impl Source {
    fn connect() -> Result<Self> {
        let device = Playback::connect()?;
        let mut source = Self {
            device,
            groups: vec![],
            refresh: Instant::now(),
        };
        source.enumerate()?;
        Ok(source)
    }
    fn enumerate(&mut self) -> Result<()> {
        let mut groups: Vec<Group> = vec![];
        let mut by_app = HashMap::new();
        let mut paths = HashMap::new();
        for s in self.device.sessions()? {
            let path = paths.entry(s.pid).or_insert_with(|| {
                if s.system || s.pid == 0 {
                    None
                } else {
                    space_platform::process::image(s.pid)
                }
            });
            let stem = path
                .as_ref()
                .and_then(|p| p.file_stem())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let key = if s.system {
                "system".to_string()
            } else if path.is_none()
                || matches!(
                    stem.to_lowercase().as_str(),
                    "svchost" | "rundll32" | "applicationframehost" | "dllhost"
                )
            {
                format!("session:{}", s.instance)
            } else {
                path.as_ref().unwrap().to_string_lossy().to_lowercase()
            };
            let index = *by_app.entry(key.clone()).or_insert_with(|| {
                let indirect = s.name.starts_with('@').then(|| s.name.clone());
                let label = if s.system {
                    "系统声音".into()
                } else if !s.name.trim().is_empty() && indirect.is_none() {
                    s.name
                } else if !stem.is_empty() {
                    stem
                } else {
                    format!("应用 · {}", s.pid)
                };
                groups.push(Group {
                    key,
                    members: vec![],
                    image: path.clone(),
                    icon_path: s.icon_path,
                    indirect,
                    row: Row {
                        system: s.system,
                        active: false,
                        target: Target {
                            device: self.device.id.clone(),
                            generation: 0,
                        },
                        label,
                        icon: None,
                        level: Level::default(),
                    },
                    volumes: vec![],
                });
                groups.len() - 1
            });
            groups[index].row.active |= s.active;
            groups[index].members.push(s.instance);
            groups[index].volumes.push(s.volume);
        }
        bind(&mut groups, &self.groups);
        self.groups = groups;
        self.refresh = Instant::now() + Duration::from_millis(850);
        Ok(())
    }
    fn apply(&self, target: &Target, change: Change) -> bool {
        if self.device.id != target.device {
            return false;
        }
        if target.generation == 0 {
            return self.device.master.apply(change).is_ok();
        }
        let Some(group) = self.groups.iter().find(|g| g.row.target == *target) else {
            return false;
        };
        let mut ok = true;
        for volume in &group.volumes {
            ok &= volume.apply(change).is_ok();
        }
        ok
    }
    fn read(&mut self, cache: &mut assets::Cache) -> Result<Vec<Row>> {
        if Instant::now() >= self.refresh {
            if !self.device.is_default() {
                *self = Self::connect()?;
            } else {
                self.enumerate()?;
            }
        }
        let mut rows = vec![Row {
            target: Target {
                device: self.device.id.clone(),
                generation: 0,
            },
            active: false,
            label: self.device.name.clone(),
            system: false,
            icon: None,
            level: self.device.master.read()?,
        }];
        cache.collect();
        for group in &self.groups {
            if let Some(level) = combined(group.volumes.iter().filter_map(|v| v.read().ok())) {
                let mut row = group.row.clone();
                row.level = level;
                if !row.system {
                    row.icon = cache.icon(&group.icon_path, group.image.as_deref());
                    if let Some(name) = group.indirect.as_deref().and_then(|s| cache.name(s)) {
                        row.label = name;
                    }
                }
                rows.push(row);
            }
        }
        Ok(rows)
    }
}

struct Edit {
    seq: u64,
    target: Target,
    change: Change,
}
struct Snapshot {
    seq: u64,
    rows: Vec<Row>,
    failed: bool,
}
#[derive(Default)]
struct Slot {
    latest: Option<Snapshot>,
    closed: bool,
    posted: bool,
}
type Latest = Arc<Mutex<Slot>>;

// The producer owns termination as well as frame notifications. The UI
// never has to guess whether a thread is about to exit. Only move values
// under the lock. COM calls and releasing icon handles stay outside it.
struct Producer {
    window: windows_sys::Win32::Foundation::HWND,
    slot: Latest,
}
impl Producer {
    fn publish(&self, frame: Option<Snapshot>) {
        let closed = frame.is_none();
        let (previous, post) = {
            let mut slot = self.slot.lock().unwrap_or_else(|err| err.into_inner());
            slot.closed = closed;
            let post = self.window != 0 && (!slot.posted || closed);
            slot.posted |= post;
            (std::mem::replace(&mut slot.latest, frame), post)
        };
        drop(previous);
        if post {
            let ok = unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    self.window,
                    super::SAMPLE_READY,
                    0,
                    0,
                )
            };
            if ok == 0 {
                self.slot.lock().unwrap_or_else(|e| e.into_inner()).posted = false;
            }
        }
    }
}
impl Drop for Producer {
    fn drop(&mut self) {
        self.publish(None);
    }
}
type AudioThread = std::thread::JoinHandle<()>;
thread_local! {
    static RETIRED: std::cell::RefCell<Vec<AudioThread>> = const { std::cell::RefCell::new(Vec::new()) };
}
// Closing the popup only disconnects the sender. Give queued edits and COM
// teardown a bounded grace period when destroying the window at process exit.
pub(super) fn reap(budget: Duration) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
    let deadline = Instant::now() + budget;
    RETIRED.with(|slot| {
        let mut threads = slot.borrow_mut();
        for i in (0..threads.len()).rev() {
            let ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u32;
            if unsafe { WaitForSingleObject(threads[i].as_raw_handle() as isize, ms) }
                == WAIT_OBJECT_0
            {
                let _ = threads.swap_remove(i).join();
            }
        }
    });
}
pub(super) struct Worker {
    tx: mpsc::Sender<Edit>,
    thread: Option<AudioThread>,
    latest: Latest,
    seq: u64,
}
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(handle) = self.thread.take() {
            RETIRED.with(|slot| slot.borrow_mut().push(handle));
        }
    }
}

// Return false only after consuming all edits that preceded disconnection.
fn drain(mut edit: Edit, rx: &mpsc::Receiver<Edit>, mut apply: impl FnMut(Edit)) -> bool {
    loop {
        let next = rx.try_recv();
        if !next.as_ref().is_ok_and(|n| {
            n.target == edit.target
                && matches!(
                    (edit.change, n.change),
                    (Change::Level(_), Change::Level(_))
                )
        }) {
            apply(edit);
        }
        match next {
            Ok(n) => edit = n,
            Err(mpsc::TryRecvError::Disconnected) => return false,
            Err(mpsc::TryRecvError::Empty) => return true,
        }
    }
}
impl Worker {
    pub fn start(window: windows_sys::Win32::Foundation::HWND) -> Option<Self> {
        reap(Duration::ZERO);
        let (tx, rx) = mpsc::channel::<Edit>();
        let latest = Latest::default();
        let output = latest.clone();
        let thread = std::thread::Builder::new()
            .name("SpaceTome SpaceSound audio".into())
            .spawn(move || {
                let producer = Producer {
                    window,
                    slot: output,
                };
                let Ok(_com) = Apartment::multithreaded() else {
                    return;
                };
                let mut cache = assets::Cache::new();
                let mut source: Option<Source> = None;
                let mut seq = 0;
                let mut failed_until = Instant::now();
                loop {
                    let rows = {
                        if source.is_none() {
                            source = Source::connect().ok();
                        }
                        source.as_mut()
                    }
                    .and_then(|src| src.read(&mut cache).ok())
                    .unwrap_or_default();
                    let offline = rows.is_empty();
                    if offline {
                        source = None;
                    }
                    producer.publish(Some(Snapshot {
                        seq,
                        rows,
                        failed: Instant::now() < failed_until,
                    }));
                    let wait = Duration::from_millis(if offline { 900 } else { 80 });
                    let edit = match rx.recv_timeout(wait) {
                        Ok(edit) => edit,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    };
                    if !drain(edit, &rx, |edit| {
                        seq = edit.seq;
                        if !source
                            .as_ref()
                            .is_some_and(|src| src.apply(&edit.target, edit.change))
                        {
                            failed_until = Instant::now() + Duration::from_secs(2);
                        }
                    }) {
                        return;
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx,
            latest,
            thread: Some(thread),
            seq: 0,
        })
    }
    pub fn edit(&mut self, target: Target, change: Change) {
        self.seq += 1;
        let _ = self.tx.send(Edit {
            seq: self.seq,
            target,
            change,
        });
    }
    pub fn take(&self) -> Option<(Vec<Row>, bool)> {
        let snap = {
            let mut slot = self.latest.lock().unwrap_or_else(|e| e.into_inner());
            slot.posted = false;
            if slot.closed {
                return Some((vec![], false));
            }
            slot.latest.take()?
        };
        (snap.seq == self.seq).then_some((snap.rows, snap.failed))
    }
}

#[cfg(test)]
pub(super) fn sample() -> Vec<Row> {
    [
        ("显示器扬声器 (NVIDIA High Definition Audio)", 58, 0.004, ""),
        (
            "Chrome",
            35,
            0.,
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ),
        (
            "Windows Media Player",
            24,
            0.032,
            r"C:\Program Files\Windows Media Player\wmplayer.exe",
        ),
        (
            "Microsoft Edge",
            100,
            0.,
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        ),
        ("记事本", 80, 0., r"C:\Windows\System32\notepad.exe"),
        ("系统声音", 10, 0., ""),
        ("SpaceTome", 28, 0., ""),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (label, percent, peak, exe))| Row {
        system: i == 5,
        active: matches!(i, 1 | 2),
        target: Target {
            device: "test".into(),
            generation: i as u64,
        },
        label: label.into(),
        icon: if i == 6 {
            std::env::current_exe()
                .ok()
                .and_then(|p| FileIcon::load(&p))
                .map(Arc::new)
        } else if exe.is_empty() {
            None
        } else {
            FileIcon::load(std::path::Path::new(exe)).map(Arc::new)
        },
        level: Level {
            percent,
            muted: i == 4,
            peak,
        },
    })
    .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "read-only worker lifecycle on a host with a playback device"]
    fn live_worker_read_only() {
        let worker = Worker::start(0).unwrap();
        let start = Instant::now();
        let mut frames = 0;
        let mut icons = 0;
        while start.elapsed() < Duration::from_millis(1500) {
            if let Some((rows, failed)) = worker.take() {
                assert!(!failed);
                assert!(rows.first().is_some_and(Row::master));
                assert!(rows[1..].iter().all(|r| !r.master()));
                frames += 1;
                icons = rows.iter().filter(|row| row.icon.is_some()).count();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(worker);
        reap(Duration::from_millis(180));
        RETIRED.with(|slot| assert!(slot.borrow().is_empty()));
        assert!(frames >= 2);
        println!("Read {frames} snapshots, {icons} icons in final snapshot, worker joined");
    }
    #[test]
    fn drag_tracks_overlapping_generations_only() {
        let row = sample().remove(1);
        let group = |device: &str, key: &str, ids: &[&str], old: &[Group]| {
            let mut g = [Group {
                key: key.into(),
                row: row.clone(),
                members: ids.iter().map(|s| s.to_string()).collect(),
                volumes: vec![],
                image: None,
                icon_path: String::new(),
                indirect: None,
            }];
            g[0].row.target.device = device.into();
            bind(&mut g, old);
            g
        };
        let a = group("out", "browser", &["a"], &[]);
        let ab = group("out", "browser", &["b", "a"], &a);
        let b = group("out", "browser", &["b"], &ab);
        let drag = &a[0].row.target;
        assert_eq!(drag, &ab[0].row.target);
        assert_eq!(drag, &b[0].row.target);
        for new in [
            group("out", "browser", &["c"], &b),
            group("out", "other", &["b"], &b),
            group("new", "browser", &["b"], &b),
            group("out", "browser", &["a"], &[]),
        ] {
            assert_ne!(drag, &new[0].row.target);
        }
    }
    #[test]
    fn close_drains_last_position_and_mute_before_join() {
        let (tx, rx) = mpsc::channel();
        let (result, reply) = mpsc::channel();
        let target = sample()[1].target.clone();
        let mut worker = Worker {
            tx,
            thread: None,
            latest: Latest::default(),
            seq: 0,
        };
        for change in [Change::Level(1), Change::Level(8), Change::Mute(true)] {
            worker.edit(target.clone(), change);
        }
        let (go, wait) = mpsc::channel();
        worker.thread = Some(std::thread::spawn(move || {
            wait.recv().unwrap();
            let mut edits = vec![];
            let open = drain(rx.recv().unwrap(), &rx, |e| edits.push(e.change));
            result.send((open, edits)).unwrap();
        }));
        drop(worker);
        go.send(()).unwrap();
        reap(Duration::from_secs(2));
        RETIRED.with(|slot| assert!(slot.borrow().is_empty()));
        assert_eq!(
            reply.try_recv().unwrap(),
            (false, vec![Change::Level(8), Change::Mute(true)])
        );
    }
    #[test]
    fn group_uses_highest_volume_and_peak_and_all_muted() {
        let mut a = sample()[2].level;
        let b = sample()[4].level;
        let group = combined([a, b].into_iter()).unwrap();
        assert_eq!((group.percent, group.peak, group.muted), (80, 0.032, false));
        a.muted = true;
        assert!(combined([a, b].into_iter()).unwrap().muted);
    }
    #[test]
    fn latest_frame_and_worker_exit_are_observable_without_polling() {
        let (tx, _rx) = mpsc::channel();
        let worker = Worker {
            tx,
            thread: None,
            latest: Latest::default(),
            seq: 0,
        };
        let producer = Producer {
            window: 0,
            slot: worker.latest.clone(),
        };
        for failed in [false, true] {
            producer.publish(Some(Snapshot {
                seq: 0,
                rows: sample(),
                failed,
            }));
        }
        assert!(worker.take().unwrap().1);
        assert!(worker.take().is_none());
        producer.publish(Some(Snapshot {
            seq: 0,
            rows: sample(),
            failed: false,
        }));
        drop(producer);
        assert!(worker.take().unwrap().0.is_empty());
    }
    #[test]
    fn stale_sample_cannot_overwrite_drag() {
        let (tx, _rx) = mpsc::channel();
        let mut worker = Worker {
            tx,
            thread: None,
            latest: Latest::default(),
            seq: 0,
        };
        worker.latest.lock().unwrap().latest = Some(Snapshot {
            seq: 0,
            rows: sample(),
            failed: false,
        });
        worker.edit(sample()[1].target.clone(), Change::Level(13));
        assert!(worker.take().is_none());
    }
}
