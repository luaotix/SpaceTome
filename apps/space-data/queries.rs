use super::*;
use db::{rev, stamp, today};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::OnceLock,
};
pub const WRITING: &str = include_str!("writing-snapshot.sql");
pub fn catalog() -> Result<&'static HashMap<u64, Value>> {
    static ACTIONS: OnceLock<Option<HashMap<u64, Value>>> = OnceLock::new();
    ACTIONS
        .get_or_init(|| {
            let entries: Vec<Value> = serde_json::from_str(space_core::bindings::CATALOG).ok()?;
            entries
                .into_iter()
                .map(|a| Some((a["id"].as_u64()?, a)))
                .collect()
        })
        .as_ref()
        .context("动作目录无效")
}

fn labels(c: &Connection) -> Result<Value> {
    let mut items = json!({});
    for (&id, a) in catalog()? {
        if id == 0 {
            continue;
        }
        items[id.to_string()] = json!({"label":a["label"],"key":a["key"]});
    }
    // Keep the stable action label. Statistics describe keys actually used,
    // including a key that is no longer assigned in the current profile.
    let mut used = BTreeMap::<u8, BTreeSet<u8>>::new();
    let mut stmt = c.prepare(
        "SELECT DISTINCT action,binding FROM shortcut_bindings WHERE binding GLOB 'F[0-9]*'",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id = row.get::<_, i64>(0)?;
        let Ok(id) = u8::try_from(id) else { continue };
        let binding = row.get::<_, String>(1)?;
        if let Ok(n) = binding[1..].parse::<u8>() {
            if (1..=12).contains(&n) && space_core::function_keys::ACTIONS.iter().any(|a| a.0 == id)
            {
                used.entry(id).or_default().insert(n);
            }
        }
    }
    for (id, keys) in used {
        items[id.to_string()]["key"] = json!(keys
            .iter()
            .map(|n| format!("F{n}"))
            .collect::<Vec<_>>()
            .join(" / "));
    }
    Ok(items)
}
fn state(c: &Connection, key: &str) -> Result<String> {
    Ok(
        c.query_row("SELECT value FROM app_state WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or_default(),
    )
}
fn totals(c: &Connection) -> Result<Value> {
    let (files,versions,objects,bytes)=c.query_row("SELECT (SELECT count(*) FROM raw_current),(SELECT count(*) FROM raw_versions),count(*),coalesce(sum(byte_count),0) FROM raw_objects",[],|r|
        Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?)))?;
    Ok(
        json!({"file":"SpaceData.db","schemaVersion":4,"rawFiles":files,"rawVersions":versions,"rawObjects":objects,"rawBytes":bytes,"retentionDays":7,
        "prunedVersions":state(c,"pruned_versions")?.parse::<i64>().unwrap_or_default(),"backupAt":state(c,"backup_at")?,"lastCleanup":state(c,"cleaned_at")?}),
    )
}
fn delta(since: i64, ver: i64) -> i64 {
    if (1..=ver).contains(&since) {
        since
    } else {
        0
    }
}
fn inc(node: &mut Value, by: i64) -> Result<()> {
    *node = json!(node
        .as_i64()
        .unwrap_or_default()
        .checked_add(by)
        .context("累计溢出")?);
    Ok(())
}
pub fn space(c: &Connection, since: i64) -> Result<Value> {
    space_since_day(c, since, "")
}
pub fn space_since_day(c: &Connection, since: i64, start_day: &str) -> Result<Value> {
    let ver = rev(c, "space", false)?;
    let since = delta(since, ver);
    let mut days = BTreeMap::new();
    let mut stmt=c.prepare("SELECT day,left_presses,right_presses,revision,known FROM space_days JOIN space_versions USING(day) WHERE revision>?1 AND day>=?2 ORDER BY day")?;
    let mut rows = stmt.query(params![since, start_day])?;
    while let Some(r) = rows.next()? {
        let d: String = r.get(0)?;
        let mut v = json!({"date":d,"left":r.get::<_,i64>(1)?,"right":r.get::<_,i64>(2)?,"revision":r.get::<_,i64>(3)?,"leftCombo":0,"rightCombo":0,"actions":[]});
        if r.get::<_, bool>(4)? {
            v["triggerLetters"] = json!({});
        }
        days.insert(d, v);
    }
    let mut stmt=c.prepare("SELECT day,action_id,left_count,right_count FROM space_action_counts JOIN space_versions USING(day) WHERE revision>?1 AND day>=?2 ORDER BY day,action_id")?;
    let mut rows = stmt.query(params![since, start_day])?;
    while let Some(r) = rows.next()? {
        let d = days.get_mut(&r.get::<_, String>(0)?).context("孤立动作")?;
        let (l, right) = (r.get::<_, i64>(2)?, r.get::<_, i64>(3)?);
        d["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":r.get::<_,i64>(1)?,"left":l,"right":right}));
        inc(&mut d["leftCombo"], l)?;
        inc(&mut d["rightCombo"], right)?;
    }
    let mut stmt=c.prepare("SELECT day,binding,sum(presses) FROM shortcut_bindings JOIN space_versions USING(day) WHERE revision>?1 AND day>=?2 AND known=1 GROUP BY day,binding")?;
    let mut rows = stmt.query(params![since, start_day])?;
    while let Some(r) = rows.next()? {
        let d = days.get_mut(&r.get::<_, String>(0)?).context("孤立绑定")?;
        for part in r.get::<_, String>(1)?.split(['+', '＋']) {
            let key = part.trim().to_ascii_uppercase();
            if key.len() == 1 && key.as_bytes()[0].is_ascii_uppercase() {
                inc(&mut d["triggerLetters"][&key], r.get(2)?)?;
            }
        }
    }
    let mut totals = Vec::new();
    let mut stmt =
        c.prepare("SELECT action_id,left_count,right_count FROM action_totals ORDER BY action_id")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        totals.push(
            json!({"id":r.get::<_,i64>(0)?,"left":r.get::<_,i64>(1)?,"right":r.get::<_,i64>(2)?}),
        );
    }
    let mut start = state(c, "space_started")?;
    if start.len() == 14 {
        if let Ok(t) = chrono::NaiveDateTime::parse_from_str(&start, "%Y%m%d%H%M%S") {
            start = t.format("%Y-%m-%d %H:%M").to_string();
        }
    }
    Ok(
        json!({"version":1,"revision":ver,"delta":since>0,"today":today(),"started":start,"generated":stamp(),"warning":"",
        "days":days.into_values().collect::<Vec<_>>(),"actions":totals}),
    )
}
pub fn icons(c: &Connection) -> Result<Value> {
    let mut stmt=c.prepare("SELECT app_id,status,data_uri,coalesce(captured_at,''),coalesce(attempted_at,'') FROM app_icons")?;
    let mut rows = stmt.query([])?;
    let mut result = json!({});
    while let Some(r) = rows.next()? {
        result[r.get::<_, String>(0)?] = if r.get::<_, String>(1)? == "ready" {
            json!({"status":"ready","dataUri":r.get::<_,String>(2)?,"capturedAt":r.get::<_,String>(3)?})
        } else {
            json!({"status":"missing","attemptedAt":r.get::<_,String>(4)?})
        };
    }
    Ok(result)
}
// The detail shape (absent, null or object) belongs to activity_days. Fill
// only object maps and never materialize unrelated days on a delta refresh.
fn fill_applications(c: &Connection, days: &mut BTreeMap<String, Value>, since: i64) -> Result<()> {
    let (Some((first, _)), Some((last, _))) = (days.first_key_value(), days.last_key_value())
    else {
        return Ok(());
    };
    let mut stmt = c.prepare_cached(
        "SELECT a.day,a.app,a.metrics FROM activity_days d
         JOIN application_days a ON a.day=d.day
         WHERE d.source='keystats' AND d.day BETWEEN ?1 AND ?2 AND d.revision>?3",
    )?;
    let mut rows = stmt.query(params![first, last, since])?;
    while let Some(row) = rows.next()? {
        if let Some(apps) = days
            .get_mut(&row.get::<_, String>(0)?)
            .and_then(|item| item.get_mut("appStats"))
            .and_then(Value::as_object_mut)
        {
            apps.insert(
                row.get(1)?,
                serde_json::from_str(&row.get::<_, String>(2)?)?,
            );
        }
    }
    Ok(())
}

