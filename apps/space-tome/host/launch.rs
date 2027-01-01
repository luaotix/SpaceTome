//! One login or explicit launch. The worker sleeps on WinEvents while a
//! minimized window awaits its first restore. It never owns a tray or focus.
use crate::native::{class, image, wide};
use space_core::grouped;
use space_layout_core::{
    model::{identity, Bounds, Desktop, Entry, Scheme, Show, Window},
    native::{screens, Scope},
    store::Store,
};
use space_protocol::window::*;
use space_storage::{config, install::Module};
use std::{
    cell::RefCell,
    collections::HashMap,
    io,
    mem::zeroed,
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{RemoteDesktop::*, Threading::GetCurrentThreadId},
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

fn login_id() -> Option<String> {
    unsafe {
        let mut data = std::ptr::null_mut();
        let mut size = 0;
        if WTSQuerySessionInformationW(0, WTS_CURRENT_SESSION, WTSSessionInfo, &mut data, &mut size)
            == 0
        {
            return None;
        }
        let result = if !data.is_null() && size as usize >= std::mem::size_of::<WTSINFOW>() {
            let info = &*data.cast::<WTSINFOW>();
            (info.LogonTime > 0).then(|| format!("{}-{}", info.SessionId, info.LogonTime))
        } else {
            None
        };
        WTSFreeMemory(data.cast());
        result
    }
}
fn first_start(path: &Path, id: &str) -> io::Result<bool> {
    let old = config::read(path)?;
    if old.as_deref() == Some(id.as_bytes()) {
        return Ok(false);
    }
    config::write_checked(path, id.as_bytes(), old.as_deref())?;
    Ok(true)
}

fn editor(h: HWND) -> bool {
    h != 0
        && class(h) == SPACE_LAYOUT
        && unsafe { GetPropW(h, wide(LAYOUT_MODE).as_ptr()) == LayoutMode::Desktop as isize }
        && std::env::current_exe()
            .is_ok_and(|exe| image(h) == Some(Module::SpaceLayout.companion(&exe)))
}
#[derive(Default)]
pub(super) struct Launcher {
    worker: Option<(Arc<AtomicBool>, u32, std::thread::JoinHandle<()>)>,
}
impl Drop for Launcher {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Launcher {
    fn stop(&mut self) {
        if let Some((stop, tid, thread)) = self.worker.take() {
            stop.store(true, Ordering::Release);
            if !thread.is_finished() {
                unsafe {
                    PostThreadMessageW(tid, WM_APP + 227, 0, 0);
                }
            }
        }
    }
    pub fn login(&mut self, root: &Path) -> io::Result<()> {
        if !space_storage::daily_mode() || !space_storage::installed() {
            return Ok(());
        }
        let (_, lib) = Store::open(root, true)?;
        let plan = lib.items.into_iter().find(|s| s.login);
        let Some(id) = login_id() else {
            return if plan.is_some() {
                Err(io::Error::other("无法识别登录会话"))
            } else {
                Ok(())
            };
        };
        // Claim even when disabled: enabling later must not launch on a host restart.
        if first_start(&root.join("Runtime/layout-session"), &id)? {
            if let Some(s) = plan {
                self.start(root, s, true)?;
            }
        }
        Ok(())
    }
    pub fn manual(&mut self, root: &Path, h: HWND, key: usize) -> io::Result<()> {
        if !editor(h)
            || key == 0
            || unsafe { RemovePropW(h, wide(LAYOUT_REQUEST).as_ptr()) } != key as isize
        {
            return Ok(());
        }
        let (_, lib) = Store::open(root, true)?;
        let s = lib
            .items
            .into_iter()
            .find(|s| s.id == lib.last && s.fingerprint() == key && s.launchable())
            .ok_or_else(|| io::Error::other("布局已改变"))?;
        self.start(root, s, false)
    }
    fn start(&mut self, root: &Path, plan: Scheme, login: bool) -> io::Result<()> {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let report = root.join("Runtime/layout-result");
        let (send, recv) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("layout-launch".into())
            .spawn(move || unsafe {
                let mut msg = zeroed();
                PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);
                if send.send(GetCurrentThreadId()).is_ok() {
                    run(plan, login, &report, &cancel);
                }
            })?;
        let tid = recv
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_| io::Error::other("布局线程未就绪"))?;
        self.worker = Some((stop, tid, thread));
        Ok(())
    }
}

