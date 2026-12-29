use super::*;
fn run(src: &Connection, dst: &mut Connection) -> Result<()> {
    let (id, revision) =
        src.query_row("SELECT source_id,revision FROM wordcloud_state", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let tx = dst.transaction()?;
    incremental::sync(src, &tx, bridge::Receipt { id, revision })?;
    tx.commit()?;
    Ok(())
}
#[test]
fn revision_cursor_avoids_history_and_rolls_back_bad_days() -> Result<()> {
    let src = Connection::open_in_memory()?;
    let mut dst = Connection::open_in_memory()?;
    dst.execute_batch(SCHEMA)?;
    src.execute_batch(
        r#"CREATE TABLE daily_words(day TEXT,word TEXT,hits INTEGER,PRIMARY KEY(day,word));
    INSERT INTO daily_words VALUES('2026-12-01','历史',10),('2026-12-02','乙',1);
    CREATE TABLE wordcloud_state(id INTEGER,source_id TEXT,revision INTEGER);
    INSERT INTO wordcloud_state VALUES(1,lower(hex(randomblob(16))),0);
    CREATE TABLE day_revisions(day TEXT,revision INTEGER,stamp TEXT);"#,
    )?;
    run(&src, &mut dst)?;
    // Fail immediately if a change or full refresh touches an unrelated date.
    dst.execute_batch("CREATE TRIGGER guard BEFORE DELETE ON daily_words WHEN old.day='2026-12-01' BEGIN SELECT RAISE(ABORT,'touched unrelated date'); END;")?;
    dst.execute_batch("UPDATE app_state SET value=json_set(value,'$.imported',json_array('旧字段')) WHERE key='wind_words_meta';")?;
    run(&src, &mut dst)?;
    let meta = metadata(&dst)?;
    assert_eq!(meta, public_meta(&meta));
    let n = dst.total_changes();
    run(&src, &mut dst)?;
    assert_eq!(n, dst.total_changes());
    src.execute_batch(
        "INSERT INTO day_revisions VALUES('2026-12-02',1,lower(hex(randomblob(16))));
       UPDATE wordcloud_state SET revision=1;
       UPDATE daily_words SET hits=3 WHERE word='乙';",
    )?;
    run(&src, &mut dst)?;
    let read = |c: &Connection| {
        c.query_row("SELECT hits FROM daily_words WHERE word='乙'", [], |r| {
            r.get::<_, i64>(0)
        })
    };
    assert_eq!(read(&dst)?, 3);
    // Same source, same revision, other branch of a restored backup.
    src.execute_batch("UPDATE day_revisions SET stamp=lower(hex(randomblob(16)));UPDATE daily_words SET hits=-1 WHERE word='乙'")?;
    assert!(run(&src, &mut dst).is_err());
    assert_eq!(read(&dst)?, 3);
    src.execute_batch("UPDATE daily_words SET hits=4 WHERE word='乙'")?;
    run(&src, &mut dst)?;
    assert_eq!(read(&dst)?, 4);
    src.execute_batch("DELETE FROM daily_words WHERE word='乙'; UPDATE day_revisions SET stamp=lower(hex(randomblob(16)))")?;
    run(&src, &mut dst)?;
    assert!(read(&dst).optional()?.is_none());
    dst.execute_batch("DROP TRIGGER guard")?;
    src.execute_batch("DELETE FROM day_revisions; UPDATE wordcloud_state SET revision=0;UPDATE daily_words SET hits=12;")?;
    run(&src, &mut dst)?;
    assert_eq!(
        dst.query_row("SELECT sum(hits) FROM daily_words", [], |r| r
            .get::<_, i64>(0))?,
        12
    );
    Ok(())
}

#[test]
fn orphan_sidecars_keep_commits_without_touching_source() -> Result<()> {
    let root = crate::test_output::root().join(random_id()?);
    fs::create_dir_all(&root)?;
    let original = root.join("writer.db");
    let file = root.join("source.db");
    let wal = root.join("source.db-wal");
    let shm = root.join("source.db-shm");
    let c = Connection::open(&original)?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL; CREATE TABLE example(n); INSERT INTO example VALUES(1);
    PRAGMA wal_checkpoint(TRUNCATE); INSERT INTO example VALUES(2);",
    )?;
    fs::copy(&original, &file)?;
    fs::copy(root.join("writer.db-wal"), &wal)?;
    drop(c);
    let before = (fs::read(&file)?, fs::read(&wal)?);
    let check_sum = |n| {
        with_input(&file, |c| {
            assert_eq!(
                c.query_row("SELECT sum(n) FROM example", [], |r| r.get::<_, i64>(0))?,
                n
            );
            Ok(())
        })
    };
    check_sum(3)?;
    assert!(!shm.try_exists()?);
    assert_eq!(before, (fs::read(&file)?, fs::read(&wal)?));
    fs::remove_file(&wal)?;
    fs::write(&shm, b"index")?;
    check_sum(1)?;
    assert_eq!(fs::read(&shm)?, b"index");
    assert!(!wal.try_exists()?);
    Ok(())
}
