//! Independent JLWC store. Never copy the source database, only completed daily aggregates.
use super::*;
use paths::{at, database, Settings};
use std::{
    collections::HashSet,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
const SCHEMA:&str="CREATE TABLE daily_words(day TEXT NOT NULL,word TEXT NOT NULL,hits INTEGER NOT NULL,
    PRIMARY KEY(day,word),CHECK(length(day)=10 AND day IS date(day) AND length(word)>0 AND typeof(hits)='integer' AND hits>0)) WITHOUT ROWID;
    CREATE TABLE app_state(key TEXT PRIMARY KEY,value TEXT NOT NULL) WITHOUT ROWID;
    PRAGMA user_version=1; PRAGMA application_id=0x4a4c5743;";
pub const FILE: &str = "SpaceData.Words.db";
pub fn file(data: &Path) -> Result<PathBuf> {
    database(&at(data, &["WindInput"])?, FILE)
}
fn path(profile: &Path) -> Result<PathBuf> {
    file(&at(profile, &["Data", "SpaceData"])?)
}
pub fn check(c: &Connection) -> Result<()> {
    ensure!(
        c.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? == 0x4a4c5743
            && c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 1,
        "词频版本无效"
    );
    Ok(())
}
fn metadata(c: &Connection) -> Result<Value> {
    check(c)?;
    let s = c
        .query_row(
            "SELECT value FROM app_state WHERE key='wind_words_meta'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    Ok(serde_json::from_str(s.as_deref().unwrap_or("{}"))?)
}
pub fn read(profile: &Path, day: &str, period: &str, collecting: bool, failed: bool) -> Value {
    let mut answer = json!({"day":day,"first":"","period":period,"terms":[],"meta":{"status":"missing"},"collecting":collecting,"failed":failed});
    let result = (|| -> Result<()> {
        let file = path(profile)?;
        if !file.try_exists()? {
            return Ok(());
        }
        let mut db = db::open(&file, false, false)?;
        let c = db.transaction()?;
        let m = metadata(&c)?;
        let start = match period {
            "day" => day.to_string(),
            "all" => "0001-01-01".into(),
            "7" | "30" => c.query_row(
                "SELECT date(?1,?2)",
                [day, if period == "7" { "-6 days" } else { "-29 days" }],
                |r| r.get::<_, String>(0),
            )?,
            _ => bail!("无效范围"),
        };
        let terms=c.query_row("SELECT json_group_array(json_array(word,n)) FROM (SELECT word,sum(hits) n FROM daily_words WHERE day BETWEEN ?1 AND ?2 GROUP BY word ORDER BY word)",[start.as_str(),day],|r|r.get::<_,String>(0))?;
        let first = c.query_row("SELECT coalesce(min(day),'') FROM daily_words", [], |r| {
            r.get::<_, String>(0)
        })?;
        c.commit()?;
        answer["first"] = json!(first);
        answer["terms"] = serde_json::from_str(&terms)?;
        answer["meta"] = public_meta(&m);
        Ok(())
    })();
    if result.is_err() {
        answer["meta"] = json!({"status":"unavailable"});
        answer["failed"] = json!(true);
    }
    answer
}
pub mod filters;
pub fn public_meta(meta: &Value) -> Value {
    let updated = meta["updated"]
        .as_str()
        .filter(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok());
    json!({"status":"ok","updated":updated})
}
fn copy(src: &Connection, dst: &Connection) -> Result<()> {
    check(dst)?;
    ensure!(
        dst.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok"
            && src.query_row(
                "SELECT type FROM sqlite_schema WHERE name='daily_words'",
                [],
                |r| r.get::<_, String>(0)
            )? == "table"
            && src.query_row("PRAGMA quick_check(daily_words)", [], |r| r
                .get::<_, String>(0))?
                == "ok",
        "无效词频库"
    );
    dst.execute_batch("CREATE TEMP TABLE fresh(day TEXT,word TEXT,hits INTEGER NOT NULL,PRIMARY KEY(day,word)) WITHOUT ROWID;")?;
    {
        let mut insert = dst.prepare("INSERT INTO fresh VALUES(?,?,?)")?;
        let mut stmt = src.prepare("SELECT day,word,hits FROM daily_words ORDER BY day,word")?;
        let mut rows = stmt.query([])?;
        let mut last = String::new();
        while let Some(r) = rows.next()? {
            let (d, w, n) = (
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            );
            ensure!(
                !d.is_empty()
                    && (d == last || db::is_day(&d))
                    && !w.is_empty()
                    && (1..=9_007_199_254_740_991).contains(&n),
                "词频记录无效"
            );
            insert.execute(params![d, w, n])?;
            last = d;
        }
    }
    dst.execute_batch("DELETE FROM daily_words AS saved WHERE saved.day IN (SELECT DISTINCT day FROM fresh)
        AND NOT EXISTS (SELECT 1 FROM fresh WHERE fresh.day=saved.day AND fresh.word=saved.word);
        INSERT INTO daily_words SELECT day,word,hits FROM fresh WHERE true ON CONFLICT(day,word) DO UPDATE SET hits=excluded.hits WHERE hits<>excluded.hits;
        DROP TABLE temp.fresh;")?;
    let value = json!({"status":"ok","updated":db::stamp()});
    dst.execute("INSERT INTO app_state VALUES('wind_words_meta',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[value.to_string()])?;
    Ok(())
}
pub(super) fn with_input(file: &Path, read: impl FnOnce(Connection) -> Result<()>) -> Result<()> {
    let side = |s: &str| {
        let mut p = file.as_os_str().to_owned();
        p.push(s);
        PathBuf::from(p)
    };
    let (wal, shm) = (side("-wal"), side("-shm"));
    if wal.try_exists()? && shm.try_exists()? {
        let hold = |p| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(p)
        };
        let _wal = hold(&wal)?;
        let _shm = hold(&shm)?;
        return read(db::open(file, false, false)?);
    }
    // A closed WAL database must not gain -wal/-shm sidecars during a read.
    let _lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(file)?;
    ensure!(!side("-journal").try_exists()?, "来源正在变更");
    // An interrupted close can leave a WAL without SHM. Keep both files
    // read-only and deny writers/deletion throughout the SQLite connection.
    // An orphan SHM is just an index and carries no committed data.
    let log = if wal.try_exists()? {
        let log = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&wal)?;
        ensure!(!shm.try_exists()?, "来源正在变更");
        Some(log)
    } else {
        None
    };
    let p = file
        .to_str()
        .context("文件名无效")?
        .replace('\\', "/")
        .replace('%', "%25")
        .replace('#', "%23")
        .replace('?', "%3F");
    let policy = if log.is_some() {
        "vfs=win32-none"
    } else {
        "immutable=1"
    };
    let uri = format!("file:///{p}?mode=ro&{policy}");
    use rusqlite::OpenFlags as F;
    let c = Connection::open_with_flags(
        uri,
        F::SQLITE_OPEN_URI | F::SQLITE_OPEN_READ_ONLY | F::SQLITE_OPEN_NO_MUTEX,
    )?;
    if log.is_some() {
        // Build the WAL index in memory before the first page read.
        c.execute_batch("PRAGMA locking_mode=EXCLUSIVE;")?;
    }
    c.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")?;
    read(c)
}
#[derive(Debug)]
pub(super) struct SegmentationFailed;
impl std::fmt::Display for SegmentationFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("清风每日词云分词失败")
    }
}

