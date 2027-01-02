use super::*;
use crate::clip::{collection, Archive};
use rusqlite::params;
use space_core::clip::Entry;

fn add(a: &mut Archive, k: u8, n: usize) -> Result<i64> {
    a.save(
        Entry {
            body: format!("needle{k:03}"),
            stamp: 400 - i64::from(k),
            ..Default::default()
        },
        &[k; 32],
        0,
        vec![
            ("@thumb".into(), vec![9]),
            ("CF_UNICODETEXT".into(), vec![1, 0]),
            ("HTML Format".into(), vec![k; n - 3]),
        ],
    )
}
fn new() -> Result<Archive> {
    Archive::new(Connection::open_in_memory()?)
}
fn ids(db: &Connection) -> Result<Vec<i64>> {
    Ok(db
        .prepare("SELECT id FROM items ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
fn sweep(a: &mut Archive, high: u64, amount: u64) -> Result<usize> {
    drain(&mut a.db, Class::Text, high, amount, &mut None, || Ok(true))
}

#[test]
fn separate_copies_are_billable_individually_and_protected_by_identity() -> Result<()> {
    use space_core::clip::{Command, Edit, HistoryPolicy, Kind, Pick, Reply};
    let mut a = new()?;
    budget::install(&mut a.db)?;
    let separate = HistoryPolicy {
        deduplicate: false,
        ..Default::default()
    };
    let first = add(&mut a, 1, 32)?;
    let duplicate = |a: &mut Archive, id| -> Result<i64> {
        let (Reply::Saved(new), _) =
            a.apply(Command::Update(Edit::Copied(id, separate)), vec![])?
        else {
            panic!("missing occurrence")
        };
        Ok(new)
    };
    let second = duplicate(&mut a, first)?;
    let third = duplicate(&mut a, second)?;
    assert_eq!(budget::totals(&a.db)?, [0, 96]);
    a.apply(Command::Update(Edit::Star(first, true)), vec![])?;
    a.apply(Command::Update(Edit::Promote(second)), vec![])?;
    assert_eq!(budget::totals(&a.db)?, [0, 64]);
    assert_eq!(sweep(&mut a, 64, 32)?, 1);
    assert_eq!(ids(&a.db)?, [first, second]);
    assert!(a.pick(Pick::Id(third))?.is_none());
    assert_eq!(budget::totals(&a.db)?, [0, 32]);
    let raw = vec![("CF_DIB".into(), vec![32; 8192])];
    let photo = a.capture(
        Entry {
            kind: Kind::Image,
            ..Default::default()
        },
        &[8; 32],
        0,
        raw.clone(),
        separate,
    )?;
    let single = budget::totals(&a.db)?[0];
    assert!((1..8192).contains(&single));
    let copy = duplicate(&mut a, photo)?;
    assert_eq!(budget::totals(&a.db)?, [2 * single, 32]);
    assert_eq!(a.read(Pick::Id(copy))?.1, raw);
    a.apply(Command::Update(Edit::Slot(1, copy)), vec![])?;
    assert_eq!(budget::totals(&a.db)?, [single, 32]);
    assert!(!a.db.prepare("PRAGMA foreign_key_check")?.exists([])?);
    Ok(())
}

#[test]
fn dragged_order_changes_only_the_victim_not_usage_or_protection() -> Result<()> {
    use space_core::clip::{Command, Edit, Pick, Query, Reply};
    let mut a = new()?;
    budget::install(&mut a.db)?;
    for i in 1..=5 {
        add(&mut a, i, usize::from(i) * 8)?;
    }
    a.apply(Command::Update(Edit::Slot(1, 3)), vec![])?;
    a.apply(Command::Update(Edit::Star(4, true)), vec![])?;
    assert_eq!(budget::totals(&a.db)?, [0, 64]);
    // 5,4,3,2,1 becomes 2,1,5,4,3. Both cards below 5 are protected.
    let edit = Edit::Reorder {
        view: Query::default(),
        ids: vec![1, 2],
        target: 5,
        after: false,
    };
    let (reply, _) = a.apply(Command::Update(edit), vec![])?;
    assert!(matches!(
        reply,
        Reply::Reordered {
            first: 2,
            position: 0
        }
    ));
    assert_eq!(budget::totals(&a.db)?, [0, 64]);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 64);
    assert_eq!(sweep(&mut a, 64, 40)?, 1);
    assert_eq!(ids(&a.db)?, [1, 2, 3, 4]);
    assert_eq!(a.pick(Pick::Rank(1))?, Some(2));
    assert_eq!(a.pick(Pick::Slot(1))?, Some(3));
    assert_eq!(budget::totals(&a.db)?, [0, 24]);
    Ok(())
}

#[test]
fn inclusive_high_threshold_overshoot_and_recopied_order() -> Result<()> {
    let mut a = new()?;
    for k in 1..=9 {
        add(&mut a, k, 10)?;
    }
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 90);
    assert_eq!(sweep(&mut a, 100, 20)?, 0);
    add(&mut a, 10, 10)?;
    add(&mut a, 1, 10)?; // Re-copy: its id and stamp stay old; its actual rank is now first.
    assert_eq!(sweep(&mut a, 100, 20)?, 2);
    assert_eq!(ids(&a.db)?, [1, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 80);
    assert!(!a
        .db
        .prepare("SELECT 1 FROM finder WHERE finder MATCH 'needle002'")?
        .exists([])?);
    assert!(!a
        .db
        .prepare("SELECT 1 FROM formats WHERE item IN (2,3)")?
        .exists([])?);
    assert!(!a.db.prepare("PRAGMA foreign_key_check")?.exists([])?);
    add(&mut a, 11, 19)?;
    assert_eq!(sweep(&mut a, 100, 20)?, 0);
    add(&mut a, 12, 46)?;
    // Overshooting the high mark cannot silently increase this sweep.
    for remaining in [125, 105, 85] {
        assert_eq!(sweep(&mut a, 100, 20)?, 2);
        assert_eq!(ordinary_bytes(&a.db, Class::Text)?, remaining);
    }
    assert_eq!(ids(&a.db)?, [1, 10, 11, 12]);
    assert_eq!(sweep(&mut a, 100, 20)?, 0);
    Ok(())
}

#[test]
fn one_unit_short_keeps_the_next_two_unit_image_and_all_newer_items() -> Result<()> {
    let mut a = new()?;
    for (key, n) in [(1, 100), (2, 99), (3, 2), (4, 1), (5, 822)] {
        add(&mut a, key, n * 1024)?;
    }
    assert_eq!(sweep(&mut a, 1024 * 1024, 200 * 1024)?, 2);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 825 * 1024);
    assert_eq!(ids(&a.db)?, [3, 4, 5]);
    assert_eq!(sweep(&mut a, 1024 * 1024, 200 * 1024)?, 0);
    assert!(a
        .db
        .prepare("SELECT 1 FROM finder WHERE finder MATCH 'needle003'")?
        .exists([])?);
    // The oldest item alone can also exceed the remaining allowance.
    assert_eq!(sweep(&mut a, 800 * 1024, 1024)?, 0);
    assert_eq!(ids(&a.db)?, [3, 4, 5]);
    Ok(())
}

#[test]
fn small_text_batch_only_takes_an_oversized_item_alone_and_keeps_the_newest() -> Result<()> {
    let mut a = new()?;
    let limits = Cleanup {
        enabled: true,
        limit_mib: 2,
        amount_mib: 1,
    };
    let text = Allowance::for_budget(Class::Text, limits);
    assert!(text.single_large_text);
    assert!(!Allowance::for_budget(Class::Image, limits).single_large_text);
    assert!(!Allowance::for_budget(Class::Text, Policy::default().limits()[1]).single_large_text);
    let run = |a: &mut Archive| {
        drain_with(
            &mut a.db,
            Class::Text,
            2 * MIB,
            text,
            &mut None,
            || Ok(true),
            ordinary_bytes,
        )
    };
    let kept = add(&mut a, 1, 32)?;
    Archive::assign(&a.db, 255, kept)?;
    let small = add(&mut a, 2, 8192)?;
    let large = add(&mut a, 3, 3 * MIB as usize)?;
    let other = add(&mut a, 4, 8192)?;
    assert_eq!(run(&mut a)?, 1);
    assert_eq!(ids(&a.db)?, [kept, large, other]);
    assert!(a.pick(space_core::clip::Pick::Id(small))?.is_none());
    assert_eq!(run(&mut a)?, 1);
    assert_eq!(ids(&a.db)?, [kept, other]);
    let newest = add(&mut a, 5, 2 * MIB as usize)?;
    assert_eq!(run(&mut a)?, 1);
    assert_eq!(run(&mut a)?, 0);
    assert_eq!(ids(&a.db)?, [kept, newest]);
    let next = add(&mut a, 6, 72)?;
    assert_eq!(run(&mut a)?, 1);
    assert_eq!(ids(&a.db)?, [kept, next]);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 72);
    assert!(!a.db.prepare("PRAGMA foreign_key_check")?.exists([])?);
    Ok(())
}

