//! Only today's three scalars go to the taskbar. Never ask the hooks to flush.
use super::{book::Activity, db, Flags};
use crate::{devices::view, jobs};
use anyhow::Result;
use chrono::{Local, NaiveDate, Timelike};
use rusqlite::Connection;
use std::{
    path::Path,
    time::{Duration, Instant},
};
mod reports;
#[path = "score.rs"]
mod score;

#[derive(Default, Clone)]
struct Cache {
    reading: Activity,
    revisions: [Option<i64>; 5],
    scored: Option<Instant>,
    score_pending: bool,
}
impl Cache {
    fn update(mut self, c: &Connection, day: NaiveDate, want: [bool; 3]) -> Result<Self> {
        let today = day.to_string();
        if self.reading.day != today {
            self = Self::default();
            self.reading.day = today.clone();
        }
        let [keys, chars, rating] = want;
        self.score_pending = false;
        let rev = |source| db::rev(c, source, false).map(Some);
        let kr = if keys || rating {
            rev("keystats")?
        } else {
            None
        };
        if chars {
            let cr = rev("windinput")?;
            if cr != self.revisions[1] {
                let rows = view::readout_days(c, "windinput", &today, &today)?;
                self.reading.chars = rows[0]["totalChars"].as_u64();
                self.revisions[1] = cr;
            }
        }
        let mut scored = false;
        if rating {
            let wr = rev("writing")?;
            let sr = rev("space")?;
            let changed =
                self.revisions[2] != sr || self.revisions[3] != wr || self.revisions[4] != kr;
            if self.scored.is_none()
                || self.revisions[3] != wr
                || (changed
                    && self
                        .scored
                        .is_some_and(|t| t.elapsed() >= Duration::from_secs(30)))
            {
                let from = (day - chrono::Duration::days(30)).to_string();
                let kb = view::readout_days(c, "keystats", &from, &today)?;
                let space = view::readout_space(c, &from)?;
                let writing = view::readout_writing(c, day)?;
                let result = score::calculate(day, &kb, &space, &writing);
                self.reading.keys = kb
                    .as_array()
                    .and_then(|rows| rows.last())
                    .filter(|r| r["date"] == today)
                    .and_then(|r| r["keyPresses"].as_u64());
                self.reading.score = result.map(|v| v.0);
                self.reading.grade = result.map_or("", |v| v.1).into();
                self.revisions[4] = kr;
                self.revisions[2] = sr;
                self.revisions[3] = wr;
                self.scored = Some(Instant::now());
                scored = true;
            } else {
                self.score_pending = changed;
            }
        }
        if keys && !scored && kr != self.revisions[0] {
            let kb = view::readout_days(c, "keystats", &today, &today)?;
            self.reading.keys = kb[0]["keyPresses"].as_u64();
        }
        if keys || scored {
            self.revisions[0] = kr;
        }
        Ok(self)
    }
}

pub(super) async fn refresh(store: &db::Store, profile: &Path, state: &Flags, job: &jobs::Job) {
    let mut cache = Cache::default();
    let mut reports = None;
    loop {
        let want = state.activity.lock().unwrap().0;
        if want[1] && reports.is_none() {
            reports = Some(reports::Watch::start(store, profile, job));
        } else if !want[1] {
            reports = None;
        }
        if want == [false; 3] {
            store.readout.notified().await;
            continue;
        }
        let old = cache.clone();
        let day = Local::now().date_naive();
        let result = store.read(move |c| old.update(c, day, want)).await;
        let retry = if let Ok(next) = result {
            cache = next;
            state.publish(&cache.reading);
            cache
                .scored
                .filter(|_| cache.score_pending)
                .map(|at| at + Duration::from_secs(30))
        } else {
            Some(Instant::now() + Duration::from_secs(2))
        };
        wait_for_refresh(store, day, retry).await;
    }
}

