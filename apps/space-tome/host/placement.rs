//! The main UI thread owns the hooks. No enumeration or idle wakeups.
//! A new top-level window receives at most two placement requests.
use space_layout_core::{
    model::{class_key, identity, Desktop, Entry, Window},
    native::{screens, Scope},
    store::Store,
};
use space_platform::hooks::EventHook;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

const TIMER: usize = 0x53a;
const CREATE_TTL: Duration = Duration::from_secs(30);
const MAX_CREATED: usize = 512;
struct Job {
    due: Instant,
    pid: u32,
    check: Option<(Window, Entry)>,
}
#[derive(Default)]
struct Events {
    host: HWND,
    classes: HashSet<String>,
    created: HashMap<HWND, (u32, Instant)>,
    checking: HashSet<HWND>,
    jobs: HashMap<HWND, Job>,
    running: bool,
}
impl Events {
    fn cancel(&mut self, h: HWND) {
        self.created.remove(&h);
        self.jobs.remove(&h);
        self.checking.remove(&h);
    }
    fn remember(&mut self, h: HWND, pid: u32, now: Instant) {
        self.created
            .retain(|_, (_, at)| now.saturating_duration_since(*at) < CREATE_TTL);
        if self.created.len() >= MAX_CREATED {
            if let Some((&old, _)) = self.created.iter().min_by_key(|(_, (_, at))| *at) {
                self.created.remove(&old);
            }
        }
        self.created.insert(h, (pid, now));
    }
    fn shown(&mut self, h: HWND, now: Instant) -> Option<u32> {
        let (pid, at) = self.created.remove(&h)?;
        (now.saturating_duration_since(at) < CREATE_TTL).then_some(pid)
    }
    fn begin(&mut self, h: HWND, now: Instant) -> Option<Job> {
        if self.jobs.get(&h)?.due > now {
            return None;
        }
        self.checking.insert(h);
        self.jobs.remove(&h)
    }
    fn finish(&mut self, h: HWND, retry: Option<Job>) {
        if self.checking.remove(&h) {
            if let Some(job) = retry {
                self.jobs.insert(h, job);
            }
        }
    }
}
thread_local! { static EVENTS:RefCell<Events>=RefCell::new(Events::default()); }

unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    kind: u32,
    h: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if h == 0 || object != OBJID_WINDOW || child != 0 {
        return;
    }
    EVENTS.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return;
        };
        if state.host == 0 {
            return;
        }
        match kind {
            EVENT_OBJECT_CREATE => {
                state.cancel(h);
                if GetWindowLongW(h, GWL_STYLE) as u32 & WS_CHILD != 0
                    || GetWindow(h, GW_OWNER) != 0
                    || !state.classes.contains(class_key(&crate::native::class(h)))
                {
                    return;
                }
                let mut pid = 0;
                if GetWindowThreadProcessId(h, &mut pid) != 0 && pid != 0 {
                    state.remember(h, pid, Instant::now());
                }
            }
            EVENT_OBJECT_SHOW => {
                // A second SHOW (tray restore, tab switch) has no CREATE ticket.
                let Some(pid) = state.shown(h, Instant::now()) else {
                    return;
                };
                if !state.running {
                    if SetTimer(state.host, TIMER, 50, None) == 0 {
                        return;
                    }
                    state.running = true;
                }
                state.jobs.insert(
                    h,
                    Job {
                        due: Instant::now() + Duration::from_millis(300),
                        pid,
                        check: None,
                    },
                );
            }
            EVENT_SYSTEM_MOVESIZESTART | EVENT_OBJECT_DESTROY => {
                state.cancel(h);
            }
            _ => {}
        }
    });
}
#[derive(Default)]
pub(super) struct Watch {
    rules: HashMap<(String, String), Vec<Entry>>,
    hooks: Vec<EventHook>,
}
impl Watch {
    fn clear(&mut self) {
        self.hooks.clear();
        self.rules.clear();
        EVENTS.with(|events| {
            let state = events.take();
            if state.running {
                unsafe {
                    KillTimer(state.host, TIMER);
                }
            }
        });
    }

