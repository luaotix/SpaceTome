use super::*;
use space_storage::protection::Scope;

fn update(a: &mut Archive, change: Edit) -> Result<i64> {
    let (Reply::Saved(id), _) = a.apply(Command::Update(change), vec![])? else {
        panic!("missing update confirmation")
    };
    Ok(id)
}

fn phrase(a: &mut Archive, text: &str, labels: &[u32]) -> Result<i64> {
    update(
        a,
        Edit::Phrase {
            id: 0,
            text: text.into(),
            labels: labels.into(),
        },
    )
}

fn ids(a: &Archive, shelf: Shelf) -> Result<Vec<i64>> {
    Archive::ordered_ids(
        &a.db,
        &Query {
            shelf,
            ..Default::default()
        },
    )
}

fn names(a: &Archive) -> Result<Vec<String>> {
    Ok(collection::labels(&a.db)?
        .into_iter()
        .map(|l| l.1)
        .collect())
}

fn drag(a: &mut Archive, shelf: Shelf, id: i64, target: i64, after: bool) -> Result<()> {
    a.apply(
        Command::Update(Edit::Reorder {
            view: Query {
                shelf,
                ..Default::default()
            },
            ids: vec![id],
            target,
            after,
        }),
        vec![],
    )?;
    Ok(())
}

#[test]
fn each_group_has_its_own_order_independent_of_stars_and_edits() -> Result<()> {
    let mut a = Archive::new(Connection::open_in_memory()?)?;
    let left = update(&mut a, Edit::Label(0, "A".into()))? as u32;
    let right = update(&mut a, Edit::Label(0, "B".into()))? as u32;
    let both = [left, right];
    let pinned = phrase(&mut a, "starred", &both)?;
    let first = phrase(&mut a, "first", &both)?;
    let second = phrase(&mut a, "second", &both)?;
    update(&mut a, Edit::Mark(pinned, true))?;
    let original = [pinned, second, first];
    assert_eq!(ids(&a, Shelf::Label(left))?, original);
    drag(&mut a, Shelf::Label(left), first, pinned, false)?;
    assert_eq!(ids(&a, Shelf::Label(left))?, [first, pinned, second]);
    assert_eq!(ids(&a, Shelf::Label(right))?, original);
    assert_eq!(ids(&a, Shelf::Favorites)?, original);
    assert_eq!(ids(&a, Shelf::Important)?, [pinned]);
    update(&mut a, Edit::Mark(second, true))?;
    update(
        &mut a,
        Edit::Phrase {
            id: first,
            text: "renamed".into(),
            labels: both.into(),
        },
    )?;
    assert_eq!(ids(&a, Shelf::Label(left))?, [first, pinned, second]);
    assert_eq!(ids(&a, Shelf::Label(right))?, [second, pinned, first]);
    drag(&mut a, Shelf::Important, pinned, second, false)?;
    assert_eq!(ids(&a, Shelf::Important)?, [pinned, second]);
    update(&mut a, Edit::Mark(second, false))?;
    update(&mut a, Edit::Mark(second, true))?;
    assert_eq!(ids(&a, Shelf::Important)?, [second, pinned]);
    update(&mut a, Edit::Tag(pinned, left, false))?;
    assert_eq!(ids(&a, Shelf::Label(left))?, [first, second]);
    update(&mut a, Edit::Tag(pinned, left, true))?;
    assert_eq!(ids(&a, Shelf::Label(left))?, [pinned, first, second]);
    let added = phrase(&mut a, "new", &both)?;
    assert_eq!(ids(&a, Shelf::Label(left))?, [added, pinned, first, second]);
    assert_eq!(
        ids(&a, Shelf::Label(right))?,
        [second, pinned, added, first]
    );
    update(&mut a, Edit::DropLabel(left))?;
    assert!(!a
        .db
        .prepare("SELECT 1 FROM favorite_order WHERE shelf=?")?
        .exists([left])?);
    assert_eq!(
        ids(&a, Shelf::Label(right))?,
        [second, pinned, added, first]
    );
    Ok(())
}

