//! A transaction over Win32 clipboard formats. Never replace clipboard data
//! written concurrently by another application. Drop rolls back a failed edit.
use super::{pid, require, Check, Result, UNKNOWN};
use space_platform::clipboard::{Data, Opened, Owner};
use std::time::{Duration, Instant};
use windows_sys::{
    w,
    Win32::{Foundation::HWND, System::DataExchange::*, UI::WindowsAndMessaging::*},
};

const BUSY: &str = "剪贴板不可用，已停止包裹。";
const UNSUPPORTED: &str = "无法完整保留当前剪贴板，已停止包裹。";
const RACE: &str = "剪贴板内容已变化，已保留新内容。";
const RESTORE: &str = "剪贴板未能完整恢复。";

/// Let the STA service synchronous WM_RENDERFORMAT / WM_DESTROYCLIPBOARD
/// messages while a different process handles the copy or paste request.
pub(super) fn wait(duration: Duration) {
    let started = Instant::now();
    while started.elapsed() < duration {
        unsafe {
            let mut msg = std::mem::zeroed();
            PeekMessageW(&mut msg, 0, 0, 0, PM_QS_SENDMESSAGE);
        }
        std::thread::sleep(
            duration
                .saturating_sub(started.elapsed())
                .min(Duration::from_millis(6)),
        );
    }
}

fn open(owner: &Owner) -> Result<Opened> {
    for _ in 0..30 {
        if let Some(session) = Opened::new(owner.hwnd()) {
            return Ok(session);
        }
        wait(Duration::from_millis(5));
    }
    Err(BUSY.into())
}

fn read_text(session: &Opened) -> Result<String> {
    session
        .unicode(isize::MAX as usize, true)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| UNKNOWN.into())
}

fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

fn privacy_formats(mut register: impl FnMut(*const u16) -> u32) -> Result<Vec<u16>> {
    let exclude = register(w!("ExcludeClipboardContentFromMonitorProcessing"));
    if exclude != 0 {
        return Ok(vec![exclude as u16]);
    }
    let history = register(w!("CanIncludeInClipboardHistory"));
    let cloud = register(w!("CanUploadToCloudClipboard"));
    require(
        history != 0 && cloud != 0,
        "无法保护剪贴板历史和云同步，已停止包裹。",
    )?;
    Ok(vec![history as u16, cloud as u16])
}
fn markers() -> Result<Vec<Data>> {
    privacy_formats(|name| unsafe { RegisterClipboardFormatW(name) })?
        .into_iter()
        .map(|id| Data::bytes(id, &[0; 4]).ok_or_else(|| BUSY.into()))
        .collect()
}
#[test]
fn clipboard_privacy_needs_both_fallbacks() {
    for (ids, ok) in [
        ([1, 0, 0], true),
        ([0, 2, 3], true),
        ([0, 2, 0], false),
        ([0, 0, 3], false),
    ] {
        let mut ids = ids.into_iter();
        assert_eq!(privacy_formats(|_| ids.next().unwrap()).is_ok(), ok);
    }
}

pub(super) struct Clipboard {
    owner: Owner,
    saved: Vec<Data>,
    restore_markers: Vec<Data>,
    expected: u32,
    touched: bool,
}
impl Clipboard {
    pub(super) fn save() -> Result<Self> {
        let owner = Owner::new().ok_or(BUSY)?;
        let session = open(&owner)?;
        let saved = session.snapshot().ok_or(UNSUPPORTED)?;
        // Allocate before touching the clipboard. An originally empty clipboard
        // must be restored empty, and existing private formats remain intact.
        let mut restore_markers = if saved.is_empty() { vec![] } else { markers()? };
        restore_markers.retain(|marker| !saved.iter().any(|d| d.format() == marker.format()));
        Ok(Self {
            restore_markers,
            owner,
            saved,
            expected: sequence(),
            touched: false,
        })
    }

    pub(super) fn check(&self) -> Result<()> {
        require(self.expected == sequence(), RACE)
    }

