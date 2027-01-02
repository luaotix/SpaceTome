//! Build one ordered transfer away from the window and input threads.
//! Original paths are borrowed. Only our own exported scratch files are ever removed.
use super::{
    activity::Volume,
    media,
    native::{Output, Target},
    original, rich,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use space_core::clip::{Entry, Kind, Parts, HTML_LIMIT, MAX_CONTENT, MAX_TEXT};
use space_core::clipboard_stats::Content;
use std::borrow::Cow;
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
};

pub(super) enum Method {
    Insert(usize, bool),
    Paste(Target, u32, bool),
    Copy(u32),
    Export(PathBuf),
    Drag(u64),
}
pub(super) type Formats = Vec<(u16, Vec<u8>)>;
pub(super) struct Payload {
    pub content: Content,
    pub volume: Volume,
    pub formats: Formats,
    pub scratch: Option<Scratch>,
}
const NO_IMAGE: &str = "所选内容中没有图片";
const READ_IMAGE: &str = "无法读取已保存的图片";
const SAVE: &str = "图片未能全部导出，请检查文件夹权限和剩余空间";
const LARGE: &str = "所选内容过大，请分批操作";
const TEMP: &str = "无法准备拖放文件，请检查临时文件夹";
const EMPTY: &str = "所选内容已变化，请重新选择";

pub(super) fn timestamp(stamp: i64) -> String {
    let date = chrono::DateTime::from_timestamp_millis(stamp)
        .unwrap_or_default()
        .with_timezone(&chrono::Local);
    format!("剪藏-{}", date.format("%Y-%m-%d_%H-%M-%S"))
}