#[test]
fn shared_captures_keep_history_shortcuts_slot_and_original_formats() -> Result<()> {
    let mut a = Archive::new(Connection::open_in_memory()?)?;
    let group = update(&mut a, Edit::Label(0, "工作".into()))? as u32;
    let mut captured = Vec::new();
    for ch in b'A'..=b'C' {
        let id = a.capture(
            Entry {
                body: char::from(ch).to_string(),
                source: "fixture".into(),
                ..Default::default()
            },
            &[ch; 32],
            0,
            vec![("CF_UNICODETEXT".into(), vec![ch, 0, 0, 0])],
            HistoryPolicy::default(),
        )?;
        update(&mut a, Edit::Collect(vec![id], Shelf::Label(group)))?;
        captured.push(id);
    }
    let [first, second, third] = captured[..] else {
        panic!()
    };
    update(&mut a, Edit::Slot(3, first))?;
    drag(&mut a, Shelf::Label(group), first, third, false)?;
    drag(&mut a, Shelf::Favorites, third, first, true)?;
    assert_eq!(ids(&a, Shelf::Label(group))?, [first, third, second]);
    assert_eq!(ids(&a, Shelf::Favorites)?, [second, first, third]);
    for (rank, id) in [(1, third), (2, second), (3, first)] {
        assert_eq!(a.pick(Pick::Rank(rank))?, Some(id));
    }
    drag(&mut a, Shelf::History, first, third, false)?;
    assert_eq!(a.pick(Pick::Rank(1))?, Some(first));
    assert_eq!(ids(&a, Shelf::Favorites)?, [second, first, third]);
    assert_eq!(a.pick(Pick::Slot(3))?, Some(first));
    assert_eq!(a.read(Pick::Slot(3))?.1, a.read(Pick::Rank(1))?.1);
    Ok(())
}

#[test]
fn filtered_drag_only_permutes_visible_positions_and_keeps_selection_order() -> Result<()> {
    let mut a = Archive::new(Connection::open_in_memory()?)?;
    let mut all = Vec::new();
    for i in 0..120 {
        let kind = if i % 2 == 0 { "hidden" } else { "match" };
        all.push(phrase(&mut a, &format!("{kind} {i}"), &[])?);
    }
    all.reverse();
    let view = Query {
        shelf: Shelf::Untagged,
        term: "match".into(),
        offset: 48,
        ..Default::default()
    };
    let (x, y, anchor) = (all[0], all[6], all[114]);
    let (reply, _) = a.apply(
        Command::Update(Edit::Reorder {
            view: view.clone(),
            ids: vec![y, x],
            target: anchor,
            after: true,
        }),
        vec![],
    )?;
    assert!(matches!(reply,Reply::Reordered{first,position:56} if first==x));
    let mut expected: Vec<_> = all
        .iter()
        .step_by(2)
        .copied()
        .filter(|i| ![x, y].contains(i))
        .collect();
    expected.splice(56..56, [x, y]);
    assert_eq!(Archive::ordered_ids(&a.db, &view)?, expected);
    let (Reply::Selected(range), _) = a.selection(view.clone(), Some((y, anchor)))? else {
        panic!()
    };
    assert_eq!(range, [anchor, x, y]);
    let (Reply::Page(page), _) = a.list(view)? else {
        panic!()
    };
    let page_ids: Vec<_> = page.items.iter().map(|i| i.id).collect();
    assert_eq!(page_ids, expected[48..]);
    assert_eq!(ids(&a, Shelf::Favorites)?, all);
    let ordered = ids(&a, Shelf::Untagged)?;
    assert!(ordered
        .iter()
        .skip(1)
        .step_by(2)
        .eq(all.iter().skip(1).step_by(2)));
    let group = update(&mut a, Edit::Label(0, "assign".into()))? as u32;
    update(&mut a, Edit::Tag(y, group, true))?;
    update(&mut a, Edit::Tag(y, group, false))?;
    assert_eq!(ids(&a, Shelf::Untagged)?[0], y);
    Ok(())
}

