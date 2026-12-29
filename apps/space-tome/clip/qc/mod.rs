// Adapted with modifications from QcClip (mosheng1/QcClip), Apache-2.0.
// Upstream dff0f507b13b2c8b505b09362cdbf540e446621c. See vendor/qcclip for notices.
pub(super) mod capture;
mod formats;
pub(super) mod hash;
pub(super) mod transient;
use capture::*;
pub(super) use formats::ClipboardFormatConfig;
pub(super) struct NativeFormat {
    pub id: u32,
    pub name: String,
}

pub(super) fn capture_native_formats(
    native_formats: Vec<NativeFormat>,
    config: &ClipboardFormatConfig,
    mut read_buffer: impl FnMut(u32) -> Result<Vec<u8>, String>,
) -> Vec<RawFormat> {
    let mut formats = Vec::with_capacity(native_formats.len());
    for (order, native_format) in native_formats.into_iter().enumerate() {
        if !config.includes(&native_format.name) {
            continue;
        }
        let kind = classify_format(native_format.id, &native_format.name);
        let key = stable_format_key(native_format.id, &native_format.name);
        if classify_format_role(kind, &key, &native_format.name) == FormatRole::Internal {
            continue;
        }
        let mut format = if uses_non_global_handle(native_format.id) {
            RawFormat::unsupported(
                "windows",
                key,
                native_format.name,
                kind,
                order as u32,
                "native_handle_unsupported",
                "该格式使用平台句柄，当前不能保存为可恢复字节",
            )
        } else {
            // 逐项读取。超限或延迟失败的格式不影响同一条目的其余数据。
            match read_buffer(native_format.id) {
                Ok(bytes) => RawFormat::captured(
                    "windows",
                    key,
                    native_format.name,
                    kind,
                    bytes,
                    order as u32,
                    is_restorable(native_format.id, kind),
                ),
                Err(error) => RawFormat::failed(
                    "windows",
                    key,
                    native_format.name,
                    kind,
                    order as u32,
                    "clipboard_read_failed",
                    format!("无法读取该格式：{error}"),
                ),
            }
        };
        format.native_format_id = Some(native_format.id);
        format.mime_type = mime_type(kind).map(str::to_owned);
        if native_format.id == 13 {
            format.encoding = Some("utf-16le".to_owned());
        }
        formats.push(format);
    }
    formats
}

pub(super) fn should_ignore_clipboard(
    formats: &[NativeFormat],
    respect_history_exclusion: bool,
    mut read_buffer: impl FnMut(u32) -> Result<Vec<u8>, String>,
) -> bool {
    if !respect_history_exclusion {
        return false;
    }
    // 排除标记只需存在，即使没有可读取的数据也应跳过整次捕获。
    if formats.iter().any(|format| {
        format
            .name
            .eq_ignore_ascii_case("ExcludeClipboardContentFromMonitorProcessing")
    }) {
        return true;
    }

    formats
        .iter()
        .filter(|format| {
            format
                .name
                .eq_ignore_ascii_case("CanIncludeInClipboardHistory")
                || format
                    .name
                    .eq_ignore_ascii_case("CanUploadToCloudClipboard")
        })
        .any(|format| match read_buffer(format.id) {
            // Windows 使用小端 DWORD，后续字节可能是全局内存分配时的填充。
            Ok(bytes) => bytes.get(..4).is_none_or(|value| value == [0; 4]),
            Err(_) => true, // Fail closed for unreadable privacy markers.
        })
}
pub(super) fn standard_format_name(format_id: u32) -> Option<&'static str> {
    Some(match format_id {
        1 => "CF_TEXT",
        2 => "CF_BITMAP",
        3 => "CF_METAFILEPICT",
        4 => "CF_SYLK",
        5 => "CF_DIF",
        6 => "CF_TIFF",
        7 => "CF_OEMTEXT",
        8 => "CF_DIB",
        9 => "CF_PALETTE",
        10 => "CF_PENDATA",
        11 => "CF_RIFF",
        12 => "CF_WAVE",
        13 => "CF_UNICODETEXT",
        14 => "CF_ENHMETAFILE",
        15 => "CF_HDROP",
        16 => "CF_LOCALE",
        17 => "CF_DIBV5",
        0x80 => "CF_OWNERDISPLAY",
        0x81 => "CF_DSPTEXT",
        0x82 => "CF_DSPBITMAP",
        0x83 => "CF_DSPMETAFILEPICT",
        0x8e => "CF_DSPENHMETAFILE",
        _ => return None,
    })
}

fn stable_format_key(format_id: u32, name: &str) -> String {
    standard_format_name(format_id).map_or_else(
        || {
            if format_id >= 0xc000 {
                format!("registered:{name}")
            } else {
                format!("native:{format_id}")
            }
        },
        str::to_owned,
    )
}

