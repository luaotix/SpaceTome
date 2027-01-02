//! Convert an already captured format set outside the clipboard lock.
//! Neither previews nor URL detection may fetch a remote resource.
use super::original;
use super::qc::{capture::*, hash::hash_format_set};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use space_core::clip::*;
use std::{
    io::{Cursor, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::*;

const MAX_FILE: u64 = MAX_IMAGE_FILE as u64;

pub(super) struct Pixels {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
    pub transparent: bool,
    pub original_bytes: i64,
    pub animated: bool,
}
impl Pixels {
    fn new(image: DynamicImage) -> Self {
        Self::resize(image, u32::MAX, u32::MAX)
    }
    pub(super) fn resize(image: DynamicImage, w: u32, h: u32) -> Self {
        // Interpolate premultiplied colors. Transparent RGB values (often
        // white in screenshots) must not bleed into the edge when shrinking.
        let mut data = image.into_rgba8();
        let mut transparent = false;
        for p in data.pixels_mut() {
            let a = u32::from(p.0[3]);
            if a != 255 {
                transparent = true;
                for c in &mut p.0[..3] {
                    *c = ((u32::from(*c) * a + 127) / 255) as u8;
                }
            }
            p.0.swap(0, 2);
        }
        if data.width() > w || data.height() > h {
            data = DynamicImage::ImageRgba8(data).thumbnail(w, h).into_rgba8();
        }
        Self {
            transparent,
            width: data.width() as i32,
            height: data.height() as i32,
            bgra: data.into_raw(),
            original_bytes: 0,
            animated: false,
        }
    }
    /// The preview always sits on a solid card. Blend once at preview
    /// resolution (at most 1600 x 1200), then scale like a normal screenshot
    /// on every wheel frame. Keep the premultiplied source for theme changes.
    pub fn on_card(&self, card: u32) -> Option<Self> {
        if !self.transparent {
            return None;
        }
        let [blue, green, red, _] = card.to_le_bytes();
        let mut bgra = self.bgra.clone();
        for px in bgra.chunks_exact_mut(4) {
            if px[3] != 255 {
                let rest = u16::from(255 - px[3]);
                for (d, bg) in px.iter_mut().zip([blue, green, red]) {
                    *d = d.saturating_add(((u16::from(bg) * rest + 127) / 255) as u8);
                }
                px[3] = 255;
            }
        }
        Some(Self {
            width: self.width,
            height: self.height,
            transparent: false,
            bgra,
            original_bytes: self.original_bytes,
            animated: self.animated,
        })
    }
    pub fn thumbnail(bytes: &[u8]) -> Option<Self> {
        decode("PNG", bytes, 256 * 256).map(Self::new)
    }
    pub fn card(parts: &Parts) -> Option<Self> {
        Self::scaled(parts, 960, 540)
    }
    pub fn single((name, data): &(String, Vec<u8>)) -> Option<Self> {
        let img = decode(name, data, MAX_PIXELS)?;
        Some(Self {
            original_bytes: data.len() as i64,
            ..Self::resize(img, 1600, 1200)
        })
    }
    #[cfg(test)]
    pub fn preview(parts: &Parts) -> Option<Self> {
        Self::scaled(parts, 1600, 1200)
    }
    fn scaled(parts: &Parts, w: u32, h: u32) -> Option<Self> {
        let (image, original_bytes, animated) = picture_data(parts)?;
        Some(Self {
            original_bytes,
            animated,
            ..Self::resize(image, w, h)
        })
    }
}

fn decode(name: &str, bytes: &[u8], pixels: u64) -> Option<DynamicImage> {
    decode_checked(name, bytes, pixels).ok()
}
fn decode_checked(name: &str, bytes: &[u8], pixels: u64) -> Result<DynamicImage, FileError> {
    fn reason(err: image::ImageError) -> FileError {
        match err {
            image::ImageError::Limits(_) => FileError::Limit,
            _ => FileError::Unsupported,
        }
    }
    if !original::bitmap(name)
        && original::sniff(bytes).is_some_and(|f| f.format == ImageFormat::Avif)
    {
        return original::decode_avif(bytes, pixels);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(192 * 1024 * 1024);
    let src = Cursor::new(bytes);
    let mut decoder: Box<dyn ImageDecoder + '_> = match name {
        "CF_DIB" | "CF_DIBV5" => {
            Box::new(image::codecs::bmp::BmpDecoder::new_without_file_header(src).map_err(reason)?)
        }
        _ => {
            let mut r = ImageReader::new(src)
                .with_guessed_format()
                .map_err(|_| FileError::Unsupported)?;
            r.limits(limits.clone());
            Box::new(r.into_decoder().map_err(reason)?)
        }
    };
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 {
        return Err(FileError::Unsupported);
    }
    if w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > pixels {
        return Err(FileError::Limit);
    }
    decoder.set_limits(limits).map_err(reason)?;
    DynamicImage::from_decoder(decoder).map_err(reason)
}
#[cfg(test)]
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
fn picture_data(parts: &Parts) -> Option<(DynamicImage, i64, bool)> {
    original::candidates(parts, "").into_iter().find_map(|i| {
        let (name, data) = &parts[i];
        decode(name, data, MAX_PIXELS).map(|img| {
            (
                img,
                data.len() as i64,
                !original::bitmap(name)
                    && original::sniff(data).is_some_and(|f| original::animated(f.format, data)),
            )
        })
    })
}
pub(super) fn bitmap_png(name: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    if !original::bitmap(name) {
        return None;
    }
    png(&decode(name, bytes, MAX_PIXELS)?)
}
// Stored thumbnails are PNG, so convert the small, premultiplied result
// back to straight RGBA after resampling. Never change the original payload.
fn thumbnail_png(image: DynamicImage) -> Option<Vec<u8>> {
    if !image.color().has_alpha() {
        return png(&image.thumbnail(96, 96));
    }
    let mut pixels = Pixels::resize(image, 96, 96);
    for p in pixels.bgra.chunks_exact_mut(4) {
        let a = u32::from(p[3]);
        p.swap(0, 2);
        if (1..255).contains(&a) {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let small = image::RgbaImage::from_raw(pixels.width as u32, pixels.height as u32, pixels.bgra)?;
    png(&DynamicImage::ImageRgba8(small))
}
fn png(image: &DynamicImage) -> Option<Vec<u8>> {
    let mut data = Cursor::new(Vec::new());
    image.write_to(&mut data, ImageFormat::Png).ok()?;
    Some(data.into_inner())
}
// Synthetic input for the native bitmap reader.
#[cfg(test)]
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
            // Only legacy 24-bit DIB requires an opaque matte.
            for (out, &channel) in q.iter_mut().zip(p) {
                *out = channel.saturating_add(255 - p[3]);
            }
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
pub(super) fn address(value: &str) -> Option<&str> {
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
    Some(value)
}
fn link(parts: &Parts, body: &str) -> String {
    if let Some(url) = address(body) {
        return url.to_owned();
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
            return url.to_owned();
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
    let name = captured
        .suggested_name
        .as_deref()
        .filter(|name| original::valid_name(name))
        .unwrap_or("");
    make(
        parts,
        captured.source_application.name.unwrap_or_default(),
        name,
        None,
        slot,
        stamp,
    )
}
pub(super) fn color(
    text: &str,
    source: super::ColorSource,
    stamp: i64,
) -> Option<(Command, Parts)> {
    make(
        vec![("CF_UNICODETEXT".into(), utf16(text))],
        source.label().into(),
        "",
        None,
        0,
        stamp,
    )
}
/// A readable still and a complete sequence are independent properties.
struct CaptureImage {
    // Only a verified local file may identify a simultaneous offer by itself.
    from_file: bool,
    width: u32,
    height: u32,
    pixels: Option<DynamicImage>,
}
fn inspect(name: &str, bytes: &[u8]) -> Result<CaptureImage, FileError> {
    match decode_checked(name, bytes, MAX_PIXELS) {
        Ok(img) => {
            return Ok(CaptureImage {
                from_file: false,
                width: img.width(),
                height: img.height(),
                pixels: Some(img),
            })
        }
        Err(FileError::Unsupported) if !original::bitmap(name) => {}
        Err(error) => return Err(error),
    }
    let (width, height) = original::sequence_dimensions(bytes).ok_or(FileError::Unsupported)?;
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(FileError::Limit);
    }
    Ok(CaptureImage {
        from_file: false,
        width,
        height,
        pixels: None,
    })
}
pub(super) fn usable((name, data): &(String, Vec<u8>)) -> bool {
    inspect(name, data).is_ok()
}
fn make(
    mut parts: Parts,
    source: String,
    name: &str,
    file: Option<CaptureImage>,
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
    let file_identity = file.as_ref().is_some_and(|img| img.from_file);
    let photo = file.map(|img| (0, img)).or_else(|| {
        original::candidates(&parts, name)
            .into_iter()
            .find_map(|i| {
                let (n, b) = &parts[i];
                inspect(n, b).ok().map(|img| (i, img))
            })
    });
    if let Some((index, img)) = photo {
        entry.kind = Kind::Image;
        entry.width = img.width;
        entry.height = img.height;
        entry.title = if name.is_empty() {
            format!("图片  {} × {}", img.width, img.height)
        } else {
            name.to_owned()
        };
        thumb = img
            .pixels
            .and_then(thumbnail_png)
            .filter(|v| v.len() <= MAX_THUMB);
        parts.swap(0, index);
        if !original::bitmap(&parts[0].0) {
            parts.retain(|(n, _)| !original::bitmap(n));
        }
        let info = original::describe(0, &parts[0], name, stamp)?;
        entry.attachment = Some(Box::new(Attachment::Image(info)));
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
    // PixPin may also publish an in-memory rendition. Archive distinct
    // encodings, but keep the same history identity as a direct file copy.
    // For general clipboard content the entire format set still participates.
    let identity = if file_identity {
        &parts[..1]
    } else {
        &parts[..]
    };
    let digest = hash_format_set(
        identity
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
            policy: Default::default(),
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FileError {
    Limit,
    Unavailable,
    Unsupported,
}

impl FileError {
    pub fn report(self, report: &mut FileReport) {
        match self {
            Self::Limit => report.too_large += 1,
            Self::Unavailable => report.unavailable += 1,
            Self::Unsupported => report.unsupported += 1,
        }
    }
}
fn load_file(path: &Path) -> Result<(String, Vec<u8>, CaptureImage), FileError> {
    use FileError::*;
    if !candidate(path) {
        return Err(Unavailable);
    }
    let drive = path.to_str().ok_or(Unavailable)?.as_bytes()[0];
    if !matches!(
        unsafe { GetDriveTypeW([drive as u16, 58, 92, 0].as_ptr()) },
        2 | 3
    ) {
        return Err(Unavailable);
    }
    for dir in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        space_platform::checked_dir(dir).map_err(|_| Unavailable)?;
    }
    let meta = path.symlink_metadata().map_err(|_| Unavailable)?;
    if !meta.is_file()
        || meta.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | 0x40000 | 0x400000)
            != 0
    {
        return Err(Unavailable);
    }
    if meta.len() > MAX_FILE {
        return Err(Limit);
    }
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| Unavailable)?;
    let mut bytes = Vec::new();
    f.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Unavailable)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(Limit);
    }
    let format = original::sniff(&bytes).ok_or(Unsupported)?;
    original::animation(format.format, &bytes).ok_or(Unsupported)?;
    let mut img = inspect("", &bytes)?;
    img.from_file = true;
    Ok((format.label.to_ascii_uppercase(), bytes, img))
}

pub(super) fn file(path: &Path, source: &str, stamp: i64) -> Result<(Command, Parts), FileError> {
    let (format, bytes, img) = load_file(path)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(FileError::Unavailable)?;
    make(
        vec![(format, bytes)],
        source.into(),
        name,
        Some(img),
        0,
        stamp,
    )
    .ok_or(FileError::Unsupported)
}

/// Preserve a simultaneous file offer without republishing a path that may
/// have disappeared by the time the user pastes.
pub(super) fn paired(
    path: &Path,
    source: &str,
    stamp: i64,
    native: Option<CapturedClipboard>,
) -> Result<(Command, Parts), FileError> {
    let Some(native) = native else {
        return file(path, source, stamp);
    };
    let mut parts: Parts = native
        .formats
        .into_iter()
        .filter(|f| f.restore_state == RestoreState::Restorable)
        .filter_map(|f| Some((f.format_name, f.bytes?)))
        .collect();
    let mut name = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| original::valid_name(s))
        .unwrap_or("");
    let memory = original::candidates(&parts, name)
        .into_iter()
        .find_map(|i| {
            let (key, b) = &parts[i];
            inspect(key, b).ok().map(|img| (i, img))
        });
    let file = load_file(path);
    let Some((index, mem)) = memory else {
        let (format, bytes, img) = file?;
        return make(
            vec![(format, bytes)],
            source.into(),
            name,
            Some(img),
            0,
            stamp,
        )
        .ok_or(FileError::Unsupported);
    };
    let mut selected = mem;
    parts.swap(0, index);
    if let Ok((format, bytes, img)) = file {
        let same = bytes == parts[0].1;
        let dib = original::bitmap(&parts[0].0);
        // DIB may be flattened on white. Compare dimensions and a small
        // signature for non-identical encoded representations.
        if !same
            && (img.width != selected.width
                || img.height != selected.height
                || img
                    .pixels
                    .as_ref()
                    .zip(selected.pixels.as_ref())
                    .is_some_and(|(file, memory)| !similar(file, memory, dib)))
        {
            name = "";
        } else {
            let keep_memory = original::sniff(&parts[0].1)
                .is_some_and(|f| original::animated(f.format, &parts[0].1));
            let animated_file =
                original::sniff(&bytes).is_some_and(|f| original::animated(f.format, &bytes));
            if same || !keep_memory || animated_file {
                // A source may advertise identical bytes under "PNG" and
                // "image/png", or different PNGs (APNG plus a still). Keep
                // at most one secondary rendition per encoding, using its MIME
                // name so the unique format key never collides with the file.
                let mut room = MAX_CONTENT - bytes.len();
                let mut kept = Vec::new();
                parts.retain_mut(|(key, data)| {
                    if original::bitmap(key)
                        || *data == bytes
                        || data.len() > room
                        || kept.len() + 1 >= MAX_FORMATS
                    {
                        return false;
                    }
                    let Some(alt) = original::sniff(data) else {
                        return false;
                    };
                    if kept.contains(&alt.mime) || original::animation(alt.format, data).is_none() {
                        return false;
                    }
                    kept.push(alt.mime);
                    room -= data.len();
                    *key = alt.mime.into();
                    true
                });
                parts.insert(0, (format, bytes));
                selected = img;
            }
        }
    }
    make(parts, source.into(), name, Some(selected), 0, stamp).ok_or(FileError::Unsupported)
}

fn similar(a: &DynamicImage, b: &DynamicImage, matte: bool) -> bool {
    use image::GenericImageView;
    let mut delta = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            let (x, y) = (x * a.width() / 8, y * a.height() / 8);
            let [r, g, b1, alpha] = a.get_pixel(x, y).0;
            let [u, v, w, beta] = b.get_pixel(x, y).0;
            for (p, q) in [(r, u), (g, v), (b1, w)] {
                let ca = u32::from(p) * u32::from(alpha);
                let cb = u32::from(q) * u32::from(beta);
                let diff = ca.abs_diff(cb);
                delta += u64::from(if matte {
                    diff.min(
                        (ca + 255 * u32::from(255 - alpha))
                            .abs_diff(cb + 255 * u32::from(255 - beta)),
                    )
                } else {
                    diff
                });
            }
        }
    }
    delta <= 8 * 8 * 3 * 255 * 26
}
#[cfg(test)]
mod tests {
    #[test]
    fn translucent_edges_keep_coverage_and_do_not_pick_up_hidden_white() {
        let data =
            image::RgbaImage::from_raw(2, 1, vec![255, 255, 255, 0, 200, 0, 0, 128]).unwrap();
        let parts = vec![(
            "PNG".into(),
            png(&DynamicImage::ImageRgba8(data.clone())).unwrap(),
        )];
        let preview = Pixels::preview(&parts).unwrap();
        assert!(preview.transparent);
        let light = preview.on_card(0xf0e0d0).unwrap();
        assert_eq!(light.bgra, [208, 224, 240, 255, 104, 112, 220, 255]);
        assert!(light.on_card(0).is_none());
        assert_eq!(
            preview.on_card(0).unwrap().bgra,
            [0, 0, 0, 255, 0, 0, 100, 255]
        );
        assert_eq!(preview.bgra, [0, 0, 0, 0, 0, 0, 100, 128]);
        let small = Pixels::resize(DynamicImage::ImageRgba8(data), 1, 1);
        assert_eq!(small.bgra, [0, 0, 50, 64]);
        let edge = image::RgbaImage::from_fn(192, 2, |x, _| {
            if x % 2 == 0 {
                image::Rgba([255, 255, 255, 0])
            } else {
                image::Rgba([200, 0, 0, 128])
            }
        });
        let thumb = thumbnail_png(DynamicImage::ImageRgba8(edge)).unwrap();
        let preview = Pixels::thumbnail(&thumb).unwrap();
        assert_eq!(preview.width, 96);
        assert_eq!(preview.bgra[..4], [0, 0, 50, 64]);
        assert_eq!(
            &dib(&parts).unwrap()[40..46],
            &[255, 255, 255, 127, 127, 227]
        );
        assert_eq!(picture(&parts).unwrap().to_rgba8().as_raw()[7], 128);
    }
    use super::*;
    fn entry(parts: Parts) -> Entry {
        let (Command::Save { entry, .. }, _) = make(parts, String::new(), "", None, 0, 0).unwrap()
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
        let (_, mut encoded) = make(bitmap.clone(), String::new(), "", None, 0, 1).unwrap();
        assert_eq!(encoded.remove(0).0, "@thumb");
        assert_eq!(encoded, bitmap);
        assert!(bitmap_png(&encoded[0].0, &encoded[0].1)
            .unwrap()
            .starts_with(b"\x89PNG"));
        assert!(bitmap_png(&original[0].0, &original[0].1).is_none());
    }
    fn offered(key: &str, bytes: Vec<u8>) -> CapturedClipboard {
        CapturedClipboard {
            statistics_sequence: None,
            observed_ms: 1,
            formats: vec![RawFormat::captured(
                "windows",
                key,
                key,
                FormatKind::Image,
                bytes,
                0,
                true,
            )],
            primary_format_identity: None,
            suggested_name: None,
            source_application: SourceApplication::default(),
        }
    }
    #[test]
    fn screenshot_file_name_belongs_to_same_image_only() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        std::fs::create_dir(&root).unwrap();
        let original = crate::clip::sample("png");
        let name = "PixPin_2027-01-02_15-32-18.png";
        let path = root.join(name);
        std::fs::write(&path, &original).unwrap();
        let capture = |data: Vec<u8>| {
            let (Command::Save { entry, digest, .. }, parts) =
                paired(&path, "PixPin", 1234, Some(offered("PNG", data))).unwrap()
            else {
                panic!()
            };
            (entry, digest, parts)
        };
        let (e, digest, parts) = capture(original.clone());
        assert_eq!(e.image().unwrap().name, name);
        assert_eq!(parts.iter().filter(|(n, _)| n != "@thumb").count(), 1);
        let mut input = offered("PNG", original.clone());
        input.suggested_name = Some("新截图.png".into());
        let (
            Command::Save {
                entry,
                digest: other,
                ..
            },
            _,
        ) = record(input, 0, 10).unwrap()
        else {
            panic!()
        };
        assert_eq!(digest, other);
        assert_eq!(entry.image().unwrap().name, "新截图.png");
        let other = png(&DynamicImage::new_rgb8(32, 24)).unwrap();
        let (e, _, parts) = capture(other.clone());
        assert!(e.image().unwrap().name.is_empty());
        assert_eq!(parts.last().unwrap().1, other);
        // A matching animated file takes priority over the in-memory still.
        let animated = crate::clip::sample("apng");
        std::fs::write(&path, &animated).unwrap();
        let (e, _, parts) = capture(original);
        assert!(e.image().unwrap().animated);
        let originals: Vec<_> = parts.iter().filter(|(k, _)| k != "@thumb").collect();
        assert_eq!(originals[0].1, animated);
        assert_eq!(originals[1].0, "image/png");
        assert_eq!(originals[1].1, crate::clip::sample("png"));
    }

    #[test]
    fn paired_original_identity_ignores_aliases_and_keeps_distinct_sources() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        std::fs::create_dir(&root).unwrap();
        for (key, ext, mem) in [
            ("png", "png", "png"),
            ("animated.gif", "gif", "png"),
            ("animated.webp", "webp", "png"),
        ] {
            let path = root.join(format!("测试.{ext}"));
            let bytes = crate::clip::sample(key);
            let still = crate::clip::sample(mem);
            std::fs::write(&path, &bytes).unwrap();
            let (
                Command::Save {
                    digest: original, ..
                },
                _,
            ) = file(&path, "explorer", 100).unwrap()
            else {
                panic!()
            };
            let (Command::Save { digest, entry, .. }, mut parts) = paired(
                &path,
                "PixPin",
                200,
                Some(offered("image/png", still.clone())),
            )
            .unwrap() else {
                panic!()
            };
            parts.retain(|(k, _)| k != "@thumb");
            assert_eq!(original, digest, "{key}");
            assert_eq!(entry.image().unwrap().name, format!("测试.{ext}"));
            assert_eq!(parts[0].1, bytes);
            if key == mem {
                assert_eq!(parts.len(), 1);
            } else {
                assert_eq!(parts[1].1, still);
            }
        }
    }

    #[test]
    fn ico_accepts_the_windows_icon_mime_alias() {
        let shot = offered("image/vnd.microsoft.icon", crate::clip::sample("ico"));
        let (Command::Save { entry, .. }, _) = record(shot, 0, 1).unwrap() else {
            panic!()
        };
        assert_eq!(entry.image().unwrap().format, "ICO");
    }

    #[test]
    fn explicit_filename_breaks_ties_only_after_motion_and_content_checks() {
        let still = crate::clip::sample("png");
        let jpg = crate::clip::sample("jpeg");
        let animation = crate::clip::sample("animated.webp");
        for (part, expected) in [
            (jpg.clone(), &jpg),
            (animation.clone(), &animation),
            (b"not a jpeg".to_vec(), &still),
        ] {
            let mut shot = offered("PNG", still.clone());
            shot.formats.extend(offered("image/jpeg", part).formats);
            shot.suggested_name = Some("网页图片.jpg".into());
            let (Command::Save { entry, .. }, stored) = record(shot, 0, 200).unwrap() else {
                panic!()
            };
            let info = entry.image().unwrap();
            assert_eq!(info.name, "网页图片.jpg");
            assert_eq!(&stored[info.position + 1].1, expected); // after @thumb
            assert_eq!(stored.len(), 3);
        }
    }

    #[test]
    fn valid_motion_precedes_browser_still_but_truncation_never_wins() {
        for (key, format) in [
            ("animated.gif", "GIF"),
            ("apng", "image/apng"),
            ("animated.webp", "image/webp"),
            ("animated.avif", "image/avif"),
        ] {
            let animation = crate::clip::sample(key);
            let still = crate::clip::sample("png");
            let raw = vec![
                ("PNG".into(), still.clone()),
                (format.into(), animation.clone()),
            ];
            let (Command::Save { entry, .. }, parts) =
                make(raw, String::new(), "", None, 0, 101).unwrap()
            else {
                panic!()
            };
            assert!(entry.image().unwrap().animated);
            assert_eq!(parts[1].1, animation);
            assert_eq!(parts[2].1, still);
            let mut broken = animation;
            broken.pop();
            assert!(original::candidates(&vec![(format.into(), broken.clone())], "").is_empty());
            let (Command::Save { entry, .. }, _) = make(
                vec![(format.into(), broken), ("PNG".into(), still)],
                String::new(),
                "",
                None,
                0,
                1,
            )
            .unwrap() else {
                panic!()
            };
            assert!(!entry.image().unwrap().animated);
        }
    }

    #[test]
    fn local_size_and_pixel_limits_precede_decode() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        std::fs::create_dir(&root).unwrap();
        let path = root.join("大图.bmp");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_FILE + 1).unwrap();
        drop(file);
        assert!(matches!(load_file(&path), Err(FileError::Limit)));
        for (width, height) in [(MAX_SIDE + 1, 1), (6000, 5000)] {
            let mut bytes = crate::clip::sample("bmp");
            bytes[18..22].copy_from_slice(&width.to_le_bytes());
            bytes[22..26].copy_from_slice(&(height as u32).to_le_bytes());
            std::fs::write(&path, &bytes).unwrap();
            assert!(matches!(load_file(&path), Err(FileError::Limit)));
        }
        std::fs::write(&path, b"not image bytes").unwrap();
        assert!(matches!(load_file(&path), Err(FileError::Unsupported)));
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