#[test]
fn stale_invalid_and_failed_drops_do_not_freeze_the_default_order() -> Result<()> {
    let mut a = Archive::new(Connection::open_in_memory()?)?;
    let one = phrase(&mut a, "one", &[])?;
    let two = phrase(&mut a, "two", &[])?;
    drag(&mut a, Shelf::Favorites, one, two, true)?;
    for (id, target) in [(one, one), (one, 999), (999, two)] {
        assert!(drag(&mut a, Shelf::Favorites, id, target, false).is_err());
    }
    a.db.execute_batch(
        "CREATE TEMP TRIGGER interrupt_order BEFORE INSERT ON favorite_order
        WHEN NEW.position=2 BEGIN SELECT RAISE(ABORT,'interrupted drop'); END;",
    )?;
    assert!(drag(&mut a, Shelf::Favorites, one, two, false).is_err());
    assert!(!a.db.prepare("SELECT 1 FROM favorite_order")?.exists([])?);
    update(&mut a, Edit::Mark(one, true))?;
    assert_eq!(ids(&a, Shelf::Favorites)?, [one, two]);
    Ok(())
}

#[test]
fn existing_v3_labels_reopen_in_dragged_order_with_identical_ids() -> Result<()> {
    let path = crate::test_output::root().join(crate::random_id()?);
    let db = Connection::open(&path)?;
    db.execute_batch(include_str!("../../clip.sql"))?;
    db.execute_batch(include_str!("../collection.sql"))?;
    db.execute_batch(include_str!("../slots.sql"))?;
    let custom = collection::label(&db, 0, "写作")? as u32;
    collection::ensure_builtin_labels(&db)?;
    assert!(!present(&db)?);
    let mut a = Archive::new(db)?;
    assert_eq!(names(&a)?, ["提示词", "通用", "网址", "写作"]);
    let list = collection::labels(&a.db)?;
    let (prompts, web) = (list[0].0, list[2].0);
    update(
        &mut a,
        Edit::ReorderLabel {
            id: custom,
            target: prompts,
            after: false,
        },
    )?;
    update(
        &mut a,
        Edit::ReorderLabel {
            id: prompts,
            target: web,
            after: true,
        },
    )?;
    update(&mut a, Edit::Label(0, "末尾".into()))?;
    let one = phrase(&mut a, "one", &[custom])?;
    let two = phrase(&mut a, "two", &[custom])?;
    drag(&mut a, Shelf::Label(custom), one, two, false)?;
    drop(a);
    let mut a = Archive::new(Connection::open(&path)?)?;
    collection::ensure_builtin_labels(&a.db)?;
    assert_eq!(names(&a)?, ["写作", "通用", "网址", "提示词", "末尾"]);
    assert_eq!(collection::labels(&a.db)?[0].0, custom);
    assert_eq!(ids(&a, Shelf::Label(custom))?, [one, two]);
    assert!(update(&mut a, Edit::DropLabel(prompts)).is_err());
    assert!(update(&mut a, Edit::Label(web, "改名".into())).is_err());
    assert!(update(
        &mut a,
        Edit::ReorderLabel {
            id: custom,
            target: 0,
            after: true
        }
    )
    .is_err());
    assert_eq!(collection::labels(&a.db)?[3].0, prompts);
    Ok(())
}

