//! Reclaim ordinary history only. All clipboard writes use one serial pipe.
//! The idle worker shares its transactional counters and yields between batches.
use super::{backup, paths};
use crate::db;
use anyhow::{ensure, Context, Result};
use rusqlite::{Connection, TransactionBehavior};
use space_storage::{
    bundle,
    protection::{Cleanup, CleanupKind as Class, Policy},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;

const MIB: u64 = 1024 * 1024;
// Do not budget protected data: a shelf larger than the limit would otherwise
// cause newly copied items to be permanently deleted at every check.
const ORDINARY: &str = "recent>0 AND starred=0
    AND NOT EXISTS (SELECT 1 FROM favorite_meta WHERE item=items.id)
    AND NOT EXISTS (SELECT 1 FROM slots WHERE item=items.id)
    AND NOT EXISTS (SELECT 1 FROM members WHERE item=items.id)";

// Keep both limits when copies, pins, or a time slice interrupt a sweep.
// Neither new copies nor a drop in eligible bytes may increase the allowance.
#[derive(Clone, Copy)]
struct Sweep {
    floor: u64,
    remaining: u64,
}
mod budget;
mod queue;

#[derive(Default)]
struct State {
    store: Option<super::Archive>,
    limits: Option<[Cleanup; 2]>,
    initialized: bool,
    revision: Option<i64>,
    draining: [Option<(Cleanup, Sweep)>; 2],
    compact: bool,
}

#[derive(Default, Clone)]
pub(crate) struct Maintenance {
    requests: Arc<AtomicU64>,
    state: Arc<Mutex<State>>,
    queue: queue::Queue,
}

pub(super) struct Request<'a>(&'a Maintenance);
impl Drop for Request<'_> {
    fn drop(&mut self) {
        self.0.requests.fetch_add(1, Ordering::Release);
        self.0.queue.activity();
    }
}

fn rule(profile: &Path) -> Result<Option<[Cleanup; 2]>> {
    if !bundle::active(profile)? {
        return Ok(None);
    }
    let cfg = Policy::from_sections(&bundle::load(profile)?)?.limits();
    Ok(cfg.iter().any(|v| v.enabled).then_some(cfg))
}

impl State {
    // Opening the summary must never create or upgrade a personal library,
    // install triggers in it or start a cleanup. Reuse the writer's totals.
    fn overview(&self, root: &Path) -> Result<super::Storage> {
        use super::{Budget, Storage};
        use space_storage::protection::Scope;
        let policy = bundle::active(root)?
            .then(|| Policy::load(root))
            .transpose()?;
        let file = backup::source(root)?;
        let mut disk = 0;
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let path = file.with_file_name(format!("{}{suffix}", backup::NAME));
            if path.try_exists()? {
                disk += std::fs::metadata(path)?.len();
            }
        }
        let sums = |db: &Connection| -> Result<[u64; 2]> {
            // v1 has stars, slots and groups but no favorite_meta. Supply
            // the missing empty relation only inside this read-only query.
            let legacy = if super::Archive::schema_version(db)? == 1 {
                "WITH favorite_meta(item) AS (SELECT NULL WHERE 0) "
            } else {
                ""
            };
            Ok(db.query_row(&format!("{legacy}SELECT coalesce(sum(bytes+length(thumb)) FILTER (WHERE kind=3),0),
                coalesce(sum(bytes+length(thumb)) FILTER (WHERE kind<>3),0) FROM items WHERE {ORDINARY}"),
                [],|r|Ok([r.get(0)?,r.get(1)?]))?)
        };
        let used = if let Some(store) = &self.store {
            if self.revision == Some(revision(&store.db)?) {
                budget::totals(&store.db)?
            } else {
                sums(&store.db)?
            }
        } else if file.try_exists()? {
            sums(&db::open(&file, false, false)?)?
        } else {
            [0, 0]
        };
        let budget = |i: usize| Budget {
            used: used[i],
            limit: policy.and_then(|p| {
                let c = p.limits()[i];
                c.enabled.then_some((c.limit_mib, c.amount_mib))
            }),
        };
        Ok(Storage {
            images: budget(0),
            text: budget(1),
            disk,
            backup: policy.map(|p| (p.enabled(Scope::Wenxia), p.enabled(Scope::History))),
        })
    }

