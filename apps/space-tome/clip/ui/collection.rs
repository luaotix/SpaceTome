//! Favorites, labels and phrase drafts. Window activation lives in window.rs.
use super::*;
impl State {
    pub(super) fn nav_count(&self) -> usize {
        self.history.page.labels.len() + layout::LABEL_START
    }
    pub(super) fn collect_to(&mut self, shelf: Shelf) {
        if self.batch.pending.is_some() {
            self.note("正在选择，请稍后再试");
            return;
        }
        let ids = self.ids();
        if !ids.is_empty() {
            self.update(Edit::Collect(ids, shelf));
        }
    }
    pub(super) fn badge_at(&self, index: usize) -> space_core::snippets::Badge {
        let (id, name, _) = &self.history.page.labels[index];
        view::wenxia::resolve(&self.history.badges, *id, index, name)
    }
    pub(super) fn fixed_label(&self, id: u32) -> bool {
        space_core::snippets::builtin(self.label_name(id)).is_some()
    }
    pub(super) fn label_name(&self, id: u32) -> &str {
        self.history
            .page
            .labels
            .iter()
            .find(|v| v.0 == id)
            .map_or("", |v| &v.1)
    }
    pub(super) fn draft(&mut self, edit: bool) {
        self.editor.draft_labels.clear();
        self.editor.label_page = 0;
        let mut id = 0;
        if edit {
            if !self.item().is_some_and(|e| e.manual) {
                return;
            }
            let Some((entry, _)) = self
                .history
                .detail
                .as_ref()
                .filter(|(e, _)| e.id == self.history.selected)
            else {
                if self.history.selected > 0 {
                    if super::super::preview(self.history.selected) {
                        self.history.pending_edit = self.history.selected;
                    } else {
                        self.note("剪藏繁忙，请稍后编辑");
                    }
                }
                return;
            };
            if entry.kind == Kind::Image || entry.body.is_empty() {
                self.note("该条目没有可编辑的文字");
                return;
            }
            if !entry.manual {
                return;
            }
            id = entry.id;
            self.editor.draft_labels = entry.labels.clone();
        }
        if let Shelf::Label(key) = self.history.query.shelf {
            if !self.editor.draft_labels.contains(&key) {
                self.editor.draft_labels.push(key);
            }
            self.editor.label_page = self
                .history
                .page
                .labels
                .iter()
                .position(|v| v.0 == key)
                .unwrap_or(0)
                / 6;
        }
        let text = if edit {
            self.history
                .detail
                .as_ref()
                .unwrap()
                .0
                .body
                .replace("\r\n", "\n")
                .replace('\n', "\r\n")
        } else {
            String::new()
        };
        self.prompt(Prompt::Phrase(id));
        unsafe {
            SetWindowTextW(self.controls.field, wide(&text).as_ptr());
            SendMessageW(self.controls.field, EM_SETSEL, 0, 0);
            SendMessageW(self.controls.field, EM_SETMODIFY, 0, 0);
        }
    }
    pub(super) fn save_dialog(&mut self, edit: Edit) {
        if !self.editor.writing {
            self.editor.writing = self.submit(Job::Update(edit, self.editor.badge));
            if self.editor.writing {
                unsafe {
                    EnableWindow(self.controls.field, 0);
                }
            }
        }
    }
    pub(super) fn finish_write(&mut self) {
        self.editor.writing = false;
        unsafe {
            EnableWindow(self.controls.field, 1);
        }
    }
    pub(super) fn saved(&mut self, id: i64) {
        let prompt = self.editor.prompt;
        self.finish_write();
        self.cancel();
        match prompt {
            Some(Prompt::Phrase(old)) => {
                let reset = old == 0
                    || !self.history.query.shelf.collection()
                    || !self.history.query.term.is_empty();
                let shelf = match self.history.query.shelf {
                    Shelf::Label(k) if self.editor.draft_labels.contains(&k) => Shelf::Label(k),
                    Shelf::Untagged if self.editor.draft_labels.is_empty() => Shelf::Untagged,
                    Shelf::Important if old != 0 => Shelf::Important,
                    _ => Shelf::Favorites,
                };
                self.history.detail = None;
                self.history.focus_saved = id;
                if reset || self.history.query.shelf != shelf {
                    self.shelf(shelf);
                } else {
                    self.refresh();
                }
                self.note("短语已保存");
            }
            Some(Prompt::CollectNew) => {
                self.clear_marks();
                self.refresh();
                self.note("已收藏到新分组");
            }
            Some(Prompt::Label(0)) => {
                self.shelf(Shelf::Label(id as u32));
                self.note("已新建文匣分组");
            }
            Some(Prompt::RemoveLabel(key)) if self.history.query.shelf == Shelf::Label(key) => {
                self.shelf(Shelf::Favorites)
            }
            Some(Prompt::Delete) => {
                self.clear_marks();
                self.history.selected = 0;
                self.history.detail = None;
                self.refresh();
            }
            _ => self.refresh(),
        }
    }
    pub(super) fn remove_text(&self) -> (&'static str, &'static str) {
        match self
            .batch
            .removal
            .as_ref()
            .map_or(&self.history.query.shelf, |r| &r.0)
        {
            Shelf::Slots => ("清空独立位置", "只清空关联位置，历史记录和文匣内容保留"),
            Shelf::Important => ("取消收藏", "保留文匣内容、分组和历史记录"),
            Shelf::Group(_) | Shelf::Label(_) => {
                ("移出当前分组", "仅移出此分组，保留历史记录和文匣内容")
            }
            Shelf::History => ("删除历史记录", "文匣、分组和独立位置中的内容会保留"),
            _ => (
                "移出文匣",
                "仅存在于文匣中的短语将被删除，历史和独立位置保留",
            ),
        }
    }
}
