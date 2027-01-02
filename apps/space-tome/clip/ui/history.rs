//! Queries, paging, selection, and the delivery of worker results.
//! Never replace the foreground view with a reply for an old query or entry.
use super::state::History;
use super::*;

// Pick a target using the old page, then resolve it against the returned rows.
// Never infer intent from the new first row: it may have just been copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Keep,
    Newest,
    Last,
}

impl History {
    fn start_page(&mut self, offset: usize, select_last: bool) {
        self.position = None;
        self.query.offset = offset;
        self.select_last = select_last;
        self.row = 0;
        self.seek = None;
        self.selected = 0;
        self.detail = None;
        self.formats = Default::default();
        self.pending_edit = 0;
        self.load_failed = false;
        self.loaded = false;
        self.page.items.clear();
        self.thumbs.clear();
    }

    fn turn(&mut self, forward: bool) -> bool {
        let offset = self.query.offset;
        let next = if forward && offset + PAGE < self.page.total {
            offset + PAGE
        } else if !forward && offset != 0 {
            offset.saturating_sub(PAGE)
        } else {
            return false;
        };
        self.start_page(next, !forward);
        true
    }

    // An empty page still contains the exact total. If a deletion or
    // cleanup removed several pages, request just the last surviving one.
    // For zero matches the current reply is already the complete result.
    fn recover_empty_page(&mut self, total: usize) -> bool {
        let last = total.saturating_sub(1) / PAGE * PAGE;
        if self.query.offset <= last {
            return false;
        }
        self.start_page(last, total > 0);
        total > 0
    }

    fn focus_before_refresh(&mut self, can_follow: bool) -> Focus {
        if std::mem::take(&mut self.select_last) {
            Focus::Last
        } else if can_follow
            && self.focus_saved == 0
            && self.query.offset == 0
            && self.row == 0
            && self
                .page
                .items
                .first()
                .is_some_and(|e| e.id == self.selected)
        {
            Focus::Newest
        } else {
            Focus::Keep
        }
    }

    fn selected_index(&self) -> Option<usize> {
        self.page.items.iter().position(|e| e.id == self.selected)
    }

    fn reveal(&mut self, index: usize, rows: usize) {
        self.row = self.row.min(index).max((index + 1).saturating_sub(rows));
    }

    fn focus_after_refresh(&mut self, focus: Focus, rows: usize) -> i64 {
        if self.focus_saved > 0 {
            self.selected = std::mem::take(&mut self.focus_saved);
            if let Some(i) = self.selected_index() {
                self.reveal(i, rows);
            }
        }
        let bottom = self.page.items.len().saturating_sub(rows);
        self.row = self.row.min(bottom);
        let item = match focus {
            Focus::Last => {
                self.row = bottom;
                self.page.items.last()
            }
            Focus::Keep if self.selected_index().is_some() => return self.selected,
            // On removal, fall back to a card visible at the current scroll
            // position. Enter/Delete must not act on an unseen first row.
            Focus::Keep => self.page.items.get(self.row),
            Focus::Newest => self.page.items.first(),
        };
        item.map_or(0, |e| e.id)
    }
}

impl State {
    pub(super) fn refresh(&mut self) {
        if !super::super::request(self.history.query.clone()) {
            if !self.history.loaded {
                self.history.load_failed = true;
                self.layout();
            }
            self.note("剪藏正在处理其他内容，请稍后再试");
        }
    }
    pub(super) fn choose(&mut self, id: i64) {
        // A single mark has no batch bar. Never let Delete use a hidden
        // mark from another page while Enter acts on the visible focus.
        if self.batch.pending.is_none()
            && self.batch.marked.len() == 1
            && !self.batch.marked.contains(&id)
        {
            self.clear_marks();
        }
        if self.menu.as_ref().is_some_and(|m| m.item != id) {
            self.dismiss_menu();
        }
        if self.history.selected != id {
            if self.lens.id != 0 {
                self.close_preview();
            }
            self.history.detail = None;
            self.history.pending_edit = 0;
            self.history.formats = Default::default();
        }
        self.history.selected = id;
        self.layout();
    }

