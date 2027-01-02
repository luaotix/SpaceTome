//! Clipboard messages use the authenticated SpaceData pipe only. Metadata
//! is UTF-8. Binary formats and thumbnails are length-delimited, never base64.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};

pub const FILE_PATHS: &str = "@file-paths-v1";
pub const PAGE: usize = 48;
pub const MAX_CONTENT: usize = 112 * 1024 * 1024;
pub const MAX_TEXT: usize = 12 * 1024 * 1024;
pub const MAX_THUMB: usize = 64 * 1024;
pub const MAX_FORMATS: usize = 48;
pub const MAX_IMAGE_FILE: usize = 48 * 1024 * 1024;
pub const MAX_PIXELS: u64 = 24_000_000;
pub const MAX_SIDE: u32 = 16_384;
pub const MAX_PHOTOS: usize = 20;
pub const HTML_LIMIT: usize = 32 * 1024 * 1024;

/// Identifies the immutable source bytes in formats, never the thumbnail.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageInfo {
    pub name: String,
    pub captured: i64,
    pub format: String,
    pub animated: bool,
    pub position: usize,
    pub size: usize,
    pub checksum: [u8; 32],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileReport {
    pub saved: usize,
    pub too_large: usize,
    pub unsupported: usize,
    pub unavailable: usize,
    pub skipped: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Attachment {
    Image(ImageInfo),
    Files(FileReport),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Copy)]
