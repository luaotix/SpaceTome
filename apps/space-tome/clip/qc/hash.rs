// Adapted with modifications from QcClip (mosheng1/QcClip), Apache-2.0.
// Upstream dff0f507b13b2c8b505b09362cdbf540e446621c. See vendor/qcclip for notices.
use sha2::{Digest, Sha256};
pub const CONTENT_HASH_VERSION: i64 = 2;
const HASH_DOMAIN: &[u8] = b"QcClip/content-hash";
pub(crate) fn hash_format_set<'a>(
    formats: impl IntoIterator<Item = (&'a str, &'a str, &'a [u8])>,
) -> [u8; 32] {
    let mut formats = formats.into_iter().collect::<Vec<_>>();
    formats.sort_by(|left, right| (left.0, left.1).cmp(&(right.0, right.1)));

    let mut hasher = Sha256::new();
    write_length_prefixed(&mut hasher, HASH_DOMAIN);
    hasher.update((CONTENT_HASH_VERSION as u32).to_be_bytes());
    hasher.update((formats.len() as u64).to_be_bytes());
    for (namespace, key, bytes) in formats {
        write_length_prefixed(&mut hasher, namespace.as_bytes());
        write_length_prefixed(&mut hasher, key.as_bytes());
        write_length_prefixed(&mut hasher, bytes);
    }
    hasher.finalize().into()
}

fn write_length_prefixed(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_be_bytes());
    hasher.update(bytes);
}
