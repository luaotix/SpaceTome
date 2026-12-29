//! UI-thread visibility reads. Search and FindInStart can also be visible
//! while the launcher is up, so start wins. See WindowsUdk/ShellViewCoordinator.idl
//! in TranslucentTB 2026.4 for the WinRT ABI.
use super::*;
use std::{ffi::c_void, ptr::null_mut};
use windows_sys::{
    core::GUID,
    Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER},
};
type Raw = *mut c_void;
#[link(name = "combase", kind = "raw-dylib")]
extern "system" {
    fn RoInitialize(kind: u32) -> i32;
    fn RoUninitialize();
    fn WindowsCreateString(text: *const u16, len: u32, out: *mut Raw) -> i32;
    fn WindowsDeleteString(s: Raw) -> i32;
    fn RoGetActivationFactory(name: Raw, iid: &GUID, out: *mut Raw) -> i32;
}
struct Object(Raw);
impl Drop for Object {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "system" fn(Raw) -> u32 = self.method(2);
            release(self.0);
        }
    }
}
impl Object {
    unsafe fn take(f: impl FnOnce(*mut Raw) -> i32) -> Option<Self> {
        let mut out = null_mut();
        (f(&mut out) >= 0 && !out.is_null()).then(|| Self(out))
    }
    unsafe fn method<T: Copy>(&self, index: usize) -> T {
        std::mem::transmute_copy(&*(*(self.0 as *const *const Raw)).add(index))
    }
    unsafe fn state(&self, index: usize) -> Option<i32> {
        let get: unsafe extern "system" fn(Raw, *mut i32) -> i32 = self.method(index);
        let mut v = 0;
        (get(self.0, &mut v) >= 0).then_some(v)
    }
    unsafe fn factory() -> Option<Self> {
        let name = crate::wide("WindowsUdk.UI.Shell.ShellViewCoordinator");
        let mut key = null_mut();
        if WindowsCreateString(name.as_ptr(), (name.len() - 1) as u32, &mut key) < 0 {
            return None;
        }
        let result = Self::take(|out| {
            RoGetActivationFactory(
                key,
                &GUID::from_u128(0xbb8446e1_05d0_5510_80dd_96e9ebd9e006),
                out,
            )
        });
        WindowsDeleteString(key);
        result
    }
    unsafe fn view(&self, id: i32) -> Option<Self> {
        let create: unsafe extern "system" fn(Raw, i32, *mut Raw) -> i32 = self.method(6);
        let raw = Self::take(|out| create(self.0, id, out))?;
        let query: unsafe extern "system" fn(Raw, &GUID, *mut Raw) -> i32 = raw.method(0);
        Self::take(|out| {
            query(
                raw.0,
                &GUID::from_u128(0xbc6fd3a4_3561_5629_abdd_170ab289ef2f),
                out,
            )
        })
    }
}
struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { RoUninitialize() }
        }
    }
}
pub(super) struct Shell {
    launcher: Option<Object>,
    start: Option<Object>,
    search: Option<Object>,
    find: Option<Object>,
    _apartment: Apartment,
}
fn visible(obj: &Option<Object>) -> Option<bool> {
    match unsafe { obj.as_ref()?.state(15) } {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}
fn choose(
    start: Option<bool>,
    search: Option<bool>,
    find: Option<bool>,
    hint: impl FnOnce() -> usize,
) -> Option<usize> {
    let focus = if start.is_none() || search.is_none() || find.is_none() {
        hint()
    } else {
        0
    };
    if start.unwrap_or(focus == 3) {
        Some(3)
    } else if search == Some(true)
        || find == Some(true)
        || ((search.is_none() || find.is_none()) && focus == 4)
    {
        Some(4)
    } else {
        None
    }
}
impl Shell {
    pub(super) unsafe fn new() -> Self {
        let apt = Apartment(RoInitialize(0) >= 0);
        let launcher = Object::take(|out| {
            CoCreateInstance(
                &GUID::from_u128(0x7e5fe3d9_985f_4908_91f9_ee19f9fd1514),
                null_mut(),
                CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
                &GUID::from_u128(0x2246ea2d_caea_4444_a3c4_6de827e44313),
                out,
            )
        });
        let factory = Object::factory();
        let view = |id| factory.as_ref().and_then(|f| f.view(id));
        Self {
            launcher,
            start: view(2),
            search: view(1),
            find: view(25),
            _apartment: apt,
        }
    }
    fn launcher(&self) -> Option<bool> {
        self.launcher
            .as_ref()
            .and_then(|v| unsafe { v.state(4) })
            .map(|v| v != 0)
            .or_else(|| visible(&self.start))
    }
    pub(super) fn menu(&self, fg: HWND) -> Option<usize> {
        let start = self.launcher();
        if start == Some(true) {
            return Some(3);
        }
        choose(start, visible(&self.search), visible(&self.find), || {
            let name = space_platform::process::image(unsafe { pid(fg) });
            match name
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|v| v.to_str())
            {
                Some("StartMenuExperienceHost") => 3,
                Some("SearchHost" | "SearchApp") => 4,
                _ => 0,
            }
        })
    }
}
#[test]
fn launcher_before_both_search_views() {
    for start in [true, false] {
        for s in [true, false] {
            for f in [true, false] {
                assert_eq!(
                    choose(Some(start), Some(s), Some(f), || panic!()),
                    if start {
                        Some(3)
                    } else if s || f {
                        Some(4)
                    } else {
                        None
                    }
                );
            }
        }
    }
    assert_eq!(choose(None, Some(true), None, || 3), Some(3));
    assert_eq!(choose(Some(false), None, None, || 4), Some(4));
}
#[test]
#[ignore = "read-only check on the interactive Windows 11 desktop"]
fn shell_interfaces() {
    let shell = unsafe { Shell::new() };
    assert!(shell
        .launcher
        .as_ref()
        .and_then(|v| unsafe { v.state(4) })
        .is_some());
    assert!(visible(&shell.search).is_some() && visible(&shell.find).is_some());
}
