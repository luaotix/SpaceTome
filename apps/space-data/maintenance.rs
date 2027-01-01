use super::*;
use sha2::{Digest, Sha256};
use space_storage::protection::STATS_DAYS;
mod retention;
const MAIN: &str = "SpaceData.db";
pub fn verify(c: &Connection) -> Result<()> {
    db::check(c, 4)?;
    devices::verify(c)?;
    if c.prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='input_retired'")?
        .exists([])?
    {
        ensure!(!c.prepare("SELECT 1 FROM (SELECT session,lo,lag(hi) OVER (PARTITION BY session ORDER BY lo) AS prev FROM input_retired) WHERE prev>=lo
            UNION ALL SELECT 1 FROM input_retired r JOIN input_batches b ON b.session=r.session AND b.sequence BETWEEN r.lo AND r.hi LIMIT 1")?.exists([])?,"输入回执区间重叠");
    }
    monitor::verify(c)?;
    ensure!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok",
        "完整性校验失败"
    );
    let marker: Option<String> = c
        .query_row(
            "SELECT value FROM app_state WHERE key='writing_images_removed'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let mut removed: std::collections::BTreeSet<String> =
        serde_json::from_str(marker.as_deref().unwrap_or("[]"))?;
    for table in ["raw_objects", "writing_imports", "writing_evidence"] {
        let mut stmt = c.prepare(&format!("SELECT sha256,content FROM {table}"))?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let body = row.get_ref(1)?.as_blob()?;
            if table == "writing_evidence"
                && body.is_empty()
                && removed.remove(&row.get::<_, String>(0)?)
            {
                continue;
            }
            let hash = format!("{:X}", Sha256::digest(body));
            ensure!(
                hash.eq_ignore_ascii_case(&row.get::<_, String>(0)?),
                "来源原件校验失败"
            );
        }
    }
    ensure!(removed.is_empty(), "写作截图移除标记与原记录不一致");
    for sql in [
        "SELECT 1 FROM (SELECT action_id,sum(left_count),sum(right_count) FROM space_action_counts GROUP BY action_id
        EXCEPT SELECT action_id,left_count,right_count FROM action_totals)
        UNION ALL SELECT 1 FROM action_totals t WHERE NOT EXISTS (SELECT 1 FROM space_action_counts a WHERE a.action_id=t.action_id)",
        "SELECT 1 FROM application_days a WHERE NOT EXISTS (SELECT 1 FROM activity_days d WHERE d.source='keystats' AND a.day=d.day)
        UNION ALL SELECT 1 FROM space_days s LEFT JOIN space_versions v USING(day) WHERE v.day IS NULL
        UNION ALL SELECT 1 FROM activity_days d WHERE d.revision>(SELECT revision FROM source_revisions WHERE source=d.source)
        UNION ALL SELECT 1 FROM space_versions WHERE revision>(SELECT revision FROM source_revisions WHERE source='space')"
    ]{ensure!(!c.prepare(sql)?.exists([])?,"统计汇总或索引不一致");}
    Ok(())
}
fn verify_words(c: &Connection) -> Result<()> {
    words::check(c)?;
    ensure!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok",
        "独立词频库校验失败"
    );
    c.query_row("SELECT count(*) FROM daily_words", [], |_| Ok(()))?;
    Ok(())
}
fn copy(src: &Path, dst: &Path, check: fn(&Connection) -> Result<()>) -> Result<()> {
    fs::create_dir_all(dst.parent().unwrap())?;
    let source = db::open(src, false, false)?;
    let mut target = db::open(dst, true, true)?;
    db::backup(&source, &mut target)?;
    target.execute_batch("PRAGMA journal_mode=DELETE;")?;
    check(&target)
}
pub(crate) fn digest(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hasher)?;
    Ok(format!("{:X}", hasher.finalize()))
}
fn staging(target: &Path) -> Result<db::Staging> {
    ensure!(!target.try_exists()?, "目标必须为全新目录");
    fs::create_dir_all(target.parent().context("目标缺少所在目录")?)?;
    db::Staging::near(target)
}
pub(crate) fn import(source: &Path, target: &Path, restore: bool) -> Result<()> {
    let (input, terms) = if restore {
        let input = paths::database(source, MAIN)?;
        let terms = words::file(source)?;
        let manifest = strict::parse(
            &paths::read(&paths::at(source, &["manifest.json"])?, 8192)?,
            4,
        )?;
        ensure!(
            manifest["main"] == digest(&input)?
                && manifest["words"]
                    == if terms.try_exists()? {
                        json!(digest(&terms)?)
                    } else {
                        Value::Null
                    },
            "备份哈希不匹配"
        );
        (input, terms)
    } else {
        (
            paths::database(source, "v3.db")?,
            paths::database(source, "words.sqlite3")?,
        )
    };
    let stage = staging(target)?;
    let main = stage.join(MAIN);
    if restore {
        copy(&input, &main, verify)?;
    } else {
        db::initialize(&main, Some(&input))?;
        verify(&db::open(&main, false, false)?)?;
    }
    if terms.try_exists()? {
        copy(&terms, &words::file(&stage)?, verify_words)?;
    }
    stage.install(target)
}
pub fn backup(profile: &Path, data: &Path) -> Result<PathBuf> {
    monitor::ensure_settled(profile)?;
    snapshot(profile, data, None)
}

