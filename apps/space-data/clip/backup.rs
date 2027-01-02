//! Reconstruct only the requested shelf. Rebuilding the index avoids copying
//! unrelated content in FTS shadow tables, free pages, journals or old rows.
use super::{attachments, ordering};
use crate::{db, paths};
use anyhow::{ensure, Result};
use rusqlite::{params_from_iter, Connection};
use space_storage::protection::Scope;
use std::{
    fs,
    path::{Path, PathBuf},
};

const LABEL_ORDER: &str = "SELECT label,position FROM favorite_label_order ORDER BY label";
const ITEM_ORDER: &str = "SELECT shelf,item,position FROM favorite_order ORDER BY shelf,item";
pub const NAME: &str = "SpaceData.Clipboard.db";
pub fn source(profile: &Path) -> Result<PathBuf> {
    let dir = paths::at(profile, &["Data", "SpaceData"])?;
    let file = paths::database(&dir, NAME)?;
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let p = dir.join(format!("{NAME}{suffix}"));
        if p.try_exists()? {
            space_platform::check_file(&p)?;
        }
    }
    Ok(file)
}

// All queries, column names and destinations are constants. Stream one row
// at a time, in a single source read transaction, without attaching a live DB.
fn copy(input: &Connection, output: &Connection, select: &str, target: &str) -> Result<usize> {
    let mut q = input.prepare(select)?;
    let n = q.column_count();
    let slots = vec!["?"; n].join(",");
    let mut insert = output.prepare(&format!("INSERT INTO {target} VALUES({slots})"))?;
    let mut rows = q.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        let values = (0..n)
            .map(|i| row.get_ref(i))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        count += insert.execute(params_from_iter(
            values
                .into_iter()
                .map(rusqlite::types::ToSqlOutput::Borrowed),
        ))?;
    }
    Ok(count)
}

