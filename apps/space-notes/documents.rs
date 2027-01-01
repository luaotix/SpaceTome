//! Coordinate dialogs, file operations and editor lifetimes. Session owns
//! the tab/reference rules, and the editor remains alive until the last reference closes.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenTarget {
    Tab,
    AddPane,
    ReplacePane,
}

pub(super) enum FileOperation {
    Rename,
    Recycle,
}

unsafe fn request_name(app: &mut App, original: Option<&str>) -> Option<String> {
    let initial = original.map(title).unwrap_or_default();
    let action = if original.is_some() {
        "重命名便笺"
    } else {
        "新建便笺"
    };
    loop {
        let s = app.prompt(action, initial)?;
        let name = match filename(&s) {
            Ok(name) => name,
            Err(e) => {
                app.alert(&e);
                continue;
            }
        };
        if fixed(&name)
            || app.store.path(&name).exists()
            || app
                .docs
                .keys()
                .any(|s| s.to_lowercase() == name.to_lowercase())
        {
            app.alert("这个名称已被使用。");
            continue;
        }
        return Some(name);
    }
}
impl App {
    unsafe fn load(&mut self, file: &str) -> Result<(), String> {
        if self.docs.contains_key(file) {
            return Ok(());
        }
        let raw = bytes(&self.store.path(file)).map_err(|e| e.to_string())?;
        let disk = decode(&raw).map_err(|e| e.to_string())?;
        let mut source = disk.clone();
        if let Some(draft) = self.store.draft(file).map_err(|e| e.to_string())? {
            let question = format!(
                "「{}」有一份上次中断前的草稿。要恢复到编辑器吗？\n\n恢复后仍需手动保存。选择放弃草稿会保留磁盘上的正文。",
                label(file)
            );
            if draft != disk && self.question(&question, Question::Recover) == IDYES {
                source = draft;
            } else {
                let _ = self.worker.queue.send(Request::Draft(file.into(), None));
            }
        }
        let mut prefs = self.session.docs.get(file).cloned().unwrap_or_default();
        if prefs.fingerprint != edit::fingerprint(&source) {
            prefs.start = 0;
            prefs.end = 0;
            prefs.scroll = 0;
            prefs.top_character = None;
            prefs.top_offset = 0.0;
            prefs.marks.clear();
        }
        let h = edit::create(self.h, &source, false);
        if h == 0 {
            return Err("无法创建 RichEdit 控件。".into());
        }
        if edit::raw(h) != source {
            DestroyWindow(h);
            return Err("正文超出控件可显示范围，已保留原文件。".into());
        }
        edit::select(h, prefs.start, prefs.end);
        let mut view = Projection::new(&source);
        view.preview = true;
        let d = Doc {
            h,
            expected: raw,
            dirty: source != disk,
            disk,
            source,
            view,
            prefs,
            stale: false,
            pending: false,
            draft_due: false,
            line: (0, 0),
            restore: true,
            blur: None,
            modified_line: None,
            reset: false,
            continuation: None,
        };
        self.docs.insert(file.into(), d);
        Ok(())
    }
    pub(super) unsafe fn select_tab(&mut self, i: usize) -> bool {
        if i >= self.session.tabs.len() || self.ime {
            return false;
        }
        self.pointer_up(0, 0, false);
        self.set_hover(None);
        for file in self.session.tabs[i].files.clone() {
            if let Err(e) = self.load(&file) {
                self.alert(&format!("无法打开 {}。\n{e}", label(&file)));
                return false;
            }
        }
        self.scroll = Default::default();
        self.hits.strip.reveal = true;
        self.session.active_tab = i;
        self.helping = false;
        self.layout();
        self.focus();
        self.search(false);
        self.later(TIMER_SESSION, 500);
        self.later(TIMER_STYLE, 100);
        self.later(TIMER_CONTINUE, 50);
        true
    }
    pub(super) fn current_file(&self) -> String {
        self.session.tab().current_file()
    }

    unsafe fn confirm_close(&mut self, names: &[String]) -> bool {
        self.process_write_replies(true);
        let mut dirty = vec![];
        for name in names {
            if let Some(d) = self.docs.get_mut(name) {
                d.sync();
                if d.dirty {
                    dirty.push(name.as_str())
                }
            }
        }
        if dirty.is_empty() {
            return true;
        }
        let mut preview = dirty
            .iter()
            .take(8)
            .map(|s| label(s))
            .collect::<Vec<_>>()
            .join("\n");
        if dirty.len() > 8 {
            preview.push_str(&format!("\n…… 共 {} 份", grouped(dirty.len())))
        }
        let choice = match self.question(
            &format!("{preview}\n\n保存所有修改后关闭，还是不保存？"),
            Question::Close,
        ) {
            IDYES => CloseChoice::Save,
            IDNO => CloseChoice::Discard,
            _ => CloseChoice::Cancel,
        };
        if choice == CloseChoice::Save {
            for file in &dirty {
                self.queue_save(file, SaveBase::Loaded);
            }
            self.process_write_replies(true);
        }
        choice.allows_close(dirty.iter().any(|&file| {
            let doc = &self.docs[file];
            doc.dirty || doc.pending
        }))
    }
    pub(super) unsafe fn close(&mut self, toggle: Option<usize>) {
        if self.ime {
            return;
        }
        let files = self.docs.keys().cloned().collect::<Vec<_>>();
        self.draft();
        if !self.confirm_close(&files) {
            if let Some(ticket) = toggle {
                report(self.h, ticket, activation::Outcome::Busy);
            }
            return;
        }
        if let Some(ticket) = toggle {
            report(self.h, ticket, activation::Outcome::Closing);
        }
        self.remember();
        for file in files {
            let _ = self.worker.queue.send(Request::Draft(file, None));
        }
        self.worker.finish();
        self.process_write_replies(false);
        if toggle.is_some() {
            self.return_to.dismiss(self.h);
        }
        DestroyWindow(self.h);
    }