#[test]
fn backup_tracks_only_the_right_shelf_and_merge_remaps_selected_rows() -> Result<()> {
    let root = crate::test_output::root().join(crate::random_id()?);
    let stage = root.join("stage");
    let target = root.join("target");
    for base in [&stage, &target] {
        fs::create_dir_all(base.join("Data/SpaceData"))?;
        fs::create_dir_all(base.join("Config"))?;
    }
    let src = root.join(backup::NAME);
    let mut a = Archive::new(Connection::open(&src)?)?;
    collection::ensure_builtin_labels(&a.db)?;
    let prompts = collection::labels(&a.db)?[0].0;
    let group = update(&mut a, Edit::Label(0, "书摘".into()))? as u32;
    let first = phrase(&mut a, "first", &[group])?;
    let second = phrase(&mut a, "second", &[group])?;
    let third = phrase(&mut a, "third", &[group])?;
    update(&mut a, Edit::Mark(first, true))?;
    update(&mut a, Edit::Slot(3, first))?;
    let before =
        backup::project(&src, &root.join("before.db"), Scope::Wenxia, None, None)?.unwrap();
    let history =
        backup::project(&src, &root.join("history.db"), Scope::History, None, None)?.unwrap();
    update(
        &mut a,
        Edit::ReorderLabel {
            id: group,
            target: prompts,
            after: false,
        },
    )?;
    let groups = backup::project(
        &src,
        &root.join("groups.db"),
        Scope::Wenxia,
        None,
        Some(&before),
    )?
    .unwrap();
    drag(&mut a, Shelf::Label(group), second, first, false)?;
    drag(&mut a, Shelf::Favorites, third, first, false)?;
    let saved = backup::source(&stage)?;
    let latest = backup::project(&src, &saved, Scope::Wenxia, None, Some(&groups))?.unwrap();
    let unused = root.join("unused.db");
    for (scope, stamp) in [(Scope::History, history), (Scope::Wenxia, latest)] {
        assert!(backup::project(&src, &unused, scope, None, Some(&stamp))?.is_none());
        assert!(!unused.exists());
    }
    let saved = Connection::open(saved)?;
    backup::verify(&saved, Scope::Wenxia)?;
    let order = preview_order(&saved)?;
    let titles = |db: &Connection, sql: &str| -> Result<Vec<String>> {
        let mut query = db.prepare(sql)?;
        let rows = query
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    };
    assert_eq!(
        titles(
            &saved,
            &format!(
                "SELECT title FROM items JOIN favorite_meta m ON m.item=items.id ORDER BY {order}"
            )
        )?,
        ["third", "first", "second"]
    );
    drop(saved);
    // The selected subset has different IDs in an empty library.
    restore::merge(&target, &stage, &[first, second])?;
    let current = backup::source(&target)?;
    let mut restored = Archive::new(Connection::open(&current)?)?;
    assert_eq!(names(&restored)?, ["书摘", "提示词", "通用", "网址"]);
    let get = |a: &Archive, shelf: Shelf| -> Result<Vec<String>> {
        let (Reply::Page(page), _) = a.list(Query {
            shelf,
            ..Default::default()
        })?
        else {
            panic!()
        };
        Ok(page.items.into_iter().map(|i| i.title).collect())
    };
    assert_eq!(get(&restored, Shelf::Label(group))?, ["second", "first"]);
    assert_eq!(get(&restored, Shelf::Favorites)?, ["first", "second"]);
    assert_eq!(get(&restored, Shelf::Important)?, ["first"]);
    assert!(ids(&restored, Shelf::Slots)?.is_empty());
    // Merging again cannot overwrite an intervening local arrangement.
    let local = ids(&restored, Shelf::Label(group))?;
    drag(
        &mut restored,
        Shelf::Label(group),
        local[1],
        local[0],
        false,
    )?;
    let web = collection::labels(&restored.db)?[3].0;
    update(
        &mut restored,
        Edit::ReorderLabel {
            id: web,
            target: group,
            after: false,
        },
    )?;
    drop(restored);
    restore::merge(&target, &stage, &[third, first, second])?;
    let a = Archive::new(Connection::open(current)?)?;
    assert_eq!(names(&a)?, ["网址", "书摘", "提示词", "通用"]);
    assert_eq!(get(&a, Shelf::Label(group))?, ["third", "first", "second"]);
    assert_eq!(get(&a, Shelf::Important)?, ["first"]);
    Ok(())
}
