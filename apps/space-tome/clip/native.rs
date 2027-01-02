//! Win32 adapter for QcClip's format reader. The passive path never calls
//! EmptyClipboard or SetClipboardData. It releases the lock before any file I/O.
mod notes;
mod source;
use super::{
    media,
    qc::{self, capture::*, NativeFormat},
    settings::Settings,
};
pub(crate) use notes::notes_exit;
use space_core::clip::{Kind, Parts, MAX_CONTENT, MAX_FORMATS, MAX_TEXT};
use space_platform::clipboard::{Data, Opened, Owner, ReadError};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, SetLastError, HWND},
    System::DataExchange::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub(super) type Output<T> = Result<T, &'static str>;
const BUSY: &str = "剪贴板正被其他程序占用，请稍后重试";
const CHANGED: &str = "剪贴板已更新，本次操作已取消";
const FILES: &str = "正在复制或剪切文件，已保留文件剪贴板。可用「复制」主动替换";
const CLOSED: &str = "原窗口已关闭或无法接收粘贴";
const LOST: &str = "目标窗口已切换，已取消粘贴";
const READ: &str = "当前内容无法完整还原，已保留剪贴板";
const MARK: &str = "SpaceTome.Clipboard.PrivatePaste";
// Dedicated message-only publisher. Closing a clipboard can synthesize
// extra formats and advance the sequence again before the listener runs.
static WRITER: AtomicIsize = AtomicIsize::new(0);
pub(super) fn published_here() -> bool {
    let hwnd = unsafe { GetClipboardOwner() };
    hwnd != 0 && hwnd == WRITER.load(Ordering::Acquire) && pid(hwnd) == std::process::id()
}
// SpaceColor can outlive any one picker or grid. Keep its publisher on the
// UI thread for the session, so the listener can reliably identify a delayed
// WM_CLIPBOARDUPDATE even after the picker window has closed.
static COLOR_WRITER: AtomicIsize = AtomicIsize::new(0);
fn direct_copy() -> bool {
    let h = unsafe { GetClipboardOwner() };
    h != 0
        && (h == COLOR_WRITER.load(Ordering::Acquire) || h == WRITER.load(Ordering::Acquire))
        && pid(h) == std::process::id()
}
#[derive(Clone, Copy)]
pub(crate) enum ColorSource {
    Picker,
    Studio,
}
impl ColorSource {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Picker => "取色",
            Self::Studio => "调色",
        }
    }
}
pub(crate) fn copy_color(text: &str, source: ColorSource) -> bool {
    thread_local! {
        static OWNER:std::cell::OnceCell<Owner> = const {std::cell::OnceCell::new()};
    }
    let Some(data) = Data::text(text) else {
        return false;
    };
    let Some(h) = OWNER.with(|cell| {
        if cell.get().is_none() {
            cell.set(Owner::new()?).ok()?;
        }
        cell.get().map(Owner::hwnd)
    }) else {
        return false;
    };
    COLOR_WRITER.store(h, Ordering::Release);
    let foreground = unsafe { GetForegroundWindow() };
    let prefs = super::active().filter(|s| {
        !s.excludes("SpaceTome")
            && !s.excludes("SpaceColor")
            && !s.excludes(source.label())
            && (pid(foreground) == std::process::id()
                || !name(foreground).is_some_and(|a| s.excludes(&a)))
    });
    let Some(clip) = (0..4).find_map(|attempt| {
        if attempt != 0 {
            thread::sleep(Duration::from_millis(5));
        }
        Opened::new(h)
    }) else {
        return false;
    };
    if !clip.empty() || !clip.put(data) {
        return false;
    }
    let written = sequence();
    drop(clip);
    if let Some(s) = prefs {
        // Windows may have synthesized formats on CloseClipboard. Do not
        // attribute a subsequent external clipboard sequence to this action.
        let current = sequence();
        let token = if unsafe { GetClipboardOwner() } == h {
            current
        } else {
            written
        };
        let stamp = chrono::Utc::now().timestamp_millis();
        if !super::send(super::Job::Color(
            source,
            text.to_owned(),
            stamp,
            s.statistics.then_some(token),
        )) {
            super::ERROR.set(Some("剪藏队列已满，本次调色复制未记录"));
        }
    }
    true
}
static SELECTING: AtomicBool = AtomicBool::new(false);
pub(super) fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
fn pid(h: HWND) -> u32 {
    let mut id = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut id);
    }
    id
}
fn name(h: HWND) -> Option<String> {
    Some(
        space_platform::process::image(pid(h))?
            .file_stem()?
            .to_str()?
            .to_owned(),
    )
}
pub(super) fn format_id(name: &str) -> Option<u16> {
    let format = match name {
        "CF_TEXT" => 1,
        "CF_UNICODETEXT" => 13,
        "CF_OEMTEXT" => 7,
        "CF_TIFF" => 6,
        "CF_DIB" => 8,
        "CF_DIBV5" => 17,
        _ if name.starts_with("CF_") || name.is_empty() || name.contains('\0') => return None,
        _ => unsafe { RegisterClipboardFormatW(crate::native::wide(name).as_ptr()) },
    };
    (format != 0).then_some(format as u16)
}
enum FormatUse {
    Capture,
    Restore,
}