#[test]
fn new_copies_between_slices_do_not_expand_the_allowance() -> Result<()> {
    let mut a = new()?;
    for k in 1..=200 {
        add(&mut a, k, 10)?;
    }
    let mut active = None;
    let mut once = true;
    assert_eq!(
        drain(&mut a.db, Class::Text, 2000, 1500, &mut active, || Ok(
            std::mem::take(&mut once)
        ))?,
        128
    );
    assert_eq!(active.unwrap().remaining, 220);
    add(&mut a, 201, 1000)?;
    assert_eq!(
        drain(&mut a.db, Class::Text, 2000, 1500, &mut active, || Ok(true))?,
        22
    );
    assert!(active.is_none());
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 1500);
    assert_eq!(ids(&a.db)?.last(), Some(&201));
    Ok(())
}

#[test]
fn foreground_save_can_wait_for_an_already_running_cleanup_writer() -> Result<()> {
    let dir = crate::test_output::root().join(crate::random_id()?);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("foreground.db");
    let mut a = Archive::new(Connection::open(&path)?)?;
    add(&mut a, 1, 16)?;
    let mut worker = db::open(&path, true, false)?;
    let tx = worker.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute("DELETE FROM finder WHERE rowid=1", [])?;
    tx.execute("DELETE FROM items WHERE id=1", [])?;
    std::thread::scope(|scope| -> Result<()> {
        let copy = scope.spawn(|| add(&mut a, 2, 16));
        std::thread::sleep(Duration::from_millis(100));
        tx.commit()?;
        assert_eq!(copy.join().unwrap()?, 2);
        Ok(())
    })?;
    assert_eq!(ids(&a.db)?, [2]);
    Ok(())
}

