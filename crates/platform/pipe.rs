//! Restrict local pipes to the current user and verify the server process.
use std::{
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    path::Path,
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    System::{
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
        Threading::*,
    },
};

struct Local(*mut std::ffi::c_void);
impl Drop for Local {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn sid(process: HANDLE) -> io::Result<String> {
    unsafe {
        let mut token = 0;
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::other("无法验证进程身份"));
        }
        let token = OwnedHandle::from_raw_handle(token as _);
        let mut buf = [0usize; 128];
        let mut used = 0;
        let ok = GetTokenInformation(
            token.as_raw_handle() as _,
            TokenUser,
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf) as u32,
            &mut used,
        );
        if ok == 0 {
            return Err(io::Error::other("无法验证用户"));
        }
        let mut name = std::ptr::null_mut();
        if ConvertSidToStringSidW((*(buf.as_ptr().cast::<TOKEN_USER>())).User.Sid, &mut name) == 0 {
            return Err(io::Error::other("无法获取用户标识"));
        }
        let _name = Local(name.cast());
        let mut n = 0;
        while *name.add(n) != 0 {
            n += 1;
        }
        let result = String::from_utf16_lossy(std::slice::from_raw_parts(name, n));
        Ok(result)
    }
}

/// The descriptor remains valid only during create. The closure receives a
/// raw pointer for APIs that do not accept a borrowed SECURITY_ATTRIBUTES.
pub fn with_user_security<T>(
    create: impl FnOnce(*mut std::ffi::c_void) -> io::Result<T>,
) -> io::Result<T> {
    unsafe {
        let user = sid(GetCurrentProcess())?;
        let sddl: Vec<_> = format!("D:P(A;;GA;;;{user})")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut sd = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut sd,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::other("无法限制管道访问"));
        }
        let _descriptor = Local(sd);
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };

        create((&mut sa as *mut SECURITY_ATTRIBUTES).cast())
    }
}

pub fn verify_server(server: BorrowedHandle<'_>, exe: &Path) -> io::Result<()> {
    verified_server_pid(server, exe).map(|_| ())
}
pub fn verified_server_pid(server: BorrowedHandle<'_>, exe: &Path) -> io::Result<u32> {
    unsafe {
        let mut pid = 0;
        if GetNamedPipeServerProcessId(server.as_raw_handle() as isize, &mut pid) == 0 {
            return Err(io::Error::other("无法识别服务"));
        }
        verify_peer(pid, exe)?;
        Ok(pid)
    }
}
pub fn verify_client(client: BorrowedHandle<'_>, exe: &Path) -> io::Result<()> {
    unsafe {
        let mut pid = 0;
        if GetNamedPipeClientProcessId(client.as_raw_handle() as isize, &mut pid) == 0 {
            return Err(io::Error::other("无法识别客户端"));
        }
        verify_peer(pid, exe)
    }
}
/// A loopback address alone does not identify a Windows user. Keep a handle
/// to the identified process while comparing the account and logon session.
pub fn verify_local_process(pid: u32) -> io::Result<OwnedHandle> {
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p == 0 {
            return Err(io::Error::last_os_error());
        }
        let p = OwnedHandle::from_raw_handle(p as _);
        let (mut us, mut them) = (0, 0);
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut us) == 0
            || ProcessIdToSessionId(pid, &mut them) == 0
            || us != them
            || sid(p.as_raw_handle() as _)? != sid(GetCurrentProcess())?
        {
            return Err(io::Error::other("客户端身份不符"));
        }
        Ok(p)
    }
}
fn verify_peer(pid: u32, exe: &Path) -> io::Result<()> {
    unsafe {
        let p = verify_local_process(pid)?;
        let mut file = vec![0u16; 32768];
        let mut len = file.len() as u32;
        let ok = QueryFullProcessImageNameW(p.as_raw_handle() as _, 0, file.as_mut_ptr(), &mut len);
        if ok == 0
            || !String::from_utf16_lossy(&file[..len as usize])
                .eq_ignore_ascii_case(&exe.to_string_lossy())
        {
            return Err(io::Error::other("服务位置不符"));
        }
    }
    Ok(())
}
