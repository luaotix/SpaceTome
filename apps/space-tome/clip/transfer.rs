//! Build one ordered transfer away from the window and input threads.
//! Original paths are borrowed. Only our own exported scratch files are ever removed.
use super::{
    media,
    native::{Output, Target},
};
use space_core::clip::{Entry, Kind, Parts, MAX_CONTENT, MAX_TEXT};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) enum Method {
    Insert(usize),
    Paste(Target, u32),
    Copy(u32),
    Export(PathBuf),
    Drag(u64),
}
pub(super) type Formats = Vec<(u16, Vec<u8>)>;
pub(super) struct Payload {
    pub formats: Formats,
    pub scratch: Option<Scratch>,
}
const NO_IMAGE: &str = "所选内容中没有图片";
const READ_IMAGE: &str = "无法读取已保存的图片";
const SAVE: &str = "图片未能全部导出，请检查文件夹权限和剩余空间";
const LARGE: &str = "所选内容过大，请分批操作";
const TEMP: &str = "无法准备拖放文件，请检查临时文件夹";
const EMPTY: &str = "所选内容已变化，请重新选择";

fn png(parts: &Parts) -> Output<std::borrow::Cow<'_, [u8]>> {
    parts
        .iter()
        .find(|(name, data)| {
            name.eq_ignore_ascii_case("PNG") && data.starts_with(b"\x89PNG\r\n\x1a\n")
        })
        .map(|p| std::borrow::Cow::Borrowed(p.1.as_slice()))
        .or_else(|| media::export_png(parts).map(std::borrow::Cow::Owned))
        .ok_or(READ_IMAGE)
}

// Never truncate an existing file, even in a race between exports.
fn save(dir: &Path, stem: &str, extension: &str, data: &[u8]) -> std::io::Result<PathBuf> {
    for suffix in 0..10_000 {
        let name = if suffix == 0 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({suffix}).{extension}")
        };
        let path = dir.join(name);
        let mut f = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            r => r?,
        };
        if let Err(e) = f.write_all(data).and_then(|()| f.flush()) {
            drop(f);
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        return Ok(path);
    }
    Err(ErrorKind::AlreadyExists.into())
}
pub(super) fn export(
    dir: &Path,
    ids: &[i64],
    mut read: impl FnMut(i64) -> Output<(Entry, Parts)>,
) -> Output<usize> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("请选择有效的导出文件夹");
    }
    let mut count = 0;
    for &id in ids {
        let (entry, parts) = read(id)?;
        if entry.kind == Kind::Image {
            save(dir, &format!("剪藏-{id}"), "png", &png(&parts)?).map_err(|_| SAVE)?;
            count += 1;
        }
    }
    if count == 0 {
        return Err(NO_IMAGE);
    }
    Ok(count)
}

