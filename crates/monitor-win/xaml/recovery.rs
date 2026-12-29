//! Only one subscription may be in flight. A successful discovery is not
//! a permanent lock: an expired target needs a new subscription later.
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub(super) const TRAY: u8 = 1;
pub(super) const BACKGROUND: u8 = 2;
pub(super) const BOTH: u8 = TRAY | BACKGROUND;

#[derive(Default)]
pub(super) struct Discovery {
    active: AtomicBool,
    pending: AtomicU8,
}

pub(super) struct Attempt<'a>(&'a Discovery);
impl Discovery {
    pub(super) const fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            pending: AtomicU8::new(BOTH),
        }
    }
    pub(super) fn begin(&self, targets: u8) -> Option<Attempt<'_>> {
        self.active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()?;
        self.pending.store(targets, Ordering::Release);
        Some(Attempt(self))
    }
    pub(super) fn found(&self, target: u8) {
        self.pending.fetch_and(!target, Ordering::AcqRel);
    }
    pub(super) fn ready(&self) -> bool {
        self.pending.load(Ordering::Acquire) == 0
    }
}
impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        self.0.active.store(false, Ordering::Release);
    }
}

// At most one new scan per missing target and lease. A busy subscription
// does not consume an attempt. Never spin up a worker on every timer tick.
#[derive(Default)]
pub(super) struct Retry(bool);
impl Retry {
    pub(super) fn missing(&mut self, start: impl FnOnce() -> bool) {
        if !self.0 {
            self.0 = start();
        }
    }
    pub(super) fn reset(&mut self) {
        self.0 = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_match_does_not_end_the_other_search() {
        for (first, last) in [(TRAY, BACKGROUND), (BACKGROUND, TRAY)] {
            let d = Discovery::new();
            let attempt = d.begin(BOTH).unwrap();
            d.found(first);
            d.found(first);
            assert!(!d.ready());
            assert!(d.begin(last).is_none());
            d.found(last);
            assert!(d.ready());
            drop(attempt);
            let _retry = d.begin(first).unwrap();
            d.found(last);
            assert!(!d.ready());
            d.found(first);
            assert!(d.ready());
        }
    }
    #[test]
    fn timeout_and_expired_target_allow_single_flight_recovery() {
        let d = Discovery::new();
        let timeout = d.begin(BOTH).unwrap();
        assert!(d.begin(BOTH).is_none());
        drop(timeout);
        let next = d.begin(BOTH).unwrap();
        d.found(BOTH);
        assert!(d.ready());
        let mut retry = Retry::default();
        retry.missing(|| d.begin(BOTH).is_some());
        drop(next);
        let mut count = 0;
        for _ in 0..50 {
            retry.missing(|| {
                let _lease = d.begin(BOTH).unwrap();
                assert!(!d.ready());
                count += 1;
                true
            });
        }
        assert_eq!(count, 1);
        retry.reset();
        retry.missing(|| {
            count += 1;
            true
        });
        assert_eq!(count, 2);
    }
}