    fn reload(&mut self, profile: &Path) -> Result<()> {
        self.initialized = false;
        self.limits = None;
        let cfg = rule(profile)?;
        for (i, active) in self.draining.iter_mut().enumerate() {
            if active.is_some_and(|(old, _)| cfg.map(|c| c[i]) != Some(old)) {
                *active = None;
            }
        }
        self.limits = cfg;
        self.initialized = true;
        Ok(())
    }

    fn counts(&mut self) -> Result<[u64; 2]> {
        let db = &mut self.store.as_mut().context("剪藏未就绪")?.db;
        let current = revision(db)?;
        match self.revision {
            None => budget::install(db)?,
            Some(previous) if previous != current => budget::reset(db)?,
            _ => {}
        }
        self.revision = Some(current);
        budget::totals(db).or_else(|_| {
            budget::reset(db)?;
            budget::totals(db)
        })
    }

    fn needed(&mut self) -> Result<bool> {
        let Some(cfg) = self.limits else {
            return Ok(false);
        };
        if self.store.is_none() {
            return Ok(false);
        }
        let usage = self.counts()?;
        Ok(self.compact
            || cfg.iter().enumerate().any(|(i, c)| {
                c.enabled
                    && (self.draining[i].is_some() || usage[i] >= u64::from(c.limit_mib) * MIB)
            }))
    }
}

impl Maintenance {
    pub(super) fn foreground_request(&self) -> Request<'_> {
        // Signal before acquiring the writer. The worker yields after its current batch.
        self.requests.fetch_add(1, Ordering::AcqRel);
        Request(self)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, State>> {
        self.state
            .lock()
            .map_err(|_| anyhow::anyhow!("剪藏清理状态不可用"))
    }

    pub(super) fn apply(
        &self,
        root: &Path,
        cmd: super::Command,
        parts: super::Parts,
    ) -> Result<(super::Reply, super::Parts)> {
        use super::{Command, Reply};
        let mut state = self.lock()?;
        if matches!(cmd, Command::Storage) {
            return Ok((Reply::Storage(state.overview(root)?), vec![]));
        }
        if matches!(cmd, Command::ReloadLimits) {
            state.reload(root)?;
            if state.limits.is_some()
                && state.store.is_none()
                && backup::source(root)?.try_exists()?
            {
                state.store = Some(super::Archive::open(root)?);
            }
            self.queue.set(state.needed()?);
            return Ok((Reply::Empty, vec![]));
        }
        let opening = state.store.is_none();
        if opening {
            state.store = Some(super::Archive::open(root)?);
        }
        let changed = opening || matches!(cmd, Command::Save { .. } | Command::Update(_));
        let reply = state
            .store
            .as_mut()
            .context("剪藏未就绪")?
            .apply(cmd, parts);
        if changed {
            // Never report a committed copy as failed because cleanup is unavailable.
            if !state.initialized {
                let _ = state.reload(root);
            }
            self.queue.set(state.needed().unwrap_or(false));
        }
        reply
    }

    pub(crate) async fn scheduled(
        self,
        profile: PathBuf,
        stop: watch::Receiver<bool>,
        startup: bool,
    ) -> Result<()> {
        tokio::task::spawn_blocking(move || {
            let mut changed = false;
            let result = self.run(&profile, stop, startup, &mut changed);
            if changed {
                crate::devices::clipboard_cleaned();
            }
            result
        })
        .await?
    }

