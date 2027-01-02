//! Clipboard ownership. An open session and its locks stay on the calling
//! thread. SetClipboardData transfers ownership only on success.
use std::{marker::PhantomData, ptr::null};
use windows_sys::{
    w,
    Win32::{
        Foundation::{GetLastError, GlobalFree, SetLastError, HANDLE, HGLOBAL, HWND},
        Graphics::Gdi::{DeleteEnhMetaFile, DeleteObject},
        System::{DataExchange::*, Memory::*, Ole::*},
        UI::WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    Unavailable,
    TooLarge,
}

type ThreadBound = PhantomData<*mut ()>;

pub struct Owner(HWND, ThreadBound);
impl Owner {
    pub fn new() -> Option<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                0,
                0,
                null(),
            )
        };
        (hwnd != 0).then_some(Self(hwnd, PhantomData))
    }
    pub fn hwnd(&self) -> HWND {
        self.0
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[must_use]
pub struct Opened(ThreadBound);
impl Opened {
    // Adapted with modifications from QcClip, Apache-2.0 (vendor/qcclip).
    pub fn file_drop(
        &self,
        include: impl Fn(&std::path::Path) -> bool,
        limit: usize,
    ) -> Option<Vec<std::path::PathBuf>> {
        use std::path::PathBuf;
        // Adapted from QcClip Windows file_list_preview. Keep the HDROP borrowed
        // until the final DragQueryFileW. Handles ANSI and Unicode shell lists.
        use windows_sys::Win32::UI::Shell::DragQueryFileW;
        let drop = unsafe { GetClipboardData(15) };
        if drop == 0 {
            return None;
        }
        let size = unsafe { windows_sys::Win32::System::Memory::GlobalSize(drop as _) };
        if !(22..=2 * 1024 * 1024).contains(&size) {
            return Some(Vec::new());
        }
        let count = unsafe { DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0) };
        // Never turn a partial selection into an apparently complete file copy.
        if count as usize > limit || count > 2048 {
            return Some(Vec::new());
        }
        let mut paths = Vec::new();
        for i in 0..count {
            let n = unsafe { DragQueryFileW(drop, i, std::ptr::null_mut(), 0) };
            if !(1..32768).contains(&n) {
                return None;
            }
            let mut buffer = vec![0; n as usize + 1];
            let read = unsafe { DragQueryFileW(drop, i, buffer.as_mut_ptr(), n + 1) };
            if read != n {
                return None;
            }
            let val = String::from_utf16(&buffer[..n as usize]).ok()?;
            let p = PathBuf::from(val);
            if include(&p) {
                paths.push(p);
            }
            if paths.len() >= limit {
                break;
            }
        }
        Some(paths)
    }

    pub fn new(hwnd: HWND) -> Option<Self> {
        (unsafe { OpenClipboard(hwnd) } != 0).then_some(Self(PhantomData))
    }
    pub fn empty(&self) -> bool {
        unsafe { EmptyClipboard() != 0 }
    }

    pub fn snapshot(&self) -> Option<Vec<Data>> {
        self.snapshot_except(&[])
    }

    pub fn available_data(&self, format: u16) -> bool {
        unsafe { GetClipboardData(format.into()) != 0 }
    }

    pub fn snapshot_except(&self, skip: &[u16]) -> Option<Vec<Data>> {
        let mut saved = Vec::new();
        let mut format = 0;
        loop {
            unsafe {
                SetLastError(0);
                format = EnumClipboardFormats(format);
                if format == 0 {
                    return (GetLastError() == 0).then_some(saved);
                }
            }
            if !skip.contains(&u16::try_from(format).ok()?) {
                saved.push(Data::duplicate(format)?);
            }
        }
    }

    fn locked(&self, format: u16, limit: usize) -> Result<Lock<'_>, ReadError> {
        if !global_format(format) {
            return Err(ReadError::Unavailable);
        }
        unsafe {
            let handle = GetClipboardData(format.into()) as HGLOBAL;
            if handle.is_null() {
                return Err(ReadError::Unavailable);
            }
            let len = GlobalSize(handle);
            if len > limit || len > isize::MAX as usize {
                return Err(ReadError::TooLarge);
            }
            if len == 0 {
                return Err(ReadError::Unavailable);
            }
            let ptr = GlobalLock(handle).cast::<u8>();
            if ptr.is_null() {
                return Err(ReadError::Unavailable);
            }
            Ok(Lock {
                handle,
                ptr,
                len,
                _session: PhantomData,
            })
        }
    }
    pub fn bytes(&self, format: u16, limit: usize) -> Option<Vec<u8>> {
        self.bounded_bytes(format, limit).ok()
    }
    /// A size violation cannot be resolved by retrying delayed rendering.
    pub fn bounded_bytes(&self, format: u16, limit: usize) -> Result<Vec<u8>, ReadError> {
        let lock = self.locked(format, limit)?;
        Ok(unsafe { std::slice::from_raw_parts(lock.ptr, lock.len) }.to_vec())
    }
    pub fn unicode(&self, limit: usize, require_nul: bool) -> Option<String> {
        let lock = self.locked(CF_UNICODETEXT, limit).ok()?;
        let units = unsafe { std::slice::from_raw_parts(lock.ptr.cast::<u16>(), lock.len / 2) };
        let end = match units.iter().position(|&v| v == 0) {
            Some(end) => end,
            None if require_nul => return None,
            None => units.len(),
        };
        String::from_utf16(&units[..end]).ok()
    }
    pub fn put(&self, data: Data) -> bool {
        data.transfer(|format, handle| unsafe { SetClipboardData(format, handle) != 0 })
    }
}
struct Lock<'a> {
    handle: HGLOBAL,
    ptr: *const u8,
    len: usize,
    _session: PhantomData<&'a Opened>,
}
impl Drop for Lock<'_> {
    fn drop(&mut self) {
        unsafe {
            GlobalUnlock(self.handle);
        }
    }
}

