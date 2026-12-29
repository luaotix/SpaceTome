//! Copy-only OLE drags. Build a standalone shell data object on the UI
//! thread. The system clipboard (including an Explorer cut) stays untouched.
use super::*;
use crate::clipboard::Data;
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        Com::{DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL},
        Ole::DROPEFFECT_COPY,
    },
    UI::Shell::SHDoDragDrop,
};

// The pinned windows-sys feature set omits Shell_Common. Empty data
// objects take no ITEMIDLISTs, all PIDL arguments must be null here.
#[link(name = "shell32")]
extern "system" {
    fn SHCreateDataObject(
        folder: *const c_void,
        count: u32,
        items: *const *const c_void,
        inner: Raw,
        iid: *const GUID,
        out: Out,
    ) -> i32;
}
const IID_DATA_OBJECT: GUID = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);

#[repr(C)]
struct DataObject {
    unknown: Unknown,
    get: unsafe extern "system" fn(Raw, *const FORMATETC, *mut STGMEDIUM) -> i32,
    get_here: usize,
    query: unsafe extern "system" fn(Raw, *const FORMATETC) -> i32,
    canonical: usize,
    set: unsafe extern "system" fn(Raw, *const FORMATETC, *const STGMEDIUM, i32) -> i32,
}

fn format(id: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL as u32,
    }
}

fn build(_apartment: &Apartment, parts: &[(u16, Vec<u8>)]) -> Result<Com<DataObject>> {
    require(!parts.is_empty())?;
    unsafe {
        let obj = Com::<DataObject>::take(|out| {
            SHCreateDataObject(null(), 0, null(), null_mut(), &IID_DATA_OBJECT, out)
        })?;
        for (id, bytes) in parts {
            // These are flat HGLOBAL formats. No private handles or GDI objects.
            require(matches!(*id, 13 | 15))?;
            let data = Data::bytes(*id, bytes).ok_or(Unavailable)?;
            let descriptor = format(*id);
            require(data.transfer(|_, h| {
                let storage = STGMEDIUM {
                    tymed: descriptor.tymed,
                    u: STGMEDIUM_0 { hGlobal: h as _ },
                    pUnkForRelease: null_mut(),
                };
                (obj.table().set)(obj.raw(), &descriptor, &storage, 1) >= 0
            }))?;
            require((obj.table().query)(obj.raw(), &descriptor) == 0)?;
        }
        Ok(obj)
    }
}

/// Invokes the Windows drag loop. The caller must not hold UI borrows.
pub fn copy(owner: HWND, parts: &[(u16, Vec<u8>)]) -> Result<bool> {
    let apartment = Apartment::ole()?;
    let object = build(&apartment, parts)?;
    let mut effect = 0;
    let hr = unsafe {
        SHDoDragDrop(
            owner,
            object.raw(),
            null_mut(),
            DROPEFFECT_COPY,
            &mut effect,
        )
    };
    require(hr >= 0)?;
    Ok(effect & DROPEFFECT_COPY != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::{
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::ReleaseStgMedium,
    };
    #[test]
    fn drag_data_roundtrip() {
        let apt = Apartment::ole().unwrap();
        let mut files = vec![0; 20];
        files[0] = 20;
        files[16] = 1;
        files.extend(
            "C:\\a.png\0C:\\b.png\0\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        let data = [
            (
                13,
                "标题\r\n😀\0"
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect(),
            ),
            (15, files),
        ];
        let obj = build(&apt, &data).unwrap();
        for (id, bytes) in data {
            unsafe {
                let mut medium = std::mem::zeroed();
                assert_eq!((obj.table().get)(obj.raw(), &format(id), &mut medium), 0);
                assert_eq!(medium.tymed, TYMED_HGLOBAL as u32);
                let h = medium.u.hGlobal;
                let size = GlobalSize(h);
                let p = GlobalLock(h);
                assert!(!p.is_null() && size >= bytes.len());
                let copy = std::slice::from_raw_parts(p.cast::<u8>(), bytes.len()).to_vec();
                GlobalUnlock(h);
                ReleaseStgMedium(&mut medium);
                assert_eq!(copy, bytes);
            }
        }
    }
}
