//! Extract to a new local recovery directory only. Never write into a live
//! settings tree, clipboard store, or the user's Markdown directory.
use super::*;
use std::io::Write;

pub fn list(profile: &Path) -> Result<()> {
    let db = versions::open(profile, false)?;
    let mut q = db.prepare("SELECT id,scope,created,bytes FROM versions ORDER BY id DESC")?;
    let mut rows = q.query([])?;
    while let Some(row) = rows.next()? {
        println!(
            "{}\t{}\t{}\t{}",
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, i64>(3)?
        );
    }
    Ok(())
}

fn target(dir: &Path, scope: Scope, name: &str) -> Result<PathBuf> {
    use Scope::*;
    let parts: &[&str] = match (scope, name) {
        (Settings | Wenxia, bundle::FILE) => &[bundle::DIR, name],
        (Wenxia | History, clipboard::NAME) => &["Data", "SpaceData", name],
        (Notes, file)
            if file.to_ascii_lowercase().ends_with(".md")
                && paths::name_ok(file)
                && !reserved(file) =>
        {
            &["Data", "SpaceNotes", name]
        }
        _ => bail!("此版本的文件名称无效"),
    };
    paths::at(dir, parts)
}
fn reserved(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        base.strip_prefix(p)
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    })
}

struct Synced(fs::File);
impl Write for Synced {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.sync_all()
    }
}
pub fn extract(profile: &Path, category: &str, version: &str) -> Result<PathBuf> {
    let (stage, dest) = stage_version(profile, category, version, None)?;
    stage.install(&dest)?;
    Ok(dest)
}

pub(super) fn stage_version(
    profile: &Path,
    category: &str,
    version: &str,
    expected: Option<&[u8]>,
) -> Result<(db::Staging, PathBuf)> {
    let (scope, name) = CATEGORIES
        .into_iter()
        .chain([(Scope::History, "slots")])
        .find(|&(_, n)| n == category)
        .context("未知备份类别")?;
    let mut archive = versions::open(profile, false)?;
    let db = archive.transaction()?;
    let id = if version == "latest" {
        versions::latest(&db, name)?.context("暂无备份")?.0
    } else {
        version.parse::<i64>()?
    };
    ensure!(id > 0);
    if let Some(hash) = expected {
        ensure!(
            db.prepare("SELECT 1 FROM versions WHERE id=? AND scope=? AND digest=?")?
                .exists(rusqlite::params![id, name, hash])?,
            "备份已轮换，请刷新列表"
        );
    }
    let dest = paths::at(
        profile,
        &[
            "Backups",
            &format!("Recovered-{name}-{id}-{}", random_id()?),
        ],
    )?;
    let stage = dest.with_extension("partial");
    ensure!(!dest.try_exists()? && !stage.try_exists()?);
    // Validate every hash and destination before writing even the first file.
    versions::read(&db, name, id, |file| {
        target(&stage, scope, file)?;
        Ok(io::sink())
    })?;
    let stage = db::Staging::create(stage)?;
    versions::read(&db, name, id, |file| {
        let path = target(&stage, scope, file)?;
        fs::create_dir_all(path.parent().unwrap())?;
        space_platform::checked_dir(path.parent().unwrap())?;
        Ok(Synced(fs::File::create_new(path)?))
    })?;
    db.commit()?;
    if scope == Scope::Settings || stage.join(bundle::DIR).try_exists()? {
        let entries = bundle::load(&stage)?;
        if scope == Scope::Wenxia {
            ensure!(entries
                .keys()
                .all(|key| key == "SpaceNotes/SnippetStyle.json"))
        }
    }
    if matches!(scope, Scope::Wenxia | Scope::History) {
        let restored = db::open(&clipboard::source(&stage)?, false, false)?;
        clipboard::verify(&restored, scope)?;
        if name == "slots" {
            ensure!(
                !restored
                    .prepare(
                        "SELECT 1 FROM items WHERE recent<>0 OR id NOT IN (SELECT item FROM slots)
                UNION ALL SELECT 1 FROM tags"
                    )?
                    .exists([])?,
                "旧位置副本包含其他历史"
            );
        }
    }
    Ok((stage, dest))
}
