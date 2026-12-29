use super::*;
use anyhow::Result;
use chrono::NaiveDateTime;
use rusqlite::Connection;
use serde_json::json;
use space_monitor_core::book::{Live, Sample};
use std::{fs, path::PathBuf};
pub(super) fn scratch() -> Result<PathBuf> {
    let p = crate::test_output::root().join(format!("monitor-{}", space_platform::random_id()?));
    fs::create_dir_all(&p)?;
    Ok(p)
}
fn time(s: &str) -> NaiveDateTime {
    s.parse().unwrap()
}

#[test]
fn handoff_checks_every_day_and_preserves_live_changes() -> Result<()> {
    let p = scratch()?;
    let data = p.join("Data/SpaceData");
    let source = p.join("Sources/SideMonitor");
    fs::create_dir_all(&data)?;
    fs::create_dir_all(source.join("Import"))?;
    db::initialize(&data.join("SpaceData.db"), None)?;
    let old = source.join("traffic.sqlite3");
    let text = source.join("Import/history_traffic.dat");
    fs::write(&text, "lines: \"2\"\n2025/03/04 20/40\n2025/03/03 10/5\n")?;
    let src = Connection::open(&old)?;
    src.execute_batch("CREATE TABLE meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
        INSERT INTO meta VALUES('import','2025-03-04T09:15:33+08:00'),('settings','{\"size\":12}'),('notified','2025-03-04');
        CREATE TABLE baseline(day TEXT PRIMARY KEY,up INTEGER,down INTEGER);
        INSERT INTO baseline VALUES('2025-03-03',10240,4096),('2025-03-04',20480,40960);
        CREATE TABLE daily(day TEXT PRIMARY KEY,up INTEGER,down INTEGER);
        INSERT INTO daily VALUES('2025-03-04',16,64),('2025-03-05',42,1);")?;
    drop(src);
    assert!(import(&p, &data).is_err());
    fs::write(&text, "lines: \"2\"\n2025/03/04 20/40\n2025/03/03 10/4\n")?;
    import(&p, &data)?;
    let c = db::open(&data.join("SpaceData.db"), true, false)?;
    let obj = snapshot(&c, "", "2025-03-04", 0, json!({}))?;
    assert_eq!(obj["days"][1]["up"], 20496);
    assert_eq!(obj["days"][1]["down"], 41024);
    assert_eq!(obj["history"]["count"], 2);
    assert!(obj["hours"].as_array().unwrap().iter().all(|h| h.is_null()));
    assert_eq!(storage::get(&c, "notified")?.unwrap(), "2025-03-04");
    assert_eq!(storage::get(&c, "settings")?.unwrap(), "{\"size\":12}");
    storage::set(&c, "settings", "{\"size\":17}")?;
    drop(c);
    import(&p, &data)?;
    let c = db::open(&data.join("SpaceData.db"), true, false)?;
    assert_eq!(storage::get(&c, "settings")?.unwrap(), "{\"size\":17}");
    assert_eq!(revision(&c)?, 1);
    let other = snapshot(&c, "foreign", "", 0, json!({}))?;
    assert_eq!(other, json!({"local":false}));
    Connection::open(&old)?.execute("UPDATE daily SET down=2", [])?;
    assert!(import(&p, &data).is_err());
    c.execute("UPDATE monitor_history SET down=down+1", [])?;
    assert!(verify(&c).is_err());
    Ok(())
}

#[test]
fn weighted_hours_midnight_restart_retry_and_missing_sensors() -> Result<()> {
    let p = scratch()?;
    let rt = tokio::runtime::Runtime::new()?;
    let store = db::Store::new(&p, true)?;
    let mut book = vault::open(store.clone(), rt.handle().clone())?;
    let mut delivery = book::Delivery::default();
    let mut live = Live {
        sample: Sample {
            ms: 2000,
            delta: [101, 201],
            speed: Some([50.5, 100.5]),
            cpu: Some(80.),
            mem: Some(0.),
            ..Default::default()
        },
        ..Default::default()
    };
    live.sensors.gpu = Some(42.);
    book.record(time("2025-04-01T00:00:01"), &live);
    assert_eq!(book.history().sum("2025-03-31"), [50, 100]);
    assert_eq!(book.history().sum("2025-04-01"), [51, 101]);
    rt.block_on(store.write(|c|{
        c.execute_batch("CREATE TRIGGER fail_monitor BEFORE INSERT ON monitor_metrics BEGIN SELECT RAISE(ABORT,'test'); END;")?;
        Ok(())
    }))?;
    assert!(delivery.flush_book(&mut book).is_err());
    rt.block_on(store.write(|c| {
        assert_eq!(revision(c)?, 0);
        assert!(!c.prepare("SELECT 1 FROM monitor_hours")?.exists([])?);
        c.execute_batch("DROP TRIGGER fail_monitor")?;
        Ok(())
    }))?;
    delivery.flush_book(&mut book)?;
    delivery.flush_book(&mut book)?;
    live.sample = Sample {
        ms: 3000,
        delta: [0, 0],
        speed: Some([0., 0.]),
        cpu: Some(20.),
        ..Default::default()
    };
    live.sensors = Default::default();
    book.record(time("2025-04-01T00:00:04"), &live);
    live.sample = Sample {
        ms: 80_000,
        delta: [45, 67],
        ..Default::default()
    };
    book.record(time("2025-04-01T00:01:24"), &live);
    live.sample = Sample {
        ms: 2000,
        cpu: Some(90.),
        ..Default::default()
    };
    book.record(time("2025-04-01T01:01:02"), &live);
    delivery.flush_book(&mut book)?;
    let changed = rt.block_on(store.read(|c| {
        verify(c)?;
        snapshot(c, "", "2025-04-01", 1, json!({}))
    }))?;
    assert_eq!(changed["days"].as_array().unwrap().len(), 1);
    assert_eq!(changed["days"][0]["unassigned"], 112);
    assert_eq!(changed["days"][0]["up"], 96);
    assert_eq!(changed["hours"][0]["metrics"]["cpu"]["avg"], 35.);
    assert_eq!(changed["hours"][0]["metrics"]["cpu"]["peak"], 80.);
    assert_eq!(changed["hours"][0]["metrics"]["gpuTemp"]["ms"], 1000);
    assert_eq!(changed["hours"][0]["metrics"]["memory"]["avg"], 0.);
    assert!(changed["hours"][0]["metrics"]["cpuTemp"].is_null());
    assert!(changed["hours"][1]["up"].is_null());
    assert_eq!(changed["hours"][0]["netMs"], 4000);
    assert_eq!(changed["revision"], 2);
    rt.block_on(store.stop());
    let store = db::Store::new(&p, false)?;
    let book = vault::open(store.clone(), rt.handle().clone())?;
    assert_eq!(book.history().sum(""), [146, 268]);
    let res = rt.block_on(store.read(|c| snapshot(c, "", "2025-04-01", 2, json!({}))))?;
    assert_eq!(res["days"], json!([]));
    rt.block_on(store.stop());
    Ok(())
}

#[tokio::test]
async fn app_hour_rollover_ack_restart_and_device_scope() -> Result<()> {
    use space_monitor_core::apps::{Counts, Totals};
    let dir = scratch()?;
    let store = db::Store::new(&dir, true)?;
    let mut book = book::Book::new(store.read(vault::seed).await?, |_| {
        panic!("use journal below")
    });
    let day = chrono::Local::now().date_naive();
    let prior = day.pred_opt().unwrap().to_string();
    let current = day.to_string();
    let values = Totals::from([
        (
            "0123456789ABCDEF".into(),
            Counts {
                name: "Browser".into(),
                relay: false,
                bytes: [13, 55],
            },
        ),
        (
            "FEDCBA9876543210".into(),
            Counts {
                name: "Proxy".into(),
                relay: true,
                bytes: [7, 55],
            },
        ),
    ]);
    let live = Live {
        sample: Sample {
            ms: 2000,
            delta: [3, 9],
            speed: Some([1.5, 4.5]),
            ..Default::default()
        },
        ..Default::default()
    };
    book.record_with_apps(day.and_hms_opt(0, 0, 1).unwrap(), &live, Some(&values));
    assert_eq!(book.apps.totals["0123456789ABCDEF"].bytes, [7, 28]);
    let first = std::mem::take(&mut book.pending);
    let second = Live {
        sample: Sample {
            ms: 1000,
            ..Default::default()
        },
        ..Default::default()
    };
    book.record_with_apps(day.and_hms_opt(0, 0, 2).unwrap(), &second, Some(&values));
    book.pending.restore(first);
    book.record_with_apps(
        day.and_hms_opt(0, 0, 3).unwrap(),
        &second,
        Some(&Totals::new()),
    );
    book.record(day.and_hms_opt(0, 0, 4).unwrap(), &second);
    // A shutdown before the minimum reliable rate interval preserves the
    // app bytes and charges the physical counters once, without a peak.
    let end = Live {
        sample: Sample {
            ms: 100,
            delta: [31, 67],
            ..Default::default()
        },
        ..Default::default()
    };
    book.record_with_apps(
        day.and_hms_milli_opt(0, 0, 4, 100).unwrap(),
        &end,
        Some(&values),
    );
    assert_eq!(book.pending.unplaced[&current], [31, 67]);
    assert_eq!(book.pending.hours[&(current.clone(), 0)].net_ms, 1000);
    let path = dir.join("SpaceMonitor.pending");
    let packet = serde_json::to_vec(&("trial-application", &book.pending))?;
    for _ in 0..2 {
        fs::write(&path, &packet)?;
        vault::replay(&store, &path).await?;
    }
    assert_eq!(store.read(revision).await?, 1);
    store.stop().await;
    let store = db::Store::new(&dir, false)?;
    let seed = store.read(vault::seed).await?;
    assert_eq!(seed.apps.ms, 3100);
    assert_eq!(seed.apps.totals, book.apps.totals);
    assert_eq!(seed.days[&current], [33, 72]); // neither app nor relay inflates the NIC
    let (day, period, remote) = store
        .read(move |c| {
            verify(c)?;
            Ok((
                apps(c, "", &current, &current, false)?,
                apps(c, "", &prior, &current, false)?,
                apps(c, &"1".repeat(32), &current, &current, false)?,
            ))
        })
        .await?;
    assert_eq!(remote, json!({"local":false}));
    assert_eq!(day["coverage"], json!([["00", 3100]]));
    assert_eq!(day["items"][0]["down"], 138);
    assert_eq!(day["items"][1]["relay"], true);
    assert_eq!(period["items"][0]["down"], 27);
    assert_eq!(period["items"].as_array().unwrap().len(), 4);
    store.stop().await;
    Ok(())
}

#[test]
fn upgrade_accepts_old_database_and_old_journal() -> Result<()> {
    let mut c = Connection::open_in_memory()?;
    c.execute_batch(include_str!("schema.sql"))?;
    verify(&c)?;
    ensure_schema(&mut c)?;
    ensure_schema(&mut c)?;
    let legacy = r#"{"hours":[[["2026-01-01",1],{"bytes":[1,2],"ms":1000,"net_ms":1000,"metrics":{}}]],"unplaced":{}}"#;
    let pending: book::Pending = serde_json::from_str(legacy)?;
    assert_eq!(pending.hours.values().next().unwrap().apps.ms, 0);
    assert_eq!(vault::seed(&c)?.apps.ms, 0);
    let c = serde_json::from_str::<Settings>("{}")?;
    assert!(c.app_network);
    Ok(())
}

#[tokio::test]
async fn lost_ack_replays_only_once() -> Result<()> {
    let dir = scratch()?;
    let path = dir.join("SpaceMonitor.pending");
    let store = db::Store::new(&dir, true)?;
    let mut batch = book::Pending::default();
    batch.unplaced.insert("2025-03-05".to_owned(), [18, 41]);
    let packet = serde_json::to_vec(&("trial", &batch))?;
    for _ in 0..2 {
        fs::write(&path, &packet)?;
        vault::replay(&store, &path).await?;
        assert!(!path.exists());
    }
    assert_eq!(store.read(revision).await?, 1);
    let seed = store.read(vault::seed).await?;
    assert_eq!(seed.days.get("2025-03-05"), Some(&[18, 41]));
    store.stop().await;
    Ok(())
}

// One ordinary wake for A. The final sample B gets no wake: closing the
// channel must drive the real writer's last submission and one retry.
fn submit_two_samples_through_exit(book: &mut book::Book) -> Result<()> {
    let sample = |v| Live {
        sample: Sample {
            ms: 2000,
            delta: [v, 2 * v],
            speed: Some([1., 2.]),
            ..Default::default()
        },
        ..Default::default()
    };
    book.record(time("2026-03-11T00:00:01"), &sample(10));
    let (wake, rx) = std::sync::mpsc::sync_channel(1);
    wake.send(())?;
    let mut wake = Some(wake);
    let mut attempts = 0;
    let result = book::Delivery::run(rx, |delivery| {
        attempts += 1;
        let result = delivery.flush_book(book);
        if attempts <= 2 {
            assert!(result.is_err() && delivery.awaiting_ack());
        }
        if attempts == 1 {
            book.record(time("2026-03-11T01:00:01"), &sample(20));
            drop(wake.take());
        }
        result
    });
    assert_eq!(attempts, 3);
    result
}

#[test]
fn live_sender_retries_unconfirmed_a_before_b_on_exit() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = scratch()?;
    let path = dir.join("SpaceMonitor.pending");
    let rt = tokio::runtime::Runtime::new()?;
    let store = db::Store::new(&dir, true)?;
    let sender = store.clone();
    let handle = rt.handle().clone();
    let replies = AtomicUsize::new(0);
    let receiver = std::sync::Mutex::new(vault::Receiver::new()?);
    let mut book = book::Book::new(rt.block_on(store.read(vault::seed))?, move |op| {
        let expected = op.sequence();
        let wire = serde_json::to_vec(&book::Request::Save(op))?;
        let book::Request::Save(op) = serde_json::from_slice(&wire)? else {
            unreachable!();
        };
        let sequence = op.sequence();
        let reply = replies.fetch_add(1, Ordering::SeqCst);
        assert_eq!(sequence, Some(if reply < 3 { 1 } else { 2 }));
        handle.block_on(receiver.lock().unwrap().save(&sender, &path, op))?;
        assert!(!path.exists());
        // Lose one complete reply after cleanup, then deliver a success for
        // the wrong sequence. Neither may retire A or let B overtake it.
        let response = serde_json::to_vec(&book::SaveAck {
            sequence: if reply == 1 { Some(2) } else { sequence },
            committed: true,
        })?;
        if reply == 0 {
            anyhow::bail!("reply not delivered");
        }
        serde_json::from_slice::<book::SaveAck>(&response)?.check(expected)
    });
    submit_two_samples_through_exit(&mut book)?;
    assert!(book.pending.empty());
    drop(book);
    rt.block_on(store.stop());
    let store = db::Store::new(&dir, false)?;
    rt.block_on(store.read(|c| {
        let saved = vault::seed(c)?;
        assert_eq!(saved.days["2026-03-10"], [5, 10]);
        assert_eq!(saved.days["2026-03-11"], [25, 50]);
        let bytes = c
            .prepare("SELECT up FROM monitor_hours ORDER BY day,hour")?
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(bytes, [5, 15, 10]);
        assert_eq!(revision(c)?, 2);
        verify(c)
    }))?;
    rt.block_on(store.stop());
    Ok(())
}

