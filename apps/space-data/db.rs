use super::*;
use rusqlite::{OpenFlags as Flag, TransactionBehavior};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

pub fn stamp() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false)
}
pub fn today() -> String {
    chrono::Local::now().date_naive().to_string()
}
pub use space_core::jilu::is_day;
pub fn rev(db: &Connection, source: &str, bump: bool) -> Result<i64> {
    if bump {
        db.execute(
            "UPDATE source_revisions SET revision=revision+1 WHERE source=?1",
            [source],
        )?;
    }
    Ok(db.query_row(
        "SELECT revision FROM source_revisions WHERE source=?1",
        [source],
        |r| r.get(0),
    )?)
}
pub fn open(path: &Path, write: bool, create: bool) -> Result<Connection> {
    let mut flags = if write || create {
        Flag::SQLITE_OPEN_READ_WRITE
    } else {
        Flag::SQLITE_OPEN_READ_ONLY
    };
    if create {
        flags |= Flag::SQLITE_OPEN_CREATE;
    }
    let c = Connection::open_with_flags(
        path,
        flags | Flag::SQLITE_OPEN_NO_MUTEX | Flag::SQLITE_OPEN_NOFOLLOW,
    )?;
    c.busy_timeout(Duration::from_secs(3))?;
    c.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON;",
    )?;
    if write || create {
        c.execute_batch("PRAGMA synchronous=FULL;")?;
    }
    Ok(c)
}
pub fn check(c: &Connection, version: i64) -> Result<()> {
    ensure!(
        c.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? == 1095518531
            && c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == version
            && c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok"
            && !c.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "库标识、版本或完整性校验失败，保留原库"
    );
    Ok(())
}
pub fn backup(input: &Connection, dest: &mut Connection) -> Result<()> {
    use rusqlite::backup::{Backup, StepResult};
    let b = Backup::new(input, dest)?;
    let start = std::time::Instant::now();
    loop {
        match b.step(256)? {
            StepResult::Done => return Ok(()),
            StepResult::More => std::thread::yield_now(),
            StepResult::Busy | StepResult::Locked => std::thread::sleep(Duration::from_millis(25)),
            _ => bail!("备份被中断"),
        }
        ensure!(start.elapsed() < Duration::from_secs(120), "备份超时");
    }
}
// Only arm cleanup after an exclusive create. Keep disposable SQLite
// sidecars with the staged file. Never adopt an existing partial directory.
pub(crate) struct Staging {
    path: PathBuf,
    installed: bool,
}
impl Staging {
    pub fn create(path: PathBuf) -> Result<Self> {
        fs::create_dir(&path)?;
        Ok(Self {
            path,
            installed: false,
        })
    }
    pub fn near(target: &Path) -> Result<Self> {
        // A fresh device may nest two staging directories. Leave room for
        // SQLite's journal suffix even below a long Windows checkout path.
        // create_dir remains exclusive, including on a name collision.
        Self::create(target.with_file_name(format!("{:.16}.tmp", random_id()?)))
    }
    pub fn install(mut self, target: &Path) -> Result<()> {
        install_new(&self.path, target)?;
        self.installed = true;
        Ok(())
    }
}
impl std::ops::Deref for Staging {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        if !self.installed {
            let _ = discard_tree(&self.path);
        }
    }
}

