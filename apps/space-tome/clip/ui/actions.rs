//! Click, menu and keyboard commands share one dispatch and permission check.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Hide,
    Pin,
    Export,
    Unselect,
    Minimize,
    Maximize,
    Toggle,
    Retry,
    ResetFilter,
    Prefs,
    Hotkeys,
    ClosePrefs,
    Only,
    Apps,
    Exclude,
    Bind(usize),
    Section(Section),
    ResizeType(Size, i32),
    RestoreType(Size),
    RestoreKey(usize),
    RestoreKeys(bool),
    ToggleModifier(u8),
    EnableNumbers,
    ConfirmKeys,
    StopKeys,
    MenuItem(usize),
    MenuPage(isize),
    DismissMenu,
    SlotList,
    History,
    Favorites,
    Slots,
    Group(i64),
    NewGroup,
    Tab(u8),
    Tools(Tab),
    Category(usize),
    ScrollGroups(isize),
    Cell(usize),
    Variants,
    Back,
    Use,
    CopyText,
    ClearRecent,
    Important,
    Untagged,
    Label(u32),
    NewLabel,
    Mark,
    Tags,
    NewPhrase,
    EditPhrase,
    DraftTag(u32),
    TagPage(isize),
    Select(i64),
    Up,
    Down,
    Star,
    Groups,
    More,
    Delete,
    Rename,
    Copy,
    Paste,
    Ok,
    Cancel,
    Focus,
    Clear,
}
impl Op {
    // Keep the existing host command IDs (including the former phrase tool)
    // and dispatch the same actions as the sidebar and settings navigation.
    fn entry(id: u16, label: Option<u32>) -> Self {
        use crate::commands::*;
        match id {
            CLIP_EMOJI => Self::Tools(Tab::Emoji),
            CLIP_SYMBOLS => Self::Tools(Tab::Symbols),
            SNIPPETS | NEW_SNIPPET => label.map_or(Self::Favorites, Self::Label),
            FAVORITES => Self::Important,
            SNIPPET_PREFS => Self::Prefs,
            CLIP_KEYS => Self::Section(Section::Keys),
            _ => Self::History,
        }
    }

    // Use the same rule for generating a hit region and executing the action.
    pub(super) fn allowed_in_prompt(self) -> bool {
        matches!(
            self,
            Op::Cancel
                | Op::Ok
                | Op::DraftTag(_)
                | Op::TagPage(_)
                | Op::Pin
                | Op::Minimize
                | Op::Maximize
                | Op::Hide
        )
    }
}

impl State {
    // The four shortcut destinations share one HWND. A folder, a label or
    // a search is still part of its parent page. Navigation and opening a
    // specific item must not be mistaken for dismissing that page.
    pub(super) fn invoke(&mut self, id: u16, label: Option<u32>) -> bool {
        self.cancel_insert();
        use crate::activation::{self, Transition};
        let same = !self.settings
            && match Op::entry(id, label) {
                Op::Tools(tab) => self.picker.as_ref().is_some_and(|p| p.tab == tab),
                Op::Favorites => self.picker.is_none() && self.history.query.shelf.collection(),
                Op::History => {
                    self.picker.is_none()
                        && matches!(self.history.query.shelf, Shelf::History | Shelf::Group(_))
                }
                _ => false,
            };
        let protected = self.protected();
        match activation::transition(self.hwnd(), same, protected) {
            Transition::Dismiss => {
                self.hide(true);
                false
            }
            Transition::Busy => false,
            Transition::Recall => true,
            Transition::Open => {
                self.enter(id, label);
                true
            }
        }
    }

    pub(super) fn protected(&self) -> bool {
        self.busy
            || self.gestures()
            || self.editor.writing
            || self.editor.prompt.is_some()
            || self.menu.is_some()
            || self.prefs.editing()
            || unsafe { GetCapture() == self.hwnd() }
    }

    pub(super) fn enter(&mut self, id: u16, label: Option<u32>) {
        if self.editor.prompt.is_some() || self.busy {
            return;
        }
        self.dismiss_menu();
        self.prefs.cancel();
        let action = Op::entry(id, label);
        match action {
            Op::Tools(_) => {
                self.run(action);
                self.refresh();
            }
            Op::Prefs | Op::Section(_) => {
                self.refresh();
                self.run(action);
            }
            _ => {
                // A direct launch resets the search, even when returning from
                // the picker to the same shelf. A normal Back keeps the search.
                self.leave_picker();
                self.run(action);
                if id == crate::commands::NEW_SNIPPET {
                    self.run(Op::NewPhrase);
                }
            }
        }
    }

