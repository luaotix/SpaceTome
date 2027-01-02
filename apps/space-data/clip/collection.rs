//! 收藏和历史共用内容表。手动短语没有历史排名。原文匣只作为一次性只读来源。
use super::*;
use serde::Deserialize;
use space_core::snippets::{builtin, Tag, BUILTINS};
use space_storage::config;
use std::collections::{HashMap, HashSet};

#[derive(Default, Deserialize)]
struct Library {
    tags: Vec<String>,
    #[serde(default)]
    tag_ids: Vec<u32>,
    rows: Vec<Phrase>,
}
#[derive(Deserialize)]
struct Phrase {
    text: String,
    tags: Vec<String>,
    star: bool,
}

pub(super) fn labels(db: &Connection) -> Result<Vec<(u32, String, usize)>> {
    let mut stmt = db.prepare_cached(
        "SELECT l.id,l.name,(SELECT count(*) FROM favorite_links WHERE label=l.id),o.position
         FROM favorite_labels l LEFT JOIN favorite_label_order o ON l.id=o.label
         ORDER BY o.position IS NULL,o.position,l.position",
    )?;
    let mut labels = Vec::new();
    let mut rows = stmt.query([])?;
    let mut ordered = false;
    while let Some(r) = rows.next()? {
        labels.push((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?));
        ordered |= r.get::<_, Option<i64>>(3)?.is_some();
    }
    if ordered {
        return Ok(labels);
    }
    // Preserve the previous default until a real drag overrides it.
    for (to, &(name, _)) in BUILTINS.iter().enumerate() {
        if let Some(from) = labels.iter().position(|v| v.1 == name) {
            if from > to {
                labels[to..=from].rotate_right(1);
            }
        }
    }
    Ok(labels)
}

fn next(db: &Connection) -> Result<i64> {
    Ok(db.query_row(
        "SELECT COALESCE(MAX(position),0)+1 FROM favorite_meta",
        [],
        |r| r.get(0),
    )?)
}

pub(super) fn star(db: &Connection, id: i64, on: bool) -> Result<()> {
    ensure!(db.execute("UPDATE items SET starred=?2 WHERE id=?1", params![id, on])? == 1);
    if on {
        db.execute(
            "INSERT OR IGNORE INTO favorite_meta(item,position) VALUES(?1,?2)",
            params![id, next(db)?],
        )?;
    } else {
        db.execute("DELETE FROM favorite_meta WHERE item=?1", [id])?;
    }
    Ok(())
}

fn title(text: &str) -> String {
    text.chars()
        .take(120)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect()
}

