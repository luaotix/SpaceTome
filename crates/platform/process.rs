//! Process references and named instance locks. Capture GetLastError before
//! wrapping or dropping any handle. Null never enters OwnedHandle.
use std::{
    ffi::OsString,
    io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr::null,
};
use windows_sys::Win32::{Foundation::*, System::Threading::*};

fn name(value: &str) -> io::Result<Vec<u16>> {
    if value.is_empty() || value.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(value.encode_utf16().chain([0]).collect())
}

/// An auto-reset event. A wake posted just before waiting stays pending.
/// Only the worker waits on it. Producers keep commands in the queue or state.
#[derive(Clone)]
pub struct Wake(std::sync::Arc<OwnedHandle>);
impl Wake {
    pub fn new() -> io::Result<Self> {
        let h = unsafe { CreateEventW(null(), 0, 0, null()) };
        if h == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(std::sync::Arc::new(unsafe {
            OwnedHandle::from_raw_handle(h as _)
        })))
    }
    pub fn raw(&self) -> HANDLE {
        self.0.as_raw_handle() as HANDLE
    }
    pub fn signal(&self) {
        unsafe {
            SetEvent(self.raw());
        }
    }
    pub fn wait(&self, ms: u32) -> io::Result<bool> {
        match unsafe { WaitForSingleObject(self.raw(), ms) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
    /// Share just the wakeup with a local child. No command or data travels
    /// through this object. The parent never adopts a pre-existing event.
    pub fn shared() -> io::Result<(String, Self)> {
        let token = crate::random_id()?;
        let key = name(&format!(r"Local\SpaceTome.Wake.{token}"))?;
        unsafe {
            let h = CreateEventW(null(), 0, 0, key.as_ptr());
            if h == 0 {
                return Err(io::Error::last_os_error());
            }
            let existing = GetLastError() == ERROR_ALREADY_EXISTS;
            let handle = OwnedHandle::from_raw_handle(h as _);
            if existing {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            Ok((token, Self(std::sync::Arc::new(handle))))
        }
    }
    pub fn open(token: &str) -> io::Result<Self> {
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let key = name(&format!(r"Local\SpaceTome.Wake.{token}"))?;
        let access = windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE | EVENT_MODIFY_STATE;
        let h = unsafe { OpenEventW(access, 0, key.as_ptr()) };
        if h == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(std::sync::Arc::new(unsafe {
            OwnedHandle::from_raw_handle(h as _)
        })))
    }
}

/// The reference keeps the name alive. This mutex is never acquired for waiting.
pub fn instance_lock(value: &str) -> io::Result<(OwnedHandle, bool)> {
    let name = name(value)?;
    unsafe {
        let raw = CreateMutexW(null(), 0, name.as_ptr());
        if raw == 0 {
            return Err(io::Error::last_os_error());
        }
        let existing = GetLastError() == ERROR_ALREADY_EXISTS;
        Ok((OwnedHandle::from_raw_handle(raw as _), existing))
    }
}

pub fn mutex_present(value: &str) -> bool {
    let Ok(name) = name(value) else { return false };
    unsafe {
        let raw = OpenMutexW(
            windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE,
            0,
            name.as_ptr(),
        );
        if raw == 0 {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        drop(OwnedHandle::from_raw_handle(raw as _));
        true
    }
}

pub struct Process(OwnedHandle);
impl Process {
    fn open(pid: u32, access: u32) -> Option<Self> {
        unsafe {
            let raw = OpenProcess(access, 0, pid);
            (raw != 0).then(|| Self(OwnedHandle::from_raw_handle(raw as _)))
        }
    }
    /// Borrowed until this Process is dropped. Used in multi-object waits.
    pub fn raw(&self) -> HANDLE {
        self.0.as_raw_handle() as HANDLE
    }
    pub fn watch(pid: u32) -> Option<Self> {
        Self::open(pid, PROCESS_SYNCHRONIZE)
    }
    pub fn running_at(pid: u32, lowercase_path: &str) -> Option<Self> {
        let process = Self::open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE)?;
        (process.path()?.to_string_lossy().to_lowercase() == lowercase_path && process.running())
            .then_some(process)
    }
    pub fn running(&self) -> bool {
        unsafe { WaitForSingleObject(self.raw(), 0) == WAIT_TIMEOUT }
    }
    pub fn wait(&self, timeout_ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.raw(), timeout_ms) == WAIT_OBJECT_0 }
    }
    pub fn exit_code(&self) -> Option<u32> {
        let mut code = 0;
        (unsafe { GetExitCodeProcess(self.raw(), &mut code) } != 0).then_some(code)
    }
    fn path(&self) -> Option<PathBuf> {
        let query = |buf: &mut [u16]| {
            let mut len = buf.len() as u32;
            (unsafe { QueryFullProcessImageNameW(self.raw(), 0, buf.as_mut_ptr(), &mut len) } != 0)
                .then(|| PathBuf::from(OsString::from_wide(&buf[..len as usize])))
        };
        query(&mut [0; 1024]).or_else(|| query(&mut vec![0; 32768]))
    }
}

