use super::*;
use chrono::{Datelike, Days, Months, NaiveDate};
use space_monitor_core::apps::Totals as Traffic;

fn start(day: NaiveDate, period: usize) -> NaiveDate {
    match period {
        1 => day - Days::new(6),
        2 => day.checked_sub_months(Months::new(1)).unwrap() + Days::new(1),
        3 => day.with_ordinal(1).unwrap(),
        4 => NaiveDate::from_ymd_opt(1, 1, 1).unwrap(),
        _ => day,
    }
}

#[derive(Default)]
pub(super) struct History {
    pub service: Option<crate::service::Commands>,
    pub period: usize,
    range: Option<(NaiveDate, usize)>,
    pending: Option<mpsc::Receiver<Traffic>>,
    prior: Option<Traffic>,
    retry: Option<Instant>,
    combined: Vec<Row>,
}
impl History {
    pub fn delay(&self, now: Instant) -> Option<Duration> {
        if self.pending.is_some() {
            Some(Duration::from_secs(1))
        } else {
            self.retry
                .map(|deadline| deadline.saturating_duration_since(now))
        }
    }
    pub fn rows<'a>(&'a self, data: &'a Network, tab: usize) -> &'a [Row] {
        if tab == 1 && self.period != 0 {
            &self.combined
        } else {
            &data.rows
        }
    }
    pub fn message(&self, tab: usize) -> Option<&'static str> {
        if tab != 1 || self.period == 0 || self.prior.is_some() {
            return None;
        }
        Some(if self.retry.is_some() {
            "历史流量读取失败，正在重试"
        } else {
            "正在读取历史流量…"
        })
    }
    pub fn poll(&mut self) -> bool {
        if self.retry.is_some_and(|t| t <= Instant::now()) {
            self.range = None;
            self.retry = None;
            return true;
        }
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(data) => self.prior = Some(data),
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => self.retry = Some(Instant::now() + Duration::from_secs(5)),
        }
        self.pending = None;
        true
    }
    pub fn sync(&mut self, data: &Network, tab: usize) {
        if tab != 1 || self.period == 0 {
            return;
        }
        // Never count the live day twice, even if midnight falls between two samples.
        let Ok(day) = data.day.parse::<NaiveDate>() else {
            self.combined.clear();
            self.prior = None;
            self.range = None;
            self.pending = None;
            return;
        };
        if self.range != Some((day, self.period)) {
            self.range = Some((day, self.period));
            self.combined.clear();
            self.prior = None;
            self.pending = None;
            self.retry = None;
            let from = start(day, self.period);
            if from == day {
                self.prior = Some(Traffic::new());
            } else {
                let (tx, rx) = mpsc::channel();
                self.pending = Some(rx);
                if let Some(s) = &self.service {
                    let _ = s.send(Request::Traffic {
                        start: from,
                        end: day - Days::new(1),
                        reply: tx,
                        wake: (HANDLE.with(Cell::get), READY),
                    });
                }
            }
        }
        if let Some(prior) = &self.prior {
            let mut past = prior.clone();
            self.combined.clear();
            for row in &data.rows {
                if let Some(old) = past.remove(&row.id) {
                    let mut merged = row.clone();
                    for (n, prev) in merged.totals.bytes.iter_mut().zip(old.bytes) {
                        *n = n.saturating_add(prev);
                    }
                    self.combined.push(merged);
                } else if !row.totals.relay {
                    self.combined.push(row.clone());
                }
            }
            self.combined
                .extend(past.into_iter().map(|(id, totals)| Row {
                    id,
                    totals,
                    ..Default::default()
                }));
        }
    }
}

#[test]
fn ranges_include_today_and_clamp_the_previous_month() {
    let d = "2024-03-31".parse().unwrap();
    assert_eq!(start(d, 1).to_string(), "2024-03-25");
    assert_eq!(start(d, 2).to_string(), "2024-03-01");
    assert_eq!(start(d, 3).to_string(), "2024-01-01");
    assert_eq!(
        start("2026-01-02".parse().unwrap(), 2).to_string(),
        "2025-12-03"
    );
}
