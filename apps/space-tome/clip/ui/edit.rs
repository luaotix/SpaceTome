//! Native text entry, confirmation and validation. Asynchronous saves only
//! close the editor after the worker has acknowledged the write.
use super::*;

impl State {
    pub(super) fn prompt(&mut self, p: Prompt) {
        let prefs = super::super::settings();
        let value = match p {
            Prompt::Label(id) => self.label_name(id).to_owned(),
            Prompt::Rename(_) => self.item().map(|e| e.title.clone()).unwrap_or_default(),
            Prompt::Apps => prefs.number_apps,
            Prompt::Exclude => prefs.excluded,
            _ => String::new(),
        };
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
        self.editor.prompt = None;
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
            Prompt::Label(key) => {
                if input.is_empty() || input.chars().count() > 48 || input.contains(['\r', '\n']) {
                    self.note("请输入 1 到 48 个字符的标签名");
                    return;
                }
                if self
                    .history
                    .page
                    .labels
                    .iter()
                    .any(|v| v.0 != key && v.1.eq_ignore_ascii_case(&input))
                {
                    self.note("已有同名标签");
                    return;
                }
                self.save_dialog(Edit::Label(key, input));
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
            Prompt::NewGroup => {
                if input.is_empty() || input.chars().count() > 36 {
                    self.note("分组名称需要 1 到 36 个字符");
                    return;
                }
                if self
                    .history
                    .page
                    .groups
                    .iter()
                    .any(|g| g.1.eq_ignore_ascii_case(&input))
                {
                    self.note("已有同名分组");
                    return;
                }
                self.history.group_row = self
                    .history
                    .page
                    .groups
                    .len()
                    .saturating_add(1)
                    .saturating_sub(self.group_rows());
                self.save_dialog(Edit::Create(input));
                return;
            }
            Prompt::RemoveGroup(g) => {
                self.save_dialog(Edit::DropGroup(g));
                return;
            }
            Prompt::Rename(id) => {
                if input.is_empty() || input.chars().count() > 120 {
                    self.note("请输入 1 到 120 个字符");
                    return;
                }
                self.save_dialog(Edit::Rename(id, input));
                return;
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