/// Query both fields through one handle. The creation time distinguishes a
/// new process after Windows reuses an ID.
pub fn image_instance(pid: u32) -> Option<(PathBuf, u64)> {
    let p = Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let [mut birth, mut end, mut kernel, mut user]: [FILETIME; 4] = unsafe { std::mem::zeroed() };
    if unsafe { GetProcessTimes(p.raw(), &mut birth, &mut end, &mut kernel, &mut user) } == 0 {
        return None;
    }
    Some((
        p.path()?,
        (u64::from(birth.dwHighDateTime) << 32) | u64::from(birth.dwLowDateTime),
    ))
}

/// A short, bounded chain of candidates. Callers must verify lifetimes and
/// actual ownership independently. Do not use parent IDs alone as identities.
pub fn ancestors(pid: u32, depth: usize) -> Vec<u32> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut parents = std::collections::HashMap::new();
    unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let _snapshot = OwnedHandle::from_raw_handle(raw as _);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of_val(&e) as u32;
        let mut ok = Process32FirstW(raw, &mut e);
        while ok != 0 {
            parents.insert(e.th32ProcessID, e.th32ParentProcessID);
            ok = Process32NextW(raw, &mut e);
        }
    }
    let mut chain = Vec::new();
    let mut child = pid;
    while chain.len() < depth {
        let Some(&parent) = parents.get(&child) else {
            break;
        };
        if parent == 0 || parent == pid || chain.contains(&parent) {
            break;
        }
        chain.push(parent);
        child = parent;
    }
    chain
}

pub fn image(pid: u32) -> Option<PathBuf> {
    Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?.path()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesced_wake_survives_a_late_waiter_and_closes_cleanly() {
        let (key, source) = Wake::shared().unwrap();
        source.signal();
        source.signal();
        let peer = Wake::open(&key).unwrap();
        assert!(peer.wait(0).unwrap());
        assert!(!peer.wait(0).unwrap());
        peer.signal();
        assert!(source.wait(0).unwrap());
        drop((source, peer));
        assert!(Wake::open(&key).is_err());
        assert!(Wake::open("bad").is_err());
    }
    #[test]
    fn duplicate_lock_does_not_release_first_owner() {
        let name = format!(r"Local\SpaceTome.Test.{}", crate::random_id().unwrap());
        let (first, existing) = instance_lock(&name).unwrap();
        assert!(!existing);
        assert!(instance_lock(&name).unwrap().1);
        assert!(mutex_present(&name));
        drop(first);
        assert!(!mutex_present(&name));
        assert!(instance_lock("bad\0name").is_err());
    }

    #[test]
    fn verify_path_on_the_handle_we_wait_on() {
        let pid = std::process::id();
        let path = image(pid).unwrap().to_string_lossy().to_lowercase();
        assert!(Process::running_at(pid, "wrong.exe").is_none());
        let process = Process::running_at(pid, &path).unwrap();
        assert!(!process.wait(0));
        assert!(Process::watch(pid).unwrap().running());
    }
}
