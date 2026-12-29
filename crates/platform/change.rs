//! A directory change stays signalled until rearmed or closed.
//! Register before reading the snapshot that the handle protects.
use std::{io, os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT},
    Storage::FileSystem::*,
    System::Threading::WaitForSingleObject,
};

pub struct Change(HANDLE);
impl Drop for Change {
    fn drop(&mut self) {
        unsafe {
            FindCloseChangeNotification(self.0);
        }
    }
}

impl Change {
    pub fn open(path: &Path, writes: bool) -> io::Result<Self> {
        let mut flags = FILE_NOTIFY_CHANGE_FILE_NAME;
        if writes {
            flags |= FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
        }
        let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        if path[..path.len() - 1].contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let h = unsafe { FindFirstChangeNotificationW(path.as_ptr(), 0, flags) };
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(h))
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }

    /// No callback or polling timer. Failed waits also force a fresh snapshot.
    pub fn unchanged(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT }
    }

    pub fn rearm(&mut self) -> io::Result<()> {
        if unsafe { FindNextChangeNotification(self.0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// Forward directory changes to one GUI thread, including nested dialog loops.
/// No paths, pointers or data are accepted from posted messages.
pub struct Notify {
    cancel: crate::process::Wake,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Notify {
    pub fn start(dir: &Path, window: isize, message: u32) -> io::Result<Self> {
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0, System::Threading::WaitForMultipleObjects,
            UI::WindowsAndMessaging::PostMessageW,
        };
        let cancel = crate::process::Wake::new()?;
        let stop = cancel.clone();
        let dir = dir.to_owned();
        let worker = std::thread::Builder::new()
            .name("appearance-change".into())
            .spawn(move || {
                let notify = || unsafe { PostMessageW(window, message, 0, 0) != 0 };
                loop {
                    if stop.wait(0).unwrap_or(true) {
                        break;
                    }
                    let Ok(mut watch) =
                        crate::checked_dir(&dir).and_then(|_| Change::open(&dir, true))
                    else {
                        if stop.wait(1500).unwrap_or(true) {
                            break;
                        }
                        continue;
                    };
                    // Refresh after arming to cover changes between the initial read and subscription.
                    if !notify() {
                        break;
                    }
                    let handles = [stop.raw(), watch.raw()];
                    loop {
                        let event =
                            unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX) };
                        if event == WAIT_OBJECT_0 {
                            return;
                        }
                        if event != WAIT_OBJECT_0 + 1 || watch.rearm().is_err() {
                            break;
                        }
                        if !notify() {
                            return;
                        }
                    }
                    if stop.wait(250).unwrap_or(true) {
                        break;
                    }
                }
            })?;
        Ok(Self {
            cancel,
            worker: Some(worker),
        })
    }
}
impl Drop for Notify {
    fn drop(&mut self) {
        self.cancel.signal();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
