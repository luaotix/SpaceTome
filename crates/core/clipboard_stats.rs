//! Clipboard activity never carries a payload, entry id, path, or ordered event.
//! All counts are per operation, except the explicit volume and item counters.
use crate::clip::Kind;
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Stable type order also used in the dashboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Content {
    Text,
    Image,
    Files,
    Link,
    Mixed,
    Unknown,
}
impl From<Kind> for Content {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Text | Kind::Rich => Self::Text,
            Kind::Image => Self::Image,
            Kind::Files => Self::Files,
            Kind::Link => Self::Link,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub copies: [i64; 6],
    pub pastes: [i64; 6],
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Day {
    pub date: String,
    pub copy_hours: [i64; 24],
    pub paste_hours: [i64; 24],
    pub apps: BTreeMap<String, Activity>,
    pub characters: i64,
    pub images: i64,
    pub files: i64,
    pub inferred: i64,
    pub history: i64,
    pub favorites: i64,
    pub slots: i64,
    pub plain: i64,
    pub batches: i64,
    pub drops: i64,
    pub taken: i64,
}

const MAX: i64 = 9_007_199_254_740_991;
fn sum(values: impl IntoIterator<Item = i64>) -> Result<i64> {
    let mut result = 0;
    for n in values {
        ensure!((0..=MAX - result).contains(&n), "剪贴板统计超出范围");
        result += n;
    }
    Ok(result)
}
impl Day {
    pub fn empty(date: String) -> Self {
        Self {
            date,
            ..Self::default()
        }
    }

    pub fn validate(&self) -> Result<()> {
        let copies = sum(self.copy_hours)?;
        let pastes = sum(self.paste_hours)?;
        let (mut c, mut p) = (0, 0);
        for (app, counts) in &self.apps {
            ensure!(
                !app.trim().is_empty()
                    && app.encode_utf16().count() <= 256
                    && !app.contains(['\\', '/', ':'])
                    && !app.chars().any(char::is_control),
                "剪贴板应用标识无效"
            );
            c = sum([c, sum(counts.copies)?])?;
            p = sum([p, sum(counts.pastes)?])?;
        }
        ensure!(copies == c && pastes == p, "剪贴板应用与小时总数不符");
        ensure!(
            sum([self.inferred, self.history, self.favorites, self.slots])? <= pastes
                && (0..=pastes).contains(&self.plain)
                && (0..=pastes).contains(&self.batches),
            "剪贴板取用方式计数无效"
        );
        for value in [
            self.characters,
            self.images,
            self.files,
            self.drops,
            self.taken,
        ] {
            sum([value])?;
        }
        Ok(())
    }

    /// Used for both adding independent device contributions and removing the
    /// frozen common baseline. Reject a regressing or internally inconsistent day.
    pub fn combine(mut self, other: &Self, subtract: bool) -> Result<Self> {
        ensure!(self.date == other.date, "剪贴板统计日期不符");
        self.validate()?;
        other.validate()?;
        let sign = if subtract { -1 } else { 1 };
        let adjust = |a: &mut [i64], b: &[i64]| {
            for (x, y) in a.iter_mut().zip(b) {
                *x += sign * y;
            }
        };
        adjust(&mut self.copy_hours, &other.copy_hours);
        adjust(&mut self.paste_hours, &other.paste_hours);
        for (name, counts) in &other.apps {
            let dest = self.apps.entry(name.clone()).or_default();
            adjust(&mut dest.copies, &counts.copies);
            adjust(&mut dest.pastes, &counts.pastes);
        }
        self.apps.retain(|_, v| *v != Activity::default());
        self.characters += sign * other.characters;
        self.images += sign * other.images;
        self.files += sign * other.files;
        self.inferred += sign * other.inferred;
        self.history += sign * other.history;
        self.favorites += sign * other.favorites;
        self.slots += sign * other.slots;
        self.plain += sign * other.plain;
        self.batches += sign * other.batches;
        self.drops += sign * other.drops;
        self.taken += sign * other.taken;
        self.validate()?;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additive_days_keep_real_zeros_and_reject_bad_or_private_data() {
        let mut a = Day::empty("2026-01-01".into());
        a.copy_hours[23] = 1;
        a.apps.entry("source".into()).or_default().copies[0] = 1;
        let mut b = Day::empty(a.date.clone());
        b.paste_hours[0] = 1;
        b.apps.entry("editor".into()).or_default().pastes[2] = 1;
        b.history = 1;
        b.taken = 10;
        b.batches = 1;
        let total = a.clone().combine(&b, false).unwrap();
        assert_eq!(total.clone().combine(&a, true).unwrap(), b);
        assert!(a.clone().combine(&total, true).is_err());
        a.apps.insert(r"C:\private".into(), Activity::default());
        assert!(a.validate().is_err());
        let mut v = serde_json::to_value(&b).unwrap();
        v["body"] = "not allowed".into();
        assert!(serde_json::from_value::<Day>(v).is_err());
        b.inferred += 1;
        assert!(b.validate().is_err());
    }
}