    fn begin_query(&mut self) {
        self.end_pointer(false);
        self.bar.reset(self.hwnd());
        self.close_preview();
        self.hits.clear();
        self.cards.begin_query();
        self.cards.expanded = 0;
        self.hot = None;
        self.clear_marks();
        self.history.start_page(0, false);
    }
    pub(super) fn reset(&mut self) {
        self.begin_query();
        self.cards.ready.clear();
        self.layout();
        self.refresh();
    }
    pub(super) fn search_now(&mut self) {
        self.controls.cancel_search();
        let term = read(self.controls.search);
        if let Some(p) = &mut self.picker {
            if p.term != term {
                p.search(term);
                self.hot = None;
                self.sync_picker();
            }
        } else if self.history.query.term != term {
            self.history.query.term = term;
            // EDIT already painted the character. Retire the old selection and
            // hits now, but avoid laying out an empty page on every repeat.
            // Listed/ListFailed lays out the actual result, including empty.
            self.begin_query();
            self.refresh();
        }
    }
    pub(super) fn shelf(&mut self, s: Shelf) {
        let nav = match &s {
            // A just-created group isn't in the old page yet. Start at
            // zero so Listed can reveal its real row even in a short window.
            Shelf::Label(k) => self
                .history
                .page
                .labels
                .iter()
                .position(|v| v.0 == *k)
                .map_or(0, |i| i + layout::LABEL_START),
            Shelf::Favorites => 9,
            Shelf::Important => 10,
            Shelf::Untagged => 11,
            Shelf::Slots => 5,
            _ => 0,
        };
        self.history.group_row = self
            .history
            .group_row
            .min(nav)
            .max((nav + 1).saturating_sub(self.group_rows()));
        if self.picker.is_some() {
            self.leave_picker();
            self.settings = false;
            if s == self.history.query.shelf {
                self.refresh();
                self.layout();
                return;
            }
        }
        self.history.query = Query {
            shelf: s,
            ..Default::default()
        };
        self.controls.set_query("");
        self.settings = false;
        self.reset();
    }
    pub(super) fn turn(&mut self, forward: bool) {
        if !self.history.loaded || self.batch.pending.is_some() {
            return;
        }
        if self.history.turn(forward) {
            if !self.multiple() {
                self.clear_marks();
            }
            self.batch.extend_page = false;
            self.close_preview();
            self.cards.reset(&[]);
            self.layout();
            self.refresh();
        }
    }
    /// Coalesce pending drag positions. At most one page request is in flight,
    /// even if the pointer traverses hundreds of pages before the first reply.
    pub(super) fn seek_history(&mut self, target: usize) {
        if self.history.seek.is_some() && !self.history.loaded && !self.history.load_failed {
            self.history.seek = Some(target);
            return;
        }
        let offset = target / PAGE * PAGE;
        if self.history.query.offset != offset {
            self.history.start_page(offset, false);
            self.history.seek = Some(target);
            self.history.focus_saved = 0;
            self.batch.extend_page = false;
            if !self.multiple() {
                self.clear_marks();
            }
            self.cards.reset(&[]);
            self.layout();
            self.refresh();
        } else {
            self.apply_seek(target);
        }
    }

