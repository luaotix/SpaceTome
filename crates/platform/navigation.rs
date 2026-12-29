//! Local back/forward buttons. A window owns its history, never a global hook.
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Back,
    Forward,
}

/// Consume down (including the second down of a double-click) so DefWindowProc
/// cannot synthesize a second browser command. Navigate once, on release.
/// Browser commands carry their device flags in the top four bits.
pub fn handle(msg: u32, wp: usize, lp: isize, go: impl FnOnce(Direction)) -> bool {
    let number = match msg {
        WM_XBUTTONDOWN | WM_NCXBUTTONDOWN | WM_XBUTTONDBLCLK | WM_NCXBUTTONDBLCLK => {
            return matches!((wp >> 16) as u16, 1 | 2);
        }
        WM_XBUTTONUP | WM_NCXBUTTONUP => (wp >> 16) as u16,
        WM_APPCOMMAND => (lp >> 16) as u16 & 0xfff,
        _ => return false,
    };
    match number {
        1 => go(Direction::Back),
        2 => go(Direction::Forward),
        _ => return false,
    }
    true
}

/// Only store positions the user actually visited. Capturing the current
/// position on departure also picks up any selection or scroll changes.
pub struct History<T> {
    back: Vec<T>,
    forward: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            back: vec![],
            forward: vec![],
        }
    }
}

const LIMIT: usize = 64;
impl<T> History<T> {
    pub fn clear(&mut self) {
        self.back.clear();
        self.forward.clear();
    }

    pub fn branch(&mut self) {
        self.forward.clear();
    }

    pub fn visit(&mut self, previous: T) {
        self.branch();
        if self.back.len() == LIMIT {
            self.back.remove(0);
        }
        self.back.push(previous);
    }

    pub fn travel(&mut self, direction: Direction, current: T) -> Option<T> {
        self.travel_if(direction, current, |_, _| true)
    }

    /// An open tab, tag or plan may have disappeared since a visit.
    pub fn travel_if(
        &mut self,
        direction: Direction,
        current: T,
        valid: impl Fn(&T, &T) -> bool,
    ) -> Option<T> {
        let (from, to) = match direction {
            Direction::Back => (&mut self.back, &mut self.forward),
            Direction::Forward => (&mut self.forward, &mut self.back),
        };
        let target =
            std::iter::from_fn(|| from.pop()).find(|candidate| valid(candidate, &current))?;
        to.push(current);
        Some(target)
    }

    /// The view's own Back or Esc may jump straight to a parent, skipping
    /// several visited siblings. Keep that path available to Forward.
    pub fn returned(&mut self, previous: T, here: impl Fn(&T) -> bool) {
        if let Some(i) = self.back.iter().rposition(here) {
            self.forward.push(previous);
            self.forward.extend(self.back.drain(i + 1..).rev());
            self.back.pop();
        } else {
            self.visit(previous);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::*;

    #[test]
    fn release_only_and_browser_command_device_flags() {
        let mut log = vec![];
        for (msg, wp, lp) in [
            (WM_XBUTTONDOWN, 1 << 16 | 0x20, 0),
            (WM_XBUTTONUP, 1 << 16, 0),
            (WM_XBUTTONDBLCLK, 1 << 16, 0),
            (WM_XBUTTONUP, 1 << 16, 0),
            (WM_NCXBUTTONDOWN, 2 << 16 | 2, 0),
            (WM_NCXBUTTONUP, 2 << 16 | 2, 0),
            (WM_APPCOMMAND, 123, (0x8001u32 << 16) as i32 as isize),
            (WM_APPCOMMAND, 123, 2 << 16),
        ] {
            assert!(handle(msg, wp, lp, |direction| log.push(direction)));
        }
        for (msg, wp, lp) in [
            (WM_XBUTTONUP, 3 << 16, 0),
            (WM_MOUSEWHEEL, 1 << 16, 0),
            (WM_APPCOMMAND, 0, 9 << 16),
        ] {
            assert!(!handle(msg, wp, lp, |d| log.push(d)));
        }
        assert_eq!(log, [Back, Back, Forward, Back, Forward]);
    }

    #[test]
    fn skip_removed_or_already_visible_destinations() {
        let mut h = History::default();
        for id in [0, 1, 2, 3] {
            h.visit(id);
        }
        // Closing tab 3 returned to tab 2. Skip both entries in one step.
        assert_eq!(
            h.travel_if(Back, 2, |v, here| *v != 3 && v != here),
            Some(1)
        );
        assert_eq!(h.travel(Forward, 1), Some(2));
        assert_eq!(h.travel(Forward, 2), None);
    }

    #[test]
    fn bounded_branching_and_return_to_parent() {
        let mut h = History::default();
        assert_eq!(h.travel(Back, 0), None);
        for i in 0..=LIMIT {
            h.visit(i);
        }
        assert_eq!(h.back.len(), LIMIT);
        h.returned(LIMIT + 1, |&v| v == LIMIT - 2);
        assert_eq!(h.travel(Forward, LIMIT - 2), Some(LIMIT - 1));
        assert_eq!(h.travel(Forward, LIMIT - 1), Some(LIMIT));
        assert_eq!(h.travel(Forward, LIMIT), Some(LIMIT + 1));
        assert_eq!(h.travel(Forward, LIMIT + 1), None);
        assert_eq!(h.travel(Back, LIMIT + 1), Some(LIMIT));
        h.visit(LIMIT);
        assert_eq!(h.travel(Forward, 90), None);
        assert_eq!(h.travel(Back, 90), Some(LIMIT));
        h.clear();
        assert_eq!(h.travel(Back, 0), None);
        assert_eq!(h.travel(Forward, 0), None);
    }
}
