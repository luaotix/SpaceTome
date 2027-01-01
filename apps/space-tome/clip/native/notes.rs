//! Coordinate just the shutdown of the same installation's clipboard owner.
//! After RichEdit renders delayed data, Windows can report a new sequence with
//! a null owner. The foreground window at that instant is often the wrong app.
use super::{name, pid, sequence, Duration, GetClipboardOwner, Instant, HWND};
use space_storage::install::Module;
use std::sync::Mutex;

use space_core::clip::NOTES_SOURCE;

#[derive(Clone, Copy)]
struct Exit {
    pid: u32,
    start: u32,
    end: Option<u32>,
    since: Instant,
}

static EXIT: Mutex<Option<Exit>> = Mutex::new(None);

impl Exit {
    fn superseded(self, number: u32, writer: u32) -> bool {
        // A new observed publisher ends the release even if the final message
        // is late or lost. A queued observation predating the start cannot.
        writer != 0 && writer != self.pid && number.wrapping_sub(self.start) < (1 << 31)
    }

    fn covers(self, number: u32, writer: u32) -> bool {
        // Do not block on a peer. An incomplete pair (crash, timeout) expires
        // passively. A completed pair only applies to its sequence range.
        let distance = number.wrapping_sub(self.start);
        (writer == 0 || writer == self.pid)
            && self.since.elapsed() < Duration::from_secs(3)
            && self.end.map_or(distance <= 64, |end| {
                distance <= end.wrapping_sub(self.start)
            })
    }
}

/// Synchronous only for the two small identity checks. No clipboard lock,
/// database work or callback to the closing window on the UI thread.
pub(crate) fn notes_exit(w: usize, window: HWND) -> bool {
    let Ok(first) = u32::try_from(w) else {
        return false;
    };
    let owner = unsafe { GetClipboardOwner() };
    let writer = pid(owner);
    let current = sequence();
    if window == 0 {
        let Ok(mut saved) = EXIT.lock() else {
            return false;
        };
        let Some(exit) = saved
            .as_mut()
            .filter(|r| r.start == first && r.end.is_none())
        else {
            return false;
        };
        if !exit.covers(current, writer) {
            *saved = None;
            return false;
        }
        exit.end = Some(current);
        return true;
    }
    if first == 0 || first != current || writer == 0 || writer != pid(window) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    if space_platform::process::image(writer).as_deref()
        != Some(&Module::SpaceNotes.companion(&exe))
        || crate::native::class(window) != space_protocol::window::SPACE_NOTES
        || sequence() != first
        || unsafe { GetClipboardOwner() } != owner
    {
        return false;
    }
    let Ok(mut saved) = EXIT.lock() else {
        return false;
    };
    *saved = Some(Exit {
        pid: writer,
        start: first,
        end: None,
        since: Instant::now(),
    });
    true
}

pub(super) fn publisher(origin: HWND, current: u32, previous: Option<u32>) -> Option<String> {
    let writer = pid(origin);
    let release = EXIT.lock().ok().and_then(|mut saved| {
        if saved.is_some_and(|r| r.superseded(current, writer)) {
            *saved = None;
        }
        *saved
    });
    if let Some(exit) = release.filter(|r| r.covers(current, writer)) {
        // A fast close may arrive before the first capture. Accept that final
        // copy, but do not replay it if this listener already saw the original.
        if previous.is_some_and(|seq| exit.covers(seq, exit.pid)) {
            return None;
        }
        return Some(NOTES_SOURCE.into());
    }
    Some(name(origin).unwrap_or_else(|| "未知来源".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_is_bounded_to_the_original_publisher_and_number_range() {
        let mut r = Exit {
            pid: 45,
            start: 101,
            end: None,
            since: Instant::now(),
        };
        assert!(r.covers(101, 45) && r.covers(102, 0));
        assert!(!r.covers(102, 777) && !r.covers(100, 45));
        assert!(!r.superseded(100, 777) && !r.superseded(103, 0));
        assert!(!r.superseded(103, 45) && r.superseded(104, 777));
        r.end = Some(104);
        assert!(r.covers(104, 0) && !r.covers(105, 0));
        r.start = u32::MAX;
        r.end = Some(2);
        assert!(r.covers(1, 0) && !r.covers(3, 0));
        assert!(r.superseded(1, 777));
        r.since -= Duration::from_secs(4);
        assert!(!r.covers(1, 0));
    }
}