    pub(super) fn copy(
        &mut self,
        target: HWND,
        verify: &Check<'_>,
        action: impl FnOnce() -> Result<()>,
    ) -> Result<String> {
        let source = pid(target);
        require(source != 0, UNKNOWN)?;
        verify()?;
        self.check()?;
        // Do not empty the user's clipboard to probe a selection. Only accept
        // a new clipboard owned by the target of this explicit copy operation.
        let request = action();
        let start = Instant::now();
        while (self.expected == sequence() || unsafe { GetOpenClipboardWindow() } != 0)
            && request.is_ok()
            && start.elapsed() < Duration::from_millis(350)
        {
            wait(Duration::from_millis(5));
        }
        if self.expected == sequence() {
            request?;
            return Err(UNKNOWN.into());
        }
        let session = open(&self.owner)?;
        require(pid(unsafe { GetClipboardOwner() }) == source, RACE)?;
        self.expected = sequence();
        self.touched = true;
        request?;
        let selected = read_text(&session);
        self.expected = sequence();
        selected
    }

    pub(super) fn set(&mut self, text: &str) -> Result<()> {
        require(!text.contains('\0'), UNKNOWN)?;
        let data = Data::text(text).ok_or(BUSY)?;
        // Do not promote temporary paste data into Windows clipboard history.
        let privacy = markers()?;
        let session = open(&self.owner)?;
        self.check()?;
        require(session.empty(), BUSY)?;
        self.touched = true;
        let status = require(
            privacy.into_iter().all(|marker| session.put(marker)) && session.put(data),
            RESTORE,
        );
        self.expected = sequence();
        drop(session);
        // Closing the clipboard can synthesize CF_TEXT/CF_LOCALE and advance
        // the sequence. Accept only changes under this transaction's owner.
        let seq = sequence();
        if unsafe { GetClipboardOwner() } == self.owner.hwnd() {
            self.expected = seq;
        }
        status
    }

    fn restore(&mut self) -> Result<()> {
        if !self.touched {
            return Ok(());
        }
        let session = open(&self.owner)?;
        self.check()?;
        require(session.empty(), RESTORE)?;
        self.touched = false;
        let mut result = Ok(());
        for item in self.restore_markers.drain(..).chain(self.saved.drain(..)) {
            if !session.put(item) {
                result = Err(RESTORE.into());
            }
        }
        result
    }

    pub(super) fn finish(mut self) -> Result<()> {
        self.restore()
    }

    #[cfg(test)]
    pub(super) fn read(&self) -> Result<String> {
        let session = open(&self.owner)?;
        read_text(&session)
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

#[cfg(test)]
pub(super) fn exercise_formats() {
    use windows_sys::Win32::System::Ole::{CF_DIB, CF_HDROP};
    super::tests::assert_private();
    let owner = Owner::new().unwrap();
    let mut samples = Vec::new();
    for name in [
        "Biff12",
        "XML Spreadsheet",
        "WeChat_Image_V1",
        "Chromium Web Custom MIME Data FormatMap",
        "HTML Format",
        "Rich Text Format",
        "text/x-moz-url",
    ] {
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        let id = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
        let bytes = match name {
            "HTML Format" => "Version:0.9\r\n<html><body>文字</body></html>\0"
                .as_bytes()
                .to_vec(),
            "Rich Text Format" => br"{\rtf1\ansi Test}".iter().copied().chain([0]).collect(),
            _ => vec![0, 1, 2, 254, 255, 0, 36, 128, 0, 0, 2, 3, 4, 5, 6, 7],
        };
        samples.push((id as u16, bytes));
    }
    let mut files = vec![0; 20];
    files[0] = 20;
    files[16] = 1;
    files.extend(
        "X:\\Synthetic\\fixture.txt\0\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes),
    );
    samples.push((CF_HDROP, files));
    let mut dib = vec![0; 56];
    for (index, byte) in [
        (0, 40),
        (4, 2),
        (8, 2),
        (12, 1),
        (14, 32),
        (20, 16),
        (40, 105),
        (43, 235),
    ] {
        dib[index] = byte;
    }
    samples.push((CF_DIB, dib));
    {
        let session = open(&owner).unwrap();
        assert!(session.empty());
        for (id, bytes) in &samples {
            assert!(session.put(Data::bytes(*id, bytes).unwrap()));
        }
    }
    let mut saved = Clipboard::save().unwrap();
    saved.set("“临时”").unwrap();
    assert_eq!(saved.read().unwrap(), "“临时”");
    saved.finish().unwrap();
    let session = open(&owner).unwrap();
    let exclude =
        unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    assert!(session.bytes(exclude as u16, 64).is_some());
    for (id, expected) in samples {
        let bytes = session.bytes(id, 1024 * 1024).unwrap();
        assert!(bytes.starts_with(&expected), "clipboard format {id}");
    }
    println!("PASS registered binary, HTML, RTF, file drop and DIB formats");
}
