//! Optional extension of the v3 library. Names and receipts are not content
//! and must never become clipboard formats or change the capture digest.
use super::*;

pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS attachments(
    item INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
    details TEXT NOT NULL CHECK(length(details)<=8192))";

pub fn present(db: &Connection) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='attachments'")?
        .exists([])?)
}

pub fn read(db: &Connection, id: i64) -> Result<Option<Box<Attachment>>> {
    let raw: Option<String> = db
        .prepare_cached("SELECT details FROM attachments WHERE item=?")?
        .query_row([id], |r| r.get(0))
        .optional()?;
    Ok(raw.map(|v| serde_json::from_str(&v)).transpose()?)
}

// Only automatic captions may follow the original filename. A title a
// user assigned independently must survive both recapture and restoration.
fn follow_name(db: &Connection, id: i64, former: &str, name: &str) -> Result<()> {
    if !name.is_empty() && name != former {
        db.execute(
            "UPDATE items SET title=?1 WHERE id=?2 AND
             (title='' OR title=?3 OR title='图片  '||width||' × '||height)",
            params![name, id, former],
        )?;
    }
    Ok(())
}

pub fn save(
    db: &Connection,
    id: i64,
    e: &Entry,
    existing: bool,
    primary: Option<&str>,
) -> Result<()> {
    let Some(mut details) = e.attachment.as_deref().cloned() else {
        return Ok(());
    };
    match &mut details {
        Attachment::Image(info) => {
            ensure!(
                e.kind == Kind::Image
                    && info.name.len() <= 1024
                    && info.format.len() <= 32
                    && info.position < MAX_FORMATS
                    && info.size <= MAX_CONTENT
            );
            if existing {
                // Matching digests do not require matching format order.
                let previous = read(db, id)?;
                let former = if let Some(Attachment::Image(old)) = previous.as_deref() {
                    info.captured = old.captured;
                    if info.name.is_empty() {
                        // Without the original filename an otherwise identical
                        // offer might rank a PNG substitute ahead of the named
                        // source. Keep its encoding, position and checksum too.
                        if old.animated || !info.animated {
                            return Ok(());
                        }
                        info.name.clone_from(&old.name);
                    }
                    old.name.clone()
                } else {
                    let (time, title): (i64, String) =
                        db.query_row("SELECT stamp,title FROM items WHERE id=?", [id], |r| {
                            Ok((r.get(0)?, r.get(1)?))
                        })?;
                    info.captured = time;
                    let prior = if named_image(&title) {
                        title
                    } else {
                        String::new()
                    };
                    if info.name.is_empty() {
                        info.name.clone_from(&prior);
                    }
                    prior
                };
                info.position = position(db, id, primary.context("缺少主要图片格式")?)?;
                follow_name(db, id, &former, &info.name)?;
            }
        }
        Attachment::Files(_) => ensure!(e.kind == Kind::Files),
    }
    store(db, id, &details)
}

/// Never rewrite a library just to display a preview. An explicit copy,
/// however, is about to replace the last timestamp available on a v3 row.
pub fn remember_legacy(db: &Connection, id: i64, mut info: ImageInfo) -> Result<()> {
    if read(db, id)?.is_some() {
        return Ok(());
    }
    ensure!(
        info.position < MAX_FORMATS
            && info.size <= MAX_CONTENT
            && info.format.len() <= 32
            && info.name.len() <= 1024
    );
    info.captured = db.query_row(
        "SELECT stamp FROM items WHERE id=?1 AND kind=3 AND EXISTS
        (SELECT 1 FROM formats WHERE item=?1 AND position=?2)",
        params![id, info.position],
        |row| row.get(0),
    )?;
    store(db, id, &Attachment::Image(info))
}

fn store(db: &Connection, id: i64, details: &Attachment) -> Result<()> {
    db.execute("INSERT INTO attachments(item,details) VALUES(?,?) ON CONFLICT(item) DO UPDATE SET details=excluded.details",
        params![id, serde_json::to_string(&details)?])?;
    Ok(())
}

pub fn duplicate(db: &Connection, from: i64, to: i64) -> Result<()> {
    db.execute(
        "INSERT INTO attachments SELECT ?,details FROM attachments WHERE item=?",
        params![to, from],
    )?;
    Ok(())
}