#[test]
fn fixed_positions_favorites_and_groups_never_consume_the_ordinary_budget() -> Result<()> {
    let mut a = new()?;
    for k in 1..=5 {
        add(&mut a, k, 160)?;
    }
    for n in 1..=3 {
        Archive::assign(&a.db, n, i64::from(n))?;
    }
    collection::star(&a.db, 4, true)?;
    a.db.execute_batch("INSERT INTO tags VALUES(1,'protected'); INSERT INTO members VALUES(5,1);")?;
    add(&mut a, 6, 50)?;
    assert_eq!(sweep(&mut a, 100, 20)?, 0);
    add(&mut a, 7, 60)?;
    assert_eq!(sweep(&mut a, 100, 50)?, 1);
    assert_eq!(ids(&a.db)?, [1, 2, 3, 4, 5, 7]);
    for (table, count) in [
        ("slots", 3),
        ("members", 1),
        ("favorite_meta", 1),
        ("formats", 12),
        ("finder", 6),
    ] {
        assert_eq!(
            a.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))?,
            count
        );
    }
    Archive::assign(&a.db, 2, 0)?;
    assert_eq!(sweep(&mut a, 200, 160)?, 1);
    assert_eq!(ids(&a.db)?, [1, 3, 4, 5, 7]);
    Ok(())
}

