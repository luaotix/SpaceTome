//! A real DLL boundary. Preserve the return site under release optimization.
#[no_mangle]
#[inline(never)]
pub extern "system" fn trace_bridge_call(callback: extern "system" fn() -> u32) -> u32 {
    let answer = callback(); // CHECK_BRIDGE
    std::hint::black_box(answer + 1)
}