#[derive(Default)]
struct Signals {
    cancel: bool,
    restore: bool,
}
thread_local! {static WATCHED: RefCell<HashMap<HWND,Signals>>=RefCell::new(HashMap::new());}
unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    kind: u32,
    h: HWND,
    obj: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if h == 0 || obj != OBJID_WINDOW || child != 0 {
        return;
    }
    WATCHED.with(|map| {
        if let Some(s) = map.borrow_mut().get_mut(&h) {
            match kind {
                EVENT_SYSTEM_MOVESIZESTART | EVENT_OBJECT_DESTROY => s.cancel = true,
                EVENT_SYSTEM_MINIMIZEEND | EVENT_OBJECT_SHOW => s.restore = true,
                _ => {}
            }
        }
    });
}
fn canceled(h: HWND) -> bool {
    WATCHED.with(|m| m.borrow().get(&h).is_none_or(|s| s.cancel))
}
fn hooks() -> Option<Vec<space_platform::hooks::EventHook>> {
    [
        EVENT_SYSTEM_MOVESIZESTART,
        EVENT_OBJECT_DESTROY,
        EVENT_SYSTEM_MINIMIZEEND,
        EVENT_OBJECT_SHOW,
    ]
    .into_iter()
    .map(|event_id| unsafe {
        let h = SetWinEventHook(
            event_id,
            event_id,
            0,
            Some(event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        (h != 0).then(|| space_platform::hooks::EventHook::from_raw(h))
    })
    .collect()
}

fn spawn(e: &Entry) -> io::Result<()> {
    let path = Path::new(&e.path);
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        || !path
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case(&e.exe))
        || !path.is_file()
    {
        return Err(io::Error::other("无效程序"));
    }
    // Use the recorded executable directly. Never send arguments to a shell.
    let mut cmd = Command::new(path);
    cmd.current_dir(path.parent().unwrap());
    if !e.launch.args.is_empty() {
        cmd.raw_arg(&e.launch.args);
    }
    cmd.spawn().map(|_| ())
}

const CHECKS: [u64; 6] = [0, 500, 2000, 5000, 10000, 10500];
enum Phase {
    Find {
        sent: bool,
    },
    Place {
        since: Instant,
        step: usize,
        restored: bool,
    },
    Minimize {
        since: Instant,
    },
    Sleeping,
    Done,
}
struct Job {
    entry: Entry,
    window: Option<Window>,
    phase: Phase,
    status: String,
}
impl Job {
    fn finish(&mut self, status: &str) {
        if let Some(w) = &self.window {
            WATCHED.with(|m| m.borrow_mut().remove(&w.hwnd));
        }
        self.status = status.into();
        self.phase = Phase::Done;
    }
    fn find(&mut self, windows: &[Window], start: Instant, now: Instant) {
        let Phase::Find { sent } = self.phase else {
            return;
        };
        let e = &self.entry;
        let key = identity(&e.path, &e.class);
        let mut candidates = windows
            .iter()
            .filter(|w| identity(&w.path, &w.class) == key);
        if let Some(w) = candidates.next() {
            if candidates.next().is_some() {
                self.finish("多个候选，已跳过");
                return;
            }
            WATCHED.with(|m| m.borrow_mut().insert(w.hwnd, Signals::default()));
            self.window = Some(w.clone());
            self.status = "等待窗口稳定".into();
            self.phase = Phase::Place {
                since: now + Duration::from_millis(350),
                step: 0,
                restored: false,
            };
        } else if now.duration_since(start) > Duration::from_secs(45) {
            self.finish("等待主窗口超时");
        } else if !sent && now.duration_since(start) >= Duration::from_millis(700) {
            if spawn(e).is_err() {
                self.finish("启动失败，请检查路径");
                return;
            }
            self.phase = Phase::Find { sent: true };
            self.status = "等待主窗口".into();
        }
    }
    fn tick(&mut self, now: Instant, areas: &[Bounds], stop: &AtomicBool) {
        let Some(old) = &self.window else { return };
        let h = old.hwnd;
        if canceled(h) {
            self.finish("已停止跟随");
            return;
        }
        let mut wake = false;
        if matches!(self.phase, Phase::Sleeping) {
            wake = WATCHED.with(|m| {
                m.borrow_mut()
                    .get_mut(&h)
                    .is_some_and(|s| std::mem::take(&mut s.restore))
            });
            if !wake {
                return;
            }
        }
        if let Phase::Place { since, step, .. } = self.phase {
            if now < since + Duration::from_millis(CHECKS[step]) {
                return;
            }
        }
        let Some(w) = Scope::Desktop.read(h).filter(|w| w.same(old)) else {
            if wake {
                return;
            }
            self.finish("窗口关闭或不可用");
            return;
        };
        let valid = || !canceled(h) && !stop.load(Ordering::Acquire);
        if !valid() {
            return;
        }
        let mut target = self.entry.clone();
        let Some(bounds) = target.target(areas) else {
            self.finish("目标不在工作区");
            return;
        };
        target.bounds = bounds;
        if wake {
            if unsafe { IsIconic(h) } != 0 {
                return;
            }
            self.phase = Phase::Place {
                since: now + Duration::from_millis(150),
                step: 0,
                restored: true,
            };
            self.status = "正在核验还原位置".into();
            return;
        }
        if let Phase::Minimize { since } = self.phase {
            if unsafe { IsIconic(h) } != 0 {
                self.phase = Phase::Sleeping;
                self.status = "已最小化 · 待还原核验".into();
            } else if since.elapsed() > Duration::from_secs(2) {
                self.finish("未能最小化")
            }
            return;
        }
        let Phase::Place {
            since,
            step,
            restored,
        } = self.phase
        else {
            return;
        };
        let last = step + 1 == CHECKS.len();
        let mode = if restored {
            Show::Normal
        } else {
            target.launch.show
        };
        let mut ready = target.actual(&w) == bounds && w.normal;
        let mut note = "已精确归位";
        if mode == Show::Minimized {
            // Store a normal placement even if the app started minimized.
            // Correct unknown frame margins on the first actual restore.
            if !ready && w.normal && step < 2 {
                Scope::Desktop.place_if(&target, &w, valid);
            } else {
                if !minimize(&target, &w, valid) {
                    self.finish("未能设置还原位置");
                    return;
                }
                self.phase = Phase::Minimize { since: now };
                self.status = "正在最小化".into();
                return;
            }
        } else if mode == Show::Maximized {
            ready = unsafe { IsZoomed(h) != 0 && IsIconic(h) == 0 };
            note = "已最大化";
            if step > 0 && !ready && w.normal {
                self.finish("窗口状态已改变");
                return;
            }
            if !ready && !last && valid() {
                unsafe {
                    ShowWindowAsync(h, SW_MAXIMIZE);
                }
            }
        } else if !ready && !last {
            if !w.normal {
                if step > 0 {
                    self.finish("窗口状态已改变");
                    return;
                }
                unsafe {
                    ShowWindowAsync(h, SW_SHOWNOACTIVATE);
                }
            } else {
                Scope::Desktop.place_if(&target, &w, valid);
            }
        }
        if last {
            if ready {
                self.finish(note);
            } else if !w.normal || mode == Show::Maximized {
                self.finish("未达到指定状态")
            } else {
                let b = target.actual(&w);
                self.finish(&format!(
                    "实测 {}×{} ({}, {})",
                    grouped(b.w),
                    grouped(b.h),
                    grouped(b.x),
                    grouped(b.y)
                ));
            }
        } else {
            self.phase = Phase::Place {
                since,
                step: step + 1,
                restored,
            };
            self.status = if ready {
                "已到位 · 复核中"
            } else {
                "正在校正"
            }
            .into();
        }
    }
}

fn minimize(target: &Entry, w: &Window, valid: impl Fn() -> bool) -> bool {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let mut p: WINDOWPLACEMENT = zeroed();
        p.length = std::mem::size_of_val(&p) as u32;
        if GetWindowPlacement(w.hwnd, &mut p) == 0 {
            return false;
        }
        let mut b = target.bounds;
        if w.normal && target.placement.precise {
            let Some(raw) = b.outer(w.bounds, w.visible) else {
                return false;
            };
            b = raw;
        }
        let r = windows_sys::Win32::Foundation::RECT {
            left: b.x,
            top: b.y,
            right: b.x + b.w,
            bottom: b.y + b.h,
        };
        let mut m: MONITORINFO = zeroed();
        m.cbSize = std::mem::size_of_val(&m) as u32;
        if GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut m) == 0 {
            return false;
        }
        let dx = m.rcMonitor.left - m.rcWork.left;
        let dy = m.rcMonitor.top - m.rcWork.top;
        p.rcNormalPosition = r;
        OffsetRect(&mut p.rcNormalPosition, dx, dy);
        p.flags = WPF_ASYNCWINDOWPLACEMENT;
        p.showCmd = SW_SHOWMINNOACTIVE as u32;
        valid() && SetWindowPlacement(w.hwnd, &p) != 0
    }
}

