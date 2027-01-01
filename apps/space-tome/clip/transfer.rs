//! Build one ordered transfer away from the window and input threads.
//! Original paths are borrowed. Only our own exported scratch files are ever removed.
use super::{
    activity::Volume,
    media,
    native::{Output, Target},
    rich,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use space_core::clip::{Entry, Kind, Parts, MAX_CONTENT, MAX_TEXT};
use space_core::clipboard_stats::Content;
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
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
    const HTML_LIMIT: usize = 32 * 1024 * 1024;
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
            let data = png(&parts)?;
            image_bytes += data.len();
            if path_bytes + image_bytes > MAX_CONTENT {
                return Err(LARGE);
            }
            if single_drag {
                // Editors can take pixels directly. Explorer still gets a
                // leased PNG file and HTML editors get an inline fallback.
                if let Some(id) = super::native::format_id("PNG") {
                    formats.push((id, data.to_vec()));
                }
                if let Some((name, dib)) = parts.iter().find(|(name, b)| {
                    matches!(name.as_str(), "CF_DIB" | "CF_DIBV5") && !b.is_empty()
                }) {
                    formats.push((if name == "CF_DIB" { 8 } else { 17 }, dib.clone()));
                } else if let Some(dib) = media::dib(&parts) {
                    formats.push((8, dib));
                }
            }
            if use_html && html.len() + data.len().div_ceil(3) * 4 < HTML_LIMIT {
                formatted = true;
                html.push_str("<img alt=\"图片\" src=\"data:image/png;base64,");
                STANDARD.encode_string(&data, &mut html);
                html.push_str("\">");
            } else {
                use_html = false;
                html.clear();
            }
            if temporary {
                if scratch.is_none() {
                    scratch = Some(Scratch::new(profile)?);
                }
                files[i].push(scratch.as_mut().unwrap().file(i, "png", &data)?);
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