pub(super) fn classify_format(format_id: u32, name: &str) -> FormatKind {
    let lower_name = name.to_ascii_lowercase();
    match format_id {
        1 | 7 | 13 => FormatKind::Text,
        2 | 6 | 8 | 17 => FormatKind::Image,
        15 => FormatKind::FileList,
        _ if lower_name.contains("html") => FormatKind::Html,
        _ if lower_name.contains("rich text") || lower_name.contains("rtf") => FormatKind::Rtf,
        _ if image_format(name).is_some() || lower_name.contains("image/") => FormatKind::Image,
        _ if format_id >= 0xc000 => FormatKind::Custom,
        _ => FormatKind::Unknown,
    }
}

fn uses_non_global_handle(format_id: u32) -> bool {
    matches!(format_id, 2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8e)
}

fn is_restorable(format_id: u32, _kind: FormatKind) -> bool {
    !uses_non_global_handle(format_id)
}

fn mime_type(kind: FormatKind) -> Option<&'static str> {
    match kind {
        FormatKind::Text => Some("text/plain"),
        FormatKind::Html => Some("text/html"),
        FormatKind::Rtf => Some("text/rtf"),
        FormatKind::Image => Some("application/octet-stream"),
        FormatKind::FileList => Some("application/x-file-list"),
        FormatKind::Custom | FormatKind::Unknown => None,
    }
}

