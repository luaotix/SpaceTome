//! The dashboard and transfer preview share one device selection policy.
use super::*;
use combine::{Part, Selection};

type Groups = BTreeMap<String, Vec<Part>>;
struct Query<'a> {
    db: &'a Connection,
    w: &'a Workspace,
    scope: &'a str,
    lo: &'a str,
    hi: &'a str,
    apps: Option<&'a [String]>,
}
impl<'a> Query<'a> {
    fn new(c: &'a Connection, w: &'a Workspace, scope: &'a str) -> Result<Self> {
        ensure!(
            scope.is_empty() || w.devices.contains_key(scope),
            "设备来源不存在"
        );
        Ok(Self {
            db: c,
            w,
            scope,
            lo: START,
            hi: END,
            apps: None,
        })
    }
    fn range(mut self, lo: &'a str, hi: &'a str) -> Self {
        self.lo = lo;
        self.hi = hi;
        self
    }
    fn includes(&self, id: &str) -> bool {
        self.scope.is_empty() || self.scope == id
    }
    fn groups(
        &self,
        kind: &str,
        mut local: BTreeMap<String, Value>,
        small: bool,
        delta: bool,
        separate: bool,
    ) -> Result<Groups> {
        let mut days = Groups::new();
        let w = self.w;
        if delta && (!self.includes(&w.local) || local.is_empty()) {
            // Imported/undo revisions already force a complete refresh.
            // Local input cannot change a frozen or foreign device scope.
            return Ok(days);
        }
        if w.devices[&w.local].origin == "branch" {
            let mut changed = BTreeMap::new();
            for (day, v) in local {
                if let Some(r) = records::branch(self.db, kind, &day, small, &v)? {
                    changed.insert(day, r);
                }
            }
            local = changed;
        }
        let simple = matches!(kind, KB | SPACE | CLIPBOARD);
        // Local desktop totals already contain the installation snapshot.
        let split = w.host() && (separate || self.scope == w.local);
        let need_base =
            split || !simple || self.includes(&w.anchor) && !w.host() || self.scope == w.anchor;
        // Filter on the read side of the immutable daily JSON. Keep absent,
        // null and empty maps distinct, just like the native v4 app index.
        let column = if self.apps.is_some() {
            "CASE json_type(body,'$.appStats')
             WHEN 'object' THEN json_object('date',day,'appStats',json((
                SELECT json_group_object(a.key,json(a.value))
                FROM json_each(body,'$.appStats') a
                WHERE a.key IN (SELECT value FROM json_each(?7)))))
             WHEN 'null' THEN json_object('date',day,'appStats',NULL)
             ELSE json_object('date',day) END"
        } else if small {
            "summary"
        } else {
            "body"
        };
        let sql = format!(
            "SELECT day,owner,{column},digest,base FROM device_current
            WHERE kind=?1 AND day BETWEEN ?2 AND ?3 AND (?4 OR owner!=?5)
            AND (?6='' OR owner=?6 OR owner=?5)
            ORDER BY day,owner=?5 DESC,id"
        );
        let (lo, hi) = if delta {
            let Some((first, _)) = local.first_key_value() else {
                return Ok(days);
            };
            (first.as_str(), local.last_key_value().unwrap().0.as_str())
        } else {
            (self.lo, self.hi)
        };
        let mut q = self.db.prepare_cached(&sql)?;
        let mut it = match self.apps {
            Some(apps) => q.query(params![
                kind,
                lo,
                hi,
                need_base,
                w.anchor,
                self.scope,
                serde_json::to_string(apps)?
            ])?,
            None => q.query(params![kind, lo, hi, need_base, w.anchor, self.scope])?,
        };
        let mut bases = BTreeMap::new();
        while let Some(row) = it.next()? {
            let day: String = row.get(0)?;
            if delta && !local.contains_key(&day) {
                continue;
            }
            let owner: String = row.get(1)?;
            let data: String = row.get(2)?;
            let part = Part {
                owner: owner.clone(),
                value: serde_json::from_str(&data)?,
                digest: row.get(3)?,
                base: row.get(4)?,
            };
            if owner == w.anchor {
                if let Some(native) = local.get(&day) {
                    if w.host() && (split || !simple) {
                        let mut normalized = native.clone();
                        if let Some(o) = normalized.as_object_mut() {
                            o.remove("revision");
                        }
                        if let Some(changed) =
                            records::split(self.db, kind, &day, &normalized, &part.value)?
                        {
                            local.insert(day.clone(), changed);
                        } else {
                            local.remove(&day);
                        }
                    }
                }
                bases.insert(day.clone(), part.digest.clone());
            }
            if self.includes(&owner) {
                days.entry(day).or_default().push(part);
            }
        }
        if self.includes(&w.local) {
            for (date, mut v) in local {
                if let Some(o) = v.as_object_mut() {
                    o.remove("revision");
                }
                let p = Part::new(
                    &w.local,
                    kind,
                    v,
                    bases.get(&date).map_or("", String::as_str),
                );
                days.entry(date).or_default().push(p);
            }
        }
        Ok(days)
    }
    fn pick(&self, k: &str, d: &str, items: &[Part]) -> Result<Selection> {
        combine::select(self.db, self.w, k, d, items, None)
    }
    fn project(
        &self,
        name: &str,
        rows: &mut Value,
        brief: bool,
        delta: bool,
        revision: i64,
    ) -> Result<()> {
        let mut local = BTreeMap::new();
        let mut versions = BTreeMap::new();
        for mut row in rows
            .take()
            .as_array_mut()
            .context("统计日列表无效")?
            .drain(..)
        {
            let day = row[field(name)]
                .as_str()
                .context("记录日期缺失")?
                .to_owned();
            if let Some(v) = row.as_object_mut().unwrap().remove("revision") {
                versions.insert(day.clone(), v);
            }
            local.insert(day, row);
        }
        let days = self.groups(name, local, brief, delta, false)?;
        let mut result = Vec::with_capacity(days.len());
        for (d, parts) in days {
            let picked = self.pick(name, &d, &parts)?;
            let mut r = picked.selected;
            if !WRITING.contains(&name) {
                let ver = if parts.len() == 1 && parts[0].owner == self.w.local {
                    versions.remove(&d).unwrap_or(json!(revision))
                } else {
                    json!(revision)
                };
                r["revision"] = ver;
                r["deviceIds"] = json!(picked.used);
                if picked.pending {
                    r["devicePending"] = json!(true);
                }
                if picked.shared {
                    r["deviceShared"] = json!(true);
                }
            }
            result.push(r);
        }
        *rows = Value::Array(result);
        Ok(())
    }
}
fn fill_meta(
    c: &Connection,
    w: &Workspace,
    name: &str,
    scope: &str,
    item: &mut Value,
) -> Result<()> {
    let meta = Workspace::metadata(c)?;
    let has = item["days"].as_array().is_some_and(|a| !a.is_empty());
    if scope == w.anchor || item["displaySettings"].is_null() {
        if !meta[name]["displaySettings"].is_null() {
            item["displaySettings"] = meta[name]["displaySettings"].clone();
        }
    }
    if has || item["delta"] == true && (!w.host() || !scope.is_empty()) {
        if item["lastSuccessAt"].is_null() || !scope.is_empty() {
            item["lastSuccessAt"] = json!(if !w.last_import.is_empty() {
                &w.last_import
            } else {
                &w.started
            });
        }
        if !scope.is_empty() || item["status"] == "empty" || item["status"].is_null() {
            item["status"] = json!("ok");
            item["error"] = json!("");
        } else if item["status"] == "error" {
            item["status"] = json!("stale");
        }
    } else if !scope.is_empty() && item["delta"] != true {
        item["status"] = json!("empty");
    }
    if !scope.is_empty() && scope != w.local {
        for f in [
            "files",
            "directActive",
            "directEnabled",
            "localSource",
            "error",
            "lastAttemptAt",
        ] {
            item.as_object_mut().unwrap().remove(f);
        }
    }
    Ok(())
}
fn recompute_wind(days: &[Value]) -> Result<Value> {
    let mut chars = 0i64;
    let mut current = 0u32;
    let mut longest = 0;
    let mut last = None;
    let mut first = None;
    for r in days {
        let Some(n) = r["totalChars"].as_i64() else {
            continue;
        };
        if n <= 0 {
            continue;
        }
        let d = chrono::NaiveDate::parse_from_str(r["date"].as_str().unwrap(), "%Y-%m-%d")?;
        chars = chars.checked_add(n).context("字数溢出")?;
        current = if d.pred_opt() == last { current + 1 } else { 1 };
        longest = longest.max(current);
        first.get_or_insert(d);
        last = Some(d);
    }
    Ok(
        json!({"total_chars":chars,"first_day":first.map(|d|d.to_string()),"streak_max":longest,"streak_current":current,"streak_last_day":last.map(|d|d.to_string())}),
    )
}
pub(super) fn wind_peaks(c: &Connection) -> Result<BTreeMap<String, f64>> {
    let mut stmt=c.prepare("SELECT owner,peak FROM device_wind_peaks p JOIN device_batches b ON b.id=p.batch WHERE b.undone IS NULL ORDER BY p.batch")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
fn wind_summary(c: &Connection, w: &Workspace, scope: &str, item: &Value) -> Result<Value> {
    let days = item["days"].as_array().context("清风日期缺失")?;
    let mut m = recompute_wind(days)?;
    let historical = Workspace::metadata(c)?[WIND]["meta"].clone();
    let used = days
        .iter()
        .flat_map(|r| {
            r["deviceIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
        })
        .collect::<BTreeSet<_>>();
    if used.len() == 1 && used.contains(w.anchor.as_str()) && historical["total_chars"].is_number()
    {
        return Ok(historical);
    }
    let base = historical["max_speed"].as_f64();
    let mut peak = base.filter(|_| used.contains(w.anchor.as_str()));
    let local = item["meta"]["max_speed"].as_f64();
    if used.contains(w.local.as_str())
        && (!w.host() || scope.is_empty() || local > base)
        && local > peak
    {
        peak = local;
    }
    for (id, n) in wind_peaks(c)? {
        if used.contains(id.as_str()) && Some(n) > peak {
            peak = Some(n);
        }
    }
    if let Some(value) = peak {
        m["max_speed"] = json!(value);
    }
    Ok(m)
}

pub fn source(c: &Connection, scope: &str, name: &str, detail: bool, since: i64) -> Result<Value> {
    let since = super::since(c, name, since)?;
    let Some(w) = Workspace::get(c)? else {
        return queries::source(c, name, detail, since);
    };
    let view = Query::new(c, &w, scope)?;
    if scope.is_empty() && w.host() && !has_foreign(c, &w, name)? {
        return queries::source(c, name, detail, since);
    }
    let mut res = queries::source(c, name, detail, since)?;
    let ver = res["revision"].as_i64().unwrap();
    let item = &mut res["source"];
    let delta = item["delta"] == true;
    view.project(name, &mut item["days"], !detail, delta, ver)?;
    fill_meta(c, &w, name, scope, item)?;
    if name == WIND {
        if !delta {
            item["meta"] = wind_summary(c, &w, scope, item)?;
        } else if item["days"].as_array().is_some_and(Vec::is_empty) {
            // A delta with no day changes inherits the previously scoped
            // metadata. Never replace it with an unrelated native report.
            item.as_object_mut().unwrap().remove("meta");
        } else {
            let mut all = source(c, scope, name, false, 0)?;
            item["status"] = all["source"]["status"].take();
            item["meta"] = all["source"]["meta"].take();
        }
    }
    Ok(res)
}
// A missing day (or an old total without a full hourly breakdown) is not
// a day of zero activity. Resolve each series on its own calendar coverage.
fn valid_hours<'a>(row: &'a Value, field: &str) -> Option<&'a [Value]> {
    let hours = row[field].as_array()?;
    (hours.len() == 24 && hours.iter().all(Value::is_u64)).then_some(hours)
}

