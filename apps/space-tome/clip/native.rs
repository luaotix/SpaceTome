//! Win32 adapter for QcClip's format reader. The passive path never calls
//! EmptyClipboard or SetClipboardData. It releases the lock before any file I/O.
use super::{
    media,
    qc::{self, capture::*, NativeFormat},
    settings::Settings,
};
use space_core::clip::{Kind, Parts, MAX_CONTENT, MAX_FORMATS, MAX_TEXT};
use space_platform::clipboard::{Data, Opened, Owner};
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
pub(crate) fn copy_color(text: &str) -> bool {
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
fn single_picture(set: &[NativeFormat], paths: &[PathBuf]) -> bool {
    let [path] = paths else { return false };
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
        let paths = copied_paths(open, &set).ok_or(())?;
        if single_picture(&set, &paths) {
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
fn capture_formats(
    open: &Opened,
    mut set: Vec<NativeFormat>,
    source: String,
    retry: bool,
) -> Result<Option<CapturedClipboard>, ()> {
    // Prefer the Unicode conversion supplied by Windows over two derived code pages.
    if set.iter().any(|f| f.id == 13) {
        set.retain(|f| !matches!(f.id, 1 | 7));
    }
    set.sort_by_key(|f| match f.name.to_ascii_lowercase().as_str() {
        "png" | "image/png" => 0,
        "cf_unicodetext" => 1,
        "cf_dibv5" => 3,
        "cf_dib" => 4,
        _ => 2,
    });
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
        match open.bytes(id as u16, limit) {
            Some(bytes) => {
                if bytes.starts_with(b"\x89PNG\r\n\x1a\n") || id == 17 && bytes.len() > 124 {
                    image = true;
                }
                room -= bytes.len();
                count += 1;
                Ok(bytes)
            }
            None => {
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
            preview_candidate: None,
            source_application: SourceApplication {
                name: Some(source),
                ..Default::default()
            },
        }))
}
pub(super) fn observe(owner: &Owner, settings: &Settings, expected: u32) -> Option<Observation> {
    if SELECTING.load(Ordering::Acquire) || direct_copy() {
        return None;
    }
    let foreground = unsafe { GetForegroundWindow() };
    for delay in [0, 8, 18, 32, 60, 110, 160, 230] {
        if delay != 0 {
            thread::sleep(Duration::from_millis(delay));
        }
        if sequence() != expected || SELECTING.load(Ordering::Acquire) || direct_copy() {
            return None;
        }
        let origin = unsafe { GetClipboardOwner() };
        let app = name(origin)
            .or_else(|| name(foreground))
            .unwrap_or_else(|| "未知来源".into());
        if settings.excludes(&app) || name(foreground).is_some_and(|s| settings.excludes(&s)) {
            return None;
        }
        let Some(open) = Opened::new(owner.hwnd()) else {
            continue;
        };
        if sequence() != expected || unsafe { GetClipboardOwner() } != origin || direct_copy() {
            return None;
        }
        let set = formats(&open, FormatUse::Capture)?;
        if let Ok(value) = capture(&open, set, app, delay < 230) {
            return value;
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
    pub fn application(self) -> Option<String> {
        (self.pid != 0 && self.pid == pid(self.hwnd))
            .then(|| name(self.hwnd))
            .flatten()
    }
    pub fn valid(self) -> bool {
        self.pid != 0
            && self.pid == pid(self.hwnd)
            && unsafe { IsWindowVisible(self.hwnd) != 0 && IsWindowEnabled(self.hwnd) != 0 }
    }
    fn ready(self) -> Output<()> {
        if self.valid() && self.hwnd == unsafe { GetForegroundWindow() } {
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
    for i in 0..18 {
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
    }
    Err(BUSY)
}
fn protect(open: &Opened) -> Output<Private> {
    let set = formats(open, FormatUse::Restore).ok_or(READ)?;
    if file_formats(&set) {
        return Err(FILES);
    }
    if set.is_empty() && unsafe { CountClipboardFormats() } > 0 {
        return Err(READ);
    }
    let saved = open.snapshot().ok_or(READ)?;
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
fn payload(kind: Kind, parts: &Parts) -> Output<Vec<Data>> {
    if kind == Kind::Files {
        return super::files::payload(parts)?
            .into_iter()
            .map(|(id, b)| Data::bytes(id, &b).ok_or(READ))
            .collect();
    }
    let mut out = Vec::new();
    if kind == Kind::Image && !parts.iter().any(|v| v.0 == "CF_DIB" || v.0 == "CF_DIBV5") {
        if let Some(bytes) = media::dib(parts) {
            out.push(Data::bytes(8, &bytes).ok_or(READ)?);
        }
    }
    let allowed = qc::ClipboardFormatConfig::default();
    for (name, bytes) in parts {
        if !allowed.includes(name) || name.eq_ignore_ascii_case("CF_HDROP") {
            continue;
        }
        if let Some(id) = format_id(name) {
            out.push(Data::bytes(id, bytes).ok_or(READ)?);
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
        deliver(owner, target, expected, vec![data], || {})
    } else {
        let open = acquire(owner, expected)?;
        put(&open, vec![data])
    }
}

pub(super) fn paste(
    owner: &Owner,
    target: Target,
    entry: Option<(Kind, &Parts)>,
    expected: u32,
    restored: impl FnOnce(),
) -> Output<()> {
    let data = match entry {
        Some((kind, parts)) => payload(kind, parts)?,
        None => vec![],
    };
    deliver(owner, target, expected, data, restored)
}
pub(super) fn deliver(
    owner: &Owner,
    target: Target,
    expected: u32,
    data: Vec<Data>,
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
    mut data: Vec<Data>,
    ready: impl FnOnce() -> Output<()>,
    deliver: impl FnOnce() -> Output<()>,
    restored: impl FnOnce(),
) -> Output<()> {
    let open = acquire(owner, expected)?;
    if data.is_empty() {
        let text = open
            .unicode(MAX_TEXT * 2, false)
            .filter(|v| !v.is_empty())
            .ok_or("剪贴板没有纯文本")?;
        data.push(Data::text(&text).ok_or(READ)?);
    }
    let old = protect(&open)?;
    let transfer = private(data, true)?;
    ready()?;
    if let Err(e) = publish(&open, transfer) {
        if unsafe { GetClipboardOwner() } == owner.hwnd() {
            restore(open, old, restored)?;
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
            Ok(open) => restore(open, old, restored)?,
            Err(CHANGED) => {} // a newer user copy always wins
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
    let old = protect(&open)?;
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
            std::slice::from_ref(&shell),
            std::slice::from_ref(&path)
        ));
        assert!(single_picture(&[], std::slice::from_ref(&path)));
        assert!(single_picture(&[shell, bmp], std::slice::from_ref(&path)));
        assert!(!single_picture(&[], &[path.clone(), path]));
        assert!(!single_picture(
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
            vec![Data::text("历史第十条").unwrap()],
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
            vec![],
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
        temporary(&owner, sequence(), files(&merged), || Ok(()), paste, || {}).unwrap();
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
                        [&b"\x89PNG\r\n\x1a\n"[..], &[id as u8]].concat(),
                    )],
                ))
            },
        )
        .unwrap();
        let mut paths = vec![];
        temporary(
            &owner,
            sequence(),
            files(&images),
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
            temporary(&owner, seq, vec![], || Err(LOST), || panic!(), || panic!()),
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
                data,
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
            vec![Data::text("临时").unwrap()],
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
            temporary(&owner, seq, vec![], || Ok(()), || panic!(), || panic!()),
            Err(FILES)
        );
        assert_eq!(sequence(), seq);
        // A picker opened with no usable foreground target must leave the
        // user's file transfer intact. Never generate input in this test.
        assert_eq!(
            tool_text(&owner, Some(Target::default()), true, "👩🏽‍💻", seq),
            Err(LOST)
        );
        assert_eq!(sequence(), seq);
        let open = Opened::new(owner.hwnd()).unwrap();
        assert_eq!(open.unicode(100, true).as_deref(), Some("文件"));
        assert!(open
            .bytes(marker, 100)
            .unwrap()
            .starts_with(&2u32.to_le_bytes()));
        println!("PASS isolated native selection, history and plain paste, full restore, new-copy and file guards");
    }
}
