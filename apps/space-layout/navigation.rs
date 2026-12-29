//! View navigation only. Never replay a plan, apply a trial, answer a
//! live window picker, or persist changes while following a visit.
use super::*;
use adjust::Draft;
use space_platform::navigation::Direction;

pub(super) struct Location {
    page: Page,
    scheme: Option<String>,
    row: Option<String>,
    scroll: [i32; 2],
    revision: Option<usize>,
    replacing: Option<usize>,
    checked: Vec<Window>,
    draft: Option<Box<Draft>>,
}

impl Location {
    fn same_page(&self, other: &Self) -> bool {
        self.page == other.page && self.scheme == other.scheme && self.row == other.row
    }
    fn index(&self, lib: &Library) -> Option<usize> {
        let Some(id) = &self.scheme else {
            return lib.items.is_empty().then_some(0);
        };
        let i = lib.items.iter().position(|p| &p.id == id)?;
        let plan = &lib.items[i];
        if self.revision.is_some_and(|key| key != plan.fingerprint()) {
            return None;
        }
        Some(i)
    }
}

pub(super) unsafe fn composing(h: HWND) -> bool {
    use windows_sys::Win32::UI::Input::Ime::*;
    let focus = GetFocus();
    if IsChild(h, focus) == 0 {
        return false;
    }
    let ime = ImmGetContext(focus);
    if ime == 0 {
        return false;
    }
    let active = ImmGetCompositionStringW(ime, GCS_COMPSTR, std::ptr::null_mut(), 0) > 0;
    ImmReleaseContext(focus, ime);
    active
}

impl App {
    pub(super) unsafe fn location(&self, preserve: bool) -> Option<Location> {
        if self.pending.is_some()
            || self.restore.is_some()
            || self.quitting
            || self.state.naming().is_some()
            || self.state.prompt().is_some()
            || matches!(self.state.page, Page::Pick | Page::Problems)
            || self.edit.as_ref().is_some_and(|ed| ed.trying_window())
        {
            return None;
        }
        let plan = self.lib.items.get(self.state.index);
        let row = self
            .state
            .row
            .and_then(|j| plan?.entries.get(j))
            .map(|e| e.id.clone());
        let editing = matches!(self.state.page, Page::Edit | Page::Add);
        let draft = self
            .edit
            .as_ref()
            .filter(|_| preserve && self.state.page == Page::Edit)
            .map(|ed| {
                Box::new(Draft {
                    entry: ed.entry.clone(),
                    work: ed.work,
                    screen: ed.screen.clone(),
                    fields: std::array::from_fn(|i| {
                        title(GetDlgItem(self.ui.h, (WIDTH + i) as i32))
                    }),
                })
            });
        let checked = if preserve && self.state.page == Page::Add {
            self.list
                .picked
                .iter()
                .map(|&i| self.list.windows[i].clone())
                .collect()
        } else {
            Vec::new()
        };
        Some(Location {
            page: self.state.page,
            scheme: plan.map(|p| p.id.clone()),
            row,
            scroll: [
                self.state.layout.scroll[0].at,
                self.state.layout.scroll[1].at,
            ],
            revision: plan.filter(|_| editing).map(Scheme::fingerprint),
            replacing: self.list.replacing,
            checked,
            draft,
        })
    }
    pub(super) unsafe fn arrived(&mut self, from: Location, returning: bool) {
        let Some(here) = self.location(false) else {
            return;
        };
        if here.same_page(&from) {
            return;
        }
        if returning {
            self.visits
                .returned(from, |v| v.page == here.page && v.scheme == here.scheme);
        } else {
            self.visits.visit(from);
        }
    }
    pub(super) unsafe fn travel(&mut self, direction: Direction) {
        if self.state.menu().is_some()
            || self.state.press.is_some()
            || GetCapture() != 0
            || IsWindowVisible(self.ui.h) == 0
            || IsIconic(self.ui.h) != 0
            || composing(self.ui.h)
        {
            return;
        }
        let Some(here) = self.location(true) else {
            return;
        };
        let lib = &self.lib;
        let Some(to) = self.visits.travel_if(direction, here, |v, current| {
            !current.same_page(v) && v.index(lib).is_some()
        }) else {
            return;
        };
        let Some(i) = to.index(lib) else {
            return;
        };
        let row = to
            .row
            .and_then(|id| lib.items.get(i)?.entries.iter().position(|e| e.id == id));
        self.ui.dismiss_hint();
        self.state.hover = None;
        self.state.point = (-1, -1);
        self.select(i, row);
        self.state.reveal = false;
        self.state.layout.scroll[0].at = to.scroll[0];
        self.state.layout.scroll[1].at = to.scroll[1];
        match to.page {
            Page::Rules => self.state.page = Page::Rules,
            Page::Add => {
                self.list = selection::WindowList::new(to.replacing);
                self.list.windows = to.checked;
                self.list.picked = (0..self.list.windows.len()).collect();
                // Re-enumerate and revalidate window identities even if the
                // previous selection looks unchanged.
                self.refresh_list();
                self.state.page = Page::Add;
            }
            Page::Edit => {
                let Some(j) = row else {
                    return;
                };
                self.begin_edit(j, to.draft);
            }
            _ => {}
        }
    }
}
