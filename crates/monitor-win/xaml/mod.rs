//! Session-local right taskbar spacing. The only public request is a pixel
//! height. Diagnostics discovery and module verification run off the UI thread.
mod contract;
use contract::*;
use space_platform::window::{Window, WindowClass};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::Read,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
    },
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::*,
        System::{LibraryLoader::*, SystemInformation::*},
        UI::WindowsAndMessaging::*,
    },
};
pub const MAX_GAP: i32 = MAX;
// A plain Cargo build without a prepared DLL keeps the ordinary taskbar display.
pub const LAYOUT_ID: Option<&str> = option_env!("SPACE_LAYOUT_ID");
pub const ENABLED: bool = LAYOUT_ID.is_some() && option_env!("SPACE_LAYOUT_REV").is_some();
const PROBE_LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Temporary,
    Incompatible,
    Component,
    Unsupported,
    MissingHost,
}

type Host = (u32, HWND, HWND);

unsafe fn bridge(bar: HWND) -> HWND {
    for class in [
        windows_sys::w!("Windows.UI.Composition.DesktopWindowContentBridge"),
        windows_sys::w!("Windows.UI.Input.InputSite.WindowClass"),
        windows_sys::w!("XamlExplorerHostIslandWindow"),
    ] {
        let child = FindWindowExW(bar, 0, class, null());
        if child != 0 {
            return child;
        }
    }
    0
}

// Negative cache scoped to this Explorer, bar and XAML host. Allow one
// cold-start retry before treating repeated complete misses as unsupported.
#[derive(Default)]
struct Misses {
    host: Option<Host>,
    count: u8,
}
impl Misses {
    fn skip(&mut self, host: Host) -> bool {
        if self.host != Some(host) {
            self.host = Some(host);
            self.count = 0;
        }
        self.count >= 2
    }
    fn record(&mut self, result: Result<(), Fault>) {
        match result {
            Err(Fault::Unsupported) => self.count = self.count.saturating_add(1),
            Ok(()) => self.count = 0,
            _ => {}
        }
    }
}
// SetSite starts an asynchronous subscription. A successful HRESULT only
// identifies a possible site. If no taskbar link appeared before timeout,
// continue at the next endpoint on the next attempt, including wraparound.
#[derive(Default)]
struct Cursor {
    owner: (u32, HWND, u32),
    next: usize,
}
impl Cursor {
    fn probe(
        &mut self,
        owner: (u32, HWND, u32),
        mut attempt: impl FnMut(usize) -> Option<i32>,
    ) -> Result<(), Fault> {
        if self.owner != owner {
            self.owner = owner;
            self.next = 0;
        }
        for step in 0..PROBE_LIMIT {
            let i = 1 + (self.next + step) % PROBE_LIMIT;
            match attempt(i).ok_or(Fault::Temporary)? {
                hr if hr >= 0 => {
                    self.next = i % PROBE_LIMIT;
                    return Ok(());
                }
                hr if hr == 0x80070490u32 as i32 => continue,
                _ => return Err(Fault::Temporary),
            }
        }
        Err(Fault::Unsupported)
    }
}

unsafe fn pid(h: HWND) -> u32 {
    let mut id = 0;
    GetWindowThreadProcessId(h, &mut id);
    id
}
pub(crate) unsafe fn shell(bar: HWND) -> Option<u32> {
    let id = pid(bar);
    if bar == 0
        || id == 0
        || pid(GetShellWindow()) != id
        || FindWindowW(w(b"Shell_TrayWnd\0").as_ptr(), null()) != bar
    {
        return None;
    }
    let mut name = [0; 512];
    let size = GetSystemWindowsDirectoryW(name.as_mut_ptr(), name.len() as u32) as usize;
    if size == 0 || size >= name.len() {
        return None;
    }
    let expected =
        std::path::PathBuf::from(OsString::from_wide(&name[..size])).join("explorer.exe");
    let process = space_platform::process::Process::running_at(
        id,
        &expected.to_string_lossy().to_lowercase(),
    )?;
    process.running().then_some(id)
}

// Delivery places the SHA-256 named component beside SpaceMonitor. This
// read-only path never creates, replaces or removes a program file.
fn component(digest: &str) -> Option<(Vec<u16>, File)> {
    use sha2::{Digest, Sha256};
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?;
    space_platform::checked_dir(folder).ok()?;
    let path = folder.join(format!("SpaceMonitor.Layout-{digest}.dll"));
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .ok()?;
    space_platform::check_file(&path).ok()?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 16384];
    loop {
        let n = file.read(&mut buffer).ok()?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    if format!("{:x}", hash.finalize()) != digest {
        return None;
    }
    Some((path.as_os_str().encode_wide().chain([0]).collect(), file))
}

