// One XAML subscription per shell. The two controllers keep independent leases.
use std::sync::{Arc, Mutex};

use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
    time::Duration,
};
type Obj = *mut c_void;
type Hr = i32;
type Hwnd = isize;
const NO_INTERFACE: Hr = 0x80004002u32 as i32;
const POINTER: Hr = 0x80004003u32 as i32;
#[repr(C)]
#[derive(Copy, Clone, PartialEq)]
struct Guid(u32, u16, u16, [u8; 8]);
const fn guid(v: u128) -> Guid {
    Guid(
        (v >> 96) as u32,
        (v >> 80) as u16,
        (v >> 64) as u16,
        (v as u64).to_be_bytes(),
    )
}
const CLSID: Guid = guid(contract::CLSID);
const UNKNOWN: Guid = guid(0x00000000_0000_0000_c000_000000000046);
const FACTORY: Guid = guid(0x00000001_0000_0000_c000_000000000046);
const SITE: Guid = guid(0xfc4801a3_2ba9_11cf_a229_00aa003d7352);
const CALLBACK: Guid = guid(0xaa7a8931_80e4_4fec_8f3b_553f87b4966e);
const CALLBACK2: Guid = guid(0xbad9eb88_ae77_4397_b948_5fa2db0a19ea);
const DIAGNOSTICS: Guid = guid(0x18c9e2b6_3f43_4116_9f2b_ff935d7770d2);
const TREE: Guid = guid(0x0e79c6e0_85a0_4be8_b41a_655cf1fd19bd);
const FRAMEWORK: Guid = guid(0xa391d09b_4a99_4b7c_9d8d_6fa5d01f6fbf);
const WEAK_SOURCE: Guid = guid(0x00000038_0000_0000_c000_000000000046);
use contract::w;
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetTickCount() -> u32;
    fn GetLastError() -> u32;
    fn GetModuleHandleExW(flags: u32, address: Obj, module: *mut isize) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(p: Hwnd, a: Hwnd, c: *const u16, name: *const u16) -> Hwnd;
    fn GetShellWindow() -> Hwnd;
    fn GetWindowThreadProcessId(h: Hwnd, p: *mut u32) -> u32;
}
unsafe fn primary() -> Option<(Hwnd, u32)> {
    let bar = FindWindowExW(0, 0, w(b"Shell_TrayWnd\0").as_ptr(), std::ptr::null());
    let (mut pid, mut shell) = (0, 0);
    let tid = GetWindowThreadProcessId(bar, &mut pid);
    GetWindowThreadProcessId(GetShellWindow(), &mut shell);
    (tid != 0 && pid == shell && pid == GetCurrentProcessId()).then_some((bar, tid))
}
// xamlOM.idl and the WinRT ABI. Only the interfaces named below are used.
unsafe fn slot<T: Copy>(p: Obj, n: usize) -> T {
    let fp = *(*(p as *const *const Obj)).add(n);
    std::mem::transmute_copy(&fp)
}
struct Com(Obj);
impl Com {
    unsafe fn take(hr: Hr, v: Obj) -> Option<Self> {
        (hr >= 0 && !v.is_null()).then(|| Self(v))
    }
    unsafe fn query(p: Obj, iid: &Guid) -> Option<Self> {
        if p.is_null() {
            return None;
        }
        let f: unsafe extern "system" fn(Obj, &Guid, *mut Obj) -> Hr = slot(p, 0);
        let mut out = null_mut();
        Self::take(f(p, iid, &mut out), out)
    }
    // A detached XAML object may still have a live weak reference.
    unsafe fn loaded(&self) -> bool {
        const FE7: Guid = guid(0x2263886c_c069_570f_b9cc_9e21dd028d8e);
        Self::query(self.0, &FE7).is_some_and(|v| {
            let get: unsafe extern "system" fn(Obj, *mut u8) -> Hr = slot(v.0, 6);
            let mut loaded = 0;
            get(v.0, &mut loaded) >= 0 && loaded != 0
        })
    }
    unsafe fn weak(&self) -> Option<Self> {
        let src = Self::query(self.0, &WEAK_SOURCE)?;
        let get: unsafe extern "system" fn(Obj, *mut Obj) -> Hr = slot(src.0, 3);
        let mut out = null_mut();
        Self::take(get(src.0, &mut out), out)
    }
    unsafe fn resolve(&self) -> Option<Self> {
        let f: unsafe extern "system" fn(Obj, &Guid, *mut Obj) -> Hr = slot(self.0, 3);
        let mut out = null_mut();
        Self::take(f(self.0, &FRAMEWORK, &mut out), out)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(Obj) -> u32 = slot(self.0, 2);
            f(self.0);
        }
    }
}
#[repr(C)]
struct Relation {
    parent: u64,
    child: u64,
    index: u32,
}
#[repr(C)]
struct Source {
    file: Obj,
    line: u32,
    column: u32,
    pos: u32,
    hash: Obj,
}
#[repr(C)]
struct Element {
    handle: u64,
    source: Source,
    kind: *const u16,
    name: *const u16,
    children: u32,
}
const _: () =
    assert!(size_of::<Element>() == 64 && size_of::<Relation>() == 24 && size_of::<Guid>() == 16);
