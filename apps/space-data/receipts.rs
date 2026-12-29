//! Detailed hashes cover recent commits and every file that may still need
//! an acknowledgement. Retired IDs stay reserved as disjoint sequence ranges.
use super::*;
use std::collections::{BTreeMap, HashSet};

pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS input_retired(
    session TEXT NOT NULL, lo INTEGER NOT NULL CHECK(lo>0), hi INTEGER NOT NULL CHECK(hi>=lo),
    PRIMARY KEY(session,lo)) WITHOUT ROWID;";

pub fn retired(c: &Connection, session: &str, seq: i64) -> Result<bool> {
    Ok(c.query_row(
        "SELECT hi>=?2 FROM input_retired WHERE session=?1 AND lo<=?2
        ORDER BY lo DESC LIMIT 1",
        params![session, seq],
        |r| r.get(0),
    )
    .optional()?
    .unwrap_or(false))
}

fn waiting(profile: &Path) -> Result<HashSet<String>> {
    let folder = paths::at(profile, &["Data", "SpaceInput", "Pending"])?;
    let mut pending = HashSet::new();
    if folder.try_exists()? {
        for entry in fs::read_dir(folder)? {
            let file = entry?.file_name().to_string_lossy().to_ascii_lowercase();
            if file.ends_with(".json") || file.ends_with(".json.pending") {
                pending.insert(file.trim_end_matches(".pending").to_owned());
            }
        }
    }
    Ok(pending)
}

// Called in the same serialized writer queue as apply_batch. No unconfirmed
// sender can lose its receipt during the scan: staging precedes delivery.
pub fn compact(c: &Connection, profile: &Path, today: chrono::NaiveDate) -> Result<usize> {
    let stamp = today.to_string();
    if c.prepare("SELECT 1 FROM app_state WHERE key='receipt_sweep' AND value=?")?
        .exists([&stamp])?
    {
        return Ok(0);
    }
    let cutoff = today.pred_opt().context("日期无效")?.to_string();
    let pending = waiting(profile)?;
    let mut by_session = BTreeMap::<String, Vec<(i64, i64)>>::new();
    let mut selected = 0usize;
    {
        let mut q = c.prepare(
            "SELECT session,sequence FROM input_batches WHERE day<? ORDER BY session,sequence",
        )?;
        let mut rows = q.query([cutoff])?;
        while let Some(r) = rows.next()? {
            let sid: String = r.get(0)?;
            let n: i64 = r.get(1)?;
            if !pending.is_empty()
                && pending.contains(&format!("{}-{n:016}.json", sid.to_ascii_lowercase()))
            {
                continue;
            }
            let runs = by_session.entry(sid).or_default();
            if let Some(last) = runs
                .last_mut()
                .filter(|last| last.1.checked_add(1) == Some(n))
            {
                last.1 = n;
            } else {
                runs.push((n, n));
            }
            selected += 1;
        }
    }
    let mut erase =
        c.prepare("DELETE FROM input_batches WHERE session=?1 AND sequence BETWEEN ?2 AND ?3")?;
    let mut save = c.prepare("INSERT INTO input_retired VALUES(?1,?2,?3)")?;
    let mut previous = c.prepare("SELECT lo,hi FROM input_retired WHERE session=?")?;
    for (sid, mut runs) in by_session {
        for &(lo, hi) in &runs {
            ensure!(
                erase.execute(params![sid, lo, hi])? as i64 == hi - lo + 1,
                "回执范围不完整"
            );
        }
        for r in previous.query_map([&sid], |r| Ok((r.get(0)?, r.get(1)?)))? {
            runs.push(r?)
        }
        c.execute("DELETE FROM input_retired WHERE session=?", [&sid])?;
        runs.sort_unstable();
        let (mut low, mut high) = runs[0];
        for &(a, b) in &runs[1..] {
            ensure!(high < a, "回执区间重复");
            if high + 1 < a {
                save.execute(params![sid, low, high])?;
                low = a;
            }
            high = b;
        }
        save.execute(params![sid, low, high])?;
    }
    c.execute(
        "INSERT OR REPLACE INTO app_state VALUES('receipt_sweep',?)",
        [stamp],
    )?;
    Ok(selected)
}

pub async fn maintain(store: &db::Store, profile: &Path) -> Result<()> {
    let path = profile.to_owned();
    store
        .write(move |c| compact(c, &path, chrono::Local::now().date_naive()))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn sweep_protects_pending_gaps_and_retries() -> Result<()> {
        let root = crate::test_output::root().join(random_id()?);
        let dir = root.join("Data/SpaceInput/Pending");
        fs::create_dir_all(&dir)?;
        let sid = "1234567890abcdef1234567890abcdef";
        let pending = dir.join(format!("{sid}-0000000000000002.json.pending"));
        fs::write(&pending, b"incomplete")?;
        let store = db::Store::new(&root.join("Data/SpaceData"), true)?;
        let mut hours = [0; 24];
        hours[0] = 1;
        let bytes = move |seq: i64, day: &str| {
            serde_json::to_vec(&json!({"day":day,"session":sid,"sequence":seq,"hourKeys":hours,"keys":{"D":1},"physical":{"D":1},"apps":{"test":{"keys":{"D":1},"physical":{"D":1}}}})).unwrap()
        };
        let a = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let p = root.clone();
        store
            .write(move |c| {
                for n in [1, 2, 3, 5, 6] {
                    facts::apply_batch(c, &bytes(n, "2026-12-12"))?;
                }
                facts::apply_batch(c, &bytes(7, "2026-12-15"))?;
                facts::apply_batch(c, &bytes(8, "2026-12-16"))?;
                assert_eq!(compact(c, &p, a)?, 4);
                assert_eq!(compact(c, &p, a)?, 0);
                assert!(retired(c, sid, 1)? && retired(c, sid, 6)? && !retired(c, sid, 7)?);
                Ok(())
            })
            .await?;
        store.stop().await;
        let store = db::Store::new(&root.join("Data/SpaceData"), false)?;
        fs::remove_file(pending)?;
        store.write(move|c|{
            use facts::BatchOutcome::*;
            assert!(facts::apply_batch(c,&bytes(1,"2026-12-12")).is_err());
            assert!(facts::apply_batch(c,&bytes(1,"2026-12-16")).is_err());
            assert_eq!(facts::apply_batch(c,&bytes(2,"2026-12-12"))?,AlreadyApplied);
            assert_eq!(facts::apply_batch(c,&bytes(4,"2026-12-12"))?,Applied);
            assert_eq!(compact(c,&root,a.succ_opt().unwrap())?,3);
            assert_eq!(c.query_row("SELECT count(*) FROM input_retired",[],|r|r.get::<_,i64>(0))?,1);
            assert!(retired(c,sid,7)? && !retired(c,sid,8)?);
            assert_eq!(c.query_row("SELECT json_extract(body,'$.keyPresses') FROM activity_days WHERE day='2026-12-12'",[],|r|r.get::<_,i64>(0))?,6);
            Ok(())
        }).await?;
        store.stop().await;
        Ok(())
    }
}