struct Source<'a> {
    data: Cow<'a, [u8]>,
    encoding: original::Encoding,
    name: Option<String>,
    stamp: i64,
    position: usize,
}
impl<'a> Source<'a> {
    fn select(entry: &Entry, parts: &'a Parts, allow_bitmap_file: bool) -> Output<Self> {
        let info = original::info(entry, parts).ok_or(READ_IMAGE)?;
        let (key, bytes) = &parts[info.position];
        let data = if original::bitmap(key) {
            // A DIB has no standalone file encoding. Only materialize a
            // PNG when we actually need to write a file. A clipboard-only
            // batch cannot represent DIBs as original inline images.
            if !allow_bitmap_file {
                return Err("所选内容含 Windows 位图，无法合并复制，请单独复制或拖放");
            }
            Cow::Owned(media::bitmap_png(key, bytes).ok_or(READ_IMAGE)?)
        } else {
            Cow::Borrowed(bytes.as_slice())
        };
        let encoding = original::sniff(&data).ok_or(READ_IMAGE)?;
        let name = original::valid_name(&info.name)
            .then(|| {
                let path = Path::new(&info.name);
                if path
                    .extension()
                    .and_then(|s| s.to_str())
                    .and_then(super::qc::capture::image_format)
                    == Some(encoding.format)
                {
                    info.name.clone()
                } else {
                    path.with_extension(encoding.ext)
                        .to_string_lossy()
                        .into_owned()
                }
            })
            .filter(|s| original::valid_name(s));
        Ok(Self {
            data,
            encoding,
            name,
            stamp: info.captured,
            position: info.position,
        })
    }
    fn save(&self, dir: &Path) -> std::io::Result<(Created, bool)> {
        let mut conflict = false;
        if let Some(name) = &self.name {
            match create(dir, name, &self.data) {
                Ok(path) => return Ok((path, false)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => conflict = true,
                Err(e) => return Err(e),
            }
        }
        let stem = timestamp(self.stamp);
        let ext = self
            .name
            .as_deref()
            .and_then(|s| Path::new(s).extension()?.to_str())
            .unwrap_or(self.encoding.ext);
        for suffix in 0..10_000 {
            let name = if suffix == 0 {
                format!("{stem}.{ext}")
            } else {
                format!("{stem} ({suffix}).{ext}")
            };
            match create(dir, &name, &self.data) {
                Ok(path) => return Ok((path, conflict)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => conflict = true,
                Err(e) => return Err(e),
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }
}
struct Created {
    path: PathBuf,
    id: Option<(u32, u64)>,
}

fn lock_for_disposal(path: &Path) -> std::io::Result<fs::File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(0)
        .open(path)
}
impl Created {
    // Closing the writer commits the Windows last-write timestamp. If
    // anything replaced the file in between, never claim the replacement.
    fn lock(&self) -> std::io::Result<fs::File> {
        let file = lock_for_disposal(&self.path)?;
        if Some(space_platform::checked_file_id(&file)?) != self.id {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(file)
    }
}

fn create(dir: &Path, name: &str, data: &[u8]) -> std::io::Result<Created> {
    if !original::valid_name(name) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let path = dir.join(name);
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&path)
        .map_err(|err| {
            // A directory or a locked file with this name may report
            // access denied. It is a collision only if the name exists.
            if err.kind() == ErrorKind::PermissionDenied && path.symlink_metadata().is_ok() {
                std::io::Error::from(ErrorKind::AlreadyExists)
            } else {
                err
            }
        })?;
    let created = Created {
        path,
        id: space_platform::checked_file_id(&f).ok(),
    };
    if let Err(e) = f.write_all(data).and_then(|()| f.flush()) {
        drop(f);
        if let Ok(locked) = created.lock() {
            let _ = space_platform::delete_on_close(&locked);
        }
        return Err(e);
    }
    Ok(created)
}

#[derive(Default, Debug, PartialEq)]
pub(super) struct Exported {
    pub saved: usize,
    pub conflicts: usize,
    pub failed: usize,
    reasons: Vec<(&'static str, usize)>,
}
impl Exported {
    pub fn summary(&self) -> String {
        let mut summary = format!("已导出 {} 张图片", self.saved);
        if self.conflicts > 0 {
            summary.push_str(&format!("，{} 张重名，已用时间命名", self.conflicts));
        }
        if self.failed > 0 {
            summary.push_str(&format!("，{} 张失败。", self.failed));
            if let [(reason, _)] = self.reasons.as_slice() {
                summary.push_str(reason);
            } else {
                for (i, (reason, count)) in self.reasons.iter().enumerate() {
                    if i > 0 {
                        summary.push('。');
                    }
                    summary.push_str(&format!("{count} 张 · {reason}"));
                }
            }
        }
        summary
    }
}
pub(super) fn export(
    dir: &Path,
    ids: &[i64],
    mut read: impl FnMut(i64) -> Output<(Entry, Parts)>,
) -> Output<Exported> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("请选择有效的导出文件夹");
    }
    let mut result = Exported::default();
    for &id in ids {
        let written = read(id).and_then(|(entry, parts)| {
            if entry.kind != Kind::Image {
                return Ok(None);
            }
            Source::select(&entry, &parts, true)?
                .save(dir)
                .map(|(_, conflict)| Some(conflict))
                .map_err(|e| match e.kind() {
                    ErrorKind::PermissionDenied => "没有文件夹写入权限",
                    ErrorKind::StorageFull => "磁盘空间不足",
                    ErrorKind::AlreadyExists => "同名文件过多",
                    ErrorKind::NotFound => "导出文件夹已不存在",
                    _ => SAVE,
                })
        });
        match written {
            Ok(Some(conflict)) => {
                result.saved += 1;
                result.conflicts += usize::from(conflict);
            }
            Ok(None) => {}
            Err(reason) => {
                result.failed += 1;
                if let Some((_, count)) = result.reasons.iter_mut().find(|(r, _)| *r == reason) {
                    *count += 1;
                } else {
                    result.reasons.push((reason, 1));
                }
            }
        }
    }
    if result.saved + result.failed == 0 {
        return Err(NO_IMAGE);
    }
    Ok(result)
}

/// Windows destinations can finish copying after the drop returns. Hold a
/// short lease, then delete just the files we created, never a directory tree.
pub(super) struct Scratch {
    dir: PathBuf,
    lease: Option<fs::File>,
}
const LEASE: &str = ".transfer-v1";
const OWNER: &[u8] = b"SpaceTome clipboard transfer v1\n";
const MANIFEST: &[u8] = b"SpaceTome clipboard transfer v2\n";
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
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct FileStamp {
    identity: (u32, u64),
    length: u64,
    created: u64,
    written: u64,
}
impl FileStamp {
    fn read(file: &fs::File) -> std::io::Result<Self> {
        use std::os::windows::fs::MetadataExt;
        let identity = space_platform::checked_file_id(file)?;
        let info = file.metadata()?;
        Ok(Self {
            identity,
            length: info.len(),
            created: info.creation_time(),
            written: info.last_write_time(),
        })
    }
}
fn remove_owned(dir: &Path) -> std::io::Result<()> {
    let parent = dir.parent().ok_or(ErrorKind::InvalidInput)?;
    let profile = parent.ancestors().nth(2).ok_or(ErrorKind::InvalidInput)?;
    if folder(profile, false)? != parent {
        return Err(ErrorKind::InvalidInput.into());
    }
    space_storage::checked_dir(dir)?;
    let marker = dir.join(LEASE);
    // A live drag/paste retains an exclusive handle. A crash releases it.
    let mut owner = OpenOptions::new()
        .access_mode(windows_sys::Win32::Foundation::GENERIC_READ | DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(0)
        .open(&marker)?;
    space_platform::checked_file_id(&owner)?;
    if owner.metadata()?.len() > 4 * 1024 * 1024 {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut stamp = vec![];
    owner.read_to_end(&mut stamp)?;
    let mut owned = std::collections::BTreeMap::new();
    let legacy = stamp == OWNER;
    if !legacy {
        let lines = stamp.strip_prefix(MANIFEST).ok_or(ErrorKind::InvalidData)?;
        // A crash may leave one incomplete trailing append. Never claim
        // its file, and still recover all complete preceding records.
        for line in lines
            .split_inclusive(|b| *b == b'\n')
            .filter(|v| v.ends_with(b"\n"))
        {
            let (name, stamp): (String, FileStamp) = serde_json::from_slice(line)?;
            if !original::valid_name(&name) || name == LEASE {
                return Err(ErrorKind::InvalidData.into());
            }
            owned.insert(name, stamp);
        }
    }
    let mut other = false;
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        if name == LEASE {
            continue;
        }
        let Some(name) = name.to_str() else {
            other = true;
            continue;
        };
        if !(if legacy {
            file_name(name)
        } else {
            owned.contains_key(name)
        }) {
            other = true;
            continue;
        }
        let Ok(file) = lock_for_disposal(&item.path()) else {
            other = true;
            continue;
        };
        let Ok(actual) = FileStamp::read(&file) else {
            other = true;
            continue;
        };
        if legacy || owned.get(name) == Some(&actual) {
            space_platform::delete_on_close(&file)?;
        } else {
            other = true;
        }
    }
    if !other {
        space_platform::delete_on_close(&owner)?;
        drop(owner);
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
                f.write_all(MANIFEST)?;
                f.sync_all()?;
                Ok(f)
            })
            .map_err(|_| TEMP)?;
        Ok(Self {
            dir,
            lease: Some(lease),
        })
    }
    fn file(&mut self, index: usize, ext: &str, bytes: &[u8]) -> Output<PathBuf> {
        let name = format!("{:04}-剪藏.{ext}", index + 1);
        if !file_name(&name) {
            return Err(TEMP);
        }
        let path = create(&self.dir, &name, bytes).map_err(|_| TEMP)?;
        self.register(path)
    }
    fn register(&mut self, created: Created) -> Output<PathBuf> {
        let file = created.lock().map_err(|_| TEMP)?;
        let path = created.path;
        let mut record = || -> std::io::Result<()> {
            let stamp = FileStamp::read(&file)?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(ErrorKind::InvalidData)?;
            let f = self.lease.as_mut().ok_or(ErrorKind::NotConnected)?;
            let mut line = serde_json::to_vec(&(name, stamp))?;
            line.push(b'\n');
            f.write_all(&line)?;
            f.flush()
        };
        if record().is_err() {
            let _ = space_platform::delete_on_close(&file);
            return Err(TEMP);
        }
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
    method: &Method,
    mut read: impl FnMut(i64) -> Output<(Entry, Parts)>,
) -> Output<Payload> {
    if ids.is_empty() {
        return Err(EMPTY);
    }
    // The clipboard can outlive the program. Only paste and drag may use
    // leased files. A mixed explicit copy carries paths inline instead.
    let text_only = matches!(method, Method::Paste(_, _, true));
    let copy = matches!(method, Method::Copy(_));
    let temporary = !text_only && !copy;
    let mut scratch = None;
    let mut plain = String::new();
    let mut words = Vec::new();
    let mut files = vec![Vec::new(); ids.len()];
    let mut originals = false;
    let mut path_bytes = 0;
    let mut image_bytes = 0;
    let mut volume = Volume::default();
    let mut content = None;
    let mut html = String::new();
    let mut formatted = false;
    let single_drag = ids.len() == 1 && matches!(method, Method::Drag(_));
    let mut formats = Vec::new();
    // Maintain a bounded fallback for formats that expand when encoded.
    let mut use_html = !text_only;
    for (i, &id) in ids.iter().enumerate() {
        let (item, parts) = read(id)?;
        let kind = Content::from(item.kind);
        content = Some(match content {
            Some(v) if v != kind => Content::Mixed,
            _ => kind,
        });
        let v = Volume::item(&item);
        volume.characters += v.characters;
        volume.images += v.images;
        volume.files += v.files;
        if html.len() > HTML_LIMIT {
            html.clear();
            use_html = false;
        }
        if use_html && i > 0 {
            html.push_str("<br>");
        }
        if item.kind == Kind::Files {
            files[i] = super::files::paths(&parts)?;
            originals = true;
            let names = files[i]
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\r\n");
            if !plain.is_empty() {
                plain.push_str("\r\n");
            }
            plain.push_str(&names);
            if use_html {
                rich::escape(&names, &mut html);
            }
            if plain.len() > MAX_TEXT {
                return Err(LARGE);
            }
            path_bytes += parts[0].1.len();
            if path_bytes > MAX_TEXT || path_bytes + image_bytes > MAX_CONTENT {
                return Err(LARGE);
            }
        } else if item.kind == Kind::Image {
            if text_only {
                return Err("选区含图片，无法全部转换成纯文本");
            }
            let image = Source::select(&item, &parts, temporary)?;
            let data = image.data.as_ref();
            image_bytes += data.len();
            if path_bytes + image_bytes > MAX_CONTENT {
                return Err(LARGE);
            }
            if single_drag {
                let (name, raw) = &parts[image.position];
                let id = super::native::encoded_id(name, raw).ok_or(READ_IMAGE)?;
                formats.push((id, raw.clone()));
            }
            if use_html
                && !original::bitmap(&parts[image.position].0)
                && html.len() + data.len().div_ceil(3) * 4 + 96 < HTML_LIMIT
            {
                formatted = true;
                html.push_str(&format!(
                    "<img alt=\"图片\" src=\"data:{};base64,",
                    image.encoding.mime
                ));
                STANDARD.encode_string(data, &mut html);
                html.push_str("\">");
            } else {
                use_html = false;
                html.clear();
            }
            if temporary {
                if scratch.is_none() {
                    scratch = Some(Scratch::new(profile)?)
                }
                let temp = scratch.as_mut().unwrap();
                let (path, _) = image.save(&temp.dir).map_err(|_| TEMP)?;
                files[i].push(temp.register(path)?);
            }
        } else {
            let address = if item.kind == Kind::Link {
                item.link.as_str()
            } else {
                ""
            };
            if single_drag {
                // A single item can retain the source formatting. Batches
                // need one combined HTML document in visual order instead.
                for name in ["HTML Format", "Rich Text Format"] {
                    if let Some((_, bytes)) = parts
                        .iter()
                        .find(|(key, b)| key.eq_ignore_ascii_case(name) && !b.is_empty())
                    {
                        if let Some(id) = super::native::format_id(name) {
                            formats.push((id, bytes.clone()));
                            if name == "HTML Format" {
                                use_html = false;
                            }
                        }
                    }
                }
                if !address.is_empty() {
                    if let Some(id) = super::native::format_id("UniformResourceLocatorW") {
                        formats.push((id, media::utf16(address)));
                    }
                }
            }
            let mut text = item.body;
            if text.is_empty() {
                text.push_str(address);
            } else if ids.len() > 1 && !address.is_empty() && !text.contains(address) {
                // A browser may supply only the title as Unicode text and the
                // destination as a separate URL format. A batch loses that format.
                text.push_str("\r\n");
                text.push_str(address);
            }
            if text.is_empty() {
                if single_drag && !formats.is_empty() {
                    continue;
                }
                return Err("部分富文本没有纯文字，请单独粘贴该条目");
            }
            if plain.len() + text.len() + usize::from(!plain.is_empty()) * 2 > MAX_TEXT {
                return Err(LARGE);
            }
            if !plain.is_empty() {
                plain.push_str("\r\n");
            }
            if use_html {
                if let Some(doc) = matches!(item.kind, Kind::Rich | Kind::Link)
                    .then(|| rich::Document::display(&parts, address, MAX_TEXT))
                    .flatten()
                    .filter(|d| !d.truncated)
                {
                    doc.append_html(&mut html);
                    formatted = true;
                } else {
                    rich::escape(&text, &mut html);
                }
            }
            plain.push_str(&text);
            if temporary {
                words.push((i, text));
            }
        }
    }
    if originals && !words.is_empty() && scratch.is_none() {
        scratch = Some(Scratch::new(profile)?);
    }
    if let Some(temp) = scratch.as_mut() {
        for (i, text) in words {
            files[i].push(temp.file(i, "txt", text.as_bytes())?);
        }
    }
    if (!text_only && content == Some(Content::Files)) || scratch.is_some() {
        let paths: Vec<_> = files.into_iter().flatten().collect();
        if paths.len() > super::files::MAX_PATHS {
            return Err(LARGE);
        }
        formats.push((15, file_drop(&paths)));
    }
    if !plain.is_empty() {
        formats.push((13, media::utf16(&plain)));
    }
    let mut has_html = false;
    if use_html && formatted && html.len() <= HTML_LIMIT {
        if let Some(id) = super::native::format_id("HTML Format") {
            formats.push((id, rich::clipboard_html(&html)));
            has_html = true;
        }
    }
    if copy && image_bytes > 0 && !has_html {
        return Err("所选图片无法合并复制，请分批粘贴、拖出或导出");
    }
    // Prefer the complete inline representation in editors. Explorer still
    // receives CF_HDROP, including the original files, in selection order.
    Ok(Payload {
        formats,
        scratch,
        content: content.ok_or(EMPTY)?,
        volume,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn archive(name: &str, bytes: &[u8]) -> (Entry, Parts) {
        let input = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&input).unwrap();
        let path = input.join(name);
        fs::write(&path, bytes).unwrap();
        let (command, mut parts) = media::file(&path, "测试", 1712345678123)
            .ok()
            .unwrap_or_else(|| panic!("capture {name}"));
        let space_core::clip::Command::Save { entry, .. } = command else {
            unreachable!()
        };
        fs::remove_file(path).unwrap();
        parts.retain(|(n, _)| n != "@thumb");
        (entry, parts)
    }

    #[test]
    fn all_encodings_survive_copy_drag_export_and_loss_of_original() {
        for (key, ext, expected, anim) in [
            ("png", "png", "PNG", false),
            ("jpeg", "jpeg", "JPEG", false),
            ("bmp", "bmp", "BMP", false),
            ("tif", "tif", "TIFF", false),
            ("gif", "gif", "GIF", false),
            ("webp", "webp", "WebP", false),
            ("ico", "ico", "ICO", false),
            ("avif", "avif", "AVIF", false),
            ("animated.gif", "gif", "GIF", true),
            ("animated.webp", "webp", "WebP", true),
            ("apng", "png", "PNG", true),
            ("animated.avif", "avif", "AVIF", true),
        ] {
            let root = crate::test_output::root().join(space_platform::random_id().unwrap());
            fs::create_dir(&root).unwrap();
            let bytes = crate::clip::sample(key);
            let name = format!("春日风景.{ext}");
            let (mut entry, parts) = archive(&name, &bytes);
            let info = entry.image().unwrap();
            assert_eq!(
                (&info.format[..], info.animated, info.size),
                (expected, anim, bytes.len()),
                "{key}"
            );
            assert_eq!(info.name, name);
            assert!(
                media::Pixels::single(&parts[info.position]).is_some(),
                "{key}"
            );
            let mime = original::sniff(&bytes).unwrap().mime;
            entry.title = "a custom title".into();
            entry.stamp += 12345678;
            let get = |_| Ok((entry.clone(), parts.clone()));
            let drag = prepare(&root, &[2], &Method::Drag(0), get).unwrap();
            let file = drag.scratch.as_ref().unwrap().dir.join(&name);
            assert_eq!(fs::read(&file).unwrap(), bytes);
            assert!(drag.formats.iter().any(|(_, b)| *b == bytes));
            assert!(!drag.formats.iter().any(|(id, _)| [8, 17].contains(id)));
            drop(drag);
            assert!(!file.exists());
            let copy = prepare(&root, &[1, 2], &Method::Copy(0), |id| {
                if id == 1 {
                    read(id)
                } else {
                    get(id)
                }
            })
            .unwrap();
            let html = copy.formats.iter().find(|(id, _)| *id >= 0xc000).unwrap();
            let inline = format!("data:{mime};base64,{}", STANDARD.encode(&bytes));
            assert!(std::str::from_utf8(&html.1).unwrap().contains(&inline));
            assert!(copy.scratch.is_none());
            let report = export(&root, &[2, 2, 2], get).unwrap();
            assert_eq!((report.saved, report.conflicts, report.failed), (3, 2, 0));
            let stamp = timestamp(1712345678123);
            for file in [name, format!("{stamp}.{ext}"), format!("{stamp} (1).{ext}")] {
                assert_eq!(fs::read(root.join(file)).unwrap(), bytes);
            }
        }
    }
    #[test]
    fn avif_without_cover_keeps_the_original_sequence() {
        let mut bytes = crate::clip::sample("animated.avif");
        let start = bytes.windows(4).position(|s| s == b"meta").unwrap();
        bytes[start..start + 4].copy_from_slice(b"free");
        let (entry, parts) = archive("动画.avif", &bytes);
        assert_eq!((entry.width, entry.height), (32, 24));
        assert!(entry.image().unwrap().animated);
        assert!(media::Pixels::single(&parts[0]).is_none());
        assert_eq!(
            Source::select(&entry, &parts, true).unwrap().data.as_ref(),
            bytes.as_slice()
        );
    }

    #[test]
    fn corrected_extensions_and_integrity_check_prevent_misleading_exports() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let bytes = crate::clip::sample("animated.webp");
        let (entry, mut parts) = archive("猫猫摇头.jpg", &bytes);
        assert!(
            export(&root, &[1], |_| Ok((entry.clone(), parts.clone())))
                .unwrap()
                .failed
                == 0
        );
        assert_eq!(fs::read(root.join("猫猫摇头.webp")).unwrap(), bytes);
        parts[0].1[49] ^= 1;
        assert!(Source::select(&entry, &parts, true).is_err());
        let results = export(&root, &[1, 2], |id| {
            if id == 1 {
                Ok((entry.clone(), parts.clone()))
            } else {
                read(id)
            }
        })
        .unwrap();
        assert_eq!(
            (results.saved, results.failed, results.reasons),
            (1, 1, vec![(READ_IMAGE, 1)])
        );
        let (mut legacy, parts) = read(2).unwrap();
        legacy.title = "旧图库.png".into();
        assert_eq!(
            Source::select(&legacy, &parts, true)
                .unwrap()
                .name
                .as_deref(),
            Some("旧图库.png")
        );
        for bad in [
            "",
            "AUX.jpg",
            "com1.png",
            "LPT².png",
            "猫.png.",
            "../文件.png",
            "分区:图片.png",
            "普通标题",
        ] {
            legacy.title = bad.into();
            assert!(Source::select(&legacy, &parts, true)
                .unwrap()
                .name
                .is_none());
        }
    }
    fn read(id: i64) -> Output<(Entry, Parts)> {
        if id == 2 {
            Ok((
                Entry {
                    id,
                    kind: Kind::Image,
                    title: "../../../source.png".into(),
                    ..Default::default()
                },
                vec![("PNG".into(), crate::clip::sample("png"))],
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
    fn native_bitmap_needs_an_explicit_file_destination_for_png() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let (entry, parts) = read(2).unwrap();
        let raw = media::dib(&parts).unwrap();
        let get = |id| {
            if id == 2 {
                Ok((entry.clone(), vec![("CF_DIB".into(), raw.clone())]))
            } else {
                read(id)
            }
        };
        let err = prepare(&root, &[1, 2], &Method::Copy(0), get)
            .err()
            .unwrap();
        assert!(err.contains("Windows 位图"));
        assert!(!root.join("Runtime").exists());
        let drag = prepare(&root, &[2], &Method::Drag(0), get).unwrap();
        assert!(drag
            .formats
            .iter()
            .any(|(id, data)| *id == 8 && data == &raw));
        assert!(drag.formats.iter().all(|(id, _)| [8, 15].contains(id)));
        let file = drag
            .scratch
            .as_ref()
            .unwrap()
            .dir
            .join(format!("{}.png", timestamp(0)));
        assert!(fs::read(&file).unwrap().starts_with(b"\x89PNG"));
        assert_eq!(export(&root, &[2], get).unwrap().saved, 1);
        assert_eq!(
            fs::read(&file).unwrap(),
            fs::read(root.join(file.file_name().unwrap())).unwrap()
        );
        drop(drag);
        assert!(!file.exists());
    }
    #[test]
    fn single_drag_has_native_formats_and_fallbacks() {
        let profile = crate::test_output::root();
        let drag = Method::Drag(42);
        let text = prepare(&profile, &[1], &drag, read).unwrap();
        assert_eq!(text.formats, vec![(13, media::utf16("字1😀"))]);
        assert!(text.scratch.is_none());
        let image = prepare(&profile, &[2], &drag, read).unwrap();
        assert!(image.scratch.is_some());
        let named = |s| super::super::native::format_id(s).unwrap();
        for id in [15, named("PNG"), named("HTML Format")] {
            assert!(image.formats.iter().any(|v| v.0 == id));
        }
        let html = rich::clipboard_html("<strong>标题</strong>");
        let rtf = br"{\rtf1 heading}".to_vec();
        let url = "https://example.org/book";
        let link = prepare(&profile, &[3], &drag, |_| {
            Ok((
                Entry {
                    kind: Kind::Link,
                    body: "标题".into(),
                    link: url.into(),
                    ..Default::default()
                },
                vec![
                    ("HTML Format".into(), html.clone()),
                    ("Rich Text Format".into(), rtf.clone()),
                ],
            ))
        })
        .unwrap();
        for (id, bytes) in [
            (13, media::utf16("标题")),
            (named("HTML Format"), html),
            (named("Rich Text Format"), rtf),
            (named("UniformResourceLocatorW"), media::utf16(url)),
        ] {
            assert_eq!(link.formats.iter().filter(|v| v.0 == id).count(), 1);
            assert!(link.formats.contains(&(id, bytes)));
        }
    }
    #[test]
    fn text_is_one_ordered_drop() {
        let data = prepare(&crate::test_output::root(), &[3, 1], &Method::Copy(0), read).unwrap();
        assert_eq!(data.formats, vec![(13, media::utf16("字3😀\r\n字1😀"))]);
        assert!(data.scratch.is_none());
    }

    fn file_or_text(id: i64) -> Output<(Entry, Parts)> {
        if id != 4 {
            return read(id);
        }
        let paths = media::utf16(r"C:\归档\信件.txt");
        Ok((
            Entry {
                id,
                kind: Kind::Files,
                ..Default::default()
            },
            vec![(space_core::clip::FILE_PATHS.into(), paths)],
        ))
    }

    #[test]
    fn copying_mixed_content_does_not_create_or_publish_leased_paths() {
        // No such profile. A durable clipboard copy must not need scratch storage.
        let root = crate::test_output::root().join("missing");
        for (order, expected) in [
            ([4, 1], "C:\\归档\\信件.txt\r\n字1😀"),
            ([1, 4], "字1😀\r\nC:\\归档\\信件.txt"),
        ] {
            let copy = prepare(&root, &order, &Method::Copy(0), file_or_text).unwrap();
            assert!(copy.scratch.is_none());
            assert_eq!(copy.formats, vec![(13, media::utf16(expected))]);
            assert_eq!(copy.content, Content::Mixed);
        }
        let mixed = prepare(&root, &[2, 4, 1], &Method::Copy(0), file_or_text).unwrap();
        assert!(mixed.scratch.is_none());
        assert!(mixed.formats.iter().all(|(id, _)| *id != 15));
        let html = mixed.formats.iter().find(|(id, _)| *id >= 0xc000).unwrap();
        let html = std::str::from_utf8(&html.1).unwrap();
        assert!(
            html.contains("data:image/png;base64,")
                && html.contains(r"C:\归档\信件.txt")
                && html.contains("字1😀")
        );
        let files = prepare(&root, &[4], &Method::Copy(0), file_or_text).unwrap();
        assert_eq!(files.formats[0].0, 15);
        assert!(files.scratch.is_none());
        let too_large = prepare(&root, &[1, 2], &Method::Copy(0), |id| {
            let (entry, mut parts) = read(id)?;
            if id == 2 {
                parts[0].1.resize(24 * 1024 * 1024, 0);
            }
            Ok((entry, parts))
        });
        assert!(too_large.is_err(), "do not silently drop the picture");
        assert!(!root.exists());
    }

    #[test]
    fn file_then_picture_and_picture_then_file_share_the_same_budget() {
        let root = crate::test_output::root();
        for order in [[4, 2], [2, 4]] {
            let data = prepare(&root, &order, &Method::Drag(0), |id| {
                let (e, mut parts) = file_or_text(id)?;
                if id == 2 {
                    parts[0].1.resize(MAX_TEXT + 1, 0);
                }
                Ok((e, parts))
            })
            .unwrap();
            assert_eq!(data.formats[0].0, 15);
            assert!(data.scratch.is_some());
        }
    }
    #[test]
    fn mixed_link_representations_keep_each_address_once() {
        let address = "https://example.org/view?p=1&lang=zh";
        let article = |id| {
            let label = if id == 1 { "远山" } else { address };
            Ok((
                Entry {
                    id,
                    kind: Kind::Link,
                    body: label.to_owned(),
                    link: address.into(),
                    ..Default::default()
                },
                vec![(
                    "HTML Format".into(),
                    rich::clipboard_html(&format!("<b>{label}</b>")),
                )],
            ))
        };
        let data = prepare(
            &crate::test_output::root(),
            &[1, 2],
            &Method::Copy(0),
            article,
        )
        .unwrap();
        assert_eq!(
            data.formats[0],
            (13, media::utf16(&format!("远山\r\n{address}\r\n{address}")))
        );
        let html = std::str::from_utf8(&data.formats[1].1).unwrap();
        assert_eq!(
            html.matches("https://example.org/view?p=1&amp;lang=zh")
                .count(),
            2
        );
        assert!(html.contains("远山"));
        let plain = prepare(
            &crate::test_output::root(),
            &[1],
            &Method::Paste(Target::default(), 0, true),
            article,
        )
        .unwrap();
        assert_eq!(plain.formats, vec![(13, media::utf16("远山"))]);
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
                    let item = prepare(&root, &[2, 1], &Method::Drag(0), read).unwrap();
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
        let data = prepare(
            &crate::test_output::root(),
            &[3, 2, 1],
            &Method::Drag(0),
            read,
        )
        .unwrap();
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
        let (_, html) = data.formats.iter().find(|(id, _)| *id > 0xbfff).unwrap();
        let html = std::str::from_utf8(html).unwrap();
        assert!(
            html.find("字3😀") < html.find("data:image/png;base64,")
                && html.find("data:image/png;base64,") < html.find("字1😀")
        );
        assert_eq!(data.content, Content::Mixed);
        assert_eq!(data.volume.images, 1);
        assert!(prepare(
            &crate::test_output::root(),
            &[3, 2, 1],
            &Method::Paste(Target::default(), 0, true),
            read
        )
        .is_err());
        drop(data);
        assert!(!dir.exists());
    }
    #[test]
    fn never_enroll_a_replacement_or_reopen_a_name_after_validating_it() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let mut scratch = Scratch::new(&root).unwrap();
        let created = create(&scratch.dir, "original.webp", b"copied").unwrap();
        let path = created.path.clone();
        let other = root.join("other.webp");
        fs::write(&other, b"theirs").unwrap();
        fs::rename(&other, &path).unwrap();
        assert!(scratch.register(created).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"theirs");
        let owned = scratch.file(0, "txt", b"data").unwrap();
        let handle = lock_for_disposal(&owned).unwrap();
        let _stamp = FileStamp::read(&handle).unwrap();
        assert!(fs::rename(&path, &owned).is_err());
        space_platform::delete_on_close(&handle).unwrap();
        drop(handle);
        assert!(!owned.exists());
        drop(scratch);
        assert_eq!(fs::read(&path).unwrap(), b"theirs");
    }

    #[test]
    fn recover_completed_files_even_if_the_last_manifest_append_was_interrupted() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let mut scratch = Scratch::new(&root).unwrap();
        let committed = scratch.file(0, "txt", b"complete").unwrap();
        let extra = scratch.dir.join("unlisted.txt");
        fs::write(&extra, b"preserve").unwrap();
        let mut lease = scratch.lease.take().unwrap();
        lease.write_all(br#"["unlisted.txt",{"identity":"#).unwrap();
        drop(lease);
        recover(&root);
        assert!(!committed.exists());
        assert_eq!(fs::read(&extra).unwrap(), b"preserve");
    }

    #[test]
    fn recovery_requires_our_marker_and_skips_live_files_and_other_content() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let mut abandoned = Scratch::new(&root).unwrap();
        let file = abandoned.file(0, "txt", b"fixture").unwrap();
        assert!(file.starts_with(root.join("Runtime/SpaceClip")));
        let replacement = abandoned.file(1, "txt", b"initial").unwrap();
        let user_file = root.join("other.txt");
        fs::write(&user_file, b"updated").unwrap();
        fs::rename(&user_file, &replacement).unwrap();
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
        assert_eq!(fs::read(&replacement).unwrap(), b"updated");
        let legacy = abandoned.dir.with_file_name("b".repeat(32));
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join(LEASE), OWNER).unwrap();
        fs::write(legacy.join("0001-剪藏.png"), b"legacy").unwrap();
        let unrelated = legacy.join("原件.png");
        fs::write(&unrelated, b"untouched").unwrap();
        recover(&root);
        assert!(unrelated.exists() && !legacy.join("0001-剪藏.png").exists());
    }
    #[test]
    fn reports_every_failure_type_and_avoids_a_same_name_directory() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let label = "PixPin_2027-01-02_15-32-18.png";
        fs::create_dir(root.join(label)).unwrap();
        let (item, parts) = archive(label, &crate::clip::sample("png"));
        let summary = export(&root, &[1, 2, 3, 4], |id| match id {
            1 => Ok((item.clone(), parts.clone())),
            2 | 3 => Err(READ_IMAGE),
            _ => Err("记录已移除"),
        })
        .unwrap();
        assert_eq!(
            (summary.saved, summary.conflicts, summary.failed),
            (1, 1, 3)
        );
        assert!(root.join(label).is_dir());
        assert_eq!(
            fs::read(root.join(format!("{}.png", timestamp(1712345678123)))).unwrap(),
            parts[0].1
        );
        assert!(summary.summary().contains(READ_IMAGE) && summary.summary().contains("记录已移除"));
        assert_eq!(summary.reasons, vec![(READ_IMAGE, 2), ("记录已移除", 1)]);
    }
    #[test]
    fn export_uses_archived_bytes_and_never_replaces() {
        let temp = Scratch::new(&crate::test_output::root()).unwrap();
        let existing = temp.dir.join(format!("{}.png", timestamp(0)));
        fs::write(&existing, b"original").unwrap();
        assert_eq!(export(&temp.dir, &[1, 2], read).unwrap().conflicts, 1);
        let path = temp.dir.join(format!("{} (1).png", timestamp(0)));
        assert_eq!(fs::read(existing).unwrap(), b"original");
        assert_eq!(fs::read(path).unwrap(), read(2).unwrap().1[0].1);
        assert_eq!(export(&temp.dir, &[1], read), Err(NO_IMAGE));
    }
}
