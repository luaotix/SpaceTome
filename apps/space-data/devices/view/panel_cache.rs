//! Cache only the historical aggregates, never the day rows or app details.
//! Scoped/multi-device results stay on the canonical projection.
use super::*;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct PanelCache(Arc<Mutex<Option<History>>>);
struct History {
    date: chrono::NaiveDate,
    revision: [i64; 2],
    total: [Option<u64>; 2],
    hours: [Option<[u64; 24]>; 2],
    mean: [Option<[f64; 24]>; 2],
    had_chars: bool,
    clicks: Option<u64>,
    writing: [Option<u64>; 2],
    writing_revision: i64,
}
const SOURCES: [&str; 2] = [WIND, KB];
const COUNTS: [&str; 2] = ["totalChars", "keyPresses"];
const HOURS: [&str; 2] = ["hours", "hourlyKeyPresses"];

impl History {
    fn load(c: &Connection, date: chrono::NaiveDate, revision: [i64; 2]) -> Result<Self> {
        let mut h = Self {
            date,
            revision,
            total: [None; 2],
            hours: [None; 2],
            mean: [None; 2],
            had_chars: false,
            clicks: None,
            writing: panel_writing(&writing(c, "")?, date),
            writing_revision: db::rev(c, "writing", false)?,
        };
        let mut stmt=c.prepare_cached("SELECT summary FROM activity_days WHERE source=?1 AND day<>?2 AND revision>0 ORDER BY day")?;
        for i in 0..2 {
            let mut q = stmt.query(params![SOURCES[i], date.to_string()])?;
            let mut rows = Vec::<Value>::new();
            while let Some(r) = q.next()? {
                rows.push(serde_json::from_str(&r.get::<_, String>(0)?)?);
            }
            if i == 0 {
                h.had_chars = !rows.is_empty();
            } else {
                h.clicks = rows
                    .iter()
                    .filter_map(panel_clicks)
                    .reduce(u64::saturating_add);
            }
            h.total[i] = rows
                .iter()
                .try_fold(0u64, |n, r| n.checked_add(r[COUNTS[i]].as_u64()?));
            h.hours[i] = panel_hours(&rows, HOURS[i], None);
            h.mean[i] = panel_mean(&rows, HOURS[i], date);
        }
        Ok(h)
    }
    fn matches(&self, c: &Connection, date: chrono::NaiveDate, revision: [i64; 2]) -> Result<bool> {
        if date != self.date {
            return Ok(false);
        }
        // Writes are upserts with monotonically increasing source revisions.
        // Device imports/undo also publish a reset, including removals.
        for i in 0..2 {
            let old = self.revision[i];
            if revision[i] < old || super::super::since(c, SOURCES[i], old)? != old {
                return Ok(false);
            }
            if old!=revision[i] && c.prepare_cached("SELECT 1 FROM activity_days WHERE source=?1 AND revision>?2 AND day<>?3 LIMIT 1")?.exists(params![SOURCES[i],old,date.to_string()])? {return Ok(false);}
        }
        Ok(true)
    }
}
impl PanelCache {
    pub fn read(&self, c: &Connection, stale: bool) -> Result<Value> {
        self.at(c, stale, chrono::Local::now().date_naive())
    }
    fn at(&self, c: &Connection, stale: bool, date: chrono::NaiveDate) -> Result<Value> {
        if let Some(w) = Workspace::get(c)? {
            if !w.host() || has_foreign(c, &w, KB)? || has_foreign(c, &w, WIND)? {
                return panel(c, stale);
            }
        }
        let today = date.to_string();
        let revision = [db::rev(c, WIND, false)?, db::rev(c, KB, false)?];
        let mut slot = self.0.lock().map_err(|_| anyhow!("面板汇总不可用"))?;
        let hit = if let Some(h) = slot.as_ref() {
            h.matches(c, date, revision)?
        } else {
            false
        };
        if !hit {
            *slot = Some(History::load(c, date, revision)?);
        }
        let h = slot.as_mut().unwrap();
        h.revision = revision;
        let writing_revision = db::rev(c, "writing", false)?;
        if h.writing_revision != writing_revision {
            h.writing = panel_writing(&writing(c, "")?, date);
            h.writing_revision = writing_revision;
        }
        let mut clicks = [None, h.clicks];
        let mut total = h.total;
        let mut cumulative = h.hours;
        let mut current = [None; 2];
        let mut hourly = [None; 2];
        let mut q = c.prepare_cached(
            "SELECT summary FROM activity_days WHERE source=? AND day=? AND revision>0",
        )?;
        for i in 0..2 {
            let raw: Option<String> = q
                .query_row(params![SOURCES[i], today], |r| r.get(0))
                .optional()?;
            let Some(raw) = raw else {
                if i == 0 && !h.had_chars {
                    total[i] = None;
                }
                continue;
            };
            let row: Value = serde_json::from_str(&raw)?;
            if i == 1 {
                clicks[0] = panel_clicks(&row);
                clicks[1] = clicks.into_iter().flatten().reduce(u64::saturating_add);
            }
            current[i] = row[COUNTS[i]].as_u64();
            total[i] = total[i].zip(current[i]).and_then(|(a, b)| a.checked_add(b));
            hourly[i] = panel_hours(&[row], HOURS[i], Some(&today));
            if let Some(mut bins) = hourly[i] {
                if let Some(past) = cumulative[i] {
                    if bins
                        .iter_mut()
                        .zip(past)
                        .try_for_each(|(v, n)| {
                            *v = v.checked_add(n)?;
                            Some(())
                        })
                        .is_none()
                    {
                        cumulative[i] = None;
                        continue;
                    }
                }
                cumulative[i] = Some(bins);
            }
        }
        let input = facts::meta(c, WIND)?;
        let stale = stale || matches!(input["status"].as_str(), Some("error" | "stale"));
        let lifetime = input["meta"]["total_chars"].as_u64().or(total[0]);
        Ok(
            json!({"day":today,"clicks":clicks,"writing":h.writing,"keys":total[1],"todayKeys":current[1],"chars":current[0],"totalChars":lifetime,
            "hours":[hourly,cumulative],"mean":h.mean,"stale":stale}),
        )
    }
}

