//! Only a shell file list can create this record. Never open a path while
//! indexing, rendering, searching, or deleting it. Replay as a copy, never a cut.
use super::{media, native::Output, transfer};
use sha2::{Digest, Sha256};
use space_core::clip::{Command, Entry, Kind, Parts, FILE_PATHS};
use std::path::{Component, Path, PathBuf, Prefix};

pub(super) const MAX_PATHS: usize = 2048;
const INVALID: &str = "文件路径无效，无法还原";
pub(super) fn valid(path: &Path) -> bool {
    let Some(raw) = path.to_str() else {
        return false;
    };
    if !path.is_absolute()
        || raw.chars().any(char::is_control)
        || raw.contains(['*', '?', '"', '|', '<', '>', '/'])
    {
        return false;
    }
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(_, _))
        && !raw[prefix.as_os_str().len()..].contains(':')
        && parts.all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}

pub(super) fn record(paths: &[PathBuf], source: &str, stamp: i64) -> Option<(Command, Parts)> {
    if !(1..=MAX_PATHS).contains(&paths.len()) || !paths.iter().all(|p| valid(p)) {
        return None;
    }
    let body = paths
        .iter()
        .map(|p| p.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\r\n");
    let bytes = media::utf16(&body);
    if bytes.len() > 4 * 1024 * 1024 {
        return None;
    }
    let name = paths[0]
        .file_name()
        .unwrap_or(paths[0].as_os_str())
        .to_string_lossy();
    let name: String = name.chars().take(150).collect();
    let title = if paths.len() == 1 {
        name
    } else {
        format!("{} 项 · {name}", paths.len())
    };
    let digest = Sha256::new()
        .chain_update(FILE_PATHS)
        .chain_update(&bytes)
        .finalize()
        .into();
    let entry = Entry {
        source: source.into(),
        stamp,
        body,
        title,
        kind: Kind::Files,
        ..Default::default()
    };
    Some((
        Command::Save {
            entry,
            digest,
            slot: 0,
            policy: Default::default(),
        },
        vec![(FILE_PATHS.into(), bytes)],
    ))
}

pub(super) fn paths(parts: &Parts) -> Output<Vec<PathBuf>> {
    let [(name, data)] = parts.as_slice() else {
        return Err(INVALID);
    };
    if name != FILE_PATHS || data.len() > 4 * 1024 * 1024 {
        return Err(INVALID);
    }
    let text = media::wide(data);
    if media::utf16(&text) != *data {
        return Err(INVALID);
    }
    let paths: Vec<_> = text
        .split("\r\n")
        .take(MAX_PATHS + 1)
        .map(PathBuf::from)
        .collect();
    if paths.len() > MAX_PATHS || !paths.iter().all(|p| valid(p)) {
        return Err(INVALID);
    }
    Ok(paths)
}

pub(super) fn payload(parts: &Parts) -> Output<transfer::Formats> {
    let list = paths(parts)?;
    Ok(vec![
        (15, transfer::file_drop(&list)),
        (13, parts[0].1.clone()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiple_and_missing_paths_remain_plain_text_and_copy_only() {
        let input = [
            PathBuf::from(r"C:\文件夹\不存在.docx"),
            PathBuf::from(r"D:\目录"),
        ];
        let (Command::Save { entry, .. }, parts) = record(&input, "test", 42).unwrap() else {
            panic!()
        };
        assert_eq!(entry.kind, Kind::Files);
        assert_eq!(paths(&parts).unwrap(), input);
        let data = payload(&parts).unwrap();
        assert_eq!(data[0], (15, transfer::file_drop(&input)));
        assert_eq!(data[1], (13, media::utf16(&entry.body)));
        assert_eq!(data.len(), 2);
        for bad in [
            r"relative.txt",
            r"C:\..\other",
            r"\\.\device",
            r"C:\data:stream",
            "C:\\x\nD:\\y",
        ] {
            assert!(record(&[PathBuf::from(bad)], "test", 0).is_none());
        }
    }
}
