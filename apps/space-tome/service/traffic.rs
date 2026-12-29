//! Reuse the local report API. Each request covers at most 366 inclusive days.
use super::*;
use chrono::{Days, NaiveDate};
use space_monitor_core::apps::{Counts, Totals as Traffic};

#[derive(Deserialize)]
struct Report {
    local: bool,
    first: Option<String>,
    items: Vec<Item>,
}
#[derive(Deserialize)]
struct Item {
    id: String,
    name: String,
    relay: bool,
    up: i64,
    down: i64,
}
pub(super) fn read(session: &Session, start: NaiveDate, end: NaiveDate) -> Result<Traffic> {
    // Never merge consecutive date ranges from two different listeners.
    let web = session.web()?;
    collect(start, end, |a, b| {
        let bucket = if a == b { "" } else { "&bucket=month" };
        web.query(
            &format!("GET /api/activity/monitor/apps?start={a}&end={b}{bucket}"),
            16 * 1024 * 1024,
        )
    })
}

fn collect(
    start: NaiveDate,
    mut end: NaiveDate,
    mut fetch: impl FnMut(NaiveDate, NaiveDate) -> Result<Report>,
) -> Result<Traffic> {
    let mut result = Traffic::new();
    while start <= end {
        let from = start.max(end - Days::new(365));
        let report = fetch(from, end)?;
        ensure!(report.local, "需要本机流量记录");
        for item in report.items.into_iter().rev().filter(|i| !i.relay) {
            let entry = result.entry(item.id).or_insert_with(|| Counts {
                name: item.name,
                ..Default::default()
            });
            entry.bytes[0] = entry.bytes[0].saturating_add(item.up);
            entry.bytes[1] = entry.bytes[1].saturating_add(item.down);
        }
        let Some(first) = report.first else { break };
        if from <= start || from <= first.parse::<NaiveDate>()? {
            break;
        }
        end = from - Days::new(1);
    }
    Ok(result)
}

#[test]
fn history_chunks_do_not_overlap_or_include_relays() {
    let end: NaiveDate = "2026-12-18".parse().unwrap();
    let mut calls = 0;
    let data = collect("0001-01-01".parse().unwrap(), end, |a, b| {
        assert_eq!(b, end - Days::new(366 * calls));
        assert_eq!((b - a).num_days(), 365);
        calls += 1;
        Ok(Report {
            local: true,
            first: Some("2024-12-01".into()),
            items: [true, false]
                .into_iter()
                .map(|relay| Item {
                    id: "app".into(),
                    name: "App".into(),
                    relay,
                    up: 11,
                    down: 23,
                })
                .collect(),
        })
    })
    .unwrap();
    assert_eq!(calls, 3);
    assert_eq!(data["app"].bytes, [33, 69]);
}
