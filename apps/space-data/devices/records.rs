//! Read only logical statistics, never raw source files, browser state or paths.
use super::*;

pub fn word_rows(data: &Path, lo: &str, hi: &str) -> Result<(Rows, Value)> {
    let p = words::file(data)?;
    if !p.try_exists()? {
        return Ok((Rows::new(), Value::Null));
    }
    let mut db = db::open(&p, false, false)?;
    let c = db.transaction()?;
    words::check(&c)?;
    let out = read_words(&c, lo, hi)?;
    let meta = c
        .query_row(
            "SELECT value FROM app_state WHERE key='wind_words_meta'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(|s| serde_json::from_str(&s))
        .transpose()?
        .unwrap_or_default();
    Ok((out, words::public_meta(&meta)))
}

pub fn read_words(c: &Connection, lo: &str, hi: &str) -> Result<Rows> {
    let mut out = Rows::new();
    let mut query = c.prepare(
        "SELECT day,word,hits FROM daily_words WHERE day BETWEEN ? AND ? ORDER BY day,word",
    )?;
    let mut rows = query.query([lo, hi])?;
    while let Some(r) = rows.next()? {
        let day: String = r.get(0)?;
        let term: String = r.get(1)?;
        let hits: i64 = r.get(2)?;
        ensure!(
            db::is_day(&day) && !term.is_empty() && (1..=MAX).contains(&hits),
            "词频记录无效"
        );
        out.entry((WORDS.into(), day)).or_insert_with(|| json!({}))[term] = json!(hits);
    }
    Ok(out)
}
pub fn spaces(c: &Connection, since: i64) -> Result<Value> {
    let mut report = queries::space(c, since)?;
    let since = if report["delta"] == true { since } else { 0 };
    let mut stmt=c.prepare("SELECT day,action,side,binding,presses FROM shortcut_bindings JOIN space_versions USING(day)
       WHERE revision>? ORDER BY day,action,side,binding")?;
    let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut it = stmt.query([since])?;
    while let Some(r) = it.next()? {
        groups.entry(r.get(0)?).or_default().push(json!([
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?
        ]));
    }
    for day in report["days"].as_array_mut().unwrap() {
        if let Some(keys) = groups.remove(day["date"].as_str().unwrap()) {
            day["bindings"] = Value::Array(keys);
        }
    }
    Ok(report)
}

pub fn put(out: &mut Rows, kind: &str, mut row: Value, lo: &str, hi: &str) -> Result<()> {
    let date = row[field(kind)]
        .as_str()
        .context("统计缺少日期")?
        .to_owned();
    ensure!(db::is_day(&date), "统计日期无效");
    if (lo..=hi).contains(&date.as_str()) {
        if let Some(m) = row.as_object_mut() {
            m.remove("revision");
        }
        ensure!(
            out.insert((kind.into(), date), row).is_none(),
            "每日数据重复"
        );
    }
    Ok(())
}
pub fn local(c: &Connection, data: &Path, lo: &str, hi: &str) -> Result<Rows> {
    let (mut out, _) = word_rows(data, lo, hi)?;
    let mut q = c.prepare(
        "SELECT source,day,body FROM activity_days WHERE day BETWEEN ? AND ? ORDER BY source,day",
    )?;
    let mut rows = q.query([lo, hi])?;
    while let Some(r) = rows.next()? {
        let kind: String = r.get(0)?;
        let day: String = r.get(1)?;
        let raw: String = r.get(2)?;
        ensure!(matches!(kind.as_str(), KB | WIND), "未知日统计");
        let v = if kind == KB {
            facts::day(c, &day, &raw)?
        } else {
            serde_json::from_str(&raw)?
        };
        put(&mut out, &kind, v, lo, hi)?;
    }
    for item in clipboard_stats::local(c, lo, hi)? {
        put(&mut out, CLIPBOARD, item, lo, hi)?;
    }
    let mut space = spaces(c, 0)?;
    for item in space["days"].take().as_array_mut().unwrap().drain(..) {
        put(&mut out, SPACE, item, lo, hi)?;
    }
    let mut writing = queries::writing(c)?;
    for kind in WRITING {
        for item in writing[kind].take().as_array_mut().unwrap().drain(..) {
            put(&mut out, kind, item, lo, hi)?;
        }
    }
    Ok(out)
}

pub fn metadata(c: &Connection, data: &Path) -> Result<Value> {
    let mut all = json!({});
    for k in [WIND, KB] {
        let mut meta = facts::meta(c, k)?;
        if let Some(m) = meta.as_object_mut() {
            m.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "meta"
                        | "displaySettings"
                        | "lastSuccessAt"
                        | "sourceUpdatedAt"
                        | "status"
                        | "firstDay"
                        | "provider"
                )
            });
        }
        all[k] = meta;
    }
    let mut writing = queries::writing(c)?;
    for k in WRITING {
        writing[k] = json!([]);
    }
    all["writing"] = writing;
    all["words"] = word_rows(data, END, END)?.1;
    all["started"] = queries::space(c, 0)?["started"].take();
    Ok(all)
}

