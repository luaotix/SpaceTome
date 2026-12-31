//! Native text entry, confirmation and validation. Asynchronous saves only
//! close the editor after the worker has acknowledged the write.
use super::*;

impl State {
    pub(super) fn prompt(&mut self, p: Prompt) {
        let prefs = super::super::settings();
        if matches!(p, Prompt::Label(id) | Prompt::RemoveLabel(id) if self.fixed_label(id)) {
            return;
        }
        self.editor.badge = match p {
            Prompt::Label(id) if id != 0 => {
                self.history.badges.get(&id).copied().filter(|b| b.valid())
            }
            _ => None,
        };
        let value = match p {
            Prompt::Face(Manage::Rename, i, _) => self
                .picker
                .as_ref()
                .map_or_else(String::new, |p| p.group_name(i + 1).to_owned()),
            Prompt::Label(id) => self.label_name(id).to_owned(),
            Prompt::Apps => prefs.number_apps,
            Prompt::Exclude => prefs.excluded,
            _ => String::new(),
        };
        if p == Prompt::CollectNew {
            if self.batch.pending.is_some() {
                self.note("正在选择，请稍后再试");
                return;
            }
            self.editor.collect_ids = self.ids();
            if self.editor.collect_ids.is_empty() {
                return;
            }
        }
        if p == Prompt::Delete {
            self.batch.removal = Some((self.history.query.shelf.clone(), self.ids()));
        }
        self.editor.prompt = Some(p);
        self.field_type();
        self.status.clear();
        self.layout();
        unsafe {
            if p.has_field() {
                SetWindowTextW(self.controls.field, wide(&value).as_ptr());
                SetFocus(self.controls.field);
                SendMessageW(self.controls.field, EM_SETSEL, 0, -1);
            } else {
                SetFocus(self.hwnd());
            }
        }
    }
    pub(super) fn cancel(&mut self) {
        if self.editor.writing {
            return;
        }
        self.clear_label_note();
        self.editor.prompt = None;
        self.editor.collect_ids.clear();
        self.batch.removal = None;
        self.field_type();
        unsafe {
            SetWindowTextW(self.controls.field, w!(""));
            SetFocus(self.hwnd());
        }
        self.layout();
    }
    pub(super) fn confirm(&mut self) {
        if self.editor.writing {
            return;
        }
        let Some(p) = self.editor.prompt else { return };
        let mut prefs = super::super::settings();
        let raw = read(self.controls.field);
        let input = raw.trim().to_owned();
        match p {
            Prompt::Face(action, group, choice) => {
                return self.save_face(action, group, choice, &input)
            }
            Prompt::Phrase(id) => {
                if input.is_empty() || raw.len() > MAX_TEXT {
                    self.note("请输入短语，正文最多 12 MiB");
                    return;
                }
                self.save_dialog(Edit::Phrase {
                    id,
                    text: raw,
                    labels: self.editor.draft_labels.clone(),
                });
                return;
            }
            Prompt::Label(_) | Prompt::CollectNew => {
                let key = if let Prompt::Label(key) = p { key } else { 0 };
                if input.is_empty() || input.chars().count() > 48 || input.contains(['\r', '\n']) {
                    self.note("请输入 1 到 48 个字符的分组名");
                    return;
                }
                if self
                    .history
                    .page
                    .labels
                    .iter()
                    .any(|v| v.0 != key && v.1.eq_ignore_ascii_case(&input))
                {
                    self.note("已有同名分组");
                    return;
                }
                self.save_dialog(if p == Prompt::CollectNew {
                    Edit::CollectNew(self.editor.collect_ids.clone(), input)
                } else {
                    Edit::Label(key, input)
                });
                return;
            }
            Prompt::RemoveLabel(key) => {
                self.save_dialog(Edit::DropLabel(key));
                return;
            }
            Prompt::Start => {
                prefs.recording = true;
                if !self.apply(prefs) {
                    return;
                }
                self.note("已开始记录新复制的内容");
            }
            Prompt::Apps => {
                prefs.number_apps = input;
                if !self.apply(prefs) {
                    return;
                }
            }
            Prompt::Exclude => {
                prefs.excluded = input;
                if !self.apply(prefs) {
                    return;
                }
            }
            Prompt::ClearRecent(tab) => {
                self.submit(Job::ClearRecent(tab));
            }
            Prompt::Delete => {
                if let Some((shelf, ids)) = self.batch.removal.clone() {
                    self.save_dialog(Edit::Remove(ids, shelf));
                }
                return;
            }
            Prompt::Slot(slot, item) => self.update(Edit::Slot(slot, item)),
        }
        self.cancel();
    }
}
