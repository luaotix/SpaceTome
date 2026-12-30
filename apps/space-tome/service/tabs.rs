//! Only search browser chrome when our verified loopback service has a live
//! page. Never inspect document contents, type into the address bar or reload.
use super::*;
use space_platform::com::{
    automation::{Client, Element, Walker},
    Apartment, Com,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) enum Handoff {
    Activated,
    Background,
    Cancelled,
    Missing,
    Reconnect,
}

pub(super) fn activate(
    web: &session::Web<'_>,
    section: &str,
    since: Option<Instant>,
    stop: &Closing,
    until: Instant,
    visit: Visit,
) -> Result<Handoff> {
    // A probe neither opens a browser nor delivers navigation. Only this
    // part may reconnect if the listener disappears mid-request.
    let tab = loop {
        ensure!(!*stop.borrow(), "本体正在退出");
        let request = if since.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
            "POST /api/tab/find?opening=1"
        } else {
            "POST /api/tab/find"
        };
        let timeout = until.saturating_duration_since(Instant::now());
        match web.query_for::<Option<String>>(request, 1024, timeout) {
            Err(_) => return Ok(Handoff::Reconnect),
            Ok(Some(tab)) => break tab,
            Ok(None) => {
                // Another opening probe may itself take a second. Do not turn
                // a successful empty lookup into a timeout at the deadline.
                if !since.is_some_and(|at| at.elapsed() < Duration::from_millis(2200))
                    || until.saturating_duration_since(Instant::now()) < Duration::from_millis(1200)
                {
                    return Ok(Handoff::Missing);
                }
                thread::sleep(Duration::from_millis(90));
            }
        }
    };
    ensure!(
        tab.len() == 12 && tab.bytes().all(|b| b.is_ascii_hexdigit()),
        "无效标签标识"
    );
    let window = locate(format!(" · {tab}"), stop, visit);
    ensure!(!*stop.borrow(), "本体正在退出");
    let state = if !visit.allowed(window) {
        Handoff::Cancelled
    } else if let Some(hwnd) = window {
        use space_platform::activation::{self, Outcome};
        let outcome = activation::external(hwnd, || visit.allowed(Some(hwnd)));
        // A cross-thread activation can wait for an unresponsive browser.
        // Do not navigate after a later click during that wait.
        if !visit.allowed(Some(hwnd)) || outcome == Outcome::Superseded {
            Handoff::Cancelled
        } else if outcome == Outcome::Foreground {
            Handoff::Activated
        } else {
            Handoff::Background
        }
    } else {
        Handoff::Missing
    };
    finish(web, &tab, section, state)
}

pub(super) fn finish(
    web: &session::Web<'_>,
    tab: &str,
    section: &str,
    state: Handoff,
) -> Result<Handoff> {
    let found = matches!(state, Handoff::Activated | Handoff::Background);
    let section = if found { section } else { "" };
    let request = format!("POST /api/tab/finish?tab={tab}&section={section}");
    let delivered = web.query::<bool>(&request, 1024);
    // A located tab may remain in the background. Neither that fact nor
    // a lost navigation receipt is evidence that a second tab is needed.
    if found && !section.is_empty() {
        ensure!(delivered?, "迹录标签未确认跳转");
    }
    Ok(state)
}

fn browsers() -> Vec<HWND> {
    let class = crate::native::wide("Chrome_WidgetWin_1");
    let mut windows = Vec::new();
    let mut hwnd = 0;
    unsafe {
        while windows.len() < 64 {
            hwnd = FindWindowExW(0, hwnd, class.as_ptr(), std::ptr::null());
            if hwnd == 0 {
                break;
            }
            if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
                continue;
            }
            if crate::native::image(hwnd).is_some_and(|path| {
                path.file_name().is_some_and(|name| {
                    name.eq_ignore_ascii_case("chrome.exe")
                        || name.eq_ignore_ascii_case("msedge.exe")
                })
            }) {
                windows.push(hwnd);
            }
        }
    }
    windows
}

fn current(hwnd: HWND, marker: &str) -> bool {
    let mut buf = [0; 512];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    n > 0 && String::from_utf16_lossy(&buf[..n as usize]).contains(marker)
}

fn locate(marker: String, stop: &Closing, visit: Visit) -> Option<HWND> {
    let windows = browsers();
    if windows.is_empty() || !visit.allowed(None) {
        return None;
    }
    // A caption can identify the active tab, but named browser windows can
    // have a fixed caption even when the selected tab changes.
    for _ in 0..6 {
        if *stop.borrow() || !visit.allowed(None) {
            return None;
        }
        if let Some(&hwnd) = windows.iter().find(|&&h| current(h, &marker)) {
            return Some(hwnd);
        }
        thread::sleep(Duration::from_millis(12));
    }
    // UIA calls depend on another process. Keep them off the supervisor and
    // only allow selection before the request deadline.
    let (tx, rx) = mpsc::sync_channel(1);
    let deadline = Instant::now() + Duration::from_millis(1800);
    let closing = stop.clone();
    let _ = thread::Builder::new()
        .name("jilu-tab".into())
        .spawn(move || {
            let Ok(_apartment) = Apartment::multithreaded() else {
                return;
            };
            let Ok(client) = Com::<Client>::new() else {
                return;
            };
            let Ok(walker) = client.walker() else { return };
            while Instant::now() < deadline && !*closing.borrow() && visit.allowed(None) {
                for &hwnd in &windows {
                    let Ok(root) = client.element_from_handle(hwnd) else {
                        continue;
                    };
                    if current(hwnd, &marker)
                        || find_tab(&walker, &root, &marker, 0, deadline, &closing, visit)
                    {
                        let _ = tx.send(hwnd);
                        return;
                    }
                }
                thread::sleep(Duration::from_millis(80));
            }
        });
    // The UIA worker verified the selection on the marked tab itself.
    // Requiring the window caption to match here would open a second tab.
    rx.recv_timeout(Duration::from_secs(2))
        .ok()
        .filter(|_| !*stop.borrow())
}

fn find_tab(
    walker: &Com<Walker>,
    root: &Com<Element>,
    marker: &str,
    depth: u8,
    deadline: Instant,
    closing: &Closing,
    visit: Visit,
) -> bool {
    use windows_sys::Win32::UI::Accessibility::{
        UIA_DocumentControlTypeId as DOCUMENT, UIA_TabItemControlTypeId as TAB,
    };
    if depth >= 20 || Instant::now() >= deadline {
        return false;
    }
    let mut next = walker.first(root);
    while let Ok(Some(item)) = next {
        if Instant::now() >= deadline || *closing.borrow() {
            return false;
        }
        match item.kind().ok().map(|v| v as u32) {
            None | Some(DOCUMENT) => (),
            Some(TAB) => {
                if item.name().is_ok_and(|s| s.contains(marker))
                    && Instant::now() < deadline
                    && !*closing.borrow()
                    && visit.allowed(None)
                    && item.ensure_selected().is_ok()
                {
                    return true;
                }
            }
            _ if find_tab(walker, &item, marker, depth + 1, deadline, closing, visit) => {
                return true
            }
            _ => (),
        }
        next = walker.next(&item);
    }
    false
}