    fn apply_seek(&mut self, target: usize) {
        let row = target
            .saturating_sub(self.history.query.offset)
            .min(self.last_row());
        let was = self.history.row;
        self.history.row = row;
        if !self.multiple()
            && !self
                .history
                .selected_index()
                .is_some_and(|i| (row..row + self.rows()).contains(&i))
        {
            let id = self.history.page.items.get(row).map_or(0, |e| e.id);
            self.choose(id);
        } else if was != row {
            self.hits.clear();
            self.request_card();
        }
    }
    pub(super) fn navigate(&mut self, step: isize, shift: bool) {
        self.flash_history();
        let i = self.history.selected_index().unwrap_or(0);
        let n = i
            .saturating_add_signed(step)
            .min(self.history.page.items.len().saturating_sub(1));
        if n == i {
            let anchor = if self.batch.anchor > 0 {
                self.batch.anchor
            } else {
                self.history.selected
            };
            let page = self.history.query.offset;
            self.turn(step > 0);
            if page != self.history.query.offset {
                if shift && anchor > 0 {
                    self.batch.anchor = anchor;
                    self.batch.extend_page = true;
                } else {
                    self.clear_marks();
                }
            }
            return;
        }
        if let Some(id) = self.history.page.items.get(n).map(|e| e.id) {
            self.select_key(id, false, shift);
            self.reveal_card(n);
            self.request_card();
        }
    }

