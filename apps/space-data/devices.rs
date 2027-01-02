//! Optional device history. Local acquisition stays in the original v4 tables.
//! The only objects exchanged are normalized daily or weekly statistical rows.
use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
#[path = "devices/combine.rs"]
mod combine;
#[path = "devices/exchange.rs"]
mod exchange;
#[path = "devices/maintenance.rs"]
mod operations;
#[path = "devices/records.rs"]
mod records;
#[path = "devices/runtime.rs"]
mod runtime;
pub(crate) use runtime::clipboard_cleaned;
#[path = "devices/view.rs"]
pub(super) mod view;
#[path = "devices/window.rs"]
mod window;
pub use view::{keyboard, provenance, snapshot, source, terms, writing};
#[path = "devices/inspect.rs"]
mod inspect;
pub use inspect::check_wind;
pub use operations::command;
pub(crate) use operations::init_host;
pub use space_core::jilu::FORMAT;
use space_core::jilu::{
    digest, field, hash, valid_hex, valid_label, Device, CLIPBOARD, DAY, END, HIST, KB, KINDS, MAX,
    SPACE, START, TOTAL, WEEK, WIND, WORDS, WRITING,
};
pub use window::open;
pub(crate) mod recovery;
type Key = (String, String);
type Rows = BTreeMap<Key, Value>;
fn offset() -> String {
    chrono::Local::now().format("%:z").to_string()
}
fn title(kind: &str) -> &'static str {
    match kind {
        KB => "键鼠",
        SPACE => "空格",
        CLIPBOARD => "剪贴板统计",
        WIND => "清风月报",
        WORDS => "词频",
        DAY => "写作日记录",
        WEEK => "写作周报",
        TOTAL => "写作累计",
        HIST => "写作历史",
        _ => "未知",
    }
}
fn zone_for(day: &str, local: bool) -> String {
    if local && day == db::today() {
        offset()
    } else {
        String::new()
    }
}

fn new_device(label: &str, edition: &str, origin: &str) -> Result<Device> {
    Ok(Device {
        id: random_id()?,
        label: label.into(),
        edition: edition.into(),
        origin: origin.into(),
    })
}
fn save_device(device: &Device, c: &Connection) -> Result<()> {
    ensure!(
        valid_hex(&device.id, 32)
            && device.edition == space_core::EDITION
            && matches!(
                device.origin.as_str(),
                "history" | "local" | "legacy" | "branch"
            )
            && valid_label(&device.label),
        "设备资料异常"
    );
    c.execute(
        "INSERT OR IGNORE INTO device_info VALUES(?,?,?,?)",
        params![device.id, device.label, device.edition, device.origin],
    )?;
    let valid: bool = c.query_row(
        "SELECT edition=?2 AND origin=?3 FROM device_info WHERE id=?1",
        params![device.id, device.edition, device.origin],
        |r| r.get(0),
    )?;
    ensure!(valid, "同一设备编号的资料类型不一致");
    Ok(())
}

struct Workspace {
    primary: bool,
    family: String,
    local: String,
    anchor: String,
    started: String,
    epoch: i64,
    last_import: String,
    devices: BTreeMap<String, Device>,
}
// Monitor readings belong to this installation, never to an imported device.
pub(super) fn includes_monitor(c: &Connection, scope: &str) -> Result<bool> {
    Ok(scope.is_empty() || Workspace::get(c)?.is_some_and(|w| w.local == scope))
}
/// Run once under the daily service's exclusive lease before collection.
/// The same unused starter profile can be given to two computers without
/// making their later counters share a device identity.
pub(crate) fn activate_pending(c: &mut Connection) -> Result<()> {
    if c.prepare("SELECT 1 FROM app_state WHERE key='device_first_use'")?
        .exists([])?
    {
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        runtime::activate(&tx, false)?;
        changed(&tx, false)?;
        tx.commit()?;
    }
    Ok(())
}
pub(super) fn check_identity(c: &Connection) -> Result<()> {
    Workspace::require(c).map(|_| ())
}
pub(super) fn enabled(c: &Connection) -> Result<bool> {
    Ok(c.prepare_cached(
        "SELECT 1 FROM sqlite_schema WHERE type='table' AND name='device_workspace'",
    )?
    .exists([])?)
}
impl Workspace {
    fn get(c: &Connection) -> Result<Option<Self>> {
        if !enabled(c)? {
            return Ok(None);
        }
        let (format,family,local,anchor,started,epoch,last_import):(i64,String,String,String,String,i64,String)=c.query_row(
          "SELECT format,family,local,anchor,started,epoch,last_import FROM device_workspace WHERE single=1",[],
          |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))?;
        ensure!(format == FORMAT, "设备数据格式不兼容");
        let mut devices = BTreeMap::new();
        let mut q = c.prepare("SELECT id,label,edition,origin FROM device_info")?;
        for row in q.query_map([], |r| {
            Ok(Device {
                id: r.get(0)?,
                label: r.get(1)?,
                edition: r.get(2)?,
                origin: r.get(3)?,
            })
        })? {
            let d = row?;
            devices.insert(d.id.clone(), d);
        }
        ensure!(
            devices.contains_key(&local) && devices.contains_key(&anchor) && valid_hex(&family, 32),
            "设备标识缺失"
        );
        let primary = !c
            .prepare_cached("SELECT 1 FROM app_state WHERE key='device_replica'")?
            .exists([])?;
        Ok(Some(Self {
            primary,
            family,
            local,
            anchor,
            started,
            epoch,
            last_import,
            devices,
        }))
    }
    fn require(c: &Connection) -> Result<Self> {
        Self::get(c)?.context("尚未初始化设备资料")
    }
    fn host(&self) -> bool {
        self.primary && self.devices[&self.local].origin == "local"
    }
    fn metadata(c: &Connection) -> Result<Value> {
        let s: String = c.query_row("SELECT metadata FROM device_workspace", [], |r| r.get(0))?;
        Ok(serde_json::from_str(&s)?)
    }
    fn anchor_hashes(&self, c: &Connection) -> Result<BTreeMap<Key, String>> {
        let mut q = c.prepare("SELECT kind,day,digest FROM device_current WHERE owner=?")?;
        let map = q
            .query_map([&self.anchor], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(map)
    }
}

