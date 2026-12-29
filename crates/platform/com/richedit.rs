//! Text Object Model 1.0, tom.h. ITextDocument derives from IDispatch.
//! Keep the entire interface here, including methods after Undo.
use super::*;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{SendMessageW, WM_USER},
};

/// The reference must cover every window and TOM object created from it.
#[must_use]
pub struct RichEditLibrary(isize, PhantomData<Raw>);
impl RichEditLibrary {
    /// # Safety
    /// Destroy all dependent controls and release their COM references before
    /// dropping this guard. Load the system component from System32 only.
    pub unsafe fn load() -> Option<Self> {
        use windows_sys::Win32::System::LibraryLoader::{
            LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
        };
        let module = LoadLibraryExW(
            windows_sys::w!("Msftedit.dll"),
            0,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        (module != 0).then(|| Self(module, PhantomData))
    }
}
impl Drop for RichEditLibrary {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::FreeLibrary(self.0);
        }
    }
}

const EM_GETOLEINTERFACE: u32 = WM_USER + 60;
const EM_GETTEXTEX: u32 = WM_USER + 94;
const EM_GETTEXTLENGTHEX: u32 = WM_USER + 95;
const GT_SELECTION: u32 = 2;
const GT_RAWTEXT: u32 = 4;
const GTL_PRECISE: u32 = 2;
const GTL_NUMCHARS: u32 = 8;
const UTF16: u32 = 1200;

// Richedit.h uses four-byte packing even for the two pointer members on Win64.
#[repr(C, packed(4))]
struct GetTextEx {
    bytes: u32,
    flags: u32,
    code_page: u32,
    default_char: *const u8,
    used_default: *mut i32,
}
impl GetTextEx {
    fn utf16(buffer: &[u16], flags: u32) -> Option<Self> {
        Some(Self {
            bytes: std::mem::size_of_val(buffer).try_into().ok()?,
            flags,
            code_page: UTF16,
            default_char: null(),
            used_default: null_mut(),
        })
    }
}

#[repr(C)]
struct GetTextLengthEx {
    flags: u32,
    code_page: u32,
}

/// # Safety
/// Use only for a trusted RichEdit on this thread. Both messages pass
/// process-local buffers and must finish before the buffers go out of scope.
pub unsafe fn raw_text(hwnd: HWND) -> Vec<u16> {
    let length = GetTextLengthEx {
        flags: GTL_PRECISE | GTL_NUMCHARS,
        code_page: UTF16,
    };
    let n = SendMessageW(hwnd, EM_GETTEXTLENGTHEX, &length as *const _ as usize, 0).max(0) as usize;
    let mut buffer = vec![0; n + 1];
    let query = GetTextEx::utf16(&buffer, GT_RAWTEXT).expect("RichEdit text size limit");
    let count = SendMessageW(
        hwnd,
        EM_GETTEXTEX,
        &query as *const _ as usize,
        buffer.as_mut_ptr() as isize,
    );
    buffer.truncate(n.min(count.max(0) as usize));
    buffer
}

/// # Safety
/// The caller has verified a trusted RichEdit belonging to this thread.
/// Return the UTF-16 count, excluding the trailing NUL.
pub unsafe fn selection(hwnd: HWND, buffer: &mut [u16], timeout_ms: u32) -> Option<usize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT,
    };
    let query = GetTextEx::utf16(buffer, GT_SELECTION)?;
    let mut count = 0;
    let ok = SendMessageTimeoutW(
        hwnd,
        EM_GETTEXTEX,
        &query as *const _ as usize,
        buffer.as_mut_ptr() as isize,
        SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
        timeout_ms,
        &mut count,
    );
    (ok != 0 && count < buffer.len()).then_some(count)
}

const IID_TEXT_DOCUMENT: GUID = GUID::from_u128(0x8cc497c0_a1df_11ce_8098_00aa0047be5d);
const TOM_SUSPEND: i32 = -9_999_995;
const TOM_RESUME: i32 = -9_999_994;

