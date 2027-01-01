use super::*;
use crate::test_output;
use rusqlite::params;
use space_storage::protection::Scope::*;

fn profile() -> Result<PathBuf> {
    let profile = test_output::root().join(random_id()?);
    fs::create_dir_all(profile.join("Data/SpaceData"))?;
    fs::create_dir_all(profile.join("Config/SpaceKeys"))?;
    fs::create_dir_all(profile.join("Config/SpaceNotes"))?;
    fs::create_dir_all(profile.join("Data/SpaceNotes/Deleted"))?;
    fs::write(profile.join("Data/SpaceNotes/current.md"), "example")?;
    fs::write(
        profile.join("Data/SpaceNotes/Deleted/not-here.md"),
        "deleted-only",
    )?;
    fs::write(profile.join("Data/SpaceNotes/Snippets.json"), "legacy-only")?;
    fs::write(
        profile.join("Config/SpaceKeys/launcher.json"),
        br#"{"Pins":["wenxia:5"],"History":["no-search"],"Aliases":{"wenxia:5":"tag-key"}}"#,
    )?;
    fs::write(
        profile.join("Config/SpaceNotes/SnippetStyle.json"),
        br#"{"badges":{"5":{"color":2,"icon":3}}}"#,
    )?;
    fs::write(
        profile.join("Config/SpaceClipTags.json"),
        br#"[{"id":5,"name":"favorite-label","count":1}]"#,
    )?;
    bundle::consolidate(&profile)?;
    let file = clipboard::source(&profile)?;
    let db = db::open(&file, true, true)?;
    db.execute_batch(include_str!("../clip.sql"))?;
    db.execute_batch(include_str!("../clip/collection.sql"))?;
    db.execute_batch("PRAGMA journal_mode=WAL;")?;
    for (i, body, star, rank) in [
        (1, "history-only", 0, 4),
        (2, "slot-only", 0, 0),
        (3, "favorite-only", 1, 0),
        (4, "shared-image", 1, 2),
    ] {
        db.execute("INSERT INTO items(id,digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent,starred)
            VALUES(?1,randomblob(32),17,'test',0,?2,'',0,0,?3,x'',?4,?5)",params![i,body,body.len(),rank,star])?;
        db.execute(
            "INSERT INTO finder(rowid,body) VALUES(?1,?2)",
            params![i, body],
        )?;
        db.execute(
            "INSERT INTO formats VALUES(?1,0,'text',?2)",
            params![i, body.as_bytes()],
        )?;
    }
    let blob = vec![223u8; 730_000];
    db.execute("INSERT INTO formats VALUES(4,1,'PNG',?)", [&blob])?;
    db.execute_batch(
        "UPDATE items SET bytes=bytes+730000,kind=3,thumb=x'1020' WHERE id=4;
        INSERT INTO favorite_meta VALUES(3,1,1,33),(4,0,0,7);
        INSERT INTO favorite_labels VALUES(5,0,'favorite-label');
        INSERT INTO favorite_links VALUES(3,5);
        INSERT INTO tags VALUES(55,'history-group');
        INSERT INTO members VALUES(1,55);
        INSERT INTO slots VALUES(1,2),(2,4),(3,2);",
    )?;
    Ok(profile)
}
fn restore_db(profile: &Path, scope: &str, expected: &str) -> Result<Connection> {
    let root = extract(profile, scope, "latest")?;
    let db = db::open(&clipboard::source(&root)?, false, false)?;
    assert_eq!(
        db.query_row(
            "SELECT group_concat(id) FROM (SELECT id FROM items ORDER BY id)",
            [],
            |r| r.get::<_, String>(0)
        )?,
        expected
    );
    assert_eq!(
        db.query_row(
            "SELECT bytes FROM formats WHERE item=4 AND name='PNG'",
            [],
            |r| r.get::<_, Vec<u8>>(0)
        )?,
        vec![223u8; 730_000]
    );
    Ok(db)
}
#[test]
fn defaults_backup_only_favorites_and_keep_format_labels_and_aliases() -> Result<()> {
    let p = profile()?;
    backup(&p, true)?;
    backup(&p, true)?;
    let store = versions::open(&p, false)?;
    assert_eq!(
        store.query_row("SELECT count(*) FROM versions", [], |r| r
            .get::<_, usize>(0))?,
        3
    );
    for scope in ["slots", "history"] {
        assert_eq!(versions::latest(&store, scope)?, None);
    }
    let bytes = fs::read(versions::path(&p)?)?;
    for sentinel in [
        "slot-only",
        "history-only",
        "history-group",
        "deleted-only",
        "legacy-only",
        "no-search",
    ] {
        assert!(
            !bytes
                .windows(sentinel.len())
                .any(|b| b == sentinel.as_bytes()),
            "{sentinel}"
        );
    }
    let restored = restore_db(&p, "wenxia", "3,4")?;
    assert!(restored
        .prepare(
            "SELECT 1 FROM favorite_links JOIN favorite_meta USING(item)
        WHERE label=5 AND item=3 AND important=1 AND manual=1 AND position=33"
        )?
        .exists([])?);
    assert!(restored
        .prepare("SELECT 1 FROM finder WHERE finder MATCH 'favorite'")?
        .exists([])?);
    assert!(!restored.prepare("SELECT 1 FROM slots")?.exists([])?);
    assert!(!restored
        .prepare("SELECT 1 FROM items WHERE recent>0")?
        .exists([])?);
    let root = extract(&p, "wenxia", "latest")?;
    assert!(bundle::load(&root)?.contains_key("SpaceNotes/SnippetStyle.json"));
    let prefs = bundle::load(&extract(&p, "settings", "latest")?)?;
    assert!(
        !prefs.contains_key("SpaceClipTags.json")
            && !prefs.contains_key("SpaceNotes/SnippetStyle.json")
    );
    let v: serde_json::Value = serde_json::from_slice(&prefs["SpaceKeys/launcher.json"])?;
    assert_eq!(v["Aliases"]["wenxia:5"], "tag-key");
    assert!(v.get("History").is_none());
    let notes = extract(&p, "notes", "latest")?.join("Data/SpaceNotes");
    assert_eq!(fs::read_dir(&notes)?.count(), 1);
    assert_eq!(fs::read(notes.join("current.md"))?, b"example");
    assert!(extract(&p, "../Data", "latest").is_err());
    Ok(())
}
#[test]
fn history_and_fixed_positions_share_one_version_without_copying_wenxia() -> Result<()> {
    let p = profile()?;
    space_storage::config::write(&p.join("Config").join(bundle::POLICY),
        br#"{"stats":true,"wenxia":false,"history":true,"slots":false,"settings":true,"notes":true}"#)?;
    backup(&p, true)?;
    let history = restore_db(&p, "history", "1,2,4")?;
    assert!(history
        .prepare("SELECT 1 FROM members WHERE item=1 AND tag=55")?
        .exists([])?);
    assert!(history
        .prepare("SELECT 1 FROM items WHERE id=1 AND recent=4")?
        .exists([])?);
    assert!(history
        .prepare("SELECT 1 FROM items WHERE id=2 AND recent=0")?
        .exists([])?);
    assert_eq!(
        history.query_row("SELECT count(*) FROM slots", [], |r| r.get::<_, usize>(0))?,
        3
    );
    assert!(history
        .prepare("SELECT 1 FROM slots WHERE position=2 AND item=4")?
        .exists([])?);
    assert!(!history
        .prepare("SELECT 1 FROM favorite_links")?
        .exists([])?);
    assert!(extract(&p, "slots", "latest").is_err());
    assert!(extract(&p, "wenxia", "latest").is_err());
    let archive = versions::open(&p, false)?;
    let mark = versions::source_mark(&archive, "history")?.unwrap();
    let live = db::open(&clipboard::source(&p)?, true, false)?;
    // The existing v2 projection remains readable when higher positions arrive.
    live.execute_batch(include_str!("../clip/slots.sql"))?;
    live.execute("INSERT INTO slots VALUES(255,2)", [])?;
    live.execute("UPDATE slots SET item=4 WHERE position=1", [])?;
    let snapshot = p.join("new-positions.db");
    assert!(clipboard::project(
        &clipboard::source(&p)?,
        &snapshot,
        History,
        None,
        Some(&mark)
    )?
    .is_some());
    backup(&p, true)?;
    assert_eq!(counts(&p)?["history"], 1); // Daily cap, including changes to a fixed position.
    backup(&p, false)?;
    let latest = restore_db(&p, "history", "1,2,4")?;
    assert!(latest
        .prepare("SELECT 1 FROM slots WHERE position=1 AND item=4")?
        .exists([])?);
    assert!(latest
        .prepare("SELECT 1 FROM slots WHERE position=255 AND item=2")?
        .exists([])?);
    assert_eq!(counts(&p)?["history"], 2);
    assert_eq!(counts(&p)?["slots"], 0);
    assert_eq!(
        live.query_row("SELECT count(*) FROM items", [], |r| r.get::<_, usize>(0))?,
        4
    );
    Ok(())
}

#[test]
fn previous_slot_versions_are_readable_but_never_created_by_the_scheduler() -> Result<()> {
    let p = profile()?;
    let file = p.join("old.db");
    let db = db::open(&file, true, true)?;
    db.execute_batch(include_str!("../clip.sql"))?;
    db.execute_batch(include_str!("../clip/collection.sql"))?;
    db.execute_batch(
        "INSERT INTO items VALUES(1,randomblob(32),1,'f',0,'slot','',0,0,3,x'',0,0,0,0,0);
        INSERT INTO finder(rowid,body) VALUES(1,'old');
        INSERT INTO formats VALUES(1,0,'text',x'6f6c64');
        INSERT INTO slots VALUES(3,1);",
    )?;
    drop(db);
    let mut store = versions::open(&p, true)?;
    let w = versions::Writer::begin(&mut store, "slots")?;
    w.file(clipboard::NAME, fs::File::open(file)?)?;
    w.finish(1)?;
    space_storage::config::write(
        &p.join("Config").join(bundle::POLICY),
        br#"{"stats":true,"wenxia":true,"history":true,"slots":null,"settings":true,"notes":true}"#,
    )?;
    backup(&p, true)?;
    assert_eq!(counts(&p)?["slots"], 1);
    let root = extract(&p, "slots", "latest")?;
    let old = db::open(&clipboard::source(&root)?, false, false)?;
    assert!(old
        .prepare("SELECT 1 FROM slots WHERE position=3 AND item=1")?
        .exists([])?);
    Ok(())
}

#[test]
fn settings_and_notes_fill_three_slots_on_the_same_day() -> Result<()> {
    let p = profile()?;
    for n in 0..13 {
        let data = n.to_string();
        config::write(&p.join("Config/SpaceKeys/modes.json"), data.as_bytes())?;
        fs::write(p.join("Data/SpaceNotes/current.md"), data)?;
        backup(&p, true)?;
    }
    backup(&p, true)?;
    let counts = counts(&p)?;
    assert_eq!(counts["settings"], 3);
    assert_eq!(counts["notes"], 3);
    assert_eq!(counts["wenxia"], 1);
    let db = versions::open(&p, false)?;
    for category in ["settings", "notes"] {
        let first = db.query_row(
            "SELECT min(id) FROM versions WHERE scope=?",
            [category],
            |r| r.get::<_, i64>(0),
        )?;
        let earliest = extract(&p, category, &first.to_string())?;
        let latest = extract(&p, category, "latest")?;
        for (path, value) in [(&earliest, b"10".as_slice()), (&latest, b"12".as_slice())] {
            if category == "notes" {
                assert_eq!(fs::read(path.join("Data/SpaceNotes/current.md"))?, value);
            } else {
                assert_eq!(bundle::load(path)?["SpaceKeys/modes.json"], value);
            }
        }
    }
    Ok(())
}

#[test]
fn old_limits_shrink_only_after_a_verified_new_version() -> Result<()> {
    let p = profile()?;
    let mut db = versions::open(&p, true)?;
    for (scope, limit) in [("wenxia", 30), ("settings", 10), ("notes", 10)] {
        for n in 0..limit {
            let w = versions::Writer::begin(&mut db, scope)?;
            w.file("old", &[n as u8][..])?;
            w.finish(limit)?;
        }
        assert_eq!(counts(&p)?[scope], limit);
    }
    fs::write(clipboard::source(&p)?, b"broken")?;
    assert!(backup(&p, true).is_err());
    let remaining = counts(&p)?;
    assert_eq!(remaining["wenxia"], 30);
    assert_eq!(remaining["notes"], 3);
    assert_eq!(remaining["settings"], 3);
    Ok(())
}

#[test]
fn previous_active_day_survives_bursts_then_advances_for_each_scope() -> Result<()> {
    let p = profile()?;
    let db = versions::open(&p, true)?;
    let save = |n: u8| -> Result<()> {
        let data = n.to_string();
        config::write(&p.join("Config/SpaceKeys/modes.json"), data.as_bytes())?;
        config::write(
            &p.join("Config/SpaceNotes/SnippetStyle.json"),
            data.as_bytes(),
        )?;
        fs::write(p.join("Data/SpaceNotes/current.md"), data)?;
        backup(&p, true)
    };
    let check = |expected: &[u8]| -> Result<()> {
        for (scope, key) in [
            ("settings", "SpaceKeys/modes.json"),
            ("notes", ""),
            ("wenxia", "SpaceNotes/SnippetStyle.json"),
        ] {
            let mut q = db.prepare("SELECT id FROM versions WHERE scope=? ORDER BY id")?;
            let ids = q
                .query_map([scope], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            assert_eq!(ids.len(), expected.len(), "{scope}");
            for (id, n) in ids.into_iter().zip(expected) {
                let dir = extract(&p, scope, &id.to_string())?;
                let bytes = if scope == "notes" {
                    fs::read(dir.join("Data/SpaceNotes/current.md"))?
                } else {
                    bundle::load(&dir)?[key].clone()
                };
                assert_eq!(bytes, n.to_string().as_bytes(), "{scope}");
            }
        }
        Ok(())
    };
    save(1)?;
    save(2)?;
    db.execute(
        "UPDATE versions SET created='2020-01-31T23:59:00+08:00'",
        [],
    )?;
    save(3)?;
    check(&[1, 2, 3])?;
    for i in 4..=7 {
        save(i)?;
    }
    save(7)?;
    check(&[2, 6, 7])?;
    db.execute(
        "UPDATE versions SET created='2020-02-05T23:59:00+08:00' WHERE created>'2020-02-05'",
        [],
    )?;
    for i in 8..=10 {
        save(i)?;
    }
    check(&[7, 9, 10])
}

#[test]
fn failed_clipboard_never_replaces_the_last_good_copy_or_stops_notes() -> Result<()> {
    let p = profile()?;
    backup(&p, true)?;
    fs::write(clipboard::source(&p)?, b"not sqlite")?;
    fs::write(p.join("Data/SpaceNotes/current.md"), b"new notes")?;
    assert!(backup(&p, true).is_err());
    restore_db(&p, "wenxia", "3,4")?;
    let new = extract(&p, "notes", "latest")?;
    assert_eq!(
        fs::read(new.join("Data/SpaceNotes/current.md"))?,
        b"new notes"
    );
    let db = versions::open(&p, true)?;
    let id = versions::latest(&db, "wenxia")?.unwrap().0;
    db.execute(
        "UPDATE objects SET body=x'23' WHERE digest IN
       (SELECT digest FROM blocks WHERE version=? AND name='SpaceData.Clipboard.db')",
        [id],
    )?;
    let before = fs::read_dir(p.join("Backups"))?.count();
    assert!(extract(&p, "wenxia", "latest").is_err());
    assert_eq!(fs::read_dir(p.join("Backups"))?.count(), before);
    assert!(extract(&p, "settings", "latest").is_ok());
    Ok(())
}

#[test]
fn repeated_checks_skip_unrelated_copies_and_keep_edits() -> Result<()> {
    let p = profile()?;
    backup(&p, true)?;
    let archive = versions::open(&p, false)?;
    let stamp = versions::source_mark(&archive, "wenxia")?.unwrap();
    let settings = bundle::load(&p)?;
    let style = settings
        .get("SpaceNotes/SnippetStyle.json")
        .map(Vec::as_slice);
    let source = clipboard::source(&p)?;
    let live = db::open(&source, true, false)?;
    live.execute_batch(
        "UPDATE items SET title='different',copies=copies+1 WHERE id=1;
       UPDATE items SET uses=10,last_use=6000 WHERE id=4;",
    )?;
    let temp = p.join("Runtime/unneeded.db");
    assert!(clipboard::project(&source, &temp, Wenxia, style, Some(&stamp))?.is_none());
    assert!(!temp.exists());
    // Equal-length edits can retain an ID, stamp and encoded size.
    live.execute_batch(
        "UPDATE finder SET body='favorite-edit' WHERE rowid=3;
        UPDATE formats SET bytes=cast('favorite-edit' as blob) WHERE item=3;",
    )?;
    backup(&p, true)?;
    assert_ne!(versions::source_mark(&archive, "wenxia")?.unwrap(), stamp);
    let fresh = restore_db(&p, "wenxia", "3,4")?;
    assert!(fresh
        .prepare("SELECT 1 FROM finder WHERE rowid=3 AND body='favorite-edit'")?
        .exists([])?);
    let v = counts(&p)?;
    assert_eq!(v["wenxia"], 2);
    assert_eq!(v["notes"], 1);
    Ok(())
}

#[test]
fn rotation_preserves_other_categories_and_only_deletes_unreferenced_blocks() -> Result<()> {
    let p = profile()?;
    let mut store = versions::open(&p, true)?;
    let shared = vec![1u8; 256 * 1024];
    let w = versions::Writer::begin(&mut store, "notes")?;
    w.file("saved.md", shared.as_slice())?;
    w.finish(2)?;
    for i in 0..6u8 {
        let w = versions::Writer::begin(&mut store, "settings")?;
        let mut body = shared.clone();
        body.push(i);
        w.file(bundle::FILE, body.as_slice())?;
        assert!(w.finish(2)?);
    }
    assert_eq!(
        store.query_row("SELECT count(*) FROM objects", [], |r| r.get::<_, usize>(0))?,
        3
    );
    assert_eq!(counts(&p)?["settings"], 2);
    assert_eq!(counts(&p)?["notes"], 1);
    assert_eq!(
        fs::read(extract(&p, "notes", "1")?.join("Data/SpaceNotes/saved.md"))?,
        shared
    );
    assert!(extract(&p, "settings", "1").is_err());
    assert!(extract(&p, "notes", "../1").is_err());
    Ok(())
}

fn browse(p: &Path, scope: Scope) -> Result<(restore::Version, restore::Preview)> {
    let v = restore::versions_for(p, scope)?.remove(0);
    let preview = v.preview(p)?;
    Ok((v, preview))
}

#[test]
fn recovery_respects_legacy_note_and_matching_desktop_layout_instances() -> Result<()> {
    let p = test_output::root().join(random_id()?);
    fs::create_dir_all(p.join("Config/SpaceNotes"))?;
    let legacy = p.join("Config/SpaceNotes/SpaceNotes.lock");
    let note = space_storage::notes_lock(&p)?;
    assert!(legacy.is_file() && !p.join("Runtime/SpaceNotes.lock").exists());
    assert!(restore::editor_locks(&p, Stats).is_err());
    drop(note);
    let (_layout, existing) = space_storage::layout_instance(&p, true)?;
    assert!(!existing);
    assert!(restore::editor_locks(&p, Settings)
        .unwrap_err()
        .to_string()
        .contains("窗序"));
    let _stats = restore::editor_locks(&p, Stats)?;
    let other = profile()?;
    let (_practice, existing) = space_storage::layout_instance(&other, false)?;
    assert!(!existing);
    let _settings = restore::editor_locks(&other, Settings)?;
    assert!(space_storage::layout_instance(&other, true)?.1);
    Ok(())
}

#[test]
fn readonly_notes_keep_attributes_and_do_not_leave_rollbacks_in_profile() -> Result<()> {
    let source = profile()?;
    let root = db::Staging::near(&source)?;
    let p = root.join("Profile");
    db::install_new(&source, &p)?;
    backup(&p, false)?;
    let (version, mut preview) = browse(&p, Notes)?;
    let file = p.join("Data/SpaceNotes/current.md");
    fs::write(&file, "updated")?;
    let mut permissions = fs::metadata(&file)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions.clone())?;
    let unrelated = p.join("Data/SpaceNotes/Deleted/not-here.md");
    fs::set_permissions(&unrelated, permissions)?;
    let before = version.required_bytes(&p)?;
    assert!(before > fs::metadata(clipboard::source(&p)?)?.len());
    fs::write(p.join("Data/SpaceNotes/extra.md"), vec![1; 8192])?;
    assert_eq!(version.required_bytes(&p)?, before + 2 * 8192);
    version.preflight_space(&p)?;
    assert!(paths::space_required(&p, u64::MAX)
        .unwrap_err()
        .to_string()
        .contains("可用空间不足"));
    preview.items[0].exists = false;
    assert!(restore::apply(&p, &version, &preview, &[0]).is_err());
    assert_eq!(fs::read(&file)?, b"updated");
    assert!(fs::metadata(&file)?.permissions().readonly());
    preview.items[0].exists = true;
    let saved = restore::apply(&p, &version, &preview, &[0])?;
    let original = saved.join("Data/SpaceNotes/current.md");
    assert_eq!(fs::read(&original)?, b"updated");
    assert_eq!(fs::read(&file)?, b"example");
    for path in [file, original, unrelated] {
        assert!(fs::metadata(path)?.permissions().readonly());
    }
    assert!(!saved.with_file_name("previous").try_exists()?);
    for child in fs::read_dir(p.join("Data"))? {
        let name = child?.file_name();
        assert!(name == "SpaceNotes" || name == "SpaceData");
    }
    Ok(())
}

#[test]
fn selected_notes_and_settings_exclude_runtime_state() -> Result<()> {
    let p = profile()?;
    fs::create_dir_all(p.join("Runtime"))?;
    let lock = restore::editor_locks(&p, Notes)?;
    assert!(space_storage::notes_lock(&p).is_err());
    assert!(p.join("Runtime/SpaceNotes.lock").is_file());
    let notes = p.join("Data/SpaceNotes");
    fs::write(notes.join("another.md"), "before")?;
    backup(&p, false)?;
    let (v, preview) = browse(&p, Notes)?;
    assert_eq!(preview.items.len(), 2);
    assert_eq!(preview.items[1].detail, "example");
    fs::write(notes.join("current.md"), "updated")?;
    fs::write(notes.join("another.md"), "untouched")?;
    assert!(restore::apply(&p, &v, &preview, &[]).is_err());
    let saved = restore::apply(&p, &v, &preview, &[1])?;
    assert_eq!(
        fs::read(saved.join("Data/SpaceNotes/current.md"))?,
        b"updated"
    );
    assert_eq!(fs::read(notes.join("current.md"))?, b"example");
    assert_eq!(fs::read(notes.join("another.md"))?, b"untouched");
    assert_eq!(
        fs::read(notes.join("Deleted/not-here.md"))?,
        b"deleted-only"
    );
    drop(lock);
    let (v, preview) = browse(&p, Settings)?;
    let current = bundle::load(&p)?;
    let mut changed = current.clone();
    let launcher = "SpaceKeys/launcher.json";
    changed.insert(
        launcher.into(),
        br#"{"Pins":[],"History":["today"]}"#.to_vec(),
    );
    changed.insert("SpaceNotes/SnippetStyle.json".into(), b"{}".to_vec());
    changed.insert(bundle::POLICY.into(), b"{}".to_vec());
    bundle::restore(&p, &current, &changed)?;
    restore::apply(&p, &v, &preview, &[])?;
    let after = bundle::load(&p)?;
    let panel: serde_json::Value = serde_json::from_slice(&after[launcher])?;
    assert_eq!(panel["Pins"][0], "wenxia:5");
    assert_eq!(panel["History"][0], "today");
    assert_eq!(after["SpaceNotes/SnippetStyle.json"], b"{}");
    assert!(!after.contains_key(bundle::POLICY));
    assert!(bundle::restore(&p, &changed, &current).is_err());
    Ok(())
}

#[test]
fn damaged_live_launcher_does_not_block_restoring_verified_preferences() -> Result<()> {
    let p = profile()?;
    backup(&p, false)?;
    let (version, preview) = browse(&p, Settings)?;
    let key = "SpaceKeys/launcher.json";
    for bad in ["{", "[]", r#"{"History":[],"History":["duplicate"]}"#] {
        let before = bundle::load(&p)?;
        let mut broken = before.clone();
        broken.insert(key.into(), bad.as_bytes().to_vec());
        bundle::restore(&p, &before, &broken)?;
        let saved = restore::apply(&p, &version, &preview, &[])?;
        assert_eq!(bundle::load(&saved)?[key], bad.as_bytes());
        let panel: serde_json::Value = serde_json::from_slice(&bundle::load(&p)?[key])?;
        assert_eq!(panel["Pins"][0], "wenxia:5");
        assert!(TRANSIENT.iter().all(|field| panel.get(*field).is_none()));
        assert!(preferences(&broken).is_err());
    }
    Ok(())
}

#[test]
fn wenxia_rebuilds_missing_archive_or_upgrades_v1_and_publishes_current_labels() -> Result<()> {
    for legacy in [false, true] {
        let p = profile()?;
        backup(&p, false)?;
        let (version, preview) = browse(&p, Wenxia)?;
        let file = clipboard::source(&p)?;
        // Model a cleanly detached database separately from an orphaned WAL.
        db::open(&file, true, false)?.execute_batch("PRAGMA journal_mode=DELETE;")?;
        fs::rename(&file, p.join("old-clip"))?;
        config::write(&p.join(space_core::clip::LABEL_INDEX), b"[]")?;
        if legacy {
            // v1 predates the one-time import of the separate phrase library.
            // Its pinned label already owns the ID used in the newer backup.
            fs::write(
                p.join("Data/SpaceNotes/Snippets.json"),
                br#"{"tags":["earlier"],"tag_ids":[5],"rows":[{"text":"preserve","tags":["earlier"],"star":true}]}"#,
            )?;
            let db = db::open(&file, true, true)?;
            db.execute_batch(include_str!("../clip.sql"))?;
            db.execute_batch("INSERT INTO items(id,digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent)
                VALUES(9,X'01',0,'test',0,'x','',0,0,2,X'',11);
                INSERT INTO formats VALUES(9,0,'text',X'7800');
                INSERT INTO finder(rowid,body) VALUES(9,'x');
                INSERT INTO slots VALUES(3,9);")?;
        } else {
            let journal = file.with_file_name(format!("{}-wal", clipboard::NAME));
            fs::write(&journal, b"pending")?;
            assert!(restore::apply(&p, &version, &preview, &[0]).is_err());
            assert!(!file.exists() && fs::read(&journal)? == b"pending");
            fs::remove_file(&journal)?;
        }
        let mut invalid = version.preview(&p)?;
        invalid.items[0].id = -1;
        assert!(restore::apply(&p, &version, &invalid, &[0]).is_err());
        assert_eq!(file.exists(), legacy);
        if legacy {
            let db = db::open(&file, false, false)?;
            assert_eq!(
                db.query_row("PRAGMA user_version", [], |r| r.get::<_, u8>(0))?,
                1
            );
        }
        assert_eq!(bundle::load(&p)?["SpaceClipTags.json"], b"[]");
        restore::apply(&p, &version, &preview, &[0])?;
        let db = db::open(&file, false, false)?;
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u8>(0))?,
            3
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM favorite_meta", [], |r| r
                .get::<_, usize>(0))?,
            1 + usize::from(legacy)
        );
        assert!(db
            .prepare("SELECT 1 FROM collection_origin WHERE source='SpaceNotes'")?
            .exists([])?);
        assert_eq!(db.prepare("SELECT 1 FROM slots JOIN items ON items.id=slots.item WHERE position=3 AND items.id=9 AND recent=11")?.exists([])?, legacy);
        let tags: Vec<space_core::snippets::Tag> =
            serde_json::from_slice(&bundle::load(&p)?["SpaceClipTags.json"])?;
        assert!(tags
            .iter()
            .any(|tag| (tag.id == 5) != legacy && tag.name == "favorite-label" && tag.count == 1));
        if legacy {
            assert!(tags
                .iter()
                .any(|tag| tag.id == 5 && tag.name == "earlier" && tag.count == 1));
        }
        assert_eq!(
            tags.len(),
            space_core::snippets::BUILTINS.len() + 1 + usize::from(legacy)
        );
    }
    Ok(())
}

