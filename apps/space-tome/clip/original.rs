//! Decide which source bytes represent the image. No preview pixels are
//! involved in delivery, including when Windows also advertises a bitmap.
mod sequence;
use super::qc::capture::image_format;
use image::{DynamicImage, ImageFormat};
pub(super) use sequence::dimensions as sequence_dimensions;
use sha2::{Digest, Sha256};
use space_core::clip::{Entry, ImageInfo, Parts};
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Encoding {
    pub format: ImageFormat,
    pub label: &'static str,
    pub ext: &'static str,
    pub mime: &'static str,
}
pub(super) const ENCODINGS: &[Encoding] = &[
    Encoding {
        format: ImageFormat::Png,
        label: "PNG",
        ext: "png",
        mime: "image/png",
    },
    Encoding {
        format: ImageFormat::Jpeg,
        label: "JPEG",
        ext: "jpg",
        mime: "image/jpeg",
    },
    Encoding {
        format: ImageFormat::Bmp,
        label: "BMP",
        ext: "bmp",
        mime: "image/bmp",
    },
    Encoding {
        format: ImageFormat::Tiff,
        label: "TIFF",
        ext: "tiff",
        mime: "image/tiff",
    },
    Encoding {
        format: ImageFormat::Gif,
        label: "GIF",
        ext: "gif",
        mime: "image/gif",
    },
    Encoding {
        format: ImageFormat::WebP,
        label: "WebP",
        ext: "webp",
        mime: "image/webp",
    },
    Encoding {
        format: ImageFormat::Ico,
        label: "ICO",
        ext: "ico",
        mime: "image/x-icon",
    },
    Encoding {
        format: ImageFormat::Avif,
        label: "AVIF",
        ext: "avif",
        mime: "image/avif",
    },
];
pub(super) fn encoding(format: ImageFormat) -> Option<Encoding> {
    ENCODINGS.iter().copied().find(|v| v.format == format)
}

fn brands(b: &[u8]) -> Option<&[u8]> {
    if b.get(4..8)? != b"ftyp" {
        return None;
    }
    let n = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    if n < 16 || n % 4 != 0 {
        return None;
    }
    b.get(8..n)
}
// ftyp starts with a major brand and a 32-bit minor version, followed
// by compatible brands. A version number can never advertise a format.
fn has_brand(ftyp: &[u8], name: &[u8; 4]) -> bool {
    ftyp.starts_with(name) || ftyp[8..].chunks_exact(4).any(|b| b == name)
}
pub(super) fn sniff(b: &[u8]) -> Option<Encoding> {
    let f = if b.get(4..8) == Some(b"ftyp") {
        let ftyp = brands(b)?;
        if !has_brand(ftyp, b"avif") && !has_brand(ftyp, b"avis") {
            return None;
        }
        ImageFormat::Avif
    } else {
        image::guess_format(b).ok()?
    };
    encoding(f)
}

// Walk block lengths, not pixel data. A static GIF can include arbitrarily
// many extension blocks and arbitrary separator bytes in compressed data.
pub(super) fn gif_plays(b: &[u8]) -> Option<u32> {
    // Application extensions must appear before the image data. Don't
    // search for a magic string inside compressed pixels or user comments.
    let flags = *b.get(10)?;
    let mut rest = b.get(
        13 + if flags & 128 != 0 {
            6 << (flags & 7)
        } else {
            0
        }..,
    )?;
    while rest.starts_with(&[0x21]) {
        if (rest.starts_with(b"\x21\xff\x0bNETSCAPE2.0")
            || rest.starts_with(b"\x21\xff\x0bANIMEXTS1.0"))
            && rest.get(14..16) == Some(&[3, 1])
        {
            let n = u16::from_le_bytes(rest.get(16..18)?.try_into().ok()?);
            return (n != 0).then_some(u32::from(n) + 1);
        }
        rest = rest.get(2..)?;
        loop {
            let n = *rest.first()? as usize;
            rest = rest.get(n + 1..)?;
            if n == 0 {
                break;
            }
        }
    }
    Some(1)
}
fn gif_multiple(b: &[u8], mut blocks: usize) -> Option<bool> {
    fn table(flags: u8) -> usize {
        if flags & 128 == 0 {
            0
        } else {
            6 << (flags & 7)
        }
    }
    let mut rest = b.get(13 + table(*b.get(10)?)..)?;
    let mut images = 0usize;
    loop {
        match *rest.first()? {
            0x21 => rest = rest.get(2..)?,
            0x2c => {
                rest = rest.get(11 + table(*rest.get(9)?)..)?;
                images += 1;
            }
            0x3b if images != 0 => return Some(images > 1),
            _ => return None,
        }
        loop {
            blocks = blocks.checked_sub(1)?;
            let n = *rest.first()? as usize;
            rest = rest.get(n + 1..)?;
            if n == 0 {
                break;
            }
        }
    }
}