type Command = unsafe extern "system" fn(Raw) -> i32;
type FileCommand = unsafe extern "system" fn(Raw, *const VARIANT, i32, i32) -> i32;
type History = unsafe extern "system" fn(Raw, i32, *mut i32) -> i32;
type GetRange = unsafe extern "system" fn(Raw, i32, i32, Out) -> i32;

#[repr(C)]
struct TextDocument {
    dispatch: Dispatch,
    name: unsafe extern "system" fn(Raw, *mut BSTR) -> i32,
    selection: GetObject,
    story_count: GetInt,
    story_ranges: GetObject,
    saved: GetInt,
    set_saved: unsafe extern "system" fn(Raw, i32) -> i32,
    default_tab_stop: unsafe extern "system" fn(Raw, *mut f32) -> i32,
    set_default_tab_stop: unsafe extern "system" fn(Raw, f32) -> i32,
    new: Command,
    open: FileCommand,
    save: FileCommand,
    freeze: GetInt,
    unfreeze: GetInt,
    begin_edit_collection: Command,
    end_edit_collection: Command,
    undo: History,
    redo: History,
    range: GetRange,
    range_from_point: GetRange,
}

/// Suspends undo recording for formatting only. A failed Freeze allows the
/// caller to fall back to WM_SETREDRAW. Failed Undo unwinds any successful freeze.
#[must_use]
pub struct Pause {
    doc: Com<TextDocument>,
    frozen: bool,
    suspended: bool,
}
impl Pause {
    /// # Safety
    /// The HWND must be a trusted in-process RichEdit on this OLE thread. Its
    /// EM_GETOLEINTERFACE handler must return an owned IRichEditOle reference.
    pub unsafe fn new(hwnd: HWND) -> Option<Self> {
        let ole = Com::<Unknown>::take(|out| {
            if SendMessageW(hwnd, EM_GETOLEINTERFACE, 0, out as isize) != 0 {
                0
            } else {
                -1
            }
        })
        .ok()?;
        let doc = ole.query(&IID_TEXT_DOCUMENT).ok()?;
        drop(ole);
        Self::start(doc)
    }

    fn start(doc: Com<TextDocument>) -> Option<Self> {
        let frozen = unsafe { (doc.table().freeze)(doc.raw(), &mut 0) >= 0 };
        let mut guard = Self {
            doc,
            frozen,
            suspended: false,
        };
        guard.suspended = guard.undo(TOM_SUSPEND);
        guard.suspended.then_some(guard)
    }
    fn undo(&self, command: i32) -> bool {
        unsafe { (self.doc.table().undo)(self.doc.raw(), command, &mut 0) >= 0 }
    }
    pub fn frozen(&self) -> bool {
        self.frozen
    }
}
impl Drop for Pause {
    fn drop(&mut self) {
        if self.suspended {
            self.undo(TOM_RESUME);
        }
        if self.frozen {
            unsafe {
                (self.doc.table().unfreeze)(self.doc.raw(), &mut 0);
            }
        }
        // Com releases the reference after the final call.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn rich_edit_text_queries_follow_four_byte_packing() {
        let p = size_of::<Raw>();
        assert_eq!(size_of::<GetTextLengthEx>(), 8);
        assert_eq!(align_of::<GetTextEx>(), 4);
        assert_eq!(offset_of!(GetTextEx, default_char), 12);
        assert_eq!(offset_of!(GetTextEx, used_default), 12 + p);
        assert_eq!(size_of::<GetTextEx>(), 12 + 2 * p);
        let query = GetTextEx::utf16(&[0; 6], GT_SELECTION).unwrap();
        let bytes = query.bytes;
        assert_eq!(bytes, 12);
    }

    #[test]
    fn tom_abi_matches_sdk() {
        let word = size_of::<Raw>();
        assert_eq!(size_of::<Unknown>(), 3 * word);
        assert_eq!(offset_of!(Unknown, release), 2 * word);
        assert_eq!(size_of::<Dispatch>(), 7 * word);
        assert_eq!(align_of::<TextDocument>(), word);
        assert_eq!(offset_of!(TextDocument, freeze), 18 * word);
        assert_eq!(offset_of!(TextDocument, unfreeze), 19 * word);
        assert_eq!(offset_of!(TextDocument, undo), 22 * word);
        assert_eq!(offset_of!(TextDocument, range_from_point), 25 * word);
        assert_eq!(size_of::<TextDocument>(), 26 * word);
    }

