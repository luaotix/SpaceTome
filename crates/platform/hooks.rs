//! Handles stay on the thread that installed the callbacks. The application
//! decides when to replace a hook. An ambiguous failure retains ownership.
use std::{io, marker::PhantomData};
use windows_sys::Win32::{
    Foundation::{
        GetLastError, ERROR_HOOK_NOT_INSTALLED, ERROR_INVALID_HANDLE, ERROR_INVALID_HOOK_HANDLE,
    },
    UI::{
        Accessibility::{UnhookWinEvent, HWINEVENTHOOK},
        WindowsAndMessaging::{UnhookWindowsHookEx, HHOOK},
    },
};

pub struct Hook(HHOOK, PhantomData<*mut ()>);
impl Hook {
    /// # Safety
    /// Transfer the sole reference returned by SetWindowsHookExW on this
    /// thread, including zero on failure. Keep the callback code loaded.
    pub unsafe fn from_raw(raw: HHOOK) -> Self {
        Self(raw, PhantomData)
    }
    pub fn raw(&self) -> HHOOK {
        self.0
    }
    pub fn has_handle(&self) -> bool {
        self.0 != 0
    }

    /// Ok(true) removed a live hook, Ok(false) found one already gone.
    /// On Err, a replacement could stack callbacks, so retain the handle.
    pub fn remove(&mut self) -> io::Result<bool> {
        if self.0 == 0 {
            return Ok(false);
        }
        let removed = unsafe { UnhookWindowsHookEx(self.0) != 0 };
        if !removed {
            let code = unsafe { GetLastError() };
            if !matches!(
                code,
                ERROR_INVALID_HOOK_HANDLE | ERROR_HOOK_NOT_INSTALLED | ERROR_INVALID_HANDLE
            ) {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
        }
        self.0 = 0;
        Ok(removed)
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

pub struct EventHook(HWINEVENTHOOK, PhantomData<*mut ()>);
impl EventHook {
    /// # Safety
    /// Transfer the result of SetWinEventHook on its owning thread.
    pub unsafe fn from_raw(raw: HWINEVENTHOOK) -> Self {
        Self(raw, PhantomData)
    }
}
impl Drop for EventHook {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                UnhookWinEvent(self.0);
            }
        }
    }
}
