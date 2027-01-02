//! One authenticated local client at a time. Clipboard data has its own file,
//! connection and queue. Never block activity writes or expose it to Jilu HTTP.
use crate::paths;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, types::Value, Connection, OptionalExtension};
use space_core::clip::*;
use space_transport as ipc;
use std::{
    fs,
    os::windows::io::AsHandle,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::AsyncReadExt;

pub async fn serve(
    profile: PathBuf,
    mut stop: tokio::sync::watch::Receiver<bool>,
    maintenance: retention::Maintenance,
    store: crate::db::Store,
) {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    let host = space_storage::install::Module::SpaceTome.companion(&me);
    let mut listener = ipc::Listener::new(&profile, ipc::Pipe::SpaceClip);
    loop {
        let mut pipe = tokio::select! {
            _=stop.changed()=>break,
            pipe=listener.accept()=>pipe,
        };
        if space_platform::pipe::verify_client(pipe.as_handle(), &host).is_err() {
            continue;
        }
        let _active = maintenance.foreground_request();
        let read = tokio::time::timeout(Duration::from_secs(10), ipc::clip_read(&mut pipe));
        let raw = tokio::select! {
            _=stop.changed()=>break,
            result=read=>match result{Ok(Ok(raw))=>raw,_=>continue},
        };
        let root = profile.clone();
        let writer = maintenance.clone();
        let reply = tokio::task::spawn_blocking(move || -> Result<Option<Vec<u8>>> {
            let (cmd, parts) = decode::<Command>(&raw)?;
            drop(raw);
            if matches!(cmd, Command::Today) {
                return Ok(None);
            }
            let (answer, blobs) = writer.apply(&root, cmd, parts)?;
            encode(&answer, &blobs).map(Some)
        })
        .await;
        let answer = match reply {
            Ok(Ok(Some(data))) => Ok(data),
            Ok(Ok(None)) => store
                .read(crate::clipboard_stats::today)
                .await
                .and_then(|r| encode(&r, &vec![])),
            Ok(Err(e)) => Err(e),
            Err(_) => continue,
        };
        let buf = answer.unwrap_or_else(|_| encode(&Reply::Failed, &vec![]).unwrap_or_default());
        let _ = tokio::time::timeout(Duration::from_secs(8), async {
            ipc::clip_write(&mut pipe, &buf).await?;
            pipe.read_u8().await?;
            Ok::<_, anyhow::Error>(())
        })
        .await;
    }
}

mod attachments;
pub(crate) mod backup;
mod collection;
mod history;
pub(crate) mod ordering;
mod packed;
pub(crate) mod restore;
pub(crate) mod retention;

// The current page holds at most PAGE excerpts. History bodies are immutable
// (ids are AUTOINCREMENT). Never cache editable phrases or persist excerpts.
#[derive(Clone)]
struct Excerpt {
    text: String,
    characters: usize,
    paths: usize,
}
struct Archive {
    excerpts: std::cell::RefCell<std::collections::BTreeMap<i64, Excerpt>>,
    db: Connection,
    profile: Option<PathBuf>,
    import_failed: bool,
    index_failed: bool,
}
impl Archive {
    fn open(profile: &Path) -> Result<Self> {
        let dir = paths::at(profile, &["Data", "SpaceData"])?;
        let file = paths::database(&dir, "SpaceData.Clipboard.db")?;
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let path = dir.join(format!("SpaceData.Clipboard.db{suffix}"));
            if fs::symlink_metadata(&path).is_ok() {
                space_platform::check_file(&path)?;
            }
        }
        if !file.try_exists()? && space_storage::bundle::active(profile)? {
            ensure!(
                space_storage::config::read(&profile.join(LABEL_INDEX))?.is_none(),
                "剪藏原库缺失，已停止新建，请检查备份"
            );
        }
        let mut archive = Self::new(Connection::open(file)?)?;
        archive.profile = Some(profile.to_owned());
        archive.sync_collection();
        Ok(archive)
    }
    fn schema_version(db: &Connection) -> Result<i64> {
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(
            matches!(version, 1..=3)
                || (version == 0
                    && db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r
                        .get::<_, i64>(0))?
                        == 0),
            "剪藏数据库版本不匹配"
        );
        Ok(version)
    }
    fn upgrade(t: &rusqlite::Transaction<'_>, version: i64) -> Result<()> {
        if version == 0 {
            t.execute_batch(include_str!("clip.sql"))?;
        }
        if version < 2 {
            t.execute_batch(include_str!("clip/collection.sql"))?;
        }
        if version < 3 {
            t.execute_batch(include_str!("clip/slots.sql"))?;
        }
        t.execute_batch(include_str!("clip/ordering.sql"))?;
        t.execute_batch(attachments::SCHEMA)?;
        Ok(())
    }
    fn new(mut db: Connection) -> Result<Self> {
        // Reserve the writer before any read in save/update. A deferred
        // read cannot reliably upgrade while a cleanup batch commits in WAL.
        // Allow one large item to finish, within the client's 12 s deadline.
        db.busy_timeout(Duration::from_secs(8))?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;",
        )?;
        let version = Self::schema_version(&db)?;
        if version < 3 || !ordering::present(&db)? || !attachments::present(&db)? {
            let t = db.transaction()?;
            Self::upgrade(&t, version)?;
            t.commit()?;
        }
        let _: String = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        Ok(Self {
            excerpts: Default::default(),
            db,
            profile: None,
            import_failed: false,
            index_failed: false,
        })
    }
    fn apply(&mut self, cmd: Command, parts: Parts) -> Result<(Reply, Parts)> {
        match cmd {
            Command::Today | Command::ReloadLimits | Command::Storage => {
                anyhow::bail!("清理设置由服务处理")
            }
            Command::Save {
                entry,
                digest,
                slot,
                policy,
            } => Ok((
                Reply::Saved(self.capture(entry, &digest, slot, parts, policy)?),
                vec![],
            )),
            Command::Read(pick) => self.read(pick),
            Command::Card(id) => self.card(id, None),
            Command::CardImage(id, position) => self.card(id, Some(position)),
            Command::List(q) => {
                if self.import_failed && q.shelf.collection() {
                    self.sync_collection();
                } else if self.index_failed {
                    self.refresh_index();
                }
                self.list(q)
            }
            Command::Selection(q, ends) => self.selection(q, ends),
            Command::Update(edit) => {
                let collection = matches!(
                    &edit,
                    Edit::Label(..)
                        | Edit::ReorderLabel { .. }
                        | Edit::DropLabel(_)
                        | Edit::Phrase { .. }
                        | Edit::Tag(..)
                        | Edit::Collect(..)
                        | Edit::CollectNew(..)
                        | Edit::Star(..)
                        | Edit::Mark(..)
                ) || matches!(&edit,Edit::Remove(_,s) if s.collection())
                    || matches!(&edit,Edit::Reorder{view,..} if view.shelf.collection());
                ensure!(!self.import_failed || !collection, "旧文匣读取失败");
                let t = self
                    .db
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                let mut result = 0;
                let purge = matches!(
                    edit,
                    Edit::Slot(..)
                        | Edit::Remove(..)
                        | Edit::Star(_, false)
                        | Edit::Group(_, _, false)
                        | Edit::DropGroup(_)
                );
                match edit {
                    Edit::Star(id, on) => collection::star(&t, id, on)?,
                    Edit::CollectNew(ids, name) => {
                        result = collection::label(&t, 0, &name)?;
                        collection::collect(&t, &ids, &Shelf::Label(result.try_into()?))?;
                    }
                    Edit::Collect(ids, target) => collection::collect(&t, &ids, &target)?,
                    Edit::Remove(ids, shelf) => collection::remove(&t, &ids, &shelf)?,
                    Edit::Used(id) => Self::used(&t, &[id])?,
                    Edit::CopiedLegacyImage(id, policy, info) => {
                        attachments::remember_legacy(&t, id, *info)?;
                        Self::used(&t, &[id])?;
                        result = history::copied(&t, id, policy)?;
                    }
                    Edit::Copied(id, policy) => {
                        Self::used(&t, &[id])?;
                        result = history::copied(&t, id, policy)?;
                    }
                    Edit::Promote(id) => {
                        history::promote(&t, id)?;
                        result = id;
                    }
                    Edit::Reorder {
                        view,
                        ids,
                        target,
                        after,
                    } => {
                        let reply = if view.shelf.collection() {
                            ordering::reorder(&t, &view, &ids, target, after)?
                        } else {
                            history::reorder(&t, &view, &ids, target, after)?
                        };
                        t.commit()?;
                        return Ok((reply, vec![]));
                    }
                    Edit::UsedMany(ids) => Self::used(&t, &ids)?,
                    Edit::Mark(id, on) => {
                        ensure!(
                            t.execute(
                                "UPDATE favorite_meta SET important=?2 WHERE item=?1",
                                params![id, on]
                            )? == 1
                        );
                    }
                    Edit::ReorderLabel { id, target, after } => {
                        ordering::labels(&t, id, target, after)?
                    }
                    Edit::Label(id, name) => result = collection::label(&t, id, &name)?,
                    Edit::DropLabel(id) => {
                        collection::ensure_custom(&t, id)?;
                        t.execute("DELETE FROM favorite_labels WHERE id=?", [id])?;
                    }
                    Edit::Tag(id, key, on) => {
                        if on {
                            t.execute(
                                "INSERT OR IGNORE INTO favorite_links VALUES(?1,?2)",
                                params![id, key],
                            )?;
                        } else {
                            t.execute(
                                "DELETE FROM favorite_links WHERE item=?1 AND label=?2",
                                params![id, key],
                            )?;
                        }
                    }
                    Edit::Phrase { id, text, labels } => {
                        result = collection::phrase(&t, id, &text, &labels)?
                    }
                    Edit::FileReport(id, report) => {
                        ensure!(t
                            .prepare_cached("SELECT 1 FROM formats WHERE item=? AND name=?")?
                            .exists(params![id, FILE_PATHS])?);
                        t.execute("INSERT INTO attachments VALUES(?,?) ON CONFLICT(item) DO UPDATE SET details=excluded.details",
                            params![id,serde_json::to_string(&Attachment::Files(report))?])?;
                    }
                    Edit::Rename(id, s) => {
                        let s = s.trim();
                        ensure!(!s.is_empty() && s.chars().count() <= 120);
                        t.execute("UPDATE items SET title=?2 WHERE id=?1", params![id, s])?;
                    }
                    Edit::Group(id, group, add) => {
                        if add {
                            t.execute(
                                "INSERT OR IGNORE INTO members(item,tag) VALUES(?1,?2)",
                                params![id, group],
                            )?;
                        } else {
                            t.execute(
                                "DELETE FROM members WHERE item=?1 AND tag=?2",
                                params![id, group],
                            )?;
                        }
                    }
                    Edit::Create(s) => {
                        let s = s.trim();
                        ensure!(!s.is_empty() && s.chars().count() <= 36);
                        t.execute("INSERT INTO tags(name) VALUES(?)", [s])?;
                        result = t.last_insert_rowid();
                    }
                    Edit::DropGroup(id) => {
                        t.execute("DELETE FROM tags WHERE id=?", [id])?;
                    }
                    Edit::Slot(slot, id) => Self::assign(&t, slot, id)?,
                }
                // Slot-only copies live exactly as long as their final reference.
                if purge {
                    Self::purge(&t)?
                }
                t.commit()?;
                if collection {
                    self.refresh_index();
                }
                Ok((Reply::Saved(result), vec![]))
            }
        }
    }
    fn used(t: &Connection, ids: &[i64]) -> Result<()> {
        let mut stmt = t.prepare(
            "UPDATE items SET uses=uses+1,last_use=unixepoch('subsec')*1000 WHERE id=?1",
        )?;
        for id in ids {
            stmt.execute([id])?;
        }
        Ok(())
    }
    fn assign(t: &Connection, slot: u8, id: i64) -> Result<()> {
        ensure!(slot != 0);
        t.execute("DELETE FROM slots WHERE position=?", [slot])?;
        if id != 0 {
            t.execute(
                "INSERT INTO slots(position,item) VALUES(?1,?2)",
                params![slot, id],
            )?;
        }
        Ok(())
    }
    fn purge(t: &Connection) -> Result<()> {
        let mut stmt=t.prepare("SELECT id FROM items WHERE recent=0 AND starred=0 AND id NOT IN(SELECT item FROM slots) AND id NOT IN(SELECT item FROM members)")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            t.execute("DELETE FROM finder WHERE rowid=?", [id])?;
            t.execute("DELETE FROM items WHERE id=?", [id])?;
        }
        Ok(())
    }
    #[cfg(test)]
    fn save(&mut self, e: Entry, digest: &[u8; 32], slot: u8, parts: Parts) -> Result<i64> {
        self.capture(e, digest, slot, parts, HistoryPolicy::default())
    }
    fn capture(
        &mut self,
        e: Entry,
        digest: &[u8; 32],
        slot: u8,
        mut parts: Parts,
        policy: HistoryPolicy,
    ) -> Result<i64> {
        ensure!(
            e.body.len() <= MAX_TEXT
                && e.source.len() <= 1024
                && e.title.len() <= 1024
                && e.link.len() <= 32768
        );
        let thumb = if parts.first().is_some_and(|x| x.0 == "@thumb") {
            parts.remove(0).1
        } else {
            vec![]
        };
        ensure!(thumb.len() <= MAX_THUMB && !parts.is_empty() && parts.len() <= MAX_FORMATS);
        let raw_size: usize = parts.iter().map(|v| v.1.len()).sum();
        ensure!(raw_size > 0 && raw_size <= MAX_CONTENT);
        // File lists are searchable text in the existing v2 schema. The format
        // marker distinguishes them from manually copied path strings.
        let files = parts.iter().any(|(n, _)| n == FILE_PATHS);
        ensure!(files == (e.kind == Kind::Files) && (!files || parts.len() == 1));
        let stored_kind = if files { Kind::Text } else { e.kind };
        let primary = e
            .image()
            .map(|info| {
                let (name, bytes) = parts.get(info.position).context("图片位置无效")?;
                ensure!(bytes.len() == info.size);
                Ok::<_, anyhow::Error>(name.clone())
            })
            .transpose()?;
        if e.kind == Kind::Image {
            packed::compress(&mut parts);
        }
        let size: usize = parts.iter().map(|v| v.1.len()).sum();
        let t = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let separate = slot == 0 && !policy.deduplicate;
        let existing = if separate {
            None
        } else {
            history::matching(&t, digest)?
        };
        let recent = if slot == 0 {
            t.query_row("SELECT coalesce(max(recent),0)+1 FROM items", [], |r| {
                r.get::<_, i64>(0)
            })?
        } else {
            0
        };
        // An ownerless browser flush is not a user copy, even with duplicates enabled.
        if slot == 0 && e.source == "未知来源" && history::is_echo(&t, digest, recent - 1)? {
            return Ok(0);
        }
        let id = if let Some(id) = existing {
            attachments::save(&t, id, &e, true, primary.as_deref())?;
            if e.image().is_some_and(|info| info.position == 0) {
                for (name, data) in parts.iter().skip(1) {
                    packed::supplement(&t, id, name, || Ok(std::borrow::Cow::Borrowed(data)))?;
                }
            }
            if slot == 0 {
                t.execute(
                    "UPDATE items SET recent=CASE WHEN ?5 OR recent=0 THEN ?1 ELSE recent END,
                     stamp=?2,source=?3,copies=copies+1 WHERE id=?4",
                    params![recent, e.stamp, e.source, id, policy.promote_on_copy],
                )?;
            }
            id
        } else {
            t.execute("INSERT INTO items(digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent)
                VALUES(CASE WHEN ?12 THEN CAST(?1||randomblob(16) AS BLOB) ELSE ?1 END,
                    ?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![digest,e.stamp,e.source,stored_kind as u8,e.title,e.link,e.width,e.height,size,thumb,recent,separate])?;
            let id = t.last_insert_rowid();
            attachments::save(&t, id, &e, false, primary.as_deref())?;
            t.execute(
                "INSERT INTO finder(rowid,body) VALUES(?1,?2)",
                params![id, e.body],
            )?;
            for (index, (name, data)) in parts.into_iter().enumerate() {
                ensure!(!name.is_empty() && !name.contains('\0') && !data.is_empty());
                t.execute(
                    "INSERT INTO formats(item,position,name,bytes) VALUES(?1,?2,?3,?4)",
                    params![id, index, name, data],
                )?;
            }
            id
        };
        if slot > 0 {
            Self::assign(&t, slot, id)?;
            Self::purge(&t)?;
        }
        t.commit()?;
        Ok(id)
    }
    fn pick(&self, pick: Pick) -> Result<Option<i64>> {
        let (sql, id) = match pick {
            Pick::Id(id) => ("SELECT id FROM items WHERE id=?", id),
            Pick::Rank(n @ 1..=10) => (
                "SELECT id FROM items WHERE recent>0 ORDER BY recent DESC LIMIT 1 OFFSET ?",
                i64::from(n) - 1,
            ),
            Pick::Slot(n @ 1..=u8::MAX) => {
                ("SELECT item FROM slots WHERE position=?", i64::from(n))
            }
            _ => return Ok(None),
        };
        Ok(self.db.query_row(sql, [id], |r| r.get(0)).optional()?)
    }
    fn base_meta(&self, id: i64, thumbs: Option<&mut Parts>) -> Result<Entry> {
        // Read the small preview only for actual cards. Never sort or buffer
        // thumbnail blobs for all matching records when counting a search.
        let thumb_limit = if thumbs.is_some() { MAX_THUMB } else { 0 };
        let mut e = self
            .db
            .prepare_cached(
                "SELECT stamp,source,kind,title,link,width,height,copies,uses,starred,bytes,
                        CASE WHEN ?2>0 AND length(thumb) BETWEEN 1 AND ?2 THEN thumb END
                 FROM items WHERE id=?1",
            )?
            .query_row(params![id, thumb_limit], |r| {
                if let Some(parts) = thumbs {
                    if let Some(thumb) = r.get::<_, Option<Vec<u8>>>(11)? {
                        parts.push((id.to_string(), thumb));
                    }
                }
                Ok(Entry {
                    id,
                    stamp: r.get(0)?,
                    source: r.get(1)?,
                    kind: match r.get::<_, u8>(2)? {
                        1 => Kind::Rich,
                        2 => Kind::Link,
                        3 => Kind::Image,
                        _ => Kind::Text,
                    },
                    title: r.get(3)?,
                    link: r.get(4)?,
                    width: r.get(5)?,
                    height: r.get(6)?,
                    copies: r.get(7)?,
                    uses: r.get(8)?,
                    star: r.get(9)?,
                    bytes: r.get(10)?,
                    ..Default::default()
                })
            })?;
        if e.kind == Kind::Text
            && self
                .db
                .prepare_cached("SELECT 1 FROM formats WHERE item=? AND name=?")?
                .exists(params![id, FILE_PATHS])?
        {
            e.kind = Kind::Files;
        }
        if matches!(e.kind, Kind::Image | Kind::Files) {
            e.attachment = match attachments::read(&self.db, id) {
                // An unreadable receipt must not hide a page of unrelated
                // cards. Detail and delivery still require valid image data.
                Err(error)
                    if error.is::<serde_json::Error>()
                        && (thumb_limit != 0 || e.kind == Kind::Files) =>
                {
                    None
                }
                result => result?,
            };
        }
        if e.star {
            (e.important, e.manual) = self
                .db
                .prepare_cached("SELECT important,manual FROM favorite_meta WHERE item=?")?
                .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            if e.manual && e.source == "我的收藏" {
                e.source = "文匣".into();
            }
            e.labels = self
                .db
                .prepare_cached("SELECT label FROM favorite_links WHERE item=? ORDER BY label")?
                .query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        e.groups = self
            .db
            .prepare_cached("SELECT tag FROM members WHERE item=? ORDER BY tag")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(e)
    }
    fn meta(&self, id: i64) -> Result<Entry> {
        let mut e = self.base_meta(id, None)?;
        e.slots = self
            .db
            .prepare_cached("SELECT position FROM slots WHERE item=? ORDER BY position")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(e)
    }
    fn card(&self, id: i64, position: Option<usize>) -> Result<(Reply, Parts)> {
        let e = self.meta(id)?;
        if e.kind != Kind::Image {
            ensure!(position.is_none());
            // Only a prefix of rich text crosses the pipe for a list card.
            let parts = self.db.prepare_cached(
                "SELECT name,substr(bytes,1,65536) FROM formats WHERE item=?
                 AND lower(name) IN ('html format','rich text format','text/html','text/rtf','application/rtf') LIMIT 3"
            )?.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Parts>>()?;
            return Ok((Reply::Item(e), parts));
        }
        // Most screenshots need just one request. When several formats exist,
        // let the renderer select a decodable image before touching any blob.
        let index = if let Some(value) = position {
            value
        } else if let Some(info) = e.image() {
            info.position
        } else {
            let choices = self
                .db
                .prepare_cached("SELECT name,position FROM formats WHERE item=? ORDER BY position")?
                .query_map([id], |r| {
                    let name: String = r.get(0)?;
                    Ok((packed::format_name(&name).to_owned(), r.get(1)?))
                })?
                .take(MAX_FORMATS + 1)
                .collect::<rusqlite::Result<Vec<_>>>()?;
            ensure!((1..=MAX_FORMATS).contains(&choices.len()));
            if choices.len() > 1 {
                return Ok((Reply::ImageChoices(choices), vec![]));
            }
            choices[0].1
        };
        ensure!(index < MAX_FORMATS);
        let mut stmt = self
            .db
            .prepare_cached("SELECT name,bytes FROM formats WHERE item=?1 AND position=?2")?;
        let mut rows = stmt.query(params![id, index])?;
        let r = rows.next()?.context("图片格式已改变")?;
        let part = packed::read(r.get(0)?, r.get_ref(1)?.as_blob()?, MAX_CONTENT)?;
        Ok((Reply::Item(e), vec![part]))
    }
    fn read(&self, pick: Pick) -> Result<(Reply, Parts)> {
        let Some(id) = self.pick(pick)? else {
            return Ok((Reply::Empty, vec![]));
        };
        let mut e = match self.meta(id) {
            Err(error) if error.is::<serde_json::Error>() => {
                return Ok((Reply::ImageUnreadable, vec![]))
            }
            result => result?,
        };
        if e.kind == Kind::Image && e.attachment.is_some() && e.image().is_none() {
            return Ok((Reply::ImageUnreadable, vec![]));
        }
        let mut stmt = self
            .db
            .prepare("SELECT name,bytes FROM formats WHERE item=? ORDER BY position")?;
        let mut rows = stmt.query([id])?;
        let mut n = 0;
        let mut parts = vec![];
        while let Some(r) = rows.next()? {
            let b = r.get_ref(1)?.as_blob()?;
            ensure!(parts.len() < MAX_FORMATS);
            let part = match packed::read(r.get(0)?, b, MAX_CONTENT - n) {
                Ok(part) => part,
                Err(_) if e.kind == Kind::Image => return Ok((Reply::ImageUnreadable, vec![])),
                Err(err) => return Err(err),
            };
            n += part.1.len();
            parts.push(part);
        }
        e.body = self
            .db
            .query_row("SELECT body FROM finder WHERE rowid=?", [id], |r| r.get(0))?;
        Ok((Reply::Item(e), parts))
    }
    fn filter(q: &Query) -> Result<(String, Vec<Value>, String)> {
        let mut args = Vec::<Value>::new();
        let mut cond = match q.shelf {
            Shelf::History => "recent>0".to_owned(),
            Shelf::Favorites => "starred=1".to_owned(),
            Shelf::Important => {
                "id IN (SELECT item FROM favorite_meta WHERE important=1)".to_owned()
            }
            Shelf::Untagged => {
                "starred=1 AND id NOT IN(SELECT item FROM favorite_links)".to_owned()
            }
            Shelf::Label(key) => {
                args.push(key.into());
                "id IN (SELECT item FROM favorite_links WHERE label=?)".to_owned()
            }
            Shelf::Slots => "id IN (SELECT item FROM slots)".to_owned(),
            Shelf::Group(group) => {
                args.push(group.into());
                "id IN (SELECT item FROM members WHERE tag=?)".to_owned()
            }
        };
        if let Some(source) = &q.source {
            ensure!(source.len() <= 1024);
            if source == "文匣" {
                // Older manual entries are displayed as 文匣 by meta().
                cond.push_str(" AND (source=? COLLATE NOCASE OR (source='我的收藏' AND id IN(SELECT item FROM favorite_meta WHERE manual=1)))");
            } else {
                // Compare only the executable stem, including older undecorated records.
                cond.push_str(" AND (CASE WHEN instr(source,'|')=0 THEN source ELSE substr(source,1,instr(source,'|')-1) END)=? COLLATE NOCASE");
            }
            args.push(source_key(source).to_owned().into());
        }
        if let Some(kind) = q.kind {
            cond.push_str(match kind {
                Kind::Text => " AND kind IN (0,1) AND NOT EXISTS (SELECT 1 FROM formats WHERE item=items.id AND name='@file-paths-v1')",
                Kind::Files => " AND kind=0 AND EXISTS (SELECT 1 FROM formats WHERE item=items.id AND name='@file-paths-v1')",
                // A copied picture often carries a web address as an extra format.
                // Keep that URL searchable without adding the picture to the link tab.
                Kind::Link => " AND kind=2",
                Kind::Image => " AND kind=3",
                Kind::Rich => " AND kind=1",
            });
        }
        let term = q.term.trim();
        ensure!(term.chars().count() <= 512);
        // A saved phrase can be found by a combination of body and tag
        // words. Keep exact whitespace for regular history searches.
        let tokens: Vec<&str> = if q.shelf.collection() && term.split_whitespace().count() <= 16 {
            term.split_whitespace().collect()
        } else if term.is_empty() {
            vec![]
        } else {
            vec![term]
        };
        for term in tokens {
            let mut search = if term.chars().count() >= 3 {
                args.push(format!("\"{}\"", term.replace('"', "\"\"")).into());
                "id IN(SELECT rowid FROM finder WHERE finder MATCH ?)".to_owned()
            } else {
                args.push(term.to_owned().into());
                // SQLite's built-in lower() changes ASCII letters only.
                // A Chinese character or a digit doesn't need a folded
                // copy of every (potentially very long) clipboard body.
                let body = if term.bytes().any(|b| b.is_ascii_alphabetic()) {
                    "instr(lower(body),lower(?))>0"
                } else {
                    "instr(body,?)>0"
                };
                // Trigram MATCH cannot find one or two characters. For a
                // narrow shelf, look up only its rowids instead of reading
                // every unrelated history body for each short word.
                if q.shelf == Shelf::History {
                    format!("id IN(SELECT rowid FROM finder WHERE {body})")
                } else {
                    format!("EXISTS(SELECT 1 FROM finder WHERE rowid=items.id AND {body})")
                }
            };
            let folded = term.to_ascii_lowercase();
            for &(key, label) in SOURCE_NAMES {
                if label.to_ascii_lowercase().contains(&folded)
                    && !key.to_ascii_lowercase().contains(&folded)
                {
                    search.push_str(" OR source=? COLLATE NOCASE");
                    args.push(key.to_owned().into());
                }
            }
            cond.push_str(&format!(" AND ({search}
                OR instr(lower(title),lower(?))>0 OR instr(lower(source),lower(?))>0
                OR instr(lower(link),lower(?))>0
                OR id IN(SELECT item FROM members JOIN tags ON tags.id=tag WHERE instr(lower(name),lower(?))>0)
                OR id IN(SELECT item FROM favorite_links JOIN favorite_labels ON favorite_labels.id=label WHERE instr(lower(name),lower(?))>0))"));
            args.extend(std::iter::repeat_n(Value::Text(term.to_owned()), 5));
        }
        let order = if q.shelf == Shelf::Slots {
            "(SELECT min(position) FROM slots WHERE item=items.id)".to_owned()
        } else if q.shelf.collection() {
            ordering::order(&q.shelf)?
        } else {
            "recent DESC,stamp DESC,id DESC".to_owned()
        };
        Ok((cond, args, order))
    }
    fn ordered_ids(db: &Connection, q: &Query) -> Result<Vec<i64>> {
        let (cond, args, order) = Self::filter(q)?;
        let mut stmt = db.prepare(&format!(
            "SELECT id FROM items WHERE {cond} ORDER BY {order}"
        ))?;
        let ids = stmt
            .query_map(rusqlite::params_from_iter(&args), |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }
    fn selection(&self, q: Query, ends: Option<(i64, i64)>) -> Result<(Reply, Parts)> {
        let mut ids = Self::ordered_ids(&self.db, &q)?;
        if let Some((a, b)) = ends {
            let first = ids.iter().position(|i| *i == a).context("选择已变化")?;
            let last = ids.iter().position(|i| *i == b).context("选择已变化")?;
            ids.truncate(first.max(last) + 1);
            ids.drain(..first.min(last));
        }
        Ok((Reply::Selected(ids), vec![]))
    }
    fn list(&self, q: Query) -> Result<(Reply, Parts)> {
        let mut page = Page {
            import_failed: self.import_failed,
            index_failed: self.index_failed,
            storage_bytes: self.db.query_row(
                "SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",
                [],
                |r| r.get(0),
            )?,
            labels: collection::labels(&self.db)?,
            ..Page::default()
        };
        (page.important,page.untagged)=self.db.query_row(
            "SELECT (SELECT count(*) FROM favorite_meta WHERE important=1),(SELECT count(*) FROM favorite_meta WHERE item NOT IN(SELECT item FROM favorite_links))",[],
            |r|Ok((r.get(0)?,r.get(1)?)))?;
        let mut parts = vec![];
        (page.history,page.stars)=self.db.query_row("SELECT (SELECT count(*) FROM items WHERE recent>0),(SELECT count(*) FROM items WHERE starred=1)",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
        page.groups=self.db.prepare("SELECT id,name,(SELECT count(*) FROM members WHERE tag=tags.id) FROM tags ORDER BY id")?.query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        let top = self
            .db
            .prepare_cached("SELECT id FROM items WHERE recent>0 ORDER BY recent DESC LIMIT 10")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        // One indexed pass regardless of how many shortcuts are configured.
        page.slots.resize(3, 0);
        let mut positions = self
            .db
            .prepare_cached("SELECT position,item FROM slots ORDER BY position")?;
        let mut cursor = positions.query([])?;
        while let Some(row) = cursor.next()? {
            let pos = usize::from(row.get::<_, u8>(0)?);
            ensure!(pos > 0, "无效的独立位置");
            if pos > page.slots.len() {
                page.slots.resize(pos, 0)
            }
            page.slots[pos - 1] = row.get(1)?;
        }
        let (cond, args, order) = Self::filter(&q)?;
        // Avoid scanning bodies twice for short searches and multi-word
        // collections. Keep the indexed LIMIT for regular browsing and
        // trigram history searches, even if most records match.
        let searching = !q.term.trim().is_empty();
        let windowed =
            searching && (q.shelf != Shelf::History || q.term.trim().chars().count() < 3);
        let columns = if windowed { "id,count(*) OVER()" } else { "id" };
        let mut s = self.db.prepare(&format!(
            "SELECT {columns} FROM items WHERE {cond} ORDER BY {order} LIMIT {PAGE} OFFSET ?"
        ))?;
        let offset = Value::Integer(i64::try_from(q.offset)?);
        let mut rows = s.query(rusqlite::params_from_iter(args.iter().chain([&offset])))?;
        let mut excerpts = self.excerpts.borrow_mut();
        let mut previous = std::mem::take(&mut *excerpts);
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            if windowed && page.items.is_empty() {
                page.total = r.get(1)?;
            }
            let mut item = self.base_meta(id, Some(&mut parts))?;
            // The page already contains all positions in order. Reuse that
            // snapshot instead of issuing a separate SQL query per card.
            item.slots.extend(
                (1..=u8::MAX)
                    .zip(&page.slots)
                    .filter_map(|(pos, &stored)| (stored == id).then_some(pos)),
            );
            if item.kind != Kind::Image {
                let snippet = if let Some(cached) = previous.remove(&id).filter(|_| !item.manual) {
                    cached
                } else {
                    self.db
                        .prepare_cached("SELECT body FROM finder WHERE rowid=?")?
                        .query_row([id], |r| {
                            let body = r.get_ref(0)?.as_str().map_err(|e| {
                                rusqlite::Error::FromSqlConversionFailure(
                                    0,
                                    rusqlite::types::Type::Text,
                                    Box::new(e),
                                )
                            })?;
                            Ok(Excerpt {
                                text: body.chars().take(2400).collect(),
                                characters: body.chars().count(),
                                paths: if item.kind == Kind::Files {
                                    body.lines().count()
                                } else {
                                    0
                                },
                            })
                        })?
                };
                if !item.manual && snippet.characters > 2400 {
                    excerpts.insert(id, snippet.clone());
                }
                item.body = snippet.text;
                item.characters = snippet.characters;
                item.paths = snippet.paths;
            }
            item.rank = top.iter().position(|i| *i == id).map_or(0, |n| n as u8 + 1);
            page.items.push(item);
        }
        // A partial last page gives the exact total for free. An empty
        // out-of-range page still needs the true count to navigate back.
        if page.items.len() < PAGE && (q.offset == 0 || !page.items.is_empty()) {
            page.total = q.offset + page.items.len();
        } else if !windowed || page.items.is_empty() {
            page.total = match (&q.shelf, searching, q.kind, &q.source) {
                (Shelf::History, false, None, None) => page.history,
                (Shelf::Favorites, false, None, None) => page.stars,
                (Shelf::Important, false, None, None) => page.important,
                (Shelf::Untagged, false, None, None) => page.untagged,
                _ => self.db.query_row(
                    &format!("SELECT count(*) FROM items WHERE {cond}"),
                    rusqlite::params_from_iter(&args),
                    |r| r.get(0),
                )?,
            };
        }
        Ok((Reply::Page(page), parts))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Archive {
        Archive::new(Connection::open_in_memory().unwrap()).unwrap()
    }
    pub(super) fn save(a: &mut Archive, k: u8, slot: u8) -> i64 {
        a.save(
            Entry {
                body: format!("星空剪贴板 %_ 测试 {k}"),
                source: "demo".into(),
                ..Default::default()
            },
            &[k; 32],
            slot,
            vec![
                ("CF_UNICODETEXT".into(), vec![k, 0]),
                ("HTML Format".into(), vec![3, 4, 0]),
            ],
        )
        .unwrap()
    }
    #[test]
    fn card_reads_at_most_one_image_and_leaves_the_original_formats_intact() -> Result<()> {
        let mut archive = fixture();
        let png = ("PNG".to_owned(), vec![9; 16_384]);
        let raw = vec![
            ("HTML Format".to_owned(), vec![42; 128 * 1024]),
            ("CF_DIBV5".to_owned(), vec![6; 384 * 1024]),
            png.clone(),
        ];
        let item = Entry {
            kind: Kind::Image,
            body: "unneeded caption".into(),
            ..Default::default()
        };
        let id = archive.save(item.clone(), &[8; 32], 0, raw.clone())?;
        let (Reply::ImageChoices(choices), parts) = archive.apply(Command::Card(id), vec![])?
        else {
            panic!()
        };
        assert!(parts.is_empty());
        assert_eq!(
            choices,
            vec![
                ("HTML Format".into(), 0),
                ("CF_DIBV5".into(), 1),
                ("PNG".into(), 2)
            ]
        );
        let (Reply::Item(meta), data) = archive.apply(Command::CardImage(id, 2), vec![])? else {
            panic!()
        };
        assert!(meta.body.is_empty());
        assert_eq!(data, vec![png.clone()]);
        assert!(archive.apply(Command::CardImage(id, 3), vec![]).is_err());
        assert_eq!(archive.read(Pick::Id(id))?.1, raw);
        let single = archive.save(item, &[9; 32], 0, vec![png.clone()])?;
        let (Reply::Item(_), data) = archive.apply(Command::Card(single), vec![])? else {
            panic!()
        };
        assert_eq!(data, vec![png]);
        Ok(())
    }
    #[test]
    fn image_url_is_searchable_without_duplicating_the_link_tab() {
        let mut archive = fixture();
        for (kind, n) in [(Kind::Image, 1), (Kind::Link, 2)] {
            archive
                .save(
                    Entry {
                        kind,
                        link: "https://example.org/image".into(),
                        ..Default::default()
                    },
                    &[n; 32],
                    0,
                    vec![("CF_UNICODETEXT".into(), vec![n, 0])],
                )
                .unwrap();
        }
        for (kind, count) in [(None, 2), (Some(Kind::Image), 1), (Some(Kind::Link), 1)] {
            let (Reply::Page(page), _) = archive
                .list(Query {
                    term: "example.org".into(),
                    kind,
                    ..Default::default()
                })
                .unwrap()
            else {
                panic!()
            };
            assert_eq!(page.total, count);
            assert!(page
                .items
                .iter()
                .all(|e| kind.is_none() || kind == Some(e.kind)));
        }
    }
    #[test]
    fn excerpts_are_bounded_and_never_replace_the_original() -> Result<()> {
        let mut a = fixture();
        let text = "剪藏🙂\n".repeat(8000);
        let id = a.save(
            Entry {
                body: text.clone(),
                ..Default::default()
            },
            &[39; 32],
            0,
            vec![("CF_UNICODETEXT".into(), vec![1, 0])],
        )?;
        let read = |a: &Archive| -> Result<Entry> {
            let (Reply::Page(mut page), _) = a.list(Query::default())? else {
                unreachable!()
            };
            Ok(page.items.remove(0))
        };
        for _ in 0..2 {
            let item = read(&a)?;
            assert_eq!(item.characters, 32000);
            assert_eq!(item.body.chars().count(), 2400);
            assert_eq!(a.excerpts.borrow().len(), 1);
        }
        let (Reply::Item(all), _) = a.read(Pick::Id(id))? else {
            unreachable!()
        };
        assert_eq!(all.body, text);
        a.list(Query {
            term: "no match".into(),
            ..Default::default()
        })?;
        assert!(a.excerpts.borrow().is_empty());
        Ok(())
    }
    #[test]
    fn owner_shutdown_preserves_the_copy_source() {
        let mut a = fixture();
        let id = save(&mut a, 1, 0);
        a.save(
            Entry {
                source: "未知来源".into(),
                ..Default::default()
            },
            &[1; 32],
            0,
            vec![("CF_UNICODETEXT".into(), vec![1, 0])],
        )
        .unwrap();
        let item = a.meta(id).unwrap();
        assert_eq!((item.source.as_str(), item.copies), ("demo", 1));
        save(&mut a, 1, 0);
        assert_eq!(a.meta(id).unwrap().copies, 2);
    }
    #[test]
    fn source_filter_keeps_process_identity_across_display_names() -> Result<()> {
        let mut archive = fixture();
        for (i, name) in [
            "Writer",
            "writer|排版助手",
            "other|排版助手",
            "chrome",
            "msedgewebview2",
            "Writer2",
            "explorer",
        ]
        .iter()
        .enumerate()
        {
            archive.save(
                Entry {
                    source: name.to_string(),
                    body: format!("test {i}"),
                    ..Default::default()
                },
                &[(i + 1) as u8; 32],
                0,
                vec![("CF_UNICODETEXT".into(), vec![i as u8, 0])],
            )?;
        }
        for (key, term, count) in [
            (Some("writer"), "", 2),
            (Some("Writer|新名称"), "", 2),
            (None, "排版助手", 2),
            (None, "Google Chrome", 1),
            (None, "资源管理器", 1),
            (Some("msedgewebview2"), "", 1),
            (Some("writer"), "排版", 1),
        ] {
            let q = Query {
                source: key.map(str::to_owned),
                term: term.to_owned(),
                ..Default::default()
            };
            let (Reply::Selected(ids), _) = archive.selection(q.clone(), None)? else {
                unreachable!()
            };
            let (Reply::Page(page), _) = archive.list(q)? else {
                unreachable!()
            };
            assert_eq!(
                (ids.len(), page.items.len()),
                (count, count),
                "{key:?} {term}"
            );
        }
        Ok(())
    }
    #[test]
    fn source_search_accepts_both_the_visible_name_and_the_original_key() -> Result<()> {
        let mut archive = fixture();
        save(&mut archive, 1, 0);
        let id = archive.save(
            Entry {
                source: "SpaceNotes".into(),
                body: "海风".into(),
                ..Default::default()
            },
            &[2; 32],
            0,
            vec![("CF_UNICODETEXT".into(), vec![2, 0])],
        )?;
        for term in ["便笺", "笺", "spacenotes"] {
            let q = Query {
                term: term.into(),
                ..Default::default()
            };
            let (Reply::Selected(ids), _) = archive.selection(q.clone(), None)? else {
                unreachable!()
            };
            let (Reply::Page(page), _) = archive.list(q)? else {
                unreachable!()
            };
            assert_eq!(ids, [id]);
            assert_eq!(page.total, 1);
            assert_eq!(page.items[0].source, "SpaceNotes");
            assert_eq!(source_label(&page.items[0].source), "便笺");
        }
        Ok(())
    }

    #[test]
    fn search_counts_and_thumbnails_follow_the_same_page_as_range_selection() -> Result<()> {
        let mut archive = fixture();
        let mut ids = Vec::new();
        for k in 1..=PAGE as u8 + 4 {
            ids.push(archive.save(
                Entry {
                    source: "editor".into(),
                    body: format!("A山色 {k}"),
                    kind: Kind::Image,
                    ..Default::default()
                },
                &[k; 32],
                0,
                vec![("@thumb".into(), vec![k; 8]), ("PNG".into(), vec![k; 16])],
            )?);
        }
        let group = collection::label(&archive.db, 0, "记录")? as u32;
        collection::collect(&archive.db, &ids[1..3], &Shelf::Label(group))?;
        collection::collect(&archive.db, &ids[2..3], &Shelf::Important)?;
        Archive::assign(&archive.db, 5, ids[2])?;
        for (shelf, term, expected) in [
            (Shelf::History, "山色", ids.len()),
            (Shelf::History, "a山", ids.len()),
            (Shelf::History, "a山色", ids.len()),
            (Shelf::History, " 52", 1),
            (Shelf::History, "editor", ids.len()),
            (Shelf::History, "不存在", 0),
            (Shelf::Favorites, "山 记录", 2),
            (Shelf::Important, "色", 1),
            (Shelf::Untagged, "", 0),
            (Shelf::Label(group), "山色", 2),
            (Shelf::Slots, "山", 1),
        ] {
            let mut q = Query {
                shelf,
                term: term.into(),
                ..Default::default()
            };
            let (Reply::Selected(order), _) = archive.selection(q.clone(), None)? else {
                unreachable!()
            };
            assert_eq!(order.len(), expected);
            for offset in [0, PAGE, 2 * PAGE] {
                q.offset = offset;
                let (Reply::Page(page), thumbs) = archive.list(q.clone())? else {
                    unreachable!()
                };
                assert_eq!(page.total, expected);
                assert_eq!(page.items.len(), expected.saturating_sub(offset).min(PAGE));
                assert_eq!(thumbs.len(), page.items.len());
                for (i, row) in page.items.iter().enumerate() {
                    assert_eq!(row.id, order[offset + i]);
                    assert_eq!(thumbs[i], (row.id.to_string(), vec![row.id as u8; 8]));
                }
            }
        }
        Ok(())
    }
    #[test]
    fn search_preserves_html_and_order() {
        let mut a = fixture();
        let first = save(&mut a, 1, 0);
        for i in 2..=13 {
            save(&mut a, i, 0);
        }
        assert_eq!(a.pick(Pick::Rank(10)).unwrap(), Some(4));
        assert_eq!(save(&mut a, 1, 0), first);
        for (s, n) in [
            ("剪贴板", 13),
            ("星空", 13),
            ("%_", 13),
            ("dem", 13),
            ("ABC", 0),
            ("测试 13", 1),
        ] {
            let (Reply::Page(p), _) = a
                .list(Query {
                    term: s.into(),
                    ..Default::default()
                })
                .unwrap()
            else {
                panic!()
            };
            assert_eq!(p.total, n);
        }
        let (Reply::Item(item), formats) = a.read(Pick::Rank(1)).unwrap() else {
            panic!()
        };
        assert_eq!((item.copies, item.id), (2, first));
        assert_eq!(formats[1].1, [3, 4, 0]);
    }
    #[test]
    fn failed_position_upgrade_keeps_the_original_table_until_retry() -> Result<()> {
        let path = crate::test_output::root().join(crate::random_id()?);
        let db = Connection::open(&path)?;
        db.execute_batch(include_str!("clip.sql"))?;
        db.execute_batch(include_str!("clip/collection.sql"))?;
        // Force a late DDL failure after copying, dropping and renaming.
        db.execute_batch("INSERT INTO items(id,digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent)
            VALUES(9,X'02',0,'test',0,'x','',0,0,2,X'',0);
            INSERT INTO slots VALUES(2,9);
            CREATE INDEX slots_by_item ON items(stamp);")?;
        assert!(Archive::new(db).is_err());
        let db = Connection::open(&path)?;
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u8>(0))?,
            2
        );
        assert!(db
            .prepare("SELECT 1 FROM slots WHERE position=2 AND item=9")?
            .exists([])?);
        assert!(db.execute("UPDATE slots SET position=4", []).is_err());
        db.execute_batch("DROP INDEX slots_by_item")?;
        let archive = Archive::new(db)?;
        assert_eq!(archive.pick(Pick::Slot(2))?, Some(9));
        assert_eq!(archive.db.execute("UPDATE slots SET position=4", [])?, 1);
        Ok(())
    }

    #[test]
    fn existing_slots_migrate_without_renumbering_and_accept_sparse_positions() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("clip.sql"))?;
        db.execute_batch(include_str!("clip/collection.sql"))?;
        db.execute_batch("INSERT INTO items(id,digest,stamp,source,kind,title,link,width,height,bytes,thumb,recent)
            VALUES(7,X'01',0,'fixture',0,'x','',0,0,2,X'',0);
            INSERT INTO formats VALUES(7,0,'CF_UNICODETEXT',X'7800');
            INSERT INTO finder(rowid,body) VALUES(7,'x');
            INSERT INTO slots VALUES(1,7),(3,7);")?;
        let mut a = Archive::new(db)?;
        assert_eq!(
            a.db.query_row("PRAGMA user_version", [], |r| r.get::<_, u8>(0))?,
            3
        );
        assert!(a
            .db
            .prepare("SELECT 1 FROM pragma_index_info('slots_by_item') WHERE name='item'")?
            .exists([])?);
        let saved = save(&mut a, 4, 4);
        a.apply(Command::Update(Edit::Slot(255, 7)), vec![])?;
        assert!(a.apply(Command::Update(Edit::Slot(0, 7)), vec![]).is_err());
        assert!(a
            .apply(Command::Update(Edit::Slot(4, 123456)), vec![])
            .is_err());
        let (Reply::Page(page), _) = a.list(Query {
            shelf: Shelf::Slots,
            ..Default::default()
        })?
        else {
            panic!()
        };
        assert_eq!(
            (page.total, page.history, page.last_occupied()),
            (2, 0, 255)
        );
        assert_eq!(
            (
                page.slot(0),
                page.slot(1),
                page.slot(2),
                page.slot(3),
                page.slot(4),
                page.slot(255)
            ),
            (0, 7, 0, 7, saved, 7)
        );
        assert_eq!(page.items[0].slots, [1, 3, 255]);
        assert_eq!(page.items[0].slots, a.meta(7)?.slots);
        assert_eq!(page.items[1].slots, [4]);
        a.apply(Command::Update(Edit::Slot(4, 0)), vec![])?;
        let a = Archive::new(a.db)?;
        assert_eq!(a.pick(Pick::Slot(255))?, Some(7));
        assert_eq!(a.pick(Pick::Id(saved))?, None);
        Ok(())
    }
    #[test]
    fn slots_and_groups_survive_changes() {
        let mut a = fixture();
        let id = save(&mut a, 1, 0);
        let slot = save(&mut a, 2, 2);
        assert_eq!(a.pick(Pick::Rank(1)).unwrap(), Some(id));
        for edit in [
            Edit::Create("素材".into()),
            Edit::Group(id, 1, true),
            Edit::Star(id, true),
            Edit::Slot(1, id),
            Edit::Used(id),
        ] {
            a.apply(Command::Update(edit), vec![]).unwrap();
        }
        let (Reply::Page(p), _) = a
            .list(Query {
                term: "素材".into(),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (p.history, p.stars, p.total, p.slots),
            (1, 1, 1, vec![id, slot, 0])
        );
        a.apply(
            Command::Update(Edit::Remove(vec![id], Shelf::History)),
            vec![],
        )
        .unwrap();
        assert!(a.meta(id).unwrap().star);
        assert!(a.meta(id).unwrap().groups.is_empty());
        a.apply(
            Command::Update(Edit::Remove(vec![id], Shelf::Favorites)),
            vec![],
        )
        .unwrap();
        assert!(a.pick(Pick::Rank(1)).unwrap().is_none());
        assert_eq!(a.pick(Pick::Slot(1)).unwrap(), Some(id));
        a.apply(Command::Update(Edit::Slot(1, 0)), vec![]).unwrap();
        assert_eq!(a.pick(Pick::Id(id)).unwrap(), None);
        assert_eq!(a.pick(Pick::Slot(2)).unwrap(), Some(slot));
    }
}
