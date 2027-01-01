//! Only scheduled snapshots carry a directory-bound marker. Older snapshots
//! cannot be distinguished from manual and pre-merge copies.
use super::*;
use chrono::{DateTime, NaiveDate, NaiveDateTime};

pub(super) const DIRECTORY: &str = "%Y%m%d-%H%M%S-%f";

#[cfg(test)]
mod tests;

// Keep the verified files open without write/delete sharing through rotation.
fn intact(dir: &Path, name: &str, time: NaiveDateTime) -> Result<(NaiveDate, Vec<fs::File>)> {
    let mut files = Vec::new();
    let mut hold = |path: &Path| -> Result<()> {
        space_platform::check_file(path)?;
        files.push(fs::OpenOptions::new().read(true).share_mode(1).open(path)?);
        Ok(())
    };
    space_platform::checked_dir(dir)?;
    let file = dir.join("manifest.json");
    hold(&file)?;
    let m = strict::parse(&paths::read(&file, 8192)?, 4)?;
    ensure!(m["automatic"] == name, "非自动快照");
    strict::fields(&m, &["automatic", "created", "main", "words"])?;
    let created = DateTime::parse_from_rfc3339(m["created"].as_str().context("缺少备份时间")?)?;
    ensure!(
        created.timestamp_micros() == time.and_utc().timestamp_micros(),
        "备份时间不符"
    );
    let has_words = m.get("words").context("缺少词频清单")?.is_string();
    ensure!(
        fs::read_dir(dir)?.count() == 2 + usize::from(has_words),
        "快照目录内容不符"
    );
    let main = dir.join(MAIN);
    hold(&main)?;
    ensure!(m["main"] == digest(&main)?, "主库摘要不符");
    if has_words {
        let folder = dir.join("WindInput");
        space_platform::checked_dir(&folder)?;
        let words = folder.join(words::FILE);
        hold(&words)?;
        ensure!(
            fs::read_dir(folder)?.count() == 1 && m["words"] == digest(&words)?,
            "词频库不符"
        );
    } else {
        ensure!(m["words"].is_null(), "词频清单错误");
    }
    Ok((created.date_naive(), files))
}

// False means the recorded replacement is missing or damaged. In that case
// leave every old copy alone and let the scheduler renew the snapshot first.
pub(super) fn expire(
    profile: &Path,
    first: NaiveDate,
    latest: DateTime<chrono::FixedOffset>,
) -> Result<bool> {
    let root = paths::at(profile, &["Backups"])?;
    if !root.try_exists()? || latest.date_naive() < first {
        return Ok(false);
    }
    space_platform::checked_dir(&root)?;
    let mut keep = None;
    let mut older = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(time) = NaiveDateTime::parse_from_str(&name, DIRECTORY) else {
            continue;
        };
        if time.format(DIRECTORY).to_string() != name {
            continue;
        }
        // Directory names are UTC nanoseconds, the saved stamp has microseconds.
        if time.and_utc().timestamp_micros() == latest.timestamp_micros() {
            if let Ok((day, files)) = intact(&entry.path(), &name, time) {
                if day == latest.date_naive() {
                    keep = Some(files);
                }
            }
        } else if time.date() <= first {
            // UTC and the recorded local date may differ by a day.
            older.push((entry.path(), name, time));
        }
    }
    let Some(_retained) = keep else {
        return Ok(false);
    };
    for (dir, name, time) in older {
        if !intact(&dir, &name, time).is_ok_and(|(day, _)| day < first) {
            continue;
        }
        // Never recursively remove a backup tree or any unrecognized file.
        let folder = dir.join("WindInput");
        if folder.try_exists()? {
            fs::remove_file(folder.join(words::FILE))?;
            fs::remove_dir(folder)?;
        }
        fs::remove_file(dir.join(MAIN))?;
        fs::remove_file(dir.join("manifest.json"))?;
        fs::remove_dir(dir)?;
    }
    Ok(true)
}