// Only for disposable staging files and superseded directories that already
// have a verified recovery copy. Do not change attributes through a link.
pub(crate) fn discard_file(path: &Path) -> std::io::Result<()> {
    space_platform::check_file(path)?;
    let original = fs::symlink_metadata(path)?.permissions();
    if !original.readonly() {
        return fs::remove_file(path);
    }
    let mut writable = original.clone();
    writable.set_readonly(false);
    fs::set_permissions(path, writable)?;
    if let Err(e) = fs::remove_file(path) {
        let _ = fs::set_permissions(path, original);
        return Err(e);
    }
    Ok(())
}
pub(crate) fn discard_tree(path: &Path) -> std::io::Result<()> {
    space_platform::checked_dir(path)?;
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {}
        result => return result,
    }
    // Windows may leave read-only descendants after removing the other files.
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            discard_tree(&entry.path())?;
        } else {
            discard_file(&entry.path())?;
        }
    }
    fs::remove_dir(path)
}
// Existing v4 databases may already have action totals but lack one or
// both query indexes. Never replay the totals backfill just to add an index.
pub(crate) fn ensure_rollups(c: &Connection) -> Result<()> {
    if !c
        .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='action_totals'")?
        .exists([])?
    {
        c.execute_batch(include_str!("rollups.sql"))?;
    }
    c.execute_batch(
        "CREATE INDEX IF NOT EXISTS space_changes ON space_versions(revision,day);
         CREATE INDEX IF NOT EXISTS keyboard_maps ON activity_days(source,day,json_type(body,'$.appStats'));",
    )?;
    Ok(())
}

