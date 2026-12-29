//! Day stamps supplement the global revision so two branches restored from the
//! same backup cannot silently reuse a cursor. Store it only in the local copy.
use super::*;
use std::collections::BTreeMap;
fn token(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|x| x.is_ascii_hexdigit())
}
pub(super) fn sync(src: &Connection, dst: &Connection, receipt: bridge::Receipt) -> Result<()> {
    let prior = metadata(dst)?;
    let (id, revision): (String, i64) = src.query_row(
        "SELECT source_id,revision FROM wordcloud_state WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    ensure!(
        token(&id) && id == receipt.id && revision >= receipt.revision && receipt.revision >= 0,
        "词频来源已改变"
    );
    let prev: Value = dst
        .query_row(
            "SELECT value FROM app_state WHERE key='wordcloud_cursor'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    let mut days = BTreeMap::new();
    let mut q = src.prepare("SELECT day,revision,stamp FROM day_revisions")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let (day, rev, stamp) = (
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
        );
        ensure!(
            db::is_day(&day) && token(&stamp) && (1..=revision).contains(&rev),
            "词频日期版本无效"
        );
        ensure!(days.insert(day, (rev, stamp)).is_none(), "重复日期");
    }
    let cursor = json!({"source":id,"revision":revision,"days":days});
    let full = prev["source"] != id
        || prev["revision"].as_i64().is_none_or(|r| r > revision)
        || prev["days"]
            .as_object()
            .is_none_or(|d| d.keys().any(|day| !days.contains_key(day)))
        || (prev["revision"] != revision && prev["days"] == cursor["days"]);
    if full {
        // Initial import and restore preserve historical dates absent from the source.
        copy(src, dst)?;
    } else {
        if prev == cursor && prior == public_meta(&prior) {
            return Ok(());
        }
        let mut delete = dst.prepare("DELETE FROM daily_words WHERE day=?")?;
        let mut read = src.prepare("SELECT word,hits FROM daily_words WHERE day=?")?;
        let mut put = dst.prepare("INSERT INTO daily_words VALUES(?,?,?)")?;
        for day in days.keys() {
            if prev["days"][day] != cursor["days"][day] {
                delete.execute([day])?;
                let mut rows = read.query([day])?;
                while let Some(r) = rows.next()? {
                    let (word, hits) = (r.get::<_, String>(0)?, r.get::<_, i64>(1)?);
                    ensure!(
                        !word.is_empty() && (1..=9_007_199_254_740_991).contains(&hits),
                        "词频无效"
                    );
                    put.execute(params![day, word, hits])?;
                }
            }
        }
    }
    let meta = json!({"status":"ok","updated":db::stamp()});
    for (key, value) in [("wind_words_meta", meta), ("wordcloud_cursor", cursor)] {
        dst.execute(
            "INSERT INTO app_state VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value.to_string()],
        )?;
    }
    Ok(())
}