pub(super) fn phrase(db: &Connection, mut id: i64, text: &str, tags: &[u32]) -> Result<i64> {
    ensure!(!text.trim().is_empty() && text.len() <= MAX_TEXT && !text.contains('\0'));
    let bytes: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let title = title(text);
    if id == 0 {
        // A 16-byte random identity is disjoint from 32-byte capture digests.
        // Editing a phrase must never rewrite a copy or independent slot.
        db.execute(
            "INSERT INTO items(digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent,copies,starred)
             VALUES(randomblob(16),?1,'文匣',0,?2,'',0,0,?3,x'',0,0,1)",
            params![chrono::Utc::now().timestamp_millis(),title,bytes.len()])?;
        id = db.last_insert_rowid();
        db.execute(
            "INSERT INTO favorite_meta(item,manual,position) VALUES(?1,1,?2)",
            params![id, next(db)?],
        )?;
    } else {
        // Detach once on edit so slots still paste the exact original bytes.
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM slots WHERE item=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            db.execute("INSERT INTO items(digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent,copies)
                SELECT randomblob(16),stamp,source,kind,title,link,width,height,bytes,thumb,0,0 FROM items WHERE id=?",[id])?;
            let snapshot = db.last_insert_rowid();
            super::attachments::duplicate(db, id, snapshot)?;
            db.execute(
                "INSERT INTO finder(rowid,body) SELECT ?1,body FROM finder WHERE rowid=?2",
                params![snapshot, id],
            )?;
            db.execute(
                "INSERT INTO formats SELECT ?1,position,name,bytes FROM formats WHERE item=?2",
                params![snapshot, id],
            )?;
            db.execute(
                "UPDATE slots SET item=?1 WHERE item=?2",
                params![snapshot, id],
            )?;
        }
        ensure!(
            db.execute(
                "UPDATE items SET title=?2,bytes=?3,stamp=?4 WHERE id=?1 AND starred=1
             AND recent=0 AND id IN(SELECT item FROM favorite_meta WHERE manual=1)",
                params![
                    id,
                    title,
                    bytes.len(),
                    chrono::Utc::now().timestamp_millis()
                ]
            )? == 1
        );
        // Preserve manual positions when editing text or unrelated groups.
        // Only an actual membership removal should forget that group's rank.
        let current = db
            .prepare_cached("SELECT label FROM favorite_links WHERE item=?")?
            .query_map([id], |r| r.get::<_, u32>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for key in current {
            if !tags.contains(&key) {
                db.execute(
                    "DELETE FROM favorite_links WHERE item=? AND label=?",
                    params![id, key],
                )?;
            }
        }
        db.execute("DELETE FROM formats WHERE item=?", [id])?;
        db.execute("DELETE FROM finder WHERE rowid=?", [id])?;
    }
    db.execute(
        "INSERT INTO finder(rowid,body) VALUES(?1,?2)",
        params![id, text],
    )?;
    db.execute(
        "INSERT INTO formats VALUES(?1,0,'CF_UNICODETEXT',?2)",
        params![id, bytes],
    )?;
    for &key in tags {
        db.execute(
            "INSERT OR IGNORE INTO favorite_links VALUES(?1,?2)",
            params![id, key],
        )?;
    }
    Ok(id)
}

pub(super) fn ensure_custom(db: &Connection, id: u32) -> Result<()> {
    let name: String = db.query_row("SELECT name FROM favorite_labels WHERE id=?", [id], |r| {
        r.get(0)
    })?;
    ensure!(builtin(&name).is_none(), "内置文匣分组不能重命名或移除");
    Ok(())
}

pub(super) fn label(db: &Connection, id: u32, name: &str) -> Result<i64> {
    let name = name.trim();
    ensure!(!name.is_empty() && name.chars().count() <= 48 && !name.contains(['\0', '\r', '\n']));
    if id != 0 {
        ensure_custom(db, id)?;
        ensure!(
            db.execute(
                "UPDATE favorite_labels SET name=?2 WHERE id=?1",
                params![id, name]
            )? == 1
        );
        Ok(id.into())
    } else {
        let n: u32 = loop {
            let n = db.query_row("SELECT (random() & 4294967295)", [], |r| r.get::<_, u32>(0))?;
            if n != 0
                && !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM favorite_labels WHERE id=?)",
                    [n],
                    |r| r.get::<_, bool>(0),
                )?
            {
                break n;
            }
        };
        db.execute(
            "INSERT INTO favorite_labels(id,name,position)
             VALUES(?1,?2,(SELECT COALESCE(MAX(position),-1)+1 FROM favorite_labels))",
            params![n, name],
        )?;
        Ok(n.into())
    }
}

pub(super) fn legacy_library(root: &Path) -> Result<Option<Vec<u8>>> {
    Ok(config::read(&root.join("Data/SpaceNotes/Snippets.json"))?)
}

pub(super) fn ensure_builtin_labels(t: &Connection) -> Result<()> {
    for (name, _) in BUILTINS {
        if !t
            .prepare_cached("SELECT 1 FROM favorite_labels WHERE name=?")?
            .exists([name])?
        {
            label(t, 0, name)?;
        }
    }
    Ok(())
}

pub(super) fn publish_index(root: &Path, db: &Connection) -> Result<()> {
    let path = root.join(LABEL_INDEX);
    let data = labels(db)?
        .into_iter()
        .map(|(id, name, count)| Tag { id, name, count })
        .collect::<Vec<_>>();
    let bytes = serde_json::to_vec(&data)?;
    if config::read(&path)?.as_deref() != Some(bytes.as_slice()) {
        config::write(&path, &bytes)?;
    }
    Ok(())
}

