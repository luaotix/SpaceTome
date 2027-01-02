//! An AVIF sequence can carry a picture track without a decodable cover.
//! Inspect bounded ISO BMFF box headers only. Never decode a track or ask the
//! OS to open an external media reference. All offsets are in the same file.
use super::brands;
use std::ops::Range;

fn be(b: &[u8]) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize)
}
fn next<'a>(rest: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let kind = rest.get(4..8)?;
    let (header, n) = match be(rest)? {
        0 => (8, rest.len()),
        1 => (
            16,
            usize::try_from(u64::from_be_bytes(rest.get(8..16)?.try_into().ok()?)).ok()?,
        ),
        n => (8, n),
    };
    let body = rest.get(header..n)?;
    *rest = rest.get(n..)?;
    Some((kind, body))
}
fn child<'a>(mut boxes: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    while !boxes.is_empty() {
        let (kind, body) = next(&mut boxes)?;
        if kind == name {
            return Some(body);
        }
    }
    None
}

// Validate the media ranges even if the primary cover decodes. Offsets
// are absolute, and chunks of a track may be interleaved or span multiple
// media boxes. A zero size on the final box means "until EOF".
struct Layout<'a> {
    movie: &'a [u8],
    media: Vec<Range<usize>>,
}

fn visit<'a>(
    data: &'a [u8],
    mut inspect: impl FnMut(&[u8], &'a [u8], usize) -> Option<()>,
) -> Option<&'a [u8]> {
    let mut top = data;
    while !top.is_empty() {
        // Some HGLOBALs extend past the last complete box. Only trim the
        // borrowed preview view. The database still receives the full payload.
        if top.len() <= 15 && top.iter().all(|&b| b == 0) {
            break;
        }
        let Some((kind, body)) = next(&mut top) else {
            if top.len() <= 15 {
                break;
            }
            return None;
        };
        inspect(kind, body, data.len() - top.len())?;
    }
    Some(&data[..data.len() - top.len()])
}

// Cap top-level boxes and sample-table work while the clipboard is
// open. An inconclusive probe keeps the bitmap available to the worker.
pub(super) fn media_box(mut data: &[u8]) -> bool {
    let mut media = false;
    let mut metadata = 1024 * 1024usize;
    for _ in 0..64 {
        if data.len() < 8 {
            return media;
        }
        let Some((kind, body)) = next(&mut data) else {
            return media && data.len() <= 15;
        };
        if kind == b"mdat" && !body.is_empty() {
            media = true;
        }
        if kind == b"moov" {
            let Some(left) = metadata.checked_sub(body.len()) else {
                return false;
            };
            metadata = left;
        }
    }
    media && data.is_empty()
}

pub(super) fn preview_bytes(data: &[u8]) -> Option<&[u8]> {
    visit(data, |_, _, _| Some(()))
}

fn layout(data: &[u8]) -> Option<Layout<'_>> {
    let mut movie = None;
    let mut media = Vec::new();
    visit(data, |kind, body, end| {
        match kind {
            b"moov" => movie = Some(body),
            b"mdat" if !body.is_empty() => {
                // Bound allocations even for a file made up of tiny boxes.
                if media.len() == 16384 {
                    return None;
                }
                media.push(end - body.len()..end);
            }
            _ => {}
        }
        Some(())
    })?;
    Some(Layout {
        movie: movie?,
        media,
    })
}

// Entries are read in place. Never allocate using an untrusted table count.
fn rows(table: &[u8], stride: usize) -> Option<&[u8]> {
    let count = be(table.get(4..)?)?;
    let entries = table.get(8..)?;
    (count > 0 && count.checked_mul(stride)? == entries.len()).then_some(entries)
}

fn check_chunks(samples: &[u8], media: &[Range<usize>]) -> Option<()> {
    let sizes = child(samples, b"stsz")?;
    let fixed = be(sizes.get(4..)?)?;
    let mut left = be(sizes.get(8..)?)?;
    let mut list = sizes.get(12..)?;
    if left == 0 || (fixed == 0 && left.checked_mul(4)? != list.len()) {
        return None;
    }
    let (offsets, stride) = match child(samples, b"stco") {
        Some(b) => (b, 4),
        None => (child(samples, b"co64")?, 8),
    };
    let mut runs = rows(child(samples, b"stsc")?, 12)?
        .chunks_exact(12)
        .peekable();
    let mut per_chunk = 0;
    for (i, raw) in rows(offsets, stride)?.chunks_exact(stride).enumerate() {
        if runs.peek().is_some_and(|row| be(row) == Some(i + 1)) {
            let run = runs.next()?;
            per_chunk = be(&run[4..])?;
            if be(&run[8..])? == 0 {
                return None;
            }
        }
        if per_chunk == 0 || per_chunk > left {
            return None;
        }
        left -= per_chunk;
        let offset = if stride == 4 {
            be(raw)?
        } else {
            usize::try_from(u64::from_be_bytes(raw.try_into().ok()?)).ok()?
        };
        let size = if fixed != 0 {
            fixed.checked_mul(per_chunk)?
        } else {
            let (chunk, rest) = list.split_at_checked(per_chunk.checked_mul(4)?)?;
            list = rest;
            chunk.chunks_exact(4).try_fold(0usize, |total, entry| {
                let n = be(entry)?;
                if n == 0 {
                    return None;
                }
                total.checked_add(n)
            })?
        };
        let index = media.partition_point(|m| m.end <= offset);
        let range = media.get(index)?;
        if offset < range.start || offset.checked_add(size)? > range.end {
            return None;
        }
    }
    (left == 0 && runs.next().is_none()).then_some(())
}