/// Skip compressed blocks by length. A partially transferred second frame
/// must not displace a valid offer just because the first frame decodes.
pub(super) fn animation(format: ImageFormat, b: &[u8]) -> Option<bool> {
    motion(format, b, usize::MAX)
}

// During clipboard capture this is only a decision to skip a derived
// bitmap. Bound the number of header reads even for tiny malformed blocks.
// The limit covers a full 112 MiB GIF with standard 255-byte data blocks.
// The worker still validates the original independently, without this cap.
pub(super) fn bitmap_optional(format: ImageFormat, b: &[u8]) -> bool {
    if format == ImageFormat::Avif && !sequence::media_box(b) {
        return false;
    }
    motion(format, b, 512 * 1024).is_some()
}

fn motion(format: ImageFormat, b: &[u8], mut blocks: usize) -> Option<bool> {
    match format {
        ImageFormat::Gif => gif_multiple(b, blocks),
        ImageFormat::Avif => {
            let animated = has_brand(brands(b)?, b"avis");
            (!animated || sequence::dimensions(b).is_some()).then_some(animated)
        }
        ImageFormat::Png => {
            let mut chunks = b.get(8..)?;
            let mut total = None;
            let mut seen = 0;
            while chunks.len() >= 12 {
                blocks = blocks.checked_sub(1)?;
                let n = u32::from_be_bytes(chunks[..4].try_into().ok()?) as usize;
                let chunk = chunks.get(..n + 12)?;
                match &chunk[4..8] {
                    b"acTL" if n == 8 => {
                        total = Some(u32::from_be_bytes(chunk[8..12].try_into().ok()?))
                    }
                    b"fcTL" if n == 26 => seen += 1,
                    b"IEND" if n == 0 => {
                        return match total {
                            Some(v) if v != seen || v == 0 => None,
                            Some(v) => Some(v > 1),
                            None => Some(false),
                        }
                    }
                    _ => {}
                }
                chunks = &chunks[n + 12..];
            }
            None
        }
        ImageFormat::WebP => {
            let end = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) as usize + 8;
            let mut chunks = b.get(12..end)?;
            let mut frames = 0;
            while !chunks.is_empty() {
                blocks = blocks.checked_sub(1)?;
                let n = u32::from_le_bytes(chunks.get(4..8)?.try_into().ok()?) as usize;
                if &chunks[..4] == b"ANMF" {
                    if n < 16 {
                        return None;
                    }
                    frames += 1;
                }
                chunks = chunks.get(8 + n + (n % 2)..)?;
            }
            Some(frames > 1)
        }
        _ => Some(false),
    }
}
pub(super) fn animated(format: ImageFormat, b: &[u8]) -> bool {
    animation(format, b).unwrap_or_default()
}

pub(super) fn bitmap(name: &str) -> bool {
    matches!(name, "CF_DIB" | "CF_DIBV5")
}
pub(super) fn candidates(parts: &Parts, suggested_name: &str) -> Vec<usize> {
    // A filename supplied by the same offer can break ties between real
    // encodings. It cannot declare a format or promote a still over motion.
    let suggested = Path::new(suggested_name)
        .extension()
        .and_then(|s| s.to_str())
        .and_then(image_format);
    let mut indexes: Vec<_> = parts
        .iter()
        .enumerate()
        .filter_map(|(i, (name, b))| {
            if bitmap(name) {
                Some((if name == "CF_DIBV5" { 5 } else { 6 }, i))
            } else if image_format(name).is_some() || name.eq_ignore_ascii_case("JFIF") {
                let f = sniff(b)?.format;
                let rank = match (animation(f, b)?, suggested == Some(f)) {
                    (true, true) => 0,
                    (true, false) => 1,
                    (false, true) => 2,
                    (false, false) if f == ImageFormat::Png => 3,
                    _ => 4,
                };
                Some((rank, i))
            } else {
                None
            }
        })
        .collect();
    indexes.sort_unstable();
    indexes.into_iter().map(|v| v.1).collect()
}

pub(super) fn describe(
    position: usize,
    part: &(String, Vec<u8>),
    name: &str,
    stamp: i64,
) -> Option<ImageInfo> {
    let (format, animated) = if bitmap(&part.0) {
        (part.0.trim_start_matches("CF_").to_string(), false)
    } else {
        let f = sniff(&part.1)?;
        (f.label.into(), animation(f.format, &part.1)?)
    };
    Some(ImageInfo {
        name: name.to_owned(),
        captured: stamp,
        position,
        format,
        animated,
        size: part.1.len(),
        checksum: Sha256::digest(&part.1).into(),
    })
}

/// Old libraries used the title for local image names. Never treat a generic
/// caption or an arbitrary path as a filename.
pub(super) fn legacy_name(title: &str) -> &str {
    if valid_name(title)
        && Path::new(title)
            .extension()
            .and_then(|s| s.to_str())
            .and_then(image_format)
            .is_some()
    {
        title
    } else {
        ""
    }
}
pub(super) fn valid_name(s: &str) -> bool {
    if s.is_empty()
        || s.encode_utf16().count() > 255
        || s.ends_with([' ', '.'])
        || s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || s.chars().any(char::is_control)
    {
        return false;
    }
    let stem = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| suffix.chars().count() == 1 && "0123456789¹²³".contains(suffix))
}