impl Archive {
    pub(super) fn sync_collection(&mut self) {
        if let Some(root) = self.profile.clone() {
            self.import_failed = self
                .import_library(&root)
                .and_then(|_| self.merge_groups())
                .and_then(|_| self.ensure_builtins())
                .is_err();
            self.refresh_index();
        }
    }
    // Run after both sources of existing labels are imported. A matching
    // label keeps its original ID, links and saved appearance. Subsequent
    // opens make only indexed reads and never rewrite the rows.
    fn ensure_builtins(&mut self) -> Result<()> {
        let t = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Deferred)?;
        ensure_builtin_labels(&t)?;
        t.commit()?;
        Ok(())
    }

    // Keep all references to the original items, including ranks and slots.
    // A restored history-only v1/v2 backup can bring in more old groups later.
    fn merge_groups(&mut self) -> Result<()> {
        if !self.db.prepare("SELECT 1 FROM tags LIMIT 1")?.exists([])? {
            return Ok(());
        }
        let t = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let groups = t
            .prepare("SELECT id,name FROM tags ORDER BY id")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let start = next(&t)?;
        t.execute(
            "INSERT INTO favorite_meta(item,position)
             SELECT id,?1+row_number() OVER(ORDER BY recent,id) FROM items
             WHERE id IN(SELECT item FROM members) AND id NOT IN(SELECT item FROM favorite_meta)",
            [start],
        )?;
        t.execute(
            "UPDATE items SET starred=1 WHERE id IN(SELECT item FROM members)",
            [],
        )?;
        for (tag, name) in groups {
            let existing = t
                .query_row(
                    "SELECT id FROM favorite_labels WHERE name=?1 COLLATE NOCASE
                 ORDER BY name=?1 DESC,position LIMIT 1",
                    [&name],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            let key = match existing {
                Some(key) => key,
                None => label(&t, 0, &name)?,
            };
            t.execute(
                "INSERT OR IGNORE INTO favorite_links(item,label)
                 SELECT item,?2 FROM members WHERE tag=?1",
                params![tag, key],
            )?;
        }
        t.execute("DELETE FROM tags", [])?;
        t.commit()?;
        Ok(())
    }
    fn import_library(&mut self, root: &Path) -> Result<()> {
        if self.imported()? {
            return Ok(());
        }
        let raw = legacy_library(root)?;
        self.import_once(raw.as_deref())
    }
    fn imported(&self) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM collection_origin WHERE source='SpaceNotes')",
            [],
            |r| r.get(0),
        )?)
    }
    fn import_once(&mut self, raw: Option<&[u8]>) -> Result<()> {
        if self.imported()? {
            return Ok(());
        }
        let t = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        Self::import_phrases(&t, raw)?;
        t.commit()?;
        Ok(())
    }
    pub(super) fn import_phrases(t: &Connection, raw: Option<&[u8]>) -> Result<()> {
        let mut lib: Library = match raw {
            Some(data) => serde_json::from_slice(config::json_bytes(data))?,
            None => Library::default(),
        };
        if lib.tag_ids.is_empty() {
            lib.tag_ids = (1..=u32::try_from(lib.tags.len())?).collect();
        }
        ensure!(lib.tags.len() == lib.tag_ids.len());
        let mut by_name = HashMap::new();
        for (pos, (name, &id)) in lib.tags.iter().zip(&lib.tag_ids).enumerate() {
            ensure!(id != 0 && !name.trim().is_empty() && !name.contains('\0'));
            t.execute(
                "INSERT INTO favorite_labels(id,position,name) VALUES(?1,?2,?3)",
                params![id, pos, name],
            )?;
            by_name.insert(name, id);
        }
        // Reverse insertion preserves the order of the original library,
        // including duplicates with different labels.
        for row in lib.rows.iter().rev() {
            let tags = row
                .tags
                .iter()
                .map(|k| by_name.get(k).copied().context("标签编号缺失"))
                .collect::<Result<Vec<_>>>()?;
            let item = phrase(t, 0, &row.text, &tags)?;
            if row.star {
                t.execute("UPDATE favorite_meta SET important=1 WHERE item=?", [item])?;
            }
        }
        t.execute(
            "INSERT INTO collection_origin VALUES('SpaceNotes',?1,?2)",
            params![lib.rows.len(), lib.tags.len()],
        )?;
        Ok(())
    }
    pub(super) fn refresh_index(&mut self) {
        let Some(root) = self.profile.as_ref() else {
            return;
        };
        if self.import_failed {
            return;
        }
        self.index_failed = publish_index(root, &self.db).is_err();
    }
}

