//! Stand-in agile COM server. No shell or XAML connection is opened here.
use super::*;
use std::sync::atomic::AtomicU32;
use std::time::Instant;
const AGILE: Guid = guid(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
static ADVISES: AtomicU32 = AtomicU32::new(0);
static STOPS: AtomicU32 = AtomicU32::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static MOCK: Object = Object(&Vtable {
    query: query_mock,
    add: retain,
    release: release,
    a: start as _,
    b: stop as _,
});

unsafe extern "system" fn query_mock(this: Obj, iid: *const Guid, out: *mut Obj) -> Hr {
    *out = null_mut();
    if [UNKNOWN, AGILE, TREE, DIAGNOSTICS].contains(&*iid) {
        *out = this;
        0
    } else {
        NO_INTERFACE
    }
}
unsafe extern "system" fn start(_: Obj, _: Obj) -> Hr {
    THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
    if ADVISES.fetch_add(1, Ordering::SeqCst) == 0 {
        return NO_INTERFACE;
    }
    SEARCH.found(recovery::BOTH);
    0
}
unsafe extern "system" fn stop(_: Obj, _: Obj) -> Hr {
    STOPS.fetch_add(1, Ordering::SeqCst);
    0
}
#[test]
fn cross_apartment_reference_and_recovery_after_failed_advise() {
    unsafe {
        assert!(RoInitialize(1) >= 0);
        let _apt = Apartment;
        let services = Services {
            diag: Agile::new(obj(&MOCK), &DIAGNOSTICS).unwrap(),
            tree: Agile::new(obj(&MOCK), &TREE).unwrap(),
        };
        SERVICES.lock().unwrap().replace(Arc::new(services));
        assert!(diagnostics().is_some());
        assert!(rediscover(recovery::TRAY));
        let wait = || {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                if let Some(guard) = SEARCH.begin(recovery::BOTH) {
                    return guard;
                }
                assert!(
                    Instant::now() < deadline,
                    "worker did not release discovery"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let next = wait();
        assert_eq!(ADVISES.load(Ordering::SeqCst), 1);
        assert_eq!(STOPS.load(Ordering::SeqCst), 0);
        assert!(subscribe(next));
        let _done = wait();
        assert_eq!(ADVISES.load(Ordering::SeqCst), 2);
        assert_eq!(STOPS.load(Ordering::SeqCst), 1);
        assert_ne!(THREAD.load(Ordering::SeqCst), GetCurrentThreadId());
        assert!(!ENABLED.load(Ordering::Acquire));
        let old = SERVICES.lock().unwrap().take();
        drop(old);
    }
}