fn source_meta(c: &Connection, name: &str, detail: bool, since: i64, ver: i64) -> Result<Value> {
    let mut m = facts::meta(c, name)?;
    let obj = m.as_object_mut().context("无效来源状态")?;
    for key in ["sourcePath", "requestedPath", "legacySourcePath"] {
        obj.remove(key);
    }
    if m["status"].is_null() {
        m["status"] = json!("empty");
    }
    m["revision"] = json!(ver);
    if since > 0 {
        m["delta"] = json!(true);
    }
    let col = if detail { "body" } else { "summary" };
    let mut stmt = c.prepare(&format!(
        "SELECT day,{col},revision FROM activity_days WHERE source=?1 AND revision>?2 ORDER BY day"
    ))?;
    let mut rows = stmt.query(params![name, since])?;
    let mut days = BTreeMap::new();
    while let Some(r) = rows.next()? {
        let mut item: Value = serde_json::from_str(&r.get::<_, String>(1)?)?;
        item["revision"] = json!(r.get::<_, i64>(2)?);
        days.insert(r.get::<_, String>(0)?, item);
    }
    if detail && name == "keystats" {
        fill_applications(c, &mut days, since)?;
    }
    m["days"] = Value::Array(days.into_values().collect());
    Ok(m)
}
pub fn source(c: &Connection, name: &str, detail: bool, since: i64) -> Result<Value> {
    let ver = rev(c, name, false)?;
    let since = delta(since, ver);
    let mut result = json!({"revision":ver,"delta":since>0,"projection":if detail{"detail"}else{"summary"},"storage":totals(c)?,"keyboardDetails":i32::from(name=="keystats")});
    result["source"] = source_meta(c, name, detail, since, ver)?;
    Ok(result)
}
pub fn keyboard(c: &Connection, start: &str, end: &str, apps: Vec<String>) -> Result<Value> {
    let detail = apps.is_empty();
    let sql = if detail {
        "SELECT day,body FROM activity_days WHERE source='keystats' AND day BETWEEN ?1 AND ?2 ORDER BY day"
    } else {
        "SELECT day,json_type(body,'$.appStats') FROM activity_days INDEXED BY keyboard_maps WHERE source='keystats' AND day BETWEEN ?1 AND ?2 ORDER BY day"
    };
    let mut stmt = c.prepare(sql)?;
    let mut rows = stmt.query([start, end])?;
    let mut map = BTreeMap::new();
    while let Some(r) = rows.next()? {
        let d: String = r.get(0)?;
        let item = if detail {
            serde_json::from_str(&r.get::<_, String>(1)?)?
        } else {
            match r.get::<_, Option<String>>(1)?.as_deref() {
                Some("object") => json!({"date":d,"appStats":{}}),
                Some("null") => json!({"date":d,"appStats":null}),
                _ => json!({"date":d}),
            }
        };
        map.insert(d, item);
    }
    if detail {
        fill_applications(c, &mut map, i64::MIN)?;
    } else {
        let mut stmt = c.prepare_cached(
            "SELECT day,app,metrics FROM application_days
             WHERE app IN (SELECT value FROM json_each(?1)) AND day BETWEEN ?2 AND ?3",
        )?;
        let mut rows = stmt.query(params![serde_json::to_string(&apps)?, start, end])?;
        while let Some(r) = rows.next()? {
            let item = map.get_mut(&r.get::<_, String>(0)?).context("孤立应用")?;
            item["appStats"][r.get::<_, String>(1)?] =
                serde_json::from_str(&r.get::<_, String>(2)?)?;
        }
    }
    let mut result = json!({"projection":if detail{"detail"}else{"app"},"revision":rev(c,"keystats",false)?,"lastSuccessAt":facts::meta(c,"keystats")?["lastSuccessAt"]});
    result["days"] = Value::Array(map.into_values().collect());
    Ok(result)
}
pub fn writing(c: &Connection) -> Result<Value> {
    let raw: String = c.query_row(WRITING, [], |r| r.get(0))?;
    let mut v: Value = serde_json::from_str(&raw)?;
    v["revision"] = json!(rev(c, "writing", false)?);
    Ok(v)
}
pub fn frame(c: &Connection, sources: Value) -> Result<Value> {
    Ok(
        json!({"version":2,"today":today(),"generated":stamp(),"actionLabels":labels(c)?,"storage":totals(c)?,"collecting":false,"collectionError":"","sources":sources}),
    )
}
pub fn snapshot(
    c: &Connection,
    local: bool,
    detail: bool,
    include_icons: bool,
    sv: i64,
    wv: i64,
) -> Result<Value> {
    let mut src = json!({});
    src["space"] = space(c, sv)?;
    if wv != rev(c, "writing", false)? {
        src["writing"] = writing(c)?;
    }
    if !local {
        for s in ["keystats", "windinput"] {
            src[s] = source_meta(c, s, detail, 0, rev(c, s, false)?)?;
        }
        if include_icons {
            src["keystats"]["appIcons"] = icons(c)?;
        }
    }
    frame(c, src)
}

