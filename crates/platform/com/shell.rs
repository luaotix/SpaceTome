//! Apartment-local shell queries for the launcher. No link resolution
//! dialogs, shortcut execution, or Explorer automation on the input thread.
use super::*;
use windows_sys::Win32::{
    Foundation::SIZE,
    System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER},
    UI::Shell::{
        BHID_EnumItems, FOLDERID_AppsFolder, SHCreateItemFromParsingName, SHGetKnownFolderItem,
        ShellLink, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    },
};

#[repr(C)]
struct Item {
    unknown: Unknown,
    bind: unsafe extern "system" fn(Raw, Raw, *const GUID, *const GUID, Out) -> i32,
    parent: usize,
    name: unsafe extern "system" fn(Raw, i32, *mut *mut u16) -> i32,
}
#[repr(C)]
struct Items {
    unknown: Unknown,
    next: unsafe extern "system" fn(Raw, u32, Out, *mut u32) -> i32,
}
fn label(item: &Com<Item>, which: i32) -> Option<String> {
    unsafe {
        let mut value = null_mut();
        if (item.table().name)(item.raw(), which, &mut value) < 0 || value.is_null() {
            return None;
        }
        let mut len = 0;
        while len < 32768 && *value.add(len) != 0 {
            len += 1;
        }
        let result = String::from_utf16(std::slice::from_raw_parts(value, len)).ok();
        CoTaskMemFree(value.cast());
        result.filter(|s| !s.is_empty() && len < 32768)
    }
}

/// Only packaged AppsFolder items have a stable application user model ID.
/// Desktop .lnk entries are enumerated directly to keep their arguments.
pub fn applications(_sta: &Apartment) -> Result<Vec<(String, String)>> {
    const SHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
    const ENUM_ITEMS: GUID = GUID::from_u128(0x70629033_e363_4a28_a567_0db78006e6d7);
    let mut apps = vec![];
    unsafe {
        let folder = Com::<Item>::take(|out| {
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, 0, 0, &SHELL_ITEM, out)
        })?;
        let list = Com::<Items>::take(|out| {
            (folder.table().bind)(folder.raw(), null_mut(), &BHID_EnumItems, &ENUM_ITEMS, out)
        })?;
        while let Some(item) =
            Com::<Item>::optional(|out| (list.table().next)(list.raw(), 1, out, null_mut()))?
        {
            let Some(id) = label(&item, SIGDN_PARENTRELATIVEPARSING) else {
                continue;
            };
            if id.contains('!') && !id.contains(['\\', '/', ':']) {
                if let Some(name) = label(&item, SIGDN_NORMALDISPLAY) {
                    apps.push((name, id));
                }
            }
        }
    }
    Ok(apps)
}

#[repr(C)]
struct Link {
    unknown: Unknown,
    path: unsafe extern "system" fn(Raw, *mut u16, i32, Raw, u32) -> i32,
    // Get/SetIDList, Get/SetDescription, Get/SetWorkingDirectory
    skip: [usize; 6],
    arguments: unsafe extern "system" fn(Raw, *mut u16, i32) -> i32,
}
#[repr(C)]
struct Persist {
    unknown: Unknown,
    class: usize,
    dirty: usize,
    load: unsafe extern "system" fn(Raw, *const u16, u32) -> i32,
}
pub fn shortcut(_sta: &Apartment, path: &str) -> Result<(String, String)> {
    const LINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
    const PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut text = vec![0u16; 32768];
    let read = |b: &[u16]| {
        String::from_utf16_lossy(&b[..b.iter().position(|x| *x == 0).unwrap_or(b.len())])
    };
    unsafe {
        let link = Com::<Link>::take(|out| {
            CoCreateInstance(&ShellLink, null_mut(), CLSCTX_INPROC_SERVER, &LINK, out)
        })?;
        let file: Com<Persist> = link.query(&PERSIST_FILE)?;
        require((file.table().load)(file.raw(), path.as_ptr(), 0) >= 0)?;
        require(
            (link.table().path)(
                link.raw(),
                text.as_mut_ptr(),
                text.len() as i32,
                null_mut(),
                0,
            ) >= 0,
        )?;
        let target = read(&text);
        text.fill(0);
        require((link.table().arguments)(link.raw(), text.as_mut_ptr(), text.len() as i32) >= 0)?;
        Ok((target, read(&text)))
    }
}

#[repr(C)]
struct ImageFactory {
    unknown: Unknown,
    image: unsafe extern "system" fn(Raw, SIZE, u32, *mut isize) -> i32,
}

/// Retrieve only icons, never document thumbnails. The caller owns the bitmap.
pub fn icon(_sta: &Apartment, path: &str, pixels: i32) -> Result<crate::gdi::Object> {
    const FACTORY: GUID = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    unsafe {
        let factory = Com::<ImageFactory>::take(|out| {
            SHCreateItemFromParsingName(path.as_ptr(), null_mut(), &FACTORY, out)
        })?;
        let mut bitmap = 0;
        // SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK: accept the original larger frame.
        require(
            (factory.table().image)(
                factory.raw(),
                SIZE {
                    cx: pixels,
                    cy: pixels,
                },
                4 | 1,
                &mut bitmap,
            ) >= 0
                && bitmap != 0,
        )?;
        Ok(crate::gdi::Object::from_raw(bitmap))
    }
}

// Same opaque PIDL convention as folder::browse_dir. windows-sys 0.52
// gates the generated declarations on the unavailable Shell_Common feature.
#[link(name = "shell32")]
extern "system" {
    fn ILCreateFromPathW(path: *const u16) -> *mut c_void;
    fn SHOpenFolderAndSelectItems(
        folder: *const c_void,
        count: u32,
        items: *const *const c_void,
        flags: u32,
    ) -> i32;
    fn ILFree(pidl: *const c_void);
}
pub fn locate(_sta: &Apartment, path: &str) -> bool {
    if path.contains('\0') || !std::path::Path::new(path).is_absolute() {
        return false;
    }
    let wide: Vec<_> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let pidl = ILCreateFromPathW(wide.as_ptr());
        if pidl.is_null() {
            return false;
        }
        let ok = SHOpenFolderAndSelectItems(pidl, 0, null(), 0) >= 0;
        ILFree(pidl);
        ok
    }
}
