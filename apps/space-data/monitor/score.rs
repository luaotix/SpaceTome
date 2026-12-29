//! Today's projection of web/src/score/activity-score-model.js.
//! Keep the model's calendar gaps, partial records and grade gates. The
//! differential test runs the web model on the same synthetic histories.
use chrono::NaiveDate;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
struct Detail {
    items: BTreeMap<String, u64>,
    complete: bool,
    partial_spaces: bool,
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn count(v: &Value) -> Option<u64> {
    v.as_u64().filter(|&v| v <= 9_007_199_254_740_991)
}

fn key_name(label: &str, physical: bool) -> String {
    let mut id = label.trim();
    if !physical {
        while let Some((prefix, tail)) = id.split_once('+') {
            if !matches!(
                prefix.trim().to_ascii_uppercase().as_str(),
                "CTRL"
                    | "CONTROL"
                    | "LCTRL"
                    | "RCTRL"
                    | "LCTL"
                    | "RCTL"
                    | "LCONTROL"
                    | "RCONTROL"
                    | "SHIFT"
                    | "LSHIFT"
                    | "RSHIFT"
                    | "ALT"
                    | "LALT"
                    | "RALT"
                    | "MENU"
                    | "LMENU"
                    | "RMENU"
                    | "OPTION"
                    | "OPT"
                    | "WIN"
                    | "LWIN"
                    | "RWIN"
                    | "CMD"
                    | "COMMAND"
                    | "FN"
            ) {
                break;
            }
            id = tail.trim();
        }
    }
    let upper = id.to_ascii_uppercase();
    if let Some(n) = upper
        .strip_prefix("KEY")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| (112..=135).contains(n))
    {
        return format!("F{}", n - 111);
    }
    match upper.as_str() {
        "KEY0" | "KEY232" => return String::new(),
        "SPACEBAR" => "SPACE",
        "ESCAPE" => "ESC",
        "ENTER" => "RETURN",
        "BKSP" => "BACKSPACE",
        "DEL" | "FORWARDDELETE" => "DELETE",
        "BACKSPACEUNASSIGNED" => "BACKSPACE",
        "PGUP" | "PRIOR" => "PAGEUP",
        "PGDN" | "NEXT" => "PAGEDOWN",
        "ARROWLEFT" | "LEFTARROW" => "LEFT",
        "ARROWRIGHT" | "RIGHTARROW" => "RIGHT",
        "ARROWUP" | "UPARROW" => "UP",
        "ARROWDOWN" | "DOWNARROW" => "DOWN",
        "COMMAND" | "WIN" => "CMD",
        "CONTROL" => "CTRL",
        "LCTL" | "LCONTROL" => "LCTRL",
        "RCTL" | "RCONTROL" => "RCTRL",
        "OPT" | "ALT" | "MENU" => "OPTION",
        "LMENU" => "LALT",
        "RMENU" => "RALT",
        "FUNCTION" => "FN",
        "APPLICATION" | "CONTEXTMENU" => "APPS",
        "INS" => "INSERT",
        "PRTSC" | "PRTSCN" | "SNAPSHOT" => "PRINTSCREEN",
        "SCROLL" => "SCROLLLOCK",
        "BREAK" => "PAUSE",
        "CAPS LOCK" => "CAPSLOCK",
        "LEFT SHIFT" => "LSHIFT",
        "RIGHT SHIFT" => "RSHIFT",
        "VOLUP" | "VOLUME_UP" | "KEY175" => "VOLUMEUP",
        "VOLDOWN" | "VOLUME_DOWN" | "KEY174" => "VOLUMEDOWN",
        "VOLMUTE" | "MUTE" | "VOLUME_MUTE" | "KEY173" => "VOLUMEMUTE",
        "MEDIAPLAYPAUSE" | "MEDIA_PLAY_PAUSE" | "KEY179" => "PLAYPAUSE",
        "MEDIANEXTTRACK" | "MEDIA_NEXT_TRACK" | "KEY176" => "NEXTTRACK",
        _ => return upper,
    }
    .to_owned()
}