    // A real typed table, with no transmuted function pointers even in tests.
    // The fake owns the initial reference handed to Pause::start.
    #[repr(C)]
    struct Fake {
        table: *const TextDocument,
        freeze_result: i32,
        suspend_result: i32,
        calls: Vec<&'static str>,
    }
    unsafe extern "system" fn release(raw: Raw) -> u32 {
        (*raw.cast::<Fake>()).calls.push("release");
        0
    }
    unsafe extern "system" fn freeze(raw: Raw, _: *mut i32) -> i32 {
        let doc = &mut *raw.cast::<Fake>();
        doc.calls.push("freeze");
        doc.freeze_result
    }
    unsafe extern "system" fn unfreeze(raw: Raw, _: *mut i32) -> i32 {
        (*raw.cast::<Fake>()).calls.push("unfreeze");
        0
    }
    unsafe extern "system" fn history(raw: Raw, kind: i32, _: *mut i32) -> i32 {
        let doc = &mut *raw.cast::<Fake>();
        match kind {
            -9_999_995 => {
                doc.calls.push("suspend");
                doc.suspend_result
            }
            -9_999_994 => {
                doc.calls.push("resume");
                0
            }
            _ => {
                doc.calls.push("unexpected");
                -1
            }
        }
    }
    macro_rules! unused {
        ($($t:ty),*) => {{
            unsafe extern "system" fn stub(_: Raw, $(_: $t),*) -> i32 { -1 }
            stub
        }}
    }

    #[test]
    fn pause_balances_freeze_history_and_release_on_failure() {
        let table = TextDocument {
            dispatch: Dispatch {
                unknown: Unknown {
                    query: unused!(*const GUID, Out),
                    add_ref: release,
                    release,
                },
                type_info_count: unused!(*mut u32),
                type_info: unused!(u32, u32, Out),
                ids_of_names: unused!(*const GUID, *mut *mut u16, u32, u32, *mut i32),
                invoke: unused!(
                    i32,
                    *const GUID,
                    u32,
                    u16,
                    *mut DISPPARAMS,
                    *mut VARIANT,
                    *mut EXCEPINFO,
                    *mut u32
                ),
            },
            name: unused!(*mut BSTR),
            selection: unused!(Out),
            story_count: unused!(*mut i32),
            story_ranges: unused!(Out),
            saved: unused!(*mut i32),
            set_saved: unused!(i32),
            default_tab_stop: unused!(*mut f32),
            set_default_tab_stop: unused!(f32),
            new: unused!(),
            open: unused!(*const VARIANT, i32, i32),
            save: unused!(*const VARIANT, i32, i32),
            freeze,
            unfreeze,
            begin_edit_collection: unused!(),
            end_edit_collection: unused!(),
            undo: history,
            redo: unused!(i32, *mut i32),
            range: unused!(i32, i32, Out),
            range_from_point: unused!(i32, i32, Out),
        };
        for (freeze_result, suspend_result, expected) in [
            (
                0,
                0,
                &["freeze", "suspend", "resume", "unfreeze", "release"][..],
            ),
            (-1, 0, &["freeze", "suspend", "resume", "release"]),
            (0, -1, &["freeze", "suspend", "unfreeze", "release"]),
            (-1, -1, &["freeze", "suspend", "release"]),
        ] {
            let mut doc = Fake {
                table: &table,
                freeze_result,
                suspend_result,
                calls: Vec::new(),
            };
            let reference = Com(NonNull::from(&mut doc).cast());
            let guard = Pause::start(reference);
            assert_eq!(guard.is_some(), suspend_result >= 0);
            if let Some(guard) = &guard {
                assert_eq!(guard.frozen(), freeze_result >= 0);
            }
            drop(guard);
            assert_eq!(doc.calls, expected);
        }
    }
}
