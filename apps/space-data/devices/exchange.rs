//! .jilu v1 is a bounded, checksummed gzip stream, not a database or ZIP of
//! executable files. Date records carry their own ancestry, not a file cursor.
use super::*;
use flate2::{bufread::GzDecoder, write::GzEncoder, Compression};
use std::io::{Read, Write};
const MAGIC: &[u8] = b"JILU\x01\r\n";
const LIMIT: u64 = 256 * 1024 * 1024;

pub(super) use space_core::jilu::{range, Item, Package, Stream};
pub(super) fn insert(
    item: &Item,
    c: &Connection,
    batch: i64,
    owner: &str,
    reason: &str,
) -> Result<()> {
    // For copied WindInput data the wire contains a digest only. Resolve
    // it against this family's frozen anchor, never copy the sender's
    // entire pre-installation word history back over the wire.
    if item.value.is_null() {
        let count=c.execute("INSERT INTO device_rows(batch,owner,kind,day,zone,digest,ancestors,base,body,summary,quarantine)
                SELECT ?1,?2,kind,day,?3,digest,?4,?5,body,summary,?6 FROM device_current
                WHERE owner=(SELECT anchor FROM device_workspace) AND kind=?7 AND day=?8 AND digest=?5",
                params![batch,owner,item.zone,serde_json::to_string(&item.ancestors)?,item.base,reason,item.kind,item.day])?;
        ensure!(count == 1, "无法核对共同历史，未写入数据");
        return Ok(());
    }
    let summary = records::compact(&item.kind, &item.value);
    c.execute("INSERT INTO device_rows(batch,owner,kind,day,zone,digest,ancestors,base,body,summary,quarantine)
        VALUES(?,?,?,?,?,?,?,?,?,?,?)",params![batch,owner,item.kind,item.day,item.zone,item.digest,
        serde_json::to_string(&item.ancestors)?,item.base,item.value.to_string(),summary.to_string(),reason])?;
    Ok(())
}
pub(super) fn new_package(w: &Workspace, lo: &str, hi: &str) -> Result<Package> {
    range(lo, hi)?;
    Ok(Package {
        format: FORMAT,
        family: w.family.clone(),
        token: random_id()?,
        created: db::stamp(),
        zone: offset(),
        from: lo.into(),
        to: hi.into(),
        streams: vec![],
    })
}
pub(super) fn write(pack: &Package, file: &Path) -> Result<()> {
    pack.validate()?;
    ensure!(
        file.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jilu"))
            && !file.try_exists()?,
        "请指定一个新的 .jilu 文件"
    );
    let folder = file.parent().context("请选择导出位置")?;
    for dir in folder.ancestors() {
        space_storage::checked_dir(dir)?;
    }
    let tmp = folder.join(format!(".{}.partial", random_id()?));
    let raw = serde_json::to_vec(pack)?;
    ensure!(raw.len() as u64 <= LIMIT, "迁移文件较大，请分日期导出");
    let mut encoded = GzEncoder::new(Vec::new(), Compression::new(4));
    encoded.write_all(&raw)?;
    let blob = encoded.finish()?;
    operations::space_required(folder, (blob.len() + MAGIC.len() + 32) as u64)?;
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)?;
    let result = (|| {
        f.write_all(MAGIC)?;
        f.write_all(&Sha256::digest(&blob))?;
        f.write_all(&blob)?;
        f.sync_all()?;
        drop(f);
        let verify = read(&tmp)?;
        ensure!(verify.token == pack.token, "写入后校验失败");
        db::install_new(&tmp, file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub(super) fn read(file: &Path) -> Result<Package> {
    space_storage::check_file(file)?;
    let bytes = paths::read(file, LIMIT)?;
    let head = MAGIC.len() + 32;
    ensure!(
        bytes.len() > head && bytes.starts_with(MAGIC),
        "迁移文件不完整或版本不支持"
    );
    let blob = &bytes[head..];
    ensure!(
        Sha256::digest(blob)[..] == bytes[MAGIC.len()..head],
        "迁移文件校验失败，请重新复制"
    );
    let mut raw = Vec::new();
    let mut decoder = GzDecoder::new(blob);
    (&mut decoder).take(LIMIT + 1).read_to_end(&mut raw)?;
    ensure!(
        raw.len() as u64 <= LIMIT && decoder.into_inner().is_empty(),
        "文件过大或存在尾随数据"
    );
    let p: Package = serde_json::from_value(strict::parse(&raw, 22)?)?;
    p.validate()?;
    Ok(p)
}

fn owned(
    c: &Connection,
    w: &Workspace,
    lo: &str,
    hi: &str,
    native: Rows,
) -> Result<Vec<(Device, Rows)>> {
    let mut shared = Vec::new();
    if !w.host() && w.devices[&w.local].origin == "local" {
        let hashes = w.anchor_hashes(c)?;
        for (key, value) in &native {
            if matches!(key.0.as_str(), WIND | WORDS)
                && hashes.get(key).is_some_and(|h| *h == digest(&key.0, value))
            {
                shared.push(key.clone());
            }
        }
    }
    let mut own = records::own(c, w, native)?;
    for key in shared {
        own.insert(key, Value::Null);
    }
    let mut result = vec![(w.devices[&w.local].clone(), own)];
    if w.devices[&w.local].origin == "branch" {
        return Ok(result);
    }
    // Only the original owner may forward previously adopted records.
    let mut q=c.prepare("SELECT DISTINCT owner FROM device_rows r JOIN device_batches b ON r.batch=b.id WHERE b.operation='legacy' AND b.undone IS NULL")?;
    for id in q.query_map([], |r| r.get::<_, String>(0))? {
        let id = id?;
        let mut rows = Rows::new();
        for kind in KINDS {
            rows.extend(records::raw_rows(c, &id, kind, lo, hi, false)?);
        }
        result.push((w.devices[&id].clone(), rows));
    }
    Ok(result)
}
pub fn export(c: &Connection, data: &Path, lo: &str, hi: &str, save: bool) -> Result<Package> {
    let w = Workspace::require(c)?;
    let mut p = new_package(&w, lo, hi)?;
    let anchors = w.anchor_hashes(c)?;
    let local = records::local(c, data, lo, hi)?;
    let mut history = c.prepare(
        "SELECT digest FROM device_sent WHERE owner=? AND kind=? AND day=? ORDER BY version",
    )?;
    for (device, rows) in owned(c, &w, lo, hi, local)? {
        let mut list = vec![];
        for (key, body) in rows {
            let (kind, date) = (&key.0, &key.1);
            let mut item = Item::new(
                kind,
                date,
                body,
                anchors.get(&key).map_or("", String::as_str),
            );
            if item.value.is_null() {
                item.digest.clone_from(&item.base);
            }
            if device.origin == "legacy" {
                // Never infer a different device's timezone or writing baseline
                // from this computer's current input and installation.
                (item.zone, item.base) = c.query_row(
                    "SELECT zone,base FROM device_current WHERE owner=? AND kind=? AND day=?",
                    params![device.id, kind, date],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
            } else if matches!(kind.as_str(), KB | SPACE | CLIPBOARD) {
                item.zone = c
                    .query_row("SELECT zone FROM device_capture WHERE day=?", [date], |r| {
                        r.get(0)
                    })
                    .optional()?
                    .unwrap_or_default();
            }
            let mut versions = history
                .query_map(params![device.id, kind, date], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if versions.last() == Some(&item.digest) {
                versions.pop();
            } else if save {
                c.execute(
                    "INSERT INTO device_sent VALUES(?,?,?,?,?)",
                    params![device.id, kind, date, versions.len() + 1, item.digest],
                )?;
            }
            item.ancestors = versions;
            list.push(item);
        }
        if !list.is_empty() {
            let wind_peak = if device.id == w.local
                && lo == START
                && hi == END
                && list.iter().any(|r| r.kind == WIND)
            {
                let n = facts::meta(c, WIND)?["meta"]["max_speed"].as_f64();
                let old = Workspace::metadata(c)?[WIND]["meta"]["max_speed"].as_f64();
                n.filter(|v| !w.host() || old.is_none_or(|x| *v > x))
            } else {
                None
            };
            p.streams.push(Stream {
                device,
                rows: list,
                wind_peak,
            });
        }
    }
    if !p.streams.is_empty() {
        p.validate()?;
    }
    Ok(p)
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    new_days: BTreeSet<String>,
    overlap: BTreeSet<String>,
    unchanged: BTreeSet<String>,
    revised: BTreeSet<String>,
    days: BTreeSet<String>,
    counts: BTreeMap<String, i64>,
    keys: i64,
    clicks: i64,
    spaces: i64,
    actions: i64,
    quarantined: i64,
    shared_references: i64,
    applied: i64,
    skipped: i64,
    details: Vec<Value>,
    warnings: BTreeSet<String>,
}
fn n(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap_or(0)
}
impl Summary {
    fn tally(&mut self, kind: &str, v: &Value, sign: i64) -> Result<()> {
        let add = |dst: &mut i64, key: &str| -> Result<()> {
            let value = n(v, key).checked_mul(sign).context("预览值超出范围")?;
            *dst = dst.checked_add(value).context("预览合计超出范围")?;
            Ok(())
        };
        if kind == KB {
            add(&mut self.keys, "keyPresses")?;
            for k in [
                "leftClicks",
                "rightClicks",
                "middleClicks",
                "sideBackClicks",
                "sideForwardClicks",
            ] {
                add(&mut self.clicks, k)?;
            }
        } else if kind == SPACE {
            for k in ["left", "right"] {
                add(&mut self.spaces, k)?;
            }
            for k in ["leftCombo", "rightCombo"] {
                add(&mut self.actions, k)?;
            }
        }
        Ok(())
    }
}
pub fn describe(pack: &Package) -> Result<Value> {
    let mut s = Summary::default();
    for stream in &pack.streams {
        for r in &stream.rows {
            s.days.insert(r.day.clone());
            s.tally(&r.kind, &r.value, 1)?;
            if r.value.is_null() {
                s.shared_references += 1;
            } else {
                *s.counts.entry(title(&r.kind).into()).or_default() += 1;
            }
            if r.day > db::today() {
                s.warnings.insert("含未来日期，接收时需要确认".into());
            }
        }
    }
    let mut result = serde_json::to_value(s)?;
    result["owners"] = json!(pack
        .streams
        .iter()
        .map(|s| &s.device.label)
        .collect::<Vec<_>>());
    Ok(result)
}

enum Arrival {
    First,
    Same,
    Older,
    Update,
    Fork,
}
fn compare(item: &Item, prior: &[String]) -> Arrival {
    if prior.is_empty() {
        return Arrival::First;
    }
    let incoming = item.ancestors.iter().chain(std::iter::once(&item.digest));
    if incoming.zip(prior).any(|(a, b)| a != b) {
        return Arrival::Fork;
    }
    match (item.ancestors.len() + 1).cmp(&prior.len()) {
        std::cmp::Ordering::Equal => Arrival::Same,
        std::cmp::Ordering::Less => Arrival::Older,
        std::cmp::Ordering::Greater => Arrival::Update,
    }
}
fn known(c: &Connection, id: &str, item: &Item) -> Result<Vec<String>> {
    let raw:Option<(String,String)>=c.query_row("SELECT ancestors,digest FROM device_rows WHERE owner=? AND kind=? AND day=? AND quarantine='' ORDER BY id DESC LIMIT 1",
      params![id,item.kind,item.day],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let Some((s, d)) = raw else {
        return Ok(Vec::new());
    };
    let mut v: Vec<String> = serde_json::from_str(&s)?;
    v.push(d);
    Ok(v)
}

pub fn apply(c: &Connection, data: &Path, p: &Package) -> Result<Value> {
    let w = Workspace::require(c)?;
    p.validate()?;
    ensure!(p.family == w.family, "迁移文件与本机不属于同一资料组");
    let op = "import";
    let prior:Option<(i64,bool,String)>=c.query_row("SELECT id,undone IS NOT NULL,description FROM device_batches WHERE operation=? AND token=?",
        [op,&p.token],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    let signature = hash(serde_json::to_vec(p)?);
    if let Some((id, reverted, desc)) = prior {
        ensure!(
            serde_json::from_str::<Value>(&desc)?["fileHash"] == signature,
            "同批次文件内容发生变化，已拒绝导入"
        );
        return Ok(
            json!({"duplicate":true,"batch":id,"undone":reverted,"applied":0,"keys":0,"clicks":0,"spaces":0,"actions":0}),
        );
    }
    let estimate = p
        .streams
        .iter()
        .flat_map(|s| s.rows.iter())
        .map(|item| item.value.to_string().len() as u64 + 512)
        .sum::<u64>();
    operations::space_required(data, 4 * estimate + 1024 * 1024)?;
    let batch = begin_batch(c, &p.token, op, &json!({}))?;
    let mut summary = Summary::default();
    let mut existing = BTreeSet::new();
    let mut q=c.prepare("SELECT day FROM activity_days UNION SELECT day FROM space_days UNION SELECT day FROM writing_days UNION SELECT day FROM device_current")?;
    for day in q.query_map([], |r| r.get::<_, String>(0))? {
        existing.insert(day?);
    }
    if clipboard_stats::exists(c)? {
        for row in c
            .prepare("SELECT day FROM clipboard_days")?
            .query_map([], |r| r.get::<_, String>(0))?
        {
            existing.insert(row?);
        }
    }
    let today = db::today();
    let mut touched = BTreeSet::new();
    let mut overlap_flags = BTreeSet::new();
    for stream in &p.streams {
        let id = &stream.device.id;
        ensure!(
            id != &w.local && id != &w.anchor,
            "拒绝导入本机或初始化历史"
        );
        save_device(&stream.device, c)?;
        let mut applied_wind = false;
        for r in &stream.rows {
            let day = &r.day;
            summary.days.insert(day.clone());
            if r.value.is_null() {
                summary.shared_references += 1;
            } else {
                *summary.counts.entry(title(&r.kind).into()).or_default() += 1;
            }
            let version = known(c, id, r)?;
            // Previously quarantined revisions (also ignored or undone)
            // must not become new prompts just because the file token changed.
            let quarantined=c.prepare_cached("SELECT 1 FROM device_rows WHERE owner=? AND kind=? AND day=? AND digest=? AND ancestors=? AND quarantine<>'' LIMIT 1")?
                .exists(params![id,r.kind,day,r.digest,serde_json::to_string(&r.ancestors)?])?;
            if quarantined {
                summary.skipped += 1;
                summary
                    .details
                    .push(json!([day, title(&r.kind), "已有待查或处理记录"]));
                continue;
            }
            let mut reason = String::new();
            let mut action = if r.value.is_null() {
                "共同历史（仅比对摘要）"
            } else {
                "新增"
            };
            match compare(r, &version) {
                Arrival::Same | Arrival::Older => {
                    summary.skipped += 1;
                    summary
                        .details
                        .push(json!([day, title(&r.kind), "重复或旧版本"]));
                    continue;
                }
                Arrival::First => {}
                Arrival::Update => {
                    summary.revised.insert(day.clone());
                    action = "修订";
                }
                Arrival::Fork => reason = "版本分叉".to_string(),
            }
            if day > &today {
                reason = "未来日期".to_string();
            }
            if !r.zone.is_empty() && r.zone != offset() {
                summary.warnings.insert(format!(
                    "采集时区 {} 与本机当前时区不同，保持原日期",
                    r.zone
                ));
            }
            if !reason.is_empty() {
                summary.quarantined += 1;
                summary.details.push(json!([day, title(&r.kind), reason]));
            } else {
                if let Some(old) = records::current(c, id, &r.kind, day)? {
                    summary.tally(&r.kind, &old, -1)?;
                }
                summary.tally(&r.kind, &r.value, 1)?;
                if existing.contains(day) {
                    overlap_flags.insert(day.clone());
                }
                touched.insert(day.clone());
                applied_wind |= r.kind == WIND;
                summary.applied += 1;
                summary.details.push(json!([day, title(&r.kind), action]));
            }
            insert(r, c, batch, id, &reason)?;
        }
        if let Some(value) = stream.wind_peak.filter(|_| applied_wind) {
            c.execute(
                "INSERT INTO device_wind_peaks VALUES(?,?,?)",
                params![id, batch, value],
            )?;
        }
    }
    for d in &summary.days {
        if !touched.contains(d) {
            summary.unchanged.insert(d.clone());
        } else if !summary.revised.contains(d) {
            if overlap_flags.contains(d) {
                summary.overlap.insert(d.clone());
            } else {
                summary.new_days.insert(d.clone());
            }
        }
    }
    let mut v = serde_json::to_value(summary)?;
    v["batch"] = json!(batch);
    v["fileHash"] = json!(signature);
    v["owners"] = json!(p
        .streams
        .iter()
        .map(|s| &s.device.label)
        .collect::<Vec<_>>());
    v["created"] = json!(p.created);
    if !p.zone.is_empty() && p.zone != offset() {
        v["timeZoneWarning"] = json!(p.zone);
    }
    if v["applied"] != 0 || v["quarantined"] != 0 {
        let (status, _) = view::conflicts(c, data)?;
        v["conflicts"] = json!(status);
        changed(c, true)?;
    } else {
        v["duplicate"] = json!(true);
    }
    let mut stored = v.clone();
    stored.as_object_mut().unwrap().remove("conflicts");
    c.execute(
        "UPDATE device_batches SET description=? WHERE id=?",
        params![stored.to_string(), batch],
    )?;
    Ok(v)
}
pub fn undo(c: &Connection, id: i64) -> Result<()> {
    let n=c.execute("UPDATE device_batches SET undone=? WHERE id=? AND undone IS NULL AND operation IN ('import','resolve','legacy')",
        params![db::stamp(),id])?;
    ensure!(n == 1, "批次不可撤销或已撤销");
    // A manually accepted fork is a revision in the resolution batch.
    // Undo its parent import together with those decisions, never the daily
    // records written by local acquisition since the import.
    c.execute("UPDATE device_batches SET undone=? WHERE operation='resolve' AND undone IS NULL AND id IN (
      SELECT t.batch FROM device_choices t JOIN device_rows r ON t.signature='row-'||r.id WHERE r.batch=? AND r.quarantine<>''
    )",params![db::stamp(),id])?;
    changed(c, false)
}
pub fn journal(c: &Connection) -> Result<Value> {
    let mut q=c.prepare("SELECT id,operation,stamp,undone,description FROM device_batches WHERE operation!='seed' ORDER BY id DESC")?;
    let mut rows = q.query([])?;
    let mut list = vec![];
    while let Some(r) = rows.next()? {
        list.push(json!({"id":r.get::<_,i64>(0)?,"operation":r.get::<_,String>(1)?,
          "at":r.get::<_,String>(2)?,"undone":r.get::<_,Option<String>>(3)?,"info":serde_json::from_str::<Value>(&r.get::<_,String>(4)?)?}));
    }
    Ok(Value::Array(list))
}