/// Windows destinations can finish copying after the drop returns. Hold a
/// short lease, then delete just the files we created, never a directory tree.
pub(super) struct Scratch {
    dir: PathBuf,
    lease: Option<fs::File>,
    pub until: Instant,
}
const LEASE: &str = ".transfer-v1";
const OWNER: &[u8] = b"SpaceTome clipboard transfer v1\n";
fn folder(profile: &Path, create: bool) -> std::io::Result<PathBuf> {
    space_storage::checked_dir(profile)?;
    let mut root = profile.to_owned();
    for part in ["Runtime", "SpaceClip"] {
        root.push(part);
        if create {
            match fs::create_dir(&root) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        space_storage::checked_dir(&root)?;
    }
    Ok(root)
}
fn file_name(name: &str) -> bool {
    let Some((index, ext)) = name.split_once("-剪藏.") else {
        return false;
    };
    (4..=8).contains(&index.len())
        && index.bytes().all(|c| c.is_ascii_digit())
        && matches!(ext, "txt" | "png")
}
fn remove_owned(dir: &Path) -> std::io::Result<()> {
    let parent = dir.parent().ok_or(ErrorKind::InvalidInput)?;
    let profile = parent.ancestors().nth(2).ok_or(ErrorKind::InvalidInput)?;
    if folder(profile, false)? != parent {
        return Err(ErrorKind::InvalidInput.into());
    }
    space_storage::checked_dir(dir)?;
    let marker = dir.join(LEASE);
    space_storage::check_file(&marker)?;
    // A live drag/paste retains an exclusive handle. A crash releases it.
    let mut owner = OpenOptions::new().read(true).share_mode(0).open(&marker)?;
    let mut stamp = vec![];
    (&mut owner).take(64).read_to_end(&mut stamp)?;
    if stamp != OWNER {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut other = false;
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        if name == LEASE {
            continue;
        }
        if name.to_str().is_some_and(file_name) && space_storage::check_file(&item.path()).is_ok() {
            fs::remove_file(item.path())?;
        } else {
            other = true;
        }
    }
    drop(owner);
    if !other {
        fs::remove_file(marker)?;
        fs::remove_dir(dir)?;
    }
    Ok(())
}
pub(super) fn recover(profile: &Path) {
    let Ok(root) = folder(profile, false) else {
        return;
    };
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            let _ = remove_owned(&entry.path());
        }
    }
}
impl Scratch {
    fn new(profile: &Path) -> Output<Self> {
        let dir = folder(profile, true)
            .map_err(|_| TEMP)?
            .join(space_platform::random_id().map_err(|_| TEMP)?);
        fs::create_dir(&dir).map_err(|_| TEMP)?;
        let lease = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(dir.join(LEASE))
            .and_then(|mut f| {
                f.write_all(OWNER)?;
                f.sync_all()?;
                Ok(f)
            })
            .map_err(|_| TEMP)?;
        Ok(Self {
            dir,
            lease: Some(lease),
            until: Instant::now() + Duration::from_secs(180),
        })
    }
    fn file(&mut self, index: usize, ext: &str, bytes: &[u8]) -> Output<PathBuf> {
        let name = format!("{:04}-剪藏.{ext}", index + 1);
        if !file_name(&name) {
            return Err(TEMP);
        }
        let path = self.dir.join(name);
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(|_| TEMP)?;
        f.write_all(bytes)
            .and_then(|()| f.flush())
            .map_err(|_| TEMP)?;
        Ok(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        drop(self.lease.take());
        let _ = remove_owned(&self.dir);
    }
}

pub(super) fn file_drop(paths: &[PathBuf]) -> Vec<u8> {
    // DROPFILES + UTF-16 paths terminated by two NULs.
    let mut bytes = vec![0; 20];
    bytes[0] = 20;
    bytes[16] = 1;
    for path in paths {
        bytes.extend(
            path.as_os_str()
                .encode_wide()
                .chain([0])
                .flat_map(u16::to_le_bytes),
        );
    }
    bytes.extend([0, 0]);
    bytes
}

pub(super) fn prepare(
    profile: &Path,
    ids: &[i64],
    mut read: impl FnMut(i64) -> Output<(Entry, Parts)>,
) -> Output<Payload> {
    if ids.is_empty() {
        return Err(EMPTY);
    }
    let mut scratch = None;
    let mut plain = String::new();
    let mut words = Vec::new();
    let mut files = vec![Vec::new(); ids.len()];
    let mut originals = false;
    let mut size = 0;
    for (i, &id) in ids.iter().enumerate() {
        let (item, parts) = read(id)?;
        if item.kind == Kind::Files {
            files[i] = super::files::paths(&parts)?;
            originals = true;
            size += parts[0].1.len();
            if size > MAX_TEXT {
                return Err(LARGE);
            }
        } else if item.kind == Kind::Image {
            let data = png(&parts)?;
            size += data.len();
            if size > MAX_CONTENT {
                return Err(LARGE);
            }
            if scratch.is_none() {
                scratch = Some(Scratch::new(profile)?);
            }
            files[i].push(scratch.as_mut().unwrap().file(i, "png", &data)?);
        } else {
            let text = if item.body.is_empty() {
                item.link
            } else {
                item.body
            };
            if text.is_empty() {
                return Err("部分富文本没有纯文字，请单独粘贴该条目");
            }
            if plain.len() + text.len() + 2 > MAX_TEXT {
                return Err(LARGE);
            }
            if !plain.is_empty() {
                plain.push_str("\r\n");
            }
            plain.push_str(&text);
            words.push((i, text));
        }
    }
    let mut formats = Vec::with_capacity(2);
    if originals && !words.is_empty() && scratch.is_none() {
        scratch = Some(Scratch::new(profile)?);
    }
    if let Some(temp) = scratch.as_mut() {
        for (i, text) in words {
            files[i].push(temp.file(i, "txt", text.as_bytes())?);
        }
    }
    if originals || scratch.is_some() {
        let paths: Vec<_> = files.into_iter().flatten().collect();
        if paths.len() > super::files::MAX_PATHS {
            return Err(LARGE);
        }
        formats.push((15, file_drop(&paths)));
        if originals && scratch.is_none() {
            plain = paths
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\r\n");
        }
    }
    if !plain.is_empty() {
        formats.push((13, media::utf16(&plain)));
    }
    Ok(Payload { formats, scratch })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(id: i64) -> Output<(Entry, Parts)> {
        if id == 2 {
            Ok((
                Entry {
                    id,
                    kind: Kind::Image,
                    title: "../../../source.png".into(),
                    ..Default::default()
                },
                vec![("PNG".into(), b"\x89PNG\r\n\x1a\nstored".to_vec())],
            ))
        } else {
            Ok((
                Entry {
                    id,
                    body: format!("字{id}😀"),
                    ..Default::default()
                },
                vec![],
            ))
        }
    }
    #[test]
    fn text_is_one_ordered_drop() {
        let data = prepare(&crate::test_output::root(), &[3, 1], read).unwrap();
        assert_eq!(data.formats, vec![(13, media::utf16("字3😀\r\n字1😀"))]);
        assert!(data.scratch.is_none());
    }
    #[test]
    fn first_concurrent_transfers_share_only_the_parent() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| {
                    start.wait();
                    let item = prepare(&root, &[2, 1], read).unwrap();
                    let dir = &item.scratch.as_ref().unwrap().dir;
                    assert!(dir.join(LEASE).is_file());
                });
            }
        });
        assert_eq!(
            fs::read_dir(folder(&root, false).unwrap()).unwrap().count(),
            0
        );
    }
    #[test]
    fn mixed_files_are_ordered_and_temporary() {
        let data = prepare(&crate::test_output::root(), &[3, 2, 1], read).unwrap();
        let temp = data.scratch.as_ref().unwrap();
        let dir = temp.dir.clone();
        assert_eq!(data.formats[0].0, 15);
        let bytes = &data.formats[0].1;
        assert_eq!(bytes[0], 20);
        assert_eq!(bytes[16], 1);
        let paths = String::from_utf16(
            &bytes[20..]
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(paths.ends_with("\0\0"));
        let paths = paths.trim_end_matches('\0').split('\0').collect::<Vec<_>>();
        assert_eq!(fs::read_to_string(paths[0]).unwrap(), "字3😀");
        assert_eq!(fs::read(paths[1]).unwrap(), read(2).unwrap().1[0].1);
        assert_eq!(fs::read_to_string(paths[2]).unwrap(), "字1😀");
        drop(data);
        assert!(!dir.exists());
    }
    #[test]
    fn recovery_requires_our_marker_and_skips_live_files_and_other_content() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let mut abandoned = Scratch::new(&root).unwrap();
        let file = abandoned.file(0, "txt", b"fixture").unwrap();
        assert!(file.starts_with(root.join("Runtime/SpaceClip")));
        let other = abandoned.dir.join("unrelated.txt");
        fs::write(&other, b"untouched").unwrap();
        let foreign = abandoned.dir.with_file_name("a".repeat(32));
        fs::create_dir(&foreign).unwrap();
        let decoy = foreign.join("0001-剪藏.txt");
        fs::write(&decoy, b"unowned").unwrap();
        recover(&root);
        assert!(file.exists());
        drop(abandoned.lease.take());
        recover(&root);
        assert!(!file.exists() && other.exists() && decoy.exists());
    }
    #[test]
    fn export_uses_archived_bytes_and_never_replaces() {
        let temp = Scratch::new(&crate::test_output::root()).unwrap();
        let existing = temp.dir.join("剪藏-2.png");
        fs::write(&existing, b"original").unwrap();
        assert_eq!(export(&temp.dir, &[1, 2], read).unwrap(), 1);
        let path = temp.dir.join("剪藏-2 (1).png");
        assert_eq!(fs::read(existing).unwrap(), b"original");
        assert_eq!(fs::read(path).unwrap(), read(2).unwrap().1[0].1);
        assert_eq!(export(&temp.dir, &[1], read), Err(NO_IMAGE));
    }
}