fn panel_hours(rows: &[Value], field: &str, date: Option<&str>) -> Option<[u64; 24]> {
    let mut bins = [0u64; 24];
    let mut present = false;
    for row in rows
        .iter()
        .filter(|row| date.is_none_or(|day| row["date"] == day))
    {
        let Some(values) = valid_hours(row, field) else {
            continue;
        };
        for (bin, n) in bins.iter_mut().zip(values) {
            *bin = bin.checked_add(n.as_u64()?)?;
        }
        present = true;
    }
    present.then_some(bins)
}

fn panel_mean(rows: &[Value], field: &str, today: chrono::NaiveDate) -> Option<[f64; 24]> {
    let first = today.checked_sub_days(chrono::Days::new(30))?;
    let mut sums = [0u128; 24];
    let mut days = 0u64;
    for row in rows {
        let Some(day) = row["date"]
            .as_str()
            .and_then(|d| d.parse::<chrono::NaiveDate>().ok())
        else {
            continue;
        };
        if !(first..today).contains(&day) {
            continue;
        }
        let Some(hours) = valid_hours(row, field) else {
            continue;
        };
        for (sum, value) in sums.iter_mut().zip(hours) {
            *sum += u128::from(value.as_u64()?);
        }
        days += 1;
    }
    (days > 0).then(|| sums.map(|n| n as f64 / days as f64))
}

