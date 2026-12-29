use super::*;
fn sounds(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|a| a.to_string()).collect()
}
#[test]
fn gaps_overlap_and_short_alerts() -> Result<()> {
    let mut t = Tracker::default();
    let day = "2026-12-01";
    for sec in (0..=80).step_by(10) {
        let mut apps = sounds(&["系统声音"]);
        if sec == 0 || sec == 20 {
            apps.insert("short".into());
        }
        if matches!(sec, 0 | 10 | 40 | 50) {
            apps.insert("music".into());
        }
        if sec >= 20 {
            apps.insert("browser".into());
        }
        t.tick(day, sec, &apps);
        if sec == 0 {
            assert!(t.recent().is_empty());
        }
        if sec == 30 {
            assert_eq!(t.pending[&(day.into(), "music".into(), 0)], 10);
        }
    }
    let c = Connection::open_in_memory()?;
    schema(&c)?;
    tracker::save(&c, &t.pending)?;
    tracker::save(&c, &t.pending)?;
    let all = tracker::tracks(&c, day, &t.pending)?;
    assert_eq!(all["music"], vec![[0, 50]]);
    assert_eq!(all["browser"], vec![[20, 80]]);
    assert_eq!(all[""], vec![[0, 80]]);
    assert_eq!(all.len(), 3);
    assert_eq!(t.recent().len(), 3);
    assert_eq!(tracker::archive(&c, "2026-12-02")?.len(), 2);
    Ok(())
}
#[test]
fn exact_gap_threshold_and_no_trailing_silence() {
    let day = "2026-12-01";
    for (next, count) in [(40, 1), (41, 2)] {
        let mut t = Tracker::default();
        for sec in [0, 10, 20, 30, next, next + 10, next + 20] {
            let apps = if sec == 0 || sec == 10 || sec == next || sec == next + 10 {
                sounds(&["player", "game"])
            } else {
                sounds(&[])
            };
            t.tick(day, sec, &apps);
        }
        assert_eq!(t.recent().len(), count * 2);
        assert_eq!(
            t.pending[&(day.into(), "game".into(), 0)],
            if count == 1 { 50 } else { 10 }
        );
        let latest = serde_json::to_value(t.recent()).unwrap();
        assert_eq!(latest[0]["end"], next + 10);
        assert_eq!(latest[0]["live"], false);
    }
}
#[test]
fn pause_sleep_midnight_and_short_hits() {
    let mut t = Tracker::default();
    let day = "2026-12-01";
    let apps = sounds(&["game"]);
    t.tick(day, 0, &apps);
    t.tick(day, 9, &apps);
    t.gap();
    assert!(t.recent().is_empty());
    for sec in [10, 20, 40, 50] {
        t.tick(day, sec, &apps);
    }
    t.gap();
    for sec in [60, 70, 86389, 86399] {
        t.tick(day, sec, &apps);
    }
    t.tick("2026-12-02", 9, &apps);
    assert_eq!(t.recent().len(), 4);
    t.tick("2026-12-02", 19, &apps);
    assert_eq!(t.recent().len(), 5);
    assert_eq!(t.pending[&(day.into(), "game".into(), 10)], 20);
    assert_eq!(t.pending[&(day.into(), "game".into(), 40)], 50);
    assert!(t
        .pending
        .iter()
        .all(|((_, app, start), end)| app.is_empty() || end - start >= 10));
}
#[test]
fn exclusions_normalize_and_preserve_games() {
    let cfg = Settings::default();
    for app in ["QQ.exe", "WeChat", "Telegram.EXE", "Weixin", "TIM"] {
        assert!(cfg.exclude.contains(&name(app).unwrap()));
    }
    for app in [
        "QQMusic",
        "cloudmusic",
        "PotPlayerMini64",
        "chrome",
        "msedge",
        "game",
    ] {
        assert!(!cfg.exclude.contains(&name(app).unwrap()));
    }
    assert!(name("C:/profile/secret.exe").is_none());
    let off = Settings::parse(br#"{"enabled":false,"exclude":["QQ.exe","qq"]}"#).unwrap();
    assert_eq!(off.exclude, sounds(&["qq"]));
    assert!(!off.enabled);
}
#[test]
fn recent_is_bounded_and_volatile() {
    let mut t = Tracker::default();
    for n in 0..100 {
        t.tick("2026-12-02", n * 60, &sounds(&["系统声音"]));
        t.tick("2026-12-02", n * 60 + 10, &sounds(&["系统声音"]));
    }
    assert_eq!(t.recent().len(), 24);
    assert!(t.pending.keys().all(|k| k.1.is_empty()));
    t.reset();
    assert!(t.recent().is_empty());
}

#[test]
#[ignore = "read-only endpoint sampling cost on an unlocked desktop"]
fn probe_cost() {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    fn cpu() -> u64 {
        unsafe {
            let time =
                |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) + u64::from(t.dwLowDateTime);
            let mut t: [FILETIME; 4] = std::mem::zeroed();
            assert_ne!(
                GetProcessTimes(
                    GetCurrentProcess(),
                    &mut t[0],
                    &mut t[1],
                    &mut t[2],
                    &mut t[3]
                ),
                0
            );
            time(t[2]) + time(t[3])
        }
    }
    let _apt = space_platform::com::Apartment::multithreaded().unwrap();
    let mut p = None;
    let cfg = Settings::default();
    let mut t = Tracker::default();
    assert!(space_platform::session_unlocked());
    let mut nonzero = 0;
    let mut wall = Duration::ZERO;
    let baseline = cpu();
    std::thread::sleep(Duration::from_secs(5));
    let start = cpu();
    for sec in (0..60).step_by(SAMPLE_SECONDS as usize) {
        let at = Instant::now();
        assert!(space_platform::session_unlocked());
        let apps = probe::sample(&mut p, &cfg).expect("no meter");
        nonzero += usize::from(!apps.is_empty());
        t.tick("2026-12-01", sec, &apps);
        wall += at.elapsed();
        std::thread::sleep(Duration::from_secs(SAMPLE_SECONDS.into()).saturating_sub(at.elapsed()));
    }
    println!(
        "idle 5s CPU {} ms, 60s CPU {} ms, work wall {:?}, audible samples {nonzero}/6",
        (start - baseline) / 10000,
        (cpu() - start) / 10000,
        wall
    );
}

