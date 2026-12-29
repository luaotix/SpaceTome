pub use space_monitor_core::book::Live;
pub use space_monitor_core::config::*;
use space_monitor_core::grouped;
use std::time::Instant;
pub trait Readings {
    fn readings(&self) -> [Option<f64>; 6];
    fn display(&self, c: &Settings) -> [String; N];
}
impl Readings for Live {
    fn readings(&self) -> [Option<f64>; 6] {
        let s = &self.sensors;
        [
            Some((self.day[0] + self.day[1]) as f64),
            self.sample.mem,
            s.cpu,
            s.gpu,
            s.disk,
            self.sample.cpu,
        ]
    }
    fn display(&self, c: &Settings) -> [String; N] {
        let fmt = |v: Option<f64>, u: &str| {
            v.map_or_else(
                || "—".into(),
                |x| format!("{}{u}", grouped(format!("{x:.0}"))),
            )
        };
        let speed = |i: usize| {
            self.sample
                .speed
                .map(|a| {
                    super::meter::speed(if i == 2 { a[0] + a[1] } else { a[i] }, c.units, c.bits)
                })
                .unwrap_or_else(|| "—".into())
        };
        let a = &self.activity;
        let current = !a.day.is_empty() && a.day == chrono::Local::now().date_naive().to_string();
        let count = |v: Option<u64>| v.filter(|_| current).map_or_else(|| "—".into(), grouped);
        let score = if current && a.score.is_some() {
            format!("{}{}", a.grade, count(a.score))
        } else {
            "—".into()
        };
        let t = &self.sensors;
        let vol = |v: i64| super::meter::speed(v as f64, 0, false);
        [
            speed(0),
            speed(1),
            fmt(self.sample.cpu, "%"),
            fmt(self.sample.mem, "%"),
            fmt(t.load, "%"),
            fmt(t.cpu, "°"),
            fmt(t.gpu, "°"),
            fmt(t.disk, "°"),
            vol(self.day.iter().sum()),
            vol(self.day[0]),
            vol(self.day[1]),
            speed(2),
            self.sample.used.map(vol).unwrap_or_else(|| "—".into()),
            count(a.keys),
            count(a.chars),
            score,
        ]
    }
}
#[test]
fn today_only_and_unknown_is_not_zero() {
    let mut live = Live::default();
    let cfg = Settings::default();
    live.activity.keys = Some(0);
    live.activity.grade = "SS".into();
    live.activity.score = Some(126);
    assert_eq!(&live.display(&cfg)[KEYS..], ["—", "—", "—"]);
    live.activity.day = chrono::Local::now().date_naive().to_string();
    assert_eq!(&live.display(&cfg)[KEYS..], ["0", "—", "SS126"]);
    live.activity.keys = Some(1234567);
    live.activity.chars = Some(1024);
    assert_eq!(&live.display(&cfg)[KEYS..], ["1,234,567", "1,024", "SS126"]);
}
#[derive(Default)]
pub struct Alarms {
    pub notified: String,
    pending_day: Option<String>,
    retry_after: Option<Instant>,
    above: [bool; 6],
    last: [Option<Instant>; 6],
}
impl Alarms {
    pub fn check(
        &mut self,
        s: &Settings,
        live: &Live,
        day: &str,
        now: Instant,
    ) -> (Vec<String>, Option<String>) {
        let mut notes = vec![];
        let mut traffic_day = None;
        for (i, val) in live.readings().into_iter().enumerate() {
            if !s.enabled[i] {
                self.above[i] = false;
                continue;
            }
            let Some(mut x) = val else { continue };
            if i == 0 {
                x /= if s.mb { 1048576. } else { 1073741824. }
            }
            if x < s.threshold[i] as f64 {
                self.above[i] = false;
                continue;
            }
            if i == 0 {
                if self.notified == day
                    || self.pending_day.is_some()
                    || self.retry_after.is_some_and(|retry| now < retry)
                {
                    continue;
                }
                self.pending_day = Some(day.to_owned());
                traffic_day = self.pending_day.clone();
            } else if self.above[i]
                || self.last[i].is_some_and(|t| now.duration_since(t).as_secs() < s.cooldown as u64)
            {
                continue;
            }
            if i != 0 {
                self.last[i] = Some(now);
            }
            self.above[i] = true;
            notes.push(format!(
                "{}已达 {} {}（设定 {}）",
                ALERTS[i],
                grouped(format!("{x:.1}")),
                s.unit(i),
                grouped(s.threshold[i])
            ));
        }
        (notes, traffic_day)
    }

    // Only a confirmed enqueue at the host consumes the day's allowance.
    // At most one notice can be in flight, even across midnight.
    pub fn finish_traffic(&mut self, day: &str, accepted: bool, now: Instant) -> bool {
        if self.pending_day.as_deref() != Some(day) {
            return false;
        }
        self.pending_day = None;
        self.retry_after = (!accepted).then(|| now + std::time::Duration::from_secs(15));
        if accepted {
            self.notified = day.to_owned();
        }
        accepted
    }
}
#[test]
fn alarm_edges() {
    let mut a = Alarms::default();
    let mut s = Settings::default();
    s.enabled = [true; 6];
    s.mb = true;
    let mut l = Live::default();
    l.day = [50 * 1048576; 2];
    l.sample.mem = Some(95.);
    let t = Instant::now();
    let (messages, day) = a.check(&s, &l, "01", t);
    assert_eq!(messages.len(), 2);
    assert_eq!(day.as_deref(), Some("01"));
    assert!(a.notified.is_empty(), "delivery has not been acknowledged");
    assert!(a.check(&s, &l, "01", t).0.is_empty());
    assert!(!a.finish_traffic("00", true, t));
    assert!(!a.finish_traffic("01", false, t));
    assert!(a.notified.is_empty());
    assert!(a.check(&s, &l, "01", t).0.is_empty());
    let retry = t + std::time::Duration::from_secs(15);
    assert_eq!(a.check(&s, &l, "01", retry).1.as_deref(), Some("01"));
    assert!(a.finish_traffic("01", true, retry));
    assert_eq!(a.notified, "01");
    assert!(!a.finish_traffic("01", true, retry));
    assert!(a.check(&s, &l, "01", retry).0.is_empty());
    l.sample.mem = Some(40.);
    a.check(&s, &l, "01", t);
    l.sample.mem = Some(95.);
    assert!(a.check(&s, &l, "01", t).0.is_empty());
    l.sensors.cpu = Some(91.);
    l.sensors.disk = Some(80.);
    l.sensors.gpu = Some(81.);
    assert_eq!(
        a.check(&s, &l, "02", t + std::time::Duration::from_secs(61))
            .0
            .len(),
        5
    );
}