    pub(super) fn receive(&mut self, event: Notice) {
        match event {
            Notice::Today(counts) => self.history.today = Some(counts),
            Notice::Returned(target) => self.returned(target),
            Notice::Insert(token, selection, text) => self.complete_insert(token, selection, text),
            Notice::Selected(q, seq, ids) if self.history.query == q => {
                self.accept_selection(seq, ids)
            }
            Notice::Saved(id) => self.saved(id),
            Notice::SaveFailed(e) => {
                self.finish_write();
                self.note(e);
            }
            Notice::Exported(result) => self.note(&result.summary()),
            Notice::Tools(tab, data) => {
                if let Some(p) = self.picker.as_mut().filter(|p| p.tab == tab) {
                    p.accept(data);
                    if let Some(error) = p.error {
                        self.note(error);
                    }
                    self.sync_picker();
                }
            }
            // History updates can refresh sidebar counts but must never
            // overwrite the search term or selected glyph.
            Notice::Listed(q, page, _, badges)
                if self.picker.is_some() && q == self.history.query =>
            {
                self.history.badges = badges;
                self.restore_position(&page);
                self.cards.reset(&page.items);
                self.history.thumbs.clear();
                self.history.loaded = true;
                self.history.page = page;
                self.history.load_failed = false;
                self.history.group_row = self
                    .history
                    .group_row
                    .min(self.nav_count().saturating_sub(self.group_rows()));
            }
            Notice::ListFailed(q) if self.picker.is_some() && q == self.history.query => {
                self.history.load_failed = true
            }
            Notice::Card(id, ticket, image, doc) if self.cards.waiting == Some((id, ticket)) => {
                self.cards.waiting = None;
                self.cards.ready.insert(id, (image, doc));
                self.cards.flows.remove(&id);
                self.reflow();
            }
            Notice::Detail(..) if self.picker.is_some() => {}
            Notice::ListFailed(q) if q == self.history.query => {
                self.end_pointer(false);
                self.history.seek = None;
                self.bar.reset(self.hwnd());
                self.history.loaded = false;
                self.clear_marks();
                self.history.load_failed = true;
                self.close_preview();
                self.cards.reset(&[]);
                self.history.page = Page::default();
                self.history.thumbs.clear();
                self.history.row = 0;
                self.choose(0);
            }
            Notice::Listed(q, page, thumbs, badges) if q == self.history.query => {
                self.history.badges = badges;
                let seek = self
                    .history
                    .seek
                    .take()
                    .filter(|_| page.total > 0)
                    .map(|t| t.min(page.total - 1));
                if let Some(target) = seek.filter(|t| t / PAGE * PAGE != q.offset) {
                    self.history.page.total = page.total;
                    self.seek_history(target);
                    return;
                }
                if page.items.is_empty() {
                    self.clear_marks();
                    self.close_preview();
                    if self.history.recover_empty_page(page.total) {
                        self.cards.reset(&[]);
                        self.layout();
                        self.refresh();
                        return;
                    }
                }
                self.history.loaded = true;
                self.history.load_failed = false;
                let can_follow = !self.settings
                    && !self.lens.manual
                    && self.menu.is_none()
                    && !self.gestures()
                    && self.editor.prompt.is_none()
                    && self.batch.marked.is_empty();
                let focus = self.history.focus_before_refresh(can_follow);
                self.restore_position(&page);
                self.cards.reset(&page.items);
                self.hot = None;
                self.history.page = page;
                self.history.thumbs = thumbs;
                self.reflow();
                if let Shelf::Label(key) = q.shelf {
                    if let Some(i) = self.history.page.labels.iter().position(|v| v.0 == key) {
                        if self.history.group_row == 0
                            && i + layout::LABEL_START >= self.group_rows()
                        {
                            self.history.group_row =
                                i + layout::LABEL_START + 1 - self.group_rows();
                        }
                    } else if !self.history.page.import_failed {
                        self.shelf(Shelf::Favorites);
                        self.note("分组已移除，已返回文匣");
                        return;
                    }
                }
                self.history.group_row = self
                    .history
                    .group_row
                    .min(self.nav_count().saturating_sub(self.group_rows()));
                if let Some(target) = seek {
                    self.apply_seek(target);
                    self.invalidate();
                    return;
                }
                let saved = self.history.focus_saved != 0;
                let id = self.history.focus_after_refresh(focus, self.rows());
                if focus == Focus::Last {
                    self.history.row = self.last_row();
                }
                if saved {
                    if let Some(index) = self.history.page.items.iter().position(|e| e.id == id) {
                        self.reveal_card(index);
                    }
                }
                if std::mem::take(&mut self.batch.extend_page) && id > 0 {
                    self.select_key(id, false, true);
                } else {
                    self.choose(id);
                }
                if self.lifting() {
                    self.arm_edge_scroll(true);
                }
            }
            Notice::Detail(e, p, doc, animation)
                if self.lens.id == e.id || self.history.pending_edit == e.id =>
            {
                let id = e.id;
                self.lens.playback.source = animation;
                self.history.detail = Some((e, p));
                self.history.formats = doc;
                if self.history.pending_edit == id {
                    self.history.pending_edit = 0;
                    if self.history.selected == id && self.list_view() {
                        self.draft(true);
                    }
                } else {
                    self.show_preview();
                }
            }
            Notice::Promoted { from, to } => {
                if self.list_view()
                    && self.history.query.shelf == Shelf::History
                    && self.history.selected == from
                    && !self.multiple()
                    && !self.gestures()
                    && self.menu.is_none()
                {
                    // Keep filters and the selected identity even across pages.
                    self.begin_query();
                    self.history.focus_saved = to;
                    self.layout();
                }
                self.refresh();
            }
            Notice::Reordered(view, first, position) => {
                if self.list_view()
                    && self.history.query == view
                    && !self.gestures()
                    && self.menu.is_none()
                {
                    self.close_preview();
                    let offset = position / PAGE * PAGE;
                    if self.history.query.offset != offset {
                        self.history.start_page(offset, false);
                        self.cards.reset(&[]);
                        self.layout();
                    }
                    self.history.focus_saved = first;
                }
                self.refresh();
            }
            Notice::Storage(data)
                if self.information() && self.prefs.section == Section::Storage =>
            {
                self.prefs.loading = false;
                self.prefs.storage = data;
                if std::mem::take(&mut self.prefs.dirty) {
                    self.refresh_storage();
                }
                self.prefs.offset = self.prefs.offset.min(self.info_limit());
                self.hits.clear();
            }
            Notice::StorageChanged => self.refresh_storage(),
            Notice::Changed => {
                self.refresh_storage();
                self.refresh()
            }
            Notice::Error(msg) => {
                self.cards.waiting = None;
                self.history.pending_edit = 0;
                if self.history.detail.is_none() {
                    self.close_preview()
                }
                self.batch.pending = None;
                self.note(msg);
            }
            Notice::Status(msg) => self.note(msg),
            _ => {}
        }
        self.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entries(ids: &[i64]) -> Vec<Entry> {
        ids.iter()
            .map(|&id| Entry {
                id,
                ..Entry::default()
            })
            .collect()
    }

    #[test]
    fn refresh_only_follows_the_first_row_when_idle() {
        let mut h = History::default();
        h.page.items = entries(&[7, 6, 5]);
        h.selected = 7;
        let idle = h.focus_before_refresh(true);
        let editing = h.focus_before_refresh(false);
        h.page.items = entries(&[8, 7, 6, 5]);
        assert_eq!(h.focus_after_refresh(idle, 3), 8);
        assert_eq!(h.focus_after_refresh(editing, 3), 7);
        h.selected = 6;
        assert_eq!(h.focus_before_refresh(true), Focus::Keep);
        h.selected = 8;
        h.row = 1;
        assert_eq!(h.focus_before_refresh(true), Focus::Keep);
    }

    #[test]
    fn saved_rows_are_revealed_and_missing_items_fall_back_to_the_first() {
        let mut h = History::default();
        h.page.items = entries(&[8, 7, 6, 5, 4, 3]);
        h.selected = 8;
        h.focus_saved = 4;
        let focus = h.focus_before_refresh(true);
        assert_eq!(h.focus_after_refresh(focus, 3), 4);
        assert_eq!((h.focus_saved, h.row), (0, 2));
        h.page.items = entries(&[6, 5]);
        assert_eq!(h.focus_after_refresh(Focus::Keep, 3), 6);
        assert_eq!(h.row, 0);
        h.page.items.clear();
        assert_eq!(h.focus_after_refresh(Focus::Keep, 3), 0);
    }

    #[test]
    fn removal_never_selects_a_row_above_the_viewport() {
        let mut h = History::default();
        h.page.items = entries(&[10, 9, 8, 7, 6, 5]);
        h.selected = 4;
        h.row = 5;
        assert_eq!(h.focus_after_refresh(Focus::Keep, 2), 6);
        assert_eq!(h.row, 4);
        h.selected = 0;
        assert_eq!(h.focus_after_refresh(Focus::Keep, 2), 6);
    }
    #[test]
    fn empty_pages_jump_to_the_last_valid_offset_or_finish_on_zero_matches() {
        let mut h = History::default();
        h.query.term = "小记".into();
        for (total, offset) in [
            (0, 0),
            (1, 0),
            (PAGE, 0),
            (PAGE + 1, PAGE),
            (2 * PAGE, PAGE),
        ] {
            h.query.offset = 8 * PAGE;
            h.loaded = true;
            h.page.items = entries(&[3, 2, 1]);
            h.selected = 3;
            assert_eq!(h.recover_empty_page(total), total != 0);
            assert_eq!(h.query.offset, offset);
            assert_eq!(h.query.term, "小记");
            assert!(h.page.items.is_empty() && !h.loaded);
            assert_eq!(h.selected, 0);
            assert!(!h.recover_empty_page(total));
        }
    }

    #[test]
    fn turning_back_selects_the_last_row_once_and_preserves_search() {
        let mut h = History::default();
        h.query.term = "小记".to_owned();
        h.page.total = PAGE + 1;
        h.page.items = entries(&[6, 5, 4]);
        h.selected = 5;
        assert!(!h.turn(false));
        assert_eq!(h.selected, 5);
        assert!(h.turn(true));
        assert_eq!(h.query.offset, PAGE);
        assert!(h.page.items.is_empty());
        assert!(!h.turn(true));
        assert!(h.turn(false));
        assert_eq!(h.query.term, "小记");
        let intent = h.focus_before_refresh(true);
        h.page.items = entries(&[6, 5, 4, 3]);
        assert_eq!(h.focus_after_refresh(intent, 2), 3);
        assert_eq!(h.row, 2);
        assert_eq!(h.focus_before_refresh(true), Focus::Keep);
    }
}