#[test]
fn change_between_batches_is_not_deleted_or_counted_twice() -> Result<()> {
    let folder = crate::test_output::root().join(crate::random_id()?);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("worker.db");
    let mut a = Archive::new(Connection::open(&path)?)?;
    for k in 1..=200 {
        add(&mut a, k, 10)?;
    }
    let mut worker = db::open(&path, true, false)?;
    let mut active = None;
    let mut again = true;
    let n = drain(&mut worker, Class::Text, 2000, 1500, &mut active, || {
        Ok(std::mem::take(&mut again))
    })?;
    assert!(active.is_some());
    assert_eq!(n, 128);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 720);
    collection::star(&a.db, 129, true)?;
    // Running below the high threshold still finishes an interrupted sweep.
    let n = drain(&mut worker, Class::Text, 2000, 1500, &mut active, || {
        Ok(true)
    })?;
    assert!(active.is_none());
    assert_eq!(n, 21);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 500);
    assert!(a
        .db
        .prepare("SELECT 1 FROM items WHERE id=129 AND starred=1")?
        .exists([])?);
    // During an uninterrupted sweep, item 279 becomes protected after the first batch.
    for k in 1..=150 {
        let id = 150 + k;
        a.db.execute(
            "INSERT INTO items(digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent)
            VALUES(randomblob(32),0,'',0,'','',0,0,10,x'',?1)",
            params![id + 50],
        )?;
        let row = a.db.last_insert_rowid();
        a.db.execute("INSERT INTO finder(rowid,body) VALUES(?1,'row')", [row])?;
        a.db.execute(
            "INSERT INTO formats VALUES(?1,0,'text',zeroblob(10))",
            [row],
        )?;
    }
    let mut visits = 0;
    let count = drain(&mut worker, Class::Text, 2000, 1500, &mut active, || {
        visits += 1;
        if visits == 2 {
            Archive::assign(&a.db, 1, 279)?;
        }
        Ok(true)
    })?;
    assert_eq!(count, 149);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 500);
    assert!(a
        .db
        .prepare("SELECT 1 FROM items WHERE id=279")?
        .exists([])?);
    Ok(())
}

#[test]
fn invalid_index_rolls_back_the_whole_current_batch() -> Result<()> {
    let mut a = new()?;
    for k in 1..=5 {
        add(&mut a, k, 20)?;
    }
    a.db.execute("DELETE FROM finder WHERE rowid=2", [])?;
    assert!(sweep(&mut a, 100, 60).is_err());
    assert_eq!(ids(&a.db)?, [1, 2, 3, 4, 5]);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 100);
    assert!(a
        .db
        .prepare("SELECT 1 FROM finder WHERE rowid=1")?
        .exists([])?);
    Ok(())
}

