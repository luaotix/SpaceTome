//! Windows primitives shared across processes. No application or runtime dependencies.
pub mod activation;
pub mod change;
pub mod clipboard;
pub mod com;
pub mod folder;
pub mod form;
pub mod gdi;
pub mod gdiplus;
pub mod hint;
pub mod hooks;
pub mod navigation;
pub mod picker;
pub mod pinyin;
pub mod pipe;
pub mod process;
pub mod window;

use std::{fs, io, os::windows::fs::MetadataExt, path::Path};

pub fn check_file(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    checked_file_id(&file).map(|_| ())
}

/// Check a regular file with a single link. Use the caller's handle for
/// both identification and any subsequent operation on this exact object.
pub fn checked_file_id(file: &fs::File) -> io::Result<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    unsafe {
        let mut info = std::mem::zeroed();
        if GetFileInformationByHandle(file.as_raw_handle() as isize, &mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.nNumberOfLinks != 1
            || info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)
                != 0
        {
            return Err(io::Error::other("隔离目录不能包含文件链接或联接"));
        }
        Ok((
            info.dwVolumeSerialNumber,
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        ))
    }
}

/// The caller holds an exclusive handle with DELETE access. Mark that
/// file for deletion without resolving the original path a second time.
pub fn delete_on_close(file: &fs::File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    checked_file_id(file)?;
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle() as isize,
            FileDispositionInfo,
            std::ptr::from_ref(&disposition).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn checked_dir(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_attributes() & 0x400 != 0 || !meta.is_dir() {
        return Err(io::Error::other("拒绝使用联接或非目录路径"));
    }
    Ok(())
}
pub fn random_id() -> std::io::Result<String> {
    use windows_sys::Win32::Security::Cryptography::{
        BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    };
    let mut id = [0u8; 16];
    if unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            id.as_mut_ptr(),
            id.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err(std::io::Error::other("生成会话编号失败"));
    }
    Ok(format!("{:032x}", u128::from_be_bytes(id)))
}

pub fn local_time() -> (u32, usize, u64) {
    let (date, hour, _) = local_calendar();
    let tick = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
    (date, hour, tick)
}

/// Calendar date, hour and seconds since local midnight.
pub fn local_calendar() -> (u32, usize, u32) {
    unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        (
            t.wYear as u32 * 10000 + t.wMonth as u32 * 100 + t.wDay as u32,
            t.wHour as usize,
            t.wHour as u32 * 3600 + t.wMinute as u32 * 60 + t.wSecond as u32,
        )
    }
}

/// The private integration harness stages real binaries in a non-interactive
/// window station. Its desktop never shares input or clipboard with WinSta0.
pub fn noninteractive_station() -> bool {
    static MODE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| unsafe {
        use windows_sys::Win32::System::StationsAndDesktops::*;
        let station = GetProcessWindowStation();
        let mut flags: USEROBJECTFLAGS = std::mem::zeroed();
        let mut name = [0u16; 256];
        let mut len = 0;
        if station == 0
            || GetUserObjectInformationW(
                station,
                UOI_FLAGS,
                (&mut flags as *mut USEROBJECTFLAGS).cast(),
                std::mem::size_of_val(&flags) as u32,
                &mut len,
            ) == 0
            || flags.dwFlags & 1 != 0
            || GetUserObjectInformationW(station, UOI_NAME, name.as_mut_ptr().cast(), 512, &mut len)
                == 0
        {
            return false;
        }
        let n = String::from_utf16_lossy(&name[..name.iter().position(|&v| v == 0).unwrap_or(256)]);
        !n.is_empty() && !n.eq_ignore_ascii_case("WinSta0")
    })
}

/// Treat unavailable or disconnected sessions as unobserved.
pub fn session_unlocked() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::*;
    unsafe {
        let mut data = std::ptr::null_mut();
        let mut bytes = 0;
        if WTSQuerySessionInformationW(
            0,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut data,
            &mut bytes,
        ) == 0
            || data.is_null()
        {
            return false;
        }
        let active = if bytes as usize >= std::mem::size_of::<WTSINFOEXW>() {
            let info = &*data.cast::<WTSINFOEXW>();
            let level = &info.Data.WTSInfoExLevel1;
            info.Level == 1
                && level.SessionState == WTSActive
                && level.SessionFlags as u32 == WTS_SESSIONSTATE_UNLOCK
        } else {
            false
        };
        WTSFreeMemory(data.cast());
        active
    }
}

pub fn interactive() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::*;
    unsafe {
        let station = GetProcessWindowStation();
        let mut info: USEROBJECTFLAGS = std::mem::zeroed();
        let mut size = 0;
        station != 0
            && GetUserObjectInformationW(
                station,
                UOI_FLAGS,
                (&mut info as *mut USEROBJECTFLAGS).cast(),
                std::mem::size_of_val(&info) as u32,
                &mut size,
            ) != 0
            && info.dwFlags & 1 != 0
    }
}

#[cfg(test)]
#[path = "../../tests/output.rs"]
mod test_output;
