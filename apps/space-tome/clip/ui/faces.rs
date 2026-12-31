//! Kaomoji management shares the picker commands and the in-window editor.
use super::*;
use crate::clip::catalog::Choice;

impl Picker {
    pub fn face_group(&self) -> usize {
        self.active()
            .and_then(|choice| self.glyph(choice))
            .map_or_else(|| self.group.saturating_sub(1), |g| g.category)
    }
}
impl State {
    pub(super) fn face_prompt(&mut self, action: Manage) {
        self.search_now();
        let Some(p) = self.picker.as_ref().filter(|p| p.book.is_some()) else {
            return;
        };
        if action == Manage::Delete && p.active().is_none() {
            self.note("请先选择要删除的颜文字");
            return;
        }
        if matches!(action, Manage::Add | Manage::Rename) && p.group == 0 && p.active().is_none() {
            self.note("请先在左侧选择分组");
            return;
        }
        // Freeze the displayed target even if a previous copy finishes
        // updating Recently Used while confirmation is on screen.
        self.prompt(Prompt::Face(action, p.face_group(), p.active()));
    }

    pub(super) fn save_face(
        &mut self,
        action: Manage,
        group: usize,
        selected: Option<Choice>,
        input: &str,
    ) {
        let Some(p) = self.picker.as_ref() else {
            return;
        };
        let Some(book) = p.book.as_ref() else { return };
        let value = if action == Manage::Delete {
            selected.and_then(|c| p.value(c)).unwrap_or_default()
        } else {
            input
        };
        let removed = (action == Manage::Delete).then(|| value.to_owned());
        let old = p.selected;
        let (book, index) = match book.edited(action, group, value) {
            Ok(pair) => pair,
            Err(e) => {
                self.note(e);
                return;
            }
        };
        let mut prefs = super::super::settings();
        prefs.kaomoji = match book.encoded() {
            Ok(data) => Some(data),
            Err(e) => {
                self.note(e);
                return;
            }
        };
        if !self.apply(prefs) {
            return;
        }
        self.cancel();
        let grid = Grid::new(
            Tab::Kaomoji,
            self.sides().0,
            self.w,
            self.h,
            self.category_width,
        );
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        p.set_book(book);
        if let Some(face) = removed {
            p.focus(old, grid);
            self.submit(Job::ForgetFace(face));
            self.sync_picker();
        } else {
            let target = index + 1;
            let pos = p
                .order
                .iter()
                .position(|&i| i == target)
                .unwrap_or_default();
            p.nav = p
                .nav
                .min(pos)
                .max((pos + 1).saturating_sub(p.nav_length(grid)));
            self.choose_category(target);
        }
    }
}