pub(super) fn info(entry: &Entry, parts: &Parts) -> Option<ImageInfo> {
    let index = match entry.image() {
        Some(i) => i.position,
        // A v3 record without metadata has no checksum. Verify a real
        // decodable source before accepting an old label or exporting bytes.
        None => candidates(parts, legacy_name(&entry.title))
            .into_iter()
            .find(|&i| super::media::usable(&parts[i]))?,
    };
    let part = parts.get(index)?;
    let mut found = describe(index, part, legacy_name(&entry.title), entry.stamp)?;
    if let Some(saved) = entry.image() {
        if saved.checksum != found.checksum
            || saved.size != found.size
            || saved.format != found.format
            || saved.animated != found.animated
        {
            return None;
        }
        found.name.clone_from(&saved.name);
        found.captured = saved.captured;
    }
    Some(found)
}

pub(super) fn decode_avif(
    bytes: &[u8],
    pixels: u64,
) -> Result<DynamicImage, super::media::FileError> {
    use super::media::FileError::{Limit, Unsupported};
    use avif_decode::Image;
    use std::io::Read;
    // avif-parse 2 rejects a major brand other than avif before it even
    // checks for a primary item. Let its still reader access that item when
    // the sequence *also* declares avif compatibility. All box offsets stay
    // identical. This reader never owns or changes the archived bytes.
    let bytes = sequence::preview_bytes(bytes).ok_or(Unsupported)?;
    let ftyp = brands(bytes).ok_or(Unsupported)?;
    let decoder = if ftyp.starts_with(b"avif") {
        avif_decode::Decoder::from_avif(bytes)
    } else if has_brand(ftyp, b"avif") {
        let mut cover = bytes[..8].chain(b"avif".as_slice()).chain(&bytes[12..]);
        avif_decode::Decoder::from_reader(&mut cover)
    } else {
        return Err(Unsupported);
    };
    let image = decoder
        .and_then(|d| d.to_image())
        .map_err(|err| match err {
            avif_decode::Error::Dimensions => Limit,
            _ => Unsupported,
        })?;
    macro_rules! convert {
        ($img:expr,|$p:ident|$pixel:expr) => {{
            let (w, h) = ($img.width() as u32, $img.height() as u32);
            if w == 0 || h == 0 || u64::from(w) * u64::from(h) > pixels {
                return Err(Limit);
            }
            let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
            for $p in $img.pixels() {
                rgba.extend_from_slice(&$pixel);
            }
            Ok(DynamicImage::ImageRgba8(
                image::RgbaImage::from_raw(w, h, rgba).ok_or(Unsupported)?,
            ))
        }};
    }
    let hi = |x: u16| (x >> 8) as u8;
    match image {
        Image::Rgb8(img) => convert!(img, |p| [p.r, p.g, p.b, 255]),
        Image::Rgba8(img) => convert!(img, |p| [p.r, p.g, p.b, p.a]),
        Image::Rgb16(img) => convert!(img, |p| [hi(p.r), hi(p.g), hi(p.b), 255]),
        Image::Rgba16(img) => convert!(img, |p| [hi(p.r), hi(p.g), hi(p.b), hi(p.a)]),
        Image::Gray8(img) => convert!(img, |p| [p.value(), p.value(), p.value(), 255]),
        Image::Gray16(img) => convert!(img, |p| [hi(p.value()), hi(p.value()), hi(p.value()), 255]),
    }
}

#[cfg(test)]
#[test]
fn avif_alpha_and_sequence_cover() {
    for key in ["avif", "animated.avif"] {
        let data = super::sample(key);
        assert_eq!(sniff(&data).unwrap().format, ImageFormat::Avif);
        assert!(matches!(
            decode_avif(&data, 767),
            Err(super::media::FileError::Limit)
        ));
        let preview = decode_avif(&data, 768).unwrap().to_rgba8();
        assert_eq!(preview.dimensions(), (32, 24));
        assert!(preview.get_pixel(0, 0).0[3] < 15);
        assert!(preview.get_pixel(18, 18).0[3] > 240);
    }
}

#[test]
fn avif_rejects_shorter_alpha_plane_before_compositing() {
    // The first AV1 item in this synthetic fixture is the alpha plane.
    // Alter its still-picture sequence header to specify 32x23 instead of 32x24.
    let mut data = super::sample("avif");
    let start = data.windows(4).position(|v| v == b"mdat").unwrap() + 4;
    assert_eq!(
        &data[start..start + 8],
        &[0x12, 0, 0x0a, 5, 0x18, 0x11, 0x3f, 0x76]
    );
    data[start + 7] = 0x66;
    assert!(matches!(
        decode_avif(&data, 768),
        Err(super::media::FileError::Unsupported)
    ));
}
