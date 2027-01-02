//! Click, menu and keyboard commands share one dispatch and permission check.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CardOp {
    Open,
    Copy,
    Paste,
    Star,
    More,
    Edit,
    Delete,
    Expand,
    Source,
    Preview,
}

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
    Statistics,
    Resume,
    Deduplicate,
    PromoteOnCopy,
    Promote,
    SlotCount(bool),
    SlotPage(bool),
    PreviewMode(u8),
    ClosePrefs,
    Only,
    Apps,
    Exclude,
    Bind(usize),
    Section(Section),
    ManageStorage,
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
    Divider,
    CategoryDivider,
    Collapse,
    CollectionMenu,
    Card(i64, CardOp),
    ClearSource,
    Preview,
    FilterSource,
    Collect,
    CollectFavorite,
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
    FaceMenu,
    Face(Manage),
    Important,
    Untagged,
    Label(u32),
    NewLabel,
    Mark,
    NewPhrase,
    EditPhrase,
    Badge(Option<usize>),
    DraftTag(u32),
    TagPage(isize),
    Select(i64),
    Up,
    Down,
    Star,
    Groups,
    More,
    Delete,
    Copy,
    Paste,
    PastePlain,
    Reverse,
    Report,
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
            CLIP_KAOMOJI => Self::Tools(Tab::Kaomoji),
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
                | Op::Badge(_)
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
        let entry = Op::entry(id, label);
        let same = !self.settings
            && match entry {
                Op::Tools(tab) => self.picker.as_ref().is_some_and(|p| p.tab == tab),
                Op::Favorites => self.picker.is_none() && self.history.query.shelf.collection(),
                Op::History => {
                    self.picker.is_none()
                        && matches!(self.history.query.shelf, Shelf::History | Shelf::Group(_))
                }
                _ => false,
            };
        // After an insertion the editor owns focus while the pinned chooser
        // stays open. The generic shortcut recalls that live page. In front,
        // it still navigates to history and then toggles the window as usual.
        let recall = self.pinned
            && (entry == Op::History || (same && matches!(entry, Op::Tools(_))))
            && (handoff::active() != self.hwnd() || unsafe { IsIconic(self.hwnd()) != 0 });
        match activation::transition(self.hwnd(), same, self.protected()) {
            Transition::Dismiss => {
                self.hide(true);
                false
            }
            Transition::Busy => false,
            Transition::Recall => true,
            Transition::Open if recall => true,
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
        if self.resume(action) {
            return;
        }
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
        let delivery = matches!(job, Job::Action(..) | Job::Transfer(..) | Job::ToolText(..));
        if !super::super::send(job) {
            if delivery {
                super::super::delivery_failed("剪藏暂时繁忙，请稍后再试");
            } else {
                self.note("剪藏暂时繁忙，请稍后再试");
            }
            return false;
        }
        true
    }
    pub(super) fn update(&mut self, edit: Edit) {
        self.submit(Job::Update(edit, None));
    }
    pub(super) fn can_filter_source(&self, entry: &Entry) -> bool {
        !self.history.query.shelf.collection() && !entry.source.is_empty()
    }
    fn filter_source(&mut self, id: i64) {
        if let Some(e) = self
            .history
            .page
            .items
            .iter()
            .find(|e| e.id == id && self.can_filter_source(e))
        {
            self.history.query.source = Some(e.source.clone());
            self.reset();
        }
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
            Op::Badge(icon) => {
                if matches!(
                    self.editor.prompt,
                    Some(Prompt::Label(_) | Prompt::CollectNew)
                ) {
                    self.editor.badge = icon.and_then(space_core::snippets::Badge::choice);
                    unsafe {
                        SetFocus(self.controls.field);
                    }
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
                self.history.query.source = None;
                self.history.query.term.clear();
                self.controls.set_query("");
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
            Op::ManageStorage => {
                if unsafe { PostMessageW(self.hwnd(), window::MANAGE_STORAGE, 0, 0) } == 0 {
                    self.note("无法打开数据与备份");
                }
            }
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
                        self.note("已暂停记录，表情、符号和颜文字仍可用");
                    }
                } else {
                    self.prompt(Prompt::Start);
                }
            }
            Op::Resume => {
                let mut prefs = crate::clip::settings();
                prefs.resume = !prefs.resume;
                self.apply(prefs);
            }
            Op::Deduplicate | Op::PromoteOnCopy => {
                let mut prefs = crate::clip::settings();
                if op == Op::Deduplicate {
                    prefs.history.deduplicate = !prefs.history.deduplicate;
                } else {
                    prefs.history.promote_on_copy = !prefs.history.promote_on_copy;
                }
                self.apply(prefs);
            }
            Op::SlotCount(add) => {
                self.resize_slots(add);
            }
            Op::SlotPage(next) => self.slot_page(next),
            Op::Statistics => {
                let mut prefs = crate::clip::settings();
                prefs.statistics = !prefs.statistics;
                if self.apply(prefs) {
                    self.history.today = None;
                    self.refresh();
                }
            }
            Op::PreviewMode(mode) => {
                let mut prefs = crate::clip::settings();
                prefs.preview = mode;
                self.apply(prefs);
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
            Op::Collapse => {
                self.sidebar = if self.sidebar < 106 {
                    layout::DEFAULT_NAV
                } else {
                    layout::ICONS
                };
                self.layout();
                self.save_geometry(false);
            }
            Op::CollectionMenu => self.open_menu(
                menu::KindOfMenu::Collection,
                (self.sides().0, self.h - 48),
                None,
            ),
            Op::Card(id, card) => {
                if !self.history.page.items.iter().any(|e| e.id == id) {
                    return;
                }
                if card == CardOp::Open {
                    self.open_item(id);
                    return;
                }
                if card == CardOp::Source {
                    self.filter_source(id);
                    return;
                }
                if card == CardOp::Expand {
                    let index = self
                        .history
                        .page
                        .items
                        .iter()
                        .position(|e| e.id == id)
                        .unwrap_or(0);
                    self.cards.expanded = if id == self.cards.expanded { 0 } else { id };
                    self.reflow();
                    self.reveal_card(index);
                    self.layout();
                    return;
                }
                if matches!(card, CardOp::More | CardOp::Star) {
                    let anchor = self
                        .hits
                        .iter()
                        .find(|v| v.1 == op)
                        .map_or(self.selection_anchor(), |(b, _)| (b.0 + b.2, b.1 + b.3));
                    self.select_key(id, false, false);
                    self.open_menu(
                        if card == CardOp::Star {
                            menu::KindOfMenu::Groups
                        } else {
                            menu::KindOfMenu::Item
                        },
                        anchor,
                        None,
                    );
                    return;
                }
                self.select_key(id, false, false);
                self.run(match card {
                    CardOp::Preview => Op::Preview,
                    CardOp::Copy => Op::Copy,
                    CardOp::Paste => Op::Paste,
                    CardOp::Edit if self.item().is_some_and(|e| e.manual) => Op::EditPhrase,
                    CardOp::Delete => Op::Delete,
                    _ => return,
                });
            }
            Op::Preview => self.preview_item(self.history.selected, true),
            Op::Collect => self.collect_to(Shelf::Favorites),
            Op::CollectFavorite => self.collect_to(Shelf::Important),
            Op::ClearSource => {
                self.history.query.source = None;
                self.reset();
            }
            Op::FilterSource => self.filter_source(self.history.selected),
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
            Op::FaceMenu => self.menu_from_button(op),
            Op::Face(action) => self.face_prompt(action),
            Op::ClearRecent => {
                if let Some(p) = &self.picker {
                    self.prompt(Prompt::ClearRecent(p.tab));
                }
            }
            Op::Tab(i) => {
                self.leave_picker();
                self.history.query.shelf = Shelf::History;
                self.history.group_row = 0;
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
            Op::Groups | Op::More | Op::SlotList => self.menu_from_button(op),
            Op::Delete if self.batch.pending.is_some() => self.note("正在选择，请稍后再试"),
            Op::Delete if !self.ids().is_empty() => self.prompt(Prompt::Delete),
            Op::Select(id) => self.choose(id),
            Op::Star => {
                if let Some(e) = self.item() {
                    if e.star && self.history.query.shelf.collection() {
                        self.prompt(Prompt::Delete);
                        self.batch.removal = Some((Shelf::Favorites, self.ids()));
                    } else {
                        self.update(Edit::Star(e.id, !e.star));
                    }
                }
            }
            Op::Report => {
                self.submit(Job::Report);
            }
            Op::Reverse if self.multiple() => self.batch.reverse = !self.batch.reverse,
            Op::Promote if self.batch.pending.is_some() => self.note("正在选择，请稍后再试"),
            Op::Copy | Op::Paste | Op::PastePlain if self.batch.pending.is_some() => {
                super::super::delivery_failed("正在选择，请稍后再试")
            }
            Op::Promote if self.history.query.shelf == Shelf::History && !self.multiple() => {
                if let Some(e) = self.item() {
                    self.update(Edit::Promote(e.id));
                }
            }
            Op::Copy if self.multiple() => self.transfer(Method::Copy(native::sequence())),
            Op::Paste | Op::PastePlain if self.has_editor() => {
                self.request_insert(op == Op::PastePlain)
            }
            Op::Paste | Op::PastePlain if self.multiple() || op == Op::PastePlain => self.transfer(
                Method::Paste(self.target, native::sequence(), op == Op::PastePlain),
            ),
            Op::Copy if self.history.selected > 0 => {
                self.submit(Job::Action(
                    Action::Copy(self.history.selected),
                    native::sequence(),
                ));
            }
            Op::Paste if self.history.selected > 0 => {
                if !self.target.valid() {
                    super::super::delivery_failed(
                        "原窗口已关闭或无法接收粘贴，请从目标应用打开剪藏",
                    );
                    return;
                }
                let id = self.history.selected;
                if self.submit(Job::Action(
                    Action::Paste(
                        Pick::Id(id),
                        self.target,
                        crate::clip::activity::Via::shelf(&self.history.query.shelf),
                    ),
                    native::sequence(),
                )) {
                    self.return_to_target();
                }
            }
            Op::Cancel => self.cancel(),
            Op::Ok => self.confirm(),
            Op::Focus => unsafe {
                ShowWindow(self.controls.search, SW_SHOW);
                SetFocus(self.controls.search);
                SendMessageW(self.controls.search, EM_SETSEL, 0, -1);
            },
            Op::Clear => {
                self.controls.set_query("");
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
        assert!(Op::entry(CLIP_KAOMOJI, None) == Op::Tools(Tab::Kaomoji));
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
            Op::Badge(None),
            Op::Badge(Some(1)),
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