#[test]
fn merge_favorites_preserves_newer_phrase_history_slots_and_formats() -> Result<()> {
    let p = profile()?;
    backup(&p, false)?;
    let (v, preview) = browse(&p, Wenxia)?;
    assert_eq!(preview.items.len(), 2);
    assert_eq!(preview.items[0].title, "favorite-only");
    let file = clipboard::source(&p)?;
    db::open(&file, true, false)?.execute_batch(
        "UPDATE finder SET body='updated' WHERE rowid=3;
        UPDATE formats SET bytes=x'75706461746564' WHERE item=3;
        UPDATE items SET bytes=7,title='updated' WHERE id=3;
        DELETE FROM favorite_labels;
        DELETE FROM favorite_meta WHERE item=4; UPDATE items SET starred=0 WHERE id=4;",
    )?;
    restore::apply(&p, &v, &preview, &[0])?;
    restore::apply(&p, &v, &preview, &[0, 1])?;
    let db = db::open(&file, false, false)?;
    for sql in [
        "SELECT count(*)=5 FROM items",
        "SELECT count(*)=1 FROM finder WHERE rowid=3 AND body='updated'",
        "SELECT count(*)=1 FROM items WHERE id=4 AND starred=1 AND recent=2",
        "SELECT count(*)=1 FROM formats WHERE item=4 AND length(bytes)=730000",
        "SELECT count(*)=1 FROM favorite_links f JOIN favorite_labels l ON l.id=f.label WHERE f.item>4 AND l.id=5 AND l.name='favorite-label'",
        "SELECT group_concat(item)='2,4,2' FROM (SELECT item FROM slots ORDER BY position)",
        "SELECT count(*)=1 FROM members WHERE item=1 AND tag=55",
    ] {assert!(db.query_row(sql,[],|r|r.get::<_,bool>(0))?,"{sql}")}
    Ok(())
}