pub(crate) unsafe fn connect(
    bar: HWND,
    id: u32,
    link_class: &[u16],
    revision_key: &[u16],
    mut cancelled: impl FnMut(Duration) -> bool,
) -> Result<HWND, Fault> {
    // The two clients share a diagnostics service. Serialize discovery
    // through link publication and always recheck after acquiring the gate.
    static ATTACH: std::sync::Mutex<Cursor> = std::sync::Mutex::new(Cursor {
        owner: (0, 0, 0),
        next: 0,
    });
    let until = Instant::now() + Duration::from_secs(8);
    let mut cursor = loop {
        if let Ok(g) = ATTACH.try_lock() {
            break g;
        }
        if Instant::now() >= until || cancelled(Duration::from_millis(50)) {
            return Err(Fault::Temporary);
        }
    };
    let thread = GetWindowThreadProcessId(bar, std::ptr::null_mut());
    if thread == 0 || shell(bar) != Some(id) || cancelled(Duration::ZERO) {
        return Err(Fault::Temporary);
    }
    let existing = find_link(bar, link_class);
    if existing != 0 {
        return Ok(existing);
    }
    let (file, _verified) =
        component(LAYOUT_ID.ok_or(Fault::Component)?).ok_or(Fault::Component)?;
    let lib = LoadLibraryExW(
        w(b"Windows.UI.Xaml.dll\0").as_ptr(),
        0,
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    );
    if lib == 0 {
        return Err(Fault::Temporary);
    }
    type Initialize =
        unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, GUID, *const u16) -> i32;
    let result = (|| {
        let init: Initialize = std::mem::transmute(
            GetProcAddress(lib, b"InitializeXamlDiagnosticsEx\0".as_ptr())
                .ok_or(Fault::Temporary)?,
        );
        cursor.probe((id, bar, thread), |i| {
            if pid(bar) != id || pid(GetShellWindow()) != id || cancelled(Duration::ZERO) {
                return None;
            }
            let endpoint = super::wide(&format!("VisualDiagConnection{i}"));
            Some(init(
                endpoint.as_ptr(),
                id,
                [0u16].as_ptr(),
                file.as_ptr(),
                GUID::from_u128(CLSID),
                null(),
            ))
        })
    })();
    FreeLibrary(lib);
    result?;
    // Wait out the component's single-flight subscription before trying
    // another site. Never treat an unrelated thread's window as success.
    for _ in 0..70 {
        if pid(bar) != id || pid(GetShellWindow()) != id {
            break;
        }
        let link = find_link(bar, link_class);
        if link != 0 && pid(link) == id && GetPropW(link, revision_key.as_ptr()) != 0 {
            return Ok(link);
        }
        if cancelled(Duration::from_millis(100)) {
            break;
        }
    }
    Err(Fault::Temporary)
}

fn matches_revision(rev: isize) -> bool {
    rev != 0 && rev == revision()
}

// A replacement taskbar can live on a different UI thread in the same
// Explorer. Never send a new margin to a previous thread's message window.
pub(crate) unsafe fn find_link(bar: HWND, class: &[u16]) -> HWND {
    let owner = GetWindowThreadProcessId(bar, std::ptr::null_mut());
    if owner == 0 {
        return 0;
    }
    let mut link = 0;
    for _ in 0..256 {
        link = FindWindowExW(HWND_MESSAGE, link, class.as_ptr(), null());
        if link == 0 || GetWindowThreadProcessId(link, std::ptr::null_mut()) == owner {
            return link;
        }
    }
    0
}

// The shell can retain a previous release across a program-only update.
// Discover older message classes without binding to them or attaching twice.
fn previous_layout_class(class: &str) -> bool {
    if class == "SpaceMonitor.Layout1" {
        return true;
    }
    // A loaded pre-module component survives a host update. Its message window
    // used a three-part product.module.protocol name. The current window has two.
    let mut fields = class.split('.');
    let (Some(product), Some(module), Some(protocol), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    product
        .strip_prefix("Space")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphabetic()))
        && !module.is_empty()
        && module.bytes().all(|b| b.is_ascii_alphanumeric())
        && matches!(protocol, "Layout1" | "Layout2")
}