#[test]
fn application_range_matches_daily_reads_and_preserves_nulls() -> Result<()> {
    let c = Connection::open_in_memory()?;
    c.execute_batch(include_str!("activity-schema.sql"))?;
    c.execute_batch(include_str!("v4.sql"))?;
    c.execute_batch(include_str!("rollups.sql"))?;
    let mut expected = Vec::new();
    for (n, maps) in [None, Some(Value::Null), Some(json!({})), Some(json!({}))]
        .into_iter()
        .enumerate()
    {
        let date = format!("2026-01-0{}", n + 1);
        let mut row = json!({"date":date});
        if let Some(map) = maps {
            row["appStats"] = map;
        }
        let raw = row.to_string();
        c.execute(
            "INSERT INTO activity_days VALUES('keystats',?1,?2,?3,?3)",
            params![date, n + 1, raw],
        )?;
        if n == 2 {
            for app in ["甲", "乙"] {
                c.execute(
                    "INSERT INTO application_days VALUES(?,?,?)",
                    params![app, date, json!({"v":app}).to_string()],
                )?;
            }
        }
        expected.push(facts::day(&c, &date, &raw)?);
    }
    let query = |apps| keyboard(&c, "2026-01-01", "2026-01-04", apps);
    assert_eq!(query(vec![])?["days"], json!(expected));
    let filtered = query(vec!["乙".into(), "乙".into(), "无".into()])?;
    assert!(filtered["days"][0].get("appStats").is_none());
    assert_eq!(filtered["days"][1].get("appStats"), Some(&Value::Null));
    assert_eq!(filtered["days"][2]["appStats"], json!({"乙":{"v":"乙"}}));
    assert_eq!(filtered["days"][3]["appStats"], json!({}));
    let delta = source_meta(&c, "keystats", true, 2, 4)?;
    assert_eq!(delta["days"].as_array().unwrap().len(), 2);
    assert_eq!(delta["days"][0]["appStats"], expected[2]["appStats"]);
    assert_eq!(delta["days"][1]["revision"], 4);
    Ok(())
}
