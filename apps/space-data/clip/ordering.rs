//! The page, selection and drag source all use the same order. Only an
//! explicit drop creates manual positions for that view, independently
//! of the other groups that may share these items.
use super::*;
use std::collections::HashSet;

pub(super) fn present(db: &Connection) -> Result<bool> {
    let n: u8 = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='table'
            AND name IN ('favorite_label_order','favorite_order')",
        [],
        |r| r.get(0),
    )?;
    ensure!(n == 0 || n == 2, "文匣排序信息不完整");
    Ok(n == 2)
}

fn scope(shelf: &Shelf) -> Result<i64> {
    match *shelf {
        Shelf::Label(id) if id > 0 => Ok(id.into()),
        Shelf::Favorites => Ok(0),
        Shelf::Important => Ok(-1),
        Shelf::Untagged => Ok(-2),
        _ => anyhow::bail!("该列表不能调整文匣顺序"),
    }
}

// Unplaced additions precede the manually ordered rows. Until this
// particular view is reordered, keep the established starred-first order.
// The IDs interpolated into SQL are validated numeric shelf keys.
pub(super) fn order(shelf: &Shelf) -> Result<String> {
    let k = scope(shelf)?;
    Ok(format!(
        "coalesce((SELECT position FROM favorite_order WHERE shelf={k} AND item=items.id),0),
        CASE WHEN NOT EXISTS(SELECT 1 FROM favorite_order WHERE shelf={k}) THEN
            (SELECT important FROM favorite_meta WHERE item=items.id) END DESC,
        (SELECT position FROM favorite_meta WHERE item=items.id) DESC,items.id DESC"
    ))
}

pub(crate) fn preview_order(db: &Connection) -> Result<String> {
    if present(db)? {
        order(&Shelf::Favorites)
    } else {
        Ok("m.important DESC,m.position DESC,items.id DESC".into())
    }
}

pub(super) struct Arrangement {
    pub ids: Vec<i64>,
    pub first: i64,
    pub at: usize,
}

/// Resolve selection by identity and take its relative order from the
/// transaction, regardless of click order or the reverse-paste option.
pub(super) fn arrange(rows: &[i64], ids: &[i64], target: i64, after: bool) -> Result<Arrangement> {
    ensure!(target > 0 && !ids.is_empty());
    let selected: HashSet<_> = ids.iter().copied().collect();
    ensure!(selected.len() == ids.len() && !selected.contains(&target));
    let mut moved = Vec::with_capacity(ids.len());
    let mut rest = Vec::with_capacity(rows.len());
    for &id in rows {
        if selected.contains(&id) {
            moved.push(id);
        } else {
            rest.push(id);
        }
    }
    ensure!(moved.len() == ids.len(), "所选记录已变化");
    let at = rest
        .iter()
        .position(|&id| id == target)
        .context("目标已变化")?
        + usize::from(after);
    let first = moved[0];
    rest.splice(at..at, moved);
    Ok(Arrangement {
        ids: rest,
        first,
        at,
    })
}

pub(super) fn labels(db: &Connection, id: u32, target: u32, after: bool) -> Result<()> {
    let rows: Vec<_> = collection::labels(db)?
        .iter()
        .map(|l| i64::from(l.0))
        .collect();
    let sorted = arrange(&rows, &[id.into()], target.into(), after)?;
    if rows != sorted.ids {
        let mut write = db.prepare_cached(
            "INSERT INTO favorite_label_order(label,position) VALUES(?,?)
               ON CONFLICT(label) DO UPDATE SET position=excluded.position
               WHERE position<>excluded.position",
        )?;
        for (i, key) in sorted.ids.iter().enumerate() {
            write.execute(params![key, i + 1])?;
        }
    }
    Ok(())
}

pub(super) fn reorder(
    db: &rusqlite::Transaction<'_>,
    view: &Query,
    ids: &[i64],
    target: i64,
    after: bool,
) -> Result<Reply> {
    let key = scope(&view.shelf)?;
    let rows = Archive::ordered_ids(db, view)?;
    let sorted = arrange(&rows, ids, target, after)?;
    if sorted.ids != rows {
        let ordered = if view.kind.is_none() && view.source.is_none() && view.term.trim().is_empty()
        {
            sorted.ids
        } else {
            // Permute matching positions. A hidden card must keep its own
            // position, even on the very first drag in a filtered view.
            let all = Archive::ordered_ids(
                db,
                &Query {
                    shelf: view.shelf.clone(),
                    ..Default::default()
                },
            )?;
            let mut matching = rows.iter().zip(&sorted.ids).peekable();
            let full = all
                .into_iter()
                .map(|id| {
                    if matching.peek().is_some_and(|(old, _)| **old == id) {
                        *matching.next().unwrap().1
                    } else {
                        id
                    }
                })
                .collect();
            ensure!(matching.next().is_none(), "文匣列表已变化");
            full
        };
        let mut write = db.prepare_cached(
            "INSERT INTO favorite_order(shelf,item,position) VALUES(?,?,?)
               ON CONFLICT(shelf,item) DO UPDATE SET position=excluded.position
               WHERE position<>excluded.position",
        )?;
        for (i, id) in ordered.into_iter().enumerate() {
            write.execute(params![key, id, i + 1])?;
        }
    }
    Ok(Reply::Reordered {
        first: sorted.first,
        position: sorted.at,
    })
}

#[cfg(test)]
mod tests;