#[test]
fn persistent_rejection_on_exit_only_recovers_staged_a() -> Result<()> {
    let dir = scratch()?;
    let rt = tokio::runtime::Runtime::new()?;
    let store = db::Store::new(&dir, true)?;
    let file = store.path.with_file_name("SpaceMonitor.pending");
    rt.block_on(store.write(|c| {
        c.execute_batch("CREATE TRIGGER reject_batch BEFORE INSERT ON monitor_hours BEGIN SELECT RAISE(ABORT,'test'); END;")?;
        Ok(())
    }))?;
    let mut book = vault::open(store.clone(), rt.handle().clone())?;
    assert!(submit_two_samples_through_exit(&mut book).is_err());
    // B is still in the sampler's memory. Only A has a journal to replay.
    assert_eq!(book.pending.hours.len(), 2);
    assert!(book.pending.hours.values().all(|h| h.bytes == [10, 20]));
    let (id, _): (String, book::Pending) = serde_json::from_slice(&fs::read(&file)?)?;
    drop(book);
    rt.block_on(store.stop());

    let store = db::Store::new(&dir, false)?;
    rt.block_on(store.write(|c| {
        assert_eq!(revision(c)?, 0);
        assert_eq!(storage::get(c, "space_monitor_receipt")?, None);
        c.execute_batch("DROP TRIGGER reject_batch")?;
        Ok(())
    }))?;
    rt.block_on(vault::replay(&store, &file))?;
    assert!(!file.exists());
    rt.block_on(store.read(move |c| {
        assert_eq!(storage::get(c, "space_monitor_receipt")?, Some(id));
        assert_eq!(revision(c)?, 1);
        let saved = vault::seed(c)?;
        assert_eq!(saved.days["2026-03-10"], [5, 10]);
        assert_eq!(saved.days["2026-03-11"], [5, 10]);
        verify(c)
    }))?;
    rt.block_on(store.stop());
    Ok(())
}

