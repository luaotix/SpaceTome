//! Recent Windows 11 builds expose per-process network byte counters through
//! ProcessNetworkIoCounters (phnt PROCESSINFOCLASS 114). Probe the ABI at
//! runtime; never substitute disk I/O or request elevated privileges.
//! Includes loopback and traffic forwarded by other processes.
use space_monitor_core::{
    apps::{self, Counts, Observation, Status},
    book::Pair,
};
use std::{
    collections::HashMap,
    mem::{size_of, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ACCESS_DENIED, FILETIME, HANDLE},
    System::{
        LibraryLoader::{GetModuleHandleW, GetProcAddress},
        ProcessStatus::K32EnumProcesses,
        SystemInformation::GetSystemTimeAsFileTime,
        Threading::*,
    },
};

#[derive(Default, Clone, Copy)]
#[repr(C)]
struct Counters {
    received: u64,
    sent: u64,
}
type Query = unsafe extern "system" fn(HANDLE, i32, *mut Counters, u32, *mut u32) -> i32;
fn query(api: Query, h: HANDLE) -> Option<Counters> {
    let mut value = Counters::default();
    let mut len = 0;
    let size = size_of::<Counters>() as u32;
    let status = unsafe { api(h, 114, &mut value, size, &mut len) };
    (status == 0 && len == size).then_some(value)
}
fn probe() -> Option<Query> {
    unsafe {
        let lib = GetModuleHandleW(super::wide("ntdll.dll").as_ptr());
        if lib == 0 {
            return None;
        }
        let symbol = GetProcAddress(lib, c"NtQueryInformationProcess".as_ptr().cast())?;
        let api = std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(symbol);
        query(api, GetCurrentProcess())?;
        Some(api)
    }
}
fn ticks(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}
fn now() -> u64 {
    unsafe {
        let mut f = zeroed();
        GetSystemTimeAsFileTime(&mut f);
        ticks(f)
    }
}
fn times(handle: HANDLE) -> Option<(u64, bool)> {
    unsafe {
        let (mut birth, mut end, mut kernel, mut user) = (zeroed(), zeroed(), zeroed(), zeroed());
        (GetProcessTimes(handle, &mut birth, &mut end, &mut kernel, &mut user) != 0)
            .then(|| (ticks(birth), ticks(end) != 0))
    }
}
fn unique(mut list: Vec<u32>) -> Vec<u32> {
    list.sort_unstable();
    list.dedup();
    list
}
// Milliseconds come from Meter's monotonic clock. UTC FILETIME is only
// comparable with process creation times, not a continuity signal.
fn interval(previous: Option<u64>, end: u64, ms: i64) -> (bool, Option<u64>) {
    let continuous = previous.is_some() && (1..=10_000).contains(&ms);
    let start = previous.filter(|&t| continuous && end > t && end - t <= 110_000_000);
    (continuous, start)
}
fn pids() -> Option<Vec<u32>> {
    let mut list = vec![0u32; 1024];
    loop {
        let cap = std::mem::size_of_val(list.as_slice()) as u32;
        let mut len = 0;
        if unsafe { K32EnumProcesses(list.as_mut_ptr(), cap, &mut len) } == 0 {
            return None;
        }
        if len < cap {
            list.truncate(len as usize / size_of::<u32>());
            return Some(unique(list));
        }
        if list.len() >= 131072 {
            return None;
        }
        list.resize(list.len() * 2, 0);
    }
}
fn relay(stem: &str) -> bool {
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "mihomo"
            | "verge-mihomo"
            | "verge-mihomo-alpha"
            | "mihomo-windows-amd64"
            | "clash"
            | "clash-meta"
            | "clash-win64"
            | "clash-windows-amd64"
            | "clash-premium"
            | "sing-box"
            | "xray"
            | "v2ray"
            | "wireguard"
            | "openvpn"
    )
}
fn identity(path: &Path) -> Option<(String, Counts)> {
    let stem = path.file_stem()?.to_string_lossy();
    let name = stem
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':'))
        .take(120)
        .collect::<String>();
    if name.trim().is_empty() {
        return None;
    }
    Some((
        space_protocol::id(path),
        Counts {
            relay: relay(&name),
            name,
            bytes: [0, 0],
        },
    ))
}
fn delta(old: Counters, new: Counters) -> Option<Pair> {
    Some([
        new.sent.checked_sub(old.sent)?.try_into().ok()?,
        new.received.checked_sub(old.received)?.try_into().ok()?,
    ])
}
// Store only denial times. No identity or byte baseline can be inherited
// from an inaccessible process. Drop the entry on the first absent sample.
#[derive(Default)]
struct Denied(HashMap<u32, Instant>);
impl Denied {
    fn refresh(&mut self, pids: &[u32], tick: Instant) {
        self.0
            .retain(|pid, until| tick < *until && pids.binary_search(pid).is_ok());
    }
    fn failed(&mut self, pid: u32, code: u32, tick: Instant) {
        if code == ERROR_ACCESS_DENIED {
            // Cover multiple 0.5–5 s samples. Keep a short upper bound for
            // a new process reusing a PID between consecutive snapshots.
            self.0.insert(pid, tick + Duration::from_secs(15));
        }
    }
}
struct Process {
    handle: OwnedHandle,
    identity: (String, Counts),
    last: Option<Counters>,
}
impl Process {
    fn open(
        pid: u32,
        start: Option<u64>,
        end: u64,
        denied: &mut Denied,
        tick: Instant,
    ) -> Option<Self> {
        if denied.0.contains_key(&pid) {
            return None;
        }
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h == 0 {
            denied.failed(pid, unsafe { GetLastError() }, tick);
            return None;
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(h as _) };
        let (created, exited) = times(h)?;
        if exited {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        if unsafe { QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut len) } == 0 {
            return None;
        }
        let name = String::from_utf16_lossy(&path[..len as usize]);
        let identity = identity(Path::new(&name))?;
        // Only a process born in this measured interval has a known zero
        // baseline. Never charge lifetime totals on restart or resume.
        let last = start
            .filter(|&t| created > t && created <= end)
            .map(|_| Counters::default());
        Some(Self {
            handle,
            identity,
            last,
        })
    }
    fn raw(&self) -> HANDLE {
        self.handle.as_raw_handle() as HANDLE
    }
    fn measure(&mut self, api: Query, out: &mut Observation, pid: Option<u32>) {
        let current = query(api, self.raw());
        let previous = std::mem::replace(&mut self.last, current);
        let Some(value) = current else {
            out.missed += 1;
            return;
        };
        let (id, info) = &self.identity;
        if let Some(pid) = pid {
            out.readable += 1;
            if value.sent != 0 || value.received != 0 {
                out.processes.insert(id.clone(), pid);
            }
        }
        if let Some(bytes) = previous.and_then(|old| delta(old, value)) {
            apps::accumulate(&mut out.delta, id, info, bytes);
        }
    }
}
pub struct Collector {
    api: Option<Query>,
    previous: Option<u64>,
    processes: HashMap<u32, Process>,
    denied: Denied,
}
impl Collector {
    pub fn new() -> Self {
        Self {
            api: probe(),
            previous: None,
            processes: HashMap::new(),
            denied: Denied::default(),
        }
    }
    fn reset(&mut self, status: Status) -> Observation {
        self.previous = None;
        self.processes.clear();
        self.denied.0.clear();
        Observation {
            status,
            ..Default::default()
        }
    }
    pub fn sample(&mut self, enabled: bool, ms: i64) -> Observation {
        if !enabled {
            return self.reset(Status::Paused);
        }
        let Some(api) = self.api else {
            return self.reset(Status::Unsupported);
        };
        let end = now();
        let Some(list) = pids() else {
            return self.reset(Status::Unavailable);
        };
        let (continuous, previous) = interval(self.previous.replace(end), end, ms);
        let tick = Instant::now();
        if !continuous {
            self.processes.clear();
            self.denied.0.clear();
        } else {
            self.denied.refresh(&list, tick);
        }
        let mut out = Observation::default();
        let mut old = std::mem::take(&mut self.processes);
        self.processes.reserve(list.len());
        for pid in list.into_iter().filter(|&pid| pid != 0) {
            let retained = old.remove(&pid).and_then(|mut p| {
                // The PID may already refer to a new process. Query the old
                // handle once more for its final bytes, never its successor's.
                if !matches!(times(p.raw()), Some((_, false))) {
                    p.measure(api, &mut out, None);
                    None
                } else {
                    Some(p)
                }
            });
            if let Some(mut p) =
                retained.or_else(|| Process::open(pid, previous, end, &mut self.denied, tick))
            {
                p.measure(api, &mut out, Some(pid));
                self.processes.insert(pid, p);
            } else {
                out.missed += 1;
            }
        }
        for p in old.values_mut() {
            p.measure(api, &mut out, None);
        }
        if out.readable == 0 {
            return self.reset(Status::Unavailable);
        }
        out.status = if continuous {
            Status::Active
        } else {
            Status::Starting
        };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_access_denied_is_cached_until_expiry_or_absence() {
        let now = Instant::now();
        let mut cache = Denied::default();
        cache.failed(1, ERROR_ACCESS_DENIED, now);
        cache.failed(2, 87, now);
        cache.failed(3, ERROR_ACCESS_DENIED, now);
        cache.refresh(&[1, 2], now + Duration::from_millis(100));
        assert!(cache.0.contains_key(&1));
        assert_eq!(cache.0.len(), 1);
        for second in [2, 5, 10, 14] {
            cache.refresh(&[1, 2, 3], now + Duration::from_secs(second));
            assert_eq!(cache.0.len(), 1);
            assert!(cache.0.contains_key(&1));
        }
        cache.refresh(&[1, 2, 3], now + Duration::from_secs(15));
        assert!(cache.0.is_empty());
    }
    #[test]
    fn pids_are_unique_and_utc_changes_do_not_reset_live_processes() {
        assert_eq!(unique(vec![91, 3, 91, 4, 3]), [3, 4, 91]);
        let last = Some(20_000_000);
        assert_eq!(interval(last, 19_990_000, 1000), (true, None));
        assert_eq!(interval(last, 20_000_000_000, 1000), (true, None));
        assert_eq!(interval(last, 30_000_000, 0), (false, None));
        assert_eq!(interval(last, 30_000_000, 10001), (false, None));
        assert_eq!(interval(last, 30_000_000, 1000), (true, last));
    }
    #[test]
    fn app_id_and_directions() {
        let (id, c) = identity(Path::new(r"C:\App\Browser.exe")).unwrap();
        assert_eq!(c.name, "Browser");
        assert_eq!(id, identity(Path::new(r"c:\app\BROWSER.exe")).unwrap().0);
        assert_ne!(
            id,
            identity(Path::new(r"C:\Another\Browser.exe")).unwrap().0
        );
        assert!(relay("Verge-Mihomo"));
        assert!(!relay("clash-verge"));
        let a = Counters {
            received: 1 << 35,
            sent: 80,
        };
        let b = Counters {
            received: (1 << 35) + 650,
            sent: 100,
        };
        assert_eq!(delta(a, b), Some([20, 650]));
        assert!(delta(b, a).is_none());
    }
    #[test]
    #[ignore = "interactive Windows counter capability, no process details logged"]
    fn host_counters() {
        use std::time::{Duration, Instant};
        let mut c = Collector::new();
        let a = c.sample(true, 0);
        assert!(a.status == Status::Starting && a.delta.is_empty());
        let id = space_protocol::id(&std::env::current_exe().unwrap());
        let relays = c
            .processes
            .values()
            .filter(|p| p.identity.1.relay && p.last.is_some())
            .count();
        println!("{relays} readable relay processes");
        // A loopback transfer exercises real network accounting without
        // consulting an external service or altering interface settings.
        let socket = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let address = socket.local_addr().unwrap();
        let mut packet = [0u8; 8192];
        for _ in 0..32 {
            assert_eq!(socket.send_to(&packet, address).unwrap(), packet.len());
            assert_eq!(socket.recv_from(&mut packet).unwrap().0, packet.len());
        }
        let received = c.sample(true, 200);
        assert!(received.delta[&id]
            .bytes
            .iter()
            .all(|&b| (262_144..=265_000).contains(&b)));
        println!("PASS loopback UDP 256 KiB in both directions");
        let mut total = Duration::ZERO;
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(500));
            let start = Instant::now();
            let b = c.sample(true, 500);
            total += start.elapsed();
            assert_eq!(b.status, Status::Active);
            println!(
                "{} readable, {} unavailable, {} active apps",
                b.readable,
                b.missed,
                b.delta.len()
            );
        }
        println!("Mean process scan {:?}", total / 5);
        assert_eq!(c.sample(false, 500).status, Status::Paused);
        assert!(c.processes.is_empty());
        assert!(c.sample(true, 500).delta.is_empty());
    }
}
