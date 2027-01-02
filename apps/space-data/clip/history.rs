//! Content identity is independent of the history position. An intentional
//! duplicate carries a 16-byte occurrence suffix after the 32-byte format
//! digest. Old digests and manual phrases (16 bytes) keep their identity.
use super::*;

pub(super) fn matching(db: &Connection, digest: &[u8; 32]) -> Result<Option<i64>> {
    // Use the existing UNIQUE index. Avoid scanning every body or format
    // when the user turns merging back on after keeping separate copies.
    let mut upper = [0xff; 48];
    upper[..32].copy_from_slice(digest);
    Ok(db
        .query_row(
            "SELECT id FROM items WHERE digest BETWEEN ?1 AND ?2
         AND length(digest) IN (32,48) ORDER BY recent DESC,id DESC LIMIT 1",
            params![digest, &upper[..]],
            |r| r.get(0),
        )
        .optional()?)
}

pub(super) fn is_echo(db: &Connection, digest: &[u8; 32], top: i64) -> Result<bool> {
    Ok(top > 0
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM items WHERE recent=? AND source<>'未知来源'
         AND substr(digest,1,32)=?)",
            params![top, digest],
            |r| r.get(0),
        )?)
}

pub(super) fn promote(db: &Connection, id: i64) -> Result<()> {
    // This is an explicit ordering action. It is neither a copy nor a use.
    ensure!(
        db.execute(
            "UPDATE items SET recent=(SELECT max(recent)+1 FROM items) WHERE id=? AND recent>0",
            [id]
        )? == 1,
        "历史条目已移除"
    );
    Ok(())
}