#[test]
fn disabled_unreadable_or_unconverted_policy_never_authorises_deletion() -> Result<()> {
    let dir = crate::test_output::root().join(crate::random_id()?);
    let old = dir.join("Config/SpaceTome");
    std::fs::create_dir_all(&old)?;
    assert_eq!(rule(&dir)?, None);
    bundle::consolidate(&dir)?;
    let initial = rule(&dir)?.unwrap()[0];
    let off = Cleanup {
        enabled: false,
        ..initial
    };
    let policy = Policy::load(&dir)?.set_limits(&dir, [off, off])?;
    assert_eq!(rule(&dir)?, None);
    assert!(policy
        .set_limits(
            &dir,
            [
                Cleanup {
                    limit_mib: 0,
                    ..initial
                },
                initial
            ]
        )
        .is_err());
    let file = dir.join("Config").join(bundle::POLICY);
    space_storage::config::write(&file,br#"{"stats":true,"wenxia":true,"history":false,"settings":true,"notes":true,"cleanup":{"enabled":true,"limit_mib":256,"amount_mib":999}}"#)?;
    assert!(rule(&dir).is_err());
    Ok(())
}

#[test]
fn idle_reclamation_and_interruption_keep_the_same_remaining_contents() -> Result<()> {
    let folder = crate::test_output::root().join(crate::random_id()?);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("test-compact.db");
    let mut a = Archive::new(Connection::open(&path)?)?;
    for n in 1..=4 {
        add(&mut a, n, 5 * MIB as usize)?;
    }
    assert_eq!(sweep(&mut a, 20 * MIB, 10 * MIB)?, 2);
    let worker = db::open(&path, true, false)?;
    let calls = std::sync::atomic::AtomicUsize::new(0);
    assert!(!compact(&worker, &folder, move || calls
        .fetch_add(1, Ordering::Relaxed)
        > 0)?);
    assert_eq!(ids(&a.db)?, [3, 4]);
    let before = std::fs::metadata(&path)?.len();
    assert!(compact(&worker, &folder, || false)?);
    assert!(std::fs::metadata(&path)?.len() < before);
    assert_eq!(ordinary_bytes(&a.db, Class::Text)?, 10 * MIB);
    assert_eq!(
        a.db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))?,
        "ok"
    );
    Ok(())
}

#[test]
fn images_and_text_never_spend_each_others_allowance() -> Result<()> {
    let mut a = new()?;
    for k in 1..=8 {
        add(&mut a, k, 10)?;
    }
    a.db.execute("UPDATE items SET kind=3 WHERE id IN (2,4,6,8)", [])?;
    a.db.execute("UPDATE items SET kind=2 WHERE id=3", [])?;
    assert_eq!(sweep(&mut a, 50, 20)?, 0);
    assert_eq!(
        drain(&mut a.db, Class::Image, 40, 19, &mut None, || Ok(true))?,
        1
    );
    assert_eq!(ids(&a.db)?, [1, 3, 4, 5, 6, 7, 8]);
    assert_eq!(sweep(&mut a, 40, 20)?, 2);
    assert_eq!(ids(&a.db)?, [4, 5, 6, 7, 8]);
    Ok(())
}