fn physical(row: &Value, partial: bool) -> Option<Detail> {
    let total = count(&row["keyPresses"])?;
    let measured = !row["physicalKeyCounts"].is_null();
    let keys = row[if measured {
        "physicalKeyCounts"
    } else {
        "keyPressCounts"
    }]
    .as_object()?;
    let mut d = Detail::default();
    let mut sum = 0u64;
    for (label, v) in keys {
        if label.trim().is_empty() {
            return None;
        }
        let n = count(v)?;
        let id = key_name(label, measured);
        if id.is_empty() || n == 0 {
            continue;
        }
        sum = sum.checked_add(n)?;
        if sum > total {
            return None;
        }
        let hits = d.items.entry(id).or_default();
        *hits = hits.checked_add(n)?;
    }
    d.complete = sum == total;
    d.partial_spaces = partial && row["keyCleaning"]["spaceSource"] == "ahk";
    Some(d)
}
fn combos(row: &Value, partial: bool) -> Option<Detail> {
    let mut d = Detail::default();
    let (mut l, mut r) = (0u64, 0u64);
    for a in row["actions"].as_array()? {
        let id = count(&a["id"])?;
        let (left, right) = (count(&a["left"])?, count(&a["right"])?);
        if id == 0
            || d.items
                .insert(id.to_string(), left.checked_add(right)?)
                .is_some()
        {
            return None;
        }
        l = l.checked_add(left)?;
        r = r.checked_add(right)?;
    }
    if row["leftCombo"].is_null() && row["rightCombo"].is_null() {
        return (!d.items.is_empty()).then_some(d);
    }
    if count(&row["leftCombo"]) != Some(l) || count(&row["rightCombo"]) != Some(r) {
        return None;
    }
    d.complete = !partial;
    Some(d)
}
fn near(x: f64) -> f64 {
    if (x - x.round()).abs() <= (4. * f64::EPSILON * x.abs()).min(1e-8) {
        x.round()
    } else {
        x
    }
}
fn units(history: &[Option<Detail>], id: &str, n: u64, combo: bool) -> f64 {
    let mut rest = 0;
    let (mut weighted, mut weights) = (0., 0.);
    for (lag, day) in history.iter().enumerate().skip(1) {
        let Some(d) = day.as_ref().filter(|d| d.complete) else {
            continue;
        };
        if d.partial_spaces && matches!(id, "SPACE" | "F13") {
            continue;
        }
        let presses = d.items.get(id).copied().unwrap_or(0);
        if lag <= 7 {
            let w = 2f64.powf(-((lag - 1) as f64) / 3.);
            weighted += w * presses as f64;
            weights += w;
        }
        if lag == rest + 1 && presses == 0 {
            rest += 1
        }
    }
    if weights == 0. {
        return n as f64;
    }
    let heat = near(weighted / weights);
    let anchors = [(0, 1.), (7, 25.), (14, 60.), (21, 150.), (30, 500.)];
    // The production window is 30 days. If it grows, freeze the last band.
    let rest = rest.min(30);
    let Some(pair) = anchors.windows(2).find(|p| rest <= p[1].0) else {
        return n as f64;
    };
    let (a, lo) = pair[0];
    let (b, hi) = pair[1];
    let bands = if combo {
        [5., 3., 1., 0.5, 0.25]
    } else {
        [1.65, 1.30, 1., 0.9, 0.8]
    };
    let cold = (lo + (hi - lo) * (rest - a) as f64 / (b - a) as f64) * bands[4];
    let mut i = 0;
    let mut sum = 0.;
    for (end, rate) in [10., 50., 200., 1000., f64::INFINITY]
        .into_iter()
        .zip(bands)
    {
        let until = n.min((end - heat).ceil() as u64);
        while i < until {
            let bonus = cold * 0.8f64.powi(i.min(32) as i32);
            if bonus <= bands[4] {
                sum += (until - i) as f64 * rate;
                i = until;
            } else {
                sum += rate.max(bonus);
                i += 1;
            }
        }
    }
    sum
}

