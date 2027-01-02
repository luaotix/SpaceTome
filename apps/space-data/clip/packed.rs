//! QcClip's image storage policy in a SQLite format row. Keep the original
//! format identity and checksum. No external files or lossy re-encoding.
use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};
use space_core::clip::Parts;

const PREFIX: &str = "@zstd1:";
const HEADER: usize = 4 + 32;
#[link(name = "zstd", kind = "static")]
extern "C" {
    fn ZSTD_compress(
        dst: *mut u8,
        capacity: usize,
        src: *const u8,
        size: usize,
        level: i32,
    ) -> usize;
    fn ZSTD_decompress(dst: *mut u8, capacity: usize, src: *const u8, size: usize) -> usize;
}
pub(super) fn compress(parts: &mut Parts) {
    for (name, data) in parts {
        if data.len() < 4096
            || !matches!(
                name.to_ascii_lowercase().as_str(),
                "cf_dib"
                    | "jpg"
                    | "bmp"
                    | "ico"
                    | "tiff"
                    | "tif"
                    | "cf_tiff"
                    | "image/tiff"
                    | "image/x-icon"
                    | "cf_dibv5"
                    | "png"
                    | "image/png"
                    | "jpeg"
                    | "jfif"
                    | "image/jpeg"
                    | "avif"
                    | "image/avif"
                    | "apng"
                    | "image/apng"
                    | "image/vnd.microsoft.icon"
                    | "image/webp"
                    | "webp"
                    | "gif"
                    | "image/gif"
                    | "image/bmp"
            )
        {
            continue;
        }
        // A full buffer or a Zstd error both mean the source wins.
        let mut encoded = vec![0u8; data.len()];
        let dst = &mut encoded[HEADER..];
        // SAFETY: non-overlapping slices with their exact capacities. The
        // synchronous library never retains pointers after the call.
        let n = unsafe { ZSTD_compress(dst.as_mut_ptr(), dst.len(), data.as_ptr(), data.len(), 3) };
        if n == 0 || n >= dst.len() {
            continue;
        }
        encoded[..4].copy_from_slice(&(data.len() as u32).to_le_bytes());
        encoded[4..HEADER].copy_from_slice(&Sha256::digest(&data));
        encoded.truncate(n + HEADER);
        *name = format!("{PREFIX}{name}");
        *data = encoded;
    }
}
pub(super) fn format_name(name: &str) -> &str {
    name.strip_prefix(PREFIX).unwrap_or(name)
}
pub(super) fn read(name: String, data: &[u8], available: usize) -> Result<(String, Vec<u8>)> {
    ensure!(data.len() <= available);
    let Some(original) = name.strip_prefix(PREFIX) else {
        return Ok((name, data.to_vec()));
    };
    ensure!(data.len() > HEADER && !original.is_empty());
    let len = u32::from_le_bytes(data[..4].try_into()?) as usize;
    ensure!(len > data.len() && len <= available);
    let mut buf = vec![0u8; len];
    let src = &data[HEADER..];
    // SAFETY: output size is bounded by the remaining IPC budget above.
    let n = unsafe { ZSTD_decompress(buf.as_mut_ptr(), len, src.as_ptr(), src.len()) };
    ensure!(n == len && Sha256::digest(&buf)[..] == data[4..HEADER]);
    Ok((original.to_owned(), buf))
}
// A verified file and a simultaneous screenshot share a history identity.
// Add only missing image representations. Neither their ordering nor their
// presence may replace the original, change its offset, or exceed IPC limits.
pub(super) fn supplement<'a>(
    db: &rusqlite::Connection,
    id: i64,
    name: &str,
    load: impl FnOnce() -> Result<std::borrow::Cow<'a, [u8]>>,
) -> Result<()> {
    use rusqlite::params;
    use space_core::clip::{MAX_CONTENT, MAX_FORMATS};
    let key = format_name(name);
    if !key.starts_with("image/")
        || db
            .prepare_cached("SELECT 1 FROM formats WHERE item=?1 AND name IN (?2,?3)")?
            .exists(params![id, key, format!("{PREFIX}{key}")])?
    {
        return Ok(());
    }
    ensure!(name.len() <= 1024 && !name.contains('\0'));
    let mut room = MAX_CONTENT;
    let mut position = 0usize;
    let mut q = db.prepare_cached(
        "SELECT position,length(bytes),
        CASE WHEN instr(name,?2)=1 THEN substr(bytes,1,4) ELSE NULL END
        FROM formats WHERE item=?1 ORDER BY position",
    )?;
    let mut rows = q.query(params![id, PREFIX])?;
    while let Some(row) = rows.next()? {
        ensure!(row.get::<_, usize>(0)? == position);
        position += 1;
        let n = row.get::<_, usize>(1)?;
        let raw = match row.get::<_, Option<Vec<u8>>>(2)? {
            Some(header) => u32::from_le_bytes(header[..].try_into()?) as usize,
            None => n,
        };
        ensure!(raw >= n && raw <= room);
        room -= raw;
    }
    if position >= MAX_FORMATS || room == 0 {
        return Ok(());
    }
    let data = load()?;
    if data.len() > room {
        return Ok(());
    }
    ensure!(!data.is_empty());
    if name.starts_with(PREFIX) {
        ensure!(data.len() > HEADER);
        if u32::from_le_bytes(data[..4].try_into()?) as usize > room {
            return Ok(());
        }
        // A compressed representation restored from an archive must verify
        // before it can become part of a previously readable local record.
        if matches!(&data, std::borrow::Cow::Owned(_)) {
            read(name.to_owned(), &data, room)?;
        }
    }
    db.execute(
        "INSERT INTO formats(item,position,name,bytes) VALUES(?,?,?,?)",
        params![id, position, name, data.as_ref()],
    )?;
    db.execute(
        "UPDATE items SET bytes=bytes+?1 WHERE id=?2",
        params![data.len(), id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_image_roundtrip_and_size_guard() {
        let mut parts = vec![
            ("CF_DIB".to_string(), vec![0x92; 256 * 1024]),
            ("PNG".to_string(), vec![3; 333]),
        ];
        let raw = parts.clone();
        compress(&mut parts);
        let (n, b) = &mut parts[0];
        assert!(b.len() < 1000 && n.starts_with(PREFIX));
        assert_eq!(read(n.clone(), b, 256 * 1024).unwrap(), raw[0]);
        assert!(read(n.clone(), b, 256 * 1024 - 1).is_err());
        b[7] ^= 8;
        assert!(read(n.clone(), b, 256 * 1024).is_err());
        assert_eq!(parts[1], raw[1]);
    }
}
