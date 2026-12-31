//! Convert an already captured format set outside the clipboard lock.
//! Neither previews nor URL detection may fetch a remote resource.
use super::qc::{capture::*, hash::hash_format_set};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use space_core::clip::*;
use std::{
    io::{Cursor, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::*;

const MAX_PIXELS: u64 = 24_000_000;
const MAX_FILE: u64 = 48 * 1024 * 1024;

pub(super) struct Pixels {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
    pub original_bytes: i64,
}
impl Pixels {
    fn new(image: DynamicImage) -> Self {
        let mut data = image.into_rgba8();
        for p in data.pixels_mut() {
            let a = u32::from(p.0[3]);
            for c in &mut p.0[..3] {
                *c = ((u32::from(*c) * a + 255 * (255 - a)) / 255) as u8;
            }
            p.0.swap(0, 2);
            p.0[3] = 255;
        }
        Self {
            width: data.width() as i32,
            height: data.height() as i32,
            bgra: data.into_raw(),
            original_bytes: 0,
        }
    }
    pub fn thumbnail(bytes: &[u8]) -> Option<Self> {
        decode("PNG", bytes, 256 * 256).map(Self::new)
    }
    pub fn card(parts: &Parts) -> Option<Self> {
        Self::scaled(parts, 960, 540)
    }
    pub fn preview(parts: &Parts) -> Option<Self> {
        Self::scaled(parts, 1600, 1200)
    }
    fn scaled(parts: &Parts, w: u32, h: u32) -> Option<Self> {
        let (image, original_bytes) = picture_data(parts)?;
        let scaled = if image.width() > w || image.height() > h {
            image.thumbnail(w, h)
        } else {
            image
        };
        Some(Self {
            original_bytes,
            ..Self::new(scaled)
        })
    }
}

fn decode(name: &str, bytes: &[u8], pixels: u64) -> Option<DynamicImage> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(192 * 1024 * 1024);
    let src = Cursor::new(bytes);
    let mut decoder: Box<dyn ImageDecoder + '_> = match name {
        "CF_DIB" | "CF_DIBV5" => {
            Box::new(image::codecs::bmp::BmpDecoder::new_without_file_header(src).ok()?)
        }
        _ => {
            let mut r = ImageReader::new(src).with_guessed_format().ok()?;
            r.limits(limits.clone());
            Box::new(r.into_decoder().ok()?)
        }
    };
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > pixels {
        return None;
    }
    decoder.set_limits(limits).ok()?;
    DynamicImage::from_decoder(decoder).ok()
}
fn picture(parts: &Parts) -> Option<DynamicImage> {
    picture_data(parts).map(|pair| pair.0)
}
pub(super) fn ranked_images<T>(parts: &[(String, T)]) -> Vec<&(String, T)> {
    let mut formats: Vec<_> = parts
        .iter()
        .filter(|(name, _)| {
            matches!(name.as_str(), "CF_DIB" | "CF_DIBV5")
                || image_format(name).is_some()
                || name.eq_ignore_ascii_case("JFIF")
        })
        .collect();
    formats.sort_by_key(|(name, _)| image_format_priority(name));
    formats
}
fn picture_data(parts: &Parts) -> Option<(DynamicImage, i64)> {
    ranked_images(parts)
        .into_iter()
        .find_map(|(name, data)| decode(name, data, MAX_PIXELS).map(|img| (img, data.len() as i64)))
}
pub(super) fn export_png(parts: &Parts) -> Option<Vec<u8>> {
    png(&picture(parts)?)
}
fn png(image: &DynamicImage) -> Option<Vec<u8>> {
    let mut data = Cursor::new(Vec::new());
    image.write_to(&mut data, ImageFormat::Png).ok()?;
    Some(data.into_inner())
}
// Standard 24-bit DIB for legacy targets. Keep the original PNG (including alpha) alongside it.
pub(super) fn dib(parts: &Parts) -> Option<Vec<u8>> {
    let image = Pixels::new(picture(parts)?);
    let row = (image.width as usize * 3 + 3) & !3;
    let mut bytes = vec![0u8; 40 + row * image.height as usize];
    bytes[0..4].copy_from_slice(&40u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&image.width.to_le_bytes());
    bytes[8..12].copy_from_slice(&image.height.to_le_bytes());
    bytes[12..14].copy_from_slice(&1u16.to_le_bytes());
    bytes[14..16].copy_from_slice(&24u16.to_le_bytes());
    for (s, d) in image
        .bgra
        .chunks_exact(image.width as usize * 4)
        .rev()
        .zip(bytes[40..].chunks_mut(row))
    {
        for (p, q) in s.chunks_exact(4).zip(d.chunks_exact_mut(3)) {
            q.copy_from_slice(&p[..3]);
        }
    }
    Some(bytes)
}