pub fn initialize(target: &Path, snapshot: Option<&Path>) -> Result<()> {
    ensure!(!target.try_exists()?, "只允许导入空目标");
    let stage = Staging::near(target)?;
    let temp = stage.join("pending.db");
    let mut c = open(&temp, true, true)?;
    if let Some(source) = snapshot {
        let old = open(source, false, false)?;
        check(&old, 3)?;
        backup(&old, &mut c)?;
        check(&c, 3)?;
    } else {
        c.execute_batch(include_str!("activity-schema.sql"))?;
    }
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    t.execute_batch(include_str!("v4.sql"))?;
    {
        let mut stmt = t.prepare("SELECT source,day,record_json,home_json FROM source_days")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let obj: Value = serde_json::from_str(&r.get::<_, String>(2)?)?;
            ensure!(obj["date"] == r.get::<_, String>(1)?, "日期标识不符");
            facts::project(
                &t,
                &r.get::<_, String>(0)?,
                obj,
                1,
                Some(serde_json::from_str(&r.get::<_, String>(3)?)?),
            )?;
        }
    }
    ensure_rollups(&t)?;
    check(&t, 4)?;
    t.commit()?;
    c.execute_batch("PRAGMA journal_mode=DELETE;")?;
    drop(c);
    install_new(&temp, target)?;
    Ok(())
}
pub fn install_new(temp: &Path, target: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let ok = unsafe {
        MoveFileExW(
            wide(temp).as_ptr(),
            wide(target).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
const READ_SLOTS: u32 = 4;
type Job = Box<dyn FnOnce(&mut Connection) + Send + 'static>;
#[derive(Clone)]
pub struct Store {
    pub path: PathBuf,
    // One consumer (the supervised taskbar). Bursts need only one refresh.
    pub readout: std::sync::Arc<tokio::sync::Notify>,
    tx: mpsc::Sender<Option<Job>>,
    readers: std::sync::Arc<std::sync::Mutex<Vec<Connection>>>,
    read_slots: std::sync::Arc<tokio::sync::Semaphore>,
}
impl Store {
    pub fn new(dir: &Path, allow_create: bool) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join("SpaceData.db");
        if !path.try_exists()? {
            ensure!(allow_create, "日用数据库缺失，已停止写入");
            initialize(&path, None)?;
        }
        let mut c = open(&path, true, false)?;
        check(&c, 4)?;
        {
            let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            ensure_rollups(&t)?;
            t.commit()?;
        }
        if space_storage::daily_mode() {
            crate::devices::activate_pending(&mut c)?;
        }
        monitor::ensure_schema(&mut c)?;
        crate::space_sound::schema(&c)?;
        c.execute_batch(receipts::SCHEMA)?;
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;")?;
        let (tx, mut rx) = mpsc::channel::<Option<Job>>(64);
        std::thread::Builder::new()
            .name("activity-sqlite".into())
            .spawn(move || {
                while let Some(Some(job)) = rx.blocking_recv() {
                    job(&mut c);
                }
                let _ = c.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
            })?;
        Ok(Self {
            path,
            readout: Default::default(),
            tx,
            readers: Default::default(),
            read_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(READ_SLOTS as usize)),
        })
    }
    pub async fn write<T: Send + 'static>(
        &self,
        op: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.commit(op, None).await
    }
    pub async fn write_activity<T: Send + 'static>(
        &self,
        op: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.commit(op, Some(self.readout.clone())).await
    }
    async fn commit<T: Send + 'static>(
        &self,
        op: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
        readout: Option<std::sync::Arc<tokio::sync::Notify>>,
    ) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        let job: Job = Box::new(move |c| {
            let result = (|| {
                let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let val = op(&t)?;
                t.commit()?;
                if let Some(wake) = readout {
                    wake.notify_one();
                }
                Ok(val)
            })();
            let _ = tx.send(result);
        });
        self.tx
            .send(Some(job))
            .await
            .map_err(|_| anyhow!("写入通道已关闭"))?;
        rx.await?
    }
    pub async fn read<T: Send + 'static>(
        &self,
        op: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let file = self.path.clone();
        let permit = self.read_slots.clone().acquire_owned().await?;
        let pool = self.readers.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let cached = pool.lock().unwrap_or_else(|e| e.into_inner()).pop();
            let mut c = match cached {
                Some(db) => db,
                None => open(&file, false, false)?,
            };
            let t = c.transaction()?;
            let val = op(&t)?;
            t.commit()?;
            pool.lock().unwrap_or_else(|e| e.into_inner()).push(c);
            Ok(val)
        })
        .await?
    }
    pub async fn stop(&self) {
        // The semaphore is FIFO. New reads queue behind this barrier. Each
        // blocking worker returns its connection before releasing the permit,
        // even when its caller has already cancelled the async request.
        let _drained = self.read_slots.acquire_many(READ_SLOTS).await;
        self.read_slots.close();
        self.readers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let _ = self.tx.send(None).await;
        self.tx.closed().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stop_waits_for_cancelled_readers_before_checkpoint() -> Result<()> {
        let root = crate::test_output::root().join(random_id()?);
        let store = Store::new(&root, true)?;
        let (ready, started) = oneshot::channel();
        let (finish, wait) = std::sync::mpsc::channel();
        let reader = store.clone();
        let request = tokio::spawn(async move {
            reader
                .read(move |c| {
                    check(c, 4)?;
                    ready.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(10))?;
                    Ok(())
                })
                .await
        });
        started.await?;
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        let mut stop = std::pin::pin!(store.stop());
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut stop)
            .await
            .is_err());
        finish.send(())?;
        tokio::time::timeout(Duration::from_secs(4), stop).await?;
        assert!(store.readers.lock().unwrap().is_empty());
        assert!(store.read(|_| Ok(())).await.is_err());
        assert!(store.write(|_| Ok(())).await.is_err());
        Ok(())
    }

    #[test]
    fn failed_staging_preserves_originals_and_removes_only_owned_files() -> Result<()> {
        let root = crate::test_output::root().join(random_id()?);
        fs::create_dir_all(&root)?;
        let old = root.join("existing.partial");
        fs::create_dir(&old)?;
        fs::write(old.join("keep"), b"other")?;
        assert!(Staging::create(old.clone()).is_err());
        let target = root.join("output.db");
        assert!(initialize(&target, Some(&old.join("keep"))).is_err());
        assert!(!target.try_exists()?);
        let s = Staging::near(&target)?;
        fs::create_dir(s.join("nested"))?;
        fs::write(s.join("nested/pending.db-wal"), b"pending")?;
        assert!(s.install(&old).is_err());
        assert_eq!(fs::read(old.join("keep"))?, b"other");
        assert_eq!(fs::read_dir(&root)?.count(), 1);
        Ok(())
    }
}