    fn run(
        &self,
        profile: &Path,
        stop: watch::Receiver<bool>,
        startup: bool,
        changed: &mut bool,
    ) -> Result<()> {
        let mut state = self.lock()?;
        if *stop.borrow() {
            return Ok(());
        }
        if startup {
            state.reload(profile)?;
            let legacy = matches!(
                space_storage::config::read(&profile.join(super::LABEL_INDEX)),
                Ok(None)
            ) && profile.join("Data/SpaceNotes/Snippets.json").is_file();
            if state.store.is_none()
                && (legacy || (state.limits.is_some() && backup::source(profile)?.try_exists()?))
            {
                state.store = Some(super::Archive::open(profile)?);
            }
            self.queue.set(state.needed()?);
            return Ok(());
        }
        let epoch = self.requests.load(Ordering::Acquire);
        if epoch % 2 == 1 || !self.queue.take(Instant::now()) {
            return Ok(());
        }
        // Recheck the authoritative setting once before a destructive burst.
        state.reload(profile)?;
        let Some(cfg) = state.limits else {
            return Ok(());
        };
        if state.store.is_none() {
            return Ok(());
        }
        let usage = state.counts()?;
        let mut pending = false;
        let interrupted = || *stop.borrow() || self.requests.load(Ordering::Acquire) != epoch;
        for (i, limit) in cfg.into_iter().enumerate() {
            if !limit.enabled {
                continue;
            }
            let class = Class::ALL[i];
            let high = u64::from(limit.limit_mib) * MIB;
            let mut running = state.draining[i].map(|(_, plan)| plan);
            if usage[i] < high && running.is_none() {
                continue;
            }
            let db = &mut state.store.as_mut().context("剪藏未就绪")?.db;
            let removed = drain_with(
                db,
                class,
                high,
                Allowance::for_budget(class, limit),
                &mut running,
                || Ok(!interrupted()),
                |db, _| Ok(budget::totals(db)?[i]),
            );
            state.draining[i] = running.map(|plan| (limit, plan));
            let removed = removed?;
            *changed |= removed > 0;
            state.compact |= removed > 0;
            // Don't spin when the oldest complete entry alone exceeds the allowance.
            pending |= running.is_some() || (removed > 0 && state.counts()?[i] >= high);
        }
        let defer = pending || interrupted();
        self.queue.set(pending || state.compact && defer);
        if state.compact && !defer {
            let source = backup::source(profile)?;
            let dir = source.parent().context("找不到剪藏目录")?;
            let db = db::open(&source, true, false)?;
            let requests = self.requests.clone();
            // Keep VACUUM off the foreground connection and release the writer lock.
            drop(state);
            let complete = compact(&db, dir, move || {
                *stop.borrow() || requests.load(Ordering::Acquire) != epoch
            })?;
            let mut state = self.lock()?;
            // An external reader can keep the WAL busy indefinitely. Retry only
            // after foreground interruption, never poll an idle database.
            state.compact = !complete && self.requests.load(Ordering::Acquire) != epoch;
            if complete {
                *changed = true;
                // Our own VACUUM changes data_version without changing logical sizes.
                if let Some(archive) = &state.store {
                    state.revision = Some(revision(&archive.db)?);
                }
            }
            if self.requests.load(Ordering::Acquire) != epoch {
                self.queue.set(state.needed()?);
            }
        }
        Ok(())
    }
}

fn revision(db: &Connection) -> Result<i64> {
    Ok(db.query_row("PRAGMA data_version", [], |r| r.get(0))?)
}
fn filter(class: Class) -> &'static str {
    match class {
        Class::Image => "kind=3",
        Class::Text => "kind IN (0,1,2)",
    }
}

#[derive(Clone, Copy)]
struct Allowance {
    bytes: u64,
    single_large_text: bool,
}
impl Allowance {
    fn for_budget(class: Class, limit: Cleanup) -> Self {
        Self {
            bytes: u64::from(limit.amount_mib) * MIB,
            single_large_text: class == Class::Text && limit.small_text_batch(),
        }
    }
}

#[cfg(test)]
fn ordinary_bytes(db: &Connection, class: Class) -> Result<u64> {
    Ok(db.query_row(
        &format!(
            "SELECT coalesce(sum(bytes+length(thumb)),0) FROM items WHERE {ORDINARY} AND {}",
            filter(class)
        ),
        [],
        |r| r.get(0),
    )?)
}

// Strict byte-budget cases. Never skip an older item to fit a newer,
// smaller item. Small text batches also exercise the standalone rule below.
#[cfg(test)]
fn drain(
    db: &mut Connection,
    class: Class,
    high: u64,
    amount: u64,
    active: &mut Option<Sweep>,
    proceed: impl FnMut() -> Result<bool>,
) -> Result<usize> {
    drain_with(
        db,
        class,
        high,
        Allowance {
            bytes: amount,
            single_large_text: false,
        },
        active,
        proceed,
        ordinary_bytes,
    )
}