#[test]
fn panel_mean_uses_previous_calendar_days_and_real_zeroes() {
    let day = "2026-01-02".parse().unwrap();
    let rows = [
        json!({"date":"2025-12-02","hours":vec![31;24]}),
        json!({"date":"2025-12-03","hours":vec![5;24]}),
        json!({"date":"2025-12-04","hours":vec![0;24]}),
        json!({"date":"2025-12-05","totalChars":500}),
        json!({"date":"2025-12-06","hours":vec![1;23]}),
        json!({"date":"2025-12-07","hours":vec![-1;24]}),
        json!({"date":"2026-01-01","hourlyKeyPresses":vec![7;24]}),
        json!({"date":"2026-01-02","hours":vec![20;24]}),
        json!({"date":"2026-01-03","hours":vec![20;24]}),
    ];
    assert_eq!(panel_mean(&rows, "hours", day), Some([2.5; 24]));
    assert_eq!(panel_mean(&rows, "hourlyKeyPresses", day), Some([7.; 24]));
    assert_eq!(panel_mean(&rows[3..], "hours", day), None);
}
// No text, application names or daily history leave the service for the tray.
#[path = "view/panel_cache.rs"]
mod panel_cache;
pub use panel_cache::PanelCache;

// Daily writing takes priority, including an explicit zero. A weekly peak
// can supply the missing day if its report starts in the last seven days.
pub(crate) fn readout_writing(c: &Connection, day: chrono::NaiveDate) -> Result<Value> {
    let today = day.to_string();
    let from = day
        .checked_sub_days(chrono::Days::new(6))
        .unwrap_or(chrono::NaiveDate::MIN)
        .to_string();
    let mut result = json!({"days":[],"weeklyReports":[]});
    if let Some(w) = Workspace::get(c)? {
        for (kind, start) in [(DAY, &today), (WEEK, &from)] {
            let mut stmt = c.prepare_cached(crate::writing::projection(kind == WEEK))?;
            let mut rows = stmt.query([start, &today])?;
            let mut values = Vec::new();
            while let Some(row) = rows.next()? {
                values.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
            }
            result[kind] = Value::Array(values);
            Query::new(c, &w, "")?.range(start, &today).project(
                kind,
                &mut result[kind],
                false,
                false,
                0,
            )?;
        }
    } else {
        let mut stmt = c.prepare_cached(
            "SELECT day,words,NULL FROM writing_days WHERE day=?1
             UNION ALL
             SELECT start_date,highest_day_words,highest_day_weekday FROM writing_weeks
             WHERE start_date BETWEEN ?2 AND ?1 AND highest_day_weekday IS NOT NULL
             ORDER BY 1",
        )?;
        let mut rows = stmt.query([today, from])?;
        let mut weeks = Vec::new();
        while let Some(row) = rows.next()? {
            let date: String = row.get(0)?;
            let words: u64 = row.get(1)?;
            if let Some(offset) = row.get::<_, Option<u64>>(2)? {
                weeks
                    .push(json!({"start":date,"highestDayWords":words,"highestDayWeekday":offset}));
            } else {
                result[DAY] = json!([{"date":date,"words":words}]);
            }
        }
        result[WEEK] = Value::Array(weeks);
    }
    Ok(result)
}

// Same device choices as the overview, restricted to the score's history window.
pub(crate) fn readout_days(c: &Connection, name: &str, start: &str, end: &str) -> Result<Value> {
    let mut stmt = c.prepare_cached("SELECT summary FROM activity_days WHERE source=?1 AND day BETWEEN ?2 AND ?3 AND revision>0 ORDER BY day")?;
    let mut rows = stmt.query(params![name, start, end])?;
    let mut days = Vec::new();
    while let Some(row) = rows.next()? {
        days.push(serde_json::from_str::<Value>(&row.get::<_, String>(0)?)?);
    }
    let mut days = Value::Array(days);
    if let Some(w) = Workspace::get(c)? {
        if !w.host() || has_foreign(c, &w, name)? {
            Query::new(c, &w, "")?.range(start, end).project(
                name,
                &mut days,
                true,
                false,
                db::rev(c, name, false)?,
            )?;
        }
    }
    Ok(days)
}