pub(super) fn wide(bytes: &[u8]) -> String {
    char::decode_utf16(
        bytes
            .chunks_exact(2)
            .map(|u| u16::from_le_bytes([u[0], u[1]]))
            .take_while(|u| *u != 0),
    )
    .map(|ch| ch.unwrap_or(char::REPLACEMENT_CHARACTER))
    .collect()
}
pub(super) fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
fn text(parts: &Parts) -> String {
    for name in [
        "CF_UNICODETEXT",
        "text/plain;charset=utf-8",
        "text/plain",
        "CF_TEXT",
        "CF_OEMTEXT",
    ] {
        if let Some((_, bytes)) = parts.iter().find(|x| x.0.eq_ignore_ascii_case(name)) {
            let val = if name == "CF_UNICODETEXT" {
                wide(bytes)
            } else {
                String::from_utf8_lossy(bytes.split(|b| *b == 0).next().unwrap_or_default())
                    .into_owned()
            };
            if !val.is_empty() {
                return val;
            }
        }
    }
    String::new()
}
fn address(value: &str) -> Option<String> {
    let value = value.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '\u{feff}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\0')
    });
    if value.len() > 32768
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"'))
    {
        return None;
    }
    let host = if let Some((scheme, rest)) = value.split_once("://") {
        if !matches!(
            scheme.to_ascii_lowercase().as_str(),
            "http" | "https" | "ftp"
        ) {
            return None;
        }
        rest
    } else if value
        .get(..4)
        .is_some_and(|s| s.eq_ignore_ascii_case("www."))
    {
        value
    } else {
        return None;
    };
    let first = host.split(['/', '?', '#']).next()?;
    if first.is_empty() || first.starts_with('.') || first.ends_with('@') {
        return None;
    }
    Some(value.to_owned())
}
fn link(parts: &Parts, body: &str) -> String {
    if let Some(url) = address(body) {
        return url;
    }
    for (name, bytes) in parts {
        let value = match name.to_ascii_lowercase().as_str() {
            "uniformresourcelocatorw" | "text/x-moz-url" => wide(bytes),
            "uniformresourcelocator" | "text/uri-list" => {
                String::from_utf8_lossy(bytes).into_owned()
            }
            _ => continue,
        };
        if let Some(url) = value.lines().find_map(address) {
            return url;
        }
    }
    String::new()
}
fn title(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .chars()
        .take(150)
        .collect()
}
pub(super) fn record(
    captured: CapturedClipboard,
    slot: u8,
    stamp: i64,
) -> Option<(Command, Parts)> {
    let parts = captured
        .formats
        .into_iter()
        .filter(|f| f.restore_state == RestoreState::Restorable)
        .filter_map(|f| Some((f.format_name, f.bytes?)))
        .filter(|x| !x.1.is_empty())
        .collect();
    make(
        parts,
        captured.source_application.name.unwrap_or_default(),
        None,
        slot,
        stamp,
    )
}
fn make(
    mut parts: Parts,
    source: String,
    file: Option<(&str, DynamicImage)>,
    slot: u8,
    stamp: i64,
) -> Option<(Command, Parts)> {
    let mut body = text(&parts);
    let url = link(&parts, &body);
    if body.is_empty() {
        body = url.clone();
    }
    if body.len() > MAX_TEXT {
        return None;
    }
    let mut entry = Entry {
        stamp,
        source,
        title: title(&body),
        body,
        link: url,
        ..Default::default()
    };
    let mut thumb = None;
    let photo = file.or_else(|| picture(&parts).map(|i| ("", i)));
    if let Some((name, img)) = photo {
        entry.kind = Kind::Image;
        entry.width = img.width();
        entry.height = img.height();
        entry.title = if name.is_empty() {
            format!("图片  {} × {}", img.width(), img.height())
        } else {
            name.chars().take(150).collect()
        };
        thumb = png(&img.thumbnail(96, 96)).filter(|v| v.len() <= MAX_THUMB);
        // Keep the captured encoding. The native reader already skips synthesized
        // DIB copies after a PNG or DIBV5. SpaceData compresses remaining bitmaps.
        if let Some(i) = parts
            .iter()
            .position(|p| p.0.eq_ignore_ascii_case("png") && p.1.starts_with(b"\x89PNG\r\n\x1a\n"))
        {
            parts.swap(0, i);
            parts.retain(|(n, _)| !matches!(n.as_str(), "CF_DIB" | "CF_DIBV5"));
        }
    } else if !entry.link.is_empty() {
        entry.kind = Kind::Link;
    } else if parts.iter().any(|x| {
        matches!(
            super::qc::classify_format(0, &x.0),
            FormatKind::Html | FormatKind::Rtf
        )
    }) {
        entry.kind = Kind::Rich;
        if entry.body.is_empty() {
            if let Some(doc) =
                super::rich::Document::read(&parts, MAX_TEXT).filter(|d| !d.truncated)
            {
                entry.body = doc.text.trim_end().to_owned();
                entry.title = title(&entry.body);
            }
        }
        if entry.title.is_empty() {
            entry.title = "富文本片段".into();
        }
    } else if entry.body.is_empty() {
        return None;
    }
    if !entry.body.is_empty() && !parts.iter().any(|v| v.0 == "CF_UNICODETEXT") {
        parts.push(("CF_UNICODETEXT".into(), utf16(&entry.body)));
    }
    if parts.len() > MAX_FORMATS || parts.iter().map(|x| x.1.len()).sum::<usize>() > MAX_CONTENT {
        return None;
    }
    let digest = hash_format_set(
        parts
            .iter()
            .map(|(n, b)| ("windows", n.as_str(), normalize_text_bytes("windows", n, b))),
    );
    if let Some(thumb) = thumb {
        parts.insert(0, ("@thumb".into(), thumb));
    }
    Some((
        Command::Save {
            entry,
            digest,
            slot,
        },
        parts,
    ))
}