// An online snapshot reads committed SQLite state. The live writer owns any
// in-flight journal. Only offline callers require that replay has completed.
fn snapshot(
    profile: &Path,
    data: &Path,
    automatic: Option<chrono::DateTime<chrono::Local>>,
) -> Result<PathBuf> {
    let created = automatic.unwrap_or_else(chrono::Local::now);
    let name = created.naive_utc().format(retention::DIRECTORY).to_string();
    let target = paths::at(profile, &["Backups", &name])?;
    let stage = staging(&target)?;
    let main = stage.join(MAIN);
    let terms = words::file(&data.to_path_buf())?;
    copy(&data.join(MAIN), &main, verify)?;
    let hash = if terms.try_exists()? {
        let dest = words::file(&stage)?;
        copy(&terms, &dest, verify_words)?;
        Some(digest(&dest)?)
    } else {
        None
    };
    let mut manifest = json!({"main":digest(&main)?,"words":hash,"created":created.to_rfc3339_opts(chrono::SecondsFormat::Micros, false)});
    if automatic.is_some() {
        manifest["automatic"] = json!(name);
    }
    let mut out = fs::File::create_new(stage.join("manifest.json"))?;
    serde_json::to_writer(&mut out, &manifest)?;
    out.sync_all()?;
    drop(out);
    stage.install(&target)?;
    Ok(target)
}
fn rebuild(data: &Path) -> Result<()> {
    let mut db = db::open(&data.join(MAIN), true, false)?;
    db::check(&db, 4)?;
    let c = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    c.execute_batch("DELETE FROM action_totals;INSERT INTO action_totals SELECT action_id,sum(left_count),sum(right_count) FROM space_action_counts GROUP BY action_id;")?;
    let days = {
        let mut stmt =
            c.prepare("SELECT source,day,revision FROM activity_days ORDER BY source,day")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (src, d, ver) in days {
        let raw = c.query_row(
            "SELECT body FROM activity_days WHERE source=? AND day=?",
            params![src, d],
            |r| r.get::<_, String>(0),
        )?;
        let row = if src == "keystats" {
            facts::day(&c, &d, &raw)?
        } else {
            serde_json::from_str(&raw)?
        };
        facts::project(&c, &src, row, ver, None)?;
    }
    verify(&c)?;
    c.commit()?;
    Ok(())
}
// Offline only. The caller pins the exact set of originals; no startup or HTTP deletion.
fn remove_images(data: &Path, expected: &str) -> Result<()> {
    let mut db = db::open(&data.join(MAIN), true, false)?;
    db.execute_batch("PRAGMA secure_delete=ON;")?;
    let c = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    verify(&c)?;
    let ids: Vec<String> = c
        .prepare(
            "SELECT sha256 FROM writing_evidence WHERE byte_count>0 AND mime='image/png'
      AND substr(content,1,8)=X'89504E470D0A1A0A' ORDER BY sha256",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    ensure!(
        !ids.is_empty() && format!("{:x}", Sha256::digest(ids.concat().as_bytes())) == expected,
        "写作截图集合已变化"
    );
    let mut removed: Vec<String> = serde_json::from_str(
        &c.query_row(
            "SELECT value FROM app_state WHERE key='writing_images_removed'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_else(|| "[]".into()),
    )?;
    for id in ids {
        ensure!(c.execute("UPDATE writing_evidence SET content=X'',byte_count=0 WHERE sha256=? AND byte_count>0",[&id])?==1,"写作图片已变化");
        removed.push(id);
    }
    c.execute(
        "INSERT OR REPLACE INTO app_state VALUES('writing_images_removed',?)",
        [serde_json::to_string(&removed)?],
    )?;
    verify(&c)?;
    c.commit()?;
    Ok(())
}
pub fn execute(profile: &Path, data: &Path, args: &[String]) -> Result<bool> {
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    match args.as_slice() {
        [] | ["--parent", _] => return Ok(false),
        ["--import-v3", src] | ["--restore", src] if !space_storage::daily_mode() => {
            import(&paths::isolated(src)?, data, args[0] == "--restore")?
        }
        ["--consolidate-settings"] => {
            monitor::ensure_settled(profile)?;
            let pending = paths::at(profile, &["Data", "SpaceInput", "Pending"])?;
            ensure!(
                !pending.try_exists()? || fs::read_dir(pending)?.next().is_none(),
                "仍有待交批次，未转换"
            );
            let lock = paths::at(profile, &["Config", "SpaceNotes", "SpaceNotes.lock"])?;
            use std::os::windows::fs::OpenOptionsExt;
            let _notes = if lock.try_exists()? {
                Some(fs::OpenOptions::new().read(true).share_mode(1).open(lock)?)
            } else {
                None
            };
            let n = space_storage::bundle::consolidate(profile)?;
            println!("已逐项核对 {n} 项设置，原 Config 未改动");
        }
        ["--backup-personal"] => protection::backup(profile, false)?,
        ["--list-versions"] => protection::list(profile)?,
        ["--extract-version", scope, id] => {
            println!("{}", protection::extract(profile, scope, id)?.display())
        }
        ["--backup"] => println!("{}", backup(profile, data)?.display()),
        ["--remove-writing-images", expected] => remove_images(data, expected)?,
        ["--import-monitor"] => monitor::import(profile, data)?,
        ["--rebuild"] if !space_storage::daily_mode() => rebuild(data)?,
        ["--verify"] => {
            verify(&db::open(&data.join(MAIN), false, false)?)?;
            let file = words::file(data)?;
            if file.try_exists()? {
                verify_words(&db::open(&file, false, false)?)?;
            }
        }
        _ => bail!("命令行参数无效"),
    }
    Ok(true)
}
pub async fn scheduled(store: db::Store, profile: PathBuf) -> Result<()> {
    if space_storage::daily_mode() {
        let _ = receipts::maintain(&store, &profile).await;
    }
    if !space_storage::protection::Policy::load(&profile)?.stats {
        return Ok(());
    }
    scheduled_at(store, profile, chrono::Local::now()).await
}

async fn scheduled_at(
    store: db::Store,
    profile: PathBuf,
    now: chrono::DateTime<chrono::Local>,
) -> Result<()> {
    let data = store.path.parent().unwrap().to_owned();
    let path = words::file(&data)?;
    let mtime = if path.try_exists()? {
        fs::metadata(path)?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    } else {
        0
    };
    let today = now.date_naive();
    let first = today - chrono::Duration::days(STATS_DAYS - 1);
    let (mark, previous, prune) = store.read(move |c| {
        let revisions = c.query_row(
            "SELECT group_concat(revision,',') FROM (SELECT revision FROM source_revisions ORDER BY source)",
            [], |r| r.get::<_,String>(0),
        )?;
        let state = |key: &str| -> Result<String> {
            Ok(c.query_row("SELECT value FROM app_state WHERE key=?", [key], |r| r.get(0))
                .optional()?.unwrap_or_default())
        };
        let sound = state("sound_update")?;
        let k = format!("{revisions}:{mtime}:{}:{}:{sound}", devices::backup_marker(c)?, monitor::revision(c)?);
        let last = chrono::DateTime::parse_from_rfc3339(&state("backup_at")?).ok();
        let day = today.to_string();
        let unchanged = state("backup_v4")? == k;
        // Renew even unchanged data before the last automatic snapshot expires.
        let previous = last.filter(|t| {
            let date = t.date_naive();
            date == today || (unchanged && (first..today).contains(&date))
        });
        let prune = state("backup_pruned_on")? != day;
        Ok((k, previous, prune))
    }).await?;
    let expire = |latest| {
        let root = profile.clone();
        async move {
            tokio::task::spawn_blocking(move || retention::expire(&root, first, latest)).await?
        }
    };
    // Only the daily rotation needs to inspect the files on an unchanged day.
    let renew = match previous {
        None => true,
        Some(last) if prune => !expire(last).await?,
        Some(_) => return Ok(()),
    };
    if renew {
        let root = profile.clone();
        let stamp = now.to_rfc3339_opts(chrono::SecondsFormat::Micros, false);
        tokio::task::spawn_blocking(move || snapshot(&root, &data, Some(now))).await??;
        store
            .write(move |c| {
                c.execute(
                    "INSERT OR REPLACE INTO app_state VALUES('backup_at',?1),('backup_v4',?2)",
                    [stamp, mark],
                )?;
                Ok(())
            })
            .await?;
        if prune {
            ensure!(
                expire(now.fixed_offset()).await?,
                "未能核实新快照，保留旧备份"
            );
        }
    }
    if prune {
        store
            .write(move |c| {
                c.execute(
                    "INSERT OR REPLACE INTO app_state VALUES('backup_pruned_on',?)",
                    [today.to_string()],
                )?;
                Ok(())
            })
            .await?;
    }
    Ok(())
}