#[repr(C)]
struct Vtable {
    query: unsafe extern "system" fn(Obj, *const Guid, *mut Obj) -> Hr,
    add: unsafe extern "system" fn(Obj) -> u32,
    release: unsafe extern "system" fn(Obj) -> u32,
    a: *const (),
    b: *const (),
}
unsafe impl Sync for Vtable {}
// Static, immutable COM objects with process lifetime. No outstanding callbacks
// after Unadvise. Keep the code resident while the shell owns the message window.
#[repr(transparent)]
struct Object(&'static Vtable);
static CLASS: Object = Object(&Vtable {
    query: qi,
    add: retain,
    release: release,
    a: create as _,
    b: lock as _,
});
static TAP: Object = Object(&Vtable {
    query: qi,
    add: retain,
    release: release,
    a: set_site as _,
    b: get_site as _,
});
static WATCH: Object = Object(&Vtable {
    query: qi,
    add: retain,
    release: release,
    a: change as _,
    b: state_change as _,
});
fn obj(o: &'static Object) -> Obj {
    o as *const _ as Obj
}
unsafe extern "system" fn retain(_: Obj) -> u32 {
    2
}
unsafe extern "system" fn release(_: Obj) -> u32 {
    1
}
unsafe extern "system" fn qi(this: Obj, id: *const Guid, out: *mut Obj) -> Hr {
    if out.is_null() || id.is_null() {
        return POINTER;
    }
    *out = null_mut();
    if *id == UNKNOWN
        || (this == obj(&CLASS) && *id == FACTORY)
        || (this == obj(&TAP) && *id == SITE)
        || (this == obj(&WATCH) && (*id == CALLBACK || *id == CALLBACK2))
    {
        *out = this;
        0
    } else {
        NO_INTERFACE
    }
}
unsafe extern "system" fn lock(_: Obj, _: i32) -> Hr {
    0
}
unsafe extern "system" fn create(_: Obj, outer: Obj, id: *const Guid, out: *mut Obj) -> Hr {
    if !outer.is_null() {
        return 0x80040110u32 as i32;
    }
    qi(obj(&TAP), id, out)
}
unsafe extern "system" fn get_site(_: Obj, id: *const Guid, out: *mut Obj) -> Hr {
    if out.is_null() || id.is_null() {
        return POINTER;
    }
    *out = null_mut();
    let Some(diag) = diagnostics() else {
        return NO_INTERFACE;
    };
    match Com::query(diag.0, &*id) {
        Some(p) => {
            *out = p.0;
            std::mem::forget(p);
            0
        }
        None => NO_INTERFACE,
    }
}
static SEARCH: recovery::Discovery = recovery::Discovery::new();
static SERVICES: Mutex<Option<Arc<Services>>> = Mutex::new(None);
struct Services {
    diag: Agile,
    tree: Agile,
}
// Only the system IAgileReference is shared. Resolve a local interface in
// the calling apartment, and never hold the registry lock across COM calls.
struct Agile(Com);
unsafe impl Send for Agile {}
unsafe impl Sync for Agile {}
impl Agile {
    unsafe fn new(site: Obj, iid: &Guid) -> Option<Self> {
        let local = Com::query(site, iid)?;
        let mut out = null_mut();
        Com::take(RoGetAgileReference(0, iid, local.0, &mut out), out).map(Self)
    }
    unsafe fn local(&self, iid: &Guid) -> Option<Com> {
        let p = self.0 .0;
        let resolve: unsafe extern "system" fn(Obj, &Guid, *mut Obj) -> Hr = slot(p, 3);
        let mut out = null_mut();
        Com::take(resolve(p, iid, &mut out), out)
    }
}
unsafe fn diagnostics() -> Option<Com> {
    let services = SERVICES.lock().ok()?.clone()?;
    services.diag.local(&DIAGNOSTICS)
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}
static MODULE: AtomicIsize = AtomicIsize::new(0);
static OWNER_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static ENABLED: AtomicBool = AtomicBool::new(false);

#[link(name = "combase", kind = "raw-dylib")]
extern "system" {
    fn RoInitialize(kind: u32) -> Hr;
    fn RoUninitialize();
    fn RoGetAgileReference(options: u32, iid: &Guid, object: Obj, out: *mut Obj) -> Hr;
    fn WindowsGetStringRawBuffer(s: Obj, len: *mut u32) -> *const u16;
    fn WindowsDeleteString(s: Obj) -> Hr;
}
unsafe extern "system" fn set_site(_: Obj, value: Obj) -> Hr {
    if value.is_null() {
        return 0;
    }
    let Some((_, tid)) = primary() else {
        return NO_INTERFACE;
    };
    let Some(attempt) = SEARCH.begin(recovery::BOTH) else {
        return 0;
    };
    let (Some(diag), Some(tree)) = (Agile::new(value, &DIAGNOSTICS), Agile::new(value, &TREE))
    else {
        return NO_INTERFACE;
    };
    let mut module = 0;
    // Never leave Explorer with a dangling WndProc.
    if GetModuleHandleExW(1 | 4, set_site as Obj, &mut module) == 0 {
        return NO_INTERFACE;
    }
    MODULE.store(module, Ordering::Release);
    OWNER_THREAD.store(tid, Ordering::Release);
    let Ok(mut current) = SERVICES.lock() else {
        return NO_INTERFACE;
    };
    let old = current.replace(Arc::new(Services { diag, tree }));
    drop(current);
    drop(old);
    if subscribe(attempt) {
        0
    } else {
        0x8007000eu32 as i32
    }
}

fn rediscover(target: u8) -> bool {
    SEARCH.begin(target).is_some_and(subscribe)
}

fn subscribe(attempt: recovery::Attempt<'static>) -> bool {
    std::thread::Builder::new()
        .name(WORKER.into())
        .spawn(move || unsafe {
            let _attempt = attempt;
            if RoInitialize(1) < 0 {
                return;
            }
            let _apartment = Apartment;
            let Some(services) = SERVICES.lock().ok().and_then(|s| s.clone()) else {
                return;
            };
            let Some(service) = services.tree.local(&TREE) else {
                return;
            };
            type Subscribe = unsafe extern "system" fn(Obj, Obj) -> Hr;
            let start: Subscribe = slot(service.0, 3);
            let stop: Subscribe = slot(service.0, 4);
            ENABLED.store(true, Ordering::Release);
            let subscribed = start(service.0, obj(&WATCH)) >= 0;
            if subscribed {
                for _ in 0..60 {
                    if SEARCH.ready() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            ENABLED.store(false, Ordering::Release);
            if subscribed {
                stop(service.0, obj(&WATCH));
            }
            // Local COM references drop before RoUninitialize. Attempt releases
            // the single-flight gate on success, timeout and all early exits.
        })
        .is_ok()
}
unsafe extern "system" fn state_change(_: Obj, _: u64, _: u32, _: *const u16) -> Hr {
    0
}
unsafe extern "system" fn change(_: Obj, _: Relation, el: Element, mutation: i32) -> Hr {
    if mutation != 0
        || SEARCH.ready()
        || !ENABLED.load(Ordering::Acquire)
        || GetCurrentThreadId() != OWNER_THREAD.load(Ordering::Acquire)
    {
        return 0;
    }
    observe(&el);
    0
}

unsafe fn element(handle: u64) -> Option<Com> {
    let diag = diagnostics()?;
    let get: unsafe extern "system" fn(Obj, u64, *mut Obj) -> Hr = slot(diag.0, 6);
    let mut out = null_mut();
    Com::take(get(diag.0, handle, &mut out), out)
}

#[no_mangle]
unsafe extern "system" fn DllGetClassObject(
    id: *const Guid,
    iid: *const Guid,
    out: *mut Obj,
) -> Hr {
    if id.is_null() || *id != CLSID || primary().is_none() {
        return 0x80040111u32 as i32;
    }
    qi(obj(&CLASS), iid, out)
}
#[no_mangle]
extern "system" fn DllCanUnloadNow() -> Hr {
    1
}
