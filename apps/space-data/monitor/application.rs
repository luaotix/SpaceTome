//! Local-only projections for the native window and 迹录. Never store PIDs,
//! image paths, endpoints or individual samples.
use crate::devices;
use anyhow::{ensure, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use space_monitor_core::{
    apps::{Counts, Interval},
    book::Hour,
};

pub(super) fn write(c: &Connection, day: &str, hour: u32, h: &Hour) -> Result<()> {
    let apps = &h.apps;
    ensure!((0..=h.ms).contains(&apps.ms), "应用网络采样时间异常");
    if apps.ms == 0 {
        ensure!(apps.totals.is_empty(), "应用网络缺少采样时间");
        return Ok(());
    }
    c.execute(
        "INSERT INTO monitor_app_coverage(day,hour,ms) VALUES(?1,?2,?3)
            ON CONFLICT(day,hour) DO UPDATE SET ms=ms+excluded.ms",
        params![day, hour, apps.ms],
    )?;
    let mut stmt = c.prepare_cached(
        "INSERT INTO monitor_apps(day,hour,app,name,relay,up,down) VALUES(?1,?2,?3,?4,?5,?6,?7)
        ON CONFLICT(day,hour,app) DO UPDATE SET up=up+excluded.up,down=down+excluded.down,
        name=excluded.name,relay=excluded.relay",
    )?;
    for (id, v) in &apps.totals {
        ensure!(!v.name.chars().any(char::is_control), "应用名称异常");
        stmt.execute(params![
            day, hour, id, v.name, v.relay, v.bytes[0], v.bytes[1]
        ])?;
    }
    Ok(())
}

pub(super) fn load(c: &Connection, day: &str) -> Result<Interval> {
    let ms = c.query_row(
        "SELECT coalesce(sum(ms),0) FROM monitor_app_coverage WHERE day=?",
        [day],
        |r| r.get(0),
    )?;
    let mut stmt=c.prepare_cached("SELECT app,min(name),max(relay),sum(up),sum(down) FROM monitor_apps WHERE day=? GROUP BY app")?;
    let totals = stmt
        .query_map([day], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Counts {
                    name: r.get(1)?,
                    relay: r.get(2)?,
                    bytes: [r.get(3)?, r.get(4)?],
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Interval { ms, totals })
}

pub fn report(c: &Connection, scope: &str, start: &str, end: &str, months: bool) -> Result<Value> {
    if !devices::includes_monitor(c, scope)? {
        return Ok(json!({"local":false}));
    }
    let first: Option<String> =
        c.query_row("SELECT min(day) FROM monitor_app_coverage", [], |r| {
            r.get(0)
        })?;
    // The local HTTP response is loopback traffic too. Avoid sending
    // hundreds of daily records per app to display a 12-column chart.
    let bucket = if months {
        "substr(day,1,7)"
    } else if start == end {
        "printf('%02d',hour)"
    } else {
        "day"
    };
    let mut coverage = Vec::new();
    let mut q = c.prepare_cached(&format!(
        "SELECT {bucket},sum(ms) FROM monitor_app_coverage
        WHERE day BETWEEN ?1 AND ?2 GROUP BY 1 ORDER BY 1"
    ))?;
    let mut records = q.query([start, end])?;
    while let Some(r) = records.next()? {
        coverage.push(json!([r.get::<_, String>(0)?, r.get::<_, i64>(1)?]));
    }
    let mut items = Vec::new();
    let mut q = c.prepare_cached(&format!(
        "SELECT {bucket},app,min(name),max(relay),sum(up),sum(down) FROM monitor_apps
        WHERE day BETWEEN ?1 AND ?2 GROUP BY 1,2 ORDER BY 1,2"
    ))?;
    let mut records = q.query([start, end])?;
    while let Some(r) = records.next()? {
        items.push(json!({"bucket":r.get::<_,String>(0)?,"id":r.get::<_,String>(1)?,
            "name":r.get::<_,String>(2)?,"relay":r.get::<_,bool>(3)?,"up":r.get::<_,i64>(4)?,"down":r.get::<_,i64>(5)?}));
    }
    Ok(
        json!({"local":true,"start":start,"end":end,"first":first,"coverage":coverage,"items":items}),
    )
}
