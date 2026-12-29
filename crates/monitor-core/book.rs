//! In-memory deltas are retired only after the existing 迹录 writer confirms COMMIT.
use crate::{apps, config::Settings};
use anyhow::Result;
use chrono::{NaiveDateTime, Timelike};

use std::collections::BTreeMap;

/// Optional child environment entry. All values still use the inherited pipes.
pub const WAKE_ENV: &str = "SPACETOME_MONITOR_WAKE";

#[derive(Clone, Default)]
pub struct Sample {
    pub ms: i64,
    pub delta: [i64; 2],
    pub speed: Option<[f64; 2]>,
    pub cpu: Option<f64>,
    pub mem: Option<f64>,
    pub used: Option<i64>,
}
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Sensors {
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
    pub load: Option<f64>,
    pub disk: Option<f64>,
    pub disks: Vec<u32>,
}
impl Sensors {
    /// Demand can change while a measurement is in flight. Only withdraw the
    /// individual channels that no longer have a consumer.
    pub fn retain(&mut self, plan: crate::config::SensorPlan) {
        if !plan.cpu {
            self.cpu = None;
        }
        if !plan.gpu {
            self.gpu = None;
        }
        if !plan.load {
            self.load = None;
        }
        if !plan.disk {
            self.disk = None;
            self.disks.clear();
        }
    }
}
#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Activity {
    pub day: String,
    pub keys: Option<u64>,
    pub chars: Option<u64>,
    pub score: Option<u64>,
    pub grade: String,
}

#[derive(Default, Clone)]
pub struct Live {
    pub activity: Activity,
    pub sample: Sample,
    pub sensors: Sensors,
    pub day: Pair,
}

