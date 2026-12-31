use super::*;
use crate::clip::{
    catalog::{Choice, Item},
    tools::Loaded,
};

pub(super) struct Picker {
    pub tab: Tab,
    pub book: Option<kaomoji::Book>,
    pub order: Vec<usize>,
    faces: Option<Vec<Item>>,
    pub term: String,
    pub group: usize,
    pub nav: usize,
    pub results: Vec<Choice>,
    pub selected: usize,
    pub start: usize,
    pub variants: Option<usize>,
    pub recent: Vec<Choice>,
    pub pending: bool,
    pub error: Option<&'static str>,
    pub tiles: RefCell<std::collections::HashMap<usize, Vec<u32>>>,
}
#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub left: i32,
    pub width: i32,
    pub columns: usize,
    pub rows: usize,
    pub height: i32,
    pub nav_rows: usize,
}
impl Grid {
    pub fn category(a: i32, w: i32, desired: i32) -> i32 {
        // Reserve four normal glyph cells plus the grid margins at minimum
        // width. The second rail can still be resized without moving the first.
        desired.clamp(112, (w - a - 282).clamp(112, 280))
    }
    pub fn new(tab: Tab, a: i32, w: i32, h: i32, category_width: i32) -> Self {
        let left = a + Self::category(a, w, category_width) + 18;
        let available = w - left - 20;
        let width = available;
        let columns = (width / if tab == Tab::Kaomoji { 136 } else { 49 }).clamp(1, 26) as usize;
        let rows = ((h - 249) / 48).clamp(1, 24) as usize;
        let height = ((h - 249) / rows as i32).min(55);
        let nav_rows = ((h - 129 - if tab == Tab::Kaomoji { 42 } else { 0 }) / 39).max(1) as usize;
        Self {
            left,
            width,
            columns,
            rows,
            height,
            nav_rows,
        }
    }
    pub fn capacity(self) -> usize {
        self.columns * self.rows
    }
    pub fn cell(self, i: usize) -> B {
        let col = (i % self.columns) as i32;
        let n = self.columns as i32;
        let x = self.width * col / n;
        B(
            self.left + x,
            132 + (i / self.columns) as i32 * self.height,
            self.width * (col + 1) / n - x,
            self.height,
        )
    }
}
impl Picker {
    pub fn new(tab: Tab) -> Self {
        let mut p = Self {
            tab,
            book: None,
            order: (0..=tab.categories().len()).collect(),
            faces: None,
            term: String::new(),
            group: 1,
            nav: 0,
            results: Vec::new(),
            selected: 0,
            start: 0,
            variants: None,
            recent: Vec::new(),
            pending: true,
            error: None,
            tiles: Default::default(),
        };
        p.filter();
        p
    }
    // Only queried by the private window station. A search or a tone can
    // have a selection even while recents for the same tab are still loading.
    pub(super) fn fixture_status(&self, blocked: bool) -> isize {
        if self.pending {
            1
        } else if self.error.is_some() {
            2
        } else if blocked {
            3
        } else if self.active().is_none() {
            4
        } else if self.variants.is_some() {
            8
        } else if self.searching() {
            6
        } else if self.group == 0 {
            7
        } else {
            5
        }
    }
    pub fn groups(&self) -> usize {
        self.order.len()
    }
    pub fn group_name(&self, i: usize) -> &str {
        if i == 0 {
            "最近使用"
        } else {
            self.book
                .as_ref()
                .map_or_else(|| self.tab.categories()[i - 1], |b| b.name(i - 1))
        }
    }
    pub fn title(&self) -> &str {
        if self.variants.is_some() {
            "选择肤色"
        } else if self.searching() {
            "搜索结果"
        } else {
            self.group_name(self.group)
        }
    }
    pub fn searching(&self) -> bool {
        !self.term.trim().is_empty()
    }
    pub fn active(&self) -> Option<Choice> {
        self.results.get(self.selected).copied()
    }
    pub fn set_book(&mut self, book: kaomoji::Book) {
        let recent: Vec<String> = self
            .recent
            .iter()
            .filter_map(|&c| self.value(c).map(str::to_string))
            .collect();
        // Keep the TSV numbers stable while giving the user's own groups
        // first place below Recently Used, including after reopening.
        let builtins = Tab::Kaomoji.categories().len();
        self.order = std::iter::once(0)
            .chain((builtins + 1..=book.count()).rev())
            .chain(1..=builtins)
            .collect();
        self.faces = Some(book.items());
        if self.book.is_none() {
            self.group = self
                .order
                .iter()
                .skip(1)
                .copied()
                .find(|&g| self.items().iter().any(|i| i.category + 1 == g))
                .unwrap_or(1);
        }
        self.book = Some(book);
        self.group = self.group.min(self.groups() - 1);
        self.recent = recent.iter().filter_map(|v| self.find(v)).collect();
        self.filter();
    }
    fn items(&self) -> &[Item] {
        self.faces.as_deref().unwrap_or_else(|| self.tab.items())
    }
    fn find(&self, text: &str) -> Option<Choice> {
        Choice::find(self.items(), text)
    }
    pub fn glyph(&self, choice: Choice) -> Option<&Item> {
        self.items().get(choice.index)
    }
    pub fn value(&self, choice: Choice) -> Option<&str> {
        self.glyph(choice)?
            .glyphs
            .get(choice.variant)
            .map(|s| s.as_ref())
    }
    pub fn can_expand(&self, c: Choice) -> bool {
        self.variants.is_none() && self.glyph(c).is_some_and(|g| g.glyphs.len() > 1)
    }
    pub fn last_start(&self, grid: Grid) -> usize {
        self.results
            .len()
            .div_ceil(grid.columns)
            .saturating_sub(grid.rows)
            * grid.columns
    }
    pub fn align(&mut self, grid: Grid) {
        let nav_rows = self.nav_length(grid);
        self.nav = self.nav.min(self.groups().saturating_sub(nav_rows));
        self.start = (self.start / grid.columns * grid.columns).min(self.last_start(grid));
        if self.selected < self.start {
            self.start = self.selected / grid.columns * grid.columns;
        }
        if self.selected >= self.start + grid.capacity() {
            self.start = (self.selected / grid.columns + 1 - grid.rows) * grid.columns;
        }
    }
    pub fn nav_length(&self, grid: Grid) -> usize {
        if self.groups() > grid.nav_rows {
            grid.nav_rows.saturating_sub(1).max(1)
        } else {
            grid.nav_rows
        }
    }
    fn filter(&mut self) {
        self.start = 0;
        self.selected = 0;
        let term = self.term.trim().to_lowercase();
        let words: Vec<_> = term.split_whitespace().collect();
        self.results = if let Some(index) = self.variants {
            (0..self.items()[index].glyphs.len())
                .map(|variant| Choice { index, variant })
                .collect()
        } else if words.is_empty() && self.group == 0 {
            self.recent.clone()
        } else if let Some(exact) = self.find(self.term.trim()) {
            vec![exact]
        } else {
            self.items()
                .iter()
                .enumerate()
                .filter(|(_, g)| {
                    if words.is_empty() {
                        g.category + 1 == self.group
                    } else {
                        g.matches(&words)
                    }
                })
                .map(|(i, _)| Choice::base(i))
                .collect()
        };
    }
    pub fn accept(&mut self, data: Output<Loaded>) {
        self.pending = false;
        self.error = None;
        match data {
            Ok(list) => {
                self.recent = list.iter().filter_map(|v| self.find(v)).collect();
                if self.group == 0 && !self.searching() && self.variants.is_none() {
                    let current = self.active();
                    let prior = self.selected;
                    self.filter();
                    self.selected = self
                        .results
                        .iter()
                        .position(|&c| Some(c) == current)
                        .unwrap_or_else(|| prior.min(self.results.len().saturating_sub(1)));
                }
            }
            Err(e) => self.error = Some(e),
        }
    }
    pub fn search(&mut self, term: String) {
        self.term = term;
        self.variants = None;
        self.filter();
    }
    pub fn focus(&mut self, n: usize, grid: Grid) {
        self.selected = n.min(self.results.len().saturating_sub(1));
        self.align(grid);
    }
    pub fn page(&mut self, step: isize, grid: Grid) {
        let first = self
            .start
            .saturating_add_signed(step * grid.columns as isize)
            .min(self.last_start(grid));
        if first != self.start {
            self.start = first;
            self.selected = self.selected.clamp(first, first + grid.capacity() - 1);
        }
    }
    pub fn expand(&mut self) {
        let Some(choice) = self.active() else { return };
        if self.can_expand(choice) {
            self.variants = Some(choice.index);
            self.filter();
            self.selected = choice.variant;
        }
    }
    pub fn back(&mut self) {
        if let Some(index) = self.variants.take() {
            self.filter();
            self.selected = self
                .results
                .iter()
                .position(|c| c.index == index)
                .unwrap_or_default();
        }
    }
}

