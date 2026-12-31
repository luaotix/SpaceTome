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
