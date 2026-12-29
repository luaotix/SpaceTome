//! Optimistic edits use the complete displayed row, including source evidence.
//! An identical retry must keep the original attribution.
use super::*;
use chrono::{Datelike, NaiveDate, NaiveTime, Weekday};
use strict::fields;
const MAX: i64 = 9_007_199_254_740_991;
fn integer(v: &Value) -> Result<i64> {
    v.as_i64()
        .filter(|x| (0..=MAX).contains(x))
        .context("无效整数")
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| (0.0..=MAX as f64).contains(x))
        .context("无效数字")
}
fn date(v: &Value, past: bool) -> Result<String> {
    let s = v.as_str().context("无效日期")?;
    ensure!(
        db::is_day(s) && (!past || s <= db::today().as_str()),
        "日期不在范围内"
    );
    Ok(s.to_string())
}
pub struct Edit {
    pub week: bool,
    pub key: String,
    expected: Value,
    pub(super) row: Value,
}
pub fn parse(bytes: &[u8]) -> Result<Edit> {
    let mut x = strict::parse(bytes, 12)?;
    ensure!(
        integer(&x["version"])? == 1 && x.get("expected").is_some(),
        "表单版本"
    );
    let expected = x["expected"].take();
    if x["kind"] != "week" {
        fields(
            &x,
            &["version", "expected", "date", "words", "durationMinutes"],
        )?;
        let key = date(&x["date"], true)?;
        for day in [&x, &expected] {
            if day.is_null() {
                continue;
            }
            ensure!(day.get("durationMinutes").is_some(), "缺少时长");
            integer(&day["words"])?;
            if !day["durationMinutes"].is_null() {
                number(&day["durationMinutes"])?;
            }
        }
        if !expected.is_null() {
            fields(&expected, &["date", "words", "durationMinutes", "note"])?;
            ensure!(expected["date"] == key, "日期不符");
        }
        let row = json!({"date":key,"words":x["words"],"durationMinutes":x["durationMinutes"],"note":"网页手动录入"});
        return Ok(Edit {
            week: false,
            key,
            row,
            expected,
        });
    }
    fields(&x, &["version", "expected", "kind", "report"])?;
    let mut row = x["report"].take();
    fields(
        &row,
        &[
            "start",
            "end",
            "words",
            "durationMinutes",
            "outperformedPercent",
            "latestWriting",
            "highestDayWords",
            "highestDayWeekday",
            "longestDayMinutes",
            "longestDayWeekday",
            "trends",
        ],
    )?;
    let key = date(&row["start"], true)?;
    let monday = NaiveDate::parse_from_str(&key, "%Y-%m-%d")?;
    ensure!(
        monday.weekday() == Weekday::Mon
            && (monday + chrono::Days::new(6)).to_string() == date(&row["end"], false)?,
        "报告周无效"
    );
    ensure!(
        expected.is_null() || expected["start"] == key,
        "周起始日不一致"
    );
    let elapsed = (chrono::Local::now().date_naive() - monday)
        .num_days()
        .min(6);
    integer(&row["words"])?;
    number(&row["durationMinutes"])?;
    for key in [
        "outperformedPercent",
        "latestWriting",
        "highestDayWords",
        "highestDayWeekday",
        "longestDayMinutes",
        "longestDayWeekday",
    ] {
        if row.get(key).is_none() {
            row[key] = Value::Null;
        }
    }
    if row.get("trends").is_none() {
        row["trends"] = json!({});
    }
    let trends = &row["trends"];
    fields(trends, &["words", "durationMinutes", "outperformedPercent"])?;
    ensure!(
        trends
            .as_object()
            .unwrap()
            .values()
            .all(|x| x == "up" || x == "down"),
        "趋势无效"
    );
    let last = &row["latestWriting"];
    if !last.is_null() {
        fields(last, &["weekday", "period", "time"])?;
        ensure!(
            integer(&last["weekday"])? <= elapsed
                && last["period"]
                    .as_str()
                    .is_some_and(|s| s.encode_utf16().count() <= 20),
            "无效时段"
        );
        let time = last["time"].as_str().context("无效时间")?;
        ensure!(
            time.len() == 5 && NaiveTime::parse_from_str(time, "%H:%M").is_ok(),
            "无效时间"
        );
    }
    ensure!(
        row["outperformedPercent"].is_null() || number(&row["outperformedPercent"])? <= 100.0,
        "无效百分比"
    );
    for (peak, weekday, total) in [
        ("highestDayWords", "highestDayWeekday", "words"),
        ("longestDayMinutes", "longestDayWeekday", "durationMinutes"),
    ] {
        ensure!(
            row[weekday].is_null() || (!row[peak].is_null() && integer(&row[weekday])? <= elapsed),
            "星期不符"
        );
        ensure!(
            row[peak].is_null() || integer(&row[peak])? as f64 <= number(&row[total])?,
            "峰值超过合计"
        );
    }
    row["origin"] = json!("manual");
    Ok(Edit {
        week: true,
        key,
        row,
        expected,
    })
}
// Keep all fields for multi-device comparisons and optimistic edits. Only
// select the requested dates, using the same number conversion as the export.
pub(super) fn projection(week: bool) -> &'static str {
    static SQL: [std::sync::OnceLock<String>; 2] = [const { std::sync::OnceLock::new() }; 2];
    SQL[usize::from(week)].get_or_init(|| projection_sql(week))
}
fn projection_sql(week: bool) -> String {
    let (name, table, field) = if week {
        ("weeks", "writing_weeks", "start_date")
    } else {
        ("days", "writing_days", "day")
    };
    let sql = queries::WRITING;
    let start = sql.find(&format!("{name} AS (")).unwrap();
    let part = sql[start..]
        .split(&format!("FROM {table} ORDER BY"))
        .next()
        .unwrap();
    format!("WITH {part} FROM {table} WHERE {field} BETWEEN ?1 AND ?2 ORDER BY {field}) SELECT item FROM {name}")
}
fn same(x: &Value, y: &Value) -> bool {
    match (x, y) {
        (Value::Number(a), Value::Number(b)) => {
            a == b || ((a.is_f64() || b.is_f64()) && a.as_f64() == b.as_f64())
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|o| same(v, o)))
        }
        _ => x == y,
    }
}
pub enum Saved {
    Conflict(Value),
    Success(&'static str),
}
pub fn save(c: &Connection, edit: Edit) -> Result<Saved> {
    let raw = c
        .query_row(projection(edit.week), [&edit.key, &edit.key], |r| {
            r.get::<_, String>(0)
        })
        .optional()?;
    let mut prior = raw
        .as_deref()
        .map(serde_json::from_str::<Value>)
        .transpose()?
        .unwrap_or(Value::Null);
    if devices::enabled(c)? {
        let (kind, key) = if edit.week {
            ("weeklyReports", "start")
        } else {
            ("days", "date")
        };
        prior = devices::writing(c, "")?[kind]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row[key] == edit.key))
            .cloned()
            .unwrap_or_default();
    }
    let r = &edit.row;
    if !prior.is_null()
        && r.as_object()
            .unwrap()
            .iter()
            .all(|(k, v)| matches!(k.as_str(), "note" | "origin") || same(v, &prior[k]))
    {
        return Ok(Saved::Success("unchanged"));
    }
    if !same(&prior, &edit.expected) {
        return Ok(Saved::Conflict(prior));
    }
    let stamp = db::stamp();
    if edit.week {
        let last = &r["latestWriting"];
        let trend = &r["trends"];
        c.execute("INSERT OR REPLACE INTO writing_weeks VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,'manual',NULL)",params![
            edit.key,r["end"].as_str(),r["words"].as_i64(),r["durationMinutes"].as_f64(),r["outperformedPercent"].as_f64(),
            last["weekday"].as_i64(),last["period"].as_str(),last["time"].as_str(),r["highestDayWords"].as_i64(),r["highestDayWeekday"].as_i64(),
            r["longestDayMinutes"].as_i64(),r["longestDayWeekday"].as_i64(),trend["words"].as_str(),trend["durationMinutes"].as_str(),trend["outperformedPercent"].as_str()])?;
    } else {
        c.execute(
            "INSERT OR REPLACE INTO writing_days VALUES(?,?,?,'网页手动录入')",
            params![edit.key, r["words"].as_i64(), r["durationMinutes"].as_f64()],
        )?;
    }
    c.execute("INSERT INTO writing_revisions(scope,day,previous_json,current_json,recorded) VALUES(?,?,?,?,?)",params![if edit.week{"week"}else{"day"},edit.key,raw,r.to_string(),stamp])?;
    c.execute(
        "INSERT OR REPLACE INTO app_state VALUES('writing_last_success_at',?)",
        [stamp],
    )?;
    devices::view::prefer_local_edit(c, edit.week, &edit.key)?;
    db::rev(c, "writing", true)?;
    Ok(Saved::Success("saved"))
}