fn drain_with(
    db: &mut Connection,
    class: Class,
    high: u64,
    allowance: Allowance,
    active: &mut Option<Sweep>,
    mut proceed: impl FnMut() -> Result<bool>,
    measure: impl Fn(&Connection, Class) -> Result<u64>,
) -> Result<usize> {
    let amount = allowance.bytes;
    ensure!(amount > 0 && amount < high);
    let mut removed = 0;
    let mut measured = None;
    let mut total = 0;
    loop {
        let version = revision(db)?;
        if measured != Some(version) {
            total = measure(db, class)?;
            measured = Some(version);
        }
        if active.is_none() && total < high {
            break;
        }
        let sweep = active.get_or_insert_with(|| Sweep {
            floor: total.saturating_sub(amount),
            remaining: amount,
        });
        let room = sweep.remaining.min(total.saturating_sub(sweep.floor));
        if room == 0 {
            *active = None;
            break;
        }
        if !proceed()? {
            break;
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if revision(&tx)? != version {
            continue;
        }
        let standalone = allowance.single_large_text && room == amount && total >= high;
        let batch = oldest(&tx, class, room, standalone)?;
        if batch.is_empty() {
            *active = None;
            break;
        }
        let mut freed = 0;
        {
            let mut text = tx.prepare_cached("DELETE FROM finder WHERE rowid=?")?;
            let mut item = tx.prepare_cached("DELETE FROM items WHERE id=?")?;
            for &(id, n) in &batch {
                ensure!(
                    text.execute([id])? == 1 && item.execute([id])? == 1,
                    "剪藏索引缺失"
                );
                freed += n;
            }
        }
        total = total.checked_sub(freed).context("剪藏容量异常")?;
        tx.commit()?;
        removed += batch.len();
        sweep.remaining = sweep.remaining.saturating_sub(freed);
        if sweep.remaining == 0 || total <= sweep.floor {
            *active = None;
            break;
        }
        std::thread::yield_now();
    }
    Ok(removed)
}

fn oldest(db: &Connection, class: Class, needed: u64, standalone: bool) -> Result<Vec<(i64, u64)>> {
    let mut q = db.prepare_cached(&format!(
        "SELECT id,bytes+length(thumb) FROM items WHERE {ORDINARY} AND {}
         ORDER BY recent ASC,id ASC LIMIT 128",
        filter(class)
    ))?;
    let mut rows = q.query([])?;
    let mut batch = Vec::new();
    let mut freed = 0u64;
    while let Some(row) = rows.next()? {
        let (id, size): (i64, u64) = (row.get(0)?, row.get(1)?);
        ensure!(size > 0, "剪藏内容大小无效");
        if size > needed - freed {
            // A large HTML payload could otherwise block every future sweep.
            // Only as the entire batch, and never the latest ordinary text.
            if standalone && batch.is_empty() && rows.next()?.is_some() {
                batch.push((id, size));
            }
            break;
        }
        batch.push((id, size));
        freed += size;
        if freed >= needed.min(8 * MIB) {
            break;
        }
    }
    Ok(batch)
}

// Reuse freed pages even when the volume cannot safely fit a temporary copy.
// Compaction is best effort, outside the committed history transactions.
fn compact(
    db: &Connection,
    dir: &Path,
    interrupted: impl Fn() -> bool + Send + 'static,
) -> Result<bool> {
    db.busy_timeout(Duration::from_millis(50))?;
    let checkpoint = || {
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            r.get::<_, i64>(0)
        })
    };
    if interrupted() || checkpoint()? != 0 {
        return Ok(false);
    }
    let (total, free): (u64, u64) = db.query_row(
        "SELECT page_count*page_size,freelist_count*page_size
        FROM pragma_page_count,pragma_freelist_count,pragma_page_size",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if free < 8 * MIB
        || free < total / 16
        || paths::space_required(dir, total.saturating_mul(2).saturating_add(64 * MIB)).is_err()
    {
        return Ok(true);
    }
    db.execute_batch("PRAGMA temp_store=FILE")?;
    // Large image blobs can move many pages in very few VM instructions.
    db.progress_handler(8, Some(interrupted));
    let result = db.execute_batch("VACUUM");
    db.progress_handler(0, None::<fn() -> bool>);
    match result {
        Err(e)
            if matches!(
                e.sqlite_error_code(),
                Some(rusqlite::ErrorCode::OperationInterrupted | rusqlite::ErrorCode::DatabaseBusy)
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e.into()),
        Ok(()) => Ok(checkpoint()? == 0),
    }
}

#[cfg(test)]
mod tests;
