//! Local glyph recents. Never include queries or favorite text.
use super::{catalog::Tab, native::Output};
use serde::{Deserialize, Serialize};
use space_storage::config;
use std::path::Path;

const RECENT: &str = "Config/SpaceClipRecent.json";

const READ: &str = "无法读取最近使用，原文件已保留";
const SAVE: &str = "无法保存最近使用";

const COUNT: usize = 36;
pub fn valid(tab: Tab, glyph: &str) -> bool {
    if tab == Tab::Kaomoji {
        super::kaomoji::valid(glyph)
    } else {
        glyph.len() <= 128 && tab.find(glyph).is_some()
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recent {
    emoji: Vec<String>,
    symbols: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    kaomoji: Vec<String>,
}

pub type Loaded = Vec<String>;
fn read(root: &Path) -> Output<(Recent, Option<Vec<u8>>)> {
    let original = config::read(&root.join(RECENT)).map_err(|_| READ)?;
    let recent: Recent = match &original {
        Some(bytes) => serde_json::from_slice(config::json_bytes(bytes)).map_err(|_| READ)?,
        None => Recent::default(),
    };
    for (tab, rows) in [
        (Tab::Emoji, &recent.emoji),
        (Tab::Symbols, &recent.symbols),
        (Tab::Kaomoji, &recent.kaomoji),
    ] {
        if rows.len() > COUNT || rows.iter().any(|g| !valid(tab, g)) {
            return Err(READ);
        }
    }
    Ok((recent, original))
}
pub fn load(root: &Path, tab: Tab) -> Output<Loaded> {
    let (recent, _) = read(root)?;
    Ok(match tab {
        Tab::Emoji => recent.emoji,
        Tab::Symbols => recent.symbols,
        Tab::Kaomoji => recent.kaomoji,
    })
}
pub fn forget(root: &Path, face: &str) -> Output<Loaded> {
    let (mut recent, original) = read(root)?;
    let count = recent.kaomoji.len();
    recent.kaomoji.retain(|v| v != face);
    if recent.kaomoji.len() != count {
        let data = serde_json::to_vec(&recent).map_err(|_| SAVE)?;
        config::write_checked(&root.join(RECENT), &data, original.as_deref()).map_err(|_| SAVE)?;
    }
    Ok(recent.kaomoji)
}
pub fn remember(root: &Path, tab: Tab, glyph: Option<&str>) -> Output<Loaded> {
    let (mut recent, original) = read(root)?;
    let list = match tab {
        Tab::Emoji => &mut recent.emoji,
        Tab::Symbols => &mut recent.symbols,
        Tab::Kaomoji => &mut recent.kaomoji,
    };
    if let Some(glyph) = glyph {
        if !valid(tab, glyph) {
            return Err(SAVE);
        }
        if list.first().is_some_and(|g| g == glyph) {
            return Ok(list.clone());
        }
        list.retain(|g| g != glyph);
        list.insert(0, glyph.to_owned());
        list.truncate(COUNT);
    } else {
        list.clear();
    }
    let updated = list.clone();
    let data = serde_json::to_vec(&recent).map_err(|_| SAVE)?;
    config::write_checked(&root.join(RECENT), &data, original.as_deref()).map_err(|_| SAVE)?;
    Ok(updated)
}
