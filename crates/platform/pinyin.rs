//! Optional Windows Han-to-Latin transliteration. One ICU handle per catalog worker.
use std::{
    ffi::c_void,
    mem,
    ptr::{null, null_mut, NonNull},
    sync::OnceLock,
};
use windows_sys::Win32::System::LibraryLoader::*;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
// The Windows ICU runtime is optional. Keep its module reference for the
// lifetime of the process. No alternate input method or network service.
type Open = unsafe extern "C" fn(
    *const u16,
    i32,
    i32,
    *const u16,
    i32,
    *mut c_void,
    *mut i32,
) -> *mut c_void;
type Convert = unsafe extern "C" fn(*mut c_void, *mut u16, *mut i32, i32, i32, *mut i32, *mut i32);
type Close = unsafe extern "C" fn(*mut c_void);
struct Icu(Open, Convert, Close);
fn icu() -> Option<&'static Icu> {
    static ICU: OnceLock<Option<Icu>> = OnceLock::new();
    ICU.get_or_init(|| unsafe {
        let dll = LoadLibraryExW(wide("icu.dll").as_ptr(), 0, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if dll == 0 {
            return None;
        }
        let loaded = (|| {
            Some(Icu(
                mem::transmute::<unsafe extern "system" fn() -> isize, Open>(GetProcAddress(
                    dll,
                    c"utrans_openU".as_ptr().cast(),
                )?),
                mem::transmute::<unsafe extern "system" fn() -> isize, Convert>(GetProcAddress(
                    dll,
                    c"utrans_transUChars".as_ptr().cast(),
                )?),
                mem::transmute::<unsafe extern "system" fn() -> isize, Close>(GetProcAddress(
                    dll,
                    c"utrans_close".as_ptr().cast(),
                )?),
            ))
        })();
        if loaded.is_none() {
            windows_sys::Win32::Foundation::FreeLibrary(dll);
        }
        loaded
    })
    .as_ref()
}
fn buffer_capacity(len: i32) -> Option<i32> {
    len.checked_add(1)?.checked_mul(12)?.checked_add(32)
}
#[test]
fn capacity_and_icu_reuse() {
    assert_eq!(buffer_capacity(i32::MAX), None);
    assert_eq!(buffer_capacity(i32::MAX / 12), None);
    assert_eq!(buffer_capacity(2), Some(68));
    let mut engine = Pinyin::default();
    assert!(engine.romanize("abc").is_none());
    if let Some(first) = engine.romanize("中国") {
        assert_eq!(Some(first), engine.romanize("中国"));
    }
}
#[derive(Default)]
pub struct Pinyin(Option<Option<NonNull<c_void>>>);
impl Drop for Pinyin {
    fn drop(&mut self) {
        if let (Some(Some(handle)), Some(api)) = (self.0, icu()) {
            unsafe { (api.2)(handle.as_ptr()) }
        }
    }
}
impl Pinyin {
    pub fn available() -> bool {
        icu().is_some()
    }
    pub fn romanize(&mut self, name: &str) -> Option<String> {
        if !name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
            return None;
        }
        let api = icu()?;
        let mut err = 0;
        let h = self
            .0
            .get_or_insert_with(|| unsafe {
                let raw = (api.0)(
                    wide("Han-Latin; Latin-ASCII").as_ptr(),
                    -1,
                    0,
                    null(),
                    0,
                    null_mut(),
                    &mut err,
                );
                let handle = NonNull::new(raw)?;
                if err > 0 {
                    (api.2)(handle.as_ptr());
                    return None;
                }
                Some(handle)
            })
            .as_ref()?;
        let mut len = i32::try_from(name.encode_utf16().count()).ok()?;
        let mut end = len;
        let capacity = buffer_capacity(len)?;
        let mut utf = Vec::new();
        utf.try_reserve_exact(capacity as usize).ok()?;
        utf.extend(name.encode_utf16());
        utf.resize(capacity as usize, 0);
        err = 0;
        unsafe {
            (api.1)(
                h.as_ptr(),
                utf.as_mut_ptr(),
                &mut len,
                capacity,
                0,
                &mut end,
                &mut err,
            );
        }
        if err > 0 || len < 1 || len as usize >= utf.len() {
            return None;
        }
        String::from_utf16(&utf[..len as usize]).ok()
    }
}
