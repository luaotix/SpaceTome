//! Scheduled local versions for consolidated profiles. Statistics retain their
//! existing independent, verified snapshot and transfer protocol in maintenance.
use crate::{clip::backup as clipboard, db, paths, random_id};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::Connection;
use space_storage::{
    bundle::{self, Sections},
    config,
    protection::{Policy, Scope},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

mod recovery;
pub(crate) mod restore;
pub(crate) mod versions;
pub use recovery::{extract, list};
#[cfg(test)]
mod tests;

const CATEGORIES: [(Scope, &str); 4] = [
    (Scope::Settings, "settings"),
    (Scope::Notes, "notes"),
    (Scope::Wenxia, "wenxia"),
    (Scope::History, "history"),
];

fn included(name: &str) -> bool {
    !matches!(name, "SpaceClipTags.json" | "SpaceClipRecent.json")
        && !name.starts_with("SpaceNotes/")
        && !name.starts_with("SpaceKeys/panel-invalid-")
}
const TRANSIENT: [&str; 4] = ["Recent", "History", "Uses", "Choices"];
fn preferences(sections: &Sections) -> Result<Vec<u8>> {
    let mut filtered = sections.clone();
    filtered.retain(|name, _| included(name));
    // Launcher history is transient. Pinned aliases, sites and key bindings
    // are user choices, independent of whether clipboard history is backed up.
    if let Some(bytes) = filtered.get_mut("SpaceKeys/launcher.json") {
        let mut doc = space_core::strict::parse(config::json_bytes(bytes), 24)?;
        let prefs = doc.as_object_mut().context("主面板偏好格式无效")?;
        for name in TRANSIENT {
            prefs.remove(name);
        }
        *bytes = serde_json::to_vec(&doc)?;
    }
    Ok(bundle::encode(&filtered)?)
}

fn documents(profile: &Path) -> Result<Vec<(String, PathBuf)>> {
    let folder = paths::at(profile, &["Data", "SpaceNotes"])?;
    let mut docs = vec![];
    if folder.try_exists()? {
        space_platform::checked_dir(&folder)?;
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            if !entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("便笺名称无效"))?;
            ensure!(paths::name_ok(&name));
            space_platform::check_file(&entry.path())?;
            docs.push((name, entry.path()));
        }
        docs.sort();
    }
    Ok(docs)
}

fn preserve(
    db: &mut Connection,
    profile: &Path,
    sections: &Sections,
    (scope, name): (Scope, &'static str),
    scheduled: bool,
) -> Result<()> {
    use Scope::*;
    let keep = scope.versions().context("此类别没有轮换备份")?;
    if scheduled
        && scope == History
        && versions::latest(db, name)?.is_some_and(|(_, t)| t.starts_with(&db::today()))
    {
        return Ok(());
    }
    match scope {
        Settings => {
            let data = preferences(sections)?;
            let w = versions::Writer::begin(db, name)?;
            w.file(bundle::FILE, data.as_slice())?;
            w.finish(keep)?;
        }
        Notes => {
            let docs = documents(profile)?;
            if docs.is_empty() && versions::latest(db, name)?.is_none() {
                return Ok(());
            }
            let w = versions::Writer::begin(db, name)?;
            for (file, path) in &docs {
                use std::os::windows::fs::OpenOptionsExt;
                space_platform::check_file(path)?;
                let input = fs::OpenOptions::new().read(true).share_mode(1).open(path)?;
                w.file(file, input)?;
            }
            ensure!(documents(profile)? == docs, "便笺清单已经变化");
            w.finish(keep)?;
        }
        Wenxia | History => {
            let src = clipboard::source(profile)?;
            if !src.try_exists()? {
                ensure!(
                    !sections.contains_key("SpaceClipTags.json")
                        && versions::latest(db, name)?.is_none(),
                    "剪藏原库缺失，保留旧版"
                );
                return Ok(());
            }
            let temp = paths::at(
                profile,
                &["Runtime", &format!("snapshot-{}.tmp", random_id()?)],
            )?;
            fs::create_dir_all(temp.parent().unwrap())?;
            let result = (|| -> Result<()> {
                let style = if scope == Wenxia {
                    sections.get("SpaceNotes/SnippetStyle.json")
                } else {
                    None
                };
                let previous = if scheduled {
                    versions::source_mark(db, name)?
                } else {
                    None
                };
                let Some(stamp) = clipboard::project(
                    &src,
                    &temp,
                    scope,
                    style.map(Vec::as_slice),
                    previous.as_deref(),
                )?
                else {
                    return Ok(());
                };
                let w = versions::Writer::begin(db, name)?;
                w.mark(&stamp)?;
                w.file(clipboard::NAME, fs::File::open(&temp)?)?;
                if let Some(bytes) = style {
                    let mut styles = Sections::new();
                    styles.insert("SpaceNotes/SnippetStyle.json".into(), bytes.clone());
                    w.file(bundle::FILE, bundle::encode(&styles)?.as_slice())?;
                }
                w.finish(keep)?;
                Ok(())
            })();
            if temp.try_exists()? {
                space_platform::checked_dir(temp.parent().unwrap())?;
                space_platform::check_file(&temp)?;
                fs::remove_file(temp)?;
            }
            result?;
        }
        Stats => unreachable!(),
    };
    Ok(())
}

pub fn backup(profile: &Path, scheduled: bool) -> Result<()> {
    if !bundle::active(profile)? {
        ensure!(scheduled, "需要先合并个人设置");
        return Ok(());
    }
    let entries = bundle::load(profile)?;
    let policy = Policy::from_sections(&entries)?;
    if !CATEGORIES.iter().any(|(s, _)| policy.enabled(*s)) {
        return Ok(());
    }
    let mut db = versions::open(profile, true)?;
    let mut failed = vec![];
    for category in CATEGORIES {
        if !policy.enabled(category.0) {
            continue;
        }
        if let Err(err) = preserve(&mut db, profile, &entries, category, scheduled) {
            failed.push((category.1, err));
        }
    }
    if let Some((name, err)) = failed.into_iter().next() {
        return Err(err.context(format!("未能备份 {name}")));
    }
    Ok(())
}
pub fn counts(profile: &Path) -> Result<serde_json::Value> {
    let archive = versions::open(profile, false)?;
    let mut result = serde_json::Map::new();
    // Keep older slot-only snapshots discoverable without creating new ones.
    for name in CATEGORIES
        .map(|(_, name)| name)
        .into_iter()
        .chain(["slots"])
    {
        let n = archive.query_row("SELECT count(*) FROM versions WHERE scope=?", [name], |r| {
            r.get::<_, i64>(0)
        })?;
        result.insert(name.into(), n.into());
    }
    Ok(result.into())
}

pub async fn scheduled(profile: PathBuf) -> Result<()> {
    tokio::task::spawn_blocking(move || backup(&profile, true)).await?
}
