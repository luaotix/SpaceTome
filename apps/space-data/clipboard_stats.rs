//! Activity belongs to the statistical store, independently of clipboard history.
//! Old v4 archives (including read-only transfer sources) may lack this table.
use super::*;
use space_core::clipboard_stats::Day;

pub fn exists(c: &Connection) -> Result<bool> {
    Ok(c.prepare_cached(
        "SELECT 1 FROM sqlite_schema WHERE type='table' AND name='clipboard_days'",
    )?
    .exists([])?)
}

pub fn apply(c: &Connection, increment: &Day) -> Result<()> {
    if !exists(c)? {
        c.execute_batch("CREATE TABLE clipboard_days(
            day TEXT PRIMARY KEY, body TEXT NOT NULL CHECK(json_valid(body) AND json_extract(body,'$.date') IS day)
        ) WITHOUT ROWID;")?;
    }
    let previous = c
        .query_row(
            "SELECT body FROM clipboard_days WHERE day=?",
            [&increment.date],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let old: Day = previous
        .map(|raw| serde_json::from_str(&raw))
        .transpose()?
        .unwrap_or_else(|| Day::empty(increment.date.clone()));
    let next = old.combine(increment, false)?;
    c.execute("INSERT INTO clipboard_days(day,body) VALUES(?,?) ON CONFLICT(day) DO UPDATE SET body=excluded.body",
        params![next.date, serde_json::to_string(&next)?])?;
    Ok(())
}

pub fn today(c: &Connection) -> Result<space_core::clip::Reply> {
    let date = crate::db::today();
    let mut totals = [0, 0];
    if let Some(day) = local(c, &date, &date)?.pop() {
        let d: Day = serde_json::from_value(day)?;
        d.validate()?;
        totals = [d.copy_hours.iter().sum(), d.paste_hours.iter().sum()];
    }
    Ok(space_core::clip::Reply::Today(date, totals))
}

pub fn local(c: &Connection, lo: &str, hi: &str) -> Result<Vec<Value>> {
    let mut days = Vec::new();
    if exists(c)? {
        let mut stmt = c.prepare_cached(
            "SELECT body FROM clipboard_days WHERE day BETWEEN ? AND ? ORDER BY day",
        )?;
        let mut rows = stmt.query([lo, hi])?;
        while let Some(r) = rows.next()? {
            days.push(serde_json::from_str(&r.get::<_, String>(0)?)?);
        }
    }
    Ok(days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use space_core::stats::Batch;

    #[test]
    fn receipts_do_not_create_keyboard_days_or_modify_history() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("activity-schema.sql"))?;
        db.execute_batch(include_str!("v4.sql"))?;
        let date = "2026-12-30".to_owned();
        let mut day = Day::empty(date.clone());
        day.copy_hours[4] = 1;
        day.apps.entry("demo".to_owned()).or_default().copies[0] = 1;
        day.characters = 5;
        let mut batch = Batch {
            session: "a".repeat(32),
            sequence: 1,
            day: date.clone(),
            clipboard: Some(Box::new(day)),
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&batch)?;
        assert!(local(&db, &date, &date)?.is_empty() && !exists(&db)?);
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS input_retired(session TEXT,lo INTEGER,hi INTEGER)",
        )?;
        let mut mixed = batch.clone();
        mixed.hour_clicks[1] = 1;
        mixed.clicks[0] = 1;
        assert!(facts::apply_batch(&db, &serde_json::to_vec(&mixed)?).is_err());
        assert!(!exists(&db)?);
        let tx = db.transaction()?;
        facts::apply_batch(&tx, &bytes)?;
        tx.rollback()?;
        assert!(!exists(&db)?);
        assert_eq!(
            facts::apply_batch(&db, &bytes)?,
            facts::BatchOutcome::Applied
        );
        assert_eq!(
            facts::apply_batch(&db, &bytes)?,
            facts::BatchOutcome::AlreadyApplied
        );
        batch.clipboard.as_mut().unwrap().characters += 1;
        assert!(facts::apply_batch(&db, &serde_json::to_vec(&batch)?).is_err());
        batch.sequence += 1;
        facts::apply_batch(&db, &serde_json::to_vec(&batch)?)?;
        let rows = local(&db, &date, &date)?;
        assert_eq!(rows[0]["characters"], 11);
        assert_eq!(rows[0]["copyHours"][4], 2);
        assert_eq!(
            db.query_row(
                "SELECT (SELECT count(*) FROM space_days)+(SELECT count(*) FROM activity_days)",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            0
        );
        Ok(())
    }
}
