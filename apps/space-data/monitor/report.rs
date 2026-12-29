//! Local-machine-only facts. Reading a report does not start sensors or a sync.
use super::{storage, Settings};
use crate::{db, devices};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

// This query is lazy, separate from the 16-second current-day refresh.
// Native rows only. A missing input day must not become a zero on the chart.
pub fn comparison(c: &Connection, scope: &str) -> Result<Value> {
    if !devices::includes_monitor(c, scope)? {
        return Ok(json!([]));
    }
    let mut q = c.prepare_cached(
        "SELECT m.day,
        json_extract(k.summary,'$.keyPresses'),json_extract(w.summary,'$.totalChars')
        FROM monitor_days m
        LEFT JOIN activity_days k ON k.day=m.day AND k.source='keystats'
        LEFT JOIN activity_days w ON w.day=m.day AND w.source='windinput'
        WHERE m.day<?1 AND m.up IS NOT NULL AND (k.day IS NOT NULL OR w.day IS NOT NULL)
        ORDER BY m.day",
    )?;
    let mut out = vec![];
    let mut rows = q.query([db::today()])?;
    while let Some(r) = rows.next()? {
        let keys = r.get::<_, u64>(1).ok();
        let chars = r.get::<_, u64>(2).ok();
        if keys.is_some() || chars.is_some() {
            out.push(json!({"date":r.get::<_,String>(0)?,"keys":keys,"chars":chars}));
        }
    }
    Ok(json!(out))
}

// activity_days contains native totals (other devices live in device_current).
// Limit the response to counts. Never expose app names, adapter names or words.
pub(crate) fn input(
    c: &Connection,
    day: &str,
    source: &str,
    field: &str,
    total: &str,
) -> Result<Value> {
    let raw: Option<String> = c
        .query_row(
            "SELECT summary FROM activity_days WHERE source=?1 AND day=?2",
            params![source, day],
            |r| r.get(0),
        )
        .optional()?;
    let Some(raw) = raw else {
        return Ok(Value::Null);
    };
    let v: Value = serde_json::from_str(&raw)?;
    let total = v[total].as_u64();
    let bins = v[field].as_array().filter(|a| {
        a.len() == 24
            && a.iter().all(Value::is_u64)
            && a.iter()
                .try_fold(0u64, |x, n| x.checked_add(n.as_u64()?))
                .is_some_and(|sum| total.is_none_or(|n| n == sum))
    });
    Ok(json!({"total":total,"hours":bins}))
}
fn hours(c: &Connection, day: &str) -> Result<Vec<Value>> {
    let mut bins = vec![Value::Null; 24];
    let mut q = c.prepare_cached("SELECT hour,up,down,ms,net_ms FROM monitor_hours WHERE day=?")?;
    let mut rows = q.query([day])?;
    while let Some(row) = rows.next()? {
        let ms: i64 = row.get(4)?;
        let (up, down): (i64, i64) = (row.get(1)?, row.get(2)?);
        bins[row.get::<_, usize>(0)?] = json!({"up":(ms>0).then_some(up),"down":(ms>0).then_some(down),
            "ms":row.get::<_,i64>(3)?,"netMs":ms,"metrics":{}});
    }
    let mut q =
        c.prepare_cached("SELECT hour,kind,ms,weighted/ms,peak FROM monitor_metrics WHERE day=?")?;
    let mut rows = q.query([day])?;
    while let Some(row) = rows.next()? {
        let h = row.get::<_, usize>(0)?;
        let name = row.get::<_, String>(1)?;
        bins[h]["metrics"][name] = json!({"ms":row.get::<_,i64>(2)?,"avg":row.get::<_,f64>(3)?,"peak":row.get::<_,f64>(4)?});
    }
    Ok(bins)
}
pub fn snapshot(
    c: &Connection,
    scope: &str,
    day: &str,
    since: i64,
    status: Value,
) -> Result<Value> {
    if !devices::includes_monitor(c, scope)? {
        return Ok(json!({"local":false}));
    }
    let revision = storage::revision(c)?;
    let delta = since > 0 && since <= revision;
    let mut days = vec![];
    if !delta || since != revision {
        let mut stmt=c.prepare_cached("SELECT day,up,down,ms,net_ms,historic FROM monitor_days WHERE revision>?1 ORDER BY day DESC")?;
        let mut rows = stmt.query([if delta { since } else { 0 }])?;
        while let Some(r) = rows.next()? {
            days.push(json!({"date":r.get::<_,String>(0)?,
               "up":r.get::<_,Option<i64>>(1)?,"down":r.get::<_,Option<i64>>(2)?,
               "ms":r.get::<_,i64>(3)?,"netMs":r.get::<_,i64>(4)?,"unassigned":r.get::<_,i64>(5)?}));
        }
    }
    let today = db::today();
    let selected = if day.is_empty() { &today } else { day };
    let (count, start, finish): (i64, Option<String>, Option<String>) = c.query_row(
        "SELECT count(*),min(day),max(day) FROM monitor_history WHERE source='trafficmonitor'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let limit = storage::get(c, "settings")?
        .map(|s| serde_json::from_str::<Settings>(&s))
        .transpose()?
        .filter(|s| s.enabled[0])
        .map(|s| i64::from(s.threshold[0]) * (if s.mb { 1 << 20 } else { 1 << 30 }));
    Ok(
        json!({"local":true,"enabled":storage::get(c,"enabled")?.as_deref()==Some("1"),"status":status,
        "revision":revision,"delta":delta,"today":today,"date":selected,"limit":limit,
        "updated":storage::get(c,"updated")?,"history":{"count":count,"start":start,"end":finish},
        "days":days,"hours":hours(c,selected)?,
        "keys":input(c,selected,"keystats","hourlyKeyPresses","keyPresses")?,
        "chars":input(c,selected,"windinput","hours","totalChars")?}),
    )
}
