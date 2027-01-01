//! A profile has either legacy Config files or one self-contained Settings file.
//! Module names are logical keys. Entries retain original bytes (including BOM,
//! UTF-16 layouts and previous revisions). No in-process SQLite in window tools.
use crate::{check_file, checked_dir};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

pub const DIR: &str = "Settings";
pub const FILE: &str = "SpaceTome.settings";
pub const POLICY: &str = "SpaceTome/backup.json";
pub type Sections = BTreeMap<String, Vec<u8>>;
const LIMIT: usize = 64 * 1024 * 1024;
const ENTRY_LIMIT: usize = 4 * 1024 * 1024;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "合并设置缺失或校验失败，已停止写入，请检查 Settings 及备份。",
    )
}
pub fn active(root: &Path) -> io::Result<bool> {
    let dir = root.join(DIR);
    match checked_dir(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // A missing directory must not silently downgrade a previously
            // consolidated installation and recreate fragmented settings.
            if root.join("Backups/SpaceTome.versions.db").try_exists()? {
                return Err(invalid());
            }
            Ok(false)
        }
        Err(e) => Err(e),
        Ok(()) => {
            check_file(&dir.join(FILE)).map_err(|_| invalid())?;
            Ok(true)
        }
    }
}
fn logical(path: &Path) -> Option<(&Path, String)> {
    let dir = path.parent()?;
    let config = if dir.ends_with("Config") {
        dir
    } else {
        dir.parent()?
    };
    if !config.ends_with("Config") {
        return None;
    }
    let key = path.strip_prefix(config).ok()?.to_str()?.replace('\\', "/");
    Some((config.parent()?, key))
}
pub(crate) fn location(path: &Path) -> io::Result<Option<(&Path, String)>> {
    if let Some((root, key)) = logical(path) {
        if active(root)? {
            if !allowed(&key) {
                return Err(invalid());
            }
            return Ok(Some((root, key)));
        }
    }
    Ok(None)
}
pub fn contains_path(path: &Path) -> io::Result<bool> {
    Ok(location(path)?.is_some())
}
fn allowed(key: &str) -> bool {
    matches!(
        key,
        POLICY
            | "SpaceTome/theme.json"
            | "SpaceClip.json"
            | "SpaceClipTags.json"
            | "SpaceClipRecent.json"
            | "SpaceColor/favorites.txt"
            | "SpaceData/Sources.json"
            | "SpaceData/word-filters.json"
            | "SpaceKeys/functions.json"
            | "SpaceKeys/launcher.json"
            | "SpaceKeys/modes.json"
            | "SpaceKeys/keyboard.json"
            | "SpaceKeys/network-pins.json"
            | "SpaceKeys/network-view.json"
            | "SpaceKeys/panel.json"
            | "SpaceKeys/Settings.ini"
            | "SpaceLayout/SpaceLayout.ini"
            | "SpaceLayout/SpaceLayout.ini.bak"
            | "SpaceLayout/Preview.ini"
            | "SpaceLayout/Preview.ini.bak"
            | "SpaceLayout/theme"
            | "SpaceNotes/Session.json"
            | "SpaceNotes/Session.json.bak"
            | "SpaceNotes/SnippetStyle.json"
            | "SpaceNotes/SnippetStyle.json.bak"
            | "SpaceNotes/SnippetTags.json"
            | "SpaceNotes/SnippetTags.json.bak"
    ) || key
        .strip_prefix("SpaceKeys/panel-invalid-")
        .and_then(|s| s.strip_suffix(".bak"))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|x| x.is_ascii_hexdigit()))
}
fn read_file(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    check_file(path)?;
    let mut data = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(invalid());
    }
    Ok(data)
}
fn digest(v: &Value) -> io::Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(v)?)))
}
pub fn encode(entries: &Sections) -> io::Result<Vec<u8>> {
    let mut data = serde_json::Map::new();
    for (name, b) in entries {
        if !allowed(name) || b.len() > ENTRY_LIMIT {
            return Err(invalid());
        }
        data.insert(name.clone(), Value::String(STANDARD.encode(b)));
    }
    let data = Value::Object(data);
    let bytes = serde_json::to_vec(&json!({"version":1,"sha256":digest(&data)?,"sections":data}))?;
    if bytes.len() > LIMIT {
        return Err(invalid());
    }
    Ok(bytes)
}
pub fn decode(bytes: &[u8]) -> io::Result<Sections> {
    if bytes.len() > LIMIT {
        return Err(invalid());
    }
    let doc = space_core::strict::parse(bytes, 3).map_err(|_| invalid())?;
    let data = &doc["sections"];
    if doc["version"] != 1
        || doc["sha256"] != digest(data)?
        || doc.as_object().is_none_or(|o| o.len() != 3)
    {
        return Err(invalid());
    }
    let mut result = Sections::new();
    for (name, v) in data.as_object().ok_or_else(invalid)? {
        if !allowed(name) {
            return Err(invalid());
        }
        let raw = STANDARD
            .decode(v.as_str().ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        if raw.len() > ENTRY_LIMIT {
            return Err(invalid());
        }
        result.insert(name.clone(), raw);
    }
    Ok(result)
}
pub fn load(root: &Path) -> io::Result<Sections> {
    let dir = root.join(DIR);
    checked_dir(&dir)?;
    decode(&read_file(&dir.join(FILE), LIMIT)?)
}

// Exclusive create across all processes, automatically released even on a crash.
// Re-read after acquisition so saves by different modules cannot lose one another.
fn lock(dir: &Path) -> io::Result<File> {
    let start = Instant::now();
    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(dir.join(".writing"))
        {
            Err(e)
                if (e.kind() == io::ErrorKind::AlreadyExists
                    || matches!(e.raw_os_error(), Some(5 | 32)))
                    && start.elapsed() < Duration::from_millis(500) =>
            {
                std::thread::sleep(Duration::from_millis(5))
            }
            r => return r,
        }
    }
}
fn write_new(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut f = OpenOptions::new().create_new(true).write(true).open(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    if read_file(path, LIMIT)? != data {
        return Err(invalid());
    }
    Ok(())
}
pub(crate) fn set(
    root: &Path,
    key: String,
    data: &[u8],
    expected: Option<Option<&[u8]>>,
    previous: bool,
) -> io::Result<()> {
    let dir = root.join(DIR);
    checked_dir(&dir)?;
    let _writer = lock(&dir)?;
    let path = dir.join(FILE);
    let original = read_file(&path, LIMIT)?;
    let mut entries = decode(&original)?;
    let before = entries.get(&key);
    if expected.is_some_and(|e| e != before.map(Vec::as_slice)) {
        return Err(io::Error::other("配置文件已变化"));
    }
    if before.is_some_and(|b| b == data) {
        return Ok(());
    }
    if previous {
        if let Some(bytes) = before {
            entries.insert(format!("{key}.bak"), bytes.clone());
        }
    }
    entries.insert(key, data.to_owned());
    replace(&dir, &original, &entries)
}

/// Replace all settings in one commit, checking the version used for the merge.
pub fn restore(root: &Path, expected: &Sections, entries: &Sections) -> io::Result<()> {
    let dir = root.join(DIR);
    checked_dir(&dir)?;
    let _writer = lock(&dir)?;
    let original = read_file(&dir.join(FILE), LIMIT)?;
    if &decode(&original)? != expected {
        return Err(io::Error::other("设置已变化，请重试"));
    }
    replace(&dir, &original, entries)
}
fn replace(dir: &Path, original: &[u8], entries: &Sections) -> io::Result<()> {
    let path = dir.join(FILE);
    let packed = encode(entries)?;
    let tmp = dir.join(format!("{}.tmp", space_platform::random_id()?));
    let result = (|| {
        write_new(&tmp, &packed)?;
        checked_dir(dir)?;
        if read_file(&path, LIMIT)? != original {
            return Err(io::Error::other("设置已被外部修改"));
        }
        fs::rename(&tmp, &path)
    })();
    if result.is_err() && checked_dir(dir).is_ok() && check_file(&tmp).is_ok() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// Read only the named files supported by the owning modules. Unknown files
/// abort conversion rather than getting silently dropped or put into backups.
pub fn legacy(root: &Path) -> io::Result<Sections> {
    let dir = root.join("Config");
    checked_dir(&dir)?;
    let mut todo = vec![dir.clone()];
    let mut rows = Sections::new();
    let mut total = 0;
    while let Some(p) = todo.pop() {
        checked_dir(&p)?;
        for entry in fs::read_dir(&p)? {
            let e = entry?;
            let path = e.path();
            let key = path
                .strip_prefix(&dir)
                .map_err(|_| invalid())?
                .to_str()
                .ok_or_else(invalid)?
                .replace('\\', "/");
            if e.file_type()?.is_dir() && p == dir {
                checked_dir(&path)?;
                todo.push(path);
                continue;
            }
            check_file(&path)?;
            if key == "SpaceNotes/SpaceNotes.lock" && e.metadata()?.len() == 0 {
                continue;
            }
            if !allowed(&key) {
                return Err(io::Error::other("设置目录中有无法识别的项目，未转换"));
            }
            let raw = read_file(&path, ENTRY_LIMIT)?;
            total += raw.len();
            if total > LIMIT || rows.insert(key, raw).is_some() {
                return Err(invalid());
            }
        }
    }
    Ok(rows)
}
/// Only for an unpublished installation. Absent sections use module defaults.
pub fn create_empty(root: &Path) -> io::Result<()> {
    checked_dir(root)?;
    if root.join("Config").try_exists()? || active(root)? {
        return Err(io::Error::other("已存在设置，不能新建"));
    }
    let dir = root.join(DIR);
    fs::create_dir(&dir)?;
    checked_dir(&dir)?;
    write_new(&dir.join(FILE), &encode(&Sections::new())?)?;
    if !load(root)?.is_empty() {
        return Err(invalid());
    }
    Ok(())
}

/// Caller holds the offline service lease. Keep the legacy tree intact until
/// deployment has independently verified every section and moved it aside.
pub fn consolidate(root: &Path) -> io::Result<usize> {
    checked_dir(root)?;
    if active(root)? {
        return Err(io::Error::other("设置已合并，不可重复导入"));
    }
    let rows = legacy(root)?;
    let data = encode(&rows)?;
    let stage = root.join(format!("Settings-{}.tmp", space_platform::random_id()?));
    fs::create_dir(&stage)?;
    let file = stage.join(FILE);
    let result = (|| {
        write_new(&file, &data)?;
        if decode(&read_file(&file, LIMIT)?)? != rows || legacy(root)? != rows {
            return Err(invalid());
        }
        fs::rename(&stage, root.join(DIR))?;
        if load(root)? != rows {
            return Err(invalid());
        }
        Ok(rows.len())
    })();
    if result.is_err() && checked_dir(&stage).is_ok() {
        if check_file(&file).is_ok() {
            let _ = fs::remove_file(file);
        }
        let _ = fs::remove_dir(stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;

    #[test]
    fn packed_profile_keeps_all_bytes_and_compares_per_section() -> io::Result<()> {
        let root = crate::test_output::root().join(space_platform::random_id()?);
        let original = root.join("Config");
        for s in ["SpaceLayout", "SpaceNotes", "SpaceKeys"] {
            fs::create_dir_all(original.join(s))?;
        }
        let a = original.join("SpaceLayout/SpaceLayout.ini");
        let b = original.join("SpaceNotes/Session.json");
        let c = original.join("SpaceKeys/modes.json");
        let t = original.join("SpaceClipTags.json");
        fs::write(&a, [0xff, 0xfe, 0x68, 0, 0, 0])?;
        fs::write(&b, b"\xef\xbb\xbf{}")?;
        fs::write(&t, b"[]")?;
        fs::write(original.join("SpaceNotes/SpaceNotes.lock"), b"")?;
        let baseline = legacy(&root)?;
        assert_eq!(consolidate(&root)?, 3);
        assert_eq!(load(&root)?, baseline);
        assert!(consolidate(&root).is_err());
        fs::rename(&original, root.join("archived"))?;
        assert_eq!(config::read(&a)?, Some(vec![0xff, 0xfe, 0x68, 0, 0, 0]));
        assert_eq!(config::read(&b)?.unwrap(), b"\xef\xbb\xbf{}");
        let writers = [&a, &b, &c, &t].map(|f| {
            let f = f.clone();
            std::thread::spawn(move || -> io::Result<()> {
                for i in 0..12 {
                    let was = config::read(&f)?;
                    config::write_checked(&f, &[i], was.as_deref())?;
                }
                Ok(())
            })
        });
        for w in writers {
            w.join().unwrap()?;
        }
        for f in [&a, &b, &c, &t] {
            assert_eq!(config::read(f)?, Some(vec![11]));
        }
        assert_eq!(config::read(&a.with_extension("ini.bak"))?, Some(vec![10]));
        assert!(config::write_checked(&a, b"new", Some(&[9])).is_err());
        assert_eq!(fs::read_dir(root.join(DIR))?.count(), 1);
        assert!(!original.exists());
        let path = root.join(DIR).join(FILE);
        let original = fs::read(&path)?;
        let mut doc: Value = serde_json::from_slice(&original)?;
        doc["sections"]["SpaceClipTags.json"] = json!("e30=");
        fs::write(&path, serde_json::to_vec(&doc)?)?;
        assert!(config::read(&b).is_err() && config::write(&a, b"no").is_err());
        fs::remove_file(&path)?;
        assert!(config::read(&a).is_err() && config::write(&a, b"no").is_err());
        fs::remove_dir_all(root)
    }

    #[test]
    fn conversion_does_not_swallow_unrecognized_or_linked_entries() -> io::Result<()> {
        let root = crate::test_output::root().join(space_platform::random_id()?);
        let dir = root.join("Config");
        fs::create_dir_all(&dir)?;
        let other = dir.join("unrecognized");
        fs::write(&other, b"unknown")?;
        assert!(consolidate(&root).is_err() && !active(&root)?);
        fs::hard_link(&other, dir.join("SpaceClip.json"))?;
        fs::rename(&other, root.join("external"))?;
        assert!(consolidate(&root).is_err() && !active(&root)?);
        assert_eq!(fs::read(root.join("external"))?, b"unknown");
        fs::remove_dir_all(root)
    }
}