// QR update of the seven action directions, as in comboLogDet.
fn boost(groups: BTreeMap<Vec<usize>, f64>) -> f64 {
    let mut upper = [[0.; 7]; 7];
    for (i, row) in upper.iter_mut().enumerate() {
        row[i] = 1f64
    }
    for (axes, total) in groups {
        let mut row = [0.; 7];
        for &axis in &axes {
            row[axis] = (total / (110. * axes.len() as f64)).sqrt()
        }
        for i in 0..7 {
            if row[i] == 0. {
                continue;
            }
            let diag = upper[i][i].hypot(row[i]);
            let (c, s) = (upper[i][i] / diag, row[i] / diag);
            upper[i][i] = diag;
            for j in (i + 1)..7 {
                let old = upper[i][j];
                upper[i][j] = c * old + s * row[j];
                row[j] = c * row[j] - s * old;
            }
        }
    }
    let log_det = 2. * (0..7).map(|i| upper[i][i].ln()).sum::<f64>();
    -0.1 * (-log_det / 4.15).exp_m1()
}
fn edit_mix(
    keys: &Detail,
    row: &Value,
    actions: &Value,
    nav: u64,
    letters: &[u64; 26],
) -> Option<f64> {
    let raw = row["keyPressCounts"].as_object()?;
    let mut labelled = 0u64;
    for (id, v) in raw {
        labelled = labelled.checked_add(count(v)?)?;
        if labelled > count(&row["keyPresses"])? || id.trim().is_empty() {
            return None;
        }
    }
    if !actions["triggerLetters"].is_null() && !actions["triggerLetters"].is_object() {
        return None;
    }
    let hits = |names: &[&str]| {
        names
            .iter()
            .filter_map(|id| keys.items.get(*id))
            .try_fold(0u64, |sum, &n| sum.checked_add(n))
    };
    let edits = hits(&[
        "BACKSPACE",
        "BACKSPACELEFT",
        "BACKSPACERIGHTB",
        "BACKSPACEUPPER",
        "DELETE",
    ])?;
    let direct = hits(&[
        "LEFT", "RIGHT", "UP", "DOWN", "HOME", "END", "PAGEUP", "PAGEDOWN",
    ])?;
    let navigation = if row["directVersion"] == 1 || row["keyCleaning"]["spaceSource"] == "ahk" {
        direct.checked_add(nav)?
    } else {
        direct.max(nav)
    };
    let (mut t, mut squares) = (0u128, 0u128);
    for (letter, &used) in ('A'..='Z').zip(letters) {
        let n = raw
            .get(&letter.to_string())
            .and_then(count)
            .unwrap_or(0)
            .saturating_sub(used) as u128;
        t = t.checked_add(n)?;
        squares = squares.checked_add(n.checked_mul(n)?)?;
    }
    if t == 0 {
        return Some(0.);
    }
    let pairs = t.checked_mul(t)?.checked_sub(squares)?;
    let moves = edits.checked_add(navigation)?.checked_add(1)?;
    Some((pairs as f64 / t as f64 * moves as f64).sqrt())
}
fn keyboard(
    row: &Value,
    actions: &Value,
    keys: &[Option<Detail>],
    combos: &[Option<Detail>],
) -> Option<u64> {
    let mut effective = count(&row["keyPresses"])? as f64;
    if let Some(d) = &keys[0] {
        effective -= d
            .items
            .values()
            .try_fold(0u64, |sum, &n| sum.checked_add(n))? as f64;
        effective += d
            .items
            .iter()
            .map(|(id, &n)| units(keys, id, n, false))
            .sum::<f64>();
    }
    let mut mix = 0.;
    if let Some(d) = &combos[0] {
        let catalog = crate::queries::catalog().ok()?;
        let names = [
            "navigation",
            "selection",
            "editing",
            "insertion",
            "tools",
            "clipboard",
        ];
        let mut groups = BTreeMap::new();
        let mut nav = 0u64;
        let mut known = d.complete;
        let mut letters = [0u64; 26];
        let measured = actions["triggerLetters"].as_object();
        if let Some(triggers) = measured {
            for (label, v) in triggers {
                if label.len() != 1
                    || !label.as_bytes()[0].is_ascii_uppercase()
                    || count(v).is_none()
                {
                    known = false;
                    break;
                }
                letters[(label.as_bytes()[0] - b'A') as usize] = count(v)?;
            }
        }
        for (id, &n) in &d.items {
            if n == 0 {
                continue;
            }
            let action = id
                .parse::<u64>()
                .ok()
                .and_then(|key| catalog.get(&key))
                .unwrap_or(&Value::Null);
            let mut axes: Vec<_> = rows(&action["scoreAxes"])
                .iter()
                .filter_map(|v| names.iter().position(|s| v == *s))
                .collect();
            if axes.is_empty() {
                axes.push(6)
            }
            if axes.contains(&0) && !axes.contains(&3) {
                nav = nav.checked_add(n)?
            }
            *groups.entry(axes).or_default() += units(combos, id, n, true);
            if measured.is_none() {
                let Some(binding) = action["key"].as_str().filter(|key| !key.trim().is_empty())
                else {
                    known = false;
                    continue;
                };
                for part in binding.split(['+', '＋']).map(str::trim) {
                    if part.len() == 1 && part.as_bytes()[0].is_ascii_uppercase() {
                        let letter = &mut letters[(part.as_bytes()[0] - b'A') as usize];
                        *letter = letter.checked_add(n)?;
                    }
                }
            }
        }
        effective += effective * boost(groups);
        if let Some(k) = keys[0].as_ref().filter(|_| known) {
            mix = edit_mix(k, row, actions, nav, &letters).unwrap_or(0.);
        }
    }
    if !effective.is_finite() || !mix.is_finite() {
        return None;
    }
    let k = near(effective).floor();
    let scale = 13.718406305421695;
    let bonus = 4.382631517049714 * ((k / scale).ln_1p() + (mix / scale).ln_1p());
    Some(k as u64 / 2000 + ((k % 2000.) / 2000. + bonus + 1e-9).floor() as u64)
}
fn words(day: NaiveDate, writing: &Value) -> u64 {
    let date = day.to_string();
    rows(&writing["days"])
        .iter()
        .find(|r| r["date"] == date)
        .and_then(|r| count(&r["words"]))
        .or_else(|| {
            rows(&writing["weeklyReports"]).iter().find_map(|r| {
                let start = r["start"].as_str()?.parse::<NaiveDate>().ok()?;
                let weekday = count(&r["highestDayWeekday"])?;
                ((day - start).num_days() == weekday as i64)
                    .then(|| count(&r["highestDayWords"]))?
            })
        })
        .unwrap_or(0)
}
pub(super) fn calculate(
    day: NaiveDate,
    kb: &Value,
    space: &Value,
    writing: &Value,
) -> Option<(u64, &'static str)> {
    let mut keys: [Option<Detail>; 31] = Default::default();
    let mut shortcuts: [Option<Detail>; 31] = Default::default();
    let mut current = None;
    let mut actions = &Value::Null;
    let started = space["started"].as_str().unwrap_or("");
    for (source, keyboard_day) in [(kb, true), (&space["days"], false)] {
        for row in rows(source) {
            let Some(date) = row["date"].as_str() else {
                continue;
            };
            let Ok(parsed) = date.parse::<NaiveDate>() else {
                continue;
            };
            let lag = (day - parsed).num_days();
            if !(0..=30).contains(&lag) {
                continue;
            }
            let lag = lag as usize;
            let partial = started.starts_with(date)
                && !matches!(started.get(11..), Some("00:00" | "00:00:00"));
            if keyboard_day {
                keys[lag] = physical(row, partial);
                if lag == 0 {
                    current = Some(row)
                }
            } else {
                shortcuts[lag] = combos(row, partial);
                if lag == 0 {
                    actions = row
                }
            }
        }
    }
    let row = current?;
    let base = keyboard(row, actions, &keys, &shortcuts)?;
    let w = words(day, writing);
    let writing_points = match w {
        0..=4800 => w / 160,
        4801..=6000 => 30 + (w - 4800) / 40,
        _ => 60 + (w - 6000) / 100,
    };
    let scroll = row["scrollDistance"].as_f64().unwrap_or(0.).max(0.);
    let raw = base
        .checked_add(writing_points)?
        .checked_add((scroll as u64) / 5000)?;
    let x = raw.saturating_sub(120) as u128;
    let square = x.checked_mul(x)?;
    let penalty = square
        .checked_mul(60)?
        .div_ceil(square.checked_add(46 * 46)?);
    let score = raw.checked_sub(penalty as u64)?;
    let grade = if row["keyPresses"] == 0 && w == 0 && scroll == 0. {
        ""
    } else {
        match score {
            190.. if w >= 10000 => "SSSS",
            150.. if w >= 6000 => "SSS",
            120.. if w >= 4800 => "SS",
            100.. if w >= 2667 => "S",
            90.. => "A",
            65.. => "B",
            50.. => "C",
            30.. => "D",
            _ => "E",
        }
    };
    Some((score, grade))
}

#[test]
fn malformed_unrelated_dates_do_not_hide_today() {
    use serde_json::json;
    let day = "2026-01-02".parse().unwrap();
    let row = json!({"date":"2026-01-02","keyPresses":1200,"keyPressCounts":{"A":1200}});
    let expected = calculate(day, &json!([row]), &Value::Null, &Value::Null).unwrap();
    let bad = json!([{"date":null},{"date":"bad"},row,{"date":"2026-01-03"}]);
    assert_eq!(
        calculate(
            day,
            &bad,
            &json!({"days":[{},{"date":"bad"}]}),
            &Value::Null
        ),
        Some(expected)
    );
    assert_eq!(
        calculate(day, &json!([{"date":"bad"}]), &Value::Null, &Value::Null),
        None
    );
    let history = (0..60)
        .map(|_| {
            Some(Detail {
                complete: true,
                ..Default::default()
            })
        })
        .collect::<Vec<_>>();
    assert!(units(&history, "A", u64::MAX, false).is_finite());
    let invalid = json!({"keyPresses":2,"physicalKeyCounts":{"A":2,"B":9007199254740991u64}});
    assert!(physical(&invalid, false).is_none());
}
