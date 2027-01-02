//! Merge favorites without changing history ranks, slots or capture payloads.
use super::*;
use crate::db;
use std::collections::{HashMap, HashSet};

pub(crate) fn merge(profile: &Path, stage: &Path, ids: &[i64]) -> Result<()> {
    ensure!(!ids.is_empty(), "请选择要恢复的文匣条目");
    let src = db::open(&backup::source(stage)?, false, false)?;
    let file = backup::source(profile)?;
    // Only explicit offline recovery can rebuild a missing archive. Never
    // attach an orphaned journal or publish an empty DB after a failed merge.
    if !file.try_exists()? {
        for suffix in ["-wal", "-shm", "-journal"] {
            ensure!(
                !file
                    .with_file_name(format!("{}{suffix}", backup::NAME))
                    .try_exists()?,
                "剪藏库缺失但仍有数据库旁文件，请先核对原库"
            );
        }
        let temp = db::Staging::near(&file)?;
        let new = temp.join(backup::NAME);
        merge_into(&src, db::open(&new, true, true)?, ids, None)?;
        db::install_new(&new, &file)?;
    } else {
        merge_into(&src, db::open(&file, true, false)?, ids, Some(profile))?;
    }
    db::open(&file, false, false)
        .and_then(|db| collection::publish_index(profile, &db))
        .context("文匣已合并，但分组索引未更新，请打开剪藏刷新")
}

fn merge_into(
    src: &Connection,
    mut current: Connection,
    ids: &[i64],
    existing: Option<&Path>,
) -> Result<()> {
    let tx = current.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version = Archive::schema_version(&tx)?;
    ensure!(
        existing.is_none() || version > 0,
        "现有剪藏库没有有效版本，保留原库"
    );
    Archive::upgrade(&tx, version)?;
    if let Some(profile) = existing {
        if version == 1 {
            // Give the existing library its original IDs and positions before
            // adding restored labels, just as the first normal open would.
            let legacy = collection::legacy_library(profile)?;
            Archive::import_phrases(&tx, legacy.as_deref())
                .context("旧文匣导入失败，未修改剪藏库")?;
        }
    } else {
        // Do not resurrect unselected legacy phrases on the next open.
        Archive::import_phrases(&tx, None)?;
    }
    let mut placement = Placement::before_merge(src, &tx)?;
    let has_attachments = attachments::present(src)?;
    for &old in ids.iter().rev() {
        let (digest,body,manual,important)=src.query_row(
            "SELECT i.digest,f.body,m.manual,m.important FROM items i JOIN favorite_meta m ON m.item=i.id JOIN finder f ON f.rowid=i.id WHERE i.id=?",
            [old],|r| Ok((r.get::<_,Vec<u8>>(0)?,r.get::<_,String>(1)?,r.get::<_,bool>(2)?,r.get::<_,bool>(3)?)))?;
        let existing = if manual {
            tx.query_row("SELECT i.id FROM items i JOIN favorite_meta m ON m.item=i.id JOIN finder f ON f.rowid=i.id
                WHERE m.manual=1 AND f.body=? ORDER BY i.digest=? DESC,i.id LIMIT 1",params![body,digest],|r|r.get::<_,i64>(0)).optional()?
        } else {
            tx.query_row("SELECT id FROM items WHERE digest=?", [&digest], |r| {
                r.get(0)
            })
            .optional()?
        };
        let id = if let Some(id) = existing {
            id
        } else {
            // Edited phrases keep their identity. Never overwrite a newer body.
            let mut q=src.prepare("SELECT stamp,source,kind,title,link,width,height,bytes,thumb FROM items WHERE id=?")?;
            let mut rows = q.query([old])?;
            let row = rows.next()?.context("文匣条目已失效")?;
            let values = (0..9)
                .map(|i| row.get::<_, rusqlite::types::Value>(i))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            tx.execute("INSERT INTO items(stamp,source,kind,title,link,width,height,bytes,thumb,digest,recent,copies)
                VALUES(?,?,?,?,?,?,?,?,?,CASE WHEN ? THEN randomblob(16) ELSE ? END,0,0)",
                rusqlite::params_from_iter(values.into_iter().chain([Value::Integer(manual.into()),Value::Blob(digest)])))?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO finder(rowid,body) VALUES(?,?)",
                params![id, body],
            )?;
            let mut formats = src.prepare(
                "SELECT position,name,bytes FROM formats WHERE item=? ORDER BY position",
            )?;
            let mut rows = formats.query([old])?;
            while let Some(row) = rows.next()? {
                tx.execute(
                    "INSERT INTO formats VALUES(?,?,?,?)",
                    params![
                        id,
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get_ref(2)?.as_blob()?
                    ],
                )?;
            }
            id
        };
        if has_attachments {
            attachments::restore(src, old, &tx, id, existing.is_some())?;
        }
        if let Some(p) = &mut placement {
            p.items.insert(old, id);
        }
        collection::star(&tx, id, true)?;
        tx.execute("UPDATE favorite_meta SET manual=max(manual,?), important=max(important,?) WHERE item=?",params![manual,important,id])?;
        let mut labels=src.prepare("SELECT l.id,l.name FROM favorite_links f JOIN favorite_labels l ON f.label=l.id WHERE f.item=? ORDER BY l.position")?;
        for label in
            labels.query_map([old], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?)))?
        {
            let (prior, name) = label?;
            let label = match tx
                .query_row(
                    "SELECT id FROM favorite_labels WHERE name=?",
                    [&name],
                    |r| r.get(0),
                )
                .optional()?
            {
                Some(id) => id,
                None => {
                    // Recover the ID used by launcher aliases and badges when
                    // available. A label created since backup keeps its ID.
                    let created = collection::label(&tx, 0, &name)?;
                    if tx.execute(
                        "UPDATE OR IGNORE favorite_labels SET id=? WHERE id=?",
                        params![prior, created],
                    )? == 1
                    {
                        prior.into()
                    } else {
                        created
                    }
                }
            };
            tx.execute(
                "INSERT OR IGNORE INTO favorite_links VALUES(?,?)",
                params![id, label],
            )?;
        }
    }
    collection::ensure_builtin_labels(&tx)?;
    if let Some(placement) = placement {
        placement.restore(src, &tx)?;
    }
    ensure!(
        !tx.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "文匣关联校验失败"
    );
    tx.commit()?;
    Ok(())
}