pub(super) fn collect(db: &Connection, ids: &[i64], target: &Shelf) -> Result<()> {
    ensure!(
        !ids.is_empty()
            && matches!(
                target,
                Shelf::Label(_) | Shelf::Favorites | Shelf::Important
            )
    );
    let mut position = next(db)?;
    let mut set = db.prepare_cached("UPDATE items SET starred=1 WHERE id=?")?;
    let mut add =
        db.prepare_cached("INSERT OR IGNORE INTO favorite_meta(item,position) VALUES(?1,?2)")?;
    let mut link =
        db.prepare_cached("INSERT OR IGNORE INTO favorite_links(item,label) VALUES(?1,?2)")?;
    for &id in ids.iter().rev() {
        ensure!(id > 0 && set.execute([id])? == 1);
        position += add.execute(params![id, position])? as i64;
        match target {
            Shelf::Label(key) => {
                link.execute(params![id, key])?;
            }
            Shelf::Important => {
                db.execute("UPDATE favorite_meta SET important=1 WHERE item=?", [id])?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn remove(db: &Connection, ids: &[i64], shelf: &Shelf) -> Result<()> {
    ensure!(!ids.is_empty());
    let mut seen = HashSet::new();
    for &id in ids {
        if !seen.insert(id) {
            continue;
        }
        ensure!(id > 0);
        if let Shelf::Label(key) = shelf {
            db.execute(
                "DELETE FROM favorite_links WHERE item=?1 AND label=?2",
                params![id, key],
            )?;
        } else if *shelf == Shelf::Important {
            db.execute("UPDATE favorite_meta SET important=0 WHERE item=?", [id])?;
        } else if shelf.collection() {
            star(db, id, false)?;
        } else if *shelf == Shelf::Slots {
            db.execute("DELETE FROM slots WHERE item=?", [id])?;
        } else if let Shelf::Group(g) = shelf {
            db.execute(
                "DELETE FROM members WHERE item=?1 AND tag=?2",
                params![id, g],
            )?;
        } else {
            db.execute("UPDATE items SET recent=0 WHERE id=?", [id])?;
            db.execute("DELETE FROM members WHERE item=?", [id])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(a: &Archive, shelf: Shelf) -> Page {
        let (Reply::Page(p), _) = a
            .list(Query {
                shelf,
                ..Default::default()
            })
            .unwrap()
        else {
            panic!()
        };
        p
    }
    fn update(a: &mut Archive, e: Edit) -> i64 {
        let (Reply::Saved(id), _) = a.apply(Command::Update(e), vec![]).unwrap() else {
            panic!()
        };
        id
    }
    #[test]
    fn a_star_changes_priority_in_all_groups_and_leaves_the_original_order_intact() {
        let mut a = Archive::new(Connection::open_in_memory().unwrap()).unwrap();
        let data = r#"{"tags":["A"],"rows":[{"text":"first","tags":["A"],"star":false},{"text":"second","tags":["A"],"star":false}]}"#;
        a.import_once(Some(data.as_bytes())).unwrap();
        let entries = view(&a, Shelf::Label(1)).items;
        let (first, second) = (entries[0].id, entries[1].id);
        for (on, top) in [(true, second), (false, first)] {
            update(&mut a, Edit::Mark(second, on));
            assert_eq!(view(&a, Shelf::Important).total, usize::from(on));
            for shelf in [Shelf::Favorites, Shelf::Label(1)] {
                let p = view(&a, shelf);
                assert_eq!(p.items.len(), 2);
                assert_eq!(p.items[0].id, top);
            }
        }
    }

    #[test]
    fn permanent_labels_adopt_existing_ids_and_never_reorder_saved_content() {
        let mut a = Archive::new(Connection::open_in_memory().unwrap()).unwrap();
        let sample = r#"{"tags":["随笔","网址","通用","草稿"],"tag_ids":[1,90,71,55],"rows":[{"text":"样例","tags":["通用","网址"],"star":true}]}"#;
        a.import_once(Some(sample.as_bytes())).unwrap();
        let saved = view(&a, Shelf::Favorites).items[0].clone();
        a.ensure_builtins().unwrap();
        let changes = a.db.total_changes();
        let labels = labels(&a.db).unwrap();
        assert_eq!(labels.len(), 5);
        assert_eq!(labels[0].1, "提示词");
        assert_eq!(labels[0].2, 0);
        assert_eq!(labels[1], (71, "通用".into(), 1));
        assert_eq!(labels[2], (90, "网址".into(), 1));
        assert_eq!(labels[3].0, 1);
        assert_eq!(labels[4].0, 55);
        a.ensure_builtins().unwrap();
        assert_eq!(changes, a.db.total_changes());
        for &(id, _, _) in &labels[..3] {
            for edit in [Edit::DropLabel(id), Edit::Label(id, "其他".into())] {
                assert!(a.apply(Command::Update(edit), vec![]).is_err());
            }
        }
        assert_eq!(view(&a, Shelf::History).labels, labels);
        let item = &view(&a, Shelf::Important).items[0];
        assert_eq!(item.id, saved.id);
        assert_eq!(item.labels, saved.labels);
        let shelf = Shelf::Label(labels[0].0);
        update(&mut a, Edit::Collect(vec![item.id], shelf.clone()));
        assert_eq!(view(&a, shelf.clone()).total, 1);
        update(&mut a, Edit::Remove(vec![item.id], shelf));
        update(&mut a, Edit::Label(1, "笔记".into()));
        update(&mut a, Edit::DropLabel(55));
        let page = view(&a, Shelf::Favorites);
        assert_eq!(&page.labels[..3], &labels[..3]);
        assert_eq!(page.labels[3], (1, "笔记".into(), 0));
        assert_eq!(page.items[0].labels, saved.labels);
    }

    #[test]
    fn migrates_v1_once_without_disturbing_history_or_slots() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../clip.sql")).unwrap();
        db.execute_batch("INSERT INTO items(digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent,starred)
            VALUES(x'AB',1,'test',0,'old','',0,0,4,x'',1,1);
            INSERT INTO slots VALUES(2,1); INSERT INTO finder(rowid,body) VALUES(1,'old');").unwrap();
        let mut a = Archive::new(db).unwrap();
        let bad = r#"{"tags":["临时"],"rows":[{"text":"x","tags":["缺失"],"star":false}]}"#;
        assert!(a.import_once(Some(bad.as_bytes())).is_err());
        assert!(labels(&a.db).unwrap().is_empty());
        assert!(!a.imported().unwrap());
        let fixture = r#"{"tags":["写作","常用"],"tag_ids":[4294967294,91],"rows":[{"text":"同文","tags":["写作","常用"],"star":true},{"text":"同文","tags":[],"star":false}]}"#;
        a.import_once(Some(fixture.as_bytes())).unwrap();
        let p = view(&a, Shelf::Favorites);
        assert_eq!(
            (p.history, p.stars, p.important, p.untagged, p.slots),
            (1, 3, 1, 2, vec![0, 1, 0])
        );
        assert!(p.items[0].manual && p.items[0].important && p.storage_bytes > 0);
        assert_eq!(p.items[0].labels, [91, 4294967294]);
        a.db.execute(
            "UPDATE items SET source='我的收藏' WHERE id=?",
            [p.items[0].id],
        )
        .unwrap();
        let (Reply::Page(phrases), _) = a
            .list(Query {
                shelf: Shelf::Favorites,
                source: Some("文匣".into()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(phrases.total, 2);
        assert!(phrases.items.iter().all(|item| item.source == "文匣"));
        assert_eq!(view(&a, Shelf::Label(91)).items[0].id, p.items[0].id);
        assert_eq!(view(&a, Shelf::Important).total, 1);
        assert_eq!(view(&a, Shelf::Untagged).total, 2);
        update(&mut a, Edit::Label(91, "已改名".into()));
        let (Reply::Page(found), _) = a
            .list(Query {
                term: "同文 已改名".into(),
                shelf: Shelf::Favorites,
                ..Default::default()
            })
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(found.total, 1);
        let id = p.items[0].id;
        update(&mut a, Edit::Slot(1, id));
        update(
            &mut a,
            Edit::Phrase {
                id,
                text: "第一行\r\n第二行".into(),
                labels: vec![91],
            },
        );
        let (Reply::Item(saved), _) = a.read(Pick::Slot(1)).unwrap() else {
            panic!()
        };
        assert_eq!(saved.body, "同文");
        assert_ne!(saved.id, id);
        update(&mut a, Edit::Remove(vec![1], Shelf::History));
        assert_eq!(view(&a, Shelf::Favorites).total, 3);
        update(&mut a, Edit::Remove(vec![id, 1], Shelf::Favorites));
        a.import_once(Some(fixture.as_bytes())).unwrap();
        assert_eq!(view(&a, Shelf::Favorites).total, 1);
        assert_eq!(a.pick(Pick::Slot(2)).unwrap(), Some(1));
        assert_eq!(a.pick(Pick::Id(id)).unwrap(), None);
    }
    #[test]
    fn legacy_groups_merge_once_and_rollback_keeps_both_memberships() {
        let mut a = Archive::new(Connection::open_in_memory().unwrap()).unwrap();
        a.import_once(Some(br#"{"tags":["Draft"],"tag_ids":[57],"rows":[]}"#))
            .unwrap();
        let id = super::super::tests::save(&mut a, 71, 0);
        update(&mut a, Edit::Slot(1, id));
        for name in ["draft", "空组", "第二组"] {
            update(&mut a, Edit::Create(name.into()));
        }
        for g in [1, 3] {
            update(&mut a, Edit::Group(id, g, true));
        }
        a.db.execute_batch("CREATE TRIGGER failed BEFORE INSERT ON favorite_links BEGIN SELECT RAISE(ABORT,'stop'); END").unwrap();
        assert!(a.merge_groups().is_err());
        assert_eq!(view(&a, Shelf::History).groups.len(), 3);
        assert_eq!(view(&a, Shelf::Favorites).total, 0);
        a.db.execute_batch("DROP TRIGGER failed").unwrap();
        a.merge_groups().unwrap();
        a.merge_groups().unwrap();
        let p = view(&a, Shelf::History);
        assert_eq!(p.items[0].rank, 1);
        assert_eq!(p.slots[0], id);
        assert!(p.groups.is_empty());
        assert_eq!(p.labels.len(), 3);
        assert_eq!(p.labels[0], (57, "Draft".into(), 1));
        assert_eq!(p.labels[1].2, 0);
        assert_eq!(p.items[0].labels.len(), 2);
        update(&mut a, Edit::Remove(vec![id], Shelf::Label(57)));
        assert_eq!(view(&a, Shelf::Favorites).total, 1);
        assert_eq!(view(&a, Shelf::Label(57)).total, 0);
        assert!(a
            .apply(
                Command::Update(Edit::Collect(vec![99, id], Shelf::Label(57))),
                vec![]
            )
            .is_err());
        assert_eq!(view(&a, Shelf::Label(57)).total, 0);
        update(&mut a, Edit::Collect(vec![id], Shelf::Important));
        assert_eq!(view(&a, Shelf::Important).total, 1);
        assert_eq!(view(&a, Shelf::History).items[0].rank, 1);
    }
    #[test]
    fn create_group_and_collect_selection_are_atomic() {
        let mut a = Archive::new(Connection::open_in_memory().unwrap()).unwrap();
        a.import_once(None).unwrap();
        let first = super::super::tests::save(&mut a, 61, 0);
        let second = super::super::tests::save(&mut a, 62, 0);
        let create = |ids| Edit::CollectNew(ids, "两条摘录".into());
        assert!(a
            .apply(Command::Update(create(vec![99, first])), vec![])
            .is_err());
        assert!(view(&a, Shelf::History).labels.is_empty());
        assert_eq!(view(&a, Shelf::Favorites).total, 0);
        let group = update(&mut a, create(vec![first, second])) as u32;
        assert_eq!(view(&a, Shelf::Label(group)).total, 2);
        assert_eq!(
            view(&a, Shelf::History).labels,
            vec![(group, "两条摘录".into(), 2)]
        );
        assert_eq!(view(&a, Shelf::History).total, 2);
    }
    #[test]
    fn cross_page_selection_and_rollback_on_invalid_item() {
        let mut a = Archive::new(Connection::open_in_memory().unwrap()).unwrap();
        a.import_once(Some(br#"{"tags":["old"],"rows":[]}"#))
            .unwrap();
        for n in 1..=60 {
            update(
                &mut a,
                Edit::Phrase {
                    id: 0,
                    text: n.to_string(),
                    labels: vec![1],
                },
            );
        }
        let q = Query {
            shelf: Shelf::Label(1),
            kind: Some(Kind::Text),
            offset: 48,
            ..Default::default()
        };
        let (Reply::Selected(ids), _) = a.selection(q, Some((2, 56))).unwrap() else {
            panic!()
        };
        assert_eq!(ids, (2..=56).rev().collect::<Vec<i64>>());
        assert!(a
            .apply(
                Command::Update(Edit::Remove(vec![2, -1], Shelf::Favorites)),
                vec![]
            )
            .is_err());
        assert_eq!(view(&a, Shelf::Label(1)).total, 60);
        update(&mut a, Edit::Remove(ids, Shelf::Favorites));
        assert_eq!(view(&a, Shelf::Label(1)).total, 5);
        update(&mut a, Edit::DropLabel(1));
        assert_eq!(view(&a, Shelf::Untagged).total, 5);
    }
}