fn publish(report: &Path, key: usize, jobs: &[Job], prior: &mut String) {
    use std::fmt::Write;
    let mut text = format!("{key}\n");
    for job in jobs {
        let _ = writeln!(text, "{}", job.status);
    }
    if *prior == text {
        return;
    }
    if config::write(report, text.as_bytes()).is_ok() {
        *prior = text;
        if let Ok(exe) = std::env::current_exe() {
            let h = crate::native::own_window(SPACE_LAYOUT, &Module::SpaceLayout.companion(&exe));
            if editor(h) {
                unsafe {
                    PostMessageW(h, LAYOUT_PROGRESS, key, 0);
                }
            }
        }
    }
}

unsafe fn run(plan: Scheme, login: bool, report: &Path, stop: &AtomicBool) {
    let key = plan.fingerprint();
    let mut jobs: Vec<_> = plan
        .entries
        .into_iter()
        .map(|entry| Job {
            entry,
            phase: Phase::Find { sent: false },
            window: None,
            status: "等待主窗口".into(),
        })
        .collect();
    let mut prior = String::new();
    let Some(_hooks) = hooks() else {
        for j in &mut jobs {
            j.finish("无法监听窗口，已跳过")
        }
        publish(report, key, &jobs, &mut prior);
        return;
    };
    let mut start = Instant::now();
    let mut stable = String::new();
    let mut waiting = login;
    let deadline = start + Duration::from_secs(12);
    let mut msg = zeroed();
    while !stop.load(Ordering::Acquire) {
        while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
            if stop.load(Ordering::Acquire) {
                return;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // An unrelated SHOW or DESTROY can wake the queue. Don't enumerate
        // monitors or read any windows until a tracked handle needs work.
        if jobs
            .iter()
            .all(|j| matches!(j.phase, Phase::Sleeping | Phase::Done))
            && !WATCHED.with(|m| m.borrow().values().any(|s| s.cancel || s.restore))
        {
            MsgWaitForMultipleObjectsEx(
                0,
                std::ptr::null(),
                u32::MAX,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            continue;
        }
        let now = Instant::now();
        let (screen, areas) = screens();
        if waiting {
            if screen != stable {
                stable = screen;
                start = now;
            }
            if now >= deadline
                || (!areas.is_empty() && start.elapsed() >= Duration::from_millis(1600))
            {
                waiting = false;
                start = now;
            }
        }
        if !waiting {
            let windows = jobs
                .iter()
                .any(|j| matches!(j.phase, Phase::Find { .. }))
                .then(|| Scope::Desktop.inventory());
            for job in &mut jobs {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                if let Some(ws) = &windows {
                    job.find(ws, start, now);
                }
                if !matches!(job.phase, Phase::Find { .. } | Phase::Done) {
                    job.tick(now, &areas, stop);
                }
            }
        }
        if stop.load(Ordering::Acquire) {
            return;
        }
        publish(report, key, &jobs, &mut prior);
        if jobs.iter().all(|j| matches!(j.phase, Phase::Done)) {
            return;
        }
        let idle = jobs
            .iter()
            .all(|j| matches!(j.phase, Phase::Sleeping | Phase::Done));
        MsgWaitForMultipleObjectsEx(
            0,
            std::ptr::null(),
            if idle { u32::MAX } else { 150 },
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn once_per_session() {
        let dir = std::env::temp_dir().join(space_layout_core::model::id());
        std::fs::create_dir(&dir).unwrap();
        let p = dir.join("session");
        assert!(first_start(&p, "1").unwrap());
        assert!(!first_start(&p, "1").unwrap());
        assert!(first_start(&p, "2").unwrap());
        std::fs::remove_file(p).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
