use std::{ffi::c_void, ptr::null};
use windows_sys::Win32::{
    Foundation::*,
    System::Com::CoTaskMemFree,
    UI::{
        Shell::{BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_NONEWFOLDERBUTTON, BIF_RETURNONLYFSDIRS},
        WindowsAndMessaging::*,
    },
};
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
// windows-sys 0.52 gates these declarations on an unavailable Shell_Common
// feature. The PIDL is opaque and released by the same COM allocator.
#[repr(C)]
struct BrowseInfo {
    owner: HWND,
    root: *const c_void,
    display: *mut u16,
    title: *const u16,
    flags: u32,
    callback: usize,
    data: LPARAM,
    image: i32,
}

#[link(name = "shell32")]
extern "system" {
    fn SHBrowseForFolderW(info: *const BrowseInfo) -> *mut c_void;
    fn SHGetPathFromIDListEx(item: *const c_void, text: *mut u16, size: u32, flags: u32) -> BOOL;
}

pub unsafe fn browse_dir(window: HWND, edit: i32, title: &str) -> bool {
    if let Some(path) = choose_dir(window, title) {
        return SetWindowTextW(GetDlgItem(window, edit), wide(&path).as_ptr()) != 0;
    }
    false
}
pub unsafe fn choose_dir(window: HWND, title: &str) -> Option<String> {
    let hint = wide(title);
    let mut display = [0u16; 260];
    let item = SHBrowseForFolderW(&BrowseInfo {
        owner: window,
        root: null(),
        display: display.as_mut_ptr(),
        title: hint.as_ptr(),
        flags: BIF_EDITBOX | BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON | BIF_RETURNONLYFSDIRS,
        callback: 0,
        data: 0,
        image: 0,
    });
    if !item.is_null() {
        let mut path = vec![0u16; 32768];
        let ok = SHGetPathFromIDListEx(item, path.as_mut_ptr(), path.len() as u32, 0);
        CoTaskMemFree(item);
        if ok != 0 {
            let n = path.iter().position(|c| *c == 0)?;
            return String::from_utf16(&path[..n]).ok();
        }
    }
    None
}