pub fn capture(c: &Connection, b: &space_core::stats::Batch) -> Result<()> {
    if enabled(c)? {
        let zone = if b.zone.is_empty() {
            zone_for(&b.day, true)
        } else {
            ensure!(space_core::jilu::valid_zone(&b.zone), "采集时区无效");
            b.zone.clone()
        };
        c.execute("INSERT INTO device_capture VALUES(?,?,?,?) ON CONFLICT(day) DO UPDATE SET
          kps=max(kps,excluded.kps),cps=max(cps,excluded.cps),
          zone=CASE WHEN zone='' THEN excluded.zone WHEN zone=excluded.zone OR excluded.zone='' THEN zone ELSE 'mixed' END",
          params![b.day,zone,b.peak_kps,b.peak_cps])?;
    }
    Ok(())
}

fn begin_batch(c: &Connection, token: &str, op: &str, description: &Value) -> Result<i64> {
    c.execute(
        "INSERT INTO device_batches(token,operation,stamp,description) VALUES(?,?,?,?)",
        params![token, op, db::stamp(), description.to_string()],
    )?;
    Ok(c.last_insert_rowid())
}
fn changed(c: &Connection, imported: bool) -> Result<()> {
    // Recompute the read-only side once per migration transaction, never
    // on the input path. A copied device's local-id row is its deduction.
    c.execute_batch("DELETE FROM device_action_totals;
        INSERT INTO device_action_totals
        SELECT d.owner, a.value->>'id', sum(a.value->>'left'), sum(a.value->>'right')
        FROM (SELECT owner,body FROM device_current WHERE kind='space'
          UNION ALL SELECT w.local,b.body FROM device_branch_base b CROSS JOIN device_workspace w WHERE b.kind='space') d
        CROSS JOIN json_each(d.body,'$.actions') a GROUP BY d.owner,a.value->>'id';")?;
    // Invalidate incremental clients on imports and undo, including removals.
    for name in [KB, SPACE, WIND, "writing"] {
        let ver = db::rev(c, name, true)?;
        c.execute(
            "INSERT OR REPLACE INTO app_state VALUES(?,?)",
            params![format!("device_reset_{name}"), ver.to_string()],
        )?;
    }
    c.execute("UPDATE device_workspace SET epoch=epoch+1,last_import=CASE WHEN ? THEN ? ELSE last_import END",params![imported,db::stamp()])?;
    Ok(())
}
pub fn since(c: &Connection, name: &str, since: i64) -> Result<i64> {
    if since <= 0 {
        return Ok(0);
    }
    let reset: Option<i64> = c
        .query_row(
            "SELECT cast(value AS integer) FROM app_state WHERE key=?",
            [format!("device_reset_{name}")],
            |r| r.get(0),
        )
        .optional()?;
    Ok(if reset.is_some_and(|v| v > since) {
        0
    } else {
        since
    })
}
pub fn backup_marker(c: &Connection) -> Result<i64> {
    if !enabled(c)? {
        return Ok(0);
    }
    Ok(c.query_row("SELECT epoch FROM device_workspace", [], |r| r.get(0))?)
}
pub fn verify(c: &Connection) -> Result<()> {
    operations::verify(c)
}
