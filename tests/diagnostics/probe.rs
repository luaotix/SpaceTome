//! Standalone, synthetic Windows x64 test. Only dump this process, never a PID
//! supplied by the caller. The harness owns the temporary working directory.
use std::{
    ffi::c_void,
    fs::File,
    os::windows::io::AsRawHandle,
    ptr::{null, null_mut},
    sync::atomic::{AtomicPtr, Ordering},
};
use windows_sys::Win32::{
    Foundation::EXCEPTION_BREAKPOINT,
    System::{Diagnostics::Debug::*, Threading::*},
};

#[link(name = "trace_bridge", kind = "raw-dylib")]
extern "system" {
    fn trace_bridge_call(callback: extern "system" fn() -> u32) -> u32;
}

static EXCEPTION: AtomicPtr<EXCEPTION_POINTERS> = AtomicPtr::new(null_mut());

unsafe extern "system" fn on_breakpoint(info: *mut EXCEPTION_POINTERS) -> i32 {
    if (*(*info).ExceptionRecord).ExceptionCode != EXCEPTION_BREAKPOINT {
        return 0; // EXCEPTION_CONTINUE_SEARCH
    }
    // Hold this stack, including EXCEPTION_POINTERS, until the writer exits.
    EXCEPTION.store(info, Ordering::Release);
    Sleep(30_000);
    std::process::exit(3)
}

#[inline(always)]
fn inline_site() -> u32 {
    let mut stack: [*mut c_void; 12] = [null_mut(); 12];
    let count =
        unsafe { RtlCaptureStackBackTrace(0, stack.len() as u32, stack.as_mut_ptr(), null_mut()) };
    assert!(count >= 3);
    for &pc in &stack[..3] {
        println!("{pc:p}");
    }
    // Break inside the inlined function, not inside kernelbase!RaiseException.
    unsafe { std::arch::asm!("int3", options(nostack)) } // CHECK_EXCEPTION
    1
}

#[inline(never)]
extern "system" fn probe_leaf() -> u32 {
    inline_site() // CHECK_INLINE
}

#[inline(never)]
fn probe_caller() -> u32 {
    let result = unsafe { trace_bridge_call(probe_leaf) }; // CHECK_CALLER
    std::hint::black_box(result + 1)
}

fn main() {
    assert_eq!(std::env::args().nth(1).as_deref(), Some("--self-test"));
    assert!(std::env::current_dir()
        .unwrap()
        .ancestors()
        .any(|p| p.file_name().is_some_and(|part| part == ".artifacts")));
    let file = File::create_new("probe.dmp").unwrap();
    let owner = unsafe { GetCurrentThreadId() };
    std::thread::spawn(move || unsafe {
        let ptr = loop {
            let ptr = EXCEPTION.load(Ordering::Acquire);
            if !ptr.is_null() {
                break ptr;
            }
            Sleep(1);
        };
        let exception = MINIDUMP_EXCEPTION_INFORMATION {
            ThreadId: owner,
            ExceptionPointers: ptr,
            ClientPointers: 0,
        };
        let ok = MiniDumpWriteDump(
            GetCurrentProcess(),
            GetCurrentProcessId(),
            file.as_raw_handle() as _,
            MiniDumpNormal,
            &exception,
            null(),
            null(),
        );
        drop(file);
        std::process::exit(if ok != 0 { 0 } else { 2 });
    });
    assert!(!unsafe { AddVectoredExceptionHandler(1, Some(on_breakpoint)) }.is_null());
    std::hint::black_box(probe_caller());
    panic!("missing breakpoint");
}
