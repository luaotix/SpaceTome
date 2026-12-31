//! The portable .jilu v1 data model and validation rules. No database, local
//! clock, device identity generation, compression or filesystem access.
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const FORMAT: i64 = 1;
pub const KB: &str = "keystats";
pub const WIND: &str = "windinput";
pub const CLIPBOARD: &str = "clipboard";
pub const SPACE: &str = "space";
pub const WORDS: &str = "words";
pub const DAY: &str = "days";
pub const WEEK: &str = "weeklyReports";
pub const TOTAL: &str = "summaries";
pub const HIST: &str = "historySnapshots";
pub const WRITING: [&str; 4] = [DAY, WEEK, TOTAL, HIST];
pub const KINDS: [&str; 9] = [KB, SPACE, CLIPBOARD, WIND, WORDS, DAY, WEEK, TOTAL, HIST];
pub const START: &str = "0001-01-01";
pub const END: &str = "9999-12-31";
pub const MAX: i64 = 9_007_199_254_740_991;

pub fn hash(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn digest(kind: &str, body: &Value) -> String {
    // Evidence and hand-entered annotations must not turn identical writing
    // metrics into conflicts. Never hash a local DB revision or import time.
    if WRITING.contains(&kind) {
        let mut item = body.clone();
        if let Some(m) = item.as_object_mut() {
            for f in ["origin", "evidenceId", "note"] {
                m.remove(f);
            }
        }
        return hash(item.to_string());
    }
    hash(body.to_string())
}
pub fn valid_hex(s: &str, width: usize) -> bool {
    s.len() == width && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn field(kind: &str) -> &'static str {
    match kind {
        WEEK => "start",
        TOTAL => "asOf",
        HIST => "observedOn",
        _ => "date",
    }
}
pub fn valid_label(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 36
        && !s.chars().any(char::is_control)
}
pub fn is_day(s: &str) -> bool {
    s.len() == 10
        && !s.starts_with("0000")
        && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok_and(|d| d.to_string() == s)
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: String,
    pub label: String,
    pub edition: String,
    pub origin: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub format: i64,
    pub family: String,
    pub token: String,
    pub created: String,
    pub zone: String,
    pub from: String,
    pub to: String,
    pub streams: Vec<Stream>,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Stream {
    pub device: Device,
    pub rows: Vec<Item>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind_peak: Option<f64>,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub kind: String,
    pub day: String,
    pub zone: String,
    pub base: String,
    pub ancestors: Vec<String>,
    pub digest: String,
    pub value: Value,
}
impl Item {
    pub fn new(kind: &str, day: &str, value: Value, base: &str) -> Self {
        Self {
            kind: kind.into(),
            day: day.into(),
            zone: String::new(),
            base: base.into(),
            ancestors: vec![],
            digest: digest(kind, &value),
            value,
        }
    }
    fn validate(&self) -> Result<()> {
        let k = self.kind.as_str();
        ensure!(
            KINDS.contains(&k) && is_day(&self.day) && valid_zone(&self.zone),
            "记录类型或日期不正确"
        );
        ensure!(
            self.base.is_empty() || valid_hex(&self.base, 64),
            "历史基线标识损坏"
        );
        ensure!(
            self.ancestors.len() <= 100_000 && self.ancestors.iter().all(|s| valid_hex(s, 64)),
            "非法来源版本"
        );
        let v = &self.value;
        if v.is_null() {
            ensure!(
                matches!(k, WIND | WORDS) && !self.base.is_empty() && self.digest == self.base,
                "无效的共同来源摘要"
            );
            return Ok(());
        }
        ensure!(
            v.is_object() && digest(k, v) == self.digest,
            "统计记录校验失败"
        );
        if k != WORDS {
            ensure!(v[field(k)] == self.day, "统计日期不一致");
        }
        let count = |x: &Value| x.as_i64().is_some_and(|n| (0..=MAX).contains(&n));
        let check_map = |x: &Value| {
            x.is_null()
                || x.as_object().is_some_and(|obj| {
                    obj.iter()
                        .all(|(k, n)| !k.is_empty() && k.len() <= 2048 && count(n))
                })
        };
        let whole =
            |x: &Value, fields: &[&str]| fields.iter().all(|k| x[*k].is_null() || count(&x[*k]));
        let real = |x: &Value, fields: &[&str]| {
            fields.iter().all(|k| {
                x[*k].is_null()
                    || x[*k]
                        .as_f64()
                        .is_some_and(|n| (0.0..=MAX as f64).contains(&n))
            })
        };
        let dist = |x: &Value, width: usize| {
            x.is_null()
                || x.as_array()
                    .is_some_and(|a| (a.len() == width || width == 0) && a.iter().all(count))
        };
        match k {
            CLIPBOARD => {
                serde_json::from_value::<crate::clipboard_stats::Day>(v.clone())?.validate()?;
            }
            KB => {
                ensure!(
                    count(&v["keyPresses"])
                        && check_map(&v["keyPressCounts"])
                        && check_map(&v["physicalKeyCounts"])
                        && check_map(&v["rawKeyPressCounts"])
                        && whole(
                            v,
                            &[
                                "leftClicks",
                                "rightClicks",
                                "middleClicks",
                                "sideBackClicks",
                                "sideForwardClicks",
                                "rawKeyPresses",
                                "injectedKeyDowns",
                                "repeatKeyDowns"
                            ]
                        )
                        && real(
                            v,
                            &["scrollDistance", "mouseDistance", "peakKPS", "peakCPS"]
                        ),
                    "键鼠计数无效"
                );
                for name in ["hourlyKeyPresses", "hourlyClicks"] {
                    ensure!(
                        v[name].is_null()
                            || v[name]
                                .as_array()
                                .is_some_and(|a| a.len() == 24 && a.iter().all(count)),
                        "小时分布无效"
                    );
                }
                ensure!(
                    v["appStats"].is_null()
                        || v["appStats"]
                            .as_object()
                            .is_some_and(|apps| apps.iter().all(|(n, a)| !n.is_empty()
                                && n.len() <= 2048
                                && a.is_object()
                                && whole(
                                    a,
                                    &[
                                        "KeyPresses",
                                        "LeftClicks",
                                        "RightClicks",
                                        "MiddleClicks",
                                        "SideBackClicks",
                                        "SideForwardClicks"
                                    ]
                                )
                                && real(a, &["ScrollDistance", "MouseDistance"])
                                && check_map(&a["KeyPressCounts"])
                                && check_map(&a["PhysicalKeyCounts"]))),
                    "应用统计无效"
                );
            }
            SPACE => {
                ensure!(
                    ["left", "right", "leftCombo", "rightCombo"]
                        .iter()
                        .all(|k| count(&v[*k]))
                        && check_map(&v["triggerLetters"]),
                    "空格次数异常"
                );
                let mut seen = BTreeSet::new();
                let mut sums = [0i64; 2];
                for action in v["actions"].as_array().context("动作缺失")? {
                    let id = action["id"].as_i64().context("编号无效")?;
                    ensure!(
                        (1..100000).contains(&id)
                            && seen.insert(id)
                            && count(&action["left"])
                            && count(&action["right"]),
                        "快捷键计数异常"
                    );
                    for (i, key) in ["left", "right"].iter().enumerate() {
                        sums[i] = sums[i]
                            .checked_add(action[*key].as_i64().unwrap())
                            .context("动作合计越界")?;
                    }
                }
                ensure!(
                    v["leftCombo"] == sums[0] && v["rightCombo"] == sums[1],
                    "快捷键合计不符"
                );
                if !v["bindings"].is_null() {
                    for bind in v["bindings"].as_array().context("按键明细无效")? {
                        ensure!(
                            bind.as_array().is_some_and(|a| a.len() == 4)
                                && bind[0].as_i64().is_some_and(|id| seen.contains(&id))
                                && (bind[1] == 1 || bind[1] == 2)
                                && bind[2]
                                    .as_str()
                                    .is_some_and(|s| !s.is_empty() && s.len() <= 64)
                                && count(&bind[3]),
                            "触发键无效"
                        );
                    }
                }
            }
            WIND => {
                ensure!(
                    count(&v["totalChars"])
                        && whole(
                            v,
                            &[
                                "chinese",
                                "english",
                                "punct",
                                "other",
                                "commitCount",
                                "activeSeconds",
                                "activeMillis",
                                "speedChars",
                                "codeLenSum",
                                "codeLenCount"
                            ]
                        )
                        && (v["speedV2"].is_null() || v["speedV2"].is_boolean())
                        && dist(&v["bySource"], 0),
                    "清风总量异常"
                );
                if let Some(obj) = v.get("bySchema").filter(|x| !x.is_null()) {
                    ensure!(
                        obj.as_object()
                            .is_some_and(|map| map.values().all(|item| item.is_object()
                                && whole(
                                    item,
                                    &["totalChars", "commitCount", "codeLenSum", "codeLenCount"]
                                )
                                && dist(&item["candidateDist"], 5))),
                        "输入方案统计异常"
                    );
                }
                if let Some(total) = ["chinese", "english", "punct", "other"]
                    .iter()
                    .map(|k| v[*k].as_i64())
                    .sum::<Option<i64>>()
                {
                    ensure!(v["totalChars"] == total, "清风分项合计不符");
                }
                for (key, width) in [("hours", 24), ("candidateDist", 5), ("codeLenDist", 6)] {
                    ensure!(
                        v[key].is_null()
                            || v[key]
                                .as_array()
                                .is_some_and(|a| a.len() == width && a.iter().all(count)),
                        "清风分布异常"
                    );
                }
            }
            WORDS => ensure!(
                v.as_object()
                    .unwrap()
                    .iter()
                    .all(|(word, n)| !word.is_empty() && word.len() <= 65536 && count(n) && n != 0),
                "词频统计无效"
            ),
            DAY | WEEK => ensure!(
                count(&v["words"])
                    && (v["durationMinutes"].is_null()
                        || v["durationMinutes"]
                            .as_f64()
                            .is_some_and(|x| x >= 0. && x <= MAX as f64))
                    && (k != WEEK
                        || (v["end"].as_str().is_some_and(is_day)
                            && chrono::NaiveDate::parse_from_str(&self.day, "%Y-%m-%d")?
                                .checked_add_days(chrono::Days::new(6))
                                .is_some_and(|date| v["end"] == date.to_string())
                            && v["durationMinutes"].is_number()
                            && v["highestDayWords"]
                                .as_i64()
                                .is_none_or(|n| Some(n) <= v["words"].as_i64())
                            && v["outperformedPercent"].as_f64().is_none_or(|n| n <= 100.)
                            && v["longestDayMinutes"]
                                .as_f64()
                                .is_none_or(|n| Some(n) <= v["durationMinutes"].as_f64())
                            && real(
                                v,
                                &[
                                    "highestDayWords",
                                    "longestDayMinutes",
                                    "outperformedPercent"
                                ]
                            ))),
                "写作记录异常"
            ),
            TOTAL => ensure!(
                whole(v, &["totalWords", "highestDayWords"])
                    && real(v, &["totalMinutes"])
                    && ["totalWords", "highestDayWords", "totalMinutes"]
                        .iter()
                        .any(|k| v[*k].is_number())
                    && (v["totalWords"].is_null()
                        || v["highestDayWords"].as_i64() <= v["totalWords"].as_i64())
                    && (v["highestDayDate"].is_null()
                        || v["highestDayWords"].is_number()
                            && v["highestDayDate"]
                                .as_str()
                                .is_some_and(|d| is_day(d) && d <= self.day.as_str())),
                "写作累计无效"
            ),
            HIST => ensure!(
                count(&v["writingDays"])
                    && whole(v, &["currentStreakDays", "longestStreakDays"])
                    && real(v, &["totalHours", "longestDayHours", "hoursPrecision"])
                    && v["currentStreakDays"].as_i64() <= v["longestStreakDays"].as_i64()
                    && v["longestStreakDays"].as_i64() <= v["writingDays"].as_i64()
                    && v["longestDayHours"].as_f64() <= v["totalHours"].as_f64()
                    && v["hoursPrecision"].as_f64().is_some_and(|p| p > 0.),
                "历史天数无效"
            ),
            _ => unreachable!(),
        }
        Ok(())
    }
}
pub fn valid_zone(s: &str) -> bool {
    matches!(s, "" | "mixed")
        || (s.len() == 6
            && s.is_ascii()
            && matches!(s.as_bytes()[0], b'+' | b'-')
            && &s[3..4] == ":"
            && s[1..3]
                .bytes()
                .chain(s[4..].bytes())
                .all(|b| b.is_ascii_digit())
            && s[1..3]
                .parse::<u8>()
                .is_ok_and(|h| h < 14 || (h == 14 && &s[4..] == "00"))
            && s[4..].parse::<u8>().is_ok_and(|m| m < 60))
}
pub fn range(lo: &str, hi: &str) -> Result<()> {
    ensure!(
        is_day(lo) && is_day(hi) && lo <= hi,
        "日期范围无效，请使用 YYYY-MM-DD"
    );
    Ok(())
}
impl Package {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.format == FORMAT, "迁移文件版本不兼容，请更新程序");
        ensure!(
            valid_hex(&self.family, 32)
                && valid_hex(&self.token, 32)
                && valid_zone(&self.zone)
                && chrono::DateTime::parse_from_rfc3339(&self.created).is_ok(),
            "迁移文件头异常"
        );
        range(&self.from, &self.to)?;
        let mut sources = BTreeSet::new();
        ensure!(
            !self.streams.is_empty() && self.streams.len() <= 128,
            "没有可导入的本机记录"
        );
        for stream in &self.streams {
            let d = &stream.device;
            ensure!(
                sources.insert(&d.id)
                    && valid_hex(&d.id, 32)
                    && valid_label(&d.label)
                    && matches!(d.origin.as_str(), "local" | "legacy" | "branch")
                    && d.edition == "Desktop",
                "设备身份不正确"
            );
            ensure!(!stream.rows.is_empty(), "空设备记录");
            if let Some(v) = stream.wind_peak {
                ensure!(
                    self.from == START
                        && self.to == END
                        && (0.0..=MAX as f64).contains(&v)
                        && stream.rows.iter().any(|r| r.kind == WIND),
                    "清风全期峰值或范围无效"
                );
            }
            let mut keys = BTreeSet::new();
            for item in &stream.rows {
                ensure!(
                    item.day >= self.from
                        && item.day <= self.to
                        && keys.insert((&item.kind, &item.day)),
                    "日期超出范围或重复"
                );
                item.validate()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_history_requires_valid_dates_identity_and_matching_digest() {
        let raw = serde_json::json!({
            "format":1, "family":"a".repeat(32),"token":"b".repeat(32),
            "created":"2026-12-14T12:00:00+08:00","zone":"+08:00",
            "from":"2026-12-14","to":"2026-12-14",
            "streams":[{"device":{"id":"c".repeat(32),"label":"fixture","edition":"Desktop","origin":"local"},
               "rows":[{"kind":"windinput","day":"2026-12-14","zone":"+08:00","base":"d".repeat(64),
                 "ancestors":[],"digest":"d".repeat(64),"value":null}]}]
        });
        let mut package: Package = serde_json::from_value(raw.clone()).unwrap();
        package.validate().unwrap();
        assert_eq!(serde_json::to_value(&package).unwrap(), raw);
        package.streams[0].rows[0].digest = "e".repeat(64);
        assert!(package.validate().is_err());
        package.streams[0].rows[0].digest = "d".repeat(64);
        package.streams[0].device.edition = "Unknown".into();
        assert!(package.validate().is_err());
        package.streams[0].device.edition = "Desktop".into();
        package.validate().unwrap();
        package.to = "2026-02-29".into();
        assert!(package.validate().is_err());
    }
}
