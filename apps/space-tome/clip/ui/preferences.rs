//! Settings are a page of the same window. Pending key changes never reach the
//! hook until the whole candidate (including a possible exchange) has validated.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    General,
    Display,
    History,
    Images,
    Storage,
    Scope,
    Keys,
    Slots,
}
impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::General => "常规",
            Self::Display => "列表与预览",
            Self::History => "历史与排序",
            Self::Images => "图片与导出",
            Self::Storage => "记录与存储",
            Self::Scope => "应用范围",
            Self::Keys => "窗口与粘贴",
            Self::Slots => "独立存储",
        }
    }
    pub fn rows(self, count: u8, page: usize) -> Vec<usize> {
        match self {
            Self::Keys => vec![0, 9, 10, 11, 1, 2],
            Self::Slots => {
                let start = page.min((usize::from(count) - 1) / 3) * 3;
                [false, true]
                    .into_iter()
                    .flat_map(|store| {
                        (1..=count)
                            .skip(start)
                            .take(3)
                            .map(move |n| settings::slot_key(n, store))
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }
    pub fn includes(self, i: usize) -> bool {
        (self == Self::Slots) == settings::slot_action(i).is_some()
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Size {
    Ui,
    Reading,
    Lines,
    Height,
    Delay,
}
impl Size {
    pub fn value(self, s: &settings::Settings) -> i32 {
        match self {
            Self::Ui => s.ui_size,
            Self::Reading => s.reading_size,
            Self::Lines => s.lines as i32,
            Self::Height => s.picture_height,
            Self::Delay => s.hover_ms as i32,
        }
    }
    pub fn default_value(self) -> i32 {
        match self {
            Self::Ui => settings::UI_SIZE,
            Self::Reading => settings::READING_SIZE,
            Self::Lines => 8,
            Self::Height => 200,
            Self::Delay => 200,
        }
    }
    pub fn range(self) -> std::ops::RangeInclusive<i32> {
        match self {
            Self::Ui => settings::UI_RANGE,
            Self::Reading => settings::READING_RANGE,
            Self::Lines => 1..=15,
            Self::Height => 120..=360,
            Self::Delay => 0..=2000,
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Confirm {
    Exchange {
        index: usize,
        key: Key,
        other: usize,
    },
    Reset {
        all: bool,
    },
}

// Single-key capture and the numeric prefix editor are mutually exclusive.
// A pending exchange can still highlight the recording row, so confirmation
// is tracked separately until it is committed or cancelled.
#[derive(Clone, Copy, Default)]
enum Recording {
    #[default]
    Idle,
    Single(usize),
    Numbers(Key),
}

#[derive(Default)]
pub(super) struct Page {
    pub section: Section,
    pub storage: Option<Storage>,
    pub loading: bool,
    pub dirty: bool,
    pub offset: i32,
    pub sample_stamp: i64,
    pub slot_page: usize,
    recording: Recording,
    pub confirm: Option<Confirm>,
    pub issue: String,
    pub focus: Option<usize>,
}
impl Page {
    pub fn capture(&self) -> Option<usize> {
        match self.recording {
            Recording::Idle => None,
            Recording::Single(i) => Some(i),
            Recording::Numbers(_) => Some(1),
        }
    }
    pub fn draft(&self) -> Option<Key> {
        match self.recording {
            Recording::Numbers(k) => Some(k),
            _ => None,
        }
    }
    fn toggle_recording(&mut self, i: usize, numbers: Key) {
        let was = self.capture() == Some(i);
        self.stop();
        self.focus = Some(i);
        if !was {
            self.recording = if i == 1 {
                Recording::Numbers(numbers)
            } else {
                Recording::Single(i)
            };
        }
    }
    pub fn stop(&mut self) {
        self.recording = Recording::Idle;
        self.confirm = None;
        self.issue.clear();
    }
    pub fn confirming(&self) -> bool {
        self.confirm.is_some()
    }
    pub fn editing(&self) -> bool {
        self.capture().is_some() || self.confirming()
    }
    pub fn cancel(&mut self) {
        *self = Self::default();
    }
}

fn conflict(index: usize, k: Key) -> Option<String> {
    if k.mods == 0 {
        return None;
    }
    if !k.valid(index == 1) {
        return Some(if index == 1 {
            "请选择 Ctrl 或 Alt，可以搭配 Shift。".into()
        } else {
            "请用 Ctrl 或 Alt 搭配字母、数字或功能键，避开系统编辑键。".into()
        });
    }
    crate::shortcuts::host_conflict(index, k.chord(index == 1))
        .map(|name| format!("此键已用于 SpaceTome「{name}」，请换一个组合。"))
}

impl State {
    pub(super) fn slot_count(&self, s: &settings::Settings) -> u8 {
        // A separately restored history can have positions beyond the local
        // shortcut preferences. Always keep those entries reachable.
        s.slot_count.max(self.history.page.last_occupied())
    }
    pub(super) fn key_rows(&self, s: &settings::Settings) -> Vec<usize> {
        self.prefs
            .section
            .rows(self.slot_count(s), self.prefs.slot_page)
    }
    pub(super) fn slot_page(&mut self, next: bool) {
        self.prefs.stop();
        self.prefs.focus = None;
        let last = (usize::from(self.slot_count(&crate::clip::settings())) - 1) / 3;
        let at = self.prefs.slot_page.min(last);
        self.prefs.slot_page = if next {
            (at + 1).min(last)
        } else {
            at.saturating_sub(1)
        };
        self.layout();
    }
    pub(super) fn resize_slots(&mut self, add: bool) -> Option<u8> {
        self.prefs.stop();
        let mut s = crate::clip::settings();
        let n = self.slot_count(&s);
        if !add {
            let occupied = self.history.page.slot(n) != 0;
            let custom = [false, true].into_iter().any(|store| {
                let i = settings::slot_key(n, store);
                let k = s.key(i);
                k != Key::OFF && k != settings::Settings::default().key(i)
            });
            if n <= 1 || !self.history.loaded || occupied || custom {
                self.prefs.issue = if n <= 1 {
                    "至少保留一个独立位置".into()
                } else if !self.history.loaded {
                    "独立位置尚未载入".into()
                } else if occupied {
                    format!("位置 {n} 仍有内容，请先在独立存储中清空该位置。")
                } else {
                    format!("位置 {n} 仍有自定义快捷键，请先清空该键。")
                };
                self.invalidate();
                return None;
            }
        }
        let count = if add { n.checked_add(1)? } else { n - 1 };
        s.resize_slots(count);
        if !self.apply(s) {
            return None;
        }
        self.prefs.focus = None;
        self.prefs.slot_page = (usize::from(count) - 1) / 3;
        self.layout();
        Some(count)
    }
    pub(super) fn open_settings(&mut self, section: Section) {
        if self.editor.prompt.is_some() {
            return;
        }
        if !self.settings {
            // Resolve an in-flight edit before hiding the native search control.
            unsafe {
                // Ctrl+, can come from either native edit. Keep keyboard
                // navigation on this page after both children are hidden.
                let focus = GetFocus();
                if focus == self.controls.search {
                    SetFocus(self.hwnd());
                }
            }
            self.search_now();
        }
        self.close_preview();
        self.settings = true;
        self.prefs.cancel();
        self.prefs.section = section;
        self.prefs.sample_stamp = chrono::Utc::now().timestamp_millis();
        self.bar.reset(self.hwnd());
        self.refresh_storage();
        self.hot = None;
        self.status.clear();
        self.layout();
    }
    pub(super) fn refresh_storage(&mut self) {
        if !self.settings || self.prefs.section != Section::Storage {
            return;
        }
        if self.prefs.loading {
            self.prefs.dirty = true;
            return;
        }
        self.prefs.loading = super::super::send(Job::Storage);
        if !self.prefs.loading {
            self.prefs.storage = None;
        }
    }
    pub(super) fn information(&self) -> bool {
        self.settings && matches!(self.prefs.section, Section::Images | Section::Storage)
    }
    pub(super) fn scroll_info(&mut self, delta: i32) {
        let limit = self.info_limit();
        self.prefs.offset = self
            .prefs
            .offset
            .clamp(0, limit)
            .saturating_add(delta)
            .clamp(0, limit);
        self.hot = None;
        self.hits.clear();
        self.bar.reveal(self.hwnd());
        self.invalidate();
    }
    pub(super) fn close_settings(&mut self) {
        self.bar.reset(self.hwnd());
        self.prefs.cancel();
        self.settings = false;
        self.hot = None;
        self.status.clear();
        self.layout();
    }
    pub(super) fn change_size(&mut self, which: Size, step: Option<i32>) {
        let mut prefs = super::super::settings();
        let new = step.map_or_else(|| which.default_value(), |d| which.value(&prefs) + d);
        if !which.range().contains(&new) || new == which.value(&prefs) {
            return;
        }
        match which {
            Size::Ui => prefs.ui_size = new,
            Size::Reading => prefs.reading_size = new,
            Size::Lines => prefs.lines = new as usize,
            Size::Height => prefs.picture_height = new,
            Size::Delay => prefs.hover_ms = new as u32,
        }
        if self.apply(prefs) {
            self.layout();
            self.history.group_row = self
                .history
                .group_row
                .min(self.nav_count().saturating_sub(self.group_rows()));
        }
    }

    pub(super) fn start_binding(&mut self, i: usize) {
        self.status.clear();
        self.prefs
            .toggle_recording(i, super::super::settings().key(1));
    }
    pub(super) fn prefix(&mut self, bit: u8) {
        if self.prefs.capture() != Some(1) {
            return;
        }
        let mut k = self.prefs.draft().unwrap_or(Key::OFF);
        k.mods = if bit == 0 {
            if k.mods != 0 {
                0
            } else {
                1
            }
        } else {
            k.mods ^ bit
        };
        self.preview_prefix(k.mods);
    }
    fn preview_prefix(&mut self, mods: u8) {
        let k = if mods == 0 {
            Key::OFF
        } else {
            Key { mods, vk: 49 }
        };
        self.prefs.recording = Recording::Numbers(k);
        self.prefs.issue = conflict(1, k)
            .or_else(|| {
                super::super::settings().conflict(1, k).map(|ix| {
                    format!(
                        "这组数字键包含「{}」的按键，请换一组。",
                        settings::key_label(ix)
                    )
                })
            })
            .unwrap_or_default();
        self.invalidate();
    }
    fn commit_keys(&mut self, next: settings::Settings) {
        let old = super::super::settings();
        for i in 0..next.key_count() {
            let key = next.key(i);
            if key == old.key(i) {
                continue;
            }
            if let Some(reason) = conflict(i, key) {
                self.prefs.issue = reason;
                self.invalidate();
                return;
            }
            if let Some(other) = next.conflict(i, key) {
                self.prefs.issue = format!(
                    "「{}」与「{}」重复，请先调整该键。",
                    settings::key_label(i),
                    settings::key_label(other)
                );
                self.invalidate();
                return;
            }
        }
        if self.apply(next) {
            self.prefs.stop();
            self.note("快捷键已保存");
        } else {
            self.prefs.issue = self.status.clone();
        }
    }
    pub(super) fn propose_key(&mut self, i: usize, k: Key) {
        self.prefs.issue.clear();
        self.prefs.confirm = None;
        self.status.clear();
        let mut cfg = super::super::settings();
        let old = cfg.key(i);
        if old == k {
            self.prefs.stop();
        } else if let Some(reason) = conflict(i, k) {
            self.prefs.issue = reason;
        } else if let Some(other) = cfg.conflict(i, k) {
            if i == 1 || other == 1 {
                self.prefs.issue = format!(
                    "此组合与「{}」重叠，请换一个组合。",
                    settings::key_label(other)
                );
            } else {
                self.prefs.confirm = Some(Confirm::Exchange {
                    index: i,
                    key: k,
                    other,
                });
            }
        } else {
            cfg.set_key(i, k);
            self.commit_keys(cfg);
        }
        self.invalidate();
    }
    pub(super) fn confirm_keys(&mut self) {
        let mut cfg = super::super::settings();
        match self.prefs.confirm.take() {
            Some(Confirm::Exchange { index, key, other }) => {
                cfg.set_key(other, cfg.key(index));
                cfg.set_key(index, key);
            }
            Some(Confirm::Reset { all }) => {
                let defaults = settings::Settings::default();
                let count = self.slot_count(&cfg);
                for i in 0..cfg.key_count() {
                    if (all || self.prefs.section.includes(i))
                        && settings::slot_action(i).is_none_or(|(pos, _)| pos <= count)
                    {
                        cfg.set_key(i, defaults.key(i));
                    }
                }
            }
            None => {
                if let Some(k) = self.prefs.draft() {
                    self.propose_key(1, k);
                }
                return;
            }
        }
        self.commit_keys(cfg);
    }
    pub(super) fn restore_keys(&mut self, all: bool) {
        self.prefs.stop();
        self.status.clear();
        self.prefs.confirm = Some(Confirm::Reset { all });
    }
    pub(super) fn registered_key(&mut self, k: crate::shortcuts::Shortcut) {
        // Windows sends WM_HOTKEY, not WM_KEYDOWN, for registered shortcuts.
        // Keep the current application and the in-place recorder active.
        self.prefs.issue = if let Some(name) =
            crate::shortcuts::global_overlap(|m, v| k.mods == m && k.key_code == v)
        {
            format!("此键已用于 SpaceTome「{name}」，请换一个组合。")
        } else {
            "该组合由 SpaceTome 管理，请换一个组合。".into()
        };
        self.invalidate();
    }
    pub(super) fn preference_key(&mut self, vk: u16) -> bool {
        if vk == VK_ESCAPE && self.prefs.editing() {
            self.prefs.stop();
            self.invalidate();
            return true;
        }
        if self.prefs.confirming() {
            if vk == VK_RETURN {
                self.confirm_keys();
            }
            return true;
        }
        if let Some(ix) = self.prefs.capture() {
            let mods = settings::local_modifiers();
            if matches!(vk, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) {
                self.invalidate();
            } else if ix == 1 {
                match vk {
                    VK_RETURN => self.confirm_keys(),
                    VK_DELETE => self.preview_prefix(0),
                    48..=57 if mods & 3 != 0 => self.preview_prefix(mods),
                    _ => self.prefs.issue = "按 Ctrl 或 Alt 搭配一个数字，或点击下方按键。".into(),
                }
            } else {
                let chosen = if vk == VK_DELETE {
                    Key::OFF
                } else {
                    Key { mods, vk }
                };
                if chosen.mods == 0 && vk != VK_DELETE {
                    self.prefs.issue = "需要同时按下 Ctrl 或 Alt。".into();
                } else {
                    self.propose_key(ix, chosen);
                }
            }
            self.invalidate();
            return true;
        }
        if self.information() {
            let page = (self.h - 144).max(80);
            match vk {
                VK_UP => self.scroll_info(-44),
                VK_DOWN => self.scroll_info(44),
                VK_PRIOR => self.scroll_info(-page),
                VK_NEXT => self.scroll_info(page),
                VK_HOME => self.scroll_info(i32::MIN),
                VK_END => self.scroll_info(i32::MAX),
                VK_RETURN if self.prefs.section == Section::Storage => self.run(Op::ManageStorage),
                _ => return false,
            }
            return true;
        }
        if self.prefs.section == Section::Slots && matches!(vk, VK_PRIOR | VK_NEXT) {
            self.run(Op::SlotPage(vk == VK_NEXT));
            return true;
        }
        let rows = self.key_rows(&crate::clip::settings());
        if rows.is_empty() {
            return false;
        }
        let current = self
            .prefs
            .focus
            .and_then(|i| rows.iter().position(|&r| r == i));
        match vk {
            VK_UP | VK_DOWN | VK_TAB => {
                let back = vk == VK_UP || vk == VK_TAB && settings::local_modifiers() & 4 != 0;
                let n = rows.len();
                let next = if back {
                    (current.unwrap_or(0) + n - 1) % n
                } else {
                    current.map_or(0, |i| (i + 1) % n)
                };
                self.prefs.focus = Some(rows[next]);
                self.prefs.issue.clear();
                self.invalidate();
            }
            VK_RETURN | VK_SPACE if current.is_some() => self.run(Op::Bind(rows[current.unwrap()])),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_pages_cover_each_clip_operation_once() {
        let mut ids = [Section::Keys.rows(3, 0), Section::Slots.rows(3, 0)].concat();
        ids.sort_unstable();
        assert_eq!(ids, (0..settings::KEY_LABELS.len()).collect::<Vec<_>>());
        assert_eq!(Section::Slots.rows(4, 1), [12, 13]);
        assert_eq!(Section::Slots.rows(6, 1), [12, 14, 16, 13, 15, 17]);
        assert_eq!(
            Section::Slots.rows(255, 84).last(),
            Some(&settings::slot_key(255, true))
        );
        assert!(conflict(9, Key { mods: 1, vk: VK_D }).is_some());
        assert!(conflict(1, Key { mods: 4, vk: 49 }).is_some());
        assert!(conflict(1, Key { mods: 5, vk: 49 }).is_none());
    }

    #[test]
    fn recorder_keeps_focus_but_discards_old_drafts_and_confirmations() {
        let numbers = Key { mods: 1, vk: 49 };
        let mut page = Page::default();
        page.toggle_recording(1, numbers);
        assert!(page.draft() == Some(numbers));
        assert_eq!(page.capture(), Some(1));
        page.toggle_recording(4, numbers);
        assert!(page.draft().is_none());
        assert_eq!(page.capture(), Some(4));
        page.confirm = Some(Confirm::Exchange {
            index: 4,
            key: Key::OFF,
            other: 5,
        });
        assert!(page.confirming() && page.editing());
        assert_eq!(page.capture(), Some(4));
        page.stop();
        assert!(!page.editing());
        assert_eq!(page.focus, Some(4));
        page.toggle_recording(1, numbers);
        page.toggle_recording(1, numbers);
        assert!(!page.editing() && page.draft().is_none());
        page.cancel();
        assert!(page.focus.is_none());
    }
}
