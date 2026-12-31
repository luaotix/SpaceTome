use super::*;
use db::{is_day, rev, stamp};
use sha2::{Digest, Sha256};
use space_core::jilu::MAX;
use space_core::stats::{Batch, Counts};

// A batch holds at most one day of input. Leave ample headroom for
// multiple checkpoints even on systems receiving synthetic key repeats.
const BATCH_LIMIT: i64 = i32::MAX as i64;

fn total(a: i64, b: i64) -> Result<i64> {
    a.checked_add(b)
        .filter(|n| (0..=MAX).contains(n))
        .context("计数超出范围")
}

fn sum<'a>(items: impl IntoIterator<Item = &'a i64>) -> Result<i64> {
    items.into_iter().try_fold(0i64, |a, &b| {
        ensure!(b >= 0, "计数为负");
        total(a, b)
    })
}
fn n(x: &Value) -> Result<i64> {
    if x.is_null() {
        return Ok(0);
    }
    x.as_i64()
        .or_else(|| x.as_str()?.parse().ok())
        .context("无效整数")
}
fn add(row: &mut Value, key: &str, b: i64) -> Result<()> {
    row[key] = json!(total(n(&row[key])?, b)?);
    Ok(())
}
fn real(row: &mut Value, key: &str, b: f64) -> Result<()> {
    let old = &row[key];
    let total = if old.is_null() {
        0.0
    } else {
        old.as_f64().context("无效数值")?
    } + b;
    ensure!(total.is_finite() && total >= 0.0, "距离溢出");
    row[key] = json!(total);
    Ok(())
}
fn object<'a>(row: &'a mut Value, key: &str) -> Result<&'a mut Value> {
    ensure!(row.is_object(), "无效记录");
    if row[key].is_null() {
        row[key] = json!({});
    }
    ensure!(row[key].is_object(), "无效对象");
    Ok(&mut row[key])
}
fn hours(row: &mut Value, key: &str, values: &[i64; 24], fresh: bool) -> Result<()> {
    if row[key].is_null() {
        if !fresh {
            return Ok(());
        }
        row[key] = json!(values);
    } else {
        let a = row[key].as_array_mut().context("无效小时")?;
        ensure!(a.len() == 24, "无效小时数");
        for (item, delta) in a.iter_mut().zip(values) {
            *item = json!(total(n(item)?, *delta)?);
        }
    }
    Ok(())
}
fn merge(
    row: &mut Value,
    keys: &Counts,
    physical: &Counts,
    clicks: &[i64; 5],
    scroll: f64,
    app: bool,
) -> Result<()> {
    const FIELDS: [&str; 9] = [
        "keyPresses",
        "keyPressCounts",
        "physicalKeyCounts",
        "leftClicks",
        "rightClicks",
        "middleClicks",
        "sideBackClicks",
        "sideForwardClicks",
        "scrollDistance",
    ];
    const APP: [&str; 9] = [
        "KeyPresses",
        "KeyPressCounts",
        "PhysicalKeyCounts",
        "LeftClicks",
        "RightClicks",
        "MiddleClicks",
        "SideBackClicks",
        "SideForwardClicks",
        "ScrollDistance",
    ];
    let fields = if app { &APP } else { &FIELDS };
    ensure!(row.is_object(), "无效记录");
    add(row, fields[0], sum(keys.values())?)?;
    for (field, counts) in [(fields[1], keys), (fields[2], physical)] {
        let dst = object(row, field)?;
        for (k, v) in counts {
            add(dst, k, *v)?;
        }
    }
    for (i, n) in clicks.iter().enumerate() {
        add(row, fields[3 + i], *n)?;
    }
    real(row, fields[8], scroll)
}
fn valid(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.encode_utf16().count() <= max && !s.contains('\0')
}
fn validate(b: &Batch) -> Result<()> {
    ensure!(
        b.session.len() == 32
            && b.session.bytes().all(|c| c.is_ascii_hexdigit())
            && b.sequence > 0
            && is_day(&b.day),
        "无效批次标识"
    );
    ensure!(
        b.actions.iter().all(
            |h| usize::from(h.id) <= space_core::bindings::BINDINGS.len()
                && (1..=2).contains(&h.side)
                && valid(&h.binding, 64)
                && (1..=BATCH_LIMIT).contains(&h.count)
        ),
        "无效动作"
    );
    ensure!(
        sum(b.actions.iter().map(|hit| &hit.count))? <= BATCH_LIMIT
            && sum(&b.hour_keys)? <= BATCH_LIMIT
            && sum(&b.hour_clicks)? <= BATCH_LIMIT
            && [b.injected, b.repeats, b.peak_kps, b.peak_cps]
                .into_iter()
                .all(|n| (0..=BATCH_LIMIT).contains(&n))
            && b.distance.is_finite()
            && b.distance >= 0.0,
        "无效批次"
    );
    ensure!(
        sum(&b.hour_keys)? == sum(b.keys.values())? && sum(&b.hour_clicks)? == sum(&b.clicks)?,
        "小时不符"
    );
    let (mut keys, mut physical) = (Counts::new(), Counts::new());
    let mut scroll = 0.0;
    let mut clicks = [0i64; 5];
    for (name, a) in &b.apps {
        ensure!(
            valid(name, 256)
                && a.display_name.len() <= 2048
                && sum(a.keys.values())? == sum(a.physical.values())?
                && a.scroll >= 0.0,
            "应用不符"
        );
        for (dest, map) in [(&mut keys, &a.keys), (&mut physical, &a.physical)] {
            for (k, v) in map {
                ensure!(valid(k, 128), "无效键名");
                let t = dest.entry(k.clone()).or_default();
                *t = t.checked_add(*v).context("合计溢出")?;
            }
        }
        for (dst, v) in clicks.iter_mut().zip(a.clicks) {
            ensure!(v >= 0, "负点击");
            *dst = dst.checked_add(v).context("点击溢出")?;
        }
        scroll += a.scroll;
    }
    ensure!(
        keys == b.keys
            && physical == b.physical
            && clicks == b.clicks
            && (scroll - b.scroll).abs() < 1e-6
            && b.scroll >= 0.0,
        "按应用合计不符"
    );
    Ok(())
}
pub(super) fn compact(app: &Value) -> Value {
    Value::Object(
        app.as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| !(v.is_object() || v.is_array()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}
fn upsert(
    c: &Connection,
    src: &str,
    day: &str,
    ver: i64,
    body: &Value,
    summary: &Value,
) -> Result<()> {
    c.execute("INSERT INTO activity_days VALUES(?1,?2,?3,?4,?5) ON CONFLICT(source,day) DO UPDATE SET revision=excluded.revision,body=excluded.body,summary=excluded.summary",
        params![src,day,ver,body.to_string(),summary.to_string()])?;
    Ok(())
}
pub fn project(
    c: &Connection,
    source: &str,
    mut row: Value,
    ver: i64,
    mut home: Option<Value>,
) -> Result<()> {
    let d = row["date"].as_str().context("日期缺失")?.to_owned();
    ensure!(is_day(&d), "日期无效");
    if source == "keystats" {
        c.execute("DELETE FROM application_days WHERE day=?1", [&d])?;
        if let Some(apps) = row.get_mut("appStats").and_then(Value::as_object_mut) {
            let mut small = json!({});
            for (app, obj) in std::mem::take(apps) {
                c.execute(
                    "INSERT INTO application_days VALUES(?1,?2,?3)",
                    params![app, d, obj.to_string()],
                )?;
                if obj.is_object() {
                    small[&app] = compact(&obj);
                }
            }
            if home.is_none() {
                let mut tmp = row.clone();
                tmp["appStats"] = small;
                home = Some(tmp);
            }
        }
        let summary = home
            .get_or_insert_with(|| row.clone())
            .as_object_mut()
            .context("缺少摘要")?;
        summary.remove("rawKeyPressCounts");
        summary.remove("rawKeyPresses");
        if !row["appStats"].is_object() {
            summary.remove("appStats");
        }
    }
    upsert(c, source, &d, ver, &row, home.as_ref().unwrap_or(&row))
}
pub fn day(c: &Connection, d: &str, raw: &str) -> Result<Value> {
    let mut row: Value = serde_json::from_str(raw)?;
    if let Some(apps) = row.get_mut("appStats").and_then(Value::as_object_mut) {
        let mut stmt = c.prepare_cached("SELECT app,metrics FROM application_days WHERE day=?1")?;
        let mut rows = stmt.query([d])?;
        while let Some(r) = rows.next()? {
            apps.insert(r.get(0)?, serde_json::from_str(&r.get::<_, String>(1)?)?);
        }
    }
    Ok(row)
}
pub fn meta(c: &Connection, src: &str) -> Result<Value> {
    Ok(serde_json::from_str(
        &c.query_row(
            "SELECT snapshot_json FROM source_state WHERE source=?1",
            [src],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_else(|| "{}".into()),
    )?)
}
pub fn publish(c: &Connection, src: &str, data: &Value) -> Result<()> {
    c.execute("INSERT INTO source_state VALUES(?1,?2) ON CONFLICT(source) DO UPDATE SET snapshot_json=excluded.snapshot_json",params![src,data.to_string()])?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum BatchOutcome {
    Applied,
    AlreadyApplied,
}

/// Called inside Store::write. The receipt and both sets of counts must
/// participate in the same transaction, including when the day is historical.
pub fn apply_batch(c: &Connection, bytes: &[u8]) -> Result<BatchOutcome> {
    let batch: Batch = serde_json::from_slice(bytes)?;
    validate(&batch)?;
    let hash = format!("{:X}", Sha256::digest(bytes));
    let prior = c
        .query_row(
            "SELECT digest FROM input_batches WHERE session=?1 AND sequence=?2",
            params![batch.session, batch.sequence],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    if let Some(prev) = prior {
        ensure!(hash == prev, "同一批次的内容不同");
        return Ok(BatchOutcome::AlreadyApplied);
    }
    // Never accept changed bytes as confirmed after the digest was removed.
    ensure!(
        !crate::receipts::retired(c, &batch.session, batch.sequence)?,
        "历史批次已归档，拒绝重复提交"
    );
    if let Some(clip) = &batch.clipboard {
        ensure!(
            clip.date == batch.day
                && batch.actions.is_empty()
                && batch.keys.is_empty()
                && batch.physical.is_empty()
                && batch.hour_keys == [0; 24]
                && batch.hour_clicks == [0; 24]
                && batch.clicks == [0; 5]
                && batch.scroll == 0.0
                && batch.display_name.is_empty()
                && batch.apps.is_empty()
                && batch.distance == 0.0
                && batch.injected == 0
                && batch.repeats == 0
                && batch.peak_kps == 0
                && batch.peak_cps == 0,
            "剪贴板批次不能混用键鼠计数"
        );
        clip.validate()?;
    }
    c.execute(
        "INSERT INTO input_batches VALUES(?1,?2,?3,?4)",
        params![batch.session, batch.sequence, batch.day, hash],
    )?;
    devices::capture(c, &batch)?;
    if let Some(clip) = &batch.clipboard {
        clipboard_stats::apply(c, clip)?;
        return Ok(BatchOutcome::Applied);
    }
    let keyboard = load_keyboard_day(c, &batch.day)?;
    update_shortcuts(c, &batch)?;
    update_keyboard(c, &batch, keyboard)?;
    Ok(BatchOutcome::Applied)
}

struct KeyboardDay {
    totals: Value,
    app_summary: Value,
    fresh: bool,
}

fn load_keyboard_day(c: &Connection, day: &str) -> Result<KeyboardDay> {
    let old = c
        .query_row(
            "SELECT body,summary FROM activity_days WHERE source='keystats' AND day=?1",
            [day],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((raw, summary)) = old else {
        return Ok(KeyboardDay {
            totals: json!({"date":day,"directVersion":1,"appStats":{}}),
            app_summary: json!({}),
            fresh: true,
        });
    };
    let totals: Value = serde_json::from_str(&raw)?;
    ensure!(
        n(&totals["directVersion"])? == 1
            && totals["intradayAt"].is_null()
            && totals["appStats"].is_object(),
        "禁止修改封存日"
    );
    let historical = c.prepare("SELECT 1 FROM source_days WHERE source='keystats' AND day=?1 AND (
        context LIKE 'direct-v1:sealed:%' OR json_type(input_json,'$.directVersion') IS NOT 'integer'
        OR json_extract(input_json,'$.directVersion') IS NOT 1 OR json_extract(input_json,'$.intradayAt') IS NOT NULL)")?.exists([day])?;
    ensure!(!historical, "禁止修改历史数据");
    let mut home: Value = serde_json::from_str(&summary)?;
    ensure!(home["appStats"].is_object(), "缺少应用摘要");
    Ok(KeyboardDay {
        totals,
        app_summary: home["appStats"].take(),
        fresh: false,
    })
}

fn update_shortcuts(c: &Connection, batch: &Batch) -> Result<()> {
    let d = &batch.day;
    c.execute("INSERT OR IGNORE INTO space_days(day) VALUES(?1)", [d])?;
    for h in &batch.actions {
        let (left, right) = if h.side == 1 {
            (h.count, 0)
        } else {
            (0, h.count)
        };
        if h.id == 0 {
            ensure!(c.execute("UPDATE space_days SET left_presses=left_presses+?2,right_presses=right_presses+?3
                WHERE day=?1 AND left_presses<=?4-?2 AND right_presses<=?4-?3",params![d,left,right,MAX])? == 1, "空格计数超限");
        } else {
            ensure!(c.execute("INSERT INTO space_action_counts VALUES(?1,?2,?3,?4)
                ON CONFLICT(day,action_id) DO UPDATE SET left_count=left_count+excluded.left_count,right_count=right_count+excluded.right_count
                WHERE left_count<=?5-?3 AND right_count<=?5-?4",params![d,h.id,left,right,MAX])? == 1, "动作计数超限");
            ensure!(
                c.execute(
                    "INSERT INTO shortcut_bindings VALUES(?1,?2,?3,?4,?5)
                ON CONFLICT(day,action,side,binding) DO UPDATE SET presses=presses+excluded.presses
                WHERE presses<=?6-?5",
                    params![d, h.id, h.side, h.binding, h.count, MAX]
                )? == 1,
                "绑定计数超限"
            );
            ensure!(
                c.query_row(
                    "SELECT left_count BETWEEN 0 AND ?2 AND right_count BETWEEN 0 AND ?2
                FROM action_totals WHERE action_id=?1",
                    params![h.id, MAX],
                    |r| r.get::<_, bool>(0)
                )?,
                "动作合计超限"
            );
        }
    }
    c.execute("INSERT INTO space_versions VALUES(?1,?2,1) ON CONFLICT(day) DO UPDATE SET revision=excluded.revision",params![d,rev(c,"space",true)?])?;
    c.execute(
        "INSERT OR IGNORE INTO app_state VALUES('space_started',?1)",
        [format!("{d} 00:00")],
    )?;
    Ok(())
}

fn update_keyboard(c: &Connection, b: &Batch, keyboard: KeyboardDay) -> Result<()> {
    let d = &b.day;
    let KeyboardDay {
        totals: mut row,
        app_summary: mut apps,
        fresh,
    } = keyboard;
    merge(&mut row, &b.keys, &b.physical, &b.clicks, b.scroll, false)?;
    add(&mut row, "injectedKeyDowns", b.injected)?;
    add(&mut row, "repeatKeyDowns", b.repeats)?;
    row["peakKPS"] = json!(n(&row["peakKPS"])?.max(b.peak_kps));
    row["peakCPS"] = json!(n(&row["peakCPS"])?.max(b.peak_cps));
    real(&mut row, "mouseDistance", b.distance)?;
    hours(&mut row, "hourlyKeyPresses", &b.hour_keys, fresh)?;
    hours(&mut row, "hourlyClicks", &b.hour_clicks, fresh)?;
    // Only touched app detail rows are loaded and written.
    for (name, a) in &b.apps {
        let raw = c
            .query_row(
                "SELECT metrics FROM application_days WHERE app=?1 AND day=?2",
                params![name, d],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        let mut entry = if let Some(s) = raw {
            serde_json::from_str(&s)?
        } else {
            let display = if a.display_name.is_empty() || a.display_name == *name {
                space_storage::install::product_name(name).unwrap_or(name.as_str())
            } else {
                &a.display_name
            };
            json!({"AppName":name,"DisplayName":display})
        };
        merge(&mut entry, &a.keys, &a.physical, &a.clicks, a.scroll, true)?;
        c.execute("INSERT INTO application_days VALUES(?1,?2,?3) ON CONFLICT(app,day) DO UPDATE SET metrics=excluded.metrics",params![name,d,entry.to_string()])?;
        apps[name] = compact(&entry);
    }
    let mut home = row.clone();
    home["appStats"] = apps;
    home.as_object_mut().unwrap().remove("rawKeyPressCounts");
    home.as_object_mut().unwrap().remove("rawKeyPresses");
    upsert(c, "keystats", d, rev(c, "keystats", true)?, &row, &home)?;
    let mut m = meta(c, "keystats")?;
    m["status"] = json!("ok");
    m["error"] = json!("");
    m["lastSuccessAt"] = json!(stamp());
    if m["directFrom"].is_null() {
        m["directFrom"] = json!(d);
    }
    m["directActive"] = json!(true);
    m["directEnabled"] = json!(true);
    publish(c, "keystats", &m)
}