pub fn compact(kind: &str, body: &Value) -> Value {
    if kind == WORDS {
        return json!({"entries":body.as_object().map_or(0,|m|m.len())});
    }
    let mut row = body.clone();
    if kind == KB {
        if let Some(m) = row.as_object_mut() {
            m.remove("rawKeyPresses");
            m.remove("rawKeyPressCounts");
        }
        if let Some(apps) = row.get_mut("appStats").and_then(Value::as_object_mut) {
            apps.retain(|_, app| app.is_object());
            for app in apps.values_mut() {
                *app = facts::compact(app);
            }
        } else if let Some(m) = row.as_object_mut() {
            // Match the live v4 summary exactly, including old null app maps.
            m.remove("appStats");
        }
    }
    row
}
pub fn current(c: &Connection, id: &str, kind: &str, day: &str) -> Result<Option<Value>> {
    let text: Option<String> = c
        .query_row(
            "SELECT body FROM device_current WHERE owner=? AND kind=? AND day=?",
            [id, kind, day],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text.map(|s| serde_json::from_str(&s)).transpose()?)
}

pub fn raw_rows(
    c: &Connection,
    owner: &str,
    kind: &str,
    lo: &str,
    hi: &str,
    small: bool,
) -> Result<Rows> {
    let mut out = Rows::new();
    let field = if small { "summary" } else { "body" };
    let mut q=c.prepare(&format!("SELECT day,{field} FROM device_current WHERE owner=? AND kind=? AND day BETWEEN ? AND ? ORDER BY day"))?;
    let mut rows = q.query([owner, kind, lo, hi])?;
    while let Some(r) = rows.next()? {
        out.insert(
            (kind.into(), r.get(0)?),
            serde_json::from_str(&r.get::<_, String>(1)?)?,
        );
    }
    Ok(out)
}

pub fn split(
    c: &Connection,
    kind: &str,
    day: &str,
    current: &Value,
    base: &Value,
) -> Result<Option<Value>> {
    if digest(kind, current) == digest(kind, base) {
        return Ok(None);
    }
    if !matches!(kind, KB | SPACE | CLIPBOARD) {
        return Ok(Some(current.clone()));
    }
    let mut part = combine::difference(kind, current, base)?;
    if kind == KB {
        let peak: Option<(i64, i64)> = c
            .query_row(
                "SELECT kps,cps FROM device_capture WHERE day=?",
                [day],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((k, m)) = peak {
            part["peakKPS"] = json!(k);
            part["peakCPS"] = json!(m);
        }
    }
    Ok(Some(part))
}

pub fn own(c: &Connection, w: &Workspace, rows: Rows) -> Result<Rows> {
    let mut out = Rows::new();
    for ((kind, day), mut body) in rows {
        if w.devices[&w.local].origin == "branch" {
            let Some(inc) = branch(c, &kind, &day, false, &body)? else {
                continue;
            };
            body = inc;
        }
        if let Some(base) = current(c, &w.anchor, &kind, &day)? {
            if w.host() {
                let Some(r) = split(c, &kind, &day, &body, &base)? else {
                    continue;
                };
                body = r;
            } else if !matches!(kind.as_str(), KB | SPACE | CLIPBOARD)
                && digest(&kind, &body) == digest(&kind, &base)
            {
                continue;
            }
        }
        out.insert((kind, day), body);
    }
    Ok(out)
}

pub fn branch(
    c: &Connection,
    kind: &str,
    d: &str,
    small: bool,
    native: &Value,
) -> Result<Option<Value>> {
    let col = if small { "summary" } else { "body" };
    let raw: Option<String> = c
        .query_row(
            &format!("SELECT {col} FROM device_branch_base WHERE kind=? AND day=?"),
            [kind, d],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(s) = raw {
        let base = serde_json::from_str(&s)?;
        let mut row = native.clone();
        if let Some(o) = row.as_object_mut() {
            o.remove("revision");
        }
        split(c, kind, d, &row, &base)
    } else {
        Ok(Some(native.clone()))
    }
}