#[test]
fn unreadable_manifest_does_not_hide_other_stats_versions() -> Result<()> {
    let p = profile()?;
    let data = p.join("Data/SpaceData");
    crate::devices::init_host(&data)?;
    let valid = crate::maintenance::backup(&p, &data)?;
    let original = browse(&p, Stats)?.0.header.token;
    let broken = |n| -> Result<PathBuf> {
        let dir = p.join(format!("Backups/2030010{n}-125912-123456700"));
        fs::create_dir_all(&dir)?;
        Ok(dir.join("manifest.json"))
    };
    fs::write(broken(1)?, [b' '; 8193])?;
    fs::write(broken(2)?, b"{")?;
    fs::write(broken(3)?, b"{}")?;
    let _missing = broken(4)?;
    use std::os::windows::fs::OpenOptionsExt;
    let _busy = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(broken(5)?)?;
    let mut malformed: serde_json::Value =
        serde_json::from_slice(&fs::read(valid.join("manifest.json"))?)?;
    malformed["words"] = serde_json::Value::String("x".repeat(64));
    fs::write(broken(6)?, serde_json::to_vec(&malformed)?)?;
    malformed["words"] = serde_json::Value::Null;
    malformed["main"] = serde_json::Value::String("ABC".into());
    fs::write(broken(7)?, serde_json::to_vec(&malformed)?)?;
    let versions = restore::versions_for(&p, Stats)?;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].header.token, original);
    versions[0].preview(&p)?;
    fs::rename(valid, p.join("retired"))?;
    assert!(restore::versions_for(&p, Stats).is_err());
    Ok(())
}