/// Keep the original set of positive history keys, including any gaps. Moving
/// visible cards in a filtered view must not disturb the hidden shortcuts.
/// The caller owns an IMMEDIATE transaction. Never replay a stale row index.
pub(super) fn reorder(
    db: &rusqlite::Transaction<'_>,
    view: &Query,
    ids: &[i64],
    target: i64,
    after: bool,
) -> Result<Reply> {
    use rusqlite::params_from_iter;
    ensure!(view.shelf == Shelf::History && !ids.is_empty() && target > 0);
    let (condition, mut args, _) = Archive::filter(view)?;
    let (low, high) = {
        let mut find = db.prepare_cached("SELECT recent FROM items WHERE id=? AND recent>0")?;
        let mut rank = |id| -> Result<i64> {
            Ok(find
                .query_row([id], |r| r.get(0))
                .context("历史条目已移除")?)
        };
        let anchor = rank(target)?;
        let (mut low, mut high) = (anchor, anchor);
        for &id in ids {
            let key = rank(id)?;
            low = low.min(key);
            high = high.max(key);
        }
        (low, high)
    };
    let rows = {
        let mut stmt = db.prepare(&format!(
            "SELECT id,recent FROM items WHERE {condition} AND recent BETWEEN ? AND ? ORDER BY recent DESC"
        ))?;
        let params = args.iter().cloned().chain([low.into(), high.into()]);
        let result = stmt.query_map(params_from_iter(params), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?;
        result.collect::<rusqlite::Result<Vec<_>>>()?
    };
    ensure!(rows.windows(2).all(|w| w[0].1 > w[1].1), "历史顺序已变化");
    let visible: Vec<_> = rows.iter().map(|r| r.0).collect();
    let sorted = ordering::arrange(&visible, ids, target, after)?;
    let first_key = rows[sorted.at].1;
    let mut write = db.prepare_cached("UPDATE items SET recent=? WHERE id=? AND recent>0")?;
    for (&id, &(old, key)) in sorted.ids.iter().zip(&rows) {
        if id != old {
            ensure!(write.execute(params![key, id])? == 1);
        }
    }
    // The dragged block can land across a page boundary even if the
    // pointer never left the target page. Follow it in the current filter.
    args.push(first_key.into());
    let position = db.query_row(
        &format!("SELECT count(*) FROM items WHERE {condition} AND recent>?"),
        params_from_iter(args),
        |r| r.get(0),
    )?;
    Ok(Reply::Reordered {
        first: sorted.first,
        position,
    })
}

pub(super) fn copied(db: &Connection, id: i64, policy: HistoryPolicy) -> Result<i64> {
    // Only an item already in history may be re-ordered. Never expose a
    // slot-only or collection-only entry through the number shortcuts.
    let Some(first) = db
        .query_row(
            "SELECT recent=(SELECT max(recent) FROM items) FROM items WHERE id=? AND recent>0",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .optional()?
    else {
        return Ok(0);
    };
    if policy.deduplicate {
        let moved = policy.promote_on_copy && !first;
        if moved {
            promote(db, id)?;
        }
        db.execute(
            "UPDATE items SET copies=copies+1,stamp=unixepoch('subsec')*1000 WHERE id=?",
            [id],
        )?;
        // As with a paste, reusing the current head or keeping the order
        // unchanged does not require reloading the entire list.
        return Ok(if moved { id } else { 0 });
    }
    // The captured formats are immutable, including already packed images.
    // Copy their stored representation directly, leaving memberships behind.
    ensure!(
        db.execute(
            "INSERT INTO items(digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent)
         SELECT CAST(substr(digest,1,32)||randomblob(16) AS BLOB),unixepoch('subsec')*1000,
         source,kind,title,link,width,height,bytes,thumb,(SELECT max(recent)+1 FROM items)
         FROM items WHERE id=? AND length(digest) IN (32,48)",
            [id]
        )? == 1
    );
    let new = db.last_insert_rowid();
    ensure!(
        db.execute(
            "INSERT INTO finder(rowid,body) SELECT ?,body FROM finder WHERE rowid=?",
            params![new, id]
        )? == 1
    );
    ensure!(
        db.execute(
            "INSERT INTO formats SELECT ?,position,name,bytes FROM formats WHERE item=?",
            params![new, id]
        )? > 0
    );
    super::attachments::duplicate(db, id, new)?;
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn populate(n: u8) -> Result<Archive> {
        let mut a = Archive::new(Connection::open_in_memory()?)?;
        for i in 1..=n {
            let id = a.save(
                Entry {
                    body: format!("line {i}"),
                    stamp: 250 + i64::from(i),
                    source: if i % 2 == 0 { "even" } else { "odd" }.into(),
                    ..Default::default()
                },
                &[i; 32],
                0,
                vec![("CF_UNICODETEXT".into(), vec![i, 0, 0, 0])],
            )?;
            assert_eq!(id, i64::from(i));
        }
        Ok(a)
    }
    fn move_rows(
        a: &mut Archive,
        view: Query,
        ids: &[i64],
        target: i64,
        after: bool,
    ) -> Result<(i64, usize)> {
        let edit = Edit::Reorder {
            view,
            ids: ids.to_vec(),
            target,
            after,
        };
        let command = decode::<Command>(&encode(&Command::Update(edit), &Vec::new())?)?.0;
        let (Reply::Reordered { first, position }, _) = a.apply(command, vec![])? else {
            unreachable!()
        };
        Ok((first, position))
    }
    fn order(a: &Archive) -> Result<Vec<i64>> {
        let (Reply::Selected(ids), _) = a.selection(Query::default(), None)? else {
            unreachable!()
        };
        Ok(ids)
    }
    #[test]
    fn reorder_is_stable_across_pages_with_holes_and_preserves_the_item() -> Result<()> {
        let mut a = populate(56)?;
        a.apply(Command::Update(Edit::Star(1, true)), vec![])?;
        a.apply(Command::Update(Edit::Slot(2, 1)), vec![])?;
        a.apply(Command::Update(Edit::Used(1)), vec![])?;
        a.apply(
            Command::Update(Edit::Remove(vec![32], Shelf::History)),
            vec![],
        )?;
        let before = a.read(Pick::Id(1))?;
        assert_eq!(
            move_rows(&mut a, Query::default(), &[1, 3], 56, false)?,
            (3, 0)
        );
        assert_eq!(&order(&a)?[..5], &[3, 1, 56, 55, 54]);
        assert_eq!(a.pick(Pick::Rank(1))?, Some(3));
        assert_eq!(a.pick(Pick::Rank(2))?, Some(1));
        assert_eq!(a.pick(Pick::Slot(2))?, Some(1));
        let after = a.read(Pick::Id(1))?;
        assert_eq!(encode(&before.0, &before.1)?, encode(&after.0, &after.1)?);
        assert_eq!(
            move_rows(&mut a, Query::default(), &[3, 1], 2, true)?,
            (3, 53)
        );
        assert_eq!(&order(&a)?[51..], &[4, 2, 3, 1]);
        let count = a.db.total_changes();
        assert_eq!(
            move_rows(&mut a, Query::default(), &[3, 1], 2, true)?,
            (3, 53)
        );
        assert_eq!(a.db.total_changes(), count);
        assert_eq!(
            a.db.query_row(
                "SELECT count(DISTINCT recent) FROM items WHERE recent>0",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            55
        );
        Ok(())
    }
    #[test]
    fn filtered_reorder_keeps_hidden_numbers_and_rejects_stale_or_unrelated_ids() -> Result<()> {
        let mut a = populate(8)?;
        let q = Query {
            term: "line".into(),
            source: Some("even".into()),
            ..Default::default()
        };
        assert_eq!(move_rows(&mut a, q.clone(), &[2], 6, false)?, (2, 1));
        assert_eq!(order(&a)?, [8, 7, 2, 5, 6, 3, 4, 1]);
        let before = order(&a)?;
        for (ids, to) in [
            (vec![], 2),
            (vec![2], 2),
            (vec![9], 6),
            (vec![2, 8], 9),
            (vec![2, 2], 4),
            (vec![8, 1], 2),
            (vec![8], 3),
        ] {
            assert!(move_rows(&mut a, q.clone(), &ids, to, true).is_err());
            assert_eq!(order(&a)?, before);
        }
        for shelf in [Shelf::Favorites, Shelf::Slots, Shelf::Label(3)] {
            assert!(move_rows(
                &mut a,
                Query {
                    shelf,
                    ..Default::default()
                },
                &[2],
                8,
                false
            )
            .is_err());
        }
        a.db.execute_batch("CREATE TEMP TRIGGER fail_reorder BEFORE UPDATE OF recent ON items WHEN NEW.id=6 BEGIN SELECT raise(ABORT,'test'); END;")?;
        assert!(move_rows(&mut a, Query::default(), &[8], 1, true).is_err());
        assert_eq!(order(&a)?, before);
        Ok(())
    }
    #[test]
    fn copies_and_pastes_have_independent_order_and_identity() -> Result<()> {
        let mut a = Archive::new(Connection::open_in_memory()?)?;
        let capture = |a: &mut Archive, key, policy| {
            a.capture(
                Entry {
                    body: "AAA".into(),
                    source: "example".into(),
                    ..Default::default()
                },
                &[key; 32],
                0,
                vec![("CF_UNICODETEXT".into(), vec![65, 0, 65, 0, 65, 0, 0, 0])],
                policy,
            )
        };
        let default = HistoryPolicy::default();
        let separate = HistoryPolicy {
            deduplicate: false,
            ..default
        };
        let stable = HistoryPolicy {
            promote_on_copy: false,
            ..default
        };
        let first = capture(&mut a, 0, default)?;
        assert_eq!(first, capture(&mut a, 0, default)?);
        let second = capture(&mut a, 1, default)?;
        assert_ne!(first, second);
        assert_eq!(first, capture(&mut a, 0, stable)?);
        assert_eq!(a.pick(Pick::Rank(1))?, Some(second));
        a.apply(Command::Update(Edit::Used(first)), vec![])?;
        assert_eq!(a.pick(Pick::Rank(1))?, Some(second));
        let (Reply::Saved(id), _) =
            a.apply(Command::Update(Edit::Copied(first, default)), vec![])?
        else {
            panic!()
        };
        assert_eq!(id, first);
        assert_eq!(a.pick(Pick::Rank(1))?, Some(first));
        a.apply(Command::Update(Edit::Star(first, true)), vec![])?;
        a.apply(Command::Update(Edit::Slot(1, first)), vec![])?;
        let dup = capture(&mut a, 0, separate)?;
        assert_ne!(dup, first);
        let (Reply::Saved(next), _) =
            a.apply(Command::Update(Edit::Copied(dup, separate)), vec![])?
        else {
            panic!()
        };
        assert_ne!(next, dup);
        assert_eq!(capture(&mut a, 0, default)?, next);
        assert_eq!(a.pick(Pick::Rank(2))?, Some(dup));
        assert_eq!(a.pick(Pick::Slot(1))?, Some(first));
        assert!(a.meta(first)?.star && !a.meta(next)?.star);
        assert_eq!(a.read(Pick::Id(next))?.1, a.read(Pick::Id(first))?.1);
        let original = a.meta(first)?;
        a.apply(Command::Update(Edit::Promote(first)), vec![])?;
        assert_eq!(a.pick(Pick::Rank(1))?, Some(first));
        let promoted = a.meta(first)?;
        assert_eq!(
            (original.uses, original.copies, original.stamp),
            (promoted.uses, promoted.copies, promoted.stamp)
        );
        a.apply(
            Command::Update(Edit::Remove(vec![first], Shelf::History)),
            vec![],
        )?;
        assert!(a
            .apply(Command::Update(Edit::Promote(first)), vec![])
            .is_err());
        assert_eq!(capture(&mut a, 0, default)?, next);
        Ok(())
    }
}