pub(in crate::clip) fn dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if !super::has_brand(brands(data)?, b"avis") {
        return None;
    }
    let Layout { mut movie, media } = layout(data)?;
    let mut picture = None;
    while !movie.is_empty() {
        let (kind, track) = next(&mut movie)?;
        if kind != b"trak" {
            continue;
        }
        let mdia = child(track, b"mdia")?;
        let handler = child(mdia, b"hdlr")?.get(8..12)?;
        if !matches!(handler, b"pict" | b"auxv") {
            continue;
        }
        let samples = child(child(mdia, b"minf")?, b"stbl")?;
        let desc = child(samples, b"stsd")?;
        let item = child(desc.get(8..)?, b"av01")?;
        let width = u16::from_be_bytes(item.get(24..26)?.try_into().ok()?);
        let height = u16::from_be_bytes(item.get(26..28)?.try_into().ok()?);
        if width == 0 || height == 0 {
            return None;
        }
        check_chunks(samples, &media)?;
        if handler == b"pict" && picture.is_none() {
            picture = Some((width.into(), height.into()));
        }
    }
    picture
}

#[test]
fn bounded_track_survives_without_a_cover_and_rejects_a_short_payload() {
    let mut file = crate::clip::sample("animated.avif");
    assert!(dimensions(&file).is_some());
    assert!(dimensions(&file[..file.len() - 1]).is_none());
    let marker = file.windows(4).position(|s| s == b"meta").unwrap();
    file[marker..marker + 4].copy_from_slice(b"free");
    assert_eq!(dimensions(&file), Some((32, 24)));
    for n in 0..file.len() {
        assert_eq!(dimensions(&file[..n]), None);
    }
    let marker = file.windows(4).position(|s| s == b"mdat").unwrap();
    file[marker - 4..marker].fill(0);
    assert_eq!(dimensions(&file), Some((32, 24)));
    file.pop();
    assert_eq!(dimensions(&file), None);
}

#[test]
fn verify_all_sequence_chunks_even_with_a_cover_and_ignore_minor_version() {
    use super::{animation, sniff};
    use image::ImageFormat::Avif;
    let sample = crate::clip::sample("animated.avif");
    for padding in 1..=15 {
        for value in [0, 0xa5] {
            let mut padded = sample.clone();
            padded.extend(vec![value; padding]);
            assert_eq!(animation(Avif, &padded), Some(true), "padding {padding}");
            assert_eq!(dimensions(&padded), Some((32, 24)));
            assert!(super::decode_avif(&padded, 768).is_ok());
        }
    }
    let mut broken = sample.clone();
    let at = broken.windows(4).position(|s| s == b"mdat").unwrap();
    broken[at - 4..at].fill(0);
    assert_eq!(animation(Avif, &broken), Some(true));
    broken.pop();
    assert_eq!(animation(Avif, &broken), None);
    let mut wrong = crate::clip::sample("avif");
    wrong[12..16].copy_from_slice(b"avis");
    assert_eq!(animation(Avif, &wrong), Some(false));
    let mut foreign = b"\0\0\0\x10ftypmif1avif".to_vec();
    assert!(sniff(&foreign).is_none());
    foreign[12..].copy_from_slice(b"avis");
    assert!(sniff(&foreign).is_none());
}

#[test]
fn check_discontiguous_sequence_media_and_reject_bad_offset_tables() {
    let mut file = crate::clip::sample("animated.avif");
    let at = file.windows(4).position(|s| s == b"meta").unwrap();
    file[at..at + 4].copy_from_slice(b"free");
    let media = file.windows(4).position(|s| s == b"mdat").unwrap() - 4;
    let offsets: Vec<_> = file
        .windows(4)
        .enumerate()
        .filter(|(_, s)| *s == b"stco")
        .map(|(i, _)| i)
        .collect();
    for &at in &offsets {
        let old = be(&file[at + 12..]).unwrap() as u32;
        file[at + 12..at + 16].copy_from_slice(&(old + 9).to_be_bytes());
    }
    file.splice(media..media, b"\0\0\0\x09mdat\0".iter().copied());
    assert_eq!(dimensions(&file), Some((32, 24)));
    let chunk = offsets[0];
    file[chunk + 8..chunk + 12].fill(0);
    assert_eq!(dimensions(&file), None);
}

#[test]
fn sample_tables_cover_all_chunks_including_the_last_one() {
    fn table(tag: &[u8; 4], values: &[u32]) -> Vec<u8> {
        let len = (8 + 4 * values.len()) as u32;
        let mut out = len.to_be_bytes().to_vec();
        out.extend(tag);
        out.extend(values.iter().flat_map(|x| x.to_be_bytes()));
        out
    }
    let mut samples = table(b"stsc", &[0, 2, 1, 1, 1, 2, 2, 1]);
    samples.extend(table(b"stsz", &[0, 0, 3, 3, 2, 4]));
    for offsets in [
        table(b"stco", &[0, 2, 100, 200]),
        table(b"co64", &[0, 2, 0, 100, 0, 200]),
    ] {
        let mut parts = samples.clone();
        parts.extend(offsets);
        assert_eq!(check_chunks(&parts, &[100..103, 200..206]), Some(()));
        assert_eq!(check_chunks(&parts, &[100..103, 200..205]), None);
        assert_eq!(check_chunks(&parts, &[100..103, 201..210]), None);
        assert_eq!(check_chunks(&parts, &[100..103, 200..202, 204..212]), None);
        parts.truncate(parts.len() - 1);
        assert_eq!(check_chunks(&parts, &[100..103, 200..206]), None);
    }
}
