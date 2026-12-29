//! Turn a process exit or a directory change into an async wake. A wait owns
//! its source (or borrows it for the registration's entire lifetime). The
//! Windows callback never reads files or runs application code.
use space_platform::{change::Change, process::Process};
use std::{ffi::c_void, io, path::Path, ptr::null, sync::Arc};
use tokio::sync::Notify;
use windows_sys::Win32::{Foundation::HANDLE, System::Threading::*};

unsafe extern "system" fn signal(
    _: PTP_CALLBACK_INSTANCE,
    context: *mut c_void,
    _: PTP_WAIT,
    _: u32,
) {
    // SAFETY: Arc::as_ptr borrows the shared allocation. Wait retains its
    // strong reference through callback cancellation and completion, even
    // when the registration moves between tasks. Callbacks never own it.
    (&*context.cast::<Notify>()).notify_one();
}

struct Wait<T> {
    source: T,
    ready: Arc<Notify>,
    registration: PTP_WAIT,
}

impl<T> Wait<T> {
    fn new(source: T, handle: impl FnOnce(&T) -> HANDLE) -> io::Result<Self> {
        let ready = Arc::new(Notify::new());
        let h = handle(&source);
        unsafe {
            let registration =
                CreateThreadpoolWait(Some(signal), Arc::as_ptr(&ready).cast_mut().cast(), null());
            if registration == 0 {
                return Err(io::Error::last_os_error());
            }
            SetThreadpoolWait(registration, h, null());
            Ok(Self {
                source,
                ready,
                registration,
            })
        }
    }
}
impl<T> Drop for Wait<T> {
    fn drop(&mut self) {
        unsafe {
            // Disarm first. Both source and ready outlive this drain.
            SetThreadpoolWait(self.registration, 0, null());
            WaitForThreadpoolWaitCallbacks(self.registration, 1);
            CloseThreadpoolWait(self.registration);
        }
    }
}

pub async fn exited(process: Option<&Process>) -> io::Result<()> {
    let Some(process) = process else {
        return std::future::pending().await;
    };
    let wait = Wait::new(process, |p| p.raw())?;
    wait.ready.notified().await;
    Ok(())
}

pub struct Directory(Wait<Change>);
impl Directory {
    pub fn open(path: &Path, writes: bool) -> io::Result<Self> {
        Wait::new(Change::open(path, writes)?, Change::raw).map(Self)
    }

    // The notification is latched, including saves before the first await.
    // Always re-arm before asking the caller to read the current state.
    pub async fn changed(&mut self) -> io::Result<()> {
        self.0.ready.notified().await;
        self.0.source.rearm()?;
        unsafe {
            SetThreadpoolWait(self.0.registration, self.0.source.raw(), null());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{timeout, Duration};

    #[tokio::test]
    async fn change_during_snapshot_rearms_and_cancel_releases_the_directory() {
        let dir = std::env::temp_dir().join(space_platform::random_id().unwrap());
        std::fs::create_dir(&dir).unwrap();
        let mut watch = Directory::open(&dir, false).unwrap();
        let file = dir.join("report");
        let context = Arc::downgrade(&watch.0.ready);
        for _ in 0..16 {
            // Match reading a report via spawn_blocking while the wait is armed.
            let path = file.clone();
            watch = tokio::task::spawn_blocking(move || {
                std::fs::write(path, []).unwrap();
                watch
            })
            .await
            .unwrap();
            timeout(Duration::from_secs(2), watch.changed())
                .await
                .unwrap()
                .unwrap();
            std::fs::remove_file(&file).unwrap();
            timeout(Duration::from_secs(2), watch.changed())
                .await
                .unwrap()
                .unwrap();
        }
        drop(watch);
        assert!(context.upgrade().is_none());
        for _ in 0..20 {
            let watch = Directory::open(&dir, true).unwrap();
            let context = Arc::downgrade(&watch.0.ready);
            std::fs::write(&file, []).unwrap();
            drop(watch);
            assert!(context.upgrade().is_none());
            std::fs::remove_file(&file).unwrap();
        }
        std::fs::remove_dir(&dir).unwrap();
    }
}
