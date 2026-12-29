//! Navigate only live tabs and read-only views. RichEdit retains ownership
//! of text, selections and undo. A closed tab is never reopened by a button.
use super::*;
use space_platform::navigation::Direction;

#[derive(Clone, Copy)]
pub(super) struct Location {
    id: u64,
    help: bool,
    find: bool,
    scroll: i32,
}
impl Location {
    fn same(&self, other: &Self) -> bool {
        (self.id, self.help, self.find) == (other.id, other.help, other.find)
    }
}

impl App {
    pub(super) fn location(&self) -> Location {
        Location {
            id: self.session.tab().id,
            help: self.helping,
            find: self.searching,
            scroll: self.guide.scroll,
        }
    }
    pub(super) fn track_view(&mut self, from: Location, returning: bool) {
        let here = self.location();
        if from.same(&here) {
            return;
        }
        if returning {
            self.visits.returned(from, |v| v.same(&here));
        } else {
            self.visits.visit(from);
        }
    }
    pub(super) unsafe fn switch_tab(&mut self, index: usize) -> bool {
        let before = self.location();
        if !self.select_tab(index) {
            return false;
        }
        self.track_view(before, before.help && before.id == self.session.tab().id);
        true
    }
    pub(super) unsafe fn travel(&mut self, direction: Direction) {
        if self.ime
            || self.menu_open
            || self.moving.is_some()
            || self.scroll.drag.is_some()
            || self.pressed.is_some()
            || GetCapture() != 0
            || IsWindowEnabled(self.h) == 0
            || !shown(self.h)
        {
            return;
        }
        let here = self.location();
        let tabs = &self.session.tabs;
        let Some(to) = self.visits.travel_if(direction, here, |v, here| {
            !here.same(v) && tabs.iter().any(|t| t.id == v.id)
        }) else {
            return;
        };
        let Some(index) = tabs.iter().position(|t| t.id == to.id) else {
            return;
        };
        self.hide_tip();
        self.searching = to.find;
        if !self.searching {
            self.hit = None;
            self.matches.clear();
        }
        // All tab files are already open. Use the same layout and focus path
        // as a tab click, without dispatching a close, save or editing command.
        if self.select_tab(index) && to.help {
            self.helping = true;
            self.guide.scroll = to.scroll;
            self.layout();
            self.focus();
        }
    }
}