// Accept paths only from clipboard file formats, never copied strings or HTML.
// Don't hydrate cloud files, traverse a junction or follow a network path.
pub(super) fn candidate(path: &Path) -> bool {
    let Some(s) = path.to_str() else { return false };
    let b = s.as_bytes();
    b.len() > 3
        && b[0].is_ascii_alphabetic()
        && &b[1..3] == b":\\"
        && !s[3..].contains([':', '/', '\0'])
        && !s[3..]
            .split('\\')
            .any(|part| matches!(part, "" | "." | ".."))
        && path
            .extension()
            .and_then(|s| s.to_str())
            .and_then(image_format)
            .is_some()
}
pub(super) fn file(path: &Path, source: &str, stamp: i64) -> Option<(Command, Parts)> {
    if !candidate(path) {
        return None;
    }
    let drive = path.to_str()?.as_bytes()[0];
    if !matches!(
        unsafe { GetDriveTypeW([drive as u16, 58, 92, 0].as_ptr()) },
        2 | 3
    ) {
        return None;
    }
    for dir in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        space_platform::checked_dir(dir).ok()?;
    }
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file()
        || meta.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | 0x40000 | 0x400000)
            != 0
        || !(1..=MAX_FILE).contains(&meta.len())
    {
        return None;
    }
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let mut bytes = Vec::new();
    f.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_FILE {
        return None;
    }
    let img = decode("", &bytes, MAX_PIXELS)?;
    let format = match image::guess_format(&bytes).ok()? {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::WebP => "WEBP",
        ImageFormat::Gif => "GIF",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Ico => "ICO",
        _ => return None,
    };
    let parts = vec![(format.into(), bytes)];
    make(
        parts,
        source.to_string(),
        Some((path.file_name()?.to_str()?, img)),
        0,
        stamp,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn entry(parts: Parts) -> Entry {
        let (Command::Save { entry, .. }, _) = make(parts, String::new(), None, 0, 0).unwrap()
        else {
            panic!()
        };
        entry
    }
    #[test]
    fn card_reuses_preview_priority_and_skips_unrelated_formats() {
        let choices = [
            "HTML Format",
            "CF_DIB",
            "CF_DIBV5",
            "PNG",
            "CF_UNICODETEXT",
            "image/webp",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, s)| (s.to_owned(), i))
        .collect::<Vec<_>>();
        assert_eq!(
            ranked_images(&choices)
                .iter()
                .map(|(_, i)| *i)
                .collect::<Vec<_>>(),
            vec![3, 5, 2, 1]
        );
    }
    #[test]
    fn browser_multi_format_image_url_and_rich() {
        let url = "https://example.org/路径?q=2";
        let mut set = vec![
            ("CF_UNICODETEXT".into(), utf16(url)),
            ("HTML Format".into(), b"<a>test</a>".to_vec()),
        ];
        assert_eq!(entry(set.clone()).kind, Kind::Link);
        set.push(("PNG".into(), png(&DynamicImage::new_rgb8(10, 8)).unwrap()));
        let item = entry(set.clone());
        assert_eq!(
            (item.kind, item.width, item.height, item.link),
            (Kind::Image, 10, 8, url.to_owned())
        );
        let bitmap = dib(&set).unwrap();
        set.pop();
        set.push(("CF_DIB".into(), bitmap));
        assert_eq!(entry(set).kind, Kind::Image);
        assert_eq!(
            entry(vec![
                ("CF_UNICODETEXT".into(), utf16("一段话")),
                ("HTML Format".into(), b"a".to_vec())
            ])
            .kind,
            Kind::Rich
        );
        assert_eq!(
            entry(vec![("UniformResourceLocatorW".into(), utf16(url))]).kind,
            Kind::Link
        );
        assert_eq!(address("网页 https://example.org"), None);
    }
    #[test]
    fn native_bitmap_is_preserved_until_export() {
        let original = vec![("PNG".into(), png(&DynamicImage::new_rgb8(48, 32)).unwrap())];
        let bitmap = vec![("CF_DIB".to_owned(), dib(&original).unwrap())];
        let (_, mut encoded) = make(bitmap.clone(), String::new(), None, 0, 1).unwrap();
        assert_eq!(encoded.remove(0).0, "@thumb");
        assert_eq!(encoded, bitmap);
        assert!(export_png(&encoded).unwrap().starts_with(b"\x89PNG"));
    }
    #[test]
    fn local_picture_files_only() {
        assert!(candidate(Path::new(r"D:\目录\图像.JpG")));
        for p in [
            r"\\server\p.png",
            r"C:\a.docx",
            r"C:\a.txt:s.png",
            r"C:\..\test.gif",
            r"\\?\C:\a.png",
            "https://example.org/a.png",
        ] {
            assert!(!candidate(Path::new(p)), "{p}");
        }
    }
}