    unsafe fn confirm_shared_open(&mut self, file: &str) -> bool {
        let labels: Vec<_> = self
            .session
            .tabs_using(file)
            .map(|(i, tab)| (i, tab.name()))
            .collect();
        let Some((index, _)) = labels.first() else {
            return true;
        };
        let names = labels
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let message = format!("「{}」已在下列标签中打开。\n\n{names}\n\n继续同时打开将共享正文和撤销记录，在任一处修改或保存都会同步生效。", title(file));
        match self.question(&message, Question::Share) {
            IDYES => true,
            IDNO => {
                self.switch_tab(*index);
                false
            }
            _ => false,
        }
    }

    unsafe fn release_unreferenced_editors(&mut self) {
        let names = self
            .docs
            .keys()
            .filter(|f| self.session.tabs_using(f).next().is_none())
            .cloned()
            .collect::<Vec<_>>();
        for file in names {
            let mut d = self.docs.remove(&file).unwrap();
            d.remember_into(self.session.docs.entry(file.clone()).or_default());
            let _ = self.worker.queue.send(Request::Draft(file, None));
            DestroyWindow(d.h);
        }
    }

    pub(super) unsafe fn close_tab(&mut self, index: usize) {
        let Some(plan) = self.session.plan_tab_close(index) else {
            return;
        };
        if !self.confirm_close(&plan.last_files) {
            return;
        }
        // select_tab commits active_tab only after every destination file loads.
        let removed = self.session.tabs.remove(index);
        if !self.select_tab(plan.next_tab) {
            self.session.tabs.insert(index, removed);
            return;
        }
        self.release_unreferenced_editors();
    }

    pub(super) unsafe fn replace_current_pane(&mut self, other: Option<String>) {
        if !self.session.is_free_tab() {
            return;
        }
        let file = self.current_file();
        let pane = self.session.tab().active_pane;
        if let Some(name) = &other {
            if !self.confirm_shared_open(name) {
                return;
            }
        }
        if self.session.is_last_reference(&file) && !self.confirm_close(&[file]) {
            return;
        }
        if let Some(next) = other {
            if self.session.tab().files.contains(&next) {
                return;
            }
            if let Err(e) = self.load(&next) {
                self.alert(&e);
                return;
            }
            self.session.tab_mut().files[pane] = next;
        } else if self.session.tab().files.len() > 1 {
            let tab = self.session.tab_mut();
            tab.files.remove(pane);
            tab.balance();
        }
        self.switch_tab(self.session.active_tab);
        self.release_unreferenced_editors();
    }

    pub(super) unsafe fn open_file(&mut self, file: String, target: OpenTarget) {
        if target == OpenTarget::ReplacePane {
            self.replace_current_pane(Some(file));
            return;
        }
        if target == OpenTarget::Tab {
            if let Some(i) = self
                .session
                .tabs
                .iter()
                .position(|t| t.files.len() == 1 && t.files[0] == file)
            {
                self.switch_tab(i);
                return;
            }
        }
        if !self.confirm_shared_open(&file) {
            return;
        }
        if target == OpenTarget::AddPane {
            if !self.session.can_add_pane() || self.session.tab().files.contains(&file) {
                return;
            }
            if let Err(e) = self.load(&file) {
                self.alert(&e);
                return;
            }
            let tab = self.session.tab_mut();
            tab.files.push(file);
            tab.active_pane = tab.files.len() - 1;
            tab.balance();
            self.switch_tab(self.session.active_tab);
        } else {
            if self.session.tabs.len() >= MAX_TABS {
                self.alert("请先关闭一个自由标签。");
                return;
            }
            self.session.tabs.push(Tab::new(vec![file]));
            if !self.switch_tab(self.session.tabs.len() - 1) {
                self.session.tabs.pop();
            }
        }
    }

    pub(super) unsafe fn new_file(&mut self, target: OpenTarget) {
        if let Some(name) = request_name(self, None) {
            match write_checked(&self.store.path(&name), &None, vec![]) {
                Ok(Outcome::Saved(_)) => self.open_file(name, target),
                Err(e) => self.alert(&e.to_string()),
                _ => self.alert("文件已存在。"),
            }
        }
    }

    pub(super) unsafe fn move_current_file(&mut self, operation: FileOperation) {
        let old = self.current_file();
        if fixed(&old) {
            return;
        }
        self.process_write_replies(true);
        let target = match operation {
            FileOperation::Rename => {
                let Some(name) = request_name(self, Some(&old)) else {
                    return;
                };
                Some(name)
            }
            FileOperation::Recycle => {
                if self.question(
                    &format!("将 {} 移入便笺回收站，并从所有标签中移除？", title(&old)),
                    Question::Recycle,
                ) != IDYES
                    || !self.confirm_close(std::slice::from_ref(&old))
                {
                    return;
                }
                None
            }
        };
        let d = &self.docs[&old];
        if d.pending {
            return;
        }
        if let Err(e) = self
            .store
            .move_document(&old, &d.expected, target.as_deref())
        {
            self.alert(&e.to_string());
            return;
        }
        let _ = self.worker.queue.send(Request::Draft(old.clone(), None));
        let mut d = self.docs.remove(&old).unwrap();
        if let Some(name) = target {
            self.session.rename_document(&old, &name);
            d.draft_due = d.dirty;
            self.docs.insert(name, d);
            self.draft();
        } else {
            DestroyWindow(d.h);
            self.session.remove_document(&old);
        }
        if !self.switch_tab(self.session.active_tab) {
            self.switch_tab(0);
        }
    }
}
