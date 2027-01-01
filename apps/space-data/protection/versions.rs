//! One version file for small local collections. Read and verify in bounded
//! chunks, even when the user explicitly includes large clipboard images.
use crate::{db, paths};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const NAME: &str = "SpaceTome.versions.db";
const CHUNK: usize = 256 * 1024;
pub fn path(profile: &Path) -> Result<PathBuf> {
    let root = paths::at(profile, &["Backups"])?;
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let file = paths::at(&root, &[&format!("{NAME}{suffix}")])?;
        if file.try_exists()? {
            space_platform::check_file(&file)?;
        }
    }
    Ok(root.join(NAME))
}
pub fn open(profile: &Path, write: bool) -> Result<Connection> {
    let file = path(profile)?;
    if write && !file.try_exists()? {
        let dir = file.parent().unwrap();
        fs::create_dir_all(dir)?;
        space_platform::checked_dir(dir)?;
        let stage = dir.join(format!("versions-{}.tmp", crate::random_id()?));
        drop(fs::File::create_new(&stage)?);
        let result = (|| -> Result<()> {
            let db = db::open(&stage, true, false)?;
            db.execute_batch(include_str!("versions.sql"))?;
            drop(db);
            space_platform::checked_dir(dir)?;
            space_platform::check_file(&stage)?;
            db::install_new(&stage, &file)
        })();
        if result.is_err()
            && space_platform::checked_dir(dir).is_ok()
            && space_platform::check_file(&stage).is_ok()
        {
            let _ = fs::remove_file(&stage);
        }
        result?;
    }
    let db = db::open(&file, write, false)?;
    ensure!(
        db.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? == 1398036017
            && db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 1,
        "备份库标识或版本不符"
    );
    if write {
        db.execute_batch("PRAGMA secure_delete=ON;")?;
    }
    Ok(db)
}
pub fn latest(db: &Connection, scope: &str) -> Result<Option<(i64, String)>> {
    Ok(db
        .query_row(
            "SELECT id,created FROM versions WHERE scope=? ORDER BY id DESC LIMIT 1",
            [scope],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub fn source_mark(db: &Connection, scope: &str) -> Result<Option<Vec<u8>>> {
    Ok(db
        .query_row(
            "SELECT source_mark FROM versions WHERE scope=? ORDER BY id DESC LIMIT 1",
            [scope],
            |r| r.get::<_, Option<Vec<u8>>>(0),
        )
        .optional()?
        .flatten())
}

pub struct Writer<'a> {
    db: Transaction<'a>,
    id: i64,
    scope: &'static str,
}
impl<'a> Writer<'a> {
    pub fn begin(db: &'a mut Connection, scope: &'static str) -> Result<Self> {
        let db = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        db.execute(
            "INSERT INTO versions(scope,created,digest) VALUES(?,?,x'')",
            params![scope, db::stamp()],
        )?;
        let id = db.last_insert_rowid();
        Ok(Self { db, id, scope })
    }
    pub fn mark(&self, stamp: &[u8]) -> Result<()> {
        self.db.execute(
            "UPDATE versions SET source_mark=? WHERE id=?",
            params![stamp, self.id],
        )?;
        Ok(())
    }
    pub fn file(&self, name: &str, mut reader: impl Read) -> Result<()> {
        ensure!(paths::name_ok(name));
        self.db.execute(
            "INSERT INTO files VALUES(?,?,0,x'')",
            params![self.id, name],
        )?;
        let mut data = vec![0u8; CHUNK];
        let mut hash = Sha256::new();
        let (mut size, mut index) = (0i64, 0i64);
        loop {
            let n = reader.read(&mut data)?;
            if n == 0 {
                break;
            }
            let chunk = &data[..n];
            hash.update(chunk);
            let key = Sha256::digest(chunk).to_vec();
            self.db.execute(
                "INSERT OR IGNORE INTO objects VALUES(?,?)",
                params![key, chunk],
            )?;
            self.db.execute(
                "INSERT INTO blocks VALUES(?,?,?,?)",
                params![self.id, name, index, key],
            )?;
            size += n as i64;
            index += 1;
        }
        self.db.execute(
            "UPDATE files SET bytes=?1,digest=?2 WHERE version=?3 AND name=?4",
            params![size, hash.finalize().to_vec(), self.id, name],
        )?;
        Ok(())
    }
    pub fn finish(self, keep: i64) -> Result<bool> {
        ensure!(keep >= 1);
        let (digest, bytes) = manifest(&self.db, self.id, self.scope)?;
        let previous = self
            .db
            .query_row(
                "SELECT digest FROM versions WHERE scope=? AND id<? ORDER BY id DESC LIMIT 1",
                params![self.scope, self.id],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()?;
        if previous.as_ref() == Some(&digest) {
            self.db.rollback()?;
            return Ok(false);
        }
        self.db.execute(
            "UPDATE versions SET digest=?,bytes=? WHERE id=?",
            params![digest, bytes, self.id],
        )?;
        // Verify all referenced data, including pre-existing blocks, before
        // allowing an earlier good version to age out of this category.
        read(&self.db, self.scope, self.id, |_| Ok(std::io::sink()))?;
        // Reserve the last save of the preceding active day. If it is already
        // the previous version, the remaining slots still go to the newest IDs.
        let anchor = if matches!(self.scope, "wenxia" | "settings" | "notes") && keep >= 3 {
            self.db.query_row(
                "SELECT max(id) FROM versions WHERE scope=?1 AND id<?2
                 AND substr(created,1,10) < (SELECT substr(created,1,10) FROM versions WHERE id=?2)",
                params![self.scope, self.id],
                |r| r.get::<_, Option<i64>>(0),
            )?
        } else {
            None
        };
        let removed = self.db.execute(
            "DELETE FROM versions WHERE id IN
            (SELECT id FROM versions WHERE scope=?1 ORDER BY id IS ?2 DESC, id DESC LIMIT -1 OFFSET ?3)",
            params![self.scope, anchor, keep],
        )?;
        if removed > 0 {
            self.db.execute("DELETE FROM objects WHERE NOT EXISTS (SELECT 1 FROM blocks WHERE blocks.digest=objects.digest)",[])?;
        }
        self.db.commit()?;
        Ok(true)
    }
}

fn manifest(db: &Connection, id: i64, scope: &str) -> Result<(Vec<u8>, i64)> {
    let mut h = Sha256::new();
    h.update(scope.as_bytes());
    let mut q = db.prepare("SELECT name,bytes,digest FROM files WHERE version=? ORDER BY name")?;
    let mut rows = q.query([id])?;
    let mut size = 0i64;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let n: i64 = row.get(1)?;
        let digest = row.get_ref(2)?.as_blob()?;
        ensure!(paths::name_ok(&name) && n >= 0 && digest.len() == 32);
        h.update((name.len() as u64).to_be_bytes());
        h.update(name.as_bytes());
        h.update(n.to_be_bytes());
        h.update(digest);
        size = size.checked_add(n).context("备份长度无效")?;
    }
    Ok((h.finalize().to_vec(), size))
}
pub fn read<W: Write>(
    db: &Connection,
    scope: &str,
    id: i64,
    mut create: impl FnMut(&str) -> Result<W>,
) -> Result<()> {
    let expected: (Vec<u8>, i64) = db.query_row(
        "SELECT digest,bytes FROM versions WHERE scope=? AND id=?",
        params![scope, id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    ensure!(manifest(db, id, scope)? == expected, "版本清单校验失败");
    let mut q = db.prepare("SELECT name,bytes,digest FROM files WHERE version=? ORDER BY name")?;
    let mut chunks = db.prepare(
        "SELECT b.position,b.digest,o.body FROM blocks b LEFT JOIN objects o ON o.digest=b.digest
        WHERE b.version=? AND b.name=? ORDER BY b.position",
    )?;
    let mut rows = q.query([id])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let mut writer = create(&name)?;
        let mut hash = Sha256::new();
        let mut parts = chunks.query(params![id, name])?;
        let (mut size, mut index) = (0i64, 0i64);
        while let Some(part) = parts.next()? {
            let chunk = part.get_ref(2)?.as_blob()?;
            ensure!(
                part.get::<_, i64>(0)? == index
                    && !chunk.is_empty()
                    && chunk.len() <= CHUNK
                    && Sha256::digest(chunk)[..] == *part.get_ref(1)?.as_blob()?,
                "备份内容校验失败"
            );
            hash.update(chunk);
            writer.write_all(chunk)?;
            size += chunk.len() as i64;
            index += 1;
        }
        ensure!(
            size == row.get::<_, i64>(1)? && hash.finalize()[..] == *row.get_ref(2)?.as_blob()?,
            "备份文件校验失败"
        );
        writer.flush()?;
    }
    Ok(())
}
