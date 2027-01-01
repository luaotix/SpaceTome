//! Private one-shot messages between the settings page and its SpaceData child.
//! The panel never opens a database. The child accepts no paths or item bodies.
use super::*;
use anyhow::{ensure, Result};
use std::io::{Read, Write};

pub const WORKER: &str = "--recovery-worker";
pub const RESULT: &str = "RecoveryResult.json";
pub const REQUEST_LIMIT: usize = 1024 * 1024;
pub const REPLY_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub scope: Scope,
    pub action: Action,
}
#[derive(Serialize, Deserialize)]
pub enum Action {
    Browse(Option<String>),
    Apply {
        token: String,
        selected: Vec<usize>,
        overwrites: Vec<usize>,
    },
}
#[derive(Serialize, Deserialize)]
pub struct Version {
    pub token: String,
    pub day: String,
    pub time: String,
    pub info: String,
}
#[derive(Serialize, Deserialize)]
pub struct Item {
    pub title: String,
    pub info: String,
    pub detail: String,
    pub exists: bool,
    // The database key is recomputed from the verified snapshot on apply.
    #[serde(skip)]
    pub id: i64,
}
#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub items: Vec<Item>,
    pub summary: String,
}
#[derive(Serialize, Deserialize)]
pub struct Page {
    pub versions: Vec<Version>,
    pub active: usize,
    pub preview: Result<Preview, String>,
}
pub type Reply = Result<Page, String>;

/// Consumed once after the writer stops. No selection, command or backup
/// content is persisted. Only a verified local folder can be opened from it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub scope: Scope,
    pub result: Result<String, String>,
}
impl Report {
    pub fn saved_folder(&self, profile: &Path) -> Option<std::path::PathBuf> {
        let name = self.result.as_ref().ok()?;
        let suffix = name.strip_prefix("BeforeRestore-")?;
        if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return None;
        }
        let root = profile.parent()?.join("Recovery");
        let folder = root.join(name);
        crate::checked_dir(&root).ok()?;
        crate::checked_dir(&folder).ok()?;
        Some(folder)
    }
}

/// Retain every selectable row of a large version. Only shorten preview
/// text, never the source document, row order or overwrite indicators.
pub fn send_reply(out: impl Write, mut reply: Reply, limit: usize) -> Result<()> {
    let mut bytes = Vec::new();
    for cap in [None, Some(1024), Some(256), Some(64)] {
        if let Some(cap) = cap {
            let Ok(Page {
                preview: Ok(preview),
                ..
            }) = &mut reply
            else {
                break;
            };
            for item in &mut preview.items {
                if item.detail.len() > cap {
                    item.detail.truncate(item.detail.floor_char_boundary(cap));
                    item.detail.push('…');
                }
            }
        }
        bytes.clear();
        serde_json::to_writer(&mut bytes, &reply)?;
        if bytes.len() <= limit {
            return write_frame(out, &bytes);
        }
    }
    send(
        out,
        &Reply::Err("此版本条目过多，无法在设置页预览。".into()),
        limit,
    )
}
pub fn send(out: impl Write, value: &impl Serialize, limit: usize) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= limit, "备份内容过多，无法一次显示");
    write_frame(out, &bytes)
}
fn write_frame(mut out: impl Write, bytes: &[u8]) -> Result<()> {
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(bytes)?;
    out.flush()?;
    Ok(())
}
pub fn receive<T: serde::de::DeserializeOwned>(mut input: impl Read, limit: usize) -> Result<T> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let size = u32::from_le_bytes(size) as usize;
    ensure!(size > 0 && size <= limit, "备份消息大小异常");
    let mut data = vec![0; size];
    input.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_previews_keep_order_and_conflicts() {
        let items = (1..=3)
            .map(|i| Item {
                title: i.to_string(),
                info: String::new(),
                detail: "日出".repeat(2000),
                exists: i == 2,
                id: i,
            })
            .collect();
        let reply = Ok(Page {
            versions: vec![],
            active: 0,
            preview: Ok(Preview {
                items,
                summary: String::new(),
            }),
        });
        let mut out = vec![];
        send_reply(&mut out, reply, 2000).unwrap();
        let items = receive::<Reply>(&out[..], 2000)
            .unwrap()
            .unwrap()
            .preview
            .unwrap()
            .items;
        assert_eq!(
            items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            ["1", "2", "3"]
        );
        assert!(items[1].exists && items.iter().all(|i| i.detail.ends_with('…') && i.id == 0));
    }
    #[test]
    fn reject_incomplete_or_oversized_frames() {
        let req = Request {
            scope: Scope::Notes,
            action: Action::Browse(None),
        };
        let mut bytes = vec![];
        send(&mut bytes, &req, REQUEST_LIMIT).unwrap();
        let decoded: Request = receive(&bytes[..], REQUEST_LIMIT).unwrap();
        assert_eq!(decoded.scope, Scope::Notes);
        assert!(receive::<Request>(&bytes[..bytes.len() - 1], REQUEST_LIMIT).is_err());
        assert!(receive::<Request>(&u32::MAX.to_le_bytes()[..], REQUEST_LIMIT).is_err());
        assert!(send(Vec::new(), &req, 2).is_err());
    }
}