#[test]
fn whole_statistics_validates_hash_and_identity_and_keeps_clipboard() -> Result<()> {
    let p = profile()?;
    let data = p.join("Data/SpaceData");
    crate::devices::init_host(&data)?;
    let main = data.join("SpaceData.db");
    let snapshot = crate::maintenance::backup(&p, &data)?;
    let (v, preview) = browse(&p, Stats)?;
    assert!(preview.summary.contains("没有词频库"));
    db::open(&main, true, false)?
        .execute_batch("INSERT INTO app_state VALUES('after_backup','yes')")?;
    let words = crate::words::file(&data)?;
    fs::create_dir_all(words.parent().unwrap())?;
    fs::write(&words, b"later")?;
    let clip = clipboard::source(&p)?;
    let hash = crate::maintenance::digest(&clip)?;
    let saved = restore::apply(&p, &v, &preview, &[])?;
    assert_eq!(
        fs::read(crate::words::file(&saved.join("Data/SpaceData"))?)?,
        b"later"
    );
    assert!(!words.exists());
    assert!(!db::open(&main, false, false)?
        .prepare("SELECT 1 FROM app_state WHERE key='after_backup'")?
        .exists([])?);
    assert_eq!(crate::maintenance::digest(&clip)?, hash);
    let before = crate::maintenance::digest(&main)?;
    fs::write(snapshot.join("SpaceData.db"), b"invalid")?;
    assert!(restore::apply(&p, &v, &preview, &[]).is_err());
    let other = profile()?;
    let foreign = other.join("Data/SpaceData");
    crate::devices::init_host(&foreign)?;
    crate::maintenance::backup(&p, &foreign)?;
    let (v, preview) = browse(&p, Stats)?;
    assert!(restore::apply(&p, &v, &preview, &[])
        .unwrap_err()
        .to_string()
        .contains("其他设备"));
    assert_eq!(crate::maintenance::digest(&main)?, before);
    Ok(())
}

