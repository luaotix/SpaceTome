//! Local interactive recovery. Browsing needs no writer lease. Apply reopens
//! the exact version from a verified offline copy before changing live files.
use super::*;
use crate::{maintenance, words};
use chrono::{DateTime, Local, NaiveDateTime};
use sha2::{Digest, Sha256};
use space_storage::protection::recovery::{self as wire, Item};
use std::{io::Read, os::windows::fs::OpenOptionsExt};
pub(crate) use wire::Preview;
use Scope::*;

pub(crate) struct Version {
    pub scope: Scope,
    key: String,
    expected: Vec<u8>,
    bytes: u64,
    pub header: wire::Version,
}
fn header(key: &str, expected: &[u8], raw: &str, info: String) -> wire::Version {
    let (day, time) = match DateTime::parse_from_rfc3339(raw) {
        Ok(t) => {
            let t = t.with_timezone(&Local);
            (
                t.format("%Y年%-m月%-d日").to_string(),
                t.format("%H:%M:%S").to_string(),
            )
        }
        Err(_) => ("时间异常".into(), String::new()),
    };
    wire::Version {
        token: format!("{key}-{:x}", Sha256::digest(expected)),
        day,
        time,
        info,
    }
}
fn size_label(n: i64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{:.1} MiB", n as f64 / 1048576.)
    }
}
fn stats_version(backups: &Path, key: String) -> Result<Version> {
    let file = paths::at(backups, &[&key, "manifest.json"])?;
    space_platform::check_file(&file)?;
    let expected = paths::read(&file, 8192)?;
    let m = space_core::strict::parse(&expected, 4)?;
    let kind = if m["automatic"] == key {
        "自动备份"
    } else {
        "其他快照"
    };
    let header = header(
        &key,
        &expected,
        m["created"].as_str().unwrap_or_default(),
        kind.into(),
    );
    // Check only the manifest here. Import verifies the files themselves
    // against these digests after the writer stops.
    let digest = |value: &serde_json::Value| {
        value
            .as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    ensure!(
        !header.time.is_empty()
            && digest(&m["main"])
            && m.get("words").is_some_and(|v| v.is_null() || digest(v)),
        "迹录备份清单异常"
    );
    Ok(Version {
        scope: Stats,
        key,
        expected,
        bytes: 0,
        header,
    })
}

pub(crate) fn versions_for(profile: &Path, scope: Scope) -> Result<Vec<Version>> {
    let mut out = vec![];
    let backups = paths::at(profile, &["Backups"])?;
    if !backups.try_exists()? {
        return Ok(out);
    }
    if scope == Stats {
        let mut unreadable = false;
        for entry in fs::read_dir(&backups)? {
            let Ok(entry) = entry else {
                unreadable = true;
                continue;
            };
            let key = entry.file_name().to_string_lossy().into_owned();
            if NaiveDateTime::parse_from_str(&key, "%Y%m%d-%H%M%S-%f").is_err() {
                continue;
            }
            // Rotation may retire this directory after enumeration. A single
            // failed manifest must not mask the remaining recovery points.
            match stats_version(&backups, key) {
                Ok(version) => out.push(version),
                Err(_) => unreadable = true,
            }
        }
        ensure!(
            !unreadable || !out.is_empty(),
            "没有可读取的迹录备份清单，请检查备份目录或刷新重试"
        );
        out.sort_by(|a, b| b.key.cmp(&a.key));
    } else if versions::path(profile)?.try_exists()? {
        let db = versions::open(profile, false)?;
        let mut q = db.prepare(
            "SELECT id,created,digest,bytes FROM versions WHERE scope=? ORDER BY id DESC",
        )?;
        let mut rows = q.query([category(scope)?])?;
        while let Some(row) = rows.next()? {
            let key = row.get::<_, i64>(0)?.to_string();
            let expected = row.get::<_, Vec<u8>>(2)?;
            let n = row.get::<_, i64>(3)?;
            let header = header(&key, &expected, &row.get::<_, String>(1)?, size_label(n));
            out.push(Version {
                scope,
                key,
                expected,
                bytes: n.try_into().context("备份长度无效")?,
                header,
            });
        }
    }
    Ok(out)
}
fn category(scope: Scope) -> Result<&'static str> {
    ensure!(matches!(scope, Notes | Settings | Wenxia), "不支持此范围");
    Ok(CATEGORIES
        .iter()
        .find(|x| x.0 == scope)
        .context("未知类别")?
        .1)
}
impl Version {
    pub(super) fn required_bytes(&self, profile: &Path) -> Result<u64> {
        // One complete offline copy, plus the extracted version and the new
        // files being published. While the service is live, read metadata only.
        let mut needed = tree_size(profile)?.saturating_add(1024 * 1024);
        let (target, version) = match self.scope {
            Stats => (
                paths::at(profile, &["Data", "SpaceData"])?,
                tree_size(&paths::at(profile, &["Backups", &self.key])?)?,
            ),
            Notes => (paths::at(profile, &["Data", "SpaceNotes"])?, self.bytes),
            Settings | Wenxia => (paths::at(profile, &[bundle::DIR])?, self.bytes),
            _ => bail!("不支持此范围"),
        };
        if target.try_exists()? {
            needed = needed.saturating_add(tree_size(&target)?);
        }
        Ok(needed.saturating_add(version.saturating_mul(2)))
    }
    pub(crate) fn preflight_space(&self, profile: &Path) -> Result<()> {
        let parent = profile.parent().context("缺少资料上级目录")?;
        let root = paths::at(parent, &["Recovery"])?;
        if root.try_exists()? {
            space_platform::checked_dir(&root)?;
        }
        paths::space_required(parent, self.required_bytes(profile)?)
    }
    fn stage(&self, profile: &Path) -> Result<db::Staging> {
        Ok(recovery::stage_version(
            profile,
            category(self.scope)?,
            &self.key,
            Some(&self.expected),
        )?
        .0)
    }
    pub fn preview(&self, profile: &Path) -> Result<Preview> {
        let mut items = vec![];
        let mut summary = String::new();
        if self.scope == Stats {
            let m = space_core::strict::parse(&self.expected, 4)?;
            let words = if m["words"].is_string() {
                "包含词频库"
            } else {
                "此版没有词频库，恢复后会移除当前词频库"
            };
            summary = words.into();
        } else {
            let stage = self.stage(profile)?;
            match self.scope {
                Notes => {
                    for (title, path) in documents(&stage)? {
                        let mut buf = vec![];
                        fs::File::open(path)?.take(8192).read_to_end(&mut buf)?;
                        let exists =
                            paths::at(profile, &["Data", "SpaceNotes", &title])?.try_exists()?;
                        items.push(Item {
                            title,
                            info: String::new(),
                            detail: String::from_utf8_lossy(&buf).into_owned(),
                            exists,
                            id: 0,
                        });
                    }
                }
                Wenxia => {
                    let src = db::open(&clipboard::source(&stage)?, false, false)?;
                    let mut q=src.prepare("SELECT i.id,substr(i.title,1,120),substr(f.body,1,2048),i.width,i.height,i.bytes,
                        (SELECT group_concat(l.name,'、') FROM favorite_links a JOIN favorite_labels l ON l.id=a.label WHERE a.item=i.id)
                        FROM items i JOIN favorite_meta m ON m.item=i.id JOIN finder f ON f.rowid=i.id ORDER BY m.important DESC,m.position DESC,i.id")?;
                    let mut rows = q.query([])?;
                    while let Some(r) = rows.next()? {
                        let id = r.get(0)?;
                        let mut title: String = r.get(1)?;
                        let width: i64 = r.get(3)?;
                        let height: i64 = r.get(4)?;
                        if title.trim().is_empty() {
                            title = format!("图片 {width} × {height}  ·  #{id}")
                        }
                        let labels = r
                            .get::<_, Option<String>>(6)?
                            .unwrap_or_else(|| "无标签".into());
                        items.push(Item {
                            title,
                            info: format!("{}    ·    {}", labels, size_label(r.get(5)?)),
                            detail: r.get(2)?,
                            id,
                            exists: false,
                        });
                    }
                }
                Settings => {
                    let count = bundle::load(&stage)?.len();
                    summary = format!("包含 {count} 项设置");
                }
                _ => bail!("此类别不支持恢复"),
            }
        }
        Ok(Preview { items, summary })
    }
}

pub(crate) fn editor_locks(
    profile: &Path,
    scope: Scope,
) -> Result<(fs::File, Option<std::os::windows::io::OwnedHandle>)> {
    let notes = space_storage::notes_lock(profile).context("请先保存并关闭所有便笺，再恢复资料")?;
    let layout = if scope == Settings {
        let (lock, running) = space_storage::layout_instance(profile, true)?;
        ensure!(!running, "请先保存并关闭窗序，再恢复个人设置");
        Some(lock)
    } else {
        None
    };
    Ok((notes, layout))
}
fn checked_copy(source: &Path, target: &Path) -> Result<()> {
    space_platform::check_file(source)?;
    let mut input = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(source)?;
    let mut output = fs::File::create_new(target)?;
    io::copy(&mut input, &mut output)?;
    let meta = input.metadata()?;
    output.set_times(
        fs::FileTimes::new()
            .set_modified(meta.modified()?)
            .set_accessed(meta.accessed()?),
    )?;
    output.set_permissions(meta.permissions())?;
    output.sync_all()?;
    drop(output);
    ensure!(
        maintenance::digest(source)? == maintenance::digest(target)?,
        "恢复前副本校验失败"
    );
    Ok(())
}
fn tree_size(dir: &Path) -> Result<u64> {
    space_platform::checked_dir(dir)?;
    let mut bytes = 0u64;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let size = if meta.is_dir() {
            tree_size(&entry.path())?
        } else {
            meta.len().div_ceil(4096).saturating_mul(4096)
        };
        bytes = bytes.saturating_add(size);
    }
    Ok(bytes)
}
fn copy_tree(src: &Path, dst: &Path, root: &Path) -> Result<()> {
    space_platform::checked_dir(src)?;
    fs::create_dir(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        if (src == root.join("Runtime")
            && matches!(
                name.to_str(),
                Some("activity.lock" | "transfer.lock" | "SpaceNotes.lock" | wire::RESULT)
            ))
            || (src == root.join("Config/SpaceNotes") && name == "SpaceNotes.lock")
        {
            continue;
        }
        let to = dst.join(&name);
        if entry.file_type()?.is_dir() {
            copy_tree(&path, &to, root)?
        } else {
            checked_copy(&path, &to)?
        }
    }
    Ok(())
}
fn protect(profile: &Path) -> Result<PathBuf> {
    let root = paths::at(profile.parent().context("缺少资料上级目录")?, &["Recovery"])?;
    fs::create_dir_all(&root)?;
    space_platform::checked_dir(&root)?;
    let dest = root.join(format!(
        "BeforeRestore-{}-{:.8}",
        Local::now().format("%Y%m%d-%H%M%S"),
        random_id()?
    ));
    let stage = db::Staging::near(&dest)?;
    copy_tree(profile, &stage.join("Profile"), profile)?;
    stage.install(&dest)?;
    Ok(dest.join("Profile"))
}