#[tokio::test]
async fn interrupted_batch_blocks_offline_backup_and_identifies_replay_stage() -> Result<()> {
    let dir = scratch()?;
    fs::create_dir_all(dir.join("Runtime"))?;
    let file = dir.join("Runtime/SpaceMonitor.pending");
    let data = dir.join("Data/SpaceData");
    let store = db::Store::new(&data, true)?;
    ensure_settled(&dir)?;
    fs::write(&file, b"broken")?;
    let mut stage = "initial";
    assert!(supervise(&store, &dir, &Flags::default(), &mut stage)
        .await
        .is_err());
    assert_eq!(stage, "机况待提交记录重放失败");
    assert!(crate::maintenance::backup(&dir, &data).is_err());
    assert!(!dir.join("Backups").exists());
    assert_eq!(fs::read(&file)?, b"broken");
    let mut batch = book::Pending::default();
    batch.unplaced.insert("2025-01-01".into(), [1, 2]);
    fs::write(&file, serde_json::to_vec(&("tx", &batch))?)?;
    vault::replay(&store, &file).await?;
    ensure_settled(&dir)?;
    let dest = crate::maintenance::backup(&dir, &data)?;
    let copy = db::open(&dest.join("SpaceData.db"), false, false)?;
    assert_eq!(vault::seed(&copy)?.days["2025-01-01"], [1, 2]);
    store.stop().await;
    Ok(())
}

