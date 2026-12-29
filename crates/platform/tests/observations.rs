//! Do not open the clipboard or communicate with another application.
use space_platform::com::Apartment;
use std::ptr::null;
use std::sync::Mutex;
use windows_sys::Win32::{
    Foundation::{GlobalFree, CO_E_NOTINITIALIZED, S_OK},
    System::{Com::*, Memory::*},
};

fn apartment() -> Option<APTTYPE> {
    let mut ty = APTTYPE_CURRENT;
    let mut qualifier = 0;
    match unsafe { CoGetApartmentType(&mut ty, &mut qualifier) } {
        S_OK => Some(ty),
        CO_E_NOTINITIALIZED => None,
        status => panic!("unexpected CoGetApartmentType status {status:#x}"),
    }
}

// The MTA can affect uninitialized threads in the same process.
static APARTMENTS: Mutex<()> = Mutex::new(());

#[test]
fn nested_sta_and_ole_guards_balance_each_success() {
    let _exclusive = APARTMENTS.lock().unwrap();
    assert_eq!(apartment(), None);
    for outer in [Apartment::new, Apartment::ole] {
        let guard = outer().unwrap();
        let ty = apartment();
        assert!(matches!(ty, Some(APTTYPE_MAINSTA | APTTYPE_STA)));
        for inner in [Apartment::new, Apartment::ole] {
            let nested = inner().unwrap();
            assert_eq!(apartment(), ty);
            drop(nested);
            assert_eq!(apartment(), ty);
        }
        drop(guard);
        assert_eq!(apartment(), None);
    }
}

#[test]
fn failed_sta_and_ole_leave_an_existing_mta_untouched() {
    let _exclusive = APARTMENTS.lock().unwrap();
    assert_eq!(apartment(), None);
    let hr = unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32) };
    assert_eq!(hr, S_OK);
    for initialize in [Apartment::new, Apartment::ole] {
        assert!(initialize().is_err());
        assert_eq!(apartment(), Some(APTTYPE_MTA));
    }
    unsafe { CoUninitialize() }
    assert_eq!(apartment(), None);
    drop(Apartment::new().unwrap());
    assert_eq!(apartment(), None);
}

#[test]
fn global_lock_on_movable_blocks_is_aligned() {
    let sizes = (1..=512).chain([4095, 4096, 4097, 65535, 65536, 65537, 1 << 20]);
    for size in sizes {
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size);
            assert!(!handle.is_null());
            let ptr = GlobalLock(handle);
            assert!(!ptr.is_null());
            let aligned = ptr.cast::<u16>().is_aligned() && ptr.addr() % 8 == 0;
            GlobalUnlock(handle);
            assert!(GlobalFree(handle).is_null());
            assert!(aligned, "size {size}");
        }
    }
}