// Captures and their formats are immutable and keyed by the capture digest.
// Hand-written phrases keep their ID when edited, so include their body too.
// Use only the selected shelf. An unrelated copy should never rewrite a
// large favorite image or make normal history part of the backup.
fn change_stamp(
    input: &Connection,
    scope: Scope,
    filter: &str,
    state: &str,
    style: Option<&[u8]>,
) -> Result<Vec<u8>> {
    use rusqlite::types::ValueRef;
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"clip-snapshot-v1");
    if let Some(style) = style {
        hash.update(Sha256::digest(style));
    }
    let mut feed = |sql: &str| -> Result<()> {
        hash.update(sql.as_bytes());
        let mut q = input.prepare(sql)?;
        let n = q.column_count();
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            for i in 0..n {
                match row.get_ref(i)? {
                    ValueRef::Integer(k) => hash.update(k.to_le_bytes()),
                    ValueRef::Text(b) | ValueRef::Blob(b) => {
                        hash.update((b.len() as u64).to_le_bytes());
                        hash.update(b);
                    }
                    _ => anyhow::bail!("剪藏元数据无效"),
                }
            }
        }
        Ok(())
    };
    feed(&format!(
        "SELECT id,digest,stamp,source,kind,title,link,width,height,bytes,length(thumb),{state}
        FROM items WHERE {filter} ORDER BY id"
    ))?;
    if attachments::present(input)? {
        feed(&format!("SELECT item,details FROM attachments WHERE item IN (SELECT id FROM items WHERE {filter}) ORDER BY item"))?;
    }
    match scope {
        Scope::History => {
            feed("SELECT id,name FROM tags ORDER BY id")?;
            feed("SELECT item,tag FROM members ORDER BY item,tag")?;
            feed("SELECT position,item FROM slots ORDER BY position")?;
            // Manual phrases can be shared with a fixed position. Their stable
            // identifiers do not tell us when an equal-size edit was saved.
            feed(&format!("SELECT rowid,body FROM finder WHERE rowid IN
                (SELECT id FROM items WHERE ({filter}) AND id IN (SELECT item FROM favorite_meta WHERE manual=1))
                ORDER BY rowid"))?;
        }
        Scope::Wenxia => {
            feed("SELECT id,position,name FROM favorite_labels ORDER BY id")?;
            feed("SELECT item,manual,important,position FROM favorite_meta ORDER BY item")?;
            feed("SELECT item,label FROM favorite_links ORDER BY item,label")?;
            if ordering::present(input)? && input.prepare(
                "SELECT 1 FROM favorite_order UNION ALL SELECT 1 FROM favorite_label_order LIMIT 1"
            )?.exists([])? {
                feed(LABEL_ORDER)?;
                feed(ITEM_ORDER)?;
            }
            feed("SELECT rowid,body FROM finder WHERE rowid IN (SELECT item FROM favorite_meta WHERE manual=1) ORDER BY rowid")?;
        }
        _ => unreachable!(),
    }
    Ok(hash.finalize().to_vec())
}
pub fn project(
    src: &Path,
    dest: &Path,
    scope: Scope,
    style: Option<&[u8]>,
    previous: Option<&[u8]>,
) -> Result<Option<Vec<u8>>> {
    let (filter, state) = match scope {
        Scope::Wenxia => ("starred=1", "0,0,0,0,1"),
        Scope::History => (
            "recent>0 OR id IN (SELECT item FROM members) OR id IN (SELECT item FROM slots)",
            "recent,copies,uses,last_use,0",
        ),
        _ => anyhow::bail!("无效剪藏范围"),
    };
    let mut from = db::open(src, false, false)?;
    let input = from.transaction()?;
    ensure!(
        matches!(
            input.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
            2 | 3
        ),
        "暂不支持此剪藏版本"
    );
    let stamp = change_stamp(&input, scope, filter, state, style)?;
    if previous == Some(&stamp) {
        return Ok(None);
    }
    drop(fs::File::create_new(dest)?);
    let mut into = db::open(dest, true, false)?;
    into.execute_batch("PRAGMA journal_mode=MEMORY;")?;
    let output = into.transaction()?;
    output.execute_batch(include_str!("../clip.sql"))?;
    output.execute_batch(include_str!("collection.sql"))?;
    output.execute_batch(include_str!("slots.sql"))?;
    output.execute_batch(include_str!("ordering.sql"))?;
    output.execute_batch(attachments::SCHEMA)?;
    let ids = format!("SELECT id FROM items WHERE {filter}");
    let count = copy(
        &input,
        &output,
        &format!(
            "SELECT id,digest,stamp,source,kind,title,link,width,height,bytes,thumb,{state}
         FROM items WHERE {filter} ORDER BY id"
        ),
        "items",
    )?;
    copy(
        &input,
        &output,
        &format!(
            "SELECT item,position,name,bytes FROM formats
         WHERE item IN ({ids}) ORDER BY item,position"
        ),
        "formats",
    )?;
    if attachments::present(&input)? {
        copy(
            &input,
            &output,
            &format!("SELECT item,details FROM attachments WHERE item IN ({ids}) ORDER BY item"),
            "attachments",
        )?;
    }
    ensure!(
        copy(
            &input,
            &output,
            &format!(
                "SELECT rowid,body FROM finder
         WHERE rowid IN ({ids}) ORDER BY rowid"
            ),
            "finder(rowid,body)"
        )? == count,
        "缺少剪藏正文"
    );
    match scope {
        Scope::Wenxia => {
            copy(
                &input,
                &output,
                "SELECT id,position,name FROM favorite_labels ORDER BY id",
                "favorite_labels",
            )?;
            ensure!(
                copy(
                    &input,
                    &output,
                    "SELECT item,manual,important,position FROM favorite_meta ORDER BY item",
                    "favorite_meta"
                )? == count,
                "文匣条目不完整"
            );
            copy(
                &input,
                &output,
                "SELECT item,label FROM favorite_links ORDER BY item,label",
                "favorite_links",
            )?;
            if ordering::present(&input)? {
                copy(&input, &output, LABEL_ORDER, "favorite_label_order")?;
                copy(&input, &output, ITEM_ORDER, "favorite_order")?;
            }
        }
        Scope::History => {
            copy(
                &input,
                &output,
                "SELECT position,item FROM slots ORDER BY position",
                "slots",
            )?;
            copy(
                &input,
                &output,
                "SELECT id,name FROM tags ORDER BY id",
                "tags",
            )?;
            copy(
                &input,
                &output,
                "SELECT item,tag FROM members ORDER BY item,tag",
                "members",
            )?;
        }
        _ => unreachable!(),
    }
    input.commit()?;
    // An isolated recovery must never re-import a machine's old Snippets.json.
    output.execute("INSERT INTO collection_origin VALUES('SpaceNotes',0,0)", [])?;
    output.commit()?;
    verify(&into, scope)?;
    Ok(Some(stamp))
}
pub fn verify(db: &Connection, scope: Scope) -> Result<()> {
    if attachments::present(db)? {
        let mut q = db.prepare(
            "SELECT a.details,i.kind,(SELECT count(*) FROM formats WHERE item=i.id)
            FROM attachments a JOIN items i ON i.id=a.item",
        )?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let meta: space_core::clip::Attachment =
                serde_json::from_str(&row.get::<_, String>(0)?)?;
            let kind = row.get::<_, u8>(1)?;
            match meta {
                space_core::clip::Attachment::Image(info) => {
                    ensure!(kind == 3 && info.position < row.get::<_, usize>(2)?)
                }
                space_core::clip::Attachment::Files(_) => ensure!(kind == 0),
            }
        }
    }
    if ordering::present(db)? {
        ensure!(!db.prepare("SELECT 1 FROM favorite_order o WHERE
            (shelf>0 AND NOT EXISTS (SELECT 1 FROM favorite_links f WHERE f.item=o.item AND f.label=o.shelf))
            OR (shelf=-1 AND NOT EXISTS (SELECT 1 FROM favorite_meta m WHERE m.item=o.item AND m.important=1))
            OR (shelf=-2 AND EXISTS (SELECT 1 FROM favorite_links f WHERE f.item=o.item))")?.exists([])?,
            "文匣顺序与分组不一致");
    }
    let forbidden=match scope {
        Scope::Wenxia=>"SELECT 1 FROM items WHERE recent<>0 OR starred<>1
            UNION ALL SELECT 1 FROM slots UNION ALL SELECT 1 FROM tags",
        Scope::History=>"SELECT 1 FROM items WHERE starred<>0 OR (recent=0 AND id NOT IN (SELECT item FROM members)
            AND id NOT IN (SELECT item FROM slots))
            UNION ALL SELECT 1 FROM favorite_labels UNION ALL SELECT 1 FROM favorite_meta",
        _=>anyhow::bail!("无效剪藏范围"),
    };
    ensure!(
        matches!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
            2 | 3
        ) && db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok"
            && !db.prepare("PRAGMA foreign_key_check")?.exists([])?
            && !db.prepare(forbidden)?.exists([])?
            && !db
                .prepare(
                    "SELECT 1 FROM items WHERE
            bytes<>coalesce((SELECT sum(length(bytes)) FROM formats WHERE item=items.id),-1)
            OR id NOT IN (SELECT rowid FROM finder)
            OR starred<>(id IN (SELECT item FROM favorite_meta))"
                )?
                .exists([])?,
        "剪藏副本校验失败"
    );
    Ok(())
}