#[tokio::test]
async fn scheduled_backup_during_pending_copies_only_committed_totals() -> Result<()> {
    let dir = scratch()?;
    fs::create_dir_all(dir.join("Runtime"))?;
    let journal = dir.join("Runtime/SpaceMonitor.pending");
    let data = dir.join("Data/SpaceData");
    let store = db::Store::new(&data, true)?;
    let day = "2025-03-05";
    let mut batch = book::Pending::default();
    batch.unplaced.insert(day.into(), [18, 41]);
    vault::Receiver::new()?
        .save(
            &store,
            &journal,
            book::Update::Delta {
                sequence: 1,
                batch: batch.clone(),
            },
        )
        .await?;

    // Pause the next batch between the journal rename and SQLite commit.
    batch.unplaced.insert(day.into(), [1, 2]);
    let packet = serde_json::to_vec(&("in-flight", &batch))?;
    fs::write(&journal, &packet)?;
    assert!(crate::maintenance::backup(&dir, &data).is_err());
    crate::maintenance::scheduled(store.clone(), dir.clone()).await?;
    assert_eq!(fs::read(&journal)?, packet);
    let mut backups = fs::read_dir(dir.join("Backups"))?;
    let dest = backups.next().expect("online backup")?.path();
    assert!(backups.next().is_none());
    let copy = db::open(&dest.join("SpaceData.db"), false, false)?;
    assert_eq!(vault::seed(&copy)?.days[day], [18, 41]);
    vault::replay(&store, &journal).await?;
    assert_eq!(store.read(vault::seed).await?.days[day], [19, 43]);
    ensure_settled(&dir)?;
    store.stop().await;
    Ok(())
}
