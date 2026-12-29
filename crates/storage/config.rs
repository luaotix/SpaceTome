//! Bounded preferences under Config/<module>. Keep parsing, validation and
//! recovery policy with each owner. Only replace a checked regular file.
use crate::{bundle, check_file, checked_dir};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

const LIMIT: usize = 4 * 1024 * 1024;

fn directory(path: &Path) -> io::Result<&Path> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("配置目录无效"))?;
    let config = dir
        .parent()
        .ok_or_else(|| io::Error::other("配置目录无效"))?;
    checked_dir(config)?;
    checked_dir(dir)?;
    Ok(dir)
}
fn validate(path: &Path) -> io::Result<bool> {
    match check_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
fn size(n: usize) -> io::Result<()> {
    if n > LIMIT {
        Err(io::Error::new(io::ErrorKind::InvalidData, "配置文件过大"))
    } else {
        Ok(())
    }
}
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    if let Some((root, key)) = bundle::location(path)? {
        return Ok(bundle::load(root)?.remove(&key));
    }
    if let Err(e) = directory(path) {
        return if e.kind() == io::ErrorKind::NotFound {
            Ok(None)
        } else {
            Err(e)
        };
    }
    if !validate(path)? {
        return Ok(None);
    }
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut data)?;
    size(data.len())?;
    Ok(Some(data))
}
pub fn json_bytes(data: &[u8]) -> &[u8] {
    data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)
}
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, bytes, None)
}

/// Recheck the bytes just before replacement when a recovery copy or an
/// edit decision was based on a specific version of the file.
pub fn write_checked(path: &Path, bytes: &[u8], original: Option<&[u8]>) -> io::Result<()> {
    replace(path, bytes, Some(original))
}
fn replace(path: &Path, bytes: &[u8], expected: Option<Option<&[u8]>>) -> io::Result<()> {
    size(bytes.len())?;
    if let Some((root, key)) = bundle::location(path)? {
        let previous = matches!(
            key.as_str(),
            "SpaceLayout/SpaceLayout.ini"
                | "SpaceLayout/Preview.ini"
                | "SpaceNotes/Session.json"
                | "SpaceNotes/SnippetStyle.json"
                | "SpaceNotes/SnippetTags.json"
        );
        return bundle::set(root, key, bytes, expected, previous);
    }
    let folder = directory(path)?;
    validate(path)?;
    let tmp = folder.join(format!("config-{}.tmp", space_platform::random_id()?));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        directory(path)?;
        check_file(&tmp)?;
        if let Some(expected) = expected {
            if read(path)?.as_deref() != expected {
                return Err(io::Error::other("配置文件已变化"));
            }
        } else {
            validate(path)?;
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() && directory(path).is_ok() && check_file(&tmp).is_ok() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[test]
fn bounded_and_rejects_linked_destinations() -> io::Result<()> {
    let root = crate::test_output::root().join(space_platform::random_id()?);
    let dir = root.join("Config/SpaceKeys");
    fs::create_dir_all(&dir)?;
    let file = dir.join("sample.json");
    assert!(read(&file)?.is_none());
    write(&file, b"{}")?;
    write(&file, b"[]")?;
    assert!(write_checked(&file, b"1", None).is_err());
    assert!(write_checked(&file, b"1", Some(b"{}")).is_err());
    write_checked(&file, b"[]", Some(b"[]"))?;
    assert!(write(&file, &vec![0; LIMIT + 1]).is_err());
    assert_eq!(read(&file)?.unwrap(), b"[]");
    let alias = dir.join("alias");
    fs::hard_link(&file, &alias)?;
    assert!(read(&file).is_err() && write(&file, b"{}").is_err());
    assert_eq!(fs::read(&alias)?, b"[]");
    fs::remove_file(alias)?;
    fs::write(&file, vec![0; LIMIT + 1])?;
    assert!(read(&file).is_err());
    fs::remove_dir_all(root)
}