pub struct Budget {
    pub used: u64,
    /// None means no automatic cleanup.
    pub limit: Option<(u32, u32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Storage {
    pub images: Budget,
    pub text: Budget,
    pub disk: u64,
    /// Unavailable before the profile has adopted the unified settings.
    pub backup: Option<(bool, bool)>,
}

/// Store the original application key so previous and new copies share one
/// filter. Display, exclusion checks and search accept the same local name.
pub const NOTES_SOURCE: &str = "SpaceNotes";
// Windows executable names cannot contain '|'. Plain process keys remain
// valid. The optional description travels with a record across backup/restore.
// Never group two executables just because their descriptions are identical.
pub const SOURCE_NAMES: &[(&str, &str)] = &[
    (NOTES_SOURCE, "便笺"),
    ("SpaceLayout", "窗序"),
    ("SpaceMonitor", "机况"),
    ("SpaceData", "数据服务"),
    ("SpaceWindLink", "清风关联"),
    ("SpaceTransfer", "资料迁移"),
    ("chrome", "Google Chrome"),
    ("msedge", "Microsoft Edge"),
    ("explorer", "文件资源管理器"),
    ("wechat", "微信"),
    ("weixin", "微信"),
    ("code", "Visual Studio Code"),
    ("spacetome", "SpaceTome"),
    ("winword", "Word"),
    ("excel", "Excel"),
    ("notepad", "记事本"),
    ("pixpin", "PixPin"),
    ("obsidian", "Obsidian"),
    ("qq", "QQ"),
    ("firefox", "Firefox"),
    ("powershell", "Windows PowerShell"),
    ("python", "Python"),
];

pub fn source_key(source: &str) -> &str {
    source.split_once('|').map_or(source, |(key, _)| key)
}

pub fn source_label(source: &str) -> &str {
    let key = source_key(source);
    SOURCE_NAMES
        .iter()
        .find(|(name, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, label)| *label)
        .or_else(|| {
            source
                .split_once('|')
                .map(|(_, label)| label)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(key)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<Box<Attachment>>,
    pub id: i64,
    pub stamp: i64,
    pub source: String,
    pub kind: Kind,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub characters: usize,
    #[serde(default)]
    pub paths: usize,
    pub link: String,
    pub width: u32,
    pub height: u32,
    pub copies: i64,
    pub uses: i64,
    pub star: bool,
    pub important: bool,
    pub manual: bool,
    pub labels: Vec<u32>,
    pub bytes: i64,
    pub groups: Vec<i64>,
    pub slots: Vec<u8>,
    pub rank: u8,
}
impl Entry {
    pub fn image(&self) -> Option<&ImageInfo> {
        match self.attachment.as_deref()? {
            Attachment::Image(info) => Some(info),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Kind {
    #[default]
    Text,
    Rich,
    Link,
    Image,
    Files,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "文字",
            Self::Image => "图片",
            Self::Files => "文件",
            Self::Link => "链接",
            Self::Rich => "富文本",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    History,
    Favorites,
    Important,
    Untagged,
    Label(u32),
    Slots,
    Group(i64),
}
impl Shelf {
    pub fn collection(&self) -> bool {
        matches!(
            self,
            Self::Favorites | Self::Important | Self::Untagged | Self::Label(_)
        )
    }
}
pub const LABEL_INDEX: &str = "Config/SpaceClipTags.json";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Query {
    pub shelf: Shelf,
    pub kind: Option<Kind>,
    pub term: String,
    #[serde(default)]
    pub source: Option<String>,
    pub offset: usize,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Page {
    pub items: Vec<Entry>,
    pub groups: Vec<(i64, String, i64)>,
    /// One-based positions on the wire are u8. Empty gaps are zero.
    pub slots: Vec<i64>,
    pub history: usize,
    pub stars: usize,
    pub important: usize,
    pub untagged: usize,
    pub labels: Vec<(u32, String, usize)>,
    pub storage_bytes: u64,
    pub import_failed: bool,
    pub index_failed: bool,
    pub total: usize,
}
impl Page {
    pub fn slot(&self, pos: u8) -> i64 {
        pos.checked_sub(1)
            .and_then(|i| self.slots.get(i as usize))
            .copied()
            .unwrap_or_default()
    }
    pub fn last_occupied(&self) -> u8 {
        self.slots
            .iter()
            .rposition(|&item| item != 0)
            .map_or(0, |i| (i + 1) as u8)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Pick {
    Id(i64),
    Rank(u8),
    Slot(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryPolicy {
    pub deduplicate: bool,
    pub promote_on_copy: bool,
}
impl Default for HistoryPolicy {
    fn default() -> Self {
        Self {
            deduplicate: true,
            promote_on_copy: true,
        }
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub enum Edit {
    FileReport(i64, FileReport),
    Used(i64),
    Copied(i64, HistoryPolicy),
    /// Preserve the original timestamp of a pre-metadata image at the
    /// first successful history copy, before its sorting timestamp changes.
    CopiedLegacyImage(i64, HistoryPolicy, Box<ImageInfo>),
    Promote(i64),
    /// Reorder matching positions in history or in one collection view.
    /// Both ends are stable IDs. The page offset never identifies a row.
    Reorder {
        view: Query,
        ids: Vec<i64>,
        target: i64,
        after: bool,
    },
    Star(i64, bool),
    Collect(Vec<i64>, Shelf),
    CollectNew(Vec<i64>, String),
    Group(i64, i64, bool),
    Create(String),
    DropGroup(i64),
    Slot(u8, i64),
    Remove(Vec<i64>, Shelf),
    UsedMany(Vec<i64>),
    Mark(i64, bool),
    Phrase {
        id: i64,
        text: String,
        labels: Vec<u32>,
    },
    ReorderLabel {
        id: u32,
        target: u32,
        after: bool,
    },
    Label(u32, String),
    DropLabel(u32),
    Tag(i64, u32, bool),
    Rename(i64, String),
}
#[derive(Debug, Serialize, Deserialize)]
pub enum Command {
    Storage,
    Today,
    Save {
        entry: Entry,
        digest: [u8; 32],
        slot: u8,
        #[serde(default)]
        policy: HistoryPolicy,
    },
    List(Query),
    Selection(Query, Option<(i64, i64)>),
    Read(Pick),
    Card(i64),
    CardImage(i64, usize),
    Update(Edit),
    ReloadLimits,
}
#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Storage(Storage),
    Today(String, [i64; 2]),
    Saved(i64),
    Reordered { first: i64, position: usize },
    Page(Page),
    Selected(Vec<i64>),
    Item(Entry),
    ImageChoices(Vec<(String, usize)>),
    ImageUnreadable,
    Empty,
    Failed,
}

pub type Parts = Vec<(String, Vec<u8>)>;
pub fn encode<T: Serialize>(header: &T, parts: &Parts) -> Result<Vec<u8>> {
    let mut out = vec![0; 4];
    serde_json::to_writer(&mut out, header)?;
    let n = u32::try_from(out.len() - 4)?;
    out[..4].copy_from_slice(&n.to_le_bytes());
    for (name, bytes) in parts {
        out.extend(u16::try_from(name.len())?.to_le_bytes());
        out.extend(u32::try_from(bytes.len())?.to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(bytes);
    }
    Ok(out)
}
pub fn decode<T: serde::de::DeserializeOwned>(mut data: &[u8]) -> Result<(T, Parts)> {
    fn take<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
        let (a, b) = data
            .split_at_checked(n)
            .ok_or_else(|| anyhow::anyhow!("剪藏数据不完整"))?;
        *data = b;
        Ok(a)
    }
    let n = u32::from_le_bytes(take(&mut data, 4)?.try_into()?) as usize;
    let header = serde_json::from_slice(take(&mut data, n)?)?;
    let mut parts = Vec::new();
    while !data.is_empty() {
        let name_len = u16::from_le_bytes(take(&mut data, 2)?.try_into()?) as usize;
        let bytes = u32::from_le_bytes(take(&mut data, 4)?.try_into()?) as usize;
        ensure!(name_len <= 1024 && parts.len() < MAX_FORMATS + 1 && bytes <= MAX_CONTENT);
        let name = std::str::from_utf8(take(&mut data, name_len)?)?.to_owned();
        parts.push((name, take(&mut data, bytes)?.to_vec()));
    }
    Ok((header, parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_binary_and_rejects_truncation() {
        let parts = vec![
            ("HTML Format".into(), vec![255, 0, 5]),
            ("富文本".into(), vec![0, 1]),
        ];
        let mut data = encode(&Command::Read(Pick::Rank(10)), &parts).unwrap();
        assert_eq!(decode::<Command>(&data).unwrap().1, parts);
        data.pop();
        assert!(decode::<Command>(&data).is_err());
        assert!(decode::<Command>(&[255; 16]).is_err());
    }
}