// Return aggregates only. Do not send the list of applications, daily rows
// or writing evidence to the launcher. Missing counts stay distinct from zero.
fn panel_clicks(row: &Value) -> Option<u64> {
    [
        "leftClicks",
        "rightClicks",
        "middleClicks",
        "sideBackClicks",
        "sideForwardClicks",
    ]
    .iter()
    .filter_map(|k| row[*k].as_u64())
    .reduce(u64::saturating_add)
}
fn panel_writing(source: &Value, date: chrono::NaiveDate) -> [Option<u64>; 2] {
    let day = date.to_string();
    let records = source["days"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    // Same precedence as the writing overview: an explicit day wins over
    // the weekly peak. Lifetime snapshots already include the earlier days.
    let current = records
        .iter()
        .find(|r| r["date"] == day)
        .and_then(|r| r["words"].as_u64())
        .or_else(|| {
            source["weeklyReports"].as_array()?.iter().find_map(|r| {
                let start = r["start"].as_str()?.parse::<chrono::NaiveDate>().ok()?;
                let offset = r["highestDayWeekday"].as_u64()?;
                (offset < 7 && date.signed_duration_since(start).num_days() == offset as i64)
                    .then(|| r["highestDayWords"].as_u64())
                    .flatten()
            })
        });
    let total = source["summaries"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .filter_map(|r| Some((r["asOf"].as_str()?, r["totalWords"].as_u64()?)))
                .max_by_key(|r| r.0)
                .map(|r| r.1)
        })
        .or_else(|| {
            records
                .iter()
                .filter_map(|r| r["words"].as_u64())
                .reduce(u64::saturating_add)
        });
    [current, total]
}
#[test]
fn panel_keeps_sources_and_missing_values_distinct() {
    let date = "2026-01-07".parse().unwrap();
    let mut words = json!({"days":[],"weeklyReports":[{"start":"2026-01-05","highestDayWeekday":2,"highestDayWords":730}]});
    assert_eq!(panel_writing(&words, date), [Some(730), None]);
    words["days"] = json!([{"date":"2026-01-04","words":920},{"date":"2026-01-07","words":0}]);
    assert_eq!(panel_writing(&words, date), [Some(0), Some(920)]);
    words["summaries"] =
        json!([{"asOf":"2026-01-06","totalWords":8000},{"asOf":"2026-01-05","totalWords":7500}]);
    assert_eq!(panel_writing(&words, date), [Some(0), Some(8000)]);
    assert_eq!(panel_clicks(&json!({"scrollDistance":99})), None);
    assert_eq!(
        panel_clicks(
            &json!({"leftClicks":90,"rightClicks":5,"middleClicks":4,"sideBackClicks":1,"sideForwardClicks":2,"appStats":{"x":{"LeftClicks":90}}})
        ),
        Some(102)
    );
}
pub fn panel(c: &Connection, stale: bool) -> Result<Value> {
    let date = chrono::Local::now().date_naive();
    let today = date.to_string();
    let keyboard = source(c, "", KB, false, 0)?;
    let wind = source(c, "", WIND, false, 0)?;
    let input = &wind["source"];
    let keys = keyboard["source"]["days"]
        .as_array()
        .context("键击记录缺失")?;
    let chars = input["days"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let current = |rows: &[Value], field: &str| {
        rows.iter()
            .find(|r| r["date"] == today)
            .and_then(|r| r[field].as_u64())
    };
    let total = |rows: &[Value], field: &str| {
        rows.iter()
            .try_fold(0u64, |n, r| n.checked_add(r[field].as_u64()?))
    };
    let clicks = [
        keys.iter()
            .find(|r| r["date"] == today)
            .and_then(panel_clicks),
        keys.iter()
            .filter_map(panel_clicks)
            .reduce(u64::saturating_add),
    ];
    let words = panel_writing(&writing(c, "")?, date);
    let lifetime = input["meta"]["total_chars"].as_u64().or_else(|| {
        if chars.is_empty() {
            None
        } else {
            total(chars, "totalChars")
        }
    });
    let hours = [Some(today.as_str()), None].map(|day| {
        [
            panel_hours(chars, "hours", day),
            panel_hours(keys, "hourlyKeyPresses", day),
        ]
    });
    let mean = [
        panel_mean(chars, "hours", date),
        panel_mean(keys, "hourlyKeyPresses", date),
    ];
    let stale = stale || matches!(input["status"].as_str(), Some("error" | "stale"));
    Ok(
        json!({"day":today,"clicks":clicks,"writing":words,"keys":total(keys,"keyPresses"), "todayKeys":current(keys,"keyPresses"),
      "chars":current(chars,"totalChars"),"totalChars":lifetime,"hours":hours,"mean":mean,"stale":stale}),
    )
}
fn has_foreign(c: &Connection, w: &Workspace, k: &str) -> Result<bool> {
    Ok(
        c.prepare_cached("SELECT 1 FROM device_current WHERE owner<>? AND kind=? LIMIT 1")?
            .exists(params![w.anchor, k])?,
    )
}
pub fn keyboard(
    c: &Connection,
    scope: &str,
    start: &str,
    end: &str,
    apps: Vec<String>,
) -> Result<Value> {
    let Some(w) = Workspace::get(c)? else {
        return queries::keyboard(c, start, end, apps);
    };
    if scope.is_empty() && w.host() && !has_foreign(c, &w, KB)? {
        return queries::keyboard(c, start, end, apps);
    }
    let mut view = Query::new(c, &w, scope)?.range(start, end);
    // The local post-cutover scope and an independently forked copy must
    // subtract the full pre-existing row before filtering applications.
    let can_filter = !(apps.is_empty()
        || w.host() && scope == w.local
        || w.devices[&w.local].origin == "branch" && view.includes(&w.local));
    if can_filter {
        view.apps = Some(&apps);
    }
    let mut res = if view.includes(&w.local) {
        queries::keyboard(
            c,
            start,
            end,
            if can_filter { apps.clone() } else { vec![] },
        )?
    } else {
        json!({"projection":if apps.is_empty() {"detail"}else{"app"},
            "revision":db::rev(c, KB, false)?,"lastSuccessAt":w.started,"days":[]})
    };
    let revision = res["revision"].as_i64().unwrap();
    view.project(KB, &mut res["days"], false, false, revision)?;
    if !apps.is_empty() {
        res["projection"] = json!("app");
        for row in res["days"].as_array_mut().unwrap() {
            if !can_filter {
                if let Some(m) = row.get_mut("appStats").and_then(Value::as_object_mut) {
                    m.retain(|k, _| apps.contains(k));
                }
            }
            if let Some(fields) = row.as_object_mut() {
                fields.retain(|k, _| k == "date" || k == "appStats");
            }
        }
    }
    Ok(res)
}
pub(crate) fn readout_space(c: &Connection, start: &str) -> Result<Value> {
    if let Some(w) = Workspace::get(c)? {
        // Keep the original start date and the complete device conflict policy.
        if !w.host() || has_foreign(c, &w, SPACE)? {
            return space(c, "", 0);
        }
    }
    queries::space_since_day(c, 0, start)
}
pub fn clipboard(c: &Connection, scope: &str, lo: &str, hi: &str) -> Result<Value> {
    let mut rows = Value::Array(clipboard_stats::local(c, lo, hi)?);
    if let Some(w) = Workspace::get(c)? {
        Query::new(c, &w, scope)?
            .range(lo, hi)
            .project(CLIPBOARD, &mut rows, false, false, 0)?;
    } else {
        ensure!(scope.is_empty(), "设备来源不存在");
    }
    Ok(json!({"days":rows,"today":db::today()}))
}
pub fn space(c: &Connection, scope: &str, since: i64) -> Result<Value> {
    let since = super::since(c, SPACE, since)?;
    let Some(w) = Workspace::get(c)? else {
        return queries::space(c, since);
    };
    if scope.is_empty() && w.host() && !has_foreign(c, &w, SPACE)? {
        return queries::space(c, since);
    }
    let view = Query::new(c, &w, scope)?;
    let mut value = records::spaces(c, since)?;
    let ver = value["revision"].as_i64().unwrap();
    let delta = value["delta"] == true;
    view.project(SPACE, &mut value["days"], false, delta, ver)?;
    if delta {
        project_action_totals(&view, &mut value)?;
        // The receiving store keeps the original start and adjusts it if
        // the first recorded day appeared while this page was already open.
        value.as_object_mut().unwrap().remove("started");
        return Ok(value);
    }
    let mut totals = BTreeMap::<i64, [i64; 2]>::new();
    for d in value["days"].as_array().unwrap() {
        for action in d["actions"].as_array().context("空格记录不完整")? {
            let v = totals
                .entry(action["id"].as_i64().context("动作编号无效")?)
                .or_default();
            for (i, k) in ["left", "right"].iter().enumerate() {
                v[i] = v[i]
                    .checked_add(action[*k].as_i64().context("计数无效")?)
                    .context("动作合计超限")?;
            }
        }
    }
    value["actions"] = Value::Array(
        totals
            .into_iter()
            .map(|(id, [l, r])| json!({"id":id,"left":l,"right":r}))
            .collect(),
    );
    if let Some(d) = value["days"][0]["date"].as_str() {
        let original = Workspace::metadata(c)?["started"]
            .as_str()
            .unwrap_or("")
            .to_string();
        value["started"] = if original.starts_with(d) {
            json!(original)
        } else {
            json!(format!("{d} 00:00"))
        };
    } else {
        value["started"] = json!("");
    }
    Ok(value)
}

fn project_action_totals(q: &Query<'_>, snapshot: &mut Value) -> Result<()> {
    let mut totals = BTreeMap::<i64, [i64; 2]>::new();
    let w = q.w;
    if q.includes(&w.local) {
        for a in snapshot["actions"].as_array().context("本机动作合计缺失")? {
            totals.insert(
                a["id"].as_i64().context("编号缺失")?,
                [
                    a["left"].as_i64().context("左侧次数缺失")?,
                    a["right"].as_i64().context("右侧次数缺失")?,
                ],
            );
        }
    }
    let mut stmt = q.db.prepare_cached(
        "SELECT owner,action,presses_left,presses_right FROM device_action_totals",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let owner: String = r.get(0)?;
        let sign = if owner == w.anchor && w.host() {
            if q.scope == w.local {
                -1
            } else if q.scope == w.anchor {
                1
            } else {
                0
            }
        } else if !q.includes(&owner) {
            0
        } else if owner == w.local {
            -1
        } else {
            1
        };
        if sign == 0 {
            continue;
        }
        let pair = totals.entry(r.get(1)?).or_default();
        for (i, v) in pair.iter_mut().enumerate() {
            let n: i64 = r.get(i + 2)?;
            *v = v.checked_add(sign * n).context("动作合计溢出")?;
            ensure!((0..=MAX).contains(v), "动作合计与历史基线不符");
        }
    }
    snapshot["actions"] = Value::Array(
        totals
            .into_iter()
            .filter(|(_, v)| *v != [0, 0])
            .map(|(id, [l, r])| json!({"id":id,"left":l,"right":r}))
            .collect(),
    );
    Ok(())
}
pub fn writing(c: &Connection, scope: &str) -> Result<Value> {
    let mut result = queries::writing(c)?;
    let Some(w) = Workspace::get(c)? else {
        return Ok(result);
    };
    let view = Query::new(c, &w, scope)?;
    let mut has = false;
    for k in WRITING {
        view.project(k, &mut result[k], false, false, 0)?;
        has |= result[k].as_array().is_some_and(|x| !x.is_empty());
    }
    result["status"] = json!(if has { "ok" } else { "empty" });
    if !w.host() && view.includes(&w.anchor) {
        let meta = Workspace::metadata(c)?;
        result["evidence"] = meta["writing"]["evidence"].clone();
        if result["lastSuccessAt"].is_null() {
            result["lastSuccessAt"] = meta["writing"]["lastSuccessAt"].clone();
        }
    } else if !scope.is_empty() && scope != w.anchor {
        result["evidence"] = json!([]);
    }
    Ok(result)
}
pub fn snapshot(
    c: &Connection,
    scope: &str,
    local: bool,
    detail: bool,
    icons: bool,
    sv: i64,
    wv: i64,
) -> Result<Value> {
    let Some(w) = Workspace::get(c)? else {
        return queries::snapshot(c, local, detail, icons, sv, wv);
    };
    let mut v = queries::frame(c, json!({}))?;
    let src = &mut v["sources"];
    src["space"] = space(c, scope, sv)?;
    if wv != db::rev(c, "writing", false)? {
        src["writing"] = writing(c, scope)?;
    }
    if !local {
        for k in [KB, WIND] {
            src[k] = source(c, scope, k, detail, 0)?["source"].take();
        }
        if icons {
            src[KB]["appIcons"] = queries::icons(c)?;
        }
    }
    v["devices"] = info(&w, scope);
    // An indexed high-water date for the header. The full per-day breakdown
    // is read separately when the user opens the calendar or source panel.
    let other: Option<String> = c.query_row(
        "SELECT max(day) FROM device_current WHERE owner<>?1 AND owner<>?2",
        [&w.local, &w.anchor],
        |r| r.get(0),
    )?;
    v["devices"]["otherThrough"] = json!(other);
    Ok(v)
}
pub(super) fn info(w: &Workspace, scope: &str) -> Value {
    json!({"local":w.local,"devices":w.devices.values().collect::<Vec<_>>(),"scope":scope,"epoch":w.epoch,
        "lastImport":w.last_import,"format":FORMAT,"edition":space_core::EDITION,"version":space_core::VERSION})
}

pub fn terms(
    c: &Connection,
    profile: &Path,
    scope: &str,
    day: &str,
    period: &str,
    collecting: bool,
    failed: bool,
) -> Result<Value> {
    let Some(w) = Workspace::get(c)? else {
        return Ok(words::read(profile, day, period, collecting, failed));
    };
    if w.host() && scope.is_empty() && !has_foreign(c, &w, WORDS)? {
        return Ok(words::read(profile, day, period, collecting, failed));
    }
    let lo = match period {
        "day" => day.into(),
        "all" => START.into(),
        _ => chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")?
            .checked_sub_days(chrono::Days::new(if period == "7" { 6 } else { 29 }))
            .map_or_else(|| START.into(), |v| v.to_string()),
    };
    let data = paths::at(profile, &["Data", "SpaceData"])?;
    let native = records::word_rows(&data, &lo, day);
    let unavailable = native.is_err();
    let (local, mut meta) = native.unwrap_or_default();
    let view = Query::new(c, &w, scope)?.range(&lo, day);
    let groups = view.groups(
        WORDS,
        local.into_iter().map(|((_, d), v)| (d, v)).collect(),
        false,
        false,
        false,
    )?;
    let mut amounts = BTreeMap::<String, i64>::new();
    let mut pending = false;
    for (d, parts) in &groups {
        let picked = view.pick(WORDS, d, parts)?;
        pending |= picked.pending;
        for (word, hits) in picked.selected.as_object().context("词频异常")? {
            let count = amounts.entry(word.clone()).or_default();
            *count = count
                .checked_add(hits.as_i64().context("词频无效")?)
                .context("词频超限")?;
        }
    }
    if meta.is_null() || meta["updated"].is_null() || scope == w.anchor {
        meta = words::public_meta(&Workspace::metadata(c)?["words"]);
    }
    if meta.is_null() {
        meta = json!({});
    }
    let mut first = c.query_row(
        "SELECT min(day) FROM device_current WHERE kind='words' AND (?1='' OR owner=?1)",
        [scope],
        |r| r.get::<_, Option<String>>(0),
    )?;
    let active_file = words::file(&data)?;
    if view.includes(&w.local) && !unavailable && active_file.try_exists()? {
        let local_first: Option<String> = db::open(&active_file, false, false)?.query_row(
            "SELECT min(day) FROM daily_words",
            [],
            |r| r.get(0),
        )?;
        if local_first.is_some() && (first.is_none() || local_first < first) {
            first = local_first;
        }
    }
    meta["status"] = json!(if unavailable {
        "unavailable"
    } else if first.is_none() {
        "missing"
    } else {
        "ok"
    });
    Ok(
        json!({"day":day,"first":first.unwrap_or_default(),"period":period,"terms":amounts.into_iter().collect::<Vec<_>>(),
        "meta":meta,"collecting":collecting,"failed":failed||unavailable,"devicePending":pending}),
    )
}

fn metrics(k: &str, v: &Value) -> Value {
    let sum = |keys: &[&str]| {
        keys.iter()
            .try_fold(0i64, |a, k| a.checked_add(v[*k].as_i64()?))
    };
    match k {
        KB => {
            json!({"keys":v["keyPresses"],"clicks":sum(&["leftClicks","rightClicks","middleClicks","sideBackClicks","sideForwardClicks"]),"peak":v["peakKPS"]})
        }
        CLIPBOARD => {
            let count = |key: &str| {
                v[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_i64)
                    .fold(0i64, i64::saturating_add)
            };
            json!({"copies":count("copyHours"),"pastes":count("pasteHours")})
        }
        SPACE => {
            json!({"spaces":sum(&["left","right"]),"actions":sum(&["leftCombo","rightCombo"])})
        }
        WIND => {
            json!({"chars":v["totalChars"],"commits":v["commitCount"],"activeMillis":v["activeMillis"]})
        }
        WORDS => {
            json!({"terms":v.as_object().map_or(0,|m|m.len()),"hits":v.as_object().into_iter().flat_map(|m|m.values()).filter_map(Value::as_i64).fold(0i64,i64::saturating_add)})
        }
        DAY | WEEK => json!({"words":v["words"],"minutes":v["durationMinutes"]}),
        TOTAL => json!({"words":v["totalWords"],"minutes":v["totalMinutes"]}),
        _ => json!({"writingDays":v["writingDays"],"totalHours":v["totalHours"]}),
    }
}

fn local_kind(c: &Connection, data: &Path, kind: &str) -> Result<BTreeMap<String, Value>> {
    let mut result = BTreeMap::new();
    let mut r = match kind {
        KB | WIND => queries::source(c, kind, false, 0)?["source"]["days"].take(),
        CLIPBOARD => Value::Array(clipboard_stats::local(c, START, END)?),
        SPACE => records::spaces(c, 0)?["days"].take(),
        WORDS => {
            return Ok(records::word_rows(data, START, END)?
                .0
                .into_iter()
                .map(|((_, d), v)| (d, v))
                .collect())
        }
        _ => queries::writing(c)?[kind].take(),
    };
    for row in r.as_array_mut().context("统计记录异常")?.drain(..) {
        result.insert(
            row[field(kind)].as_str().context("日期缺失")?.to_owned(),
            row,
        );
    }
    Ok(result)
}
fn parts_for(c: &Connection, w: &Workspace, data: &Path, k: &str, d: &str) -> Result<Vec<Part>> {
    let mut native = local_kind(c, data, k)?;
    native.retain(|day, _| day == d);
    Ok(Query::new(c, w, "")?
        .range(d, d)
        .groups(k, native, false, false, true)?
        .remove(d)
        .unwrap_or_default())
}
fn issue(k: &str, d: &str, parts: &[Part], s: &Selection) -> Value {
    let options = parts
        .iter()
        .map(|p| {
            json!({"owner":p.owner,"data":metrics(k,&p.value),"hash":&p.digest[..8],
       "report":if WRITING.contains(&k){p.value.clone()}else{Value::Null}})
        })
        .collect::<Vec<_>>();
    json!({"kind":k,"label":title(k),"day":d,"options":options,"signature":s.signature,"current":s.used})
}
fn quarantine(c: &Connection) -> Result<Vec<Value>> {
    let mut q=c.prepare("SELECT r.id,r.kind,r.day,r.owner,r.quarantine,r.digest,r.body FROM device_rows r
        JOIN device_batches b ON b.id=r.batch WHERE b.undone IS NULL AND r.quarantine<>'' AND NOT EXISTS
        (SELECT 1 FROM device_choices x JOIN device_batches p ON x.batch=p.id WHERE p.undone IS NULL AND x.signature='row-'||r.id)
        ORDER BY r.id")?;
    let mut rows = q.query([])?;
    let mut list = vec![];
    while let Some(r) = rows.next()? {
        let k: String = r.get(1)?;
        list.push(json!({"row":r.get::<_,i64>(0)?,"kind":k,"label":title(&k),"day":r.get::<_,String>(2)?,
          "owner":r.get::<_,String>(3)?,"reason":r.get::<_,String>(4)?,"digest":r.get::<_,String>(5)?,
          "data":metrics(&k,&serde_json::from_str(&r.get::<_,String>(6)?)?)}));
    }
    // A legacy counter can be subtracted even if its peak was hidden by
    // the higher original peak. This notice never suppresses the known counts.
    let mut q=c.prepare("SELECT r.id,r.day,r.owner,r.digest,r.summary FROM device_current r
      JOIN device_info i ON i.id=r.owner WHERE r.kind='keystats' AND i.origin='legacy'
      AND json_extract(r.summary,'$.unverifiedPeak')=1 AND NOT EXISTS
        (SELECT 1 FROM device_choices x JOIN device_batches p ON x.batch=p.id WHERE p.undone IS NULL AND x.signature='row-'||r.id)
        ORDER BY r.id")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let summary: Value = serde_json::from_str(&r.get::<_, String>(4)?)?;
        list.push(json!({"row":r.get::<_,i64>(0)?,"kind":KB,"label":"历史峰值","day":r.get::<_,String>(1)?,
           "owner":r.get::<_,String>(2)?,"reason":"历史峰值不明","digest":r.get::<_,String>(3)?,
           "data":metrics(KB,&summary),"countsIncluded":true}));
    }
    Ok(list)
}
pub fn conflicts(c: &Connection, data: &Path) -> Result<(Vec<Value>, Value)> {
    let w = Workspace::require(c)?;
    let q = Query::new(c, &w, "")?;
    let mut problems = quarantine(c)?;
    for k in [WIND, WORDS, DAY, WEEK, TOTAL, HIST] {
        let rows = q.groups(k, local_kind(c, data, k)?, false, false, true)?;
        for (d, parts) in rows {
            let s = q.pick(k, &d, &parts)?;
            if s.pending {
                problems.push(issue(k, &d, &parts, &s));
            }
        }
    }
    Ok((problems, info(&w, "")))
}

pub fn resolve(c: &Connection, data: &Path, request: &Value) -> Result<Value> {
    let w = Workspace::require(c)?;
    let kind = request["kind"].as_str().context("缺少统计分类")?;
    let day = request["day"].as_str().context("缺少日期")?;
    ensure!(db::is_day(day) && KINDS.contains(&kind), "分类或日期不正确");
    let decision = &request["decision"];
    let method = decision["use"].as_str().context("请选择处理方式")?;
    let action = match method {
        "sum" => "独立合计".to_owned(),
        "net" => "扣除共同基准".to_owned(),
        "custom" => "手动填写".to_owned(),
        "ignore" => "保留当前值".to_owned(),
        "accept" => "接受修订".to_owned(),
        id => format!("采用{}", w.devices.get(id).context("来源不存在")?.label),
    };
    // Freeze the compared figures and names at the time of the decision.
    // Neither a subsequent edit nor a device rename should rewrite the audit.
    let mut audit = json!({"day":day,"kind":kind,"label":title(kind),"action":action});
    let batch = begin_batch(c, &random_id()?, "resolve", &audit)?;
    let sig = if let Some(id) = request["row"].as_i64() {
        let choices = quarantine(c)?;
        let row = choices
            .iter()
            .find(|v| v["row"] == id && v["day"] == day && v["kind"] == kind)
            .context("待处理记录已变化")?;
        let owner = row["owner"].as_str().context("来源缺失")?;
        audit["before"] = json!([{"label":w.devices[owner].label,"data":row["data"]}]);
        audit["reason"] = row["reason"].clone();
        match decision["use"].as_str() {
            Some("accept") => {
                ensure!(
                    row["reason"] != "旧版基准不明" && row["countsIncluded"] != true,
                    "无法确定是否为本机贡献，请保留为待查数据"
                );
                c.execute("INSERT INTO device_rows(batch,owner,kind,day,zone,digest,ancestors,base,body,summary)
                    SELECT ?,owner,kind,day,zone,digest,ancestors,base,body,summary FROM device_rows WHERE id=?",params![batch,id])?;
            }
            Some("ignore") => {}
            _ => bail!("请选择保留或忽略"),
        }
        format!("row-{id}")
    } else {
        let parts = parts_for(c, &w, data, kind, day)?;
        let sig = combine::signature(&parts);
        ensure!(
            request["signature"] == sig
                && parts.len() > 1
                && !matches!(kind, KB | SPACE | CLIPBOARD),
            "记录已经改变，请重新查看"
        );
        let chosen = combine::select(c, &w, kind, day, &parts, Some(decision))?;
        ensure!(!chosen.pending, "未选择处理方式");
        audit["before"] = json!(parts
            .iter()
            .map(|p| json!({"label":w.devices[&p.owner].label,
            "data":metrics(kind,&p.value),"hash":&p.digest[..8]}))
            .collect::<Vec<_>>());
        audit["result"] = metrics(kind, &chosen.selected);
        sig
    };
    c.execute(
        "UPDATE device_batches SET description=? WHERE id=?",
        params![audit.to_string(), batch],
    )?;
    c.execute(
        "INSERT INTO device_choices VALUES(?,?,?,?,?)",
        params![batch, kind, day, sig, decision.to_string()],
    )?;
    changed(c, false)?;
    Ok(json!({"batch":batch}))
}

pub fn provenance(c: &Connection, data: &Path) -> Result<Value> {
    let Some(w) = Workspace::get(c)? else {
        return Ok(json!({"devices":[],"days":{}}));
    };
    let q = Query::new(c, &w, "")?;
    let mut info = info(&w, "");
    let mut days = json!({});
    let mut pending = 0;
    let mut last = BTreeMap::new();
    let mut errors = vec![];
    for k in KINDS {
        let local = match local_kind(c, data, k) {
            Ok(l) => l,
            Err(_) => {
                errors.push(title(k));
                continue;
            }
        };
        for (d, items) in q.groups(k, local, k == KB, false, true)? {
            let picked = q.pick(k, &d, &items)?;
            let mut details = json!({});
            for p in items {
                if p.owner != w.local && p.owner != w.anchor {
                    last.insert(d.clone(), true);
                }
                details[&p.owner] = metrics(k, &p.value);
            }
            pending += i64::from(picked.pending);
            days[&d][k] = json!({"used":picked.used,"pending":picked.pending,"shared":picked.shared,"manual":picked.manual,"parts":details,"total":metrics(k,&picked.selected)});
        }
    }
    let blocked = quarantine(c)?;
    for item in &blocked {
        let day = item["day"].as_str().unwrap();
        let kind = item["kind"].as_str().unwrap();
        days[day][kind]["pending"] = json!(true);
        if item["countsIncluded"] == true {
            days[day][kind]["unknownPeak"] = json!(true);
        } else {
            // Blocked versions stay separate even if a different revision from
            // that same device already contributes to the effective total.
            let record = &mut days[day][kind];
            record["quarantined"] = json!(true);
            if record["held"].is_null() {
                record["held"] = json!([]);
            }
            record["held"].as_array_mut().unwrap().push(json!({
                "owner":item["owner"],"reason":item["reason"],"data":item["data"]
            }));
        }
    }
    info["pending"] = json!(pending + blocked.len() as i64);
    info["otherThrough"] = json!(last.keys().last());
    info["days"] = days;
    info["unavailable"] = json!(errors);
    Ok(info)
}

pub fn prefer_local_edit(c: &Connection, week: bool, day: &str) -> Result<()> {
    let Some(w) = Workspace::get(c)? else {
        return Ok(());
    };
    let kind = if week { WEEK } else { DAY };
    // Writing snapshots never touch the independent word store.
    let parts = parts_for(c, &w, Path::new(""), kind, day)?;
    if parts.len() > 1 && parts.iter().any(|p| p.owner == w.local) {
        let sig = combine::signature(&parts);
        let b = begin_batch(c, &random_id()?, "edit", &json!({"kind":kind,"day":day}))?;
        c.execute(
            "INSERT INTO device_choices VALUES(?,?,?,?,?)",
            params![b, kind, day, sig, json!({"use":w.local}).to_string()],
        )?;
    }
    Ok(())
}

#[test]
fn bounded_writing_read_keeps_weekly_fallback_and_device_choices() -> Result<()> {
    let c = Connection::open_in_memory()?;
    c.execute_batch(include_str!("../activity-schema.sql"))?;
    c.execute_batch(include_str!("../v4.sql"))?;
    c.execute_batch("INSERT INTO writing_days(day,words) VALUES('2020-02-02',999);
        INSERT INTO writing_weeks(start_date,end_date,words,duration_minutes,highest_day_words,highest_day_weekday,origin)
        VALUES('2026-12-28','2027-01-03',800,10.75,705,6,'manual')")?;
    let day = chrono::NaiveDate::from_ymd_opt(2027, 1, 3).unwrap();
    let check = || -> Result<Option<u64>> {
        let small = readout_writing(&c, day)?;
        let full = writing(&c, "")?;
        assert!(small[DAY].as_array().unwrap().len() <= 1);
        assert!(small.get("evidence").is_none());
        let words = panel_writing(&small, day)[0];
        assert_eq!(words, panel_writing(&full, day)[0]);
        Ok(words)
    };
    assert_eq!(check()?, Some(705));
    c.execute(
        "INSERT INTO writing_days(day,words) VALUES('2027-01-03',0)",
        [],
    )?;
    assert_eq!(check()?, Some(0));
    c.execute_batch(include_str!("schema.sql"))?;
    c.execute_batch("INSERT INTO device_info VALUES ('a','历史','Desktop','history'),('b','本地','Desktop','local'),('c','其它','Desktop','local');
        INSERT INTO device_workspace VALUES(1,1,'12345678123456781234567812345678','b','a','2026-01-01','{}',1,'')")?;
    assert_eq!(check()?, Some(0));
    let batch = begin_batch(&c, "import", "import", &json!({}))?;
    exchange::insert(
        &exchange::Item::new(
            DAY,
            "2027-01-03",
            json!({"date":"2027-01-03","words":150,"durationMinutes":null}),
            "",
        ),
        &c,
        batch,
        "c",
        "",
    )?;
    check()?;
    c.execute("DELETE FROM writing_days WHERE day='2027-01-03'", [])?;
    assert_eq!(check()?, Some(150));
    c.execute("UPDATE device_batches SET undone='now'", [])?;
    assert_eq!(check()?, Some(705));
    Ok(())
}
