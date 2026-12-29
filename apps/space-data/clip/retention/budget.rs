//! Connection-local totals follow the same transactions as the history.
//! The only persistent writer is the clipboard service. No schema migration.
use super::*;

pub(super) fn install(db: &mut Connection) -> Result<()> {
    let tx = db.transaction()?;
    tx.execute_batch(&format!(
        "CREATE TEMP VIEW billable AS
           SELECT id,kind=3 AS image,bytes+length(thumb) AS n FROM main.items WHERE {ORDINARY};
         CREATE TEMP TABLE usage_bytes(image INTEGER PRIMARY KEY, n INTEGER NOT NULL);
         INSERT INTO usage_bytes VALUES(0,0),(1,0);"
    ))?;
    // Only the first protection removes an item from the budget, and only
    // releasing its last reference adds it back. Membership inserts that
    // conflict with an existing key already have a protected item.
    for (table, changes) in [
        ("items", "kind,bytes,thumb,starred,recent"),
        ("members", "item"),
        ("slots", "item"),
        ("favorite_meta", "item"),
    ] {
        let update = format!("UPDATE OF {changes}");
        let events = if table == "items" {
            [
                ("BEFORE", "DELETE", "OLD.id", "-"),
                ("AFTER", "INSERT", "NEW.id", "+"),
                ("BEFORE", &*update, "OLD.id", "-"),
                ("AFTER", &*update, "NEW.id", "+"),
            ]
        } else {
            [
                ("BEFORE", "INSERT", "NEW.item", "-"),
                ("AFTER", "DELETE", "OLD.item", "+"),
                ("BEFORE", &*update, "NEW.item", "-"),
                ("AFTER", &*update, "OLD.item", "+"),
            ]
        };
        for (i, (when, event, key, sign)) in events.into_iter().enumerate() {
            tx.execute_batch(&format!(
                "CREATE TEMP TRIGGER count_{table}_{i} {when} {event} ON main.{table}
                 BEGIN
                   UPDATE usage_bytes SET n=n{sign}(SELECT n FROM billable WHERE id={key})
                    WHERE image=(SELECT image FROM billable WHERE id={key});
                 END;"
            ))?;
        }
    }
    reset(&tx)?;
    tx.commit()?;
    Ok(())
}

pub(super) fn reset(db: &Connection) -> Result<()> {
    db.execute_batch(
        "WITH sums AS MATERIALIZED (
           SELECT sum(n) FILTER (WHERE image) AS pictures,
                  sum(n) FILTER (WHERE NOT image) AS words FROM billable
         )
         UPDATE usage_bytes SET n=coalesce(
            (SELECT CASE WHEN image THEN pictures ELSE words END FROM sums),0);",
    )?;
    Ok(())
}

pub(super) fn totals(db: &Connection) -> Result<[u64; 2]> {
    Ok(db
        .prepare_cached(
            "SELECT (SELECT n FROM usage_bytes WHERE image=1),
                                 (SELECT n FROM usage_bytes WHERE image=0)",
        )?
        .query_row([], |r| Ok([r.get(0)?, r.get(1)?]))?)
}