// A clock or time zone change can also change today's date. The minute
// check only compares dates. It never opens a transaction on its own.
async fn wait_for_refresh(store: &db::Store, day: NaiveDate, deadline: Option<Instant>) {
    loop {
        let now = Local::now();
        if now.date_naive() != day {
            return;
        }
        let midnight =
            Duration::from_secs((86400 - now.num_seconds_from_midnight()).min(60) as u64);
        let wait = deadline.map_or(midnight, |at| {
            midnight.min(at.saturating_duration_since(Instant::now()))
        });
        tokio::select! {
            _ = store.readout.notified() => return,
            _ = tokio::time::sleep(wait) => {
                if deadline.is_some_and(|at| Instant::now() >= at) { return; }
            }
        }
    }
}

#[test]
fn matches_jilu_score_and_grade() {
    let output = std::process::Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/SpaceData/readout_score.cjs"
        ))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data = String::from_utf8(output.stdout).unwrap();
    assert_eq!(data.lines().count(), 128);
    for (i, line) in data.lines().enumerate() {
        let a: serde_json::Value = serde_json::from_str(line).unwrap();
        let result = score::calculate(a[0].as_str().unwrap().parse().unwrap(), &a[1], &a[2], &a[3]);
        assert_eq!(
            result,
            Some((a[4].as_u64().unwrap(), a[5].as_str().unwrap())),
            "case {i}"
        );
    }
}

#[test]
fn inputs_score_writing_and_rollover() -> Result<()> {
    let c = Connection::open_in_memory()?;
    c.execute_batch(include_str!("../activity-schema.sql"))?;
    c.execute_batch(include_str!("../v4.sql"))?;
    c.execute_batch(include_str!("../rollups.sql"))?;
    let day = Local::now().date_naive();
    let date = day.to_string();
    let mut cache = Cache::default().update(&c, day, [true; 3])?;
    assert_eq!(cache.reading.score, None);
    for (src, key, value) in [
        ("keystats", "keyPresses", 28651),
        ("windinput", "totalChars", 8632),
    ] {
        let row = serde_json::json!({"date":date,(key):value}).to_string();
        c.execute(
            "INSERT INTO activity_days VALUES(?,?,?,?4,?4)",
            rusqlite::params![src, date, db::rev(&c, src, true)?, row],
        )?;
    }
    cache.scored = Some(Instant::now() - Duration::from_secs(31));
    cache = cache.update(&c, day, [true; 3])?;
    assert_eq!(
        (cache.reading.keys, cache.reading.chars),
        (Some(28651), Some(8632))
    );
    // Compare the actual three projections at the same source revisions.
    let panel = view::PanelCache::default().read(&c, false)?;
    assert_eq!(panel["day"], date);
    for (src, field, panel_field, taskbar) in [
        ("keystats", "keyPresses", "todayKeys", cache.reading.keys),
        ("windinput", "totalChars", "chars", cache.reading.chars),
    ] {
        let web = view::source(&c, "", src, false, 0)?;
        let row = &web["source"]["days"][0];
        assert_eq!(row["date"], date);
        assert_eq!(row[field].as_u64(), taskbar);
        assert_eq!(panel[panel_field].as_u64(), taskbar);
    }
    let old = cache.reading.score.unwrap();
    db::rev(&c, "keystats", true)?;
    cache = cache.update(&c, day, [true; 3])?;
    assert!(cache.score_pending);
    cache.scored = Some(Instant::now() - Duration::from_secs(31));
    cache = cache.update(&c, day, [true; 3])?;
    assert!(!cache.score_pending);
    c.execute("INSERT INTO writing_days(day,words) VALUES(?,6000)", [date])?;
    db::rev(&c, "writing", true)?;
    cache = cache.update(&c, day, [true; 3])?;
    assert!(cache.reading.score.unwrap() > old);
    cache = cache.update(&c, day.succ_opt().unwrap(), [true; 3])?;
    assert_eq!(
        (cache.reading.keys, cache.reading.chars, cache.reading.score),
        (None, None, None)
    );
    Ok(())
}
