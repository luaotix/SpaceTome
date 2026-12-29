//! Direct hints from our notes window, plus bounded recovery on the host's
//! existing maintenance beat. No global object subscription or input-thread I/O.
use super::*;
use std::time::{Duration, Instant};

pub(super) struct Watch {
    pub(super) notes: Arc<AtomicIsize>,
    checked_notes: Instant,
    checked_conflict: Instant,
}

impl Watch {
    pub(super) fn start() -> Self {
        Self {
            notes: Arc::new(AtomicIsize::new(native::notes_window())),
            checked_notes: Instant::now(),
            checked_conflict: Instant::now(),
        }
    }

    pub(super) fn refresh_notes(&mut self) {
        // The hint never supplies an HWND. Recheck class and installed image.
        self.notes.store(native::notes_window(), Ordering::Relaxed);
        self.checked_notes = Instant::now();
    }

    pub(super) fn conflict(&mut self) -> bool {
        let notes = self.notes.load(Ordering::Relaxed);
        if (notes != 0 && unsafe { IsWindow(notes) } == 0)
            || self.checked_notes.elapsed() >= Duration::from_secs(15)
        {
            self.refresh_notes();
        }
        // A conflicting hotkey script can start hidden and has no notification protocol.
        // Its startup check is immediate, then one class lookup every ~3 beats.
        if self.checked_conflict.elapsed() < Duration::from_secs(2) {
            return false;
        }
        self.checked_conflict = Instant::now();
        native::other_engine()
    }
}