fn named_image(title: &str) -> bool {
    !title.contains(['/', '\\', ':'])
        && Path::new(title)
            .extension()
            .and_then(|n| n.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpg"
                        | "jpeg"
                        | "jfif"
                        | "png"
                        | "apng"
                        | "webp"
                        | "gif"
                        | "bmp"
                        | "ico"
                        | "avif"
                        | "tif"
                        | "tiff"
                )
            })
}

fn position(db: &Connection, id: i64, primary: &str) -> Result<usize> {
    let mut q = db.prepare_cached("SELECT name,position FROM formats WHERE item=?")?;
    let mut rows = q.query([id])?;
    while let Some(row) = rows.next()? {
        if packed::format_name(&row.get::<_, String>(0)?) == primary {
            return Ok(row.get(1)?);
        }
    }
    anyhow::bail!("剪藏图片格式已改变")
}

/// Recovery can match an existing row by order-independent content digest.
/// Keep newer local names and the saved primary position of the destination.
pub fn restore(src: &Connection, old: i64, db: &Connection, id: i64, matched: bool) -> Result<()> {
    let Some(mut incoming) = read(src, old)? else {
        return Ok(());
    };
    if matched {
        if matches!(incoming.as_ref(),Attachment::Image(i) if i.position==0) {
            let mut query = src.prepare_cached(
                "SELECT position,name FROM formats WHERE item=? AND position>0 ORDER BY position",
            )?;
            let mut rows = query.query([old])?;
            while let Some(row) = rows.next()? {
                let pos = row.get::<_, usize>(0)?;
                ensure!(pos < MAX_FORMATS);
                packed::supplement(db, id, &row.get::<_, String>(1)?, || {
                    let bytes=src.query_row("SELECT bytes FROM formats WHERE item=? AND position=? AND length(bytes)<=?",params![old,pos,MAX_CONTENT],|row|row.get::<_,Vec<u8>>(0))?;
                    Ok(std::borrow::Cow::Owned(bytes))
                })?;
            }
        }
        match (incoming.as_mut(), read(db, id)?.as_deref()) {
            (Attachment::Image(image), Some(Attachment::Image(local))) => {
                let earlier = image.captured.min(local.captured);
                if !local.name.is_empty() {
                    image.name.clone_from(&local.name);
                }
                let name = std::mem::take(&mut image.name);
                *image = ImageInfo {
                    captured: earlier,
                    name,
                    ..local.clone()
                };
            }
            (Attachment::Image(image), None) => {
                let primary: String = src.query_row(
                    "SELECT name FROM formats WHERE item=? AND position=?",
                    params![old, image.position],
                    |row| row.get(0),
                )?;
                image.position = position(db, id, packed::format_name(&primary))?;
                let (stamp, title): (i64, String) =
                    db.query_row("SELECT stamp,title FROM items WHERE id=?", [id], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })?;
                image.captured = image.captured.min(stamp);
                if named_image(&title) {
                    image.name = title;
                }
            }
            (Attachment::Files(_), None) => {}
            _ => return Ok(()),
        }
        if let Attachment::Image(info) = incoming.as_ref() {
            follow_name(db, id, "", &info.name)?;
        }
    }
    store(db, id, &incoming)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use space_storage::protection::Scope;

    fn sample(name: &str, stamp: i64, reverse: bool) -> (Entry, Parts) {
        // Large repeated blocks exercise transparent storage compression.
        let mut parts = vec![
            ("image/webp".to_owned(), vec![0x33; 16384]),
            ("PNG".into(), vec![0x44; 4096]),
        ];
        let image = ImageInfo {
            name: name.into(),
            captured: stamp,
            format: "WebP".into(),
            animated: true,
            position: usize::from(reverse),
            size: parts[0].1.len(),
            checksum: Sha256::digest(&parts[0].1).into(),
        };
        if reverse {
            parts.reverse();
        }
        (
            Entry {
                kind: Kind::Image,
                title: name.into(),
                source: "浏览器".into(),
                stamp,
                width: 40,
                height: 35,
                attachment: Some(Box::new(Attachment::Image(image))),
                ..Default::default()
            },
            parts,
        )
    }
    #[test]
    fn malformed_image_metadata_does_not_hide_neighbors_or_bypass_validation() -> Result<()> {
        let mut archive = Archive::new(Connection::open_in_memory()?)?;
        let (bad, parts) = sample("损坏.webp", 11, false);
        let broken = archive.save(bad, &[1; 32], 0, parts)?;
        let (good, parts) = sample("正常.webp", 12, false);
        let sound = archive.save(good, &[2; 32], 0, parts.clone())?;
        archive
            .db
            .execute("UPDATE attachments SET details='{' WHERE item=?", [broken])?;
        let (Reply::Page(page), _) = archive.list(Query::default())? else {
            panic!()
        };
        assert_eq!(page.items.len(), 2);
        assert!(page
            .items
            .iter()
            .any(|e| e.id == sound && e.image().is_some()));
        assert_eq!(archive.read(Pick::Id(sound))?.1, parts);
        let (reply, bytes) = archive.read(Pick::Id(broken))?;
        assert!(matches!(reply, Reply::ImageUnreadable) && bytes.is_empty());
        assert!(read(&archive.db, broken).is_err());
        Ok(())
    }

    #[test]
    fn richer_file_offer_fills_missing_encodings_without_replacing_the_original() -> Result<()> {
        let (offer, mut parts) = sample("截图.webp", 20, false);
        parts[0].0 = "WEBP".into();
        parts[1].0 = "image/png".into();
        let mut src = Archive::new(Connection::open_in_memory()?)?;
        let original = src.save(offer.clone(), &[8; 32], 0, parts.clone())?;
        for merge in [false, true] {
            let mut dest = Archive::new(Connection::open_in_memory()?)?;
            let (first, _) = sample("原件.webp", 10, false);
            let id = dest.save(first.clone(), &[8; 32], 0, parts[..1].to_vec())?;
            for _ in 0..2 {
                if merge {
                    restore(&src.db, original, &dest.db, id, true)?;
                } else {
                    assert_eq!(dest.save(offer.clone(), &[8; 32], 0, parts.clone())?, id);
                }
            }
            assert_eq!(dest.save(first, &[8; 32], 0, parts[..1].to_vec())?, id);
            let (Reply::Item(item), data) = dest.read(Pick::Id(id))? else {
                panic!()
            };
            assert_eq!(data.len(), 2, "restore={merge}");
            assert_eq!(data, parts);
            assert_eq!(item.image().unwrap().captured, 10);
            let (bill,stored):(i64,i64)=dest.db.query_row("SELECT i.bytes,sum(length(f.bytes)) FROM items i JOIN formats f ON i.id=f.item WHERE i.id=?",[id],|r|Ok((r.get(0)?,r.get(1)?)))?;
            assert_eq!(bill, stored);
            assert!(bill < 4096);
        }
        Ok(())
    }

    #[test]
    fn repeat_and_merge_update_automatic_titles_but_preserve_user_titles() -> Result<()> {
        let mut archive = Archive::new(Connection::open_in_memory()?)?;
        let (backup, raw) = sample("备份.webp", 8, false);
        let from = archive.save(backup, &[7; 32], 0, raw)?;
        for (old_title, legacy, incoming, expected) in [
            ("旧图.webp", true, true, "新图.webp"),
            ("我喜欢的照片", true, true, "我喜欢的照片"),
            ("图片  40 × 35", true, false, "备份.webp"),
            ("图片  40 × 35", false, false, "备份.webp"),
            ("我喜欢的照片", false, false, "我喜欢的照片"),
        ] {
            let mut dest = Archive::new(Connection::open_in_memory()?)?;
            let (mut entry, parts) = sample("", 10, false);
            entry.title = old_title.into();
            if legacy {
                entry.attachment = None;
            }
            let id = dest.save(entry, &[7; 32], 0, parts)?;
            if incoming {
                let (new, parts) = sample("新图.webp", 12, true);
                assert_eq!(dest.save(new, &[7; 32], 0, parts)?, id);
            } else {
                restore(&archive.db, from, &dest.db, id, true)?;
            }
            let item = dest.meta(id)?;
            assert_eq!(item.title, expected);
            assert_eq!(
                item.image().unwrap().name,
                if incoming {
                    "新图.webp"
                } else {
                    "备份.webp"
                }
            );
            if expected.ends_with(".webp") {
                let (Reply::Page(page), _) = dest.list(Query {
                    term: expected.into(),
                    ..Default::default()
                })?
                else {
                    panic!()
                };
                assert_eq!(page.items[0].id, id);
            }
        }
        Ok(())
    }

    #[test]
    fn first_direct_copy_of_legacy_image_keeps_original_date() -> Result<()> {
        for deduplicate in [true, false] {
            let mut archive = Archive::new(Connection::open_in_memory()?)?;
            let (mut entry, raw) = sample("旧图.webp", 11, false);
            let info = entry.image().unwrap().clone();
            entry.attachment = None;
            let id = archive.save(entry, &[1; 32], 0, raw.clone())?;
            let _ = archive.read(Pick::Id(id))?;
            assert!(read(&archive.db, id)?.is_none());
            let policy = HistoryPolicy {
                deduplicate,
                ..Default::default()
            };
            let (Reply::Saved(assigned), _) = archive.apply(
                Command::Update(Edit::CopiedLegacyImage(id, policy, Box::new(info.clone()))),
                vec![],
            )?
            else {
                panic!()
            };
            let target = if deduplicate { id } else { assigned };
            assert_eq!(archive.meta(id)?.image(), Some(&info));
            let meta = archive.meta(target)?;
            assert!(meta.stamp > info.captured);
            assert_eq!(meta.image(), Some(&info));
            assert_eq!(archive.read(Pick::Id(target))?.1, raw);
        }
        Ok(())
    }

    #[test]
    fn corrupt_packed_image_never_returns_partial_data() -> Result<()> {
        let mut archive = Archive::new(Connection::open_in_memory()?)?;
        let (entry, raw) = sample("损坏.webp", 11, false);
        let id = archive.save(entry, &[1; 32], 0, raw)?;
        archive.db.execute(
            "UPDATE formats SET bytes=zeroblob(4) WHERE item=? AND position=0",
            [id],
        )?;
        let (result, parts) = archive.read(Pick::Id(id))?;
        assert!(matches!(result, Reply::ImageUnreadable));
        assert!(parts.is_empty());
        Ok(())
    }

    #[test]
    fn unnamed_duplicate_keeps_the_encoding_selected_by_the_original_name() -> Result<()> {
        let mut archive = Archive::new(Connection::open_in_memory()?)?;
        let (mut entry, raw) = sample("原图.webp", 11, false);
        let Some(Attachment::Image(image)) = entry.attachment.as_deref_mut() else {
            panic!()
        };
        image.animated = false;
        let original = image.clone();
        let id = archive.save(entry, &[1; 32], 0, raw)?;
        let (mut duplicate, reversed) = sample("", 16, true);
        duplicate.attachment = Some(Box::new(Attachment::Image(ImageInfo {
            name: String::new(),
            captured: 16,
            format: "PNG".into(),
            animated: false,
            position: 0,
            size: reversed[0].1.len(),
            checksum: Sha256::digest(&reversed[0].1).into(),
        })));
        assert_eq!(archive.save(duplicate, &[1; 32], 0, reversed)?, id);
        assert_eq!(archive.meta(id)?.image(), Some(&original));
        Ok(())
    }

    #[test]
    fn repeated_capture_preserves_original_date_and_tracks_names_across_order_and_copies(
    ) -> Result<()> {
        let mut archive = Archive::new(Connection::open_in_memory()?)?;
        let (entry, raw) = sample("春天.webp", 11, false);
        let id = archive.save(entry, &[1; 32], 0, raw.clone())?;
        for (stamp, name, slot) in [(12, "夏天.webp", 0), (13, "", 0), (14, "", 3)] {
            let (e, parts) = sample(name, stamp, true);
            assert_eq!(archive.save(e, &[1; 32], slot, parts)?, id);
        }
        let (Reply::Item(e), bytes) = archive.read(Pick::Slot(3))? else {
            panic!()
        };
        let info = e.image().unwrap();
        assert_eq!(
            (info.captured, info.name.as_str(), info.position, e.stamp),
            (11, "夏天.webp", 0, 13)
        );
        assert_eq!(bytes, raw);
        assert_eq!(archive.card(id, None)?.1, vec![raw[0].clone()]);
        let policy = HistoryPolicy {
            deduplicate: false,
            ..Default::default()
        };
        let (Reply::Saved(copy), _) =
            archive.apply(Command::Update(Edit::Copied(id, policy)), vec![])?
        else {
            panic!()
        };
        assert_ne!(id, copy);
        assert_eq!(archive.meta(copy)?.image(), Some(info));
        archive.apply(
            Command::Update(Edit::Remove(vec![id, copy], Shelf::History)),
            vec![],
        )?;
        assert!(read(&archive.db, copy)?.is_none());
        assert!(read(&archive.db, id)?.is_some());
        archive.apply(Command::Update(Edit::Slot(3, 0)), vec![])?;
        assert!(read(&archive.db, id)?.is_none());
        Ok(())
    }

    #[test]
    fn optional_table_on_old_library_and_retained_file_summary() -> Result<()> {
        let mut old = Archive::new(Connection::open_in_memory()?)?;
        let (mut e, raw) = sample("原有名称.webp", 7, false);
        e.attachment = None;
        let id = old.save(e, &[5; 32], 0, raw.clone())?;
        old.db.execute_batch("DROP TABLE attachments")?;
        let mut archive = Archive::new(old.db)?;
        assert_eq!(archive.read(Pick::Id(id))?.1, raw);
        assert!(archive.meta(id)?.image().is_none());
        let (entry, reordered) = sample("", 10, true);
        assert_eq!(archive.save(entry, &[5; 32], 0, reordered)?, id);
        let e = archive.meta(id)?;
        let info = e.image().unwrap();
        assert_eq!(
            (info.captured, info.name.as_str(), info.position),
            (7, "原有名称.webp", 0)
        );
        let report = FileReport {
            saved: 20,
            skipped: 10,
            ..Default::default()
        };
        let files = archive.save(
            Entry {
                kind: Kind::Files,
                body: "fixture".into(),
                ..Default::default()
            },
            &[7; 32],
            0,
            vec![(FILE_PATHS.into(), vec![1, 0, 0, 0])],
        )?;
        archive.apply(
            Command::Update(Edit::FileReport(files, report.clone())),
            vec![],
        )?;
        assert_eq!(
            archive.meta(files)?.attachment.as_deref(),
            Some(&Attachment::Files(report))
        );
        Ok(())
    }

    #[test]
    fn protected_projections_and_recovery_preserve_primary_even_if_destination_order_differs(
    ) -> Result<()> {
        let root = crate::test_output::root().join(crate::random_id()?);
        let stage = root.join("stage");
        std::fs::create_dir_all(root.join("Config"))?;
        for p in [&root, &stage] {
            std::fs::create_dir_all(p.join("Data/SpaceData"))?;
        }
        let source = root.join("sample.db");
        let mut archive = Archive::new(Connection::open(&source)?)?;
        let (e, raw) = sample("备份.webp", 1, true);
        let id = archive.save(e, &[2; 32], 0, raw.clone())?;
        archive.apply(Command::Update(Edit::Star(id, true)), vec![])?;
        drop(archive);
        for (scope, file) in [
            (Scope::Wenxia, backup::source(&stage)?),
            (Scope::History, root.join("history.db")),
        ] {
            assert!(backup::project(&source, &file, scope, None, None)?.is_some());
            let projected = Connection::open(&file)?;
            backup::verify(&projected, scope)?;
            assert!(
                matches!(read(&projected,id)?.as_deref(),Some(Attachment::Image(info)) if info.position==1)
            );
        }
        let dest = backup::source(&root)?;
        let mut local = Archive::new(Connection::open(&dest)?)?;
        let (mut e, reordered) = sample("", 5, false);
        e.attachment = None;
        let matched = local.save(e, &[2; 32], 0, reordered.clone())?;
        drop(local);
        restore::merge(&root, &stage, &[id])?;
        let mut local = Archive::new(Connection::open(&dest)?)?;
        let (Reply::Item(item), bytes) = local.read(Pick::Id(matched))? else {
            panic!()
        };
        assert_eq!(bytes, reordered);
        let info = item.image().unwrap();
        assert_eq!(
            (info.captured, info.name.as_str(), info.position),
            (1, "备份.webp", 0)
        );
        let (e, parts) = sample("当前.webp", 6, true);
        local.save(e, &[2; 32], 0, parts)?;
        drop(local);
        restore::merge(&root, &stage, &[id])?;
        assert_eq!(
            Archive::new(Connection::open(&dest)?)?
                .meta(matched)?
                .image()
                .unwrap()
                .name,
            "当前.webp"
        );
        Ok(())
    }
}