pub(super) fn select_primary_identity(formats: &[RawFormat]) -> Option<(String, String)> {
    const KEY_PRIORITY: &[&str] = &["CF_UNICODETEXT", "registered:HTML Format", "CF_HDROP"];
    let is_restorable = |format: &&RawFormat| {
        format.capture_state.has_data() && format.restore_state == RestoreState::Restorable
    };
    if let Some(format) = KEY_PRIORITY.iter().find_map(|key| {
        formats
            .iter()
            .filter(is_restorable)
            .find(|format| format.format_key == *key)
    }) {
        return Some((format.format_namespace.clone(), format.format_key.clone()));
    }
    if let Some(format) = formats
        .iter()
        .filter(is_restorable)
        .filter(|format| format.format_kind == FormatKind::Image)
        .min_by_key(|format| image_format_priority(&format.format_key))
    {
        return Some((format.format_namespace.clone(), format.format_key.clone()));
    }
    const PRIORITY: &[FormatKind] = &[
        FormatKind::Text,
        FormatKind::Html,
        FormatKind::FileList,
        FormatKind::Image,
        FormatKind::Rtf,
        FormatKind::Custom,
        FormatKind::Unknown,
    ];
    PRIORITY.iter().find_map(|kind| {
        formats
            .iter()
            .filter(is_restorable)
            .find(|format| format.format_kind == *kind)
            .map(|format| (format.format_namespace.clone(), format.format_key.clone()))
    })
}
/// 默认不响应 Ctrl+V、但支持 Shift+Insert 粘贴的终端程序（进程名，不含扩展名，小写）。
const SHIFT_INSERT_PROCESSES: &[&str] = &[
    "putty",
    "kitty",
    "mintty",
    "xshell",
    "securecrt",
    "mobaxterm",
];
pub(super) fn prefers_shift_insert(process: &str) -> bool {
    SHIFT_INSERT_PROCESSES
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(process))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn native_format(name: &str) -> NativeFormat {
        NativeFormat {
            id: 49_152,
            name: name.to_owned(),
        }
    }

    fn format_with_id(id: u32, name: &str) -> NativeFormat {
        NativeFormat {
            id,
            name: name.to_owned(),
        }
    }

    #[test]
    fn default_capture_reads_common_formats_and_images_without_private_exports() {
        let mut reads = Vec::new();
        let captured = capture_native_formats(
            vec![
                format_with_id(49_152, "Embed Source"),
                format_with_id(49_153, "HTML Format"),
                format_with_id(13, "CF_UNICODETEXT"),
                format_with_id(49_154, "Rich Text Format"),
                format_with_id(8, "CF_DIB"),
                format_with_id(1, "CF_TEXT"),
                format_with_id(17, "CF_DIBV5"),
                format_with_id(49_155, "PNG"),
            ],
            &ClipboardFormatConfig::default(),
            |id| {
                reads.push(id);
                Ok(vec![65; 32])
            },
        );
        assert_eq!(reads, [49_153, 13, 49_154, 8, 1, 17, 49_155]);
        assert_eq!(captured.len(), reads.len());
        assert!(captured
            .iter()
            .all(|format| format.capture_state.has_data()));
        assert_eq!(captured[0].format_order, 1);
        assert_eq!(captured[0].native_format_id, Some(49_153));
        assert_eq!(
            select_primary_identity(&captured),
            Some(("windows".into(), "CF_UNICODETEXT".into()))
        );
    }

    #[test]
    fn custom_capture_matches_exact_native_names_without_category_mapping() {
        let config = ClipboardFormatConfig {
            all: false,
            names: vec!["biff12".into(), "Embed Source".into()],
        };
        let mut reads = Vec::new();
        let captured = capture_native_formats(
            vec![
                format_with_id(13, "CF_UNICODETEXT"),
                format_with_id(49_152, "Biff12"),
                format_with_id(49_153, "Embed Source"),
                format_with_id(49_154, "Biff"),
            ],
            &config,
            |id| {
                reads.push(id);
                Ok(vec![1; 32])
            },
        );
        assert_eq!(reads, [49_152, 49_153]);
        assert_eq!(captured.len(), 2);
        assert_eq!(captured[0].format_key, "registered:Biff12");
        assert!(captured
            .iter()
            .all(|format| format.capture_state.has_data()));
    }

    #[test]
    fn all_mode_reads_private_and_multiple_text_and_image_formats() {
        let config = ClipboardFormatConfig {
            all: true,
            names: Vec::new(),
        };
        let mut reads = Vec::new();
        let captured = capture_native_formats(
            vec![
                format_with_id(49_152, "Embed Source"),
                format_with_id(13, "CF_UNICODETEXT"),
                format_with_id(1, "CF_TEXT"),
                format_with_id(49_153, "Biff12"),
                format_with_id(49_154, "PNG"),
                format_with_id(17, "CF_DIBV5"),
                format_with_id(8, "CF_DIB"),
            ],
            &config,
            |id| {
                reads.push(id);
                Ok(vec![65; 32])
            },
        );
        assert_eq!(reads, [49_152, 13, 1, 49_153, 49_154, 17, 8]);
        assert!(captured
            .iter()
            .all(|format| format.capture_state.has_data()));
    }

    #[test]
    fn selected_formats_keep_full_large_data_and_continue_after_read_failure() {
        let config = ClipboardFormatConfig {
            all: true,
            names: Vec::new(),
        };
        let large = vec![65; 2 * 1024 * 1024];
        let mut reads = Vec::new();
        let captured = capture_native_formats(
            vec![
                format_with_id(13, "CF_UNICODETEXT"),
                format_with_id(49_152, "Biff12"),
                format_with_id(8, "CF_DIB"),
            ],
            &config,
            |id| {
                reads.push(id);
                if id == 49_152 {
                    Err("模拟读取失败".into())
                } else {
                    Ok(large.clone())
                }
            },
        );
        assert_eq!(reads, [13, 49_152, 8]);
        assert_eq!(captured[0].bytes.as_ref().unwrap(), &large);
        assert_eq!(
            captured[1].error_code.as_deref(),
            Some("clipboard_read_failed")
        );
        assert_eq!(captured[2].bytes.as_ref().unwrap(), &large);
    }

    #[test]
    fn empty_selection_does_not_request_any_data() {
        let config = ClipboardFormatConfig {
            all: false,
            names: Vec::new(),
        };
        let captured = capture_native_formats(
            vec![
                format_with_id(13, "CF_UNICODETEXT"),
                native_format("Biff12"),
            ],
            &config,
            |_| panic!("空名单不应请求数据"),
        );
        assert!(captured.is_empty());
    }

    #[test]
    fn unselected_private_only_content_is_not_read() {
        let captured = capture_native_formats(
            vec![native_format("Biff12")],
            &ClipboardFormatConfig::default(),
            |_| panic!("未选择的格式不应请求数据"),
        );
        assert!(captured.is_empty());
    }

    #[test]
    fn all_mode_keeps_handle_limitations_and_omits_internal_formats() {
        let config = ClipboardFormatConfig {
            all: true,
            names: Vec::new(),
        };
        let mut reads = Vec::new();
        let captured = capture_native_formats(
            vec![
                format_with_id(2, "CF_BITMAP"),
                format_with_id(49_152, "DataObject"),
                format_with_id(15, "CF_HDROP"),
            ],
            &config,
            |id| {
                reads.push(id);
                Ok(vec![1; 32])
            },
        );
        assert_eq!(reads, [15]);
        assert_eq!(captured.len(), 2);
        assert_eq!(
            captured[0].error_code.as_deref(),
            Some("native_handle_unsupported")
        );
        assert_eq!(captured[1].format_kind, FormatKind::FileList);
        assert!(captured[1].capture_state.has_data());
    }
}