#[test]
fn counters_match_full_scan_with_overlapping_protection_and_rollbacks() -> Result<()> {
    let mut a = new()?;
    add(&mut a, 1, 10)?;
    budget::install(&mut a.db)?;
    let check = |db: &Connection| -> Result<()> {
        assert_eq!(
            budget::totals(db)?,
            [
                ordinary_bytes(db, Class::Image)?,
                ordinary_bytes(db, Class::Text)?
            ]
        );
        Ok(())
    };
    check(&a.db)?;
    for k in 2..=6 {
        add(&mut a, k, usize::from(k) * 10)?;
    }
    add(&mut a, 1, 10)?;
    a.db.execute_batch(
        "UPDATE items SET kind=3 WHERE id IN(1,3); INSERT INTO tags VALUES(1,'x'),(2,'y');",
    )?;
    check(&a.db)?;
    collection::star(&a.db, 1, true)?;
    Archive::assign(&a.db, 1, 1)?;
    Archive::assign(&a.db, 2, 1)?;
    collection::star(&a.db, 1, false)?;
    check(&a.db)?;
    Archive::assign(&a.db, 1, 2)?;
    Archive::assign(&a.db, 2, 2)?;
    check(&a.db)?;
    for sql in [
        "INSERT INTO members VALUES(2,1),(3,1),(3,2)",
        "INSERT OR IGNORE INTO members VALUES(3,2)",
        "DELETE FROM slots WHERE position=1",
        "DELETE FROM tags WHERE id=1",
        "DELETE FROM tags WHERE id=2",
        "DELETE FROM slots",
        "UPDATE items SET recent=0 WHERE id=2",
        "UPDATE items SET recent=9,bytes=40 WHERE id=2",
        "BEGIN; DELETE FROM items WHERE id=1; UPDATE items SET starred=1 WHERE id=2",
        "ROLLBACK",
    ] {
        a.db.execute_batch(sql)?;
        check(&a.db)?;
    }
    assert_eq!(sweep(&mut a, 100, 70)?, 1);
    check(&a.db)?;
    assert_eq!(
        a.db.query_row(
            "SELECT count(*) FROM main.sqlite_schema WHERE name IN ('usage_bytes','billable')",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    Ok(())
}

#[test]
fn policy_changes_recheck_existing_bytes_and_cancel_pending_work() -> Result<()> {
    let root = crate::test_output::root().join(crate::random_id()?);
    std::fs::create_dir_all(root.join("Config/SpaceTome"))?;
    bundle::consolidate(&root)?;
    let mut a = new()?;
    add(&mut a, 1, 10)?;
    a.db.execute("UPDATE items SET kind=3,bytes=?1", [300 * MIB])?;
    let service = Maintenance::default();
    service.lock()?.store = Some(a);
    let initial = Policy::load(&root)?;
    let check = |expected| -> Result<()> {
        service.apply(&root, super::super::Command::ReloadLimits, vec![])?;
        assert_eq!(service.lock()?.needed()?, expected);
        assert_eq!(
            service
                .queue
                .take(Instant::now() + Duration::from_secs(120)),
            expected
        );
        Ok(())
    };
    check(false)?;
    let low = Cleanup {
        enabled: true,
        limit_mib: 256,
        amount_mib: 128,
    };
    let policy = initial.set_limits(&root, [low, low])?;
    check(true)?;
    service.apply(&root, super::super::Command::ReloadLimits, vec![])?;
    policy.set_limits(&root, initial.limits())?;
    check(false)?;
    Ok(())
}

#[test]
fn commit_crosses_limit_and_protecting_the_item_cancels_it() -> Result<()> {
    use space_core::clip::{Command, Edit};
    let root = crate::test_output::root().join(crate::random_id()?);
    std::fs::create_dir_all(root.join("Config/SpaceTome"))?;
    bundle::consolidate(&root)?;
    let mut a = new()?;
    add(&mut a, 1, 10)?;
    // Synthetic lengths keep this boundary test small.
    a.db.execute("UPDATE items SET bytes=?1", [512 * MIB - 11])?;
    let service = Maintenance::default();
    service.lock()?.store = Some(a);
    service.apply(&root, Command::ReloadLimits, vec![])?;
    let later = Instant::now() + Duration::from_secs(65);
    assert!(!service.queue.take(later));
    let save = || Command::Save {
        entry: Entry {
            body: "passed".into(),
            ..Default::default()
        },
        digest: [7; 32],
        slot: 0,
        policy: Default::default(),
    };
    for _ in 0..2 {
        service.apply(
            &root,
            save(),
            vec![("CF_UNICODETEXT".into(), vec![1, 0, 2, 0, 3, 0, 4, 0, 0, 0])],
        )?;
        assert_eq!(service.lock()?.counts()?, [0, 512 * MIB]);
    }
    assert!(service.queue.take(later));
    service.apply(&root, Command::Update(Edit::Slot(u8::MAX, 2)), vec![])?;
    assert!(!service.queue.take(later));
    service.apply(&root, Command::Update(Edit::Slot(u8::MAX, 0)), vec![])?;
    service.apply(&root, Command::Update(Edit::Star(2, true)), vec![])?;
    assert!(!service.queue.take(later));
    service.apply(&root, Command::Update(Edit::Star(2, false)), vec![])?;
    assert!(service.queue.take(later));
    Ok(())
}

#[test]
fn overview_reads_v1_without_migrating_or_counting_protected_rows() -> Result<()> {
    use space_core::clip::{Command, Reply};
    let root = crate::test_output::root().join(crate::random_id()?);
    std::fs::create_dir_all(root.join("Data/SpaceData"))?;
    std::fs::create_dir_all(root.join("Config/SpaceTome"))?;
    let db = Connection::open(backup::source(&root)?)?;
    db.execute_batch(include_str!("../../clip.sql"))?;
    for id in 1..=5 {
        db.execute("INSERT INTO items(id,digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent,starred)
          VALUES(?1,randomblob(32),0,'',?2,'','',0,0,?3,X'11',?1,?4)",
          params![id, if id == 1 {3} else {0}, id * 10, id == 3])?;
    }
    db.execute_batch("INSERT INTO slots VALUES(1,4);INSERT INTO tags VALUES(1,'组');INSERT INTO members VALUES(5,1)")?;
    let service = Maintenance::default();
    let (Reply::Storage(state), _) = service.apply(&root, Command::Storage, vec![])? else {
        panic!()
    };
    assert_eq!((state.images.used, state.text.used), (11, 21));
    assert!(service.lock()?.store.is_none());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
        1
    );
    assert!(!db
        .prepare("SELECT 1 FROM sqlite_schema WHERE name IN ('favorite_meta','attachments')")?
        .exists([])?);
    Ok(())
}

#[test]
fn overview_observes_live_counters_and_effective_protection_without_opening_a_writer() -> Result<()>
{
    use space_core::clip::{Command, Edit, Reply};
    let root = crate::test_output::root().join(crate::random_id()?);
    std::fs::create_dir_all(root.join("Config/SpaceTome"))?;
    std::fs::create_dir_all(root.join("Data/SpaceData"))?;
    let service = Maintenance::default();
    let overview = || -> Result<_> {
        let (Reply::Storage(s), parts) = service.apply(&root, Command::Storage, vec![])? else {
            panic!()
        };
        assert!(parts.is_empty());
        Ok(s)
    };
    let empty = overview()?;
    assert_eq!((empty.disk, empty.backup), (0, None));
    assert!(!backup::source(&root)?.exists() && service.lock()?.store.is_none());
    bundle::consolidate(&root)?;
    let policy = Policy::load(&root)?;
    let low = Cleanup {
        enabled: true,
        limit_mib: 256,
        amount_mib: 128,
    };
    let unlimited = Cleanup {
        enabled: false,
        ..low
    };
    policy.set_limits(&root, [low, unlimited])?;
    let mut a = Archive::new(Connection::open(backup::source(&root)?)?)?;
    let photo = add(&mut a, 1, 190)?;
    a.db.execute("UPDATE items SET kind=3 WHERE id=?", [photo])?;
    let doc = add(&mut a, 2, 96)?;
    let star = add(&mut a, 3, 85)?;
    a.apply(Command::Update(Edit::Star(star, true)), vec![])?;
    let snapshot = overview()?;
    assert!(snapshot.disk > 0 && service.lock()?.store.is_none());
    assert_eq!(snapshot.backup, Some((true, false)));
    assert_eq!(
        (snapshot.images.used, snapshot.images.limit),
        (190, Some((256, 128)))
    );
    assert_eq!((snapshot.text.used, snapshot.text.limit), (96, None));
    service.lock()?.store = Some(a);
    service.apply(&root, Command::ReloadLimits, vec![])?;
    let changes = || -> u64 {
        service
            .lock()
            .unwrap()
            .store
            .as_ref()
            .unwrap()
            .db
            .total_changes()
    };
    let before = changes();
    assert_eq!(overview()?.images, snapshot.images);
    assert_eq!(overview()?.text, snapshot.text);
    assert_eq!(before, changes());
    service.apply(&root, Command::Update(Edit::Slot(1, doc)), vec![])?;
    assert_eq!(overview()?.text.used, 0);
    service.apply(&root, Command::Update(Edit::Star(photo, true)), vec![])?;
    assert_eq!(overview()?.images.used, 0);
    assert!(!service
        .queue
        .take(Instant::now() + Duration::from_secs(120)));
    Ok(())
}
