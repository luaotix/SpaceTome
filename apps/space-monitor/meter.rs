use std::{
    mem::{size_of, zeroed},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};

#[derive(Clone, Copy)]
struct Net {
    id: u64,
    tx: u64,
    rx: u64,
}

mod network;
pub use network::adapters;

fn cpu_times() -> Option<(u64, u64)> {
    let ticks = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) | v.dwLowDateTime as u64;
    unsafe {
        let (mut idle, mut kernel, mut user) = (zeroed(), zeroed(), zeroed());
        (GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0)
            .then(|| (ticks(kernel) + ticks(user), ticks(idle)))
    }
}

fn cpu((last, was_idle): (u64, u64), (total, idle): (u64, u64)) -> Option<u64> {
    let dt = total.checked_sub(last)?;
    let busy = dt.checked_sub(idle.checked_sub(was_idle)?)?;
    (dt > 0).then(|| (100 * busy + dt / 2) / dt)
}

fn difference(a: Net, b: Net) -> Option<[i64; 2]> {
    if a.id != b.id {
        return None;
    }
    Some([
        i64::try_from(b.tx.checked_sub(a.tx)?).ok()?,
        i64::try_from(b.rx.checked_sub(a.rx)?).ok()?,
    ])
}

fn rate(old: Net, new: Net, seconds: f64) -> Option<[f64; 2]> {
    if old.id != new.id || !(0.15..=10.0).contains(&seconds) {
        return None;
    }
    Some([
        new.tx.checked_sub(old.tx)? as f64 / seconds,
        new.rx.checked_sub(old.rx)? as f64 / seconds,
    ])
}

pub fn speed(bytes: f64, unit: usize, bits: bool) -> String {
    let bytes = if bits { bytes * 8. } else { bytes };
    let mut n = bytes / 1024.;
    if unit == 3 {
        return space_monitor_core::grouped(format!("{bytes:.0}"));
    }
    if unit != 0 {
        if unit == 2 {
            n /= 1024.;
        }
        let u = if unit == 1 { "K" } else { "M" };
        return if n >= 100. {
            format!("{}{u}", space_monitor_core::grouped(format!("{n:.0}")))
        } else {
            format!("{n:.2}{u}")
        };
    }
    for unit in ["K", "M", "G", "T"] {
        if n < 999.5 {
            return if n < 9.995 {
                format!("{n:.2}{unit}")
            } else if n < 99.95 {
                format!("{n:.1}{unit}")
            } else {
                format!("{n:.0}{unit}")
            };
        }
        n /= 1024.;
    }
    "999T".into()
}

use space_monitor_core::book::Sample;
#[derive(Default)]
pub struct Meter {
    prev: Option<Instant>,
    net: Option<Net>,
    tunnel: Option<Net>,
    times: Option<(u64, u64)>,
    pub link: Option<crate::config::Link>,
}

impl Meter {
    pub fn sample(&mut self, settings: &crate::config::Settings) -> (Sample, Option<[i64; 2]>) {
        let now = Instant::now();
        let dt = self
            .prev
            .replace(now)
            .map_or(0., |t| now.duration_since(t).as_secs_f64());
        let current = network::read(
            &settings.adapter,
            self.net.map(|n| n.id),
            settings.app_network,
        );
        let relay = self
            .tunnel
            .zip(current.tunnel)
            .and_then(|(a, b)| difference(a, b));
        self.tunnel = current.tunnel;
        self.link = current.selected.as_ref().map(|(_, link)| link.clone());
        let net = current.selected.map(|(n, _)| n);
        let delta = self
            .net
            .zip(net)
            .and_then(|(a, b)| difference(a, b))
            .unwrap_or_default();
        let speeds = self.net.zip(net).and_then(|(a, b)| rate(a, b, dt));
        self.net = net;
        let times = cpu_times();
        let load = self
            .times
            .zip(times)
            .and_then(|(a, b)| cpu(a, b))
            .filter(|_| dt <= 10.);
        self.times = times;
        let mut m: MEMORYSTATUSEX = unsafe { zeroed() };
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        let ok = unsafe { GlobalMemoryStatusEx(&mut m) != 0 };
        (
            Sample {
                ms: (dt * 1000.).round() as i64,
                delta,
                speed: speeds,
                cpu: load.map(|x| x as f64),
                mem: ok.then_some(m.dwMemoryLoad as f64),
                used: ok.then(|| m.ullTotalPhys.saturating_sub(m.ullAvailPhys) as i64),
            },
            relay,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counters() {
        let a = Net {
            id: 4,
            tx: 120,
            rx: 200,
        };
        let b = Net {
            id: 4,
            tx: 140,
            rx: 250,
        };
        assert_eq!(rate(a, b, 2.), Some([10., 25.]));
        assert_eq!(rate(a, b, 12.), None);
        assert_eq!(rate(b, a, 1.), None);
        assert_eq!(rate(a, Net { id: 3, ..b }, 1.), None);
        assert_eq!(cpu((10, 5), (210, 165)), Some(20));
        assert_eq!(cpu((0, 0), (0, 0)), None);
    }
    #[test]
    fn units() {
        assert_eq!(speed(1234567., 3, false), "1,234,567");
        assert_eq!(speed(1024. * 1234., 1, false), "1,234K");
        assert_eq!(speed(430., 0, false), "0.42K");
        assert_eq!(speed(1024. * 1024., 0, false), "1.00M");
        assert_eq!(speed(115. * 1024., 0, false), "115K");
        assert_eq!(speed(1024. * 999.9, 0, false), "0.98M");
    }
}
