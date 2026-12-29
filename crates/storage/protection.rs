//! Settings for independent backups and the live clipboard budget. The
//! service and the launcher share these limits, including the displayed text.
use crate::{bundle, config};
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

pub const STATS_MINUTES: u64 = 30;
pub const PERSONAL_MINUTES: u64 = 5;
pub const CLEANUP_IDLE_SECONDS: u64 = 5;
pub const CLEANUP_MAX_WAIT_SECONDS: u64 = 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    Stats,
    Wenxia,
    History,
    Settings,
    Notes,
}

impl Scope {
    /// Statistics use the existing dated snapshots, separate from the
    /// rotating personal versions database.
    pub const fn versions(self) -> Option<i64> {
        match self {
            Self::Stats => None,
            Self::Wenxia => Some(30),
            Self::History => Some(2),
            Self::Settings | Self::Notes => Some(10),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capacity {
    Limit,
    Amount,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cleanup {
    pub enabled: bool,
    pub limit_mib: u32,
    pub amount_mib: u32,
}
impl Default for Cleanup {
    fn default() -> Self {
        Self {
            enabled: true,
            limit_mib: 1024,
            amount_mib: 200,
        }
    }
}

impl Cleanup {
    const LIMITS: &[u32] = &[
        256, 512, 768, 1024, 1536, 2048, 3072, 4096, 6144, 8192, 12288, 16384, 32768,
    ];
    const AMOUNTS: &[u32] = &[
        128, 150, 200, 256, 300, 400, 512, 768, 1024, 1536, 2048, 4096, 8192,
    ];

    fn valid(self) -> bool {
        Self::LIMITS.contains(&self.limit_mib)
            && Self::AMOUNTS.contains(&self.amount_mib)
            && self.amount_mib <= self.limit_mib / 2
    }
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
    /// Each batch must fit the largest supported entry without splitting
    /// it. Leave at least as much space for the newer half of the history.
    pub fn step(mut self, which: Capacity, increase: bool) -> Self {
        let half = self.limit_mib / 2;
        let (choices, value) = match which {
            Capacity::Limit => (Self::LIMITS, &mut self.limit_mib),
            Capacity::Amount => (Self::AMOUNTS, &mut self.amount_mib),
        };
        let next = if increase {
            choices.iter().find(|&&n| n > *value)
        } else {
            choices.iter().rev().find(|&&n| n < *value)
        };
        if let Some(&n) = next {
            if which == Capacity::Limit || n <= half {
                *value = n;
            }
        }
        if self.amount_mib > self.limit_mib / 2 {
            self.amount_mib = Self::AMOUNTS
                .iter()
                .copied()
                .rev()
                .find(|&n| n <= self.limit_mib / 2)
                .unwrap_or(Self::AMOUNTS[0]);
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    // Keep previous explicit choices, but new settings only write the
    // cleanup preference. The backup summary has no editing commands.
    #[serde(skip_serializing_if = "on")]
    pub stats: bool,
    #[serde(skip_serializing_if = "on")]
    wenxia: bool,
    #[serde(skip_serializing_if = "off")]
    history: bool,
    #[serde(skip_serializing_if = "on")]
    settings: bool,
    #[serde(skip_serializing_if = "on")]
    notes: bool,
    #[serde(default, skip_serializing_if = "Cleanup::is_default")]
    pub cleanup: Cleanup,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_cleanup: Option<Cleanup>,
    // Accept old null/true/false choices. Never emit a new per-slot policy.
    #[serde(default, rename = "slots", skip_serializing)]
    legacy_slots: Option<bool>,
}
fn on(value: &bool) -> bool {
    *value
}
fn off(value: &bool) -> bool {
    !value
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            stats: true,
            wenxia: true,
            history: false,
            settings: true,
            notes: true,
            cleanup: Cleanup::default(),
            text_cleanup: None,
            legacy_slots: None,
        }
    }
}
impl Policy {
    pub fn enabled(self, scope: Scope) -> bool {
        match scope {
            Scope::Stats => self.stats,
            Scope::Wenxia => self.wenxia,
            Scope::History => self.history,
            Scope::Settings => self.settings,
            Scope::Notes => self.notes,
        }
    }
    pub fn from_sections(sections: &bundle::Sections) -> io::Result<Self> {
        let Some(raw) = sections.get(bundle::POLICY) else {
            return Ok(Self::default());
        };
        let mut policy: Self = serde_json::from_slice(raw)?;
        policy.legacy_slots = None;
        if !policy.limits().iter().all(|v| v.valid()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "剪藏清理容量无效，已停止自动清理",
            ));
        }
        Ok(policy)
    }
    pub fn load(root: &Path) -> io::Result<Self> {
        if !bundle::active(root)? {
            return Ok(Self::default());
        }
        Self::from_sections(&bundle::load(root)?)
    }
    /// Image budget first. Existing single-budget installations keep their limit
    /// for images, and a previous choice of unlimited also covers text.
    pub fn limits(self) -> [Cleanup; 2] {
        [
            self.cleanup,
            self.text_cleanup.unwrap_or(Cleanup {
                enabled: self.cleanup.enabled,
                limit_mib: 512,
                amount_mib: 128,
            }),
        ]
    }
    pub fn set_limits(self, root: &Path, limits: [Cleanup; 2]) -> io::Result<Self> {
        if !limits.iter().all(|v| v.valid()) {
            return Err(io::Error::other("剪藏清理容量无效"));
        }
        let mut next = Self {
            cleanup: limits[0],
            text_cleanup: None,
            ..self
        };
        if next.limits()[1] != limits[1] {
            next.text_cleanup = Some(limits[1]);
        }
        let entries = bundle::load(root)?;
        if Self::from_sections(&entries)? != self {
            return Err(io::Error::other("数据与备份设置已变化，请重新打开此页"));
        }
        config::write_checked(
            &root.join("Config").join(bundle::POLICY),
            &serde_json::to_vec(&next)?,
            entries.get(bundle::POLICY).map(Vec::as_slice),
        )?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_slots_are_read_only_and_stale_changes_do_not_overwrite_policy() -> io::Result<()> {
        let root = crate::test_output::root().join(space_platform::random_id()?);
        std::fs::create_dir_all(root.join("Config/SpaceTome"))?;
        std::fs::write(root.join("Config").join(bundle::POLICY),
            br#"{"stats":true,"wenxia":true,"history":false,"slots":true,"settings":true,"notes":true}"#)?;
        bundle::consolidate(&root)?;
        std::fs::rename(root.join("Config"), root.join("Original"))?;
        let initial = Policy::load(&root)?;
        assert_eq!(initial, Policy::default());
        let first = initial.set_limits(
            &root,
            [
                initial.cleanup.step(Capacity::Amount, true),
                initial.limits()[1],
            ],
        )?;
        assert!(!first.history && first.wenxia);
        let cleanup = initial.cleanup.step(Capacity::Limit, true);
        assert!(initial
            .set_limits(&root, [cleanup, initial.limits()[1]])
            .is_err());
        let saved = first.set_limits(&root, [cleanup, initial.limits()[1]])?;
        assert_eq!(saved, Policy::load(&root)?);
        assert_eq!(saved.cleanup.limit_mib, 1536);
        assert!(!saved.history);
        let doc: serde_json::Value = serde_json::from_slice(&bundle::load(&root)?[bundle::POLICY])?;
        assert_eq!(doc, serde_json::json!({"cleanup":cleanup}));
        config::write(&root.join("Config").join(bundle::POLICY),
            br#"{"stats":true,"wenxia":false,"history":true,"slots":false,"settings":true,"notes":true}"#)?;
        let legacy = Policy::load(&root)?;
        let edited = legacy.set_limits(&root, [cleanup, initial.limits()[1]])?;
        assert!(!edited.wenxia && edited.history);
        assert_eq!(edited, Policy::load(&root)?);
        assert!(!root.join("Config/SpaceTome/backup.json").exists());
        Ok(())
    }

    #[test]
    fn budget_choices_always_separate_the_thresholds() {
        let mut choice = Cleanup::default();
        assert_eq!((choice.limit_mib, choice.amount_mib), (1024, 200));
        for dir in [true, false] {
            for _ in 0..Cleanup::LIMITS.len() {
                choice = choice.step(Capacity::Limit, dir);
                for inc in [false, true] {
                    for _ in 0..Cleanup::AMOUNTS.len() {
                        choice = choice.step(Capacity::Amount, inc);
                        assert!(choice.valid());
                        assert!(
                            choice.amount_mib as usize * 1024 * 1024
                                > space_core::clip::MAX_CONTENT + space_core::clip::MAX_THUMB
                        );
                    }
                }
            }
        }
        assert_eq!(choice.limit_mib, 256);
        assert_eq!(choice.amount_mib, 128);
    }
}
