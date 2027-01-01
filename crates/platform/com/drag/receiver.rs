//! Exercise the real OLE consumer without moving a cursor or using a clipboard.
use super::*;
use crate::com::richedit::{raw_text, RichEditLibrary};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SendMessageW, ES_MULTILINE, WM_USER, WS_POPUP,
};

// IRichEditOle (richole.h), GetClientSite through GetClipboardData precede ImportDataObject.
#[repr(C)]
struct RichEditOle {
    unknown: Unknown,
    before_import: [usize; 15],
    import: unsafe extern "system" fn(Raw, Raw, u16, isize) -> i32,
}
struct Edit(HWND);
impl Drop for Edit {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

/// Ask a hidden native receiver to consume the same data object as SHDoDragDrop.
pub fn private_rich_edit(parts: &[(u16, Vec<u8>)], format: u16) -> Result<String> {
    require(crate::noninteractive_station())?;
    let apartment = Apartment::ole()?;
    let data = build(&apartment, parts)?;
    unsafe {
        let _library = RichEditLibrary::load().ok_or(Unavailable)?;
        let hwnd = CreateWindowExW(
            0,
            windows_sys::w!("RICHEDIT50W"),
            null(),
            WS_POPUP | ES_MULTILINE as u32,
            0,
            0,
            320,
            160,
            0,
            0,
            0,
            null(),
        );
        require(hwnd != 0)?;
        let control = Edit(hwnd);
        const EM_GETOLEINTERFACE: u32 = WM_USER + 60;
        let receiver = Com::<RichEditOle>::take(|out| {
            if SendMessageW(control.0, EM_GETOLEINTERFACE, 0, out as isize) != 0 {
                0
            } else {
                -1
            }
        })?;
        require((receiver.table().import)(receiver.raw(), data.raw(), format, 0) >= 0)?;
        Ok(String::from_utf16_lossy(&raw_text(control.0)))
    }
}

/// Have the Shell interpret the HDROP supplied to an external file target.
/// This fixture expects one path. Release the source-owned medium even on error.
pub fn private_shell_path(parts: &[(u16, Vec<u8>)]) -> Result<std::path::PathBuf> {
    use windows_sys::Win32::{System::Ole::ReleaseStgMedium, UI::Shell::DragQueryFileW};

    require(crate::noninteractive_station())?;
    let apartment = Apartment::ole()?;
    let data = build(&apartment, parts)?;
    unsafe {
        let mut medium = std::mem::zeroed();
        require((data.table().get)(data.raw(), &format(15), &mut medium) == 0)?;
        let path = (|| {
            require(medium.tymed == TYMED_HGLOBAL as u32)?;
            let files = medium.u.hGlobal as isize;
            require(files != 0 && DragQueryFileW(files, u32::MAX, null_mut(), 0) == 1)?;
            let n = DragQueryFileW(files, 0, null_mut(), 0);
            require((1..32768).contains(&n))?;
            let mut buf = vec![0; n as usize + 1];
            require(DragQueryFileW(files, 0, buf.as_mut_ptr(), n + 1) == n)?;
            Ok(String::from_utf16(&buf[..n as usize])
                .map_err(|_| Unavailable)?
                .into())
        })();
        ReleaseStgMedium(&mut medium);
        path
    }
}