fn global_format(format: u16) -> bool {
    // Exclude owner-managed formats, nested handles and GDI objects.
    !matches!(format, 0 | CF_BITMAP | CF_PALETTE | CF_ENHMETAFILE | CF_METAFILEPICT |
        CF_OWNERDISPLAY..=CF_DSPENHMETAFILE | CF_PRIVATEFIRST..=CF_GDIOBJLAST)
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

pub struct Data {
    _thread: ThreadBound,
    format: u16,
    handle: HANDLE,
}
impl Drop for Data {
    fn drop(&mut self) {
        if self.handle == 0 {
            return;
        }
        unsafe {
            match self.format {
                CF_BITMAP | CF_PALETTE => {
                    DeleteObject(self.handle);
                }
                CF_ENHMETAFILE => {
                    DeleteEnhMetaFile(self.handle);
                }
                _ => {
                    GlobalFree(self.handle as _);
                }
            }
        }
    }
}
impl Data {
    pub fn format(&self) -> u16 {
        self.format
    }
    pub(crate) fn transfer(mut self, publish: impl FnOnce(u32, HANDLE) -> bool) -> bool {
        if !publish(self.format.into(), self.handle) {
            return false;
        }
        self.handle = 0;
        true
    }

    fn duplicate(raw: u32) -> Option<Self> {
        let format = u16::try_from(raw).ok()?;
        if !global_format(format) && !matches!(format, CF_BITMAP | CF_PALETTE | CF_ENHMETAFILE) {
            return None;
        }
        unsafe {
            let source = GetClipboardData(raw);
            if source == 0 {
                return None;
            }
            let handle = OleDuplicateData(source, format, GMEM_MOVEABLE);
            (handle != 0).then_some(Self {
                format,
                handle,
                _thread: PhantomData,
            })
        }
    }

    pub fn text(text: &str) -> Option<Self> {
        if text.contains('\0') {
            return None;
        }
        let units: Vec<_> = text.encode_utf16().chain([0]).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), units.len() * 2) };
        Self::bytes(CF_UNICODETEXT, bytes)
    }

    pub fn bytes(format: u16, bytes: &[u8]) -> Option<Self> {
        if !global_format(format) || bytes.is_empty() {
            return None;
        }
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len());
            if handle.is_null() {
                return None;
            }
            let data = Self {
                format,
                handle: handle as HANDLE,
                _thread: PhantomData,
            };
            let ptr = GlobalLock(handle).cast::<u8>();
            if ptr.is_null() {
                return None;
            }
            ptr.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            GlobalUnlock(handle);
            Some(data)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_publish_frees_data_and_success_transfers_it() {
        // No clipboard calls. The recipient takes ownership only on success.
        for success in [false, true] {
            let data = Data::text("synthetic").unwrap();
            let raw = data.handle as HGLOBAL;
            assert_eq!(data.transfer(|_, _| success), success);
            unsafe {
                let size = GlobalSize(raw);
                if success {
                    assert!(size > 0);
                    assert!(GlobalFree(raw).is_null());
                } else {
                    assert_eq!(size, 0);
                }
            }
        }
    }

    #[test]
    fn global_bytes_never_use_gdi_or_nested_handle_formats() {
        for id in [
            0,
            CF_BITMAP,
            CF_PALETTE,
            CF_ENHMETAFILE,
            CF_METAFILEPICT,
            CF_OWNERDISPLAY,
            CF_PRIVATEFIRST,
        ] {
            assert!(Data::bytes(id, &[0; 4]).is_none());
        }
        assert!(Data::text("a\0b").is_none());
        assert!(Data::bytes(CF_DIB, &[]).is_none());
    }
}