fn settings(profile: &Path, saved: &Path, stage: &Path) -> Result<()> {
    let current = bundle::load(saved)?;
    let mut merged = bundle::decode(&preferences(&bundle::load(stage)?)?)?;
    for (key, value) in &current {
        if !included(key) {
            merged.insert(key.clone(), value.clone());
        }
    }
    let key = "SpaceKeys/launcher.json";
    // Only the current history is optional. The backup went through the
    // strict preferences check above, and the original bytes remain in saved.
    if let Some(serde_json::Value::Object(old)) = current
        .get(key)
        .and_then(|before| space_core::strict::parse(config::json_bytes(before), 24).ok())
    {
        let mut prefs = match merged.get(key) {
            Some(b) => space_core::strict::parse(config::json_bytes(b), 24)?,
            None => serde_json::json!({}),
        };
        for field in TRANSIENT {
            if let Some(v) = old.get(field) {
                prefs[field] = v.clone();
            }
        }
        merged.insert(key.into(), serde_json::to_vec(&prefs)?);
    }
    bundle::restore(profile, &current, &merged)?;
    Ok(())
}

// Publish a complete directory, including unrelated files and their sidecars.
// A failed rollback must leave the original outside any auto-cleaned stage.
fn publish(stage: &Path, target: &Path, saved: &Path) -> Result<()> {
    if !target.try_exists()? {
        return db::install_new(stage, target);
    }
    space_platform::checked_dir(target)?;
    // Keep rollback outside the live profile even if cleanup is interrupted.
    let old = saved.with_file_name("previous");
    db::install_new(target, &old)?;
    if let Err(e) = db::install_new(stage, target) {
        db::install_new(&old, target)
            .with_context(|| format!("请从 {} 取回原目录", old.display()))?;
        return Err(e);
    }
    db::discard_tree(&old)
        .with_context(|| format!("内容已恢复，旧目录副本未能清理，请核对 {}", old.display()))?;
    Ok(())
}
fn notes(profile: &Path, saved: &Path, stage: &Path, selected: &[&Item]) -> Result<()> {
    let target = paths::at(profile, &["Data", "SpaceNotes"])?;
    let temp = db::Staging::near(&target)?;
    let next = temp.join("new");
    if target.try_exists()? {
        copy_tree(&target, &next, profile)?
    } else {
        fs::create_dir(&next)?
    }
    for item in selected {
        let name = &item.title;
        ensure!(paths::name_ok(name) && name.to_ascii_lowercase().ends_with(".md"));
        let src = paths::at(stage, &["Data", "SpaceNotes", name])?;
        let dest = next.join(name);
        ensure!(
            dest.try_exists()? == item.exists,
            "同名便笺状态已改变，请刷新后重新确认"
        );
        let permissions = if item.exists {
            let original = fs::symlink_metadata(&dest)?.permissions();
            db::discard_file(&dest)?;
            Some(original)
        } else {
            None
        };
        checked_copy(&src, &dest)?;
        if let Some(original) = permissions {
            fs::set_permissions(&dest, original)?;
        }
    }
    publish(&next, &target, saved)
}
fn identity(data: &Path) -> Result<(String, String, String)> {
    let db = db::open(&paths::database(data, "SpaceData.db")?, false, false)?;
    Ok(db.query_row(
        "SELECT family,local,anchor FROM device_workspace WHERE single=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}
fn stats(profile: &Path, saved: &Path, version: &Version) -> Result<()> {
    let src = paths::at(saved, &["Backups", &version.key])?;
    ensure!(
        paths::read(&src.join("manifest.json"), 8192)? == version.expected,
        "备份清单已变化"
    );
    for file in [src.join("SpaceData.db"), words::file(&src)?] {
        for suffix in ["-wal", "-shm", "-journal"] {
            ensure!(
                !file
                    .with_file_name(format!(
                        "{}{suffix}",
                        file.file_name().unwrap().to_string_lossy()
                    ))
                    .try_exists()?,
                "备份含未校验的数据库旁文件"
            );
        }
    }
    let data = paths::at(profile, &["Data", "SpaceData"])?;
    let temp = db::Staging::near(&data)?;
    let fresh = temp.join("verified");
    maintenance::import(&src, &fresh, true)?;
    ensure!(
        identity(&fresh)? == identity(&data)?,
        "备份来自其他设备或资料组，不能整体恢复"
    );
    let next = temp.join("new");
    copy_tree(&data, &next, profile)?;
    for rel in [
        PathBuf::from("SpaceData.db"),
        PathBuf::from("WindInput").join(words::FILE),
    ] {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let file = next.join(rel.with_file_name(format!(
                "{}{suffix}",
                rel.file_name().unwrap().to_string_lossy()
            )));
            if file.try_exists()? {
                db::discard_file(&file)?
            }
        }
        let input = fresh.join(&rel);
        if input.try_exists()? {
            let dest = next.join(&rel);
            fs::create_dir_all(dest.parent().unwrap())?;
            checked_copy(&input, &dest)?;
        }
    }
    publish(&next, &data, saved)
}
pub(crate) fn apply(
    profile: &Path,
    version: &Version,
    preview: &Preview,
    indices: &[usize],
) -> Result<PathBuf> {
    let selected = indices
        .iter()
        .map(|&i| preview.items.get(i).context("请重新选择条目"))
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        matches!(version.scope, Notes | Wenxia) != selected.is_empty(),
        "请选择要恢复的内容"
    );
    let saved = protect(profile).context("无法完整保存恢复前的资料，未开始恢复")?;
    if version.scope == Stats {
        stats(profile, &saved, version)?
    } else {
        let stage = version.stage(&saved)?;
        match version.scope {
            Settings => settings(profile, &saved, &stage)?,
            Notes => notes(profile, &saved, &stage, &selected)?,
            Wenxia => crate::clip::restore::merge(
                profile,
                &stage,
                &selected.iter().map(|r| r.id).collect::<Vec<_>>(),
            )?,
            _ => bail!("不支持此范围"),
        }
    }
    Ok(saved)
}