unsafe fn has_previous_layout(id: u32) -> Result<bool, Fault> {
    let mut hwnd = 0;
    let mut class = [0; 256];
    for _ in 0..4096 {
        hwnd = FindWindowExW(HWND_MESSAGE, hwnd, null(), null());
        if hwnd == 0 {
            return Ok(false);
        }
        if pid(hwnd) == id {
            let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if n > 0 && previous_layout_class(&String::from_utf16_lossy(&class[..n as usize])) {
                return Ok(true);
            }
        }
    }
    Err(Fault::Temporary)
}

#[test]
fn refuse_only_prior_layout_protocols() {
    assert!(previous_layout_class("SpaceTome.Test.Layout2"));
    assert!(previous_layout_class("SpaceExample.Test.Layout1"));
    assert!(!previous_layout_class("SpaceExample.Test.Layout3"));
    assert!(!previous_layout_class("SpaceExample..Layout2"));
    assert!(!previous_layout_class("SpaceExample.Test.Nested.Layout1"));
    assert!(!previous_layout_class("Another.Test.Layout2"));
    assert!(previous_layout_class("SpaceMonitor.Layout1"));
    assert!(!previous_layout_class("Another.Layout2"));
    assert!(!previous_layout_class("SpaceMonitor.Layout2"));
}

