//! Decode input, giving IME, menus and in-place editors first refusal. Keep
//! validation, persistence and the meaning of commands in actions and edit.
use super::*;

impl State {
    pub(super) fn show_hint(&mut self) {
        use space_platform::hint::{Content, Popup, Style};
        let hwnd = self.hwnd();
        if !self.hint.ready(hwnd, HINT) {
            return;
        }
        let Some(point) = Popup::pointer(hwnd) else {
            return;
        };
        let (x, y) = (
            (point.x as f64 / self.s) as i32,
            (point.y as f64 / self.s) as i32,
        );
        let Some(&(area, op)) = self.hits.iter().rev().find(|(r, _)| r.hit(x, y)) else {
            return;
        };
        if Some(op) != self.hot {
            return;
        }
        let prefs = super::super::settings();
        let content = match op {
            Op::Select(_) => return,
            Op::CategoryDivider => Content::new("拖动调整分类栏宽度").detail("双击恢复默认宽度"),
            Op::Divider => Content::new("拖动调整侧栏宽度").detail("双击恢复默认宽度"),
            Op::Report => {
                Content::new("在迹录中查看剪贴板统计").detail("包含可识别的快捷键粘贴估算")
            }
            Op::Collapse => Content::new("收起或展开侧栏"),
            Op::CollectionMenu => Content::new("文匣与分组"),
            Op::Reverse => Content::new("切换顺序").detail(if self.batch.reverse {
                "当前从下到上"
            } else {
                "当前从上到下"
            }),
            Op::Card(id, action) => {
                use super::actions::CardOp::*;
                match action {
                    Open => {
                        let Some(dest) = self.cards.destinations.get(&id) else {
                            return;
                        };
                        dest.hint()
                    }
                    Star => {
                        Content::new(match self.history.page.items.iter().find(|e| e.id == id) {
                            Some(e) if e.important => "已标为「收藏」，点击管理文匣分组",
                            Some(e) if e.star => "已加入文匣，点击管理分组",
                            _ => "收藏到文匣",
                        })
                    }
                    Copy => Content::new("复制"),
                    Paste => Content::new("粘贴"),
                    Delete => Content::new(self.remove_text().0),
                    Source => {
                        let Some(e) = self.history.page.items.iter().find(|e| e.id == id) else {
                            return;
                        };
                        let key = source_key(&e.source);
                        let label = source_label(&e.source);
                        let hint = Content::new(label);
                        if native::source::internal(&e.source) {
                            hint.detail("SpaceTome.exe  ·  单击只看此来源")
                        } else if matches!(key, "未知来源" | "文匣") {
                            hint.detail("单击只看此来源")
                        } else {
                            hint.detail(format!("{key}.exe  ·  单击只看此来源"))
                        }
                    }
                    Preview => Content::new("完整预览"),
                    More => Content::new("更多操作"),
                    Edit => Content::new("编辑短语"),
                    Expand if self.cards.expanded == id => Content::new("收起内容"),
                    Expand => Content::new("展开更多行"),
                }
            }
            Op::Tab(n) => Content::new(["历史记录", "文字", "图片", "链接", "文件"][n as usize]),
            Op::Face(op) => Content::new(op.label()),
            Op::FaceMenu => Content::new("管理分组和颜文字"),
            Op::Cell(i) => {
                let Some(p) = self.picker.as_ref() else {
                    return;
                };
                let Some(&choice) = p.results.get(i) else {
                    return;
                };
                let Some(item) = p.glyph(choice) else { return };
                if p.tab == Tab::Kaomoji {
                    Content::new(p.value(choice).unwrap_or_default())
                        .detail("单击输入，右键复制或删除")
                } else {
                    Content::new(item.name).detail(if p.can_expand(choice) {
                        "单击输入，右键选择肤色"
                    } else {
                        "单击输入，右键选中后可复制"
                    })
                }
            }
            Op::Category(i) => {
                let Some(p) = self.picker.as_ref().filter(|p| i < p.groups()) else {
                    return;
                };
                Content::new(p.group_name(i))
            }
            Op::Pin => Content::new(if self.pinned {
                "取消常驻，点击外部自动收起"
            } else {
                "常驻窗口，切换应用时保留"
            })
            .keys(crate::shortcuts::pin_binding().label()),
            Op::Label(id) => Content::new(self.label_name(id)).detail(if self.fixed_label(id) {
                "上下拖动调整分组顺序，拖入内容即可收藏"
            } else {
                "上下拖动排序，右键编辑图标、分组名或移除分组"
            }),
            Op::Badge(Some(i)) => Content::new(space_core::snippets::ICONS[i].1),
            Op::Badge(None) => Content::new("按分组名称自动选择图标"),
            Op::EditPhrase => Content::new("编辑短语").keys("Ctrl + E"),
            Op::NewPhrase => Content::new("新建文匣短语").keys("Ctrl + N"),
            Op::NewLabel => Content::new("新建文匣分组").keys("Ctrl + Shift + N"),
            Op::Mark => Content::new("切换收藏标记"),
            Op::Export => Content::new("将选中的图片导出到文件夹"),
            Op::Unselect => Content::new("取消多选").keys("Esc"),
            Op::Variants => Content::new("选择肤色").keys("Space"),
            Op::CopyText => Content::new("复制选中的内容").keys("Ctrl + C"),
            Op::Use => Content::new("返回到打开剪藏前的窗口").keys("Enter"),
            Op::Focus => Content::new("搜索当前页面").keys("Ctrl + F"),
            Op::Paste => Content::new("粘贴到打开剪藏前的窗口").keys("Enter"),
            Op::Copy => Content::new("将选中的内容放入系统剪贴板"),
            Op::Hide => Content::new("收起剪藏").keys("Esc"),
            Op::Minimize => Content::new("最小化"),
            Op::Maximize => Content::new("最大化或还原"),
            Op::Star => Content::new(if self.item().is_some_and(|e| e.star) {
                "取消收藏"
            } else {
                "收藏到文匣"
            }),
            Op::Groups => Content::new("收藏到文匣"),
            Op::More => Content::new("独立存储与更多操作"),
            Op::Delete => Content::new(self.remove_text().0)
                .keys("Delete")
                .detail(self.remove_text().1),
            Op::Up => Content::new("上一页"),
            Op::Down => Content::new("下一页"),
            Op::Prefs => Content::new("剪藏设置")
                .keys("Ctrl + 逗号")
                .detail("记录、字号、快捷键与应用范围"),
            Op::ClosePrefs => Content::new("返回剪藏").keys("Esc"),
            Op::SlotList => Content::new("查看与调整独立位置"),
            Op::SlotPage(next) => Content::new(if next {
                "下一页位置"
            } else {
                "上一页位置"
            })
            .keys(if next { "Page Down" } else { "Page Up" }),
            Op::SlotCount(true) => {
                Content::new("增加一个独立位置").detail("新位置的两个快捷键默认留空")
            }
            Op::SlotCount(false) => {
                Content::new("减少最后一个空位置").detail("已存内容和自定义快捷键不会被清除")
            }
            Op::RestoreType(_) => Content::new("恢复默认字号"),
            Op::RestoreKey(i) => Content::new("恢复此项默认键位")
                .detail(settings::Settings::default().key(i).chord(i == 1).label()),
            Op::MenuItem(i) => {
                let Some(row) = self.menu.as_ref().and_then(|m| m.rows.get(i)) else {
                    return;
                };
                if row.label.chars().count() <= 10 {
                    return;
                }
                Content::new(&row.label)
            }
            Op::History | Op::Tools(_) | Op::Favorites => {
                let (name, key) = match op {
                    Op::Tools(tab) => (
                        tab.title(),
                        prefs
                            .key(match tab {
                                Tab::Emoji => 9,
                                Tab::Symbols => 10,
                                Tab::Kaomoji => 11,
                            })
                            .chord(false)
                            .label(),
                    ),
                    Op::Favorites => (
                        "文匣",
                        crate::shortcuts::binding_label(crate::commands::SNIPPETS as u8),
                    ),
                    _ => ("历史记录", prefs.key(0).chord(false).label()),
                };
                if key == "未设置"
                    || key.is_empty()
                    || op != Op::Favorites
                        && (!prefs.hotkeys || op == Op::History && !prefs.recording)
                {
                    if self.sides().0 != layout::ICONS {
                        return;
                    }
                    Content::new(name)
                } else {
                    Content::new(name).keys(key)
                }
            }
            Op::Clear => Content::new("清空搜索"),
            _ => return,
        };
        let p = crate::view::appearance::colors(space_theme::Module::Clip);
        self.hint.show(
            hwnd,
            area.rect(self.s),
            point,
            Style {
                scale: self.s,
                face: &self.style.face,
                size: self.style.size(13),
                bold: self.style.bold,
                surface: p.card,
                border: p.rim,
                ink: p.ink,
                muted: p.soft,
                key_bg: p.selected,
                paper: p.tactile(),
                key_ink: p.strong,
                wash: p.surface(0),
                motion: crate::view::appearance::resolved(space_theme::Module::Clip)
                    .rim()
                    .level(),
            },
            &content,
        );
    }
    pub(super) fn hit_test(&mut self, x: i32, y: i32) -> u32 {
        let (x, y) = ((x as f64 / self.s) as i32, (y as f64 / self.s) as i32);
        if unsafe { IsZoomed(self.hwnd()) } == 0 {
            match (x < 6, x >= self.w - 6, y < 6, y >= self.h - 6) {
                (true, _, true, _) => return HTTOPLEFT,
                (_, true, true, _) => return HTTOPRIGHT,
                (true, _, _, true) => return HTBOTTOMLEFT,
                (_, true, _, true) => return HTBOTTOMRIGHT,
                (true, ..) => return HTLEFT,
                (_, true, ..) => return HTRIGHT,
                (_, _, true, _) => return HTTOP,
                (_, _, _, true) => return HTBOTTOM,
                _ => {}
            }
        }
        if self.hits.is_empty() {
            self.rebuild_hits();
        }
        if y < 74 && self.editor.prompt.is_none() && self.hit(x, y).is_none() {
            HTCAPTION
        } else {
            HTCLIENT
        }
    }
    pub(super) fn hit(&self, x: i32, y: i32) -> Option<Op> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.hit(x, y))
            .map(|v| v.1)
    }
    pub(super) fn pointer(&mut self, msg: u32, flags: usize, x: i32, y: i32) {
        if msg != WM_MOUSEMOVE {
            self.lens.alt_armed = false;
        }
        let (x, y) = ((x as f64 / self.s) as i32, (y as f64 / self.s) as i32);
        if self.busy || self.editor.writing {
            return;
        }
        if self.history_pointer(msg, flags, x, y) {
            return;
        }
        if let Some(divider) = self.splitting {
            if msg == WM_LBUTTONUP || (msg == WM_MOUSEMOVE && flags & 1 == 0) {
                self.splitting = None;
                unsafe {
                    if GetCapture() == self.hwnd() {
                        ReleaseCapture();
                    }
                }
                self.layout();
                self.save_geometry(false);
            } else if msg == WM_MOUSEMOVE {
                if divider == Op::CategoryDivider {
                    let a = self.sides().0;
                    let value = Grid::category(a, self.w, x - a);
                    if value != self.category_width {
                        self.category_width = value;
                        self.layout();
                    }
                    return;
                }
                let value = layout::sidebar(self.w, x);
                if value != self.sidebar {
                    self.sidebar = value;
                    self.layout();
                }
            }
            return;
        }
        if msg == WM_LBUTTONUP {
            self.drop_at(x, y);
            return;
        }
        if msg == WM_MOUSEMOVE && self.moving(x, y, flags) {
            return;
        }
        if self.lifting() {
            self.end_pointer(false);
            return;
        }
        // Messages may arrive between an invalidation and WM_PAINT.
        if msg != WM_MOUSEMOVE
            && self.controls.search_pending
            && !self.settings
            && self.editor.prompt.is_none()
        {
            self.search_now();
        }
        if msg != WM_MOUSEMOVE || self.hits.is_empty() {
            self.rebuild_hits();
        }
        let hit = self.hit(x, y);
        if msg == WM_MOUSEMOVE {
            if hit != self.hot {
                if let Some(m) = self.menu.as_mut() {
                    m.focus = None;
                }
                let row = match hit {
                    Some(Op::Select(id) | Op::Card(id, _)) => id,
                    _ => 0,
                };
                // A button, source chip and the body belong to one card.
                // Do not tear down or reload its preview when crossing them.
                if !self.lens.manual && (row == 0 || self.cards.hover != row) {
                    self.close_preview();
                }
                self.hot = hit;
                self.cards.hover = row;
                let hwnd = self.hwnd();
                if hit.is_some() {
                    if matches!(hit, Some(Op::Select(_))) {
                        self.hint.cancel(hwnd, HINT);
                        if !self.lens.manual && self.lens.id == 0 {
                            self.arm_preview();
                        }
                    } else {
                        self.hint.arm(hwnd, HINT);
                    }
                    scroll::track_leave(hwnd);
                } else {
                    self.hint.cancel(hwnd, HINT);
                }
                self.invalidate();
            }
            return;
        }
        self.hint.cancel(self.hwnd(), HINT);
        self.close_preview();
        self.cancel_collapse();
        if self.menu.is_some()
            && (msg == WM_RBUTTONUP
                || !matches!(
                    hit,
                    Some(Op::MenuItem(_) | Op::MenuPage(_) | Op::DismissMenu)
                ))
        {
            self.dismiss_menu();
            return;
        }
        let Some(op) = hit else { return };
        match msg {
            WM_LBUTTONDBLCLK if matches!(op, Op::Divider | Op::CategoryDivider) => {
                if op == Op::Divider {
                    self.sidebar = layout::DEFAULT_NAV;
                } else {
                    self.category_width = layout::DEFAULT_CATEGORY;
                }
                self.layout();
                self.save_geometry(false);
            }
            WM_LBUTTONDBLCLK if matches!(op, Op::Select(_)) => {
                if let Op::Select(id) = op {
                    if !self.batch.marked.contains(&id) {
                        self.select_key(id, false, false);
                    }
                    self.run(Op::Paste);
                }
            }
            WM_LBUTTONDOWN if matches!(op, Op::Divider | Op::CategoryDivider) => {
                self.splitting = Some(op);
                unsafe {
                    SetCapture(self.hwnd());
                }
            }
            WM_LBUTTONDOWN => {
                unsafe {
                    SetFocus(self.hwnd());
                }
                match op {
                    Op::Label(id) => self.press_label(x, y, id),
                    Op::Select(id) => {
                        self.press_row(x, y, id, flags, false);
                    }
                    Op::Card(id, actions::CardOp::Source)
                        if self.history.query.shelf == Shelf::History =>
                    {
                        // Leave a real click available to the filter, but wait
                        // for release so this part of the title can drag too.
                        self.press_row(x, y, id, flags, true);
                    }
                    _ => self.run(op),
                }
            }
            WM_RBUTTONUP => match op {
                Op::Cell(i) => {
                    unsafe {
                        SetFocus(self.hwnd());
                    }
                    self.pick_cell(i, true);
                    if self.picker.as_ref().is_some_and(|p| p.book.is_some()) {
                        self.open_menu(menu::KindOfMenu::FaceCell, (x, y), None);
                    }
                }
                Op::Category(i)
                    if i > 0 && self.picker.as_ref().is_some_and(|p| p.book.is_some()) =>
                {
                    self.choose_category(i);
                    self.open_menu(menu::KindOfMenu::FaceGroup, (x, y), None);
                }
                Op::Label(id) => self.open_menu(menu::KindOfMenu::Label(id), (x, y), None),
                Op::Favorites => self.open_menu(menu::KindOfMenu::Collection, (x, y), None),
                Op::Select(id) | Op::Card(id, _) => {
                    let kind = if self.multiple() && self.batch.marked.contains(&id) {
                        menu::KindOfMenu::Selection
                    } else {
                        self.select_key(id, false, false);
                        menu::KindOfMenu::Item
                    };
                    self.open_menu(kind, (x, y), None);
                }
                _ => {}
            },
            _ => {}
        }
    }
    pub(super) fn wheel(&mut self, x: i32, y: i32, delta: i16) {
        self.hint.cancel(self.hwnd(), HINT);
        if self.information() && !self.bar.dragging() {
            self.scroll_info(-i32::from(delta) * 88 / 120);
            return;
        }
        if self.editor.prompt.is_some() || self.settings {
            return;
        }
        if self.bar.dragging() || self.lens.bar.dragging() || self.preview_wheel(delta) {
            return;
        }
        self.close_preview();
        self.hot = None;
        self.cards.hover = 0;
        let step = if delta < 0 { 1 } else { -1 };
        if self.menu.is_some() {
            self.menu_step(step * 3);
            return;
        }
        if x < (self.sides().0 as f64 * self.s) as i32
            || self.batch.lifted_label.is_some()
            || (self.lifting() && !self.can_reorder_cards())
        {
            self.history.group_row = self
                .history
                .group_row
                .saturating_add_signed(step)
                .min(self.nav_count().saturating_sub(self.group_rows()));
            if self.lifting() {
                self.rebuild_hits();
                if self.batch.lifted_label.is_none() {
                    self.hot = self.hit((x as f64 / self.s) as i32, (y as f64 / self.s) as i32);
                }
                self.arm_edge_scroll(false);
            }
        } else if self.picker.is_some() {
            self.picker_scroll(
                x < ((self.sides().0 + Grid::category(self.sides().0, self.w, self.category_width))
                    as f64
                    * self.s) as i32,
                step,
                false,
            );
            return;
        } else {
            self.flash_history();
            let row = self
                .history
                .row
                .saturating_add_signed(step * (self.rows().max(1) / 3).clamp(1, 3) as isize)
                .min(self.last_row());
            if self.history.row == row {
                self.turn(step > 0);
            } else {
                self.history.row = row;
                self.request_card();
            }
            if self.lifting() {
                self.hits.clear();
                self.arm_edge_scroll(false);
            }
        }
        self.invalidate();
    }
    pub(super) fn key(&mut self, vk: u16, hwnd: HWND) -> bool {
        self.hint.cancel(self.hwnd(), HINT);
        if self.busy || self.editor.writing {
            return true;
        }
        if self.bar.dragging() || self.lens.bar.dragging() {
            if vk == VK_ESCAPE {
                self.bar.reset(self.hwnd());
                self.close_preview();
                self.invalidate();
            }
            return true;
        }
        if self.lifting() {
            if vk == VK_ESCAPE {
                self.end_pointer(false);
            }
            return true;
        }
        if crate::native::is_composing(hwnd) {
            return false;
        }
        if self.menu.is_some() {
            self.menu_key(vk);
            return true;
        }
        if self.settings && self.editor.prompt.is_none() && self.preference_key(vk) {
            return true;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) < 0 };
        if !matches!(
            vk,
            VK_CONTROL | VK_MENU | VK_SHIFT | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU
        ) {
            self.cancel_collapse();
            if self.lens.id != 0
                && (matches!(vk, VK_ESCAPE | VK_F3) || vk == VK_SPACE && hwnd == self.hwnd())
            {
                self.close_preview();
                return true;
            }
            self.close_preview();
        }
        // Standard EDIT does not reliably handle Ctrl+A. Consume it before
        // TranslateMessage generates a control character and a warning beep.
        if vk == 65
            && settings::local_modifiers() == 1
            && (hwnd == self.controls.search || hwnd == self.controls.field)
        {
            unsafe {
                SendMessageW(hwnd, EM_SETSEL, 0, -1);
            }
            return true;
        }
        if vk == VK_ESCAPE {
            if self.editor.prompt.is_some() {
                self.run(Op::Cancel);
            } else if self.settings {
                self.run(Op::ClosePrefs);
            } else if self.picker.as_ref().is_some_and(|p| p.variants.is_some()) {
                self.run(Op::Back);
            } else if !self.batch.marked.is_empty() {
                self.run(Op::Unselect);
            } else if self.picker.is_none() && self.history.query.source.is_some() {
                self.run(Op::ClearSource);
            } else if unsafe { GetWindowTextLengthW(self.controls.search) } > 0 {
                self.run(Op::Clear);
            } else {
                self.hide(true);
            }
            return true;
        }
        if matches!(self.editor.prompt, Some(Prompt::Phrase(_))) {
            if ctrl && matches!(vk, 83 | VK_RETURN) {
                self.run(Op::Ok);
                return true;
            }
            return false;
        }
        if vk == VK_TAB
            && !ctrl
            && matches!(
                self.editor.prompt,
                Some(Prompt::Label(_) | Prompt::CollectNew)
            )
        {
            let count = space_core::snippets::ICONS.len() + 1;
            let at = self.editor.badge.map_or(0, |b| b.icon + 1);
            let next = (at + if shift { count - 1 } else { 1 }) % count;
            self.run(Op::Badge(next.checked_sub(1)));
            return true;
        }
        if self.editor.prompt.is_some() {
            if vk == VK_RETURN {
                self.run(Op::Ok);
                return true;
            }
            return false;
        }
        if ctrl && vk == VK_OEM_COMMA {
            self.run(if self.settings {
                Op::ClosePrefs
            } else {
                Op::Prefs
            });
            return true;
        }
        if self.settings {
            return false;
        }
        // A restored list (or a clicked result) owns the keyboard even
        // though its search field still shows the query. Forward the first
        // plain Backspace to EDIT and let it handle repeats and selection.
        if vk == VK_BACK
            && hwnd == self.hwnd()
            && !ctrl
            && unsafe {
                GetKeyState(VK_MENU as i32) >= 0 && GetWindowTextLengthW(self.controls.search) > 0
            }
        {
            let edit = self.controls.search;
            unsafe {
                SetFocus(edit);
                if GetFocus() == edit {
                    self.controls.end_query();
                    SendMessageW(edit, WM_CHAR, VK_BACK as usize, 1);
                    self.queue_search();
                }
            }
            return true;
        }
        // EDIT has already changed but the 40 ms timer may not have fired.
        // Invalidate old hits and selection before any list command. Never
        // enqueue a paste to be executed later after focus may have moved.
        if self.controls.search_pending
            && (hwnd == self.hwnd()
                || matches!(
                    vk,
                    VK_RETURN
                        | VK_UP
                        | VK_DOWN
                        | VK_NEXT
                        | VK_PRIOR
                        | VK_F2
                        | VK_F3
                        | VK_APPS
                        | VK_F10
                )
                || ctrl && vk == 69)
        {
            self.search_now();
        }
        if self.picker.is_some() {
            return self.picker_key(vk, hwnd, ctrl);
        }
        if vk == VK_RETURN && !self.history.loaded {
            if !self.history.load_failed {
                self.note("未粘贴，请确认搜索结果后再按 Enter");
            }
            return true;
        }
        if vk == VK_APPS || (vk == VK_F10 && shift) {
            if self.history.selected > 0 {
                self.rebuild_hits();
                let anchor = self.selection_anchor();
                self.open_menu(
                    if self.multiple() {
                        menu::KindOfMenu::Selection
                    } else {
                        menu::KindOfMenu::Item
                    },
                    anchor,
                    None,
                );
                self.menu_key(VK_DOWN);
            }
            return true;
        }
        match vk {
            65 if ctrl && hwnd == self.hwnd() => self.range(None, false),
            78 if ctrl => {
                if !self.history.query.shelf.collection() {
                    self.shelf(Shelf::Favorites);
                }
                self.run(if shift { Op::NewLabel } else { Op::NewPhrase });
            }
            69 if ctrl && !self.multiple() && self.item().is_some_and(|e| e.manual) => {
                self.run(Op::EditPhrase)
            }
            VK_F2 if !self.multiple() && self.item().is_some_and(|e| e.manual) => {
                self.run(Op::EditPhrase)
            }
            70 if ctrl => self.run(Op::Focus),
            67 if ctrl && hwnd == self.hwnd() => self.run(Op::Copy),
            VK_HOME
                if ctrl
                    && !shift
                    && hwnd == self.hwnd()
                    && self.history.query.shelf == Shelf::History
                    && !self.multiple() =>
            {
                self.run(Op::Promote)
            }
            VK_RETURN => self.run(if ctrl { Op::PastePlain } else { Op::Paste }),
            VK_F3 => self.run(Op::Preview),
            VK_SPACE if hwnd == self.hwnd() && crate::clip::settings().preview != 2 => {
                self.run(Op::Preview)
            }
            VK_HOME | VK_END if hwnd == self.hwnd() => {
                let n = if vk == VK_HOME {
                    0
                } else {
                    self.history.page.items.len().saturating_sub(1)
                };
                if let Some(id) = self.history.page.items.get(n).map(|e| e.id) {
                    self.select_key(id, false, shift);
                    self.reveal_card(n);
                    self.request_card();
                }
            }
            _ if hwnd == self.hwnd()
                && !ctrl
                && unsafe { GetKeyState(VK_MENU as i32) } >= 0
                && matches!(vk,48..=90|96..=111|186..=192|219..=222|VK_PROCESSKEY) =>
            {
                unsafe {
                    ShowWindow(self.controls.search, SW_SHOW);
                    SetFocus(self.controls.search);
                }
                let mut state = [0; 256];
                let mut chars = [0u16; 8];
                unsafe {
                    if GetKeyboardState(state.as_mut_ptr()) != 0 {
                        let code = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC);
                        let n = ToUnicode(
                            vk as u32,
                            code,
                            state.as_ptr(),
                            chars.as_mut_ptr(),
                            chars.len() as i32,
                            4,
                        );
                        for &ch in chars.iter().take(n.max(0) as usize) {
                            SendMessageW(self.controls.search, WM_CHAR, ch as usize, 1);
                        }
                        // This synchronous EN_CHANGE could not reborrow VIEW.
                        if n > 0 {
                            self.queue_search();
                        }
                    }
                }
            }
            VK_DELETE if hwnd == self.hwnd() => self.run(Op::Delete),
            VK_UP | VK_DOWN => self.navigate(if vk == VK_UP { -1 } else { 1 }, shift),
            VK_NEXT | VK_PRIOR => self.navigate(
                if vk == VK_NEXT {
                    self.rows() as isize
                } else {
                    -(self.rows() as isize)
                },
                shift,
            ),
            _ => return false,
        }
        true
    }
}
