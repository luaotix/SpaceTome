//! The only import is an explicit, offline handoff from a stopped SideMonitor.
//! Read the two disjoint sets (baseline, daily); the source's totals view and
//! the later TrafficMonitor file overlap them and must never be added again.
use super::{book::Pair, Settings};
use crate::{db, paths};
use anyhow::{ensure, Context, Result};
use chrono::{Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

fn installed(c: &Connection) -> Result<bool> {
    Ok(
        c.prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='monitor_meta'")?
            .exists([])?,
    )
}

pub fn ensure_schema(c: &mut Connection) -> Result<()> {
    if !installed(c)? {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.commit()?;
    }
    ensure!(
        get(c, "schema")?.as_deref() == Some("1"),
        "网络与硬件存储版本不兼容"
    );
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(include_str!("application.sql"))?;
    tx.commit()?;
    Ok(())
}
pub fn get(c: &Connection, k: &str) -> Result<Option<String>> {
    Ok(
        c.query_row("SELECT value FROM monitor_meta WHERE key=?1", [k], |r| {
            r.get(0)
        })
        .optional()?,
    )
}
pub fn set(c: &Connection, k: &str, v: &str) -> Result<()> {
    c.execute("INSERT INTO monitor_meta VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[k,v])?;
    Ok(())
}
pub fn revision(c: &Connection) -> Result<i64> {
    Ok(get(c, "revision")?.context("监控修订号缺失")?.parse()?)
}
pub fn bump(c: &Connection) -> Result<i64> {
    let rev = revision(c)?.checked_add(1).context("监控修订号溢出")?;
    set(c, "revision", &rev.to_string())?;
    Ok(rev)
}
pub fn verify(c: &Connection) -> Result<()> {
    if !installed(c)? {
        return Ok(());
    }
    ensure!(
        get(c, "schema")?.as_deref() == Some("1"),
        "监控存储版本异常"
    );
    let revision = revision(c)?;
    ensure!(revision>=0 && !c.prepare("SELECT 1 FROM monitor_days WHERE revision>?1 OR length(day)!=10 OR date(day,'+0 days') IS NOT day
        UNION ALL SELECT 1 FROM monitor_metrics m JOIN monitor_hours h USING(day,hour)
        WHERE m.ms>h.ms OR (m.kind IN ('upload','download') AND m.ms!=h.net_ms)
           OR m.weighted>m.peak*m.ms*1.0000001")?.exists([revision])?,"监控日期、时长或峰值异常");
    // Offline backups from before app measurement have neither table.
    let n:i64=c.query_row("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('monitor_apps','monitor_app_coverage')",[],|r|r.get(0))?;
    if n != 0 {
        ensure!(n==2 && !c.prepare("SELECT 1 FROM monitor_app_coverage a LEFT JOIN monitor_hours h USING(day,hour)
          WHERE h.ms IS NULL OR a.ms>h.ms OR a.ms<=0
          UNION ALL SELECT 1 FROM monitor_apps a LEFT JOIN monitor_app_coverage v USING(day,hour)
          WHERE v.ms IS NULL OR a.up<0 OR a.down<0 OR a.relay NOT IN (0,1)")?.exists([])?,"应用网络时长或流量异常");
    }
    if let Some(raw) = get(c, "settings")? {
        serde_json::from_str::<Settings>(&raw)?.validate()?;
    }
    if let Some(signature) = get(c, "import_check")? {
        ensure!(signature == check_history(c)?, "接管的每日流量校验失败");
    }
    Ok(())
}
fn check_history(c: &Connection) -> Result<String> {
    let mut sha = Sha256::new();
    let mut q=c.prepare("SELECT day,source,up,down FROM monitor_history WHERE source!='unplaced' ORDER BY day,source")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        sha.update(r.get::<_, String>(0)?);
        sha.update(r.get::<_, String>(1)?);
        sha.update(r.get::<_, i64>(2)?.to_le_bytes());
        sha.update(r.get::<_, i64>(3)?.to_le_bytes());
    }
    Ok(format!("{:x}", sha.finalize()))
}

fn parse(input: &str) -> Result<BTreeMap<String, Pair>> {
    let mut lines = input.trim_start_matches('\u{feff}').lines();
    let count = lines
        .next()
        .and_then(|s| s.trim().strip_prefix("lines: \""))
        .and_then(|s| s.strip_suffix('"'))
        .context("不认识的流量文件头")?
        .parse::<usize>()?;
    let mut map = BTreeMap::new();
    for s in lines {
        let (date, amount) = s.trim().split_once(' ').context("日期缺失")?;
        let day = NaiveDate::parse_from_str(date, "%Y/%m/%d")?;
        ensure!(day <= Local::now().date_naive(), "出现未来日期");
        let (a, b) = amount
            .split_once('/')
            .context("发现没有上下行明细的旧记录，已中止导入")?;
        let mut row = [a.parse::<i64>()?, b.parse::<i64>()?];
        for n in &mut row {
            ensure!((0..=i64::MAX / 1024).contains(n), "流量超出范围");
            *n *= 1024;
        }
        ensure!(
            map.insert(day.to_string(), row).is_none(),
            "源文件内有重复日期"
        );
    }
    ensure!(count == map.len() && count != 0, "记录数不符");
    Ok(map)
}

fn read_days(src: &Connection, sql: &str) -> Result<BTreeMap<String, Pair>> {
    let mut out = BTreeMap::new();
    let mut statement = src.prepare(sql)?;
    let mut rows = statement.query([])?;
    while let Some(r) = rows.next()? {
        let d: String = r.get(0)?;
        let pair: Pair = [r.get(1)?, r.get(2)?];
        ensure!(
            db::is_day(&d)
                && d <= db::today()
                && pair.iter().all(|v| *v >= 0)
                && out.insert(d, pair).is_none(),
            "来源日期或流量无效"
        );
    }
    Ok(out)
}

/// Only called for a new, unpublished desktop database. A fresh monitor
/// starts from defaults without a simulated handoff or an invented history.
pub(crate) fn start_empty(db: &mut Connection) -> Result<()> {
    ensure!(!installed(db)?, "已存在机况资料，不能重新初始化");
    ensure_schema(db)?;
    set(db, "enabled", "1")?;
    verify(db)
}

pub fn import(profile: &Path, data: &Path) -> Result<()> {
    let dir = paths::at(profile, &["Sources", "SideMonitor"])?;
    let file = paths::database(&dir, "traffic.sqlite3")?;
    for suffix in ["-wal", "-shm", "-journal"] {
        ensure!(
            !dir.join(format!("traffic.sqlite3{suffix}")).try_exists()?,
            "请先正常关闭独立监控"
        );
    }
    let raw = paths::read(
        &paths::at(&dir, &["Import", "history_traffic.dat"])?,
        8 * 1024 * 1024,
    )?;
    let original = parse(paths::text(&raw)?)?;
    // Hold a shared-read handle throughout. Decline a writer or a different snapshot.
    let _lock =
        std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 1)
            .open(&file)?;
    let bytes = paths::read(&file, 32 * 1024 * 1024)?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let src = db::open(&file, false, false)?;
    ensure!(
        src.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok",
        "独立监控库损坏"
    );
    let meta = |name: &str| -> Result<Option<String>> {
        Ok(src
            .query_row("SELECT v FROM meta WHERE k=?1", [name], |r| r.get(0))
            .optional()?)
    };
    let stamp = meta("import")?.context("缺少交接时间")?;
    let first = chrono::DateTime::parse_from_rfc3339(&stamp)?
        .date_naive()
        .to_string();
    let settings = meta("settings")?.context("缺少设置")?;
    serde_json::from_str::<Settings>(&settings)?.validate()?;
    let baseline = read_days(&src, "SELECT day,up,down FROM baseline")?;
    let daily = read_days(&src, "SELECT day,up,down FROM daily")?;
    ensure!(
        baseline == original
            && baseline.keys().all(|d| d <= &first)
            && daily.keys().all(|d| d >= &first),
        "原始历史或交接日期不一致"
    );
    let sum = baseline
        .values()
        .chain(daily.values())
        .flatten()
        .map(|n| *n as i128)
        .sum::<i128>();
    ensure!(sum <= i128::from(1i64 << 53) - 1, "流量超出精确统计范围");
    let mut db = db::open(&paths::database(data, "SpaceData.db")?, true, false)?;
    db::check(&db, 4)?;
    ensure_schema(&mut db)?;
    let t = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(old) = get(&t, "import_hash")? {
        ensure!(old == hash, "已接管另一份监控历史，拒绝重复叠加");
        return verify(&t);
    }
    ensure!(
        revision(&t)? == 0 && !t.prepare("SELECT 1 FROM monitor_days")?.exists([])?,
        "已经开始监控，拒绝覆盖"
    );
    let rev = bump(&t)?;
    for (source, rows) in [("trafficmonitor", &baseline), ("standalone", &daily)] {
        let mut insert = t.prepare("INSERT INTO monitor_history VALUES(?1,?2,?3,?4,?5)")?;
        for (date, [up, down]) in rows {
            insert.execute(params![date, source, up, down, rev])?;
        }
    }
    set(&t, "settings", &settings)?;
    if let Some(day) = meta("notified")? {
        ensure!(db::is_day(&day), "提醒日期不合法");
        set(&t, "notified", &day)?;
    }
    set(&t, "handoff", &stamp)?;
    set(&t, "import_hash", &hash)?;
    set(&t, "import_check", &check_history(&t)?)?;
    set(&t, "imported", &db::stamp())?;
    set(&t, "enabled", "1")?;
    verify(&t)?;
    t.commit()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_partial_or_ambiguous() {
        for s in [
            "lines: \"2\"\n2025/01/01 2/3",
            "lines: \"1\"\n2025/01/01 3",
            "lines: \"2\"\n2025/01/01 1/2\n2025/01/01 2/4",
            "lines: \"1\"\n2025/02/30 1/1",
        ] {
            assert!(parse(s).is_err())
        }
    }
}
