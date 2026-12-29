//! Snapshot WindInput monthly reports. No external file I/O occurs under a DB write lock.
use super::*;
use paths::{at, read, text, Settings};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, time::SystemTime};
use toml::{Table, Value as T};
const MAX: i64 = 9_007_199_254_740_991;
const LIMIT: u64 = 64 * 1024 * 1024;
const SOURCE: &str = "windinput";
fn parse(bytes: &[u8]) -> Result<Table> {
    Ok(text(bytes)?.parse()?)
}
fn count(t: &T) -> Result<i64> {
    t.as_integer()
        .filter(|n| (0..=MAX).contains(n))
        .context("非有效计数")
}
fn cast(t: &T) -> Result<f64> {
    t.as_float()
        .or_else(|| t.as_integer().map(|n| n as f64))
        .context("非数值")
}
fn valid(t: &T) -> Result<()> {
    match t {
        T::Integer(_) => {
            count(t)?;
        }
        T::Float(v) => ensure!((0.0..=MAX as f64).contains(v), "数据超出范围"),
        T::Table(obj) => {
            for v in obj.values() {
                valid(v)?;
            }
        }
        T::Array(list) => {
            for v in list {
                valid(v)?;
            }
        }
        _ => {}
    }
    Ok(())
}
fn required(t: &Table, key: &str) -> Result<i64> {
    count(t.get(key).context("缺少必填计数")?)
}
fn array(t: &Table, key: &str, len: Option<usize>) -> Result<Value> {
    let Some(value) = t.get(key) else {
        return Ok(Value::Null);
    };
    let arr = value.as_array().context("分布数据错误")?;
    ensure!(len.is_none_or(|l| arr.len() == l), "分布长度错误");
    Ok(json!(arr.iter().map(count).collect::<Result<Vec<_>>>()?))
}
fn counts(row: &Table, out: &mut Value, fields: &[(&str, &str)]) -> Result<()> {
    for &(key, field) in fields {
        out[field] = json!(row.get(key).map(count).transpose()?);
    }
    Ok(())
}
fn day(date: &str, row: &Table) -> Result<Value> {
    let mut v = json!({"date":date});
    let mut total = 0;
    for key in ["chinese", "english", "punct", "other"] {
        let n = required(row, key)?;
        total += n;
        v[key] = json!(n);
    }
    ensure!(total <= MAX, "总量超限");
    v["totalChars"] = json!(total);
    v["hours"] = array(row, "hours", Some(24))?;
    ensure!(!v["hours"].is_null(), "缺少小时分布");
    v["commitCount"] = json!(required(row, "commit_count")?);
    counts(
        row,
        &mut v,
        &[
            ("code_len_sum", "codeLenSum"),
            ("code_len_count", "codeLenCount"),
            ("active_seconds", "activeSeconds"),
            ("active_millis", "activeMillis"),
            ("speed_chars", "speedChars"),
        ],
    )?;
    v["speedV2"] = json!(row
        .get("speed_v2")
        .map(|x| x.as_bool().context("速度版本无效"))
        .transpose()?);
    v["codeLenDist"] = array(row, "code_len_dist", Some(6))?;
    v["candidateDist"] = array(row, "cand_pos_dist", Some(5))?;
    v["bySource"] = array(row, "by_source", None)?;
    v["bySchema"] = Value::Null;
    if let Some(schemas) = row.get("by_schema") {
        let mut by = json!({});
        for (k, item) in schemas.as_table().context("方案字段无效")? {
            let t = item.as_table().context("方案数据无效")?;
            let mut metrics = json!({"candidateDist":array(t,"cand_pos_dist",Some(5))?});
            counts(
                t,
                &mut metrics,
                &[
                    ("total_chars", "totalChars"),
                    ("commit_count", "commitCount"),
                    ("code_len_sum", "codeLenSum"),
                    ("code_len_count", "codeLenCount"),
                ],
            )?;
            by[k] = metrics;
        }
        v["bySchema"] = by;
    }
    Ok(v)
}
fn meta(t: &Table) -> Result<Value> {
    let mut m = json!({"total_chars":required(t,"total_chars")?});
    for key in ["first_day", "streak_last_day"] {
        if let Some(v) = t.get(key) {
            let d = v.as_str().context("无效日期")?;
            ensure!(d.is_empty() || db::is_day(d), "无效日期");
            m[key] = json!(d);
        }
    }
    for key in ["streak_current", "streak_max"] {
        if let Some(v) = t.get(key) {
            m[key] = json!(count(v)?);
        }
    }
    if let Some(s) = t.get("max_speed") {
        m["max_speed"] = json!(cast(s)?);
    }
    Ok(m)
}
fn display(root: &Path, defaults: &Path, v: &mut Value) -> Result<()> {
    let mut factor = None;
    let mut names = json!({});
    for dir in [defaults, root] {
        let file = at(dir, &["config.toml"])?;
        if file.is_file() {
            match read(&file, LIMIT).and_then(|data| parse(&data)) {
                Ok(t) => {
                    if let Some(s) = t.get("stats").and_then(|x| x.get("speed_factor")) {
                        factor = cast(s)
                            .ok()
                            .map(|f| if f.is_finite() && f > 0.0 { f } else { 1.0 });
                    }
                }
                Err(_) => factor = None,
            }
        }
        let schemas = at(dir, &["schemas"])?;
        if schemas.is_dir() {
            for entry in fs::read_dir(&schemas)? {
                let name = entry?.file_name().to_string_lossy().to_string();
                if !name.to_ascii_lowercase().ends_with(".schema.toml") {
                    continue;
                }
                let Ok(doc) = at(&schemas, &[&name])
                    .and_then(|f| read(&f, LIMIT))
                    .and_then(|data| parse(&data))
                else {
                    continue;
                };
                if let Some(schema) = doc.get("schema").and_then(T::as_table) {
                    if let (Some(id), Some(title)) = (
                        schema.get("id").and_then(T::as_str),
                        schema.get("name").and_then(T::as_str),
                    ) {
                        names[id] = json!(title);
                    }
                }
            }
        }
    }
    v["displaySettings"] = json!({"speedFactor":factor,"schemaNames":names});
    v["displaySettingsError"] = json!(if factor.is_none() {
        "未取得清风速度修正系数，速度暂不计算。"
    } else {
        ""
    });
    Ok(())
}
struct Input {
    name: String,
    bytes: Vec<u8>,
    sha: String,
    modified: String,
}
struct Report {
    files: Vec<Input>,
    meta: Value,
    days: Vec<Value>,
}
pub(super) fn inventory(stats: &Path) -> Result<Vec<(String, u64, SystemTime)>> {
    let mut names = vec![];
    for entry in fs::read_dir(stats)? {
        let name = entry?.file_name().to_string_lossy().to_string();
        if name.len() == 12
            && name.is_ascii()
            && name.ends_with(".toml")
            && db::is_day(&format!("{}-01", &name[..7]))
        {
            names.push(name);
        }
    }
    ensure!(!names.is_empty(), "无月报");
    names.sort();
    names.push("meta.toml".into());
    names
        .into_iter()
        .map(|name| {
            let m = fs::metadata(at(stats, &[&name])?)?;
            Ok((name, m.len(), m.modified()?))
        })
        .collect()
}
pub(super) fn stats_dir(profile: &Path) -> Result<PathBuf> {
    at(&Settings::new(profile)?.input()?, &["data", "stats"])
}
fn month(name: &str, doc: &Table) -> Result<Vec<Value>> {
    let mut records = vec![];
    ensure!(required(&doc, "version")? == 1, "月报版本不符");
    let days = doc
        .get("days")
        .and_then(T::as_table)
        .context("缺少按日数据")?;
    for (date, data) in days {
        ensure!(db::is_day(date) && date[..7] == name[..7], "月报日期错误");
        records.push(day(date, data.as_table().context("无效日记录")?)?);
    }
    Ok(records)
}
pub(super) fn inspect(input: &Path) -> Result<Vec<Value>> {
    let stats = at(input, &["data", "stats"])?;
    let mut rows = Vec::new();
    for entry in fs::read_dir(&stats)? {
        let name = entry?.file_name().to_string_lossy().to_string();
        if name.len() != 12
            || !name.is_ascii()
            || !name.ends_with(".toml")
            || !db::is_day(&format!("{}-01", &name[..7]))
        {
            continue;
        }
        let doc = parse(&read(&at(&stats, &[&name])?, LIMIT)?)?;
        for v in doc.values() {
            valid(v)?;
        }
        rows.extend(month(&name, &doc)?);
    }
    Ok(rows)
}
fn report(profile: &Path, known: Option<BTreeMap<String, String>>) -> Result<Option<Report>> {
    let settings = Settings::new(profile)?;
    let input = settings.input()?;
    let stats = at(&input, &["data", "stats"])?;
    if !stats.is_dir() && known.is_none() && settings.data.get("windInputDir").is_none() {
        return Ok(None);
    }
    let before = inventory(&stats)?;
    let stamp = |t: SystemTime| {
        chrono::DateTime::<chrono::Local>::from(t)
            .to_rfc3339_opts(chrono::SecondsFormat::Micros, false)
    };
    let mut result = Report {
        files: vec![],
        meta: json!({}),
        days: vec![],
    };
    for (name, _, modified) in &before {
        let bytes = read(&at(&stats, &[name])?, LIMIT)?;
        let sha = format!("{:x}", Sha256::digest(&bytes));
        if name == "meta.toml" || known.as_ref().and_then(|m| m.get(name)) != Some(&sha) {
            let doc = parse(&bytes)?;
            for v in doc.values() {
                valid(v)?;
            }
            if name == "meta.toml" {
                result.meta["meta"] = meta(&doc)?;
            } else {
                result.days.extend(month(name, &doc)?);
            }
        }
        result.files.push(Input {
            name: name.clone(),
            bytes,
            sha,
            modified: stamp(*modified),
        });
    }
    ensure!(inventory(&stats)? == before, "读取中月报发生变动");
    display(&input, &settings.defaults(&input)?, &mut result.meta)?;
    result.meta["sourceUpdatedAt"] = json!(stamp(before.iter().map(|x| x.2).max().unwrap()));
    Ok(Some(result))
}
fn publish(c: &Connection, mut report: Report, now: &str) -> Result<()> {
    let mut files = vec![];
    for i in report.files {
        c.execute(
            "INSERT OR IGNORE INTO raw_objects VALUES(?,?,?)",
            params![i.sha, i.bytes, i.bytes.len()],
        )?;
        ensure!(
            c.prepare("SELECT 1 FROM raw_objects WHERE sha256=? AND content=?")?
                .exists(params![i.sha, i.bytes])?,
            "原件不一致"
        );
        c.execute("INSERT INTO raw_versions VALUES('windinput',?,?,?,?,?) ON CONFLICT(source,name,day) DO UPDATE SET sha256=excluded.sha256,captured_at=excluded.captured_at,modified_at=excluded.modified_at WHERE raw_versions.sha256<>excluded.sha256 OR raw_versions.modified_at<>excluded.modified_at",params![i.name,&now[..10],i.sha,now,i.modified])?;
        c.execute("INSERT INTO raw_current VALUES('windinput',?,?,?,?) ON CONFLICT(source,name) DO UPDATE SET sha256=excluded.sha256,captured_at=excluded.captured_at,modified_at=excluded.modified_at WHERE raw_current.sha256<>excluded.sha256 OR raw_current.modified_at<>excluded.modified_at",params![i.name,i.sha,now,i.modified])?;
        files.push(json!({"name":i.name,"modifiedAt":i.modified,"sha256":i.sha,"backupPath":format!("SpaceData.db / raw_current / windinput / {}",i.name)}));
    }
    let m = &mut report.meta;
    m["files"] = Value::Array(files);
    m["lastAttemptAt"] = json!(now);
    m["lastSuccessAt"] = json!(now);
    m["status"] = json!("ok");
    m["error"] = json!("");
    m["localSource"] = json!(true);
    facts::publish(c, SOURCE, m)?;
    let mut rev = None;
    for row in report.days {
        let old = c
            .query_row(
                "SELECT body FROM activity_days WHERE source='windinput' AND day=?1",
                [row["date"].as_str().unwrap()],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        if let Some(raw) = old {
            if serde_json::from_str::<Value>(&raw)? == row {
                continue;
            }
        }
        if rev.is_none() {
            rev = Some(db::rev(c, SOURCE, true)?);
        }
        facts::project(c, SOURCE, row, rev.unwrap(), None)?;
    }
    Ok(())
}
fn rotate(c: &Connection, now: &str) -> Result<()> {
    let d = &now[..10];
    if c.prepare("SELECT 1 FROM app_state WHERE key='cleaned_at' AND substr(value,1,10)=?1")?
        .exists([d])?
    {
        return Ok(());
    }
    let n = c.execute("DELETE FROM raw_versions WHERE day<date(?1,'-6 days')", [d])?;
    c.execute("DELETE FROM raw_objects WHERE sha256 NOT IN (SELECT sha256 FROM raw_current UNION SELECT sha256 FROM raw_versions)",[])?;
    c.execute("INSERT INTO app_state VALUES ('retention_days','7'),('cleaned_at',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[now])?;
    c.execute("INSERT INTO app_state VALUES('pruned_versions',?) ON CONFLICT(key) DO UPDATE SET value=value+excluded.value",[n])?;
    Ok(())
}
pub(super) fn refresh_for_transfer(c: &Connection, profile: &Path) -> Result<()> {
    if let Some(data) = report(profile, None)? {
        publish(c, data, &db::stamp())?;
    }
    Ok(())
}
pub async fn collect(store: db::Store, profile: PathBuf) -> Result<()> {
    let task = async {
        let known = store
            .read(|c| {
                if facts::meta(c, SOURCE)?["localSource"] != true {
                    return Ok(None);
                }
                let mut stmt =
                    c.prepare("SELECT name,sha256 FROM raw_current WHERE source='windinput'")?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok(Some(
                    rows.collect::<rusqlite::Result<BTreeMap<String, String>>>()?,
                ))
            })
            .await?;
        let data = tokio::task::spawn_blocking(move || report(&profile, known)).await??;
        store
            .write_activity(move |c| {
                let now = db::stamp();
                if let Some(report) = data {
                    publish(c, report, &now)?;
                }
                rotate(c, &now)
            })
            .await
    }
    .await;
    if task.is_err() {
        store
            .write(|c| {
                let mut m = facts::meta(c, SOURCE)?;
                m["lastAttemptAt"] = json!(db::stamp());
                m["status"] = json!(if m["lastSuccessAt"].is_null() {
                    "error"
                } else {
                    "stale"
                });
                m["error"] = json!("清风月报暂不可用或格式无效，保留上次统计。");
                facts::publish(c, SOURCE, &m)
            })
            .await?;
    }
    task
}
