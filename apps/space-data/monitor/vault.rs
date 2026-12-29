//! The sole SQLite writer is in SpaceData. SpaceMonitor sees only a snapshot and ACKs.
use super::{book, db, storage, Settings};
use anyhow::{ensure, Result};
use book::{Seed, Update};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
fn write_batch(batch: &book::Pending, c: &Connection) -> Result<()> {
    let rev = storage::bump(c)?;
    for (day, [up, down]) in &batch.unplaced {
        c.execute("INSERT INTO monitor_history VALUES(?1,'unplaced',?2,?3,?4)
                ON CONFLICT(day,source) DO UPDATE SET up=up+excluded.up,down=down+excluded.down,revision=excluded.revision",params![day,up,down,rev])?;
    }
    for ((day, hour), h) in &batch.hours {
        c.execute(
            "INSERT INTO monitor_hours VALUES(?1,?2,?3,?4,?5,?6,?7)
                ON CONFLICT(day,hour) DO UPDATE SET up=up+excluded.up,down=down+excluded.down,
                ms=ms+excluded.ms,net_ms=net_ms+excluded.net_ms,revision=excluded.revision",
            params![day, hour, h.bytes[0], h.bytes[1], h.ms, h.net_ms, rev],
        )?;
        super::application::write(c, day, *hour, h)?;
        let mut stmt=c.prepare_cached("INSERT INTO monitor_metrics VALUES(?1,?2,?3,?4,?5,?6)
                ON CONFLICT(day,hour,kind) DO UPDATE SET ms=ms+excluded.ms,weighted=weighted+excluded.weighted,peak=max(peak,excluded.peak)")?;
        for (name, value) in &h.metrics {
            stmt.execute(params![
                day,
                hour,
                name,
                value.ms,
                value.weighted,
                value.peak
            ])?;
        }
    }
    storage::set(c, "updated", &db::stamp())?;
    Ok(())
}

pub(super) fn seed(c: &Connection) -> Result<Seed> {
    let mut days = BTreeMap::new();
    for item in c
        .prepare("SELECT day,up,down FROM monitor_days WHERE up IS NOT NULL")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, [r.get(1)?, r.get(2)?])))?
    {
        let (k, v) = item?;
        days.insert(k, v);
    }
    let app_day = db::today();
    Ok(Seed {
        apps: super::application::load(c, &app_day)?,
        app_day,
        days,
        settings: storage::get(c, "settings")?,
        notified: storage::get(c, "notified")?,
    })
}
fn apply(c: &Connection, update: Update) -> Result<()> {
    match update {
        Update::Settings(raw) => {
            serde_json::from_str::<Settings>(&raw)?.validate()?;
            storage::set(c, "settings", &raw)?;
        }
        Update::Notified(day) => {
            ensure!(db::is_day(&day), "无效日期");
            storage::set(c, "notified", &day)?;
        }
        Update::Delta { .. } => anyhow::bail!("机况增量必须先暂存"),
    }
    storage::bump(c)?;
    Ok(())
}
#[cfg(test)]
pub(super) fn open(store: db::Store, handle: tokio::runtime::Handle) -> Result<book::Book> {
    let s = handle.block_on(store.read(seed))?;
    let journal = store.path.with_file_name("SpaceMonitor.pending");
    let receiver = std::sync::Mutex::new(Receiver::new()?);
    Ok(book::Book::new(s, move |op| {
        handle.block_on(receiver.lock().unwrap().save(&store, &journal, op))
    }))
}

fn digest(batch: &book::Pending) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(batch)?)))
}

// v2 keeps the existing (id, delta) journal and single receipt string. Legacy
// IDs are opaque. New IDs also bind one pipe session, sequence and contents.
fn receipt(id: &str) -> Result<Option<(&str, u64, &str)>> {
    let Some(rest) = id.strip_prefix("v2-") else {
        return Ok(None);
    };
    let Some((session, rest)) = rest.split_once('-') else {
        anyhow::bail!("机况暂存编号无效");
    };
    let Some((sequence, hash)) = rest.split_once('-') else {
        anyhow::bail!("机况暂存摘要缺失");
    };
    Ok(Some((session, sequence.parse()?, hash)))
}

