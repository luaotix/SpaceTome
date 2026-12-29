//! Session controls for the recorder that shares the existing input hooks.
use std::sync::atomic::{AtomicBool, Ordering};

static PAUSED: AtomicBool = AtomicBool::new(false);
pub fn paused() -> bool {
    PAUSED.load(Ordering::Acquire)
}
pub fn toggle() {
    PAUSED.fetch_xor(true, Ordering::AcqRel);
}