pub struct Connection {
    link: HWND,
    pid: u32,
    bar: HWND,
}
impl Connection {
    pub fn open(bar: HWND) -> Result<Self, Fault> {
        use std::sync::Mutex;
        static MISSES: Mutex<Misses> = Mutex::new(Misses {
            host: None,
            count: 0,
        });
        if !ENABLED || space_platform::noninteractive_station() {
            return Err(Fault::Unsupported);
        }
        let _apt = space_platform::com::Apartment::multithreaded().map_err(|_| Fault::Temporary)?;
        // A detached worker for a stale layout must not race a second attach.
        let mut misses = MISSES.try_lock().map_err(|_| Fault::Temporary)?;
        unsafe {
            let id = shell(bar).ok_or(Fault::Temporary)?;
            let mut link = find_link(bar, LINK);
            if link == 0 {
                if has_previous_layout(id)? {
                    return Err(Fault::Incompatible);
                }
                let host = bridge(bar);
                let skip = misses.skip((id, bar, host));
                if host == 0 || pid(host) != id {
                    return Err(Fault::MissingHost);
                }
                if skip {
                    return Err(Fault::Unsupported);
                }
                let result = connect(bar, id, LINK, REVISION, |wait| {
                    if !wait.is_zero() {
                        std::thread::sleep(wait);
                    }
                    false
                });
                misses.record(result.map(|_| ()));
                link = result?;
            }
            if link == 0 || pid(link) != id || shell(bar) != Some(id) {
                return Err(Fault::Temporary);
            }
            if !matches_revision(GetPropW(link, REVISION.as_ptr())) {
                return Err(Fault::Incompatible);
            }
            Ok(Self { link, pid: id, bar })
        }
    }
    unsafe fn live(&self) -> bool {
        pid(self.bar) == self.pid
            && pid(self.link) == self.pid
            && GetWindowThreadProcessId(self.bar, std::ptr::null_mut())
                == GetWindowThreadProcessId(self.link, std::ptr::null_mut())
            && pid(GetShellWindow()) == self.pid
            && matches_revision(GetPropW(self.link, REVISION.as_ptr()))
    }
    pub fn begin(self) -> Option<Margin> {
        unsafe {
            if !self.live() || FindWindowExW(HWND_MESSAGE, 0, CONTROL.as_ptr(), null()) != 0 {
                return None;
            }
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.hInstance = GetModuleHandleW(null());
            wc.lpszClassName = CONTROL.as_ptr();
            wc.lpfnWndProc = Some(DefWindowProcW);
            let class = WindowClass::register(&wc).ok()?;
            let control = Window::from_raw(CreateWindowExW(
                0,
                CONTROL.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                0,
                wc.hInstance,
                null(),
            ));
            if control.raw() == 0
                || FindWindowExW(HWND_MESSAGE, 0, CONTROL.as_ptr(), null()) != control.raw()
            {
                return None;
            }
            Some(Margin {
                connection: self,
                control,
                _class: class,
                request: 0,
                since: Instant::now(),
                searching: None,
            })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaseFailure {
    Unconfirmed,
    MissingGrid,
    MarginChanged,
    MarginRefused,
}

fn failed_reply(age: u32, reply: isize) -> LeaseFailure {
    match reply {
        MARGIN_CHANGED if age < LEASE => LeaseFailure::MarginChanged,
        MARGIN_REFUSED if age < LEASE => LeaseFailure::MarginRefused,
        _ => LeaseFailure::Unconfirmed,
    }
}

pub struct Margin {
    connection: Connection,
    control: Window,
    _class: WindowClass,
    request: i32,
    since: Instant,
    searching: Option<Instant>,
}
impl Margin {
    pub fn set(&mut self, px: i32) -> bool {
        unsafe {
            let c = &self.connection;
            if !(1..=MAX).contains(&px) || !c.live() {
                return false;
            }
            self.request = px;
            self.since = Instant::now();
            self.searching = None;
            SetPropW(self.control.raw(), BEAT.as_ptr(), GetTickCount() as isize) != 0
                && SetPropW(self.control.raw(), GAP.as_ptr(), px as isize) != 0
                && PostMessageW(c.link, START, 0, 0) != 0
        }
    }
    /// Zero while waiting. Classify a failure only after the existing timeout.
    pub fn poll(&mut self, bar: HWND) -> Result<i32, LeaseFailure> {
        unsafe {
            let c = &self.connection;
            if c.bar != bar || !c.live() {
                return Err(LeaseFailure::Unconfirmed);
            }
            let now = GetTickCount();
            if SetPropW(self.control.raw(), BEAT.as_ptr(), now as isize) == 0 {
                return Err(LeaseFailure::Unconfirmed);
            }
            let age = now.wrapping_sub(GetPropW(c.link, PING.as_ptr()) as u32);
            let got = GetPropW(c.link, APPLIED.as_ptr()) as i32;
            if age < LEASE && got == self.request {
                self.searching = None;
                Ok(got)
            } else if age < LEASE && got == LOOKING as i32 {
                (self.searching.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(7))
                    .then_some(0)
                    .ok_or(LeaseFailure::MissingGrid)
            } else if self.since.elapsed() < Duration::from_millis(1600) {
                Ok(0)
            } else {
                Err(failed_reply(age, got as isize))
            }
        }
    }
}
impl Drop for Margin {
    fn drop(&mut self) {
        unsafe {
            RemovePropW(self.control.raw(), GAP.as_ptr());
            RemovePropW(self.control.raw(), BEAT.as_ptr());
            if self.connection.live() {
                PostMessageW(self.connection.link, START, 0, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostics_only_trust_current_negative_replies() {
        assert_eq!(failed_reply(1, MARGIN_CHANGED), LeaseFailure::MarginChanged);
        assert_eq!(failed_reply(1, MARGIN_REFUSED), LeaseFailure::MarginRefused);
        assert_eq!(
            failed_reply(LEASE, MARGIN_CHANGED),
            LeaseFailure::Unconfirmed
        );
        assert_eq!(failed_reply(0, -1), LeaseFailure::Unconfirmed);
    }
    #[test]
    fn probe_limits_and_host_identity() {
        let mut misses = Misses::default();
        let mut calls = 0;
        let mut cursor = Cursor::default();
        let mut round = |host| {
            if !misses.skip(host) {
                misses.record(cursor.probe((23, 12, 1), |_| {
                    calls += 1;
                    Some(0x80070490u32 as i32)
                }));
            }
            calls
        };
        let host = (23, 12, 15);
        assert_eq!(round(host), PROBE_LIMIT);
        assert_eq!(round(host), 2 * PROBE_LIMIT);
        assert_eq!(round(host), 2 * PROBE_LIMIT);
        assert_eq!(round((23, 12, 18)), 3 * PROBE_LIMIT);
        assert_eq!(round((24, 12, 18)), 4 * PROBE_LIMIT);
        assert_eq!(cursor.probe((23, 12, 1), |_| None), Err(Fault::Temporary));
        assert_eq!(
            cursor.probe((23, 12, 1), |n| Some(if n == 2 {
                0
            } else {
                0x80070490u32 as i32
            })),
            Ok(())
        );
        // Endpoint 2 accepted the connection but did not publish a link.
        let mut next = 0;
        cursor
            .probe((23, 12, 1), |n| {
                next = n;
                Some(0)
            })
            .unwrap();
        assert_eq!(next, 3);
        cursor
            .probe((23, 12, 2), |n| {
                next = n;
                Some(0)
            })
            .unwrap();
        assert_eq!(next, 1);
        cursor.next = PROBE_LIMIT - 1;
        cursor
            .probe((23, 12, 2), |n| {
                next = n;
                Some(if n == 1 { 0 } else { 0x80070490u32 as i32 })
            })
            .unwrap();
        assert_eq!(next, 1);
        assert_eq!(matches_revision(revision()), ENABLED);
        assert!(!matches_revision(0));
        assert!(!matches_revision(revision() ^ 1));
    }
}
