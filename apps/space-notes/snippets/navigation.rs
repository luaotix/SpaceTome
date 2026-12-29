//! Tag order can change while browsing. Use the library's stable IDs instead
//! of replaying a click on a sidebar row or a snippet.
use super::*;
use space_platform::navigation::Direction;

#[derive(PartialEq)]
enum Category {
    System(usize),
    User(u32),
}
impl Category {
    fn tab(&self, lib: &Library) -> Option<usize> {
        match self {
            Self::System(tab) => Some(*tab),
            Self::User(id) => lib.tab_for(*id),
        }
    }
}

pub(super) struct Location {
    category: Category,
    input: String,
    settings: bool,
    scroll: i32,
    side: i32,
    help: i32,
    selected: usize,
    revision: usize,
}

impl View {
    fn location(&self) -> Location {
        let category = if self.tab < SYSTEM.len() {
            Category::System(self.tab)
        } else {
            Category::User(self.lib.tag_ids[self.tab - SYSTEM.len()])
        };
        Location {
            category,
            input: self.flow.input.clone(),
            settings: self.settings,
            scroll: self.scroll,
            side: self.side,
            help: self.flow.help,
            selected: self.selected,
            revision: self.flow.revision,
        }
    }

    pub(super) unsafe fn switch(&mut self, tab: usize) {
        if self.edit.is_some() || tab >= SYSTEM.len() + self.lib.tags.len() {
            return;
        }
        if tab != self.tab || !self.query.is_empty() {
            self.flow.visits.visit(self.location());
        }
        self.show_tab(tab, String::new());
    }

    pub(super) unsafe fn settings(&mut self, open: bool) {
        if self.settings != open {
            let from = self.location();
            if open {
                self.flow.visits.visit(from);
            } else {
                let tab = self.tab;
                let lib = &self.lib;
                self.flow
                    .visits
                    .returned(from, |at| !at.settings && at.category.tab(lib) == Some(tab));
            }
        }
        self.show_settings(open);
    }

    pub(super) unsafe fn refine(&mut self) {
        let input = caption(self.search);
        // EN_CHANGE is posted asynchronously, including while restoring a view.
        if input == self.flow.input {
            return;
        }
        if self.query.is_empty() != input.trim().is_empty() {
            self.flow.visits.visit(self.location());
        } else {
            self.flow.visits.branch();
        }
        self.filter(input);
    }

    pub(super) unsafe fn travel(&mut self, direction: Direction) {
        if self.edit.is_some()
            || self.tag_edit.is_some()
            || self.flow.modal
            || self.flow.prompt.is_some()
            || self.flow.capture.target.is_some()
            || self.flow.capture.reset
            || self.flow.reorder.is_some()
            || self.flow.split.is_some()
            || self.flow.bars.drag.is_some()
            || GetCapture() != 0
            || COMPOSING.with(|slot| slot.get() != 0)
            || !shown(self.h)
        {
            return;
        }
        // A button can arrive immediately after a keystroke, before REFRESH.
        self.refine();
        let current = self.location();
        let lib = &self.lib;
        let Some(at) = self.flow.visits.travel_if(direction, current, |v, here| {
            v.category.tab(lib).is_some()
                && (v.category != here.category
                    || v.input != here.input
                    || v.settings != here.settings)
        }) else {
            return;
        };
        let Some(tab) = at.category.tab(lib) else {
            return;
        };
        self.show_tab(tab, at.input);
        self.side = at.side;
        self.scroll = at.scroll;
        if self.flow.revision == at.revision && at.selected < self.visible().len() {
            self.selected = at.selected;
        }
        self.flow.wheel = Default::default();
        self.show_settings(at.settings);
        self.flow.help = at.help;
    }
}
