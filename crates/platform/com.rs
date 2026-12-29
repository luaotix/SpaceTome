//! Small apartment-bound COM handles. Every successful out-interface transfers
//! one reference. The raw pointers are confined to the STA that acquired them.
pub mod accessible;
pub mod audio;
pub mod automation;
pub mod drag;
pub mod richedit;
pub mod shell;
pub mod webview;
use windows_sys::Win32::System::{
    Com::{DISPPARAMS, EXCEPINFO},
    Ole::{OleInitialize, OleUninitialize},
    Variant::VARIANT,
};

#[derive(Debug)]
pub struct Unavailable;
pub type Result<T> = std::result::Result<T, Unavailable>;

fn require(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(Unavailable)
}
use std::{
    ffi::c_void,
    marker::PhantomData,
    ptr::{null, null_mut, NonNull},
};
use windows_sys::{
    core::{BSTR, GUID},
    Win32::{
        Foundation::{SysFreeString, SysStringLen},
        System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
        },
    },
};

/// S_OK and S_FALSE each require one matching uninitialization, on this thread.
#[must_use]
pub struct Apartment {
    ole: bool,
    _thread: PhantomData<Raw>,
}
impl Apartment {
    /// UI Automation queries run on a dedicated MTA, separate from window dispatch.
    pub fn multithreaded() -> Result<Self> {
        require(unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32) } >= 0)?;
        Ok(Self {
            ole: false,
            _thread: PhantomData,
        })
    }
    pub fn new() -> Result<Self> {
        Self::init(false)
    }
    pub fn ole() -> Result<Self> {
        Self::init(true)
    }
    fn init(ole: bool) -> Result<Self> {
        let status = unsafe {
            if ole {
                OleInitialize(null())
            } else {
                CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32)
            }
        };
        require(status >= 0)?;
        Ok(Self {
            ole,
            _thread: PhantomData,
        })
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            if self.ole {
                OleUninitialize()
            } else {
                CoUninitialize()
            }
        }
    }
}

type Raw = *mut c_void;
type Out = *mut Raw;
type GetObject = unsafe extern "system" fn(Raw, Out) -> i32;
type GetInt = unsafe extern "system" fn(Raw, *mut i32) -> i32;

#[repr(C)]
struct Unknown {
    query: unsafe extern "system" fn(Raw, *const GUID, Out) -> i32,
    add_ref: unsafe extern "system" fn(Raw) -> u32,
    release: unsafe extern "system" fn(Raw) -> u32,
}

#[repr(C)]
struct Dispatch {
    unknown: Unknown,
    type_info_count: unsafe extern "system" fn(Raw, *mut u32) -> i32,
    type_info: unsafe extern "system" fn(Raw, u32, u32, Out) -> i32,
    ids_of_names:
        unsafe extern "system" fn(Raw, *const GUID, *mut *mut u16, u32, u32, *mut i32) -> i32,
    invoke: unsafe extern "system" fn(
        Raw,
        i32,
        *const GUID,
        u32,
        u16,
        *mut DISPPARAMS,
        *mut VARIANT,
        *mut EXCEPINFO,
        *mut u32,
    ) -> i32,
}

/// The vtable, raw pointer and constructors are private. NonNull also prevents
/// a selection snapshot from being sent to another thread.
pub struct Com<T>(NonNull<*const T>);

/// # Safety
/// The caller must request the IID corresponding exactly to T, or use the
/// declared return type of an interface method. Null is a valid absent result.
impl<T> Com<T> {
    unsafe fn optional(call: impl FnOnce(Out) -> i32) -> Result<Option<Self>> {
        let mut obj = null_mut();
        require(call(&mut obj) >= 0)?;
        Ok(NonNull::new(obj.cast::<*const T>()).map(Self))
    }
    unsafe fn take(call: impl FnOnce(Out) -> i32) -> Result<Self> {
        Self::optional(call)?.ok_or(Unavailable)
    }
    unsafe fn query<X>(&self, iid: &GUID) -> Result<Com<X>> {
        Com::take(|out| (self.unknown().query)(self.raw(), iid, out))
    }
    fn raw(&self) -> Raw {
        self.0.as_ptr().cast()
    }
    fn unknown(&self) -> &Unknown {
        unsafe { &*(*self.0.as_ptr()).cast::<Unknown>() }
    }
    fn table(&self) -> &T {
        unsafe { &**self.0.as_ptr() }
    }
    unsafe fn int(&self, method: GetInt) -> Result<i32> {
        let mut n = 0;
        require(method(self.raw(), &mut n) == 0)?;
        Ok(n)
    }
}

impl<T> Clone for Com<T> {
    fn clone(&self) -> Self {
        unsafe {
            (self.unknown().add_ref)(self.raw());
        }
        Self(self.0)
    }
}
impl<T> Drop for Com<T> {
    fn drop(&mut self) {
        unsafe {
            (self.unknown().release)(self.raw());
        }
    }
}

struct BString(BSTR);
impl Drop for BString {
    fn drop(&mut self) {
        unsafe {
            SysFreeString(self.0);
        }
    }
}

fn bstr(call: impl FnOnce(*mut BSTR) -> i32) -> Result<String> {
    let mut value = null();
    let status = call(&mut value);
    let value = BString(value);
    require(status == 0 && !value.0.is_null())?;
    unsafe {
        let count = SysStringLen(value.0) as usize;
        String::from_utf16(std::slice::from_raw_parts(value.0, count)).map_err(|_| Unavailable)
    }
}
