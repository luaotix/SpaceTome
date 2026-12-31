//! A short-lived navigation bookmark. No tiles, raw formats, pending actions,
//! paste destinations, edit buffers or selections of multiple items.
use super::*;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
fn eligible(destination: Op, last_tool: Option<Tab>, hidden_for: Duration) -> bool {
    hidden_for < WINDOW
        && match destination {
            Op::History | Op::Prefs | Op::Section(_) => true,
            Op::Tools(tab) => last_tool == Some(tab),
            _ => false,
        }
}

pub(super) struct Bookmark {
    at: Instant,
    query: Query,
    list: ListPosition,
    picker: Option<GlyphPosition>,
    section: Option<(Section, usize)>,
}

pub(super) struct ListPosition {
    row: usize,
    top: Option<i64>,
    nav: usize,
    selected: i64,
    expanded: i64,
}

struct GlyphPosition {
    tab: Tab,
    group: usize,
    term: String,
    nav: usize,
    start: usize,
    selected: usize,
}

impl State {
    pub(super) fn remember(&mut self) {
        if !visible() {
            return;
        }
        self.bookmark = None;
        if !crate::clip::settings().resume {
            return;
        }
        let mut query = self.history.query.clone();
        let mut list = ListPosition {
            nav: self.history.group_row,
            row: self.history.row,
            top: self.history.page.items.get(self.history.row).map(|e| e.id),
            selected: self.history.selected,
            expanded: self.cards.expanded,
        };
        // An ordinary history at the very top should follow a new copy.
        if query == Query::default()
            && list.row == 0
            && list.expanded == 0
            && self
                .history
                .page
                .items
                .first()
                .is_some_and(|e| e.id == list.selected)
        {
            list.selected = 0;
            list.top = None;
        }
        // Include a just-typed search even before the debounce fires. Never
        // start a query merely to close the window.
        let term = read(self.controls.search);
        let picker = if let Some(p) = &self.picker {
            let same = p.term == term && p.variants.is_none();
            Some(GlyphPosition {
                tab: p.tab,
                group: p.group,
                nav: p.nav,
                term,
                start: if same { p.start } else { 0 },
                selected: if same { p.selected } else { 0 },
            })
        } else {
            if query.term != term {
                query.term = term;
                query.offset = 0;
                list.row = 0;
                list.top = None;
                list.expanded = 0;
                list.selected = 0;
            }
            None
        };
        self.bookmark = Some(Bookmark {
            at: Instant::now(),
            query,
            list,
            picker,
            section: self
                .settings
                .then_some((self.prefs.section, self.prefs.slot_page)),
        });
    }

    pub(super) fn resume(&mut self, destination: Op) -> bool {
        let Some(b) = self.bookmark.take() else {
            return false;
        };
        if visible()
            || !eligible(
                destination,
                b.picker.as_ref().map(|p| p.tab),
                b.at.elapsed(),
            )
            || !crate::clip::settings().resume
        {
            return false;
        }
        self.history.query = b.query;
        self.history.position = Some(b.list);
        self.history.select_last = false;
        self.history.focus_saved = 0;
        self.controls.set_query(&self.history.query.term);
        if let Some(mark) = b.picker {
            self.open_picker(mark.tab);
            if let Some(p) = self.picker.as_mut() {
                p.group = mark.group.min(p.groups().saturating_sub(1));
                p.nav = mark.nav;
                p.search(mark.term);
                p.start = mark.start;
                p.selected = if p.group == 0 && !p.searching() && p.pending {
                    mark.selected
                } else {
                    mark.selected.min(p.results.len().saturating_sub(1))
                };
                self.controls.set_query(&p.term);
            }
        }
        if destination == Op::History {
            if let Some((section, page)) = b.section {
                self.open_settings(section);
                self.prefs.slot_page = page;
            }
        } else if matches!(destination, Op::Prefs | Op::Section(_)) {
            // A direct settings command selects its own section. Esc still
            // returns to the same underlying list or character search.
            self.run(destination);
        }
        self.layout();
        self.refresh();
        true
    }

    pub(super) fn restore_position(&mut self, page: &Page) {
        let Some(p) = self.history.position.take() else {
            return;
        };
        self.history.group_row = p.nav;
        self.cards.expanded = p.expanded;
        // New copies can shift several rows. Restore the card that was at
        // the top, even after scrolling independently of the selection.
        let top = p
            .top
            .and_then(|id| page.items.iter().position(|e| e.id == id));
        let found = page.items.iter().any(|e| e.id == p.selected);
        self.history.row = top.unwrap_or(if found { p.row } else { 0 });
        self.history.selected = if found {
            p.selected
        } else {
            page.items.get(self.history.row).map_or(0, |e| e.id)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_and_settings_can_return_to_the_previous_page_for_one_minute() {
        for op in [Op::History, Op::Prefs, Op::Section(Section::Keys)] {
            assert!(eligible(op, None, Duration::from_millis(59_999)));
            assert!(!eligible(op, None, Duration::from_secs(60)));
        }
        for tab in [Tab::Emoji, Tab::Symbols, Tab::Kaomoji] {
            for last in [Tab::Emoji, Tab::Symbols, Tab::Kaomoji] {
                assert_eq!(
                    eligible(Op::Tools(tab), Some(last), Duration::ZERO),
                    tab == last
                );
            }
            assert!(!eligible(Op::Tools(tab), Some(tab), WINDOW));
        }
        for op in [
            Op::Favorites,
            Op::Label(42),
            Op::Important,
            Op::NewPhrase,
            Op::Tools(Tab::Symbols),
            Op::Tools(Tab::Kaomoji),
            Op::Tools(Tab::Emoji),
        ] {
            assert!(!eligible(op, None, Duration::ZERO));
        }
    }
}