    pub(super) fn apply(&mut self, s: settings::Settings) -> bool {
        match super::super::configure(s, true) {
            Ok(()) => {
                self.invalidate();
                true
            }
            Err(e) => {
                self.note(e);
                false
            }
        }
    }
    pub(super) fn submit(&mut self, job: Job) -> bool {
        if !super::super::send(job) {
            self.note("剪藏暂时繁忙，请稍后再试");
            return false;
        }
        true
    }
    pub(super) fn update(&mut self, edit: Edit) {
        self.submit(Job::Update(edit));
    }
    pub(super) fn run(&mut self, op: Op) {
        self.cancel_insert();
        if self.editor.writing || self.busy {
            return;
        }
        if self.editor.prompt.is_some() && !op.allowed_in_prompt() {
            return;
        }
        match op {
            Op::Hide if self.editor.prompt.is_some() => self.note("请先保存或取消当前操作"),
            Op::Hide => self.hide(false),
            Op::Pin => self.pin(!self.pinned),
            Op::Export => self.export(),
            Op::Unselect => {
                self.clear_marks();
                self.layout();
            }
            Op::NewPhrase | Op::EditPhrase => self.draft(op == Op::EditPhrase),
            Op::Important => self.shelf(Shelf::Important),
            Op::Untagged => self.shelf(Shelf::Untagged),
            Op::Label(key) => self.shelf(Shelf::Label(key)),
            Op::NewLabel => self.prompt(Prompt::Label(0)),
            Op::Mark => {
                if let Some(e) = self.item() {
                    self.update(Edit::Mark(e.id, !e.important));
                }
            }
            Op::DraftTag(key) => {
                if self.editor.draft_labels.contains(&key) {
                    self.editor.draft_labels.retain(|&k| k != key);
                } else {
                    self.editor.draft_labels.push(key);
                }
                unsafe {
                    SetFocus(self.controls.field);
                }
            }
            Op::TagPage(step) => {
                self.editor.label_page = self
                    .editor
                    .label_page
                    .saturating_add_signed(step)
                    .min(self.history.page.labels.len().saturating_sub(1) / 6);
            }
            Op::ResetFilter => {
                self.history.query.kind = None;
                self.history.query.term.clear();
                unsafe {
                    KillTimer(self.hwnd(), DEBOUNCE);
                    SetWindowTextW(self.controls.search, w!(""));
                }
                self.reset();
            }
            Op::Retry => self.refresh(),
            Op::Minimize => unsafe {
                ShowWindow(self.hwnd(), SW_MINIMIZE);
            },
            Op::Maximize => unsafe {
                let h = self.hwnd();
                ShowWindow(
                    h,
                    if IsZoomed(h) != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
                PostMessageW(h, REDRAW, 0, 0);
            },
            Op::Prefs => self.open_settings(Section::General),
            Op::ClosePrefs => self.close_settings(),
            Op::Section(page) => self.open_settings(page),
            Op::RestoreType(which) => self.change_size(which, None),
            Op::ResizeType(which, delta) => self.change_size(which, Some(delta)),
            Op::RestoreKey(i) => {
                self.prefs.stop();
                self.propose_key(i, settings::Settings::default().key(i));
            }
            Op::RestoreKeys(all) => self.restore_keys(all),
            Op::ToggleModifier(bit) => self.prefix(bit),
            Op::EnableNumbers => self.prefix(0),
            Op::ConfirmKeys => self.confirm_keys(),
            Op::StopKeys => self.prefs.stop(),
            Op::MenuItem(i) => self.choose_command(i),
            Op::MenuPage(step) => self.menu_step(step),
            Op::DismissMenu => self.dismiss_menu(),

            Op::Toggle => {
                let mut prefs = crate::clip::settings();
                if prefs.recording {
                    prefs.recording = false;
                    if self.apply(prefs) {
                        self.note("已暂停记录，表情和符号仍可用");
                    }
                } else {
                    self.prompt(Prompt::Start);
                }
            }
            Op::Hotkeys => {
                let mut prefs = crate::clip::settings();
                self.prefs.stop();
                prefs.hotkeys = !prefs.hotkeys;
                self.apply(prefs);
            }
            Op::Only => {
                let mut prefs = crate::clip::settings();
                prefs.only = !prefs.only;
                self.apply(prefs);
            }
            Op::Apps => self.prompt(Prompt::Apps),
            Op::Exclude => self.prompt(Prompt::Exclude),
            Op::Bind(i) => self.start_binding(i),
            Op::History => self.shelf(Shelf::History),
            Op::Favorites => self.shelf(Shelf::Favorites),
            Op::Group(g) => self.shelf(Shelf::Group(g)),
            Op::Slots => self.shelf(Shelf::Slots),
            Op::Tools(tab) => self.open_picker(tab),
            Op::Category(i) => self.choose_category(i),
            Op::ScrollGroups(step) => self.picker_scroll(true, step, false),
            Op::Cell(i) => self.pick_cell(i, false),
            Op::Variants | Op::Back => {
                if let Some(p) = &mut self.picker {
                    if op == Op::Variants {
                        p.expand();
                    } else {
                        p.back();
                    }
                    self.sync_picker();
                }
            }
            Op::Use | Op::CopyText => self.tool_action(op == Op::CopyText),
            Op::ClearRecent => {
                if let Some(p) = &self.picker {
                    self.prompt(Prompt::ClearRecent(p.tab));
                }
            }
            Op::Tab(i) => {
                self.history.query.kind = match i {
                    1 => Some(Kind::Text),
                    2 => Some(Kind::Image),
                    3 => Some(Kind::Link),
                    4 => Some(Kind::Files),
                    _ => None,
                };
                self.reset();
            }
            Op::Up | Op::Down if self.picker.is_some() => {
                self.picker_scroll(false, if op == Op::Down { 1 } else { -1 }, true)
            }
            Op::Up => self.turn(false),
            Op::Down => self.turn(true),
            Op::NewGroup => self.prompt(Prompt::NewGroup),
            Op::Tags | Op::Groups | Op::More | Op::SlotList => self.menu_from_button(op),
            Op::Delete if self.batch.pending.is_some() => self.note("正在选择，请稍后再试"),
            Op::Delete if !self.ids().is_empty() => self.prompt(Prompt::Delete),
            Op::Rename if self.history.selected > 0 => {
                self.prompt(Prompt::Rename(self.history.selected))
            }
            Op::Select(id) => self.choose(id),
            Op::Star => {
                if let Some(e) = self.item() {
                    if e.star && self.history.query.shelf.collection() {
                        self.prompt(Prompt::Delete);
                    } else {
                        self.update(Edit::Star(e.id, !e.star));
                    }
                }
            }
            Op::Copy | Op::Paste if self.batch.pending.is_some() => {
                self.note("正在选择，请稍后再试")
            }
            Op::Copy if self.multiple() => self.transfer(Method::Copy(native::sequence())),
            Op::Paste if self.has_editor() => self.request_insert(),
            Op::Paste if self.multiple() => {
                self.transfer(Method::Paste(self.target, native::sequence()))
            }
            Op::Copy if self.history.selected > 0 => {
                self.submit(Job::Action(
                    Action::Copy(self.history.selected),
                    native::sequence(),
                ));
            }
            Op::Paste if self.history.selected > 0 => {
                if !self.target.valid() {
                    self.note("没有可返回的窗口，请先在目标应用中按打开剪藏的快捷键");
                    return;
                }
                let id = self.history.selected;
                self.return_to_target();
                self.submit(Job::Action(
                    Action::Paste(Pick::Id(id), self.target),
                    native::sequence(),
                ));
            }
            Op::Cancel => self.cancel(),
            Op::Ok => self.confirm(),
            Op::Focus => unsafe {
                ShowWindow(self.controls.search, SW_SHOW);
                SetFocus(self.controls.search);
                SendMessageW(self.controls.search, EM_SETSEL, 0, -1);
            },
            Op::Clear => {
                unsafe {
                    SetWindowTextW(self.controls.search, w!(""));
                }
                self.search_now();
            }
            _ => {}
        }
        self.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_entries_reuse_the_sidebar_and_preserve_label_ids() {
        use crate::commands::*;
        assert!(Op::entry(CLIP, None) == Op::History);
        assert!(Op::entry(SNIPPETS, None) == Op::Favorites);
        assert!(Op::entry(SNIPPETS, Some(314)) == Op::Label(314));
        assert!(Op::entry(NEW_SNIPPET, None) == Op::Favorites);
        assert!(Op::entry(FAVORITES, Some(314)) == Op::Important);
        assert!(Op::entry(SNIPPET_PREFS, None) == Op::Prefs);
        assert!(Op::entry(CLIP_KEYS, None) == Op::Section(Section::Keys));
        assert!(Op::entry(CLIP_EMOJI, None) == Op::Tools(Tab::Emoji));
        assert!(Op::entry(CLIP_SYMBOLS, None) == Op::Tools(Tab::Symbols));
    }
    #[test]
    fn prompt_protects_the_underlying_list() {
        for op in [
            Op::Ok,
            Op::Cancel,
            Op::Pin,
            Op::Minimize,
            Op::Maximize,
            Op::Hide,
            Op::DraftTag(1),
            Op::TagPage(-1),
        ] {
            assert!(op.allowed_in_prompt());
        }
        for op in [
            Op::Paste,
            Op::Delete,
            Op::Select(7),
            Op::More,
            Op::Prefs,
            Op::Bind(0),
            Op::Favorites,
        ] {
            assert!(!op.allowed_in_prompt());
        }
    }
}