impl State {
    pub(super) fn open_picker(&mut self, tab: Tab) {
        self.settings = false;
        self.clear_marks();
        self.status.clear();
        self.hot = None;
        self.close_preview();
        self.history.pending_edit = 0;
        self.history.detail = None;
        crate::clip::preview(0);
        if self.picker.is_none() {
            self.search_now();
        }
        let mut picker = Picker::new(tab);
        if tab == Tab::Kaomoji {
            match kaomoji::Book::read(super::super::settings().kaomoji.as_deref()) {
                Ok(book) => picker.set_book(book),
                Err(e) => self.note(e),
            }
        }
        let index = layout::TOOL_START
            + match tab {
                Tab::Emoji => 0,
                Tab::Symbols => 1,
                Tab::Kaomoji => 2,
            };
        self.history.group_row = self
            .history
            .group_row
            .min(index)
            .max((index + 1).saturating_sub(self.group_rows()));
        self.picker = Some(picker);
        self.controls.set_query("");
        if !self.submit(Job::LoadTools(tab)) {
            if let Some(p) = &mut self.picker {
                p.accept(Err("正在处理其他内容，请重新打开"));
            }
        }
        self.layout();
    }
    pub(super) fn leave_picker(&mut self) {
        if self.picker.take().is_none() {
            return;
        }
        self.status.clear();
        self.hot = None;
        self.controls.set_query(&self.history.query.term);
    }
    pub(super) fn sync_picker(&mut self) {
        self.layout();
    }
    pub(super) fn tool_action(&mut self, copy: bool) {
        self.search_now();
        let Some(p) = &self.picker else { return };
        let Some(text) = p.active().and_then(|v| p.value(v)) else {
            return;
        };
        let tab = p.tab;
        let value = text.to_owned();
        if !copy && self.has_editor() {
            if self.insert(&value) {
                self.submit(Job::UsedTool(tab, value));
            }
            return;
        }
        let seq = native::sequence();
        if !copy && (!self.target.valid() || self.target.hwnd == self.hwnd()) {
            self.note("没有可返回的窗口，可点「复制」后手动粘贴");
            return;
        }
        if self.submit(Job::ToolText(
            tab,
            value,
            (!copy).then_some(self.target),
            seq,
        )) && !copy
        {
            self.return_to_target();
        }
    }
    pub(super) fn pick_cell(&mut self, i: usize, secondary: bool) {
        let Some(p) = &mut self.picker else { return };
        if i >= p.results.len() {
            return;
        }
        p.selected = i;
        if secondary {
            p.expand();
            self.sync_picker();
        } else {
            self.tool_action(false);
        }
    }
    pub(super) fn choose_category(&mut self, index: usize) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        if index >= p.groups() {
            return;
        }
        p.group = index;
        p.search(String::new());
        self.controls.set_query("");
        self.hot = None;
        self.sync_picker();
    }
    pub(super) fn picker_scroll(&mut self, nav: bool, step: isize, page: bool) {
        let a = self.sides().0;
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        let grid = Grid::new(p.tab, a, self.w, self.h, self.category_width);
        if nav && p.groups() > grid.nav_rows {
            p.nav = p
                .nav
                .saturating_add_signed(step)
                .min(p.groups().saturating_sub(p.nav_length(grid)));
        } else {
            p.page(step * if page { grid.rows as isize } else { 3 }, grid);
        }
        self.hot = None;
        self.sync_picker();
    }
    pub(super) fn picker_key(&mut self, vk: u16, hwnd: HWND, ctrl: bool) -> bool {
        if self.picker.as_ref().is_some_and(|p| p.book.is_some()) {
            let shift = unsafe { GetKeyState(VK_SHIFT as i32) < 0 };
            match vk {
                78 if ctrl => self.run(Op::Face(if shift { Manage::New } else { Manage::Add })),
                VK_DELETE if hwnd == self.hwnd() => self.run(Op::Face(Manage::Delete)),
                VK_F2 => self.run(Op::Face(Manage::Rename)),
                VK_APPS | VK_F10 if vk == VK_APPS || shift => self.run(Op::FaceMenu),
                _ => return self.picker_text_key(vk, hwnd, ctrl),
            }
            return true;
        }
        self.picker_text_key(vk, hwnd, ctrl)
    }
    fn picker_text_key(&mut self, vk: u16, hwnd: HWND, ctrl: bool) -> bool {
        if vk == 70 && ctrl {
            self.run(Op::Focus);
            return true;
        }
        // Preserve native selection copy in both text controls. With just a
        // caret in search, Ctrl+C acts on the selected result.
        if vk == 67 && ctrl {
            if hwnd == self.controls.search
                && unsafe {
                    let range = SendMessageW(hwnd, EM_GETSEL, 0, 0) as u32;
                    range as u16 != (range >> 16) as u16
                }
            {
                return false;
            }
            self.tool_action(true);
            return true;
        }
        if vk == VK_RETURN {
            self.tool_action(false);
            return true;
        }
        if hwnd == self.controls.field {
            return false;
        }
        if vk == VK_SPACE && hwnd == self.hwnd() {
            self.run(Op::Variants);
            return true;
        }
        if !matches!(
            vk,
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT
        ) {
            return false;
        }
        let a = self.sides().0;
        self.search_now();
        let Some(p) = self.picker.as_mut() else {
            return false;
        };
        let grid = Grid::new(p.tab, a, self.w, self.h, self.category_width);
        let columns = grid.columns;
        let n = p.selected;
        let next = match vk {
            VK_LEFT if hwnd != self.controls.search => n.saturating_sub(1),
            VK_RIGHT if hwnd != self.controls.search => n + 1,
            VK_UP => n.saturating_sub(columns),
            VK_DOWN => n + columns,
            VK_HOME if hwnd != self.controls.search => 0,
            VK_END if hwnd != self.controls.search => p.results.len().saturating_sub(1),
            VK_PRIOR => n.saturating_sub(grid.capacity()),
            VK_NEXT => n + grid.capacity(),
            _ => return false,
        };
        p.focus(next, grid);
        self.hot = None;
        self.sync_picker();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_looks_across_categories_and_keeps_sequences() {
        for (tab, term, want) in [
            (Tab::Kaomoji, "掀桌", "(╯°□°)╯︵ ┻━┻"),
            (Tab::Kaomoji, "猫咪", "(=^･ω･^=)"),
            (Tab::Emoji, "笑哭", "😂"),
            (Tab::Emoji, "doge", "🐶"),
            (Tab::Emoji, "🫱🏻‍🫲🏾", "🫱🏻‍🫲🏾"),
            (Tab::Emoji, "👩🏽‍💻", "👩🏽‍💻"),
            (Tab::Symbols, "U+2192", "→"),
            (Tab::Symbols, "书名号", "《"),
            (Tab::Symbols, "小于等于", "≤"),
            (Tab::Symbols, "省略号", "…"),
            (Tab::Symbols, "对勾", "✓"),
        ] {
            let mut p = Picker::new(tab);
            p.search(term.to_owned());
            assert!(
                p.results.iter().any(|&c| p.value(c) == Some(want)),
                "{term}"
            );
        }
        let mut p = Picker::new(Tab::Emoji);
        p.search("🙋🏾‍♀️".into());
        let active = p.active().unwrap();
        p.expand();
        assert!(p.variants.is_some() && p.results.len() >= 6);
        assert_eq!(p.active(), Some(active));
        p.back();
        assert_eq!(p.active(), Some(active));
        p.search("没有匹配的查询".into());
        assert!(p.active().is_none());
    }

    #[test]
    fn recent_selection_waits_for_its_list_and_does_not_replace_a_search() {
        let mut p = Picker::new(Tab::Symbols);
        p.group = 0;
        p.search(String::new());
        assert_eq!(p.fixture_status(false), 1);
        assert!(p.active().is_none());
        p.accept(Ok(vec!["→".into(), "《".into()]));
        assert_eq!(p.fixture_status(false), 7);
        assert_eq!(p.active().and_then(|c| p.value(c)), Some("→"));
        assert_eq!(p.fixture_status(true), 3);
        p.search("书名号".into());
        p.accept(Ok(vec!["→".into()]));
        assert_eq!(p.fixture_status(false), 6);
        assert_eq!(p.active().and_then(|c| p.value(c)), Some("《"));
        p.search(String::new());
        p.accept(Ok(vec![]));
        assert_eq!(p.fixture_status(false), 4);
        p.accept(Err("load failed"));
        assert_eq!(p.fixture_status(false), 2);
    }

    #[test]
    fn resizing_and_paging_keep_every_choice_reachable() {
        let mut p = Picker::new(Tab::Symbols);
        for group in 1..p.groups() {
            p.group = group;
            p.filter();
            let n = p.results.len();
            assert!(n > 0);
            for (w, h, a) in [
                (460, 420, layout::ICONS),
                (524, 420, 112),
                (564, 480, layout::DEFAULT_NAV),
                (878, 574, 164),
                (904, 574, 164),
                (1240, 832, 196),
                (2560, 1440, 196),
            ] {
                let grid = Grid::new(p.tab, a, w, h, layout::DEFAULT_CATEGORY);
                p.focus(0, grid);
                let mut visited = 0;
                loop {
                    assert!(p.start <= visited);
                    assert!((p.start..p.start + grid.capacity()).contains(&p.selected));
                    visited = p.start + grid.capacity();
                    if visited >= n {
                        break;
                    }
                    let last = p.start;
                    p.page(3, grid);
                    assert!(p.start > last);
                }
                let b = grid.cell(grid.capacity() - 1);
                assert!(b.0 + b.2 <= w - 16 && b.1 + b.3 <= h - 111);
                p.focus(n, grid);
                p.align(Grid::new(p.tab, 164, 878, 574, layout::DEFAULT_CATEGORY));
                assert_eq!(p.selected, n - 1);
            }
        }
    }
}