pub type Pair = [i64; 2];
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Metric {
    pub ms: i64,
    pub weighted: f64,
    pub peak: f64,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Hour {
    pub bytes: Pair,
    pub ms: i64,
    pub net_ms: i64,
    pub metrics: BTreeMap<String, Metric>,
    #[serde(default)]
    pub apps: apps::Interval,
}

fn add(pair: &mut Pair, delta: Pair) {
    pair[0] += delta[0];
    pair[1] += delta[1];
}
#[test]
fn transient_sensor_readings_do_not_leak_into_disabled_history() {
    let mut hour = Hour::default();
    let mut live = Live::default();
    live.sensors = Sensors {
        cpu: Some(42.),
        gpu: Some(54.),
        load: Some(20.),
        disk: Some(33.),
        disks: vec![0],
    };
    live.sample.cpu = Some(12.);
    hour.record(1000, [0, 0], &live, [true, false, false]);
    assert!(hour.metrics.contains_key("cpuTemp"));
    for key in ["gpu", "gpuTemp", "diskTemp"] {
        assert!(!hour.metrics.contains_key(key));
    }
    hour.record(1000, [0, 0], &live, [false, true, true]);
    assert_eq!(hour.metrics["cpuTemp"].ms, 1000);
    assert_eq!(hour.metrics["cpu"].ms, 2000);
    for key in ["gpu", "gpuTemp", "diskTemp"] {
        assert_eq!(hour.metrics[key].ms, 1000);
    }
}

impl Hour {
    fn record(&mut self, ms: i64, delta: Pair, live: &Live, history: [bool; 3]) {
        self.ms += ms;
        let v = &live.sample;
        let hw = &live.sensors;
        if v.speed.is_some() {
            self.net_ms += ms;
            add(&mut self.bytes, delta);
        }
        for (kind, value) in [
            ("upload", v.speed.map(|p| p[0])),
            ("download", v.speed.map(|p| p[1])),
            ("cpu", v.cpu),
            ("memory", v.mem),
            ("used", v.used.map(|n| n as f64)),
            ("gpu", hw.load.filter(|_| history[1])),
            ("cpuTemp", hw.cpu.filter(|_| history[0])),
            ("gpuTemp", hw.gpu.filter(|_| history[1])),
            ("diskTemp", hw.disk.filter(|_| history[2])),
        ] {
            if let Some(value) = value.filter(|n| n.is_finite() && *n >= 0.) {
                let metric = self.metrics.entry(kind.to_owned()).or_default();
                metric.ms += ms;
                metric.weighted += value * ms as f64;
                metric.peak = metric.peak.max(value);
            }
        }
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    #[serde(with = "entries")]
    pub hours: BTreeMap<(String, u32), Hour>,
    // A long suspension with a valid byte counter is not a measured rate.
    pub unplaced: BTreeMap<String, Pair>,
}
impl Pending {
    pub fn empty(&self) -> bool {
        self.hours.is_empty() && self.unplaced.is_empty()
    }

    // Only unconfirmed measurements are merged. Daily display totals have
    // already been advanced by record() and must never be replayed here.
    pub fn restore(&mut self, older: Self) {
        for (key, h) in older.hours {
            let next = self.hours.entry(key).or_default();
            add(&mut next.bytes, h.bytes);
            next.ms += h.ms;
            next.net_ms += h.net_ms;
            next.apps.merge(&h.apps);
            for (kind, value) in h.metrics {
                let m = next.metrics.entry(kind).or_default();
                m.ms += value.ms;
                m.weighted += value.weighted;
                m.peak = m.peak.max(value.peak);
            }
        }
        for (day, bytes) in older.unplaced {
            add(self.unplaced.entry(day).or_default(), bytes);
        }
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Seed {
    pub app_day: String,
    pub apps: apps::Interval,
    pub days: BTreeMap<String, Pair>,
    pub settings: Option<String>,
    pub notified: Option<String>,
}
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Update {
    Settings(String),
    Notified(String),
    Delta { sequence: u64, batch: Pending },
}
impl Update {
    pub fn sequence(&self) -> Option<u64> {
        match self {
            Self::Delta { sequence, .. } => Some(*sequence),
            _ => None,
        }
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
pub struct SaveAck {
    pub sequence: Option<u64>,
    pub committed: bool,
}
impl SaveAck {
    pub fn check(self, sequence: Option<u64>) -> Result<()> {
        anyhow::ensure!(self.sequence == sequence, "机况回执不符，写入结果未知");
        anyhow::ensure!(self.committed, "数据服务未能完成机况写入");
        Ok(())
    }
}
pub type Submit = std::sync::Arc<dyn Fn(Update) -> Result<()> + Send + Sync>;

/// One writer per inherited pipe. Never append fresh samples to a batch that
/// might already have been committed. On shutdown, drain both in order.
#[derive(Default)]
pub struct Delivery {
    sequence: u64,
    outstanding: Option<Pending>,
}
impl Delivery {
    pub fn run(
        rx: std::sync::mpsc::Receiver<()>,
        mut submit: impl FnMut(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let mut delivery = Self::default();
        while rx.recv().is_ok() {
            let _ = submit(&mut delivery);
        }
        // Sender is dropped only after the final sample. Keep the last retry.
        submit(&mut delivery).or_else(|_| submit(&mut delivery))
    }

    pub fn awaiting_ack(&self) -> bool {
        self.outstanding.is_some()
    }

    fn confirm(&mut self, send: &Submit) -> Result<()> {
        if let Some(batch) = &self.outstanding {
            send(Update::Delta {
                sequence: self.sequence,
                batch: batch.clone(),
            })?;
            self.outstanding = None;
        }
        Ok(())
    }

    pub fn flush(&mut self, send: &Submit, collect: impl FnOnce() -> Pending) -> Result<()> {
        self.confirm(send)?;
        let batch = collect();
        if !batch.empty() {
            self.sequence += 1;
            self.outstanding = Some(batch);
            self.confirm(send)?;
        }
        Ok(())
    }

    pub fn flush_book(&mut self, book: &mut Book) -> Result<()> {
        self.flush(&book.send, || std::mem::take(&mut book.pending))
    }
}
pub struct Book {
    pub send: Submit,
    settings: Option<String>,
    notified: Option<String>,
    pub days: BTreeMap<String, Pair>,
    pub pending: Pending,
    pub app_day: String,
    pub apps: apps::Interval,
}
impl Book {
    pub fn new(seed: Seed, send: impl Fn(Update) -> Result<()> + Send + Sync + 'static) -> Self {
        Self {
            send: std::sync::Arc::new(send),
            days: seed.days,
            app_day: seed.app_day,
            apps: seed.apps,
            settings: seed.settings,
            notified: seed.notified,
            pending: Pending::default(),
        }
    }
    pub fn get(&self, k: &str) -> Result<Option<String>> {
        Ok(match k {
            "settings" => self.settings.clone(),
            "notified" => self.notified.clone(),
            _ => anyhow::bail!("未知机况选项"),
        })
    }
    pub fn settings(&self) -> Result<Settings> {
        Ok(self
            .get("settings")?
            .map(|raw| serde_json::from_str(&raw))
            .transpose()?
            .unwrap_or_default())
    }
    pub fn record(&mut self, now: NaiveDateTime, live: &Live) {
        self.record_with_apps(now, live, None)
    }
    pub fn record_with_apps(
        &mut self,
        now: NaiveDateTime,
        live: &Live,
        apps: Option<&apps::Totals>,
    ) {
        self.record_selected(now, live, apps, [true; 3]);
    }

    pub fn record_selected(
        &mut self,
        now: NaiveDateTime,
        live: &Live,
        apps: Option<&apps::Totals>,
        history: [bool; 3],
    ) {
        let current = now.date().to_string();
        if self.app_day != current {
            self.app_day = current;
            self.apps = apps::Interval::default();
        }
        let ms = live.sample.ms;
        let delta = live.sample.delta;
        if !(1..=10000).contains(&ms) || (live.sample.speed.is_none() && delta != [0, 0]) {
            if delta != [0, 0] {
                let day = now.date().to_string();
                add(self.days.entry(day.clone()).or_default(), delta);
                add(self.pending.unplaced.entry(day).or_default(), delta);
            }
            // A short final interval has a valid application delta even
            // when the link lacks enough time for a stable rate.
            if !(1..=10000).contains(&ms) || apps.is_none() {
                return;
            }
        }
        // The measurement covers (now - ms, now]. Split a crossing interval
        // proportionally, assigning any rounding remainder exactly once.
        let end_ms = i64::from(now.num_seconds_from_midnight() % 3600) * 1000
            + i64::from(now.nanosecond() / 1_000_000);
        let before = (ms - end_ms).max(0);
        let first = delta.map(|v| (i128::from(v) * i128::from(before) / i128::from(ms)) as i64);
        let last = [delta[0] - first[0], delta[1] - first[1]];
        for (time, duration, bytes, earlier) in [
            (
                now - chrono::Duration::milliseconds(ms),
                before,
                first,
                true,
            ),
            (now, ms - before, last, false),
        ] {
            if duration <= 0 {
                continue;
            }
            let day = time.date().to_string();
            if live.sample.speed.is_some() {
                add(self.days.entry(day.clone()).or_default(), bytes);
            }
            let today = day == self.app_day;
            let h = self.pending.hours.entry((day, time.hour())).or_default();
            h.record(duration, bytes, live, history);
            if let Some(apps) = apps {
                // Split each app independently. Assign the remainder to the
                // newer hour, just as for the physical counter above.
                h.apps.ms += duration;
                if today {
                    self.apps.ms += duration;
                }
                for (id, item) in apps {
                    let portion = item.bytes.map(|x| {
                        let a = (i128::from(x) * i128::from(before) / i128::from(ms)) as i64;
                        if earlier {
                            a
                        } else {
                            x - a
                        }
                    });
                    apps::accumulate(&mut h.apps.totals, id, item, portion);
                    if today {
                        apps::accumulate(&mut self.apps.totals, id, item, portion);
                    }
                }
            }
        }
    }
    pub fn history(&self) -> History {
        History {
            days: self.days.clone(),
        }
    }
}
pub struct History {
    pub days: BTreeMap<String, Pair>,
}
impl History {
    pub fn sum(&self, period: &str) -> Pair {
        self.days
            .iter()
            .filter(|(k, _)| k.starts_with(period))
            .fold([0, 0], |a, (_, b)| [a[0] + b[0], a[1] + b[1]])
    }
}

// JSON object keys cannot represent (day, hour) tuples.
mod entries {
    use super::*;
    use serde::{Deserialize, Serialize};
    pub fn serialize<S: serde::Serializer>(
        map: &BTreeMap<(String, u32), Hour>,
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        map.iter().collect::<Vec<_>>().serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<BTreeMap<(String, u32), Hour>, D::Error> {
        Ok(Vec::<((String, u32), Hour)>::deserialize(d)?
            .into_iter()
            .collect())
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Request {
    Start,
    Heartbeat {
        activity: [bool; 3],
        sampling: bool,
        settings_ready: bool,
        #[serde(default)]
        apps: apps::Status,
        failed: bool,
    },
    Save(Update),
}