    pub fn reload(&mut self, host: HWND, root: &Path) -> Result<(), &'static str> {
        self.clear();
        let (_, lib) = Store::open(root, true).map_err(|_| "读取窗序方案失败，自动归位已停用。")?;
        let mut rules: HashMap<_, Vec<Entry>> = HashMap::new();
        for entry in lib
            .items
            .into_iter()
            .flat_map(|s| s.entries)
            .filter(|e| e.placement.auto)
        {
            rules
                .entry(identity(&entry.path, &entry.class))
                .or_default()
                .push(entry);
        }
        if rules.is_empty() {
            return Ok(());
        }
        let mut hooks = Vec::new();
        for (first, last) in [
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZESTART),
        ] {
            let hook = unsafe {
                SetWinEventHook(
                    first,
                    last,
                    0,
                    Some(event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if hook == 0 {
                return Err("窗口自动归位未能启动，请重启 SpaceTome。");
            }
            hooks.push(unsafe { EventHook::from_raw(hook) });
        }
        EVENTS.with(|events| {
            events.replace(Events {
                host,
                classes: rules.keys().map(|(_, class)| class.clone()).collect(),
                ..Default::default()
            })
        });
        self.rules = rules;
        self.hooks = hooks;
        Ok(())
    }

    fn rule(&self, w: &Window) -> Option<&Entry> {
        let entries = self.rules.get(&identity(&w.path, &w.class))?;
        match entries.as_slice() {
            [only] => Some(only),
            // Multiple portable installations are ambiguous after a move.
            _ => entries
                .iter()
                .find(|e| e.path.to_lowercase() == w.path.to_lowercase()),
        }
    }
    fn process(&self, h: HWND, job: Job) -> Option<Job> {
        let current = || EVENTS.with(|slot| slot.borrow().checking.contains(&h));
        if job.due.elapsed() > Duration::from_secs(2) {
            return None;
        }
        let w = Scope::Desktop
            .read(h)
            .filter(|w| w.pid == job.pid && w.normal)?;
        if let Some((original, target)) = job.check {
            if original.same(&w)
                && !target.reached(&w)
                && target.target(&screens().1) == Some(target.bounds)
            {
                Scope::Desktop.place_if(&target, &w, current);
            }
            return None;
        }
        let mut target = self.rule(&w)?.clone();
        target.bounds = target.target(&screens().1)?;
        if !target.reached(&w) && !Scope::Desktop.place_if(&target, &w, current) {
            return None;
        }
        Some(Job {
            due: Instant::now() + Duration::from_millis(240),
            pid: w.pid,
            check: Some((w, target)),
        })
    }
    pub fn handles(&self, msg: &MSG) -> bool {
        if msg.message != WM_TIMER || msg.wParam != TIMER {
            return false;
        }
        let now = Instant::now();
        // Do not hold a RefCell borrow over cross-process calls.
        let due = EVENTS.with(|events| {
            let queue = events.borrow();
            queue
                .jobs
                .iter()
                .filter_map(|(&h, j)| (j.due <= now).then_some(h))
                .collect::<Vec<_>>()
        });
        for h in due {
            let Some(job) = EVENTS.with(|events| events.borrow_mut().begin(h, now)) else {
                continue;
            };
            let retry = self.process(h, job);
            EVENTS.with(|events| events.borrow_mut().finish(h, retry));
        }
        EVENTS.with(|events| {
            let mut state = events.borrow_mut();
            if state.running && state.jobs.is_empty() {
                unsafe {
                    KillTimer(state.host, TIMER);
                }
                state.running = false;
            }
        });
        true
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.clear();
    }
}

#[test]
fn cancellation_survives_reentrant_queries_and_reused_handles() {
    let mut state = Events::default();
    let now = Instant::now();
    let job = |pid| Job {
        due: now,
        pid,
        check: None,
    };
    state.jobs.insert(11, job(7));
    assert!(state.begin(11, now).is_some());
    state.cancel(11);
    assert!(!state.checking.contains(&11));
    state.jobs.insert(11, job(9));
    state.finish(11, Some(job(7)));
    assert_eq!(state.jobs[&11].pid, 9);
    state.remember(12, 1, now);
    assert_eq!(state.shown(12, now + CREATE_TTL), None);
    for i in 1..=MAX_CREATED + 1 {
        state.remember(i as isize, 7, now + Duration::from_millis(i as u64));
    }
    assert_eq!(state.created.len(), MAX_CREATED);
    assert!(!state.created.contains_key(&1));
    assert_eq!(state.shown(2, now + Duration::from_secs(1)), Some(7));
    assert_eq!(state.shown(2, now + Duration::from_secs(1)), None);
}