// Keep the last unacknowledged aggregate on disk. A crash after COMMIT and
// before cleanup replays the receipt instead of counting the same bytes twice.
async fn commit(store: &db::Store, id: String, delta: book::Pending) -> Result<()> {
    store
        .write(move |c| {
            if let Some(previous) = storage::get(c, "space_monitor_receipt")? {
                if previous == id {
                    return Ok(());
                }
                if let (Some((old, last, _)), Some((session, seq, _))) =
                    (receipt(&previous)?, receipt(&id)?)
                {
                    ensure!(old != session || seq > last, "机况批号冲突或已过期");
                }
            }
            write_batch(&delta, c)?;
            storage::set(c, "space_monitor_receipt", &id)?;
            Ok(())
        })
        .await
}
pub(super) async fn replay(store: &db::Store, file: &Path) -> Result<()> {
    if file.try_exists()? {
        let (id, batch): (String, book::Pending) =
            serde_json::from_slice(&crate::paths::read(file, 8 * 1024 * 1024)?)?;
        if let Some((_, _, hash)) = receipt(&id)? {
            ensure!(hash == digest(&batch)?, "机况暂存内容与批号不符");
        }
        commit(store, id, batch).await?;
        let _ = fs::remove_file(file);
    }
    Ok(())
}
// Own the scratch path only after create_new succeeds. Dropping a cancelled
// blocking task's result also cleans up its unpublished file.
struct Staged {
    path: PathBuf,
    published: bool,
}
impl Staged {
    fn create(path: PathBuf, write: impl FnOnce(File) -> io::Result<()>) -> io::Result<Self> {
        let file = File::create_new(&path)?;
        let tmp = Self {
            path,
            published: false,
        };
        write(file)?;
        Ok(tmp)
    }
    fn publish(mut self, journal: &Path) -> io::Result<()> {
        fs::rename(&self.path, journal)?;
        self.published = true;
        Ok(())
    }
}
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}

// One receiver lives exactly as long as the inherited pipe. A new worker
// never resends the previous worker's memory. Its journal is replayed first.
pub(super) struct Receiver {
    session: String,
    committed: u64,
    last: Option<(u64, String)>,
}
impl Receiver {
    pub(super) fn new() -> Result<Self> {
        Ok(Self {
            session: space_platform::random_id()?,
            committed: 0,
            last: None,
        })
    }

    pub(super) async fn save(&mut self, store: &db::Store, file: &Path, op: Update) -> Result<()> {
        let Update::Delta { sequence, batch } = op else {
            return store.write(move |c| apply(c, op)).await;
        };
        let id = format!("v2-{}-{sequence}-{}", self.session, digest(&batch)?);
        if let Some((last, expected)) = &self.last {
            if sequence == *last {
                ensure!(&id == expected, "同一机况批次的内容不同");
                if self.committed == sequence {
                    return Ok(());
                }
            }
        }
        ensure!(sequence == self.committed + 1, "机况批次顺序异常");
        self.last = Some((sequence, id.clone()));
        let (id, batch) = stage(file, id, batch).await?;
        commit(store, id, batch).await?;
        let _ = fs::remove_file(file);
        self.committed = sequence;
        Ok(())
    }
}

async fn stage(file: &Path, id: String, batch: book::Pending) -> Result<(String, book::Pending)> {
    let tmp = file.with_extension(format!("{}.tmp", space_platform::random_id()?));
    let (id, batch, staged) = tokio::task::spawn_blocking(move || -> Result<_> {
        let bytes = serde_json::to_vec(&(&id, &batch))?;
        ensure!(bytes.len() <= 8 * 1024 * 1024, "机况汇总过大");
        let staged = Staged::create(tmp, |mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        })?;
        Ok((id, batch, staged))
    })
    .await??;
    // A cancelled blocking task must not replace a newer journal after shutdown.
    staged.publish(file)?;
    Ok((id, batch))
}

