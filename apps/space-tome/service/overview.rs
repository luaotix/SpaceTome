//! Extra projections for the unified panel, bound to one live child.
use super::Session;
use chrono::Local;
use serde::Deserialize;
use std::sync::mpsc::Sender;

pub(crate) struct Job {
    pub reply: Sender<Box<Traffic>>,
    pub wake: (windows_sys::Win32::Foundation::HWND, u32),
}
#[derive(Default)]
pub(crate) struct Traffic {
    pub day: String,
    pub down: Option<u64>,
    pub up: Option<u64>,
    pub sampled: Option<u64>,
    pub online: Option<u64>,
    pub enabled: bool,
    pub hours: [Option<[u64; 24]>; 2],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NetDay {
    date: String,
    up: Option<u64>,
    down: Option<u64>,
    ms: Option<u64>,
    net_ms: Option<u64>,
}
#[derive(Deserialize)]
struct Hour {
    down: Option<u64>,
    up: Option<u64>,
}
#[derive(Deserialize)]
struct Monitor {
    date: String,
    enabled: bool,
    days: Vec<NetDay>,
    hours: Vec<Option<Hour>>,
}
fn traffic(data: Monitor, today: &str) -> Option<Traffic> {
    if data.date != today {
        return None;
    }
    let day = data.days.iter().find(|d| d.date == today);
    let series = |get: fn(&Hour) -> Option<u64>| {
        if data.hours.len() != 24 || !data.hours.iter().flatten().any(|h| get(h).is_some()) {
            return None;
        }
        Some(std::array::from_fn(|i| {
            data.hours[i].as_ref().and_then(get).unwrap_or_default()
        }))
    };
    Some(Traffic {
        day: data.date,
        enabled: data.enabled,
        down: day.and_then(|d| d.down),
        up: day.and_then(|d| d.up),
        sampled: day.and_then(|d| d.ms),
        online: day.and_then(|d| d.net_ms),
        hours: [series(|h| h.down), series(|h| h.up)],
    })
}
impl Job {
    pub(super) fn run(self, session: &Session) {
        let day = Local::now().format("%Y-%m-%d").to_string();
        let data = session
            .query(&format!("GET /api/activity/monitor?day={day}"), 8 << 20)
            .ok()
            .and_then(|report| traffic(report, &day));
        self.complete(data);
    }

    pub(super) fn complete(self, data: Option<Traffic>) {
        super::complete_report(self.reply, data.map(Box::new), self.wake);
    }
}

#[test]
fn missing_traffic_is_distinct_from_a_quiet_day() {
    let sample = |date: &str| Monitor {
        date: date.into(),
        enabled: true,
        days: vec![NetDay {
            date: date.into(),
            down: Some(0),
            up: None,
            net_ms: Some(42),
            ms: Some(128),
        }],
        hours: (0..24).map(|_| None).collect(),
    };
    let d = "2026-01-07";
    let report = traffic(sample(d), d).unwrap();
    assert_eq!((report.down, report.up), (Some(0), None));
    assert_eq!(report.hours, [None, None]);
    assert!(traffic(sample(d), "2026-01-08").is_none());
}