#[test]
fn a_rotated_version_cannot_restore_another_document() -> Result<()> {
    let p = profile()?;
    backup(&p, false)?;
    let (v, preview) = browse(&p, Notes)?;
    let path = p.join("Data/SpaceNotes/current.md");
    for n in 1..=4 {
        fs::write(&path, format!("new document {n}"))?;
        backup(&p, false)?;
    }
    assert!(v.preview(&p).is_err());
    assert!(restore::apply(&p, &v, &preview, &[0]).is_err());
    assert_eq!(fs::read(&path)?, b"new document 4");
    Ok(())
}

#[test]
fn statistics_and_word_counts_return_together() -> Result<()> {
    let p = profile()?;
    let data = p.join("Data/SpaceData");
    crate::devices::init_host(&data)?;
    let words = crate::words::file(&data)?;
    fs::create_dir_all(words.parent().unwrap())?;
    db::open(&words, true, true)?.execute_batch(
        "CREATE TABLE daily_words(day TEXT,word TEXT,hits INTEGER);
        INSERT INTO daily_words VALUES('2026-12-22','example',7);
        PRAGMA user_version=1; PRAGMA application_id=0x4a4c5743;",
    )?;
    crate::maintenance::backup(&p, &data)?;
    db::open(&words, true, false)?.execute_batch("UPDATE daily_words SET hits=14")?;
    let (v, preview) = browse(&p, Stats)?;
    assert!(preview.summary.contains("包含词频库"));
    let saved = restore::apply(&p, &v, &preview, &[])?;
    for (folder, hits) in [(&p, 7), (&saved, 14)] {
        let db = db::open(
            &crate::words::file(&folder.join("Data/SpaceData"))?,
            false,
            false,
        )?;
        assert_eq!(
            db.query_row("SELECT hits FROM daily_words", [], |r| r.get::<_, i32>(0))?,
            hits
        );
    }
    Ok(())
}