#[test]
fn panel_cache_matches_full_history() -> Result<()> {
    let c = Connection::open_in_memory()?;
    c.execute_batch(include_str!("../../activity-schema.sql"))?;
    c.execute_batch(include_str!("../../v4.sql"))?;
    let cache = PanelCache::default();
    let today = chrono::Local::now().date_naive();
    let check = || -> Result<()> {
        assert_eq!(cache.read(&c, false)?, panel(&c, false)?);
        Ok(())
    };
    check()?;
    let add = |d: i64, v: u64| -> Result<()> {
        let day = (today - chrono::Duration::days(d)).to_string();
        for i in 0..2 {
            let val = json!({"date":day,(COUNTS[i]):24*v,"leftClicks":v,"rightClicks":2*v,(HOURS[i]):vec![v;24]}).to_string();
            c.execute(
                "INSERT OR REPLACE INTO activity_days VALUES(?,?,?,?4,?4)",
                params![SOURCES[i], day, db::rev(&c, SOURCES[i], true)?, val],
            )?;
        }
        Ok(())
    };
    let mut start = 0;
    for days in [365, 1095, 1825, 3650] {
        for d in start..days {
            add(d, (d % 13) as u64)?;
        }
        start = days;
        check()?;
        let t = std::time::Instant::now();
        let full = panel(&c, false)?;
        for _ in 1..10 {
            assert_eq!(full, panel(&c, false)?);
        }
        let old = t.elapsed() / 10;
        let t = std::time::Instant::now();
        for _ in 0..20 {
            assert_eq!(full, cache.read(&c, false)?);
        }
        println!(
            "days={days} full_mean={old:?} cached_mean={:?}",
            t.elapsed() / 20
        );
        add(0, 55)?;
        check()?;
        add(2, 99)?;
        check()?;
    }
    c.execute(
        "INSERT INTO writing_days(day,words) VALUES(?,1234)",
        [today.to_string()],
    )?;
    db::rev(&c, "writing", true)?;
    check()?;
    let live = cache.read(&c, true)?;
    assert_eq!(live["writing"], json!([1234, 1234]));
    assert_eq!(live["clicks"][0], 165);
    assert!(live["stale"] == true);
    cache.at(&c, false, today + chrono::Duration::days(1))?;
    check()?;
    Ok(())
}