#[tokio::test]
async fn hour_with_minute_commits() -> Result<()> {
    let root = crate::test_output::root().join(crate::random_id()?);
    let store = db::Store::new(&root, true)?;
    let service = Service::start(&store, false).await?;
    let ctl = service.control.clone();
    let day = "2026-12-03";
    let check = ctl.clone();
    let empty = store.read(move |c| check.report(c, "", day, true)).await?;
    assert!(empty["first"].is_null() && empty["firstSecond"].is_null());
    ctl.lock().tracker.tick(day, 0, &sounds(&[]));
    let check = ctl.clone();
    let initial = store.read(move |c| check.report(c, "", day, true)).await?;
    assert_eq!(initial["first"], day);
    assert_eq!(initial["firstSecond"], 0);
    let started = Instant::now();
    let apps = sounds(&["cloudmusic", "chrome"]);
    for sec in (10..=3600).step_by(SAMPLE_SECONDS as usize) {
        ctl.lock().tracker.tick(day, sec, &apps);
        if sec % 60 == 0 {
            ctl.flush(&store).await;
            assert!(ctl.lock().tracker.pending.is_empty());
        }
    }
    println!(
        "360 synthetic ticks, 60 SQLite commits in {:?}",
        started.elapsed()
    );
    let stored = store
        .read(move |c| tracker::tracks(c, day, &Default::default()))
        .await?;
    assert_eq!(stored.len(), 3);
    assert_eq!(stored[""], vec![[0, 3600]]);
    assert_eq!(stored["cloudmusic"], vec![[10, 3600]]);
    assert_eq!(stored["chrome"], vec![[10, 3600]]);
    let mut cfg = Settings::default();
    cfg.enabled = false;
    ctl.configure(&store, cfg).await?;
    assert!(!store.read(Settings::load).await?.enabled);
    assert!(ctl.lock().tracker.recent().is_empty());
    service.stop(&store).await;
    Ok(())
}

#[test]
fn leap_second_and_invalid_second_fit_the_database() -> Result<()> {
    use chrono::Timelike;
    let leap = chrono::NaiveTime::from_hms_nano_opt(23, 59, 59, 1_500_000_000).unwrap();
    assert_eq!(leap.num_seconds_from_midnight(), 86399);
    let mut t = Tracker::default();
    let day = "2026-12-01";
    t.tick(day, 86400, &sounds(&[]));
    t.tick(day, u32::MAX, &sounds(&[]));
    t.tick("2026-12-02", 0, &sounds(&[]));
    let c = Connection::open_in_memory()?;
    schema(&c)?;
    tracker::save(&c, &t.pending)?;
    assert_eq!(
        tracker::tracks(&c, day, &t.pending)?[""],
        vec![[86399, 86400]]
    );
    Ok(())
}
