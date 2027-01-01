use super::*;
use chrono::{Duration, Local, TimeZone};

#[tokio::test]
async fn ten_calendar_days_even_without_edits_and_restore_after_renewal() -> Result<()> {
    let root = crate::test_output::root().join(random_id()?);
    let data = root.join("Data/SpaceData");
    let store = db::Store::new(&data, true)?;
    let start = Local.with_ymd_and_hms(2024, 2, 23, 23, 58, 0).unwrap();
    let tick = |day| scheduled_at(store.clone(), root.clone(), start + Duration::days(day));
    let path = |day| {
        root.join("Backups").join(
            (start + Duration::days(day))
                .naive_utc()
                .format(DIRECTORY)
                .to_string(),
        )
    };
    tick(0).await?;
    assert!(path(0).is_dir());
    let older = snapshot(&root, &data, Some(start - Duration::days(1)))?;
    tick(9).await?;
    assert!(!older.exists());
    assert!(path(0).is_dir() && !path(9).exists());
    // A failed replacement must leave the expired snapshot intact.
    fs::create_dir(path(10))?;
    assert!(tick(10).await.is_err());
    assert!(path(0).is_dir());
    fs::remove_dir(path(10))?;
    tick(10).await?;
    assert!(!path(0).exists() && path(10).is_dir());
    tick(10).await?;
    assert_eq!(fs::read_dir(root.join("Backups"))?.count(), 1);
    import(&path(10), &root.join("restored"), true)?;
    store.stop().await;
    Ok(())
}

#[tokio::test]
async fn lost_or_corrupt_latest_requires_verified_replacement_before_expiration() -> Result<()> {
    for damage in ["moved", "main", "manifest", "words", "future"] {
        let root = crate::test_output::root().join(random_id()?);
        let data = root.join("Data/SpaceData");
        let store = db::Store::new(&data, true)?;
        let now = Local.with_ymd_and_hms(2025, 1, 12, 1, 0, 0).unwrap()
            + Duration::nanoseconds(123456700);
        let last = if damage == "future" {
            now + Duration::days(3)
        } else {
            now - Duration::days(1)
        };
        let path = |date: DateTime<Local>| {
            root.join("Backups")
                .join(date.naive_utc().format(DIRECTORY).to_string())
        };
        if damage == "words" {
            fs::create_dir_all(data.join("WindInput"))?;
            db::open(&words::file(&data)?, true, true)?.execute_batch(
                "PRAGMA application_id=0x4a4c5743; PRAGMA user_version=1;
                 CREATE TABLE daily_words(day TEXT,word TEXT,hits INTEGER);",
            )?;
        }
        scheduled_at(store.clone(), root.clone(), last).await?;
        let old = snapshot(&root, &data, Some(now - Duration::days(10)))?;
        match damage {
            "main" => fs::write(path(last).join(MAIN), b"damaged")?,
            "manifest" => fs::write(path(last).join("manifest.json"), b"{}")?,
            "words" => fs::remove_file(words::file(&path(last))?)?,
            _ => fs::rename(path(last), root.join("away"))?,
        }
        let first = (now - Duration::days(9)).date_naive();
        assert!(!expire(&root, first, last.fixed_offset())?);
        assert!(old.join(MAIN).is_file());
        // The recorded date is recent but the renewal cannot be published.
        fs::create_dir(path(now))?;
        assert!(scheduled_at(store.clone(), root.clone(), now)
            .await
            .is_err());
        import(&old, &root.join("old"), true)?;
        fs::remove_dir(path(now))?;
        scheduled_at(store.clone(), root.clone(), now).await?;
        assert!(!old.exists(), "{damage}");
        import(&path(now), &root.join("new"), true)?;
        assert!(if path(last).exists() {
            path(last).join(MAIN).is_file()
        } else {
            root.join("away").is_dir()
        });
        store.stop().await;
    }
    Ok(())
}

#[tokio::test]
async fn daily_changes_leave_exactly_ten_snapshots_across_new_year() -> Result<()> {
    let root = crate::test_output::root().join(random_id()?);
    let store = db::Store::new(&root.join("Data/SpaceData"), true)?;
    let start = Local.with_ymd_and_hms(2024, 12, 24, 0, 5, 0).unwrap();
    for n in 0..12 {
        store
            .write(move |c| {
                c.execute(
                    "INSERT OR REPLACE INTO app_state VALUES('sound_update', ?)",
                    [n.to_string()],
                )?;
                Ok(())
            })
            .await?;
        let now = start + Duration::days(n);
        scheduled_at(store.clone(), root.clone(), now).await?;
        scheduled_at(store.clone(), root.clone(), now + Duration::minutes(30)).await?;
    }
    let backups = root.join("Backups");
    assert_eq!(fs::read_dir(&backups)?.count(), 10);
    for n in 0..12 {
        let date = (start + Duration::days(n)).naive_utc();
        assert_eq!(
            backups.join(date.format(DIRECTORY).to_string()).exists(),
            n >= 2
        );
    }
    store.stop().await;
    Ok(())
}

#[tokio::test]
async fn expire_only_intact_automatic_snapshots_including_optional_words() -> Result<()> {
    let root = crate::test_output::root().join(random_id()?);
    let data = root.join("Data/SpaceData");
    let store = db::Store::new(&data, true)?;
    let now = Local.with_ymd_and_hms(2025, 1, 5, 0, 2, 0).unwrap();
    let old = |days| snapshot(&root, &data, Some(now - Duration::days(days)));
    let manual = backup(&root, &data)?;
    let legacy = old(16)?;
    let file = legacy.join("manifest.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&file)?)?;
    m.as_object_mut().unwrap().remove("automatic");
    fs::write(file, serde_json::to_vec(&m)?)?;
    let extra = old(15)?;
    fs::write(extra.join("personal.txt"), b"keep")?;
    let damaged = old(14)?;
    fs::write(damaged.join(MAIN), b"changed")?;
    let linked = old(13)?;
    fs::hard_link(linked.join(MAIN), root.join("other.db"))?;
    let broken = old(12)?;
    fs::write(broken.join("manifest.json"), b"invalid")?;
    let expired = old(11)?;
    fs::create_dir_all(data.join("WindInput"))?;
    db::open(&words::file(&data)?, true, true)?.execute_batch(
        "PRAGMA application_id=0x4a4c5743; PRAGMA user_version=1;
         CREATE TABLE daily_words(day TEXT,word TEXT,hits INTEGER);",
    )?;
    let with_words = old(10)?;
    let keep = old(9)?;
    let foreign = root.join("Backups/Recovered-notes-1-example");
    fs::create_dir(&foreign)?;
    let first = now - Duration::days(9);
    assert!(expire(&root, first.date_naive(), first.fixed_offset())?);
    assert!(!expired.exists() && !with_words.exists());
    assert!(foreign.is_dir() && words::file(&keep)?.is_file());
    for kept in [&manual, &legacy, &extra, &damaged, &linked, &broken, &keep] {
        assert!(kept.join(MAIN).is_file() && kept.join("manifest.json").is_file());
    }
    import(&keep, &root.join("restored"), true)?;
    assert!(words::file(&root.join("restored"))?.is_file());
    store.stop().await;
    Ok(())
}