// The extension owns text, segmentation, and the atomic consume + publish
// transaction. Only check the generation, never read the queued text.
fn pending_generation(source: &Path, newest: bool) -> Result<Option<i64>> {
    let mut generation = None;
    with_input(source, |c| {
        if c.prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='pending_segments'")?
            .exists([])?
        {
            generation = c
                .query_row(
                    if newest {
                        "SELECT generation FROM pending_segments ORDER BY generation DESC LIMIT 1"
                    } else {
                        "SELECT generation FROM pending_segments ORDER BY generation LIMIT 1"
                    },
                    [],
                    |r| r.get(0),
                )
                .optional()?;
        }
        Ok(())
    })?;
    Ok(generation)
}

mod bridge;
mod incremental;
#[cfg(test)]
mod tests;

pub fn sync(profile: &Path) -> Result<()> {
    let settings = Settings::new(profile)?;
    let root = settings.input()?;
    let source = database(
        &at(&root, &["extension-data", "daily-wordcloud"])?,
        "words.sqlite3",
    )?;
    let backup = path(profile)?;
    if !source.try_exists()? && !backup.try_exists()? {
        return Ok(());
    }
    // Trial data, unconfigured imports and ordinary reads never launch code.
    let native = if space_storage::daily_mode()
        && settings.data.get("windInputDir").is_some()
        && source.is_file()
    {
        bridge::process(&root, &source).context(SegmentationFailed)?
    } else {
        None
    };
    fs::create_dir_all(backup.parent().unwrap())?;
    let create = !backup.try_exists()?;
    let stage = create.then(|| db::Staging::near(&backup)).transpose()?;
    let target = stage
        .as_ref()
        .map(|dir| dir.join("words.db"))
        .unwrap_or_else(|| backup.clone());
    with_input(&source, |mut input| {
        let mut db = db::open(&target, true, create)?;
        if create {
            db.execute_batch(SCHEMA)?;
        }
        let src = input.transaction()?;
        let dst = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(receipt) = native {
            incremental::sync(&src, &dst, receipt)?;
        } else {
            copy(&src, &dst)?;
            dst.execute("DELETE FROM app_state WHERE key='wordcloud_cursor'", [])?;
        }
        src.commit()?;
        dst.commit()?;
        Ok(())
    })?;
    if create {
        db::install_new(&target, &backup)?;
    }
    Ok(())
}