fn checked_formats(
    purpose: FormatUse,
    mut next: impl FnMut(u32) -> Option<u32>,
    mut registered: impl FnMut(u32) -> Option<String>,
) -> Option<Vec<NativeFormat>> {
    let mut out = Vec::new();
    let mut id = 0;
    for _ in 0..=512 {
        id = next(id)?;
        if id == 0 {
            return Some(out);
        }
        let name = if let Some(n) = qc::standard_format_name(id) {
            n.to_owned()
        } else if (0xc000..=0xffff).contains(&id) {
            // Registered formats can be privacy markers. Never skip a name error.
            registered(id)?
        } else if id < 0xc000 && matches!(purpose, FormatUse::Capture) {
            // Unnamed private formats may use owner-managed handles. Leave them
            // untouched and keep looking for standard data and exclusion flags.
            continue;
        } else {
            return None;
        };
        out.push(NativeFormat { id, name });
    }
    None
}
fn formats(_opened: &Opened, purpose: FormatUse) -> Option<Vec<NativeFormat>> {
    checked_formats(
        purpose,
        |id| unsafe {
            SetLastError(0);
            let found = EnumClipboardFormats(id);
            (found != 0 || GetLastError() == 0).then_some(found)
        },
        |id| {
            let mut buf = [0u16; 257];
            let n = unsafe { GetClipboardFormatNameW(id, buf.as_mut_ptr(), buf.len() as i32) };
            if !(1..=255).contains(&n) {
                return None;
            }
            String::from_utf16(&buf[..n as usize]).ok()
        },
    )
}
fn find(set: &[NativeFormat], name: &str) -> Option<u16> {
    set.iter()
        .find(|f| f.name.eq_ignore_ascii_case(name))
        .map(|f| f.id as u16)
}
fn excluded(open: &Opened, set: &[NativeFormat]) -> bool {
    set.is_empty()
        || [
            MARK,
            "Clipboard Viewer Ignore",
            "Clipboard History Ignore",
            "DisableClipboardHistory",
            "Password Manager Clipboard Viewer Ignore",
        ]
        .iter()
        .any(|n| find(set, n).is_some())
        || qc::should_ignore_clipboard(set, true, |id| {
            open.bytes(id as u16, 1024).ok_or_else(String::new)
        })
}
fn file_formats(set: &[NativeFormat]) -> bool {
    set.iter().any(|f| f.id == 15)
        || [
            "FileNameW",
            "FileName",
            "FileGroupDescriptor",
            "FileGroupDescriptorW",
            "FileContents",
            "Shell IDList Array",
            "Preferred DropEffect",
        ]
        .iter()
        .any(|n| find(set, n).is_some())
}
fn copied_paths(open: &Opened, set: &[NativeFormat]) -> Option<Vec<PathBuf>> {
    if let Some(id) = find(set, "Preferred DropEffect") {
        let bytes = open.bytes(id, 4096)?;
        let effect = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
        if effect & 2 != 0 || effect & 1 == 0 {
            return Some(Vec::new());
        }
    }
    if find(set, "CF_HDROP").is_none() {
        let Some(id) = find(set, "FileNameW") else {
            return Some(Vec::new());
        };
        let path = PathBuf::from(media::wide(&open.bytes(id, 65536)?));
        return Some(
            super::files::valid(&path)
                .then_some(path)
                .into_iter()
                .collect(),
        );
    }
    open.file_drop(|_| true, super::files::MAX_PATHS)
        .filter(|paths| paths.iter().all(|path| super::files::valid(path)))
}
pub(super) enum Observation {
    Formats(CapturedClipboard),
    Files(String, Vec<PathBuf>),
    Picture(String, PathBuf, Option<CapturedClipboard>),
}
impl Observation {
    pub fn bytes(&self) -> usize {
        match self {
            Self::Formats(c) | Self::Picture(_, _, Some(c)) => c
                .formats
                .iter()
                .filter_map(|f| f.bytes.as_ref().map(Vec::len))
                .sum(),
            Self::Picture(_, path, None) => path.as_os_str().len() * 2,
            Self::Files(_, paths) => paths.iter().map(|p| p.as_os_str().len()).sum(),
        }
    }
}
// A screenshot can publish several representations in one clipboard
// transaction. Only a genuine Shell copy needs the separate file-list route.
fn single_picture(source: &str, set: &[NativeFormat], paths: &[PathBuf]) -> bool {
    let [path] = paths else { return false };
    // A file copied in Explorer keeps its Shell list even when a handler
    // also advertises a thumbnail, or the file happens to be in Temp.
    if source.eq_ignore_ascii_case("explorer") || source.eq_ignore_ascii_case("explorer.exe") {
        return false;
    }
    if path
        .extension()
        .and_then(|v| v.to_str())
        .and_then(qc::capture::image_format)
        .is_none()
    {
        return false;
    }
    set.iter()
        .any(|f| matches!(qc::classify_format(f.id, &f.name), FormatKind::Image))
        || find(set, "Shell IDList Array").is_none()
            && (find(set, "Preferred DropEffect").is_none()
                || path.starts_with(std::env::temp_dir()))
}
fn capture(
    open: &Opened,
    mut set: Vec<NativeFormat>,
    source: String,
    retry: bool,
) -> Result<Option<Observation>, ()> {
    if excluded(open, &set) {
        return Ok(None);
    }
    if file_formats(&set) && (find(&set, "CF_HDROP").is_some() || find(&set, "FileNameW").is_some())
    {
        // A single FileNameW can be a suggested name. Never interpret an
        // empty Shell list or a cut operation as a screenshot. A bad name
        // must not discard valid native bitmap or encoded image data.
        let paths = if find(&set, "CF_HDROP").is_none()
            && find(&set, "Preferred DropEffect").is_none()
            && set
                .iter()
                .any(|f| matches!(qc::classify_format(f.id, &f.name), FormatKind::Image))
        {
            let name = find(&set, "FileNameW")
                .and_then(|id| open.bytes(id, 65536))
                .map(|b| media::wide(&b))
                .unwrap_or_default();
            let path = PathBuf::from(&name);
            if !super::files::valid(&path) {
                let mut offer = capture_formats(open, set, source, retry)?;
                if let Some(c) = &mut offer {
                    if super::original::valid_name(&name) {
                        c.suggested_name = Some(name);
                    }
                }
                return Ok(offer.map(Observation::Formats));
            }
            vec![path]
        } else {
            copied_paths(open, &set).ok_or(())?
        };
        if single_picture(&source, &set, &paths) {
            set.retain(|f| matches!(qc::classify_format(f.id, &f.name), FormatKind::Image));
            let native = if set.is_empty() {
                None
            } else {
                capture_formats(open, set, source.clone(), retry)?
            };
            return Ok(Some(Observation::Picture(
                source,
                paths.into_iter().next().unwrap(),
                native,
            )));
        }
        return Ok((!paths.is_empty()).then_some(Observation::Files(source, paths)));
    }
    if file_formats(&set)
        && !set
            .iter()
            .any(|f| matches!(qc::classify_format(f.id, &f.name), FormatKind::Image))
    {
        return Ok(None);
    }
    Ok(capture_formats(open, set, source, retry)?.map(Observation::Formats))
}
fn descriptor_name(open: &Opened, set: &[NativeFormat]) -> Option<String> {
    // FILEGROUPDESCRIPTORW with exactly one FILEDESCRIPTORW. Only consume
    // the inline cFileName field. Never request the virtual FileContents.
    let data = open.bytes(find(set, "FileGroupDescriptorW")?, 4096)?;
    if data.get(..4)? != 1u32.to_le_bytes() {
        return None;
    }
    let name = media::wide(data.get(76..596)?);
    super::original::valid_name(&name).then_some(name)
}
// Avoid materializing another large bitmap while the clipboard is locked,
// but never let a PNG signature alone suppress a valid Windows bitmap.
// Windows may round the allocation up beyond the fixed IEND trailer.
fn png_envelope(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && bytes[bytes.len().saturating_sub(28)..]
            .windows(12)
            .any(|tail| tail == b"\0\0\0\0IEND\xaeB\x60\x82")
}

// Inspect bounded container headers only, never pixel data, while the
// clipboard is open. Incomplete headers and broken frame tables must
// not mask a usable bitmap, nor should an unrelated HTML buffer mask it.
fn image_envelope(bytes: &[u8]) -> bool {
    use image::ImageFormat::*;
    if bytes.len() < 22
        || bytes.get(4..8) == Some(b"ftyp")
            && u32::from_be_bytes(bytes[..4].try_into().unwrap()) > 4096
    {
        return false;
    }
    let Some(kind) = super::original::sniff(bytes) else {
        return false;
    };
    let le = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    let complete = || super::original::bitmap_optional(kind.format, bytes);
    match kind.format {
        Png => png_envelope(bytes) && complete(),
        Gif | Avif => complete(),
        Jpeg => bytes[bytes.len() - 17..]
            .windows(2)
            .any(|v| v == [0xff, 0xd9]),
        WebP => {
            (22..=bytes.len()).contains(&(8 + le(&bytes[4..])))
                && matches!(&bytes[12..16], b"VP8 " | b"VP8L" | b"VP8X")
                && complete()
        }
        Bmp => (26..=bytes.len()).contains(&le(&bytes[2..])) && le(&bytes[10..]) < le(&bytes[2..]),
        Ico => {
            let n = u16::from_le_bytes(bytes[4..6].try_into().unwrap()) as usize;
            (1..=256).contains(&n)
                && bytes.get(6..6 + 16 * n).is_some_and(|dir| {
                    dir.chunks_exact(16).all(|v| {
                        let len = le(&v[8..]);
                        let offset = le(&v[12..]);
                        len > 0 && offset >= 6 + 16 * n && offset + len <= bytes.len()
                    })
                })
        }
        Tiff => {
            let little = bytes.starts_with(b"II");
            let offset = if little {
                le(&bytes[4..])
            } else {
                u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize
            };
            offset >= 8
                && bytes.get(offset..offset + 2).is_some_and(|v| {
                    let pair = [v[0], v[1]];
                    let n = if little {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    };
                    n > 0 && offset + 6 + 12 * n as usize <= bytes.len()
                })
        }
        _ => false,
    }
}

fn capture_formats(
    open: &Opened,
    set: Vec<NativeFormat>,
    source: String,
    retry: bool,
) -> Result<Option<CapturedClipboard>, ()> {
    let suggested_name = descriptor_name(open, &set);
    capture_with(set, source, retry, suggested_name, |id, limit| {
        open.bounded_bytes(id, limit)
    })
}