// Merge only the selected cards. Use the backup's order in empty views
// and keep the local order of any view that already contains content.
struct Placement {
    items: HashMap<i64, i64>,
    occupied: HashSet<i64>,
    keep_labels: bool,
}
impl Placement {
    fn before_merge(src: &Connection, db: &Connection) -> Result<Option<Self>> {
        if !ordering::present(src)? {
            return Ok(None);
        }
        let occupied = db
            .prepare(
                "SELECT DISTINCT label FROM favorite_links
             UNION ALL SELECT 0 WHERE EXISTS(SELECT 1 FROM favorite_meta)
             UNION ALL SELECT -1 WHERE EXISTS(SELECT 1 FROM favorite_meta WHERE important=1)
             UNION ALL SELECT -2 WHERE EXISTS(SELECT 1 FROM favorite_meta
                WHERE item NOT IN (SELECT item FROM favorite_links))",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        let keep_labels = db
            .prepare("SELECT 1 FROM favorite_label_order LIMIT 1")?
            .exists([])?
            || collection::labels(db)?
                .iter()
                .any(|l| space_core::snippets::builtin(&l.1).is_none());
        Ok(Some(Self {
            items: HashMap::new(),
            occupied,
            keep_labels,
        }))
    }

    fn restore(self, src: &Connection, db: &Connection) -> Result<()> {
        let local: HashMap<_, _> = collection::labels(db)?
            .into_iter()
            .map(|(id, name, _)| (name, i64::from(id)))
            .collect();
        let mut labels = HashMap::new();
        let mut groups = src.prepare(
            "SELECT l.id,l.name,o.position FROM favorite_labels l
                LEFT JOIN favorite_label_order o ON o.label=l.id",
        )?;
        let mut rows = groups.query([])?;
        while let Some(r) = rows.next()? {
            if let Some(&id) = local.get(&r.get::<_, String>(1)?) {
                labels.insert(r.get::<_, i64>(0)?, id);
                if !self.keep_labels {
                    if let Some(pos) = r.get::<_, Option<i64>>(2)? {
                        db.execute(
                            "INSERT INTO favorite_label_order VALUES(?,?)",
                            params![id, pos],
                        )?;
                    }
                }
            }
        }
        let mut write = db.prepare(
            "INSERT OR IGNORE INTO favorite_order(shelf,item,position)
            SELECT ?1,?2,?3 WHERE ?1<>-2 OR NOT EXISTS(SELECT 1 FROM favorite_links WHERE item=?2)",
        )?;
        let mut positions =
            src.prepare("SELECT shelf,item,position FROM favorite_order ORDER BY shelf,position")?;
        let mut rows = positions.query([])?;
        while let Some(r) = rows.next()? {
            let Some(&item) = self.items.get(&r.get::<_, i64>(1)?) else {
                continue;
            };
            let mut shelf: i64 = r.get(0)?;
            if shelf > 0 {
                shelf = *labels.get(&shelf).context("所选文匣分组已变化")?;
            }
            if !self.occupied.contains(&shelf) {
                write.execute(params![shelf, item, r.get::<_, i64>(2)?])?;
            }
        }
        Ok(())
    }
}
