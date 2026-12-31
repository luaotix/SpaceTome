//! Arithmetic is restricted to fields with known semantics. Peak rate, schema
//! version, timestamps, an unknown hour, and a count are not interchangeable.
use super::*;

const KEY_FIELDS: &[&str] = &[
    "keyPresses",
    "leftClicks",
    "rightClicks",
    "middleClicks",
    "sideBackClicks",
    "sideForwardClicks",
    "scrollDistance",
    "mouseDistance",
    "injectedKeyDowns",
    "repeatKeyDowns",
    "rawKeyPresses",
    "keyPressCounts",
    "physicalKeyCounts",
    "rawKeyPressCounts",
    "hourlyKeyPresses",
    "hourlyClicks",
];
const APP_FIELDS: &[&str] = &[
    "KeyPresses",
    "KeyPressCounts",
    "PhysicalKeyCounts",
    "LeftClicks",
    "RightClicks",
    "MiddleClicks",
    "SideBackClicks",
    "SideForwardClicks",
    "ScrollDistance",
    "MouseDistance",
];
const INPUT_FIELDS: &[&str] = &[
    "chinese",
    "english",
    "punct",
    "other",
    "totalChars",
    "hours",
    "commitCount",
    "codeLenSum",
    "codeLenCount",
    "activeSeconds",
    "activeMillis",
    "speedChars",
    "codeLenDist",
    "candidateDist",
    "bySource",
];
fn number(a: &Value, b: &Value, sub: bool) -> Result<Value> {
    if let (Some(x), Some(y)) = (a.as_i64(), b.as_i64()) {
        let n = if sub {
            x.checked_sub(y)
        } else {
            x.checked_add(y)
        }
        .context("计数溢出")?;
        ensure!((0..=MAX).contains(&n), "统计计数越界或低于基线");
        return Ok(json!(n));
    }
    let x = a.as_f64().context("统计计数异常")?;
    let y = b.as_f64().context("统计计数异常")?;
    let n = if sub { x - y } else { x + y };
    ensure!(
        n.is_finite() && n >= -1e-7 && n <= MAX as f64,
        "统计值超出范围"
    );
    Ok(json!(n.max(0.)))
}
fn counts(a: &Value, b: &Value, sub: bool) -> Result<Value> {
    match (a, b) {
        (Value::Number(_), Value::Number(_)) => number(a, b, sub),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => Ok(Value::Array(
            x.iter()
                .zip(y.iter())
                .map(|(u, v)| counts(u, v, sub))
                .collect::<Result<Vec<_>>>()?,
        )),
        (Value::Object(x), Value::Object(y)) => {
            let mut result = x.clone();
            for (key, value) in y {
                let v = counts(x.get(key).unwrap_or(&json!(0)), value, sub)?;
                if sub && v.as_f64() == Some(0.) {
                    result.remove(key);
                } else {
                    result.insert(key.clone(), v);
                }
            }
            Ok(Value::Object(result))
        }
        (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
        _ => bail!("统计明细的结构不兼容"),
    }
}
fn fields(a: &Value, b: &Value, which: &[&str], sub: bool) -> Result<Value> {
    let mut item = a.clone();
    for &k in which {
        match (a.get(k), b.get(k)) {
            (Some(x), Some(y)) => item[k] = counts(x, y, sub)?,
            (None, Some(y)) if sub && !y.is_null() => bail!("旧记录缺少基线字段"),
            (None, Some(_)) | (Some(_), None) if !sub => {
                item[k] = Value::Null;
            }
            _ => {}
        }
    }
    Ok(item)
}
fn maps(a: &Value, b: &Value, which: &[&str], sub: bool) -> Result<Value> {
    let (Some(x), Some(y)) = (a.as_object(), b.as_object()) else {
        return Ok(Value::Null);
    };
    let mut result = x.clone();
    for (key, right) in y {
        if let Some(left) = x.get(key) {
            if sub && left == right {
                result.remove(key);
                continue;
            }
            result.insert(key.clone(), fields(left, right, which, sub)?);
        } else {
            ensure!(!sub, "缺少原有应用或输入方案");
            result.insert(key.clone(), right.clone());
        }
    }
    Ok(Value::Object(result))
}
fn keyboard(a: &Value, b: &Value, sub: bool) -> Result<Value> {
    let mut out = fields(a, b, KEY_FIELDS, sub)?;
    if a.get("appStats").is_some() || b.get("appStats").is_some() {
        out["appStats"] = maps(&a["appStats"], &b["appStats"], APP_FIELDS, sub)?;
    }
    for k in ["peakKPS", "peakCPS"] {
        let x = a[k].as_f64();
        let y = b[k].as_f64();
        if sub {
            ensure!(x >= y, "峰值低于原始记录");
            if x == y {
                out[k] = Value::Null;
            }
        } else if x < y {
            out[k] = b[k].clone();
        }
    }
    Ok(out)
}
fn wind(a: &Value, b: &Value, sub: bool) -> Result<Value> {
    let mut v = fields(a, b, INPUT_FIELDS, sub)?;
    v["bySchema"] = maps(
        &a["bySchema"],
        &b["bySchema"],
        &[
            "totalChars",
            "commitCount",
            "codeLenSum",
            "codeLenCount",
            "candidateDist",
        ],
        sub,
    )?;
    // No sub-hour timeline is stored. Shared active hours cannot prove that two
    // reported durations are disjoint. Keep per-device speeds in that case.
    let disjoint = a["hours"]
        .as_array()
        .zip(b["hours"].as_array())
        .is_some_and(|(x, y)| {
            x.len() == 24
                && y.len() == 24
                && x.iter()
                    .zip(y)
                    .all(|(u, v)| u.as_i64() == Some(0) || v.as_i64() == Some(0))
        });
    if a["speedV2"] != b["speedV2"] || (!sub && !disjoint) {
        for k in ["speedChars", "activeMillis", "activeSeconds"] {
            v[k] = Value::Null;
        }
        v["durationUnknown"] = json!(true);
    }
    Ok(v)
}
fn space(a: &Value, b: &Value, sub: bool) -> Result<Value> {
    let mut v = fields(
        a,
        b,
        &["left", "right", "leftCombo", "rightCombo", "triggerLetters"],
        sub,
    )?;
    if !(a["triggerLetters"].is_object() && b["triggerLetters"].is_object()) {
        v.as_object_mut()
            .context("空格记录无效")?
            .remove("triggerLetters");
    }
    let mut actions: BTreeMap<i64, [i64; 2]> = BTreeMap::new();
    let mut keys: BTreeMap<(i64, i64, String), i64> = BTreeMap::new();
    for (row, sign) in [(a, 1i64), (b, if sub { -1 } else { 1 })] {
        for item in row["actions"].as_array().context("动作明细无效")? {
            let id = item["id"].as_i64().context("动作编号无效")?;
            let pair = actions.entry(id).or_default();
            for (i, k) in ["left", "right"].iter().enumerate() {
                let n = item[*k].as_i64().context("动作计数无效")?;
                ensure!((0..=MAX).contains(&n), "动作计数越界");
                pair[i] = pair[i].checked_add(sign * n).context("动作计数溢出")?;
                ensure!((0..=MAX).contains(&pair[i]), "动作计数越界或低于基线");
            }
        }
        for item in row["bindings"].as_array().into_iter().flatten() {
            let key = (
                item[0].as_i64().context("动作无效")?,
                item[1].as_i64().context("归属无效")?,
                item[2].as_str().context("绑定无效")?.to_owned(),
            );
            let n = item[3].as_i64().context("绑定计数无效")?;
            ensure!((0..=MAX).contains(&n), "绑定计数越界");
            let total = keys.entry(key).or_default();
            *total = total.checked_add(sign * n).context("绑定溢出")?;
            ensure!((0..=MAX).contains(total), "绑定低于基线");
        }
    }
    v["actions"] = Value::Array(
        actions
            .into_iter()
            .filter(|(_, x)| *x != [0, 0])
            .map(|(id, [l, r])| json!({"id":id,"left":l,"right":r}))
            .collect(),
    );
    if !keys.is_empty() {
        v["bindings"] = Value::Array(
            keys.into_iter()
                .filter(|(_, n)| *n > 0)
                .map(|((i, s, k), n)| json!([i, s, k, n]))
                .collect(),
        );
    }
    Ok(v)
}
fn clipboard(a: &Value, b: &Value, subtract: bool) -> Result<Value> {
    let left: space_core::clipboard_stats::Day = serde_json::from_value(a.clone())?;
    Ok(serde_json::to_value(
        left.combine(&serde_json::from_value(b.clone())?, subtract)?,
    )?)
}
pub fn difference(kind: &str, a: &Value, b: &Value) -> Result<Value> {
    match kind {
        KB => keyboard(a, b, true),
        SPACE => space(a, b, true),
        CLIPBOARD => clipboard(a, b, true),
        WIND => wind(a, b, true),
        WORDS => counts(a, b, true),
        _ => bail!("该类记录不可相减"),
    }
}
fn plus(kind: &str, a: &Value, b: &Value) -> Result<Value> {
    match kind {
        KB => keyboard(a, b, false),
        SPACE => space(a, b, false),
        CLIPBOARD => clipboard(a, b, false),
        WIND => wind(a, b, false),
        WORDS => counts(a, b, false),
        _ => bail!("写作报告不能直接相加"),
    }
}

#[derive(Clone)]
pub struct Part {
    pub owner: String,
    pub value: Value,
    pub digest: String,
    pub base: String,
}
impl Part {
    pub fn new(owner: &str, kind: &str, value: Value, base: &str) -> Self {
        Self {
            owner: owner.to_string(),
            digest: digest(kind, &value),
            value,
            base: base.into(),
        }
    }
}
pub struct Selection {
    pub selected: Value,
    pub pending: bool,
    pub shared: bool,
    pub manual: bool,
    pub used: Vec<String>,
    pub signature: String,
}
pub fn signature(parts: &[Part]) -> String {
    let keys = parts
        .iter()
        .map(|r| (&r.owner, &r.digest))
        .collect::<BTreeMap<_, _>>();
    hash(serde_json::to_vec(&keys).unwrap())
}
pub fn policy(c: &Connection, kind: &str, day: &str, signature: &str) -> Result<Option<Value>> {
    let raw:Option<String>=c.query_row("SELECT decision FROM device_choices t JOIN device_batches b ON b.id=t.batch
        WHERE t.kind=? AND t.day=? AND t.signature=? AND b.undone IS NULL ORDER BY batch DESC LIMIT 1",
        [kind,day,signature],|r|r.get(0)).optional()?;
    Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
}

// Only the two displayed fields are editable for a cumulative report.
fn custom_writing(kind: &str, day: &str, entry: &Value, prior: &Value) -> Result<Value> {
    ensure!(WRITING.contains(&kind), "只能手动修订写作资料");
    if matches!(kind, TOTAL | HIST) {
        let (count, time, peak, limit) = if kind == TOTAL {
            ("totalWords", "totalMinutes", "highestDayWords", None)
        } else {
            (
                "writingDays",
                "totalHours",
                "longestStreakDays",
                prior["longestDayHours"].as_f64(),
            )
        };
        ensure!(
            entry[count]
                .as_i64()
                .is_some_and(|n| (prior[peak].as_i64().unwrap_or(0)..=MAX).contains(&n))
                && entry[time]
                    .as_f64()
                    .is_some_and(|n| (limit.unwrap_or(0.)..=MAX as f64).contains(&n)),
            "累计值无效，不能低于已有单日峰值或最长连续天数"
        );
        let mut out = prior.clone();
        out[count] = entry[count].clone();
        out[time] = entry[time].clone();
        // A manually specified value is not evidence from the previous screenshot.
        out.as_object_mut()
            .context("原报告缺失")?
            .remove("evidenceId");
        return Ok(out);
    }
    let form = if kind == DAY {
        json!({"version":1,"expected":null,"date":day,"words":entry["words"],"durationMinutes":entry["durationMinutes"]})
    } else {
        json!({"version":1,"expected":null,"kind":"week","report":entry})
    };
    let edit = super::super::writing::parse(&serde_json::to_vec(&form)?)?;
    ensure!(edit.key == day, "不能更改记录的日期");
    Ok(edit.row)
}

pub fn select(
    c: &Connection,
    w: &Workspace,
    kind: &str,
    day: &str,
    parts: &[Part],
    override_choice: Option<&Value>,
) -> Result<Selection> {
    let first = parts.first().context("缺少统计记录")?;
    let simple = matches!(kind, KB | SPACE | CLIPBOARD);
    let sig = if simple || parts.len() == 1 {
        String::new()
    } else {
        signature(parts)
    };
    let mut out = Selection {
        selected: first.value.clone(),
        pending: false,
        shared: false,
        manual: false,
        used: vec![first.owner.clone()],
        signature: sig,
    };
    if parts.len() == 1 {
        return Ok(out);
    }
    if simple {
        for p in &parts[1..] {
            out.selected = plus(kind, &out.selected, &p.value)?;
            out.used.push(p.owner.clone());
        }
        return Ok(out);
    }
    let base = parts.iter().find(|p| p.owner == w.anchor);
    let local = parts.iter().find(|p| p.owner == w.local);
    let mut unique = Vec::new();
    for p in parts {
        if unique.iter().any(|other: &&Part| p.digest == other.digest) {
            out.shared = true;
        } else {
            unique.push(p);
        }
    }
    let fallback = if w.host() {
        local.or(base)
    } else {
        base.or(local)
    }
    .unwrap_or(first);
    let mut one = Some(fallback);
    if unique.len() > 1 {
        let saved = policy(c, kind, day, &out.signature)?;
        if let Some(choice) = override_choice.or(saved.as_ref()) {
            let mode = choice["use"].as_str().context("请选择一种处理方式")?;
            match mode {
                "sum" | "net" => {
                    ensure!(matches!(kind, WIND | WORDS), "此类记录不能累加");
                    // The native desktop snapshot supersedes its pre-upgrade
                    // copy. Adding independent devices must not add that copy too.
                    let mut list = unique;
                    if mode == "sum" && w.host() && local.is_some() {
                        list.retain(|p| p.owner != w.anchor);
                    }
                    ensure!(!list.is_empty(), "没有可用的独立记录");
                    let used = list.iter().map(|p| p.owner.clone()).collect();
                    let mut value = if mode == "net" {
                        let original = base.context("没有共同基线")?;
                        list.retain(|p| p.owner != w.anchor);
                        ensure!(
                            list.len() >= 2 && list.iter().all(|p| p.base == original.digest),
                            "缺少可以核实的共同基线"
                        );
                        original.value.clone()
                    } else {
                        list.remove(0).value.clone()
                    };
                    for piece in list {
                        value = if mode == "net" {
                            let inc = difference(kind, &piece.value, &base.unwrap().value)?;
                            plus(kind, &value, &inc)?
                        } else {
                            plus(kind, &value, &piece.value)?
                        };
                    }
                    out.selected = value;
                    out.used = used;
                    one = None;
                }
                "custom" => {
                    out.selected = custom_writing(kind, day, &choice["entry"], &fallback.value)?;
                    out.used = vec![w.local.clone()];
                    out.manual = true;
                    one = None;
                }
                owner => {
                    one = Some(
                        parts
                            .iter()
                            .find(|p| p.owner == owner)
                            .context("选择的来源已变化")?,
                    )
                }
            }
        } else if WRITING.contains(&kind) {
            let edits: Vec<_> = unique
                .iter()
                .copied()
                .filter(|p| base.is_none_or(|b| b.digest != p.digest))
                .collect();
            if edits.len() == 1
                && (edits[0].owner == w.local || base.is_some_and(|b| edits[0].base == b.digest))
            {
                one = Some(edits[0]);
            } else {
                out.pending = true;
            }
        } else if w.host()
            && local.is_some()
            && parts.iter().all(|p| {
                p.owner == w.anchor
                    || p.owner == w.local
                    || base.is_some_and(|b| b.digest == p.digest)
            })
        {
            one = local;
        } else {
            out.pending = true;
        }
    }
    if let Some(p) = one {
        out.selected = p.value.clone();
        out.used = parts
            .iter()
            .filter(|x| x.digest == p.digest)
            .map(|x| x.owner.clone())
            .collect();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_keyboards_keep_peaks_and_unknown_values() {
        let a = json!({"date":"2026-01-01","keyPresses":12000,"keyPressCounts":{"A":12000},"peakKPS":8.2,"appStats":{"one":{"AppName":"one","KeyPresses":12000}}});
        let b = json!({"date":"2026-01-01","keyPresses":3000,"keyPressCounts":{"A":2000,"B":1000},"peakKPS":6.5,"appStats":{"one":{"AppName":"one","KeyPresses":3000}}});
        let v = plus(KB, &a, &b).unwrap();
        assert_eq!(v["keyPresses"], 15000);
        assert_eq!(v["peakKPS"], 8.2);
        assert_eq!(v["appStats"]["one"]["KeyPresses"], 15000);
        assert_eq!(
            difference(KB, &v, &a).unwrap()["keyPressCounts"],
            b["keyPressCounts"]
        );
        assert!(difference(KB, &a, &v).is_err());
        assert_eq!(
            plus(WORDS, &json!({"peakKPS":2}), &json!({"peakKPS":5})).unwrap()["peakKPS"],
            7
        );
    }
    #[test]
    fn input_time_requires_disjoint_coverage() {
        let mut hours = [0; 24];
        hours[4] = 2;
        let a = json!({"totalChars":2,"activeMillis":100,"hours":hours,"speedV2":true});
        let b = plus(WIND, &a, &a).unwrap();
        assert!(b["activeMillis"].is_null());
        assert_eq!(b["totalChars"], 4);
        let mut c = a.clone();
        c["hours"][4] = json!(0);
        c["hours"][7] = json!(2);
        assert_eq!(plus(WIND, &a, &c).unwrap()["activeMillis"], 200);
    }
}