#[test]
fn failed_or_cancelled_staging_removes_only_its_own_file() -> Result<()> {
    let root = super::storage_tests::scratch()?;
    let path = root.join("SpaceMonitor.synthetic.tmp");
    let journal = root.join("SpaceMonitor.pending");
    fs::write(&journal, b"previous")?;
    for bytes in [b"partial".as_slice(), b"full packet"] {
        let result = Staged::create(path.clone(), |mut f| {
            f.write_all(bytes)?;
            Err(io::Error::other("injected I/O failure"))
        });
        assert!(result.is_err());
        assert!(!path.try_exists()?);
    }
    let stage = || Staged::create(path.clone(), |mut f| f.write_all(b"next"));
    drop(stage()?);
    assert!(!path.try_exists()?);
    assert!(stage()?.publish(&root.join("absent/journal")).is_err());
    assert!(!path.try_exists()?);
    assert_eq!(fs::read(&journal)?, b"previous");
    fs::write(&path, b"not mine")?;
    assert!(stage().is_err());
    assert_eq!(fs::read(&path)?, b"not mine");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::storage_tests::scratch;

    fn delta(up: i64) -> book::Pending {
        let mut batch = book::Pending::default();
        batch.unplaced.insert("2026-03-10".into(), [up, up * 2]);
        batch
    }

    async fn check(store: &db::Store, up: i64, revision: i64, id: Option<String>) -> Result<()> {
        store
            .read(move |c| {
                assert_eq!(storage::get(c, "space_monitor_receipt")?, id);
                assert_eq!(storage::revision(c)?, revision);
                assert_eq!(
                    seed(c)?.days.get("2026-03-10").copied().unwrap_or_default(),
                    [up, up * 2]
                );
                Ok(())
            })
            .await
    }

    #[tokio::test]
    async fn restart_after_stage_commit_or_cleanup_before_ack() -> Result<()> {
        for stop in ["staged", "committed", "cleaned"] {
            let dir = scratch()?;
            let file = dir.join("SpaceMonitor.pending");
            let store = db::Store::new(&dir, true)?;
            let id = format!(
                "v2-{}-1-{}",
                space_platform::random_id()?,
                digest(&delta(10))?
            );
            let (number, batch) = stage(&file, id.clone(), delta(10)).await?;
            if stop != "staged" {
                commit(&store, number, batch).await?;
            }
            if stop == "cleaned" {
                fs::remove_file(&file)?;
            }
            assert_eq!(file.exists(), stop != "cleaned");
            if stop == "staged" {
                check(&store, 0, 0, None).await?;
            } else {
                check(&store, 10, 1, Some(id.clone())).await?;
            }
            store.stop().await;
            let store = db::Store::new(&dir, false)?;
            replay(&store, &file).await?;
            assert!(!file.exists());
            check(&store, 10, 1, Some(id.clone())).await?;
            // A restarted child has its own sequence beginning at one.
            Receiver::new()?
                .save(
                    &store,
                    &file,
                    Update::Delta {
                        sequence: 1,
                        batch: delta(20),
                    },
                )
                .await?;
            let next = store
                .read(|c| storage::get(c, "space_monitor_receipt"))
                .await?;
            assert!(next.is_some() && next != Some(id));
            check(&store, 30, 2, next).await?;
            store.stop().await;
        }
        Ok(())
    }

    #[tokio::test]
    async fn failed_and_confirmed_batches_reject_conflicts_and_out_of_order_delivery() -> Result<()>
    {
        let dir = scratch()?;
        let file = dir.join("SpaceMonitor.pending");
        let store = db::Store::new(&dir, true)?;
        let mut receiver = Receiver::new()?;
        let delta_op = |sequence, up| Update::Delta {
            sequence,
            batch: delta(up),
        };
        store
            .write(|c| {
                c.execute_batch(
                    "CREATE TRIGGER fail_receipt BEFORE INSERT ON monitor_meta
                WHEN NEW.key='space_monitor_receipt' BEGIN SELECT RAISE(ABORT,'test'); END;",
                )?;
                Ok(())
            })
            .await?;
        assert!(receiver.save(&store, &file, delta_op(1, 10)).await.is_err());
        let original = fs::read(&file)?;
        assert!(receiver.save(&store, &file, delta_op(1, 10)).await.is_err());
        assert!(receiver.save(&store, &file, delta_op(1, 99)).await.is_err());
        assert!(receiver.save(&store, &file, delta_op(2, 20)).await.is_err());
        assert_eq!(fs::read(&file)?, original);
        check(&store, 0, 0, None).await?;
        store
            .write(|c| {
                c.execute_batch("DROP TRIGGER fail_receipt")?;
                Ok(())
            })
            .await?;
        receiver.save(&store, &file, delta_op(1, 10)).await?;
        receiver.save(&store, &file, delta_op(1, 10)).await?;
        assert!(receiver.save(&store, &file, delta_op(1, 99)).await.is_err());
        assert!(!file.exists());
        let (id, _): (String, book::Pending) = serde_json::from_slice(&original)?;
        check(&store, 10, 1, Some(id.clone())).await?;
        receiver.save(&store, &file, delta_op(2, 20)).await?;
        assert!(receiver.save(&store, &file, delta_op(1, 10)).await.is_err());
        let latest = store
            .read(|c| storage::get(c, "space_monitor_receipt"))
            .await?;
        for invalid in [original, serde_json::to_vec(&(id, delta(99)))?] {
            fs::write(&file, &invalid)?;
            assert!(replay(&store, &file).await.is_err());
            assert_eq!(fs::read(&file)?, invalid);
            check(&store, 30, 2, latest.clone()).await?;
        }
        store.stop().await;
        Ok(())
    }
}
