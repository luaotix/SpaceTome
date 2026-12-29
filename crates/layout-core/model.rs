//! Form a complete plan before sending any move. Titles are for the picker only.
#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "R{:X}_{:X}_{:X}",
        now.as_nanos(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Bounds {
    pub fn visible(self, areas: &[Bounds]) -> bool {
        areas.iter().any(|a| {
            let right = (self.x as i64 + self.w as i64).min(a.x as i64 + a.w as i64);
            right - self.x.max(a.x) as i64 >= 80
                && self.y as i64 >= a.y as i64 - 12
                && (self.y as i64) < a.y as i64 + a.h as i64 - 32
        })
    }
    /// Pick by largest overlap, including monitors to the left of the primary.
    pub fn work(self, areas: &[Self]) -> Option<Self> {
        areas
            .iter()
            .copied()
            .filter_map(|a| {
                let overlap = |x: i32, w: i32, y: i32, h: i32| {
                    (i64::from(x) + i64::from(w)).min(i64::from(y) + i64::from(h))
                        - i64::from(x.max(y))
                };
                let w = overlap(self.x, self.w, a.x, a.w);
                let h = overlap(self.y, self.h, a.y, a.h);
                (w > 0 && h > 0).then(|| (w * h, a))
            })
            .max_by_key(|(area, _)| *area)
            .map(|(_, a)| a)
    }

    /// Convert a desired visible rectangle to SetWindowPos coordinates.
    pub fn outer(self, raw: Self, visible: Self) -> Option<Self> {
        let adjust = |n: i32, a: i32, b: i32| i32::try_from(n as i64 + a as i64 - b as i64).ok();
        let b = Self {
            x: adjust(self.x, raw.x, visible.x)?,
            y: adjust(self.y, raw.y, visible.y)?,
            w: adjust(self.w, raw.w, visible.w)?,
            h: adjust(self.h, raw.h, visible.h)?,
        };
        b.valid().then_some(b)
    }

    pub fn valid(self) -> bool {
        self.w > 0
            && self.h > 0
            && self.x.checked_add(self.w).is_some()
            && self.y.checked_add(self.h).is_some()
    }

    pub fn near(self, other: Self) -> bool {
        self.x.abs_diff(other.x) <= 12
            && self.y.abs_diff(other.y) <= 12
            && self.w.abs_diff(other.w) <= 12
            && self.h.abs_diff(other.h) <= 12
    }
}

pub const SNAP_LEFT: u8 = 1;
pub const SNAP_RIGHT: u8 = 2;
pub const SNAP_TOP: u8 = 4;
pub const SNAP_BOTTOM: u8 = 8;

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Hash)]
pub struct Placement {
    pub edges: u8,
    pub precise: bool,
    pub auto: bool,
}
impl Placement {
    pub fn align(self, mut b: Bounds, a: Bounds) -> Option<Bounds> {
        if !a.valid() || !b.valid() {
            return None;
        }
        let has = |flag| self.edges & flag != 0;
        if has(SNAP_LEFT) {
            b.x = a.x;
        }
        if has(SNAP_TOP) {
            b.y = a.y;
        }
        if has(SNAP_RIGHT) {
            if has(SNAP_LEFT) {
                b.w = a.w
            } else {
                b.x = (a.x + a.w).checked_sub(b.w)?
            }
        }
        if has(SNAP_BOTTOM) {
            if has(SNAP_TOP) {
                b.h = a.h
            } else {
                b.y = (a.y + a.h).checked_sub(b.h)?
            }
        }
        b.valid().then_some(b)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Show {
    #[default]
    Normal,
    Minimized,
    Maximized,
}
impl Show {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "正常",
            Self::Minimized => "最小化",
            Self::Maximized => "最大化",
        }
    }
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Launch {
    pub show: Show,
    pub args: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Entry {
    pub launch: Launch,
    pub placement: Placement,
    pub id: String,
    pub path: String,
    pub exe: String,
    pub class: String,
    pub title: String,
    pub bounds: Bounds,
}
impl Entry {
    pub fn target(&self, areas: &[Bounds]) -> Option<Bounds> {
        let b = self.bounds;
        let b = if self.placement.edges != 0 {
            self.placement.align(b, b.work(areas)?)?
        } else {
            b
        };
        (b.valid() && b.visible(areas)).then_some(b)
    }
    pub fn actual(&self, w: &Window) -> Bounds {
        if self.placement.precise {
            w.visible
        } else {
            w.bounds
        }
    }
    pub(crate) fn outer_bounds(&self, w: &Window) -> Option<Bounds> {
        if self.placement.precise && w.normal {
            self.bounds.outer(w.bounds, w.visible)
        } else {
            Some(self.bounds)
        }
    }
    pub fn request(&self, desktop: &impl Desktop, w: &Window) -> bool {
        self.outer_bounds(w).is_some_and(|b| desktop.request(w, b))
    }
    pub fn reached(&self, w: &Window) -> bool {
        if !w.normal {
            return false;
        }
        if !self.placement.precise {
            return w.bounds.near(self.bounds);
        }
        let b = self.bounds;
        let r = w.visible;
        b.x.abs_diff(r.x) <= 1
            && b.y.abs_diff(r.y) <= 1
            && b.w.abs_diff(r.w) <= 1
            && b.h.abs_diff(r.h) <= 1
            && (b.x as i64 + b.w as i64).abs_diff(r.x as i64 + r.w as i64) <= 1
            && (b.y as i64 + b.h as i64).abs_diff(r.y as i64 + r.h as i64) <= 1
    }
}
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct Scheme {
    pub login: bool,
    pub id: String,
    pub name: String,
    pub group: String,
    pub front: String,
    pub screen: String,
    pub entries: Vec<Entry>,
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub folded: bool,
}

impl Scheme {
    pub fn fingerprint(&self) -> usize {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut h);
        (h.finish() as usize).max(1)
    }
    pub fn launchable(&self) -> bool {
        let mut paths = HashSet::new();
        !self.entries.is_empty()
            && self
                .entries
                .iter()
                .all(|e| paths.insert(e.path.to_lowercase()))
    }
    // The host consumes per-window flags in v1. Keep a mixed legacy scheme
    // intact until the user explicitly turns it off.
    pub fn enabled(&self) -> bool {
        self.entries.iter().any(|e| e.placement.auto)
    }
    pub fn mixed(&self) -> bool {
        self.enabled() && self.entries.iter().any(|e| !e.placement.auto)
    }
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Library {
    pub last: String,
    pub groups: Vec<Group>,
    pub items: Vec<Scheme>,
}

impl Library {
    /// Check the entire candidate before making any change, including on
    /// batch additions and re-records. Match the host's executable key.
    pub fn conflicts(&self, index: usize, entries: &[Entry]) -> Vec<(String, Option<usize>)> {
        let mut owners = HashMap::new();
        for (i, s) in self.items.iter().enumerate().filter(|(i, _)| *i != index) {
            for entry in s.entries.iter().filter(|e| e.placement.auto) {
                owners.insert(entry.path.to_lowercase(), Some(i));
            }
        }
        let mut found = Vec::new();
        for e in entries {
            let key = e.path.to_lowercase();
            if let Some(&owner) = owners.get(&key) {
                found.push((e.exe.clone(), owner));
            } else {
                owners.insert(key, None);
            }
        }
        found
    }
    pub fn set_auto(&mut self, index: usize, on: bool) -> Result<(), Vec<(String, Option<usize>)>> {
        if on {
            let conflicts = self.conflicts(index, &self.items[index].entries);
            if !conflicts.is_empty() {
                return Err(conflicts);
            }
        }
        for e in &mut self.items[index].entries {
            e.placement.auto = on;
        }
        Ok(())
    }

    pub fn auto(&self) -> impl Iterator<Item = &Entry> {
        self.items
            .iter()
            .flat_map(|s| &s.entries)
            .filter(|e| e.placement.auto)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub hwnd: isize,
    pub pid: u32,
    pub path: String,
    pub class: String,
    pub title: String,
    pub bounds: Bounds,
    pub visible: Bounds,
    pub normal: bool,
}

impl Window {
    pub fn same(&self, other: &Self) -> bool {
        self.hwnd == other.hwnd
            && self.pid == other.pid
            && self.path.to_lowercase() == other.path.to_lowercase()
            && self.class == other.class
    }
    pub fn entry(&self, id: String) -> Entry {
        let exe = self
            .path
            .rsplit('\\')
            .next()
            .unwrap_or(&self.path)
            .to_owned();
        Entry {
            launch: Launch::default(),
            id,
            path: self.path.clone(),
            exe,
            class: self.class.clone(),
            title: self.title.clone(),
            bounds: self.visible,
            placement: Placement {
                precise: true,
                ..Default::default()
            },
        }
    }
}

pub enum Choice {
    Pick(usize),
    Skip,
    Cancel,
}
pub type Session = HashMap<String, HashMap<String, Window>>;

pub struct Target {
    entry: Entry,
    window: Window,
}
pub struct Plan {
    targets: Vec<Target>,
    errors: Vec<String>,
    front: String,
    scheme: String,
}

fn commander_class(class: &str) -> bool {
    class
        .strip_prefix("HwndWrapper[OneCommander.exe;;")
        .and_then(|s| s.strip_suffix(']'))
        .is_some_and(|s| {
            s.len() == 36
                && s.bytes().enumerate().all(|(i, b)| {
                    if matches!(i, 8 | 13 | 18 | 23) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }
                })
        })
}
pub fn class_key(class: &str) -> &str {
    if commander_class(class) {
        "HwndWrapper[OneCommander.exe;;*]"
    } else {
        class
    }
}
#[test]
fn commander_matches_guid_only() {
    let a = "HwndWrapper[OneCommander.exe;;12345678-1234-1234-1234-1234567890ab]";
    let b = a.replace("1234", "abcd");
    let exe = r"C:\Example\OneCommander.exe";
    assert_eq!(identity(exe, a), identity(exe, &b));
    assert_ne!(identity(exe, a), identity(exe, &a.replace("1234", "test")));
    assert_ne!(identity("unrelated", a), identity("unrelated", &b));
}
// The executable can move along with the install root. Its class and image
// must both identify our notes window, independently of the open document.
pub fn identity(path: &str, class: &str) -> (String, String) {
    let name = path.to_lowercase();
    if class == "SpaceNotes.Window" && name.ends_with("\\spacenotes.exe") {
        (String::new(), "SpaceNotes.Window".into())
    } else {
        // OneCommander WPF appends a new GUID to the main window class on each run.
        let class = if name.ends_with("\\onecommander.exe") {
            class_key(class)
        } else {
            class
        };
        (name, class.to_owned())
    }
}

#[cfg(test)]
#[test]
fn moved_notes_match_the_same_layout() {
    let key = identity(r"C:\trial\SpaceNotes.exe", "SpaceNotes.Window");
    assert_eq!(
        key,
        identity(r"D:\Modules\SpaceNotes\SpaceNotes.exe", "SpaceNotes.Window")
    );
    assert_ne!(key, identity(r"D:\Other\SpaceNotes.exe", "Other"));
}

pub fn resolve(
    p: &Scheme,
    windows: &[Window],
    cache: &Session,
    mut choose: impl FnMut(&Entry, &[&Window]) -> Choice,
) -> Option<Plan> {
    let mut table = HashMap::<_, Vec<&Window>>::new();
    for w in windows {
        table
            .entry(identity(&w.path, &w.class))
            .or_default()
            .push(w);
    }
    let mut counts = HashMap::new();
    for e in &p.entries {
        *counts.entry(identity(&e.path, &e.class)).or_insert(0usize) += 1;
    }
    let mut used = HashSet::new();
    let mut plan = Plan {
        targets: Vec::new(),
        errors: Vec::new(),
        front: p.front.clone(),
        scheme: p.id.clone(),
    };
    for e in &p.entries {
        let key = identity(&e.path, &e.class);
        let available: Vec<&Window> = table
            .get(&key)
            .into_iter()
            .flatten()
            .copied()
            .filter(|w| !used.contains(&w.hwnd))
            .collect();
        if available.is_empty() {
            plan.errors.push(format!("{} 未找到可用窗口", e.exe));
            continue;
        }
        let cached = cache.get(&p.id).and_then(|m| m.get(&e.id)).and_then(|w| {
            available
                .iter()
                .copied()
                .find(|candidate| candidate.same(w))
        });
        let selected = match cached {
            Some(w) => Some(w),
            None if available.len() == 1 && counts[&key] == 1 => Some(available[0]),
            None => match choose(e, &available) {
                Choice::Pick(i) => available.get(i).copied(),
                Choice::Skip => None,
                Choice::Cancel => return None,
            },
        };
        if let Some(window) = selected {
            used.insert(window.hwnd);
            plan.targets.push(Target {
                entry: e.clone(),
                window: window.clone(),
            });
        } else {
            plan.errors.push(format!("{} 已跳过", e.exe));
        }
    }
    Some(plan)
}

pub trait Desktop {
    fn read(&self, h: isize) -> Option<Window>;
    fn request(&self, w: &Window, bounds: Bounds) -> bool;
    fn activate(&self, w: &Window) -> bool;
}

pub struct Pending {
    plan: Plan,
    started: Instant,
    retried: bool,
    front: Option<Window>,
    pub done: usize,
}

impl Pending {
    pub fn start(mut plan: Plan, desktop: &impl Desktop, areas: &[Bounds]) -> Self {
        let started = Instant::now();
        plan.targets.retain_mut(|t| {
            let Some(current) = desktop.read(t.window.hwnd).filter(|w| w.same(&t.window)) else {
                plan.errors.push(format!("{} 窗口身份已变化", t.entry.exe));
                return false;
            };
            let Some(target) = t.entry.target(areas) else {
                plan.errors
                    .push(format!("{} 位置超出可用屏幕", t.entry.exe));
                return false;
            };
            t.entry.bounds = target;
            if !t.entry.request(desktop, &current) {
                plan.errors.push(format!("{} 未接受移动", t.entry.exe));
                return false;
            }
            true
        });
        Self {
            plan,
            started,
            retried: false,
            front: None,
            done: 0,
        }
    }
    // Called by the UI timer. Slow objects cannot impose N separate timeouts.
    pub fn poll(&mut self, desktop: &impl Desktop, cache: &mut Session) -> bool {
        let elapsed = self.started.elapsed();
        let retry = !self.retried && elapsed >= Duration::from_millis(120);
        self.retried |= retry;
        self.plan.targets.retain(|t| {
            let Some(current) = desktop.read(t.window.hwnd).filter(|w| w.same(&t.window)) else {
                self.plan
                    .errors
                    .push(format!("{} 已关闭或发生变化", t.entry.exe));
                return false;
            };
            if t.entry.reached(&current) {
                self.done += 1;
                if t.entry.id == self.plan.front {
                    self.front = Some(current.clone());
                }
                cache
                    .entry(self.plan.scheme.clone())
                    .or_default()
                    .insert(t.entry.id.clone(), current);
                false
            } else if elapsed >= Duration::from_millis(700) {
                let b = t.entry.actual(&current);
                let target = t.entry.bounds;
                self.plan.errors.push(format!(
                    "{} 未到位，目标 {} × {} ({}, {})，实际 {} × {} ({}, {})",
                    t.entry.exe, target.w, target.h, target.x, target.y, b.w, b.h, b.x, b.y
                ));
                false
            } else {
                if retry {
                    t.entry.request(desktop, &current);
                }
                true
            }
        });
        if !self.plan.targets.is_empty() {
            return false;
        }
        if let Some(w) = self.front.take() {
            if !desktop.read(w.hwnd).is_some_and(|other| w.same(&other)) || !desktop.activate(&w) {
                self.plan.errors.push("指定窗口未能前置".into());
            }
        }
        true
    }
    pub fn errors(&self) -> &[String] {
        &self.plan.errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    const AREA: Bounds = Bounds {
        x: -1600,
        y: 0,
        w: 1600,
        h: 1000,
    };
    const BOX: Bounds = Bounds {
        x: -1200,
        y: 12,
        w: 420,
        h: 320,
    };

    #[test]
    fn visible_edges_and_invisible_frame_on_negative_monitor() {
        let area = Bounds {
            x: -1920,
            y: 16,
            w: 1850,
            h: 1040,
        };
        let mut e = window(1).entry("id".into());
        e.bounds = Bounds {
            x: -1521,
            y: 21,
            w: 700,
            h: 800,
        };
        e.placement.edges = SNAP_RIGHT | SNAP_TOP | SNAP_BOTTOM;
        let b = e.target(&[area]).unwrap();
        assert_eq!(
            b,
            Bounds {
                x: -770,
                y: 16,
                w: 700,
                h: 1040
            }
        );
        e.bounds.w = 600;
        assert_eq!(e.target(&[area]).unwrap().x, -670);
        e.placement.edges = 15;
        assert_eq!(e.target(&[area]), Some(area));
        assert!(e.target(&[Bounds { x: 0, ..area }]).is_none());
        let visible = Bounds {
            x: 100,
            y: 100,
            w: 600,
            h: 300,
        };
        let raw = Bounds {
            x: 92,
            y: 100,
            w: 616,
            h: 308,
        };
        assert_eq!(
            b.outer(raw, visible),
            Some(Bounds {
                x: -778,
                y: 16,
                w: 716,
                h: 1048
            })
        );
        let mut w = window(1);
        e.bounds = b;
        w.visible = b;
        assert!(e.reached(&w));
        w.visible.x += 2;
        assert!(!e.reached(&w));
        w.bounds = w.visible;
        e.placement = Placement::default();
        assert!(e.reached(&w));
        assert!(!Bounds { x: i32::MAX, ..b }.valid());
    }

    fn window(h: isize) -> Window {
        Window {
            hwnd: h,
            pid: 7,
            path: r"C:\app.exe".into(),
            class: "Main".into(),
            title: "重复标题".into(),
            bounds: BOX,
            visible: BOX,
            normal: true,
        }
    }
    fn scheme() -> Scheme {
        Scheme {
            id: "p".into(),
            entries: vec![window(1).entry("a".into()), window(2).entry("b".into())],
            front: "b".into(),
            ..Default::default()
        }
    }
    #[derive(Default)]
    struct Fake {
        open: RefCell<Vec<Window>>,
        requests: Cell<usize>,
        front: Cell<isize>,
        ignore: bool,
    }
    impl Desktop for Fake {
        fn read(&self, h: isize) -> Option<Window> {
            self.open.borrow().iter().find(|w| w.hwnd == h).cloned()
        }
        fn request(&self, w: &Window, b: Bounds) -> bool {
            self.requests.set(self.requests.get() + 1);
            if !self.ignore {
                if let Some(item) = self.open.borrow_mut().iter_mut().find(|x| x.hwnd == w.hwnd) {
                    item.bounds = b;
                    item.visible = b;
                    item.normal = true;
                }
            }
            true
        }
        fn activate(&self, w: &Window) -> bool {
            self.front.set(w.hwnd);
            true
        }
    }
    #[test]
    fn confirm_before_move_repeat_and_cancel() {
        let p = scheme();
        let mut cache = Session::new();
        let fake = Fake {
            open: RefCell::new(vec![window(1), window(2)]),
            ..Default::default()
        };
        let mut picks = vec![];
        let plan = resolve(&p, &fake.open.borrow(), &cache, |_, ws| {
            picks.push(ws.len());
            Choice::Pick(0)
        })
        .unwrap();
        assert_eq!(picks, [2, 1]);
        assert!(
            resolve(&p, &fake.open.borrow(), &cache, |e, _| if e.id == "a" {
                Choice::Pick(0)
            } else {
                Choice::Cancel
            })
            .is_none()
        );
        assert_eq!(fake.requests.get(), 0);
        let mut pending = Pending::start(plan, &fake, &[AREA]);
        assert!(pending.poll(&fake, &mut cache));
        assert_eq!(pending.done, 2);
        assert_eq!(fake.front.get(), 2);
        assert_eq!(fake.requests.get(), 2);
        assert!(resolve(&p, &fake.open.borrow(), &cache, |_, _| panic!()).is_some());
        fake.open.borrow_mut()[1].pid = 15;
        assert!(resolve(&p, &fake.open.borrow(), &cache, |_, _| Choice::Cancel).is_none());
    }
    #[test]
    fn stale_handles_offscreen_and_timeout() {
        let p = scheme();
        let open = vec![window(1), window(2)];
        let mut cache = Session::new();
        let plan = resolve(&p, &open, &cache, |_, _| Choice::Pick(0)).unwrap();
        let fake = Fake {
            open: RefCell::new(vec![
                Window {
                    pid: 19,
                    ..window(1)
                },
                Window {
                    bounds: AREA,
                    visible: AREA,
                    ..window(2)
                },
            ]),
            ignore: true,
            ..Default::default()
        };
        let mut pending = Pending::start(plan, &fake, &[AREA]);
        assert_eq!(fake.requests.get(), 1);
        assert!(!pending.poll(&fake, &mut cache));
        pending.started -= Duration::from_millis(850);
        assert!(pending.poll(&fake, &mut cache));
        assert_eq!(pending.errors().len(), 2);
        assert_eq!(pending.done, 0);
        assert!(Bounds { y: -12, ..BOX }.visible(&[AREA]));
        assert!(!Bounds { y: -13, ..BOX }.visible(&[AREA]));
        assert!(!Bounds { x: -79, ..BOX }.visible(&[AREA]));
        assert!(Bounds { x: -80, ..BOX }.visible(&[AREA]));
        let plan = resolve(&p, &open, &cache, |_, _| Choice::Skip).unwrap();
        assert_eq!(plan.errors.len(), 2);
    }
}