fn capture_with(
    mut set: Vec<NativeFormat>,
    source: String,
    retry: bool,
    suggested_name: Option<String>,
    mut read: impl FnMut(u16, usize) -> Result<Vec<u8>, ReadError>,
) -> Result<Option<CapturedClipboard>, ()> {
    // Prefer the Unicode conversion supplied by Windows over two derived code pages.
    if set.iter().any(|f| f.id == 13) {
        set.retain(|f| !matches!(f.id, 1 | 7));
    }
    set.sort_by_key(|f| match f.name.to_ascii_lowercase().as_str() {
        "gif" | "image/gif" | "webp" | "image/webp" | "avif" | "image/avif" | "apng"
        | "image/apng" => 0,
        "png" | "image/png" => 1,
        "cf_unicodetext" => 1,
        "cf_dibv5" => 3,
        "cf_dib" => 4,
        _ => 2,
    });
    let bitmaps = set.iter().any(|f| matches!(f.id, 8 | 17));
    let encoded: Vec<_> = set
        .iter()
        .filter(|f| qc::capture::image_format(&f.name).is_some())
        .map(|f| f.id)
        .collect();
    let mut room = MAX_CONTENT;
    let mut count = 0;
    let mut image = false;
    let mut missing = false;
    let config = qc::ClipboardFormatConfig::default();
    let mut formats = qc::capture_native_formats(set, &config, |id| {
        if count >= MAX_FORMATS || room == 0 || matches!(id, 8 | 17) && image {
            return Err("派生格式".into());
        }
        let limit = if matches!(id, 1 | 7 | 13) {
            room.min(MAX_TEXT * 2)
        } else {
            room
        };
        match read(id as u16, limit) {
            Ok(bytes) => {
                if bitmaps && !image && encoded.contains(&id) && image_envelope(&bytes)
                    || id == 17 && bytes.len() > 124 && bytes.starts_with(&124u32.to_le_bytes())
                {
                    image = true;
                }
                room -= bytes.len();
                count += 1;
                Ok(bytes)
            }
            Err(ReadError::TooLarge) => Err("格式超过收录限制".into()),
            Err(ReadError::Unavailable) => {
                missing = true;
                Err("格式暂不可用".into())
            }
        }
    });
    if retry && missing {
        return Err(());
    }
    formats.retain(|f| f.bytes.is_some());
    let primary_format_identity = qc::select_primary_identity(&formats);
    Ok(primary_format_identity
        .as_ref()
        .map(|_| ())
        .map(|_| CapturedClipboard {
            statistics_sequence: None,
            observed_ms: chrono::Utc::now().timestamp_millis(),
            formats,
            primary_format_identity,
            suggested_name,
            source_application: SourceApplication {
                name: Some(source),
                ..Default::default()
            },
        }))
}
pub(super) fn observe(
    owner: &Owner,
    settings: &Settings,
    expected: u32,
    previous: Option<u32>,
) -> Option<(Observation, u32)> {
    if SELECTING.load(Ordering::Acquire) || direct_copy() {
        return None;
    }
    // Focus may already have returned to the app underneath a closing
    // window. It remains an exclusion signal, never evidence of authorship.
    let foreground = unsafe { GetForegroundWindow() };
    let origin = unsafe { GetClipboardOwner() };
    let raw = notes::publisher(origin, expected, previous)?;
    let excluded = |key: &str| source::excluded(settings, key);
    if excluded(&raw) || name(foreground).is_some_and(|s| excluded(&s)) {
        return None;
    }
    let app = source::resolve(pid(origin), &raw);
    if excluded(&app) {
        return None;
    }
    for delay in [0, 8, 18, 32, 60, 110, 160, 230] {
        if delay != 0 {
            thread::sleep(Duration::from_millis(delay));
        }
        if sequence() != expected || SELECTING.load(Ordering::Acquire) || direct_copy() {
            return None;
        }
        let Some(open) = Opened::new(owner.hwnd()) else {
            continue;
        };
        if sequence() != expected || unsafe { GetClipboardOwner() } != origin || direct_copy() {
            return None;
        }
        let set = formats(&open, FormatUse::Capture)?;
        if let Ok(value) = capture(&open, set, app.clone(), delay < 230) {
            // Delayed rendering can advance the sequence as we read. No
            // unrelated writer can acquire the clipboard until this lock drops.
            return value.map(|shot| (shot, sequence()));
        }
    }
    None
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Target {
    pub hwnd: HWND,
    pid: u32,
}
impl Target {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            pid: pid(hwnd),
        }
    }
    pub fn application(self, settings: &Settings, captured: Option<&str>) -> Option<String> {
        if self.pid == 0 || self.pid != pid(self.hwnd) {
            return captured
                .filter(|raw| !source::excluded(settings, raw))
                .map(str::to_owned);
        }
        let raw = name(self.hwnd).or_else(|| captured.map(str::to_owned))?;
        if source::excluded(settings, &raw)
            || captured.is_some_and(|key| !key.eq_ignore_ascii_case(&raw))
        {
            return None;
        }
        let app = source::resolve(self.pid, &raw);
        (!source::excluded(settings, &app)).then_some(app)
    }
    pub fn valid(self) -> bool {
        self.pid != 0
            && self.pid == pid(self.hwnd)
            && unsafe { IsWindowVisible(self.hwnd) != 0 && IsWindowEnabled(self.hwnd) != 0 }
    }
    fn ready(self) -> Output<()> {
        if !self.valid() {
            Err(CLOSED)
        } else if self.hwnd == unsafe { GetForegroundWindow() } {
            Ok(())
        } else {
            Err(LOST)
        }
    }
    fn wait_for_handoff(self) -> Output<()> {
        // A small job can run before the UI has returned focus. Wait only
        // while the chooser is in front or Windows is between activations.
        // Any unrelated foreground still fails the final identity check.
        for _ in 0..10 {
            let fg = unsafe { GetForegroundWindow() };
            if fg != 0 && !super::ui::owns(fg) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.wait()
    }
    fn wait(self) -> Output<()> {
        for _ in 0..90 {
            self.ready()?;
            if [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
                .iter()
                .all(|vk| unsafe { GetAsyncKeyState(*vk as i32) >= 0 })
            {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err("请松开快捷键后再粘贴")
    }
    fn issue(self, keys: &str) -> Output<()> {
        self.ready()?;
        space_keys::output::chord(keys).map_err(|_| "目标窗口未接受按键")
    }
}
fn acquire(owner: &Owner, expected: u32) -> Output<Opened> {
    acquire_with_limit(owner, expected, 18)
}
fn acquire_with_limit(owner: &Owner, expected: u32, attempts: usize) -> Output<Opened> {
    for i in 0..attempts {
        if i != 0 {
            thread::sleep(Duration::from_millis(12));
        }
        if let Some(open) = Opened::new(owner.hwnd()) {
            return if sequence() == expected {
                Ok(open)
            } else {
                Err(CHANGED)
            };
        }
        if sequence() != expected {
            return Err(CHANGED);
        }
    }
    Err(BUSY)
}

// Jobs queued during a paste can carry either the original sequence or
// a temporary one. Only a completed restoration by this writer makes
// those stamps equivalent. A new copy breaks the chain immediately.
#[derive(Default)]
pub(super) struct PasteSeries {
    restored: Option<(u32, u32)>,
    pending: Option<FileRestore>,
}
struct FileRestore {
    original: Private,
    before: u32,
    temporary: u32,
    next: Instant,
}
impl PasteSeries {
    pub fn resolve(&self, owner: &Owner, requested: u32) -> u32 {
        if let Some((first, last)) = self.restored {
            if (first..=last).contains(&requested)
                && sequence() == last
                && unsafe { GetClipboardOwner() } == owner.hwnd()
            {
                return last;
            }
        }
        requested
    }

    fn restored(&mut self, owner: &Owner, before: u32) {
        let after = sequence();
        let first = self
            .restored
            .take()
            .filter(|&(_, last)| last == before)
            .map_or(before, |(start, _)| start);
        if first != 0 && after > before && unsafe { GetClipboardOwner() } == owner.hwnd() {
            self.restored = Some((first, after));
        }
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.pending.as_ref().map(|p| p.next)
    }
    // Keep a busy recipient from blocking every subsequent worker job.
    // A newer copy always wins, including a copy by our own writer.
    pub fn retry(&mut self, owner: &Owner, closing: bool) -> Output<Option<u32>> {
        let Some(mut p) = self.pending.take() else {
            return Ok(None);
        };
        if sequence() != p.temporary || unsafe { GetClipboardOwner() } != owner.hwnd() {
            return Ok(None);
        }
        match acquire_with_limit(owner, p.temporary, if closing { 18 } else { 1 }) {
            Ok(open) => {
                restore(open, p.original, || self.restored(owner, p.before))?;
                Ok(Some(p.before))
            }
            Err(CHANGED) => Ok(None),
            Err(BUSY) if !closing => {
                p.next = Instant::now() + Duration::from_millis(500);
                self.pending = Some(p);
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

pub(super) enum Delivery<'a> {
    History(Vec<Data>, &'a mut PasteSeries),
    Prepared(Vec<Data>),
    Plain,
}
impl<'a> Delivery<'a> {
    pub fn history(kind: Kind, parts: &Parts, pastes: &'a mut PasteSeries) -> Output<Self> {
        Ok(Self::History(payload(kind, parts)?, pastes))
    }
}

// Unlike capture, a temporary history paste must also preserve a cut. Keep
// the original DROPFILES bytes and effect, never rebuild a copy-only list.
fn file_snapshot_exclusions(open: &Opened, set: &[NativeFormat]) -> Option<Vec<u16>> {
    find(set, "CF_HDROP")?;
    if let Some(id) = find(set, "Preferred DropEffect") {
        let effect = open
            .bytes(id, 4096)
            .and_then(|bytes| Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?)));
        // Explorer allows COPY | LINK for a copy, MOVE for a cut.
        if !matches!(effect, Some(1 | 2 | 5)) {
            return None;
        }
    }
    let paths = open.file_drop(|_| true, super::files::MAX_PATHS)?;
    if paths.is_empty() || !paths.iter().all(|p| super::files::valid(p)) {
        return None;
    }
    // Explorer also advertises indexed streams for ordinary files. Never
    // read FileContents or re-advertise a descriptor without its streams.
    // Require a Shell item for every path before relying on the file list.
    let mut skip: Vec<_> = [
        "FileContents",
        "FileGroupDescriptor",
        "FileGroupDescriptorW",
    ]
    .into_iter()
    .filter_map(|name| find(set, name))
    .collect();
    if !skip.is_empty() {
        let id = find(set, "Shell IDList Array")?;
        let list = open.bytes(id, 16 * 1024 * 1024)?;
        let count = u32::from_le_bytes(list.get(..4)?.try_into().ok()?) as usize;
        if count != paths.len() || list.len() < (count + 2) * 4 {
            return None;
        }
    }
    // The OLE owner's interface and format map expire on EmptyClipboard.
    skip.extend(
        ["DataObject", "Ole Private Data"]
            .into_iter()
            .filter_map(|name| find(set, name)),
    );
    // Local files can advertise optional Shell metadata without rendering it.
    for name in ["ZoneIdentifier", "FileName", "FileNameW"] {
        if let Some(id) = find(set, name) {
            if !open.available_data(id) {
                skip.push(id);
            }
        }
    }
    Some(skip)
}

fn protect(open: &Opened, history_paste: bool) -> Output<Private> {
    let set = formats(open, FormatUse::Restore).ok_or(READ)?;
    // Never start another temporary transfer on top of an unrestored paste.
    if find(&set, MARK).is_some() && published_here() {
        return Err("正在恢复原剪贴板，请稍后重试");
    }
    let mut skip = Vec::new();
    if file_formats(&set) {
        if !history_paste {
            return Err(FILES);
        }
        skip = file_snapshot_exclusions(open, &set).ok_or(FILES)?;
    }
    if set.is_empty() && unsafe { CountClipboardFormats() } > 0 {
        return Err(READ);
    }
    let saved = open.snapshot_except(&skip).ok_or(READ)?;
    private(saved, false)
}
const PRIVACY: [&str; 3] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "CanIncludeInClipboardHistory",
    "CanUploadToCloudClipboard",
];
struct Private {
    markers: Vec<Data>,
    data: Vec<Data>,
}
fn private(mut data: Vec<Data>, temporary: bool) -> Output<Private> {
    let mut markers = vec![];
    if !data.is_empty() {
        for name in PRIVACY.into_iter().chain(temporary.then_some(MARK)) {
            let id = format_id(name).ok_or(READ)?;
            // Existing opt-in flags must not re-enable history or sync.
            data.retain(|item| item.format() != id);
            markers.push(Data::bytes(id, &[0; 4]).ok_or(READ)?);
        }
    }
    Ok(Private { markers, data })
}
fn put(open: &Opened, data: Vec<Data>) -> Output<()> {
    publish(
        open,
        Private {
            markers: vec![],
            data,
        },
    )
}
fn publish(open: &Opened, transfer: Private) -> Output<()> {
    if !open.empty() {
        return Err(BUSY);
    }
    WRITER.store(unsafe { GetClipboardOwner() }, Ordering::Release);
    // All privacy flags must be installed before publishing the first byte.
    if !transfer.markers.into_iter().all(|marker| open.put(marker)) {
        return Err("无法保护剪贴板历史和云同步");
    }
    let mut success = true;
    for item in transfer.data {
        success &= open.put(item);
    }
    if !success {
        return Err("未能完整写入剪贴板");
    }
    Ok(())
}
fn restore(open: Opened, old: Private, restored: impl FnOnce()) -> Output<()> {
    publish(&open, old)?;
    // CloseClipboard can advance the sequence again. Only a complete restore
    // belongs to the original copy, even when the target rejected the paste.
    drop(open);
    restored();
    Ok(())
}
pub(super) fn encoded_id(name: &str, bytes: &[u8]) -> Option<u16> {
    if super::original::bitmap(name) {
        return format_id(name);
    }
    let encoding = super::original::sniff(bytes)?;
    if qc::capture::image_format(name) == Some(encoding.format) {
        format_id(name)
    } else {
        format_id(&encoding.label.to_ascii_uppercase())
    }
}
fn payload(kind: Kind, parts: &Parts) -> Output<Vec<Data>> {
    if kind == Kind::Files {
        return super::files::payload(parts)?
            .into_iter()
            .map(|(id, b)| Data::bytes(id, &b).ok_or(READ))
            .collect();
    }
    let mut out = Vec::new();
    // Never render a compatibility still from an animated original. Publish
    // the supplied encoding first; the receiving app chooses what to import.
    if kind == Kind::Image {
        // The worker has verified the saved selection and moved it first.
        let (name, bytes) = parts.first().ok_or("无法读取原始图片，未执行粘贴")?;
        let format = encoded_id(name, bytes).ok_or(READ)?;
        out.push(Data::bytes(format, bytes).ok_or(READ)?);
        if super::original::sniff(bytes).is_some_and(|f| super::original::animated(f.format, bytes))
        {
            return Ok(out);
        }
    }
    let allowed = qc::ClipboardFormatConfig::default();
    for (name, bytes) in parts {
        if kind == Kind::Image && qc::capture::image_format(name).is_some() {
            continue;
        }
        if !allowed.includes(name) || name.eq_ignore_ascii_case("CF_HDROP") {
            continue;
        }
        if let Some(id) = format_id(name) {
            if !out.iter().any(|v| v.format() == id) {
                out.push(Data::bytes(id, bytes).ok_or(READ)?);
            }
        }
    }
    if out.is_empty() {
        return Err("此条目没有可粘贴的内容");
    }
    Ok(out)
}
pub(super) fn copy(owner: &Owner, kind: Kind, parts: &Parts, expected: u32) -> Output<()> {
    let data = payload(kind, parts)?;
    let open = acquire(owner, expected)?;
    put(&open, data)?;
    Ok(())
}
pub(super) fn publish_selection(owner: &Owner, data: Vec<Data>, expected: u32) -> Output<()> {
    let open = acquire(owner, expected)?;
    put(&open, data)
}
pub(super) fn tool_text(
    owner: &Owner,
    target: Option<Target>,
    direct: bool,
    value: &str,
    expected: u32,
) -> Output<()> {
    // Glyphs are a single Unicode sequence, not pasted artwork. Leave even
    // non-restorable clipboards (e.g. cut files) alone on the typing path.
    if let Some(target) = target {
        if direct {
            target.wait_for_handoff()?;
            target.ready()?;
            return space_keys::output::text(value, false)
                .map_err(|_| "目标窗口未接受输入，可改用复制");
        }
    }
    let data = Data::text(value).ok_or(READ)?;
    if let Some(target) = target {
        deliver(
            owner,
            target,
            expected,
            Delivery::Prepared(vec![data]),
            || {},
        )
    } else {
        let open = acquire(owner, expected)?;
        put(&open, vec![data])
    }
}

pub(super) fn deliver(
    owner: &Owner,
    target: Target,
    expected: u32,
    data: Delivery<'_>,
    restored: impl FnOnce(),
) -> Output<()> {
    let keys = if name(target.hwnd).is_some_and(|app| qc::prefers_shift_insert(&app)) {
        "Shift+Insert"
    } else {
        "Ctrl+V"
    };
    target.wait_for_handoff()?;
    temporary(
        owner,
        expected,
        data,
        || target.ready(),
        || target.issue(keys),
        restored,
    )
}

fn temporary(
    owner: &Owner,
    expected: u32,
    delivery: Delivery<'_>,
    ready: impl FnOnce() -> Output<()>,
    deliver: impl FnOnce() -> Output<()>,
    restored: impl FnOnce(),
) -> Output<()> {
    let open = acquire(owner, expected)?;
    let old = protect(&open, matches!(delivery, Delivery::History(..)))?;
    let (data, mut series) = match delivery {
        Delivery::History(data, series) => (data, Some(series)),
        Delivery::Prepared(data) => (data, None),
        Delivery::Plain => {
            let text = open
                .unicode(MAX_TEXT * 2, false)
                .filter(|v| !v.is_empty())
                .ok_or("剪贴板没有纯文本")?;
            (vec![Data::text(&text).ok_or(READ)?], None)
        }
    };
    if data.is_empty() {
        return Err("此条目没有可粘贴的内容");
    }
    let transfer = private(data, true)?;
    ready()?;
    let completed = |series: Option<&mut PasteSeries>| {
        if let Some(series) = series {
            series.restored(owner, expected);
        }
        restored();
    };
    if let Err(e) = publish(&open, transfer) {
        if unsafe { GetClipboardOwner() } == owner.hwnd() {
            restore(open, old, || completed(series))?;
        }
        return Err(e);
    }
    drop(open);
    let ours = sequence();
    let sent = if unsafe { GetClipboardOwner() } == owner.hwnd() && sequence() == ours {
        deliver()
    } else {
        Err(CHANGED)
    };
    if sent.is_ok() {
        thread::sleep(Duration::from_millis(260));
    }
    if unsafe { GetClipboardOwner() } == owner.hwnd() {
        match acquire(owner, ours) {
            Ok(open) => restore(open, old, || completed(series))?,
            Err(CHANGED) => {} // a newer user copy always wins
            Err(BUSY) if old.data.iter().any(|d| d.format() == 15) => {
                let series = series.take().ok_or(BUSY)?;
                series.pending = Some(FileRestore {
                    original: old,
                    before: expected,
                    temporary: ours,
                    next: Instant::now() + Duration::from_millis(500),
                });
            }
            Err(_) => return Err("剪贴板被占用，临时内容未能还原"),
        }
    }
    sent
}
pub(super) fn select(
    owner: &Owner,
    target: Target,
    settings: &Settings,
    expected: u32,
    restored: impl FnOnce(),
) -> Output<CapturedClipboard> {
    target.wait()?;
    let app = name(target.hwnd).ok_or(LOST)?;
    if settings.excludes(&app) {
        return Err("此应用已排除");
    }
    selection(
        owner,
        expected,
        app,
        target.pid,
        || target.issue("Ctrl+C"),
        restored,
    )
}
fn selection(
    owner: &Owner,
    expected: u32,
    app: String,
    origin: u32,
    copy: impl FnOnce() -> Output<()>,
    restored: impl FnOnce(),
) -> Output<CapturedClipboard> {
    let open = acquire(owner, expected)?;
    let old = protect(&open, false)?;
    drop(open);
    SELECTING.store(true, Ordering::Release);
    struct Selecting;
    impl Drop for Selecting {
        fn drop(&mut self) {
            SELECTING.store(false, Ordering::Release);
        }
    }
    let _guard = Selecting;
    if sequence() != expected {
        return Err(CHANGED);
    }
    let sent = copy();
    if sent.is_err() && sequence() == expected {
        sent?;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(950) {
        thread::sleep(Duration::from_millis(12));
        if sequence() == expected {
            continue;
        }
        if let Some(open) = Opened::new(owner.hwnd()) {
            if pid(unsafe { GetClipboardOwner() }) != origin {
                return Err(CHANGED);
            }
            // The source owns this change and the clipboard stays locked.
            // Every outcome (including a file or a format error) restores
            // the original before returning. Never touch a third party copy.
            let shot = match formats(&open, FormatUse::Capture) {
                Some(set) if file_formats(&set) => Err(FILES),
                Some(set) => capture(&open, set, app, false).map_err(|_| READ),
                None => Err(READ),
            };
            restore(open, old, restored)?;
            sent?;
            if let Err(e) = shot {
                return Err(e);
            }
            if let Ok(Some(Observation::Formats(c))) = shot {
                return Ok(c);
            }
            return Err("选区内容不可读取或已被排除");
        }
    }
    Err("未复制到选区，请先选中内容")
}

#[cfg(test)]
mod tests {
    #[test]
    fn truncated_png_does_not_suppress_the_bitmap_offer() {
        let mut bytes = crate::clip::sample("png");
        assert!(png_envelope(&bytes));
        assert!(!png_envelope(&bytes[..bytes.len() - 1]));
        bytes.extend([0u8; 15]);
        assert!(png_envelope(&bytes));
    }
    fn native_images(key: &str) -> Vec<NativeFormat> {
        [(8, "CF_DIB"), (17, "CF_DIBV5"), (0xc200, key)]
            .map(|(id, name)| NativeFormat {
                id,
                name: name.into(),
            })
            .into()
    }

    #[test]
    fn damaged_motion_tables_do_not_hide_a_valid_source_bitmap() {
        let mut gif = crate::clip::sample("animated.gif");
        gif.pop();
        // A separator byte in an image block is not a trailer.
        let tail = gif.len() - 2;
        gif[tail] = 0x3b;
        let mut apng = crate::clip::sample("apng");
        let control = apng.windows(4).position(|v| v == b"acTL").unwrap();
        apng[control + 7] += 1;
        let mut webp = crate::clip::sample("animated.webp");
        let frame = webp.windows(4).position(|v| v == b"ANMF").unwrap();
        webp[frame + 4..frame + 8].fill(0xff);
        let mut avif = crate::clip::sample("animated.avif");
        let payload = avif.windows(4).position(|v| v == b"mdat").unwrap();
        avif[payload - 4..payload].fill(0);
        avif.pop();
        let dib = crate::clip::sample("bmp")[14..].to_vec();
        for (name, broken) in [
            ("AVIF", avif),
            ("GIF", gif),
            ("image/webp", webp),
            ("PNG", apng),
        ] {
            let format = crate::clip::original::sniff(&broken).unwrap().format;
            assert_eq!(crate::clip::original::animation(format, &broken), None);
            let shot =
                capture_with(
                    native_images(name),
                    "测试".into(),
                    true,
                    None,
                    |id, _| match id {
                        0xc200 => Ok(broken.clone()),
                        8 => Ok(dib.clone()),
                        _ => Err(ReadError::TooLarge),
                    },
                )
                .unwrap()
                .unwrap();
            let Some((space_core::clip::Command::Save { entry, .. }, parts)) =
                media::record(shot, 0, 52)
            else {
                panic!("valid bitmap lost with {name}")
            };
            assert_eq!(entry.kind, Kind::Image);
            assert!(parts.iter().any(|(n, d)| n == "CF_DIB" && d == &dib));
        }
    }

    #[test]
    fn encoded_original_skips_derived_bitmaps_and_limits_do_not_retry() {
        for (sample, name) in [
            ("gif", "GIF"),
            ("animated.gif", "image/gif"),
            ("animated.webp", "image/webp"),
            ("webp", "WEBP"),
            ("jpeg", "JFIF"),
            ("png", "image/png"),
            ("apng", "APNG"),
            ("bmp", "BMP"),
            ("ico", "image/vnd.microsoft.icon"),
            ("tif", "CF_TIFF"),
            ("avif", "AVIF"),
            ("animated.avif", "image/avif"),
        ] {
            let mut ids = vec![];
            let offer = capture_with(native_images(name), "测试".into(), true, None, |id, _| {
                ids.push(id);
                if id == 0xc200 {
                    Ok(crate::clip::sample(sample))
                } else {
                    Err(ReadError::TooLarge)
                }
            })
            .unwrap()
            .unwrap();
            assert_eq!(ids, [0xc200], "{name}");
            assert_eq!(offer.formats.len(), 1);
        }
        for reason in [ReadError::TooLarge, ReadError::Unavailable] {
            let mut reads = vec![];
            let result = capture_with(
                native_images("image/webp"),
                "测试".into(),
                true,
                None,
                |id, _| {
                    reads.push(id);
                    match id {
                        0xc200 => Ok(crate::clip::sample("animated.webp")[..24].to_vec()),
                        8 => Ok(crate::clip::sample("bmp")[14..].to_vec()),
                        _ => Err(reason),
                    }
                },
            );
            assert_eq!(reads, [0xc200, 17, 8]);
            assert_eq!(result.is_err(), reason == ReadError::Unavailable);
            if let Ok(Some(shot)) = result {
                let (space_core::clip::Command::Save { entry, .. }, _) =
                    media::record(shot, 0, 52).unwrap()
                else {
                    panic!()
                };
                assert_eq!(entry.kind, Kind::Image);
                assert_eq!(entry.width, 32);
            }
        }
    }

    #[test]
    fn one_image_offer_is_not_a_second_file_copy() {
        let shell = NativeFormat {
            id: 0xc100,
            name: "Shell IDList Array".into(),
        };
        let bmp = NativeFormat {
            id: 8,
            name: "CF_DIB".into(),
        };
        let path = PathBuf::from(r"C:\Photos\capture.PNG");
        assert!(!single_picture(
            "Explorer",
            std::slice::from_ref(&bmp),
            std::slice::from_ref(&path)
        ));
        assert!(!single_picture(
            "explorer.exe",
            &[],
            std::slice::from_ref(&path)
        ));
        assert!(!single_picture(
            "shell",
            std::slice::from_ref(&shell),
            std::slice::from_ref(&path)
        ));
        assert!(single_picture("PixPin", &[], std::slice::from_ref(&path)));
        assert!(single_picture(
            "PixPin",
            &[shell, bmp],
            std::slice::from_ref(&path)
        ));
        assert!(!single_picture("PixPin", &[], &[path.clone(), path]));
        assert!(!single_picture(
            "PixPin",
            &[],
            &[PathBuf::from(r"C:\Photos\image.psd")]
        ));
    }
    use super::*;
    use windows_sys::w;

    #[test]
    fn private_formats_do_not_mask_text_or_exclusion_flags() {
        let mut values = [0x200, 13, 0x300, 0xc000, 0].into_iter();
        let set = checked_formats(
            FormatUse::Capture,
            |_| values.next(),
            |id| {
                assert_eq!(id, 0xc000);
                Some(PRIVACY[0].into())
            },
        )
        .unwrap();
        assert_eq!(set.len(), 2);
        assert_eq!(find(&set, "CF_UNICODETEXT"), Some(13));
        assert!(qc::should_ignore_clipboard(&set, true, |_| panic!()));
        let mut values = [13, 0x200, 0].into_iter();
        assert!(checked_formats(FormatUse::Restore, |_| values.next(), |_| panic!()).is_none());
        let mut values = [13, 0x200, 0xffff, 0].into_iter();
        assert!(checked_formats(FormatUse::Capture, |_| values.next(), |_| None).is_none());
        assert!(checked_formats(FormatUse::Capture, |_| Some(0x200), |_| panic!()).is_none());
    }

    #[test]
    fn incomplete_enumeration_never_returns_a_safe_prefix() {
        let mut values = [Some(13), Some(0xc010), None].into_iter();
        assert!(checked_formats(
            FormatUse::Capture,
            |_| values.next().flatten(),
            |_| Some("HTML Format".into())
        )
        .is_none());
        let mut values = [13, 0xc011, 0].into_iter();
        assert!(checked_formats(FormatUse::Capture, |_| values.next(), |_| None).is_none());
        assert!(checked_formats(FormatUse::Capture, |_| Some(13), |_| None).is_none());
        let mut values = [13, 0].into_iter();
        assert_eq!(
            checked_formats(FormatUse::Capture, |_| values.next(), |_| None)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    #[ignore = "Only via tests/clip_station.py in a private station with an owned EDIT"]
    fn private_clipboard() {
        assert!(space_platform::noninteractive_station());
        assert!(std::env::current_dir()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("pairs-clip-"));
        let owner = Owner::new().unwrap();
        // Use the real clipboard in this private station. Never open a
        // relative FileNameW. A missing name must not discard a native DIB.
        let key = format_id("FileNameW").unwrap();
        let png_id = format_id("image/png").unwrap();
        let dib = crate::clip::sample("bmp")[14..].to_vec();
        let png = crate::clip::sample("png");
        for (name, fmt, data, expected, cut) in [
            ("截图.png", 8, &dib, "截图.png", false),
            (r"sub\a.png", png_id, &png, "", false),
            ("坏名?.png", png_id, &png, "", false),
            ("静态.png", png_id, &png, "静态.png", false),
            ("", 8, &dib, "", false),
            ("剪切.png", png_id, &png, "", true),
        ] {
            {
                let open = Opened::new(owner.hwnd()).unwrap();
                assert!(open.empty());
                assert!(open.put(Data::bytes(key, &media::utf16(name)).unwrap()));
                assert!(open.put(Data::bytes(fmt, data).unwrap()));
                if cut {
                    assert!(open.put(
                        Data::bytes(
                            format_id("Preferred DropEffect").unwrap(),
                            &2u32.to_le_bytes()
                        )
                        .unwrap()
                    ));
                }
            }
            let open = Opened::new(owner.hwnd()).unwrap();
            assert_eq!(open.bounded_bytes(fmt, 1), Err(ReadError::TooLarge));
            let set = formats(&open, FormatUse::Capture).unwrap();
            let shot = capture(&open, set, "测试".into(), false).unwrap();
            drop(open);
            if cut {
                assert!(shot.is_none());
                continue;
            }
            let Some(Observation::Formats(shot)) = shot else {
                panic!("missing image for {name}")
            };
            let (space_core::clip::Command::Save { entry, .. }, _) =
                media::record(shot, 0, 50).unwrap()
            else {
                panic!()
            };
            assert_eq!(entry.image().unwrap().name, expected);
            assert_eq!((entry.width, entry.height), (32, 24));
        }
        let edit = unsafe {
            let hwnd = CreateWindowExW(
                0,
                w!("EDIT"),
                w!(""),
                WS_CHILD | (ES_MULTILINE | ES_AUTOVSCROLL) as u32,
                0,
                0,
                280,
                90,
                owner.hwnd(),
                0,
                0,
                std::ptr::null(),
            );
            assert_ne!(hwnd, 0);
            space_platform::window::Window::from_raw(hwnd)
        };
        let string = || unsafe {
            let mut buf = [0u16; 100];
            let len = GetWindowTextW(edit.raw(), buf.as_mut_ptr(), 100);
            String::from_utf16_lossy(&buf[..len as usize])
        };
        let html = format_id("HTML Format").unwrap();
        let protected = |open: &Opened| {
            for name in PRIVACY {
                assert!(open
                    .bytes(format_id(name).unwrap(), 64)
                    .unwrap()
                    .starts_with(&[0; 4]));
            }
        };
        let original = || {
            let open = Opened::new(owner.hwnd()).unwrap();
            protected(&open);
            assert_eq!(open.unicode(1000, true).as_deref(), Some("原剪贴板"));
            assert!(open.bytes(html, 100).unwrap().starts_with(b"<b>test</b>"));
        };
        {
            let open = Opened::new(owner.hwnd()).unwrap();
            put(
                &open,
                vec![
                    Data::text("原剪贴板").unwrap(),
                    Data::bytes(html, b"<b>test</b>\0").unwrap(),
                ],
            )
            .unwrap();
        }
        let paste = || {
            protected(&Opened::new(owner.hwnd()).unwrap());
            unsafe {
                SendMessageW(edit.raw(), WM_PASTE, 0, 0);
            }
            Ok(())
        };
        temporary(
            &owner,
            sequence(),
            Delivery::Prepared(vec![Data::text("历史第十条").unwrap()]),
            || Ok(()),
            paste,
            || {},
        )
        .unwrap();
        assert_eq!(string(), "历史第十条");
        original();
        temporary(
            &owner,
            sequence(),
            Delivery::Plain,
            || Ok(()),
            || {
                assert_eq!(unsafe { IsClipboardFormatAvailable(html as u32) }, 0);
                paste()
            },
            || {},
        )
        .unwrap();
        assert_eq!(string(), "历史第十条原剪贴板");
        original();
        let before = sequence();
        let mut book = crate::clip::activity::Book::default();
        let kind = space_core::clipboard_stats::Content::Text;
        book.current = Some((before, kind));
        let captured = selection(
            &owner,
            before,
            "test".into(),
            std::process::id(),
            || {
                unsafe {
                    SendMessageW(
                        edit.raw(),
                        windows_sys::Win32::UI::Controls::EM_SETSEL,
                        0,
                        5,
                    );
                    SendMessageW(edit.raw(), WM_COPY, 0, 0);
                }
                Ok(())
            },
            || book.restored(before),
        )
        .unwrap();
        let (space_core::clip::Command::Save { slot, entry, .. }, _) =
            media::record(captured, 3, 100).unwrap()
        else {
            panic!()
        };
        assert_eq!(slot, 3);
        assert_eq!(entry.body, "历史第十条");
        original();
        let after = sequence();
        assert_ne!(before, after);
        assert_eq!(book.current, Some((after, kind)));
        let now = chrono::Local::now();
        book.by_key(before, "demo", now.timestamp_millis(), false);
        book.by_key(after, "demo", now.timestamp_millis(), false);
        book.seed(now.format("%Y-%m-%d").to_string(), [0; 2], false);
        assert_eq!(book.footer.as_ref().unwrap().1, [0, 1]);
        let picked = selection(
            &owner,
            sequence(),
            "test".into(),
            std::process::id(),
            || {
                let open = Opened::new(owner.hwnd()).unwrap();
                put(
                    &open,
                    vec![Data::bytes(
                        format_id("Preferred DropEffect").unwrap(),
                        &1u32.to_le_bytes(),
                    )
                    .unwrap()],
                )
            },
            || book.restored(after),
        );
        assert!(matches!(picked, Err(FILES)));
        original();
        assert_eq!(book.current, Some((sequence(), kind)));
        // Exercise one native paste of several rows, including a surrogate
        // pair, then let the shell parse a real two-file DROPFILES payload.
        use crate::clip::transfer;
        use space_core::clip::Entry;
        let files = |d: &transfer::Payload| {
            d.formats
                .iter()
                .map(|(id, b)| Data::bytes(*id, b).unwrap())
                .collect::<Vec<_>>()
        };
        let merged = transfer::prepare(
            &crate::test_output::root(),
            &[9, 4],
            &transfer::Method::Drag(0),
            |id| {
                Ok((
                    Entry {
                        id,
                        body: format!("第{id}条🙂"),
                        ..Default::default()
                    },
                    vec![],
                ))
            },
        )
        .unwrap();
        unsafe {
            SetWindowTextW(edit.raw(), w!(""));
        }
        temporary(
            &owner,
            sequence(),
            Delivery::Prepared(files(&merged)),
            || Ok(()),
            paste,
            || {},
        )
        .unwrap();
        assert_eq!(string(), "第9条🙂\r\n第4条🙂");
        original();
        let images = transfer::prepare(
            &crate::test_output::root(),
            &[8, 5],
            &transfer::Method::Drag(0),
            |id| {
                Ok((
                    Entry {
                        id,
                        kind: Kind::Image,
                        ..Default::default()
                    },
                    vec![(
                        "PNG".into(),
                        [crate::clip::sample("png"), vec![id as u8]].concat(),
                    )],
                ))
            },
        )
        .unwrap();
        let mut paths = vec![];
        temporary(
            &owner,
            sequence(),
            Delivery::Prepared(files(&images)),
            || Ok(()),
            || {
                let open = Opened::new(owner.hwnd()).unwrap();
                paths = open.file_drop(|_| true, 10).unwrap();
                assert_eq!(paths.len(), 2);
                assert_eq!(std::fs::read(&paths[0]).unwrap().last(), Some(&8));
                assert_eq!(std::fs::read(&paths[1]).unwrap().last(), Some(&5));
                Ok(())
            },
            || {},
        )
        .unwrap();
        original();
        drop(images);
        assert!(paths.iter().all(|p| !p.exists()));
        let seq = sequence();
        assert_eq!(
            temporary(
                &owner,
                seq,
                Delivery::Plain,
                || Err(LOST),
                || panic!(),
                || panic!()
            ),
            Err(LOST)
        );
        assert_eq!(sequence(), seq);
        original();
        // A failed delivery still restores the original formats. Only a
        // subsequent system paste of that restored copy counts as a paste.
        for data in [vec![], vec![Data::text("历史").unwrap()], files(&merged)] {
            let before = sequence();
            let mut failed = crate::clip::activity::Book::default();
            failed.current = Some((before, kind));
            let result = temporary(
                &owner,
                before,
                if data.is_empty() {
                    Delivery::Plain
                } else {
                    Delivery::Prepared(data)
                },
                || Ok(()),
                || Err(LOST),
                || failed.restored(before),
            );
            assert_eq!(result, Err(LOST));
            original();
            let after = sequence();
            assert_ne!(before, after);
            assert_eq!(failed.current, Some((after, kind)));
            failed.seed(now.format("%Y-%m-%d").to_string(), [0; 2], false);
            failed.by_key(before, "demo", now.timestamp_millis(), false);
            assert_eq!(failed.footer.as_ref().unwrap().1, [0, 0]);
            failed.by_key(after, "demo", now.timestamp_millis(), false);
            assert_eq!(failed.footer.as_ref().unwrap().1, [0, 1]);
        }
        temporary(
            &owner,
            sequence(),
            Delivery::Prepared(vec![Data::text("临时").unwrap()]),
            || Ok(()),
            || {
                let open = Opened::new(owner.hwnd()).unwrap();
                put(&open, vec![Data::text("新的复制").unwrap()])?;
                Ok(())
            },
            || panic!("a newer copy was not restored"),
        )
        .unwrap();
        let open = Opened::new(owner.hwnd()).unwrap();
        assert_eq!(open.unicode(200, true).as_deref(), Some("新的复制"));
        drop(open);
        let known = sequence();
        book.current = Some((known, kind));
        let other = Owner::new().unwrap();
        let open = Opened::new(other.hwnd()).unwrap();
        assert!(open.empty() && open.put(Data::text("其他窗口的复制").unwrap()));
        drop(open);
        assert_ne!(sequence(), known);
        book.restored(known);
        book.by_key(sequence(), "demo", now.timestamp_millis(), false);
        assert_eq!(book.footer.as_ref().unwrap().1, [0, 1]);
        let open = Opened::new(owner.hwnd()).unwrap();
        let marker = format_id("Preferred DropEffect").unwrap();
        put(
            &open,
            vec![
                Data::bytes(marker, &2u32.to_le_bytes()).unwrap(),
                Data::text("文件").unwrap(),
            ],
        )
        .unwrap();
        drop(open);
        let seq = sequence();
        assert_eq!(
            temporary(
                &owner,
                seq,
                Delivery::Plain,
                || Ok(()),
                || panic!(),
                || panic!()
            ),
            Err(FILES)
        );
        assert_eq!(sequence(), seq);
        // A picker opened with no usable foreground target must leave the
        // user's file transfer intact. Never generate input in this test.
        assert_eq!(
            tool_text(&owner, Some(Target::default()), true, "👩🏽‍💻", seq),
            Err(CLOSED)
        );
        assert_eq!(sequence(), seq);
        let open = Opened::new(owner.hwnd()).unwrap();
        assert_eq!(open.unicode(100, true).as_deref(), Some("文件"));
        assert!(open
            .bytes(marker, 100)
            .unwrap()
            .starts_with(&2u32.to_le_bytes()));
        drop(open);
        history_over_files(&owner, marker);
        private_drag_receiver();
        println!("PASS isolated native selection, history and plain paste, full restore, new-copy and file guards");
    }

    fn private_drag_receiver() {
        use crate::clip::transfer::{prepare, Method};
        use space_core::clip::Entry;
        let start = sequence();
        let profile = std::env::current_dir().unwrap();
        for (kind, text) in [
            (Kind::Text, "剪藏 🙂"),
            (Kind::Link, "https://example.test/link"),
            (Kind::Rich, "fallback"),
        ] {
            let rich = kind == Kind::Rich;
            let transfer = prepare(&profile, &[1], &Method::Drag(1), |_| {
                let mut parts = vec![("CF_UNICODETEXT".to_owned(), media::utf16(text))];
                if rich {
                    parts.push((
                        "Rich Text Format".into(),
                        br"{\rtf1\ansi\b styled}".to_vec(),
                    ));
                }
                Ok((
                    Entry {
                        kind,
                        body: text.to_owned(),
                        link: if kind == Kind::Link {
                            text.to_owned()
                        } else {
                            String::new()
                        },
                        ..Default::default()
                    },
                    parts,
                ))
            })
            .unwrap();
            let format = if rich {
                format_id("Rich Text Format").unwrap()
            } else {
                13
            };
            let imported =
                space_platform::com::drag::private_rich_edit(&transfer.formats, format).unwrap();
            assert_eq!(
                imported.trim_end_matches('\r'),
                if rich { "styled" } else { text }
            );
            assert_eq!(start, sequence());
        }
        println!(
            "PASS real RichEdit OLE import of drag text, URL and RTF with unchanged clipboard"
        );

        // Use the isolated working directory. No user images or real file selection.
        use space_platform::com::drag::private_shell_path;
        for (key, format, ext) in [
            ("animated.webp", "image/webp", "webp"),
            ("animated.gif", "GIF", "gif"),
            ("apng", "image/apng", "png"),
            ("animated.avif", "AVIF", "avif"),
            ("jpeg", "JPEG", "jpg"),
            ("ico", "image/x-icon", "ico"),
            ("tif", "CF_TIFF", "tiff"),
            ("bmp", "BMP", "bmp"),
        ] {
            let bytes = crate::clip::sample(key);
            let drag = prepare(&profile, &[5], &Method::Drag(5), |_| {
                Ok((
                    Entry {
                        kind: Kind::Image,
                        ..Default::default()
                    },
                    vec![(format.into(), bytes.clone())],
                ))
            })
            .unwrap();
            let path = private_shell_path(&drag.formats).unwrap();
            assert_eq!(path.extension().unwrap(), ext);
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert!(drag.formats.contains(&(format_id(format).unwrap(), bytes)));
            assert!(!drag.formats.iter().any(|(id, _)| matches!(*id, 8 | 17)));
            drop(drag);
            assert!(!path.exists());
            assert_eq!(start, sequence());
        }
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(3, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        let image = prepare(&profile, &[2], &Method::Drag(2), |_| {
            Ok((
                Entry {
                    kind: Kind::Image,
                    ..Default::default()
                },
                vec![("PNG".into(), png.clone())],
            ))
        })
        .unwrap();
        assert!(image
            .formats
            .iter()
            .any(|(id, b)| Some(*id) == format_id("PNG") && b == &png));
        assert!(!image.formats.iter().any(|p| p.0 == 8));
        let path = private_shell_path(&image.formats).unwrap();
        assert!(path.starts_with(profile.join("Runtime/SpaceClip")));
        assert_eq!(std::fs::read(&path).unwrap(), png);
        let file = prepare(&profile, &[3], &Method::Drag(3), |_| {
            let (space_core::clip::Command::Save { entry, .. }, parts) =
                crate::clip::files::record(std::slice::from_ref(&path), "shell", 1).unwrap()
            else {
                unreachable!()
            };
            Ok((entry, parts))
        })
        .unwrap();
        assert!(file.scratch.is_none());
        assert_eq!(private_shell_path(&file.formats).unwrap(), path);
        assert_eq!(std::fs::read(&path).unwrap(), png);
        drop(image);
        assert!(!path.exists());
        assert_eq!(start, sequence());
        println!(
            "PASS Shell HDROP for PNG and file, no derived DIB, lease cleanup and unchanged clipboard"
        );
    }

    fn history_over_files(owner: &Owner, marker: u16) {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(3, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let text = |s| ("CF_UNICODETEXT".to_owned(), media::utf16(s));
        let url = "https://example.test/paste";
        let cases = [
            (Kind::Text, vec![text("剪藏 🙂")]),
            (Kind::Image, vec![("PNG".to_owned(), png.into_inner())]),
            (
                Kind::Link,
                vec![
                    text(url),
                    ("UniformResourceLocatorW".into(), media::utf16(url)),
                ],
            ),
            (
                Kind::Rich,
                vec![
                    text("bold"),
                    ("HTML Format".into(), b"<b>bold</b>\0".to_vec()),
                    ("Rich Text Format".into(), br"{\rtf1\b bold}".to_vec()),
                ],
            ),
        ];
        let mut series = PasteSeries::default();
        let paths = [
            PathBuf::from(r"C:\文件夹\文稿.txt"),
            PathBuf::from(r"D:\目录"),
        ];
        let drop_bytes = crate::clip::transfer::file_drop(&paths);
        let files = || Data::bytes(15, &drop_bytes).unwrap();
        let effect = |n: u32| Data::bytes(marker, &n.to_le_bytes()).unwrap();
        let set = |data| put(&Opened::new(owner.hwnd()).unwrap(), data).unwrap();
        let receive = |kind: Kind, parts: &Parts| {
            let open = Opened::new(owner.hwnd()).unwrap();
            for (name, value) in parts {
                assert!(
                    open.bytes(format_id(name).unwrap(), 8192)
                        .unwrap()
                        .starts_with(value),
                    "{name}"
                );
            }
            if kind == Kind::Image {
                assert!(open.bytes(8, 8192).is_none());
            }
            assert_eq!(unsafe { IsClipboardFormatAvailable(15) }, 0);
            assert_eq!(unsafe { IsClipboardFormatAvailable(marker.into()) }, 0);
            Ok(())
        };
        let check_files = |mode: u32| {
            let open = Opened::new(owner.hwnd()).unwrap();
            assert_eq!(open.file_drop(|_| true, 10).unwrap(), paths);
            assert!(open.bytes(15, 8192).unwrap().starts_with(&drop_bytes));
            if mode != 0 {
                assert!(open
                    .bytes(marker, 64)
                    .unwrap()
                    .starts_with(&mode.to_le_bytes()));
            } else {
                assert_eq!(unsafe { IsClipboardFormatAvailable(marker.into()) }, 0);
            }
            assert_eq!(open.unicode(200, true).as_deref(), Some("原路径文字"));
            for name in [
                MARK,
                "PNG",
                "HTML Format",
                "Rich Text Format",
                "UniformResourceLocatorW",
            ] {
                assert_eq!(
                    unsafe { IsClipboardFormatAvailable(format_id(name).unwrap().into()) },
                    0
                );
            }
        };
        for mode in [0, 1, 2, 5] {
            let mut original = vec![files(), Data::text("原路径文字").unwrap()];
            if mode != 0 {
                original.push(effect(mode));
            }
            set(original);
            let first = sequence();
            assert_eq!(
                temporary(
                    owner,
                    first,
                    Delivery::Plain,
                    || Ok(()),
                    || panic!(),
                    || panic!()
                ),
                Err(FILES)
            );
            assert_eq!(sequence(), first);
            let mut queued = first;
            for (kind, parts) in &cases {
                for result in [Ok(()), Err(LOST)] {
                    // Model both a hotkey already queued at the start, and
                    // one queued while the last temporary payload was live.
                    assert_eq!(series.resolve(owner, first), sequence());
                    let expected = series.resolve(owner, queued);
                    assert_eq!(expected, sequence());
                    let mut restored = false;
                    assert_eq!(
                        temporary(
                            owner,
                            expected,
                            Delivery::history(*kind, parts, &mut series).unwrap(),
                            || Ok(()),
                            || {
                                receive(*kind, parts)?;
                                queued = sequence();
                                result
                            },
                            || restored = true
                        ),
                        result
                    );
                    assert!(restored && series.deadline().is_none());
                    check_files(mode);
                }
            }
            set(vec![Data::text("后来的复制").unwrap()]);
            assert_eq!(series.resolve(owner, queued), queued);
            assert_eq!(
                temporary(
                    owner,
                    queued,
                    Delivery::history(Kind::Text, &cases[0].1, &mut series).unwrap(),
                    || panic!(),
                    || panic!(),
                    || panic!()
                ),
                Err(CHANGED)
            );
        }
        println!("PASS history text, image, link and HTML/RTF across file lists, copy, cut, queued presses and failures");
        let (kind, parts) = &cases[0];
        for bad in [
            vec![effect(2)],
            vec![files(), effect(3)],
            vec![
                files(),
                Data::bytes(format_id("FileContents").unwrap(), b"virtual").unwrap(),
            ],
        ] {
            set(bad);
            let before = sequence();
            assert_eq!(
                temporary(
                    owner,
                    before,
                    Delivery::history(*kind, parts, &mut series).unwrap(),
                    || Ok(()),
                    || panic!(),
                    || panic!()
                ),
                Err(FILES)
            );
            assert_eq!(sequence(), before);
        }
        set(vec![files(), effect(2)]);
        temporary(
            owner,
            sequence(),
            Delivery::history(*kind, parts, &mut series).unwrap(),
            || Ok(()),
            || {
                receive(*kind, parts)?;
                set(vec![Data::text("更新").unwrap()]);
                Ok(())
            },
            || panic!("must not revive a superseded cut"),
        )
        .unwrap();
        assert_eq!(
            Opened::new(owner.hwnd())
                .unwrap()
                .unicode(100, true)
                .as_deref(),
            Some("更新")
        );
        // Hold the private clipboard across the normal retry window. Keep
        // the file snapshot only until release or an intervening copy.
        for replace in [false, true] {
            set(vec![files(), effect(2), Data::text("原路径文字").unwrap()]);
            let before = sequence();
            thread::scope(|scope| {
                let (start, go) = std::sync::mpsc::channel();
                let (locked, wait) = std::sync::mpsc::channel();
                let (release, done) = std::sync::mpsc::channel();
                let reader = scope.spawn(move || {
                    go.recv_timeout(Duration::from_secs(2)).unwrap();
                    let _open = Opened::new(0).unwrap();
                    locked.send(()).unwrap();
                    let _ = done.recv_timeout(Duration::from_secs(3));
                });
                temporary(
                    owner,
                    before,
                    Delivery::history(*kind, parts, &mut series).unwrap(),
                    || Ok(()),
                    || {
                        start.send(()).unwrap();
                        wait.recv_timeout(Duration::from_secs(2)).unwrap();
                        Ok(())
                    },
                    || panic!("still locked"),
                )
                .unwrap();
                assert!(series.deadline().is_some());
                assert_eq!(series.retry(owner, false), Ok(None));
                release.send(()).unwrap();
                reader.join().unwrap();
            });
            if replace {
                set(vec![Data::text("新复制").unwrap()]);
                assert_eq!(series.retry(owner, false), Ok(None));
                assert_eq!(
                    Opened::new(owner.hwnd())
                        .unwrap()
                        .unicode(100, true)
                        .as_deref(),
                    Some("新复制")
                );
            } else {
                assert_eq!(series.retry(owner, false), Ok(Some(before)));
                check_files(2);
            }
            assert!(series.deadline().is_none());
        }
        println!("PASS delayed file restoration after clipboard lock and superseding copy");

        // Use a Shell file object with delayed formats as well as flat HGLOBALs.
        use windows::{
            core::{Interface, PCWSTR},
            Win32::{
                System::Com::IDataObject,
                UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
            },
        };
        use windows_sys::Win32::System::Ole::OleSetClipboard;
        let _apartment = space_platform::com::Apartment::ole().unwrap();
        let path = std::env::current_dir().unwrap().join("prepared");
        let wide = crate::native::wide(path.to_str().unwrap());
        unsafe {
            let item: IShellItem =
                SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).unwrap();
            let object: IDataObject = item.BindToHandler(None, &BHID_DataObject).unwrap();
            assert!(OleSetClipboard(object.as_raw()) >= 0);
            for (kind, parts) in &cases {
                temporary(
                    owner,
                    sequence(),
                    Delivery::history(*kind, parts, &mut series).unwrap(),
                    || Ok(()),
                    || receive(*kind, parts),
                    || {},
                )
                .unwrap();
                let open = Opened::new(owner.hwnd()).unwrap();
                assert_eq!(
                    open.file_drop(|_| true, 10).unwrap(),
                    std::slice::from_ref(&path)
                );
            }
        }
        println!("PASS all four history formats over a Windows Shell file data object");
    }
}
