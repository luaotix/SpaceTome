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
            Op::Select(id) => {
                let Some(item) = self.history.page.items.iter().find(|e| e.id == id) else {
                    return;
                };
                let mut hint = Content::new(&item.title);
                if item.rank > 0 && prefs.hotkeys && prefs.recording && prefs.keys[1].mods != 0 {
                    hint = hint.keys(
                        prefs.keys[1]
                            .label(true)
                            .replace("1–0", &(item.rank % 10).to_string()),
                    );
                }
                hint.detail("双击粘贴，Ctrl 多选，Shift 连选，按住可拖出")
            }
            Op::Group(id) => {
                let Some((_, name, _)) = self.history.page.groups.iter().find(|v| v.0 == id) else {
                    return;
                };
                Content::new(name).detail("右键可移除分组")
            }
            Op::Cell(i) => {
                let Some(p) = self.picker.as_ref() else {
                    return;
                };
                let Some(&choice) = p.results.get(i) else {
                    return;
                };
                let Some(item) = p.glyph(choice) else { return };
                Content::new(item.name).detail(if p.can_expand(choice) {
                    "单击输入，右键选择肤色"
                } else {
                    "单击输入，右键选中后可复制"
                })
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
            Op::Label(id) => Content::new(self.label_name(id)).detail("右键重命名或移除标签"),
            Op::EditPhrase => Content::new("编辑短语").keys("Ctrl + E"),
            Op::NewPhrase => Content::new("新建文匣短语").keys("Ctrl + N"),
            Op::NewLabel => Content::new("新建收藏标签").keys("Ctrl + Shift + N"),
            Op::Tags => Content::new("添加或移除收藏标签"),
            Op::Mark => Content::new("切换重点收藏"),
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
            Op::NewGroup => Content::new("新建分组"),
            Op::Groups => Content::new("加入或移出分组"),
            Op::More => Content::new("独立存储与更多操作"),
            Op::Delete => Content::new(self.remove_text().0)
                .keys("Delete")
                .detail(self.remove_text().1),
            Op::Rename => Content::new("修改标题"),
            Op::Up => Content::new("上一页"),
            Op::Down => Content::new("下一页"),
            Op::Prefs => Content::new("剪藏设置")
                .keys("Ctrl + 逗号")
                .detail("记录、字号、快捷键与应用范围"),
            Op::ClosePrefs => Content::new("返回剪藏").keys("Esc"),
            Op::SlotList => Content::new("查看与调整独立位置"),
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
                            .key(if tab == Tab::Emoji { 9 } else { 10 })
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
                    return;
                }
                Content::new(name).keys(key)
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
    fn hit(&self, x: i32, y: i32) -> Option<Op> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.hit(x, y))
            .map(|v| v.1)
    }
    pub(super) fn pointer(&mut self, msg: u32, flags: usize, x: i32, y: i32) {
        let (x, y) = ((x as f64 / self.s) as i32, (y as f64 / self.s) as i32);
        if self.busy || self.editor.writing {
            return;
        }
        if msg == WM_LBUTTONUP {
            self.end_pointer(true);
            return;
        }
        if msg == WM_MOUSEMOVE && self.moving(x, y, flags) {
            return;
        }
        // Messages may arrive between an invalidation and WM_PAINT.
        if msg != WM_MOUSEMOVE {
            self.rebuild_hits();
        }
        let hit = self.hit(x, y);
        if msg == WM_MOUSEMOVE {
            if hit != self.hot {
                if let Some(m) = self.menu.as_mut() {
                    m.focus = None;
                }
                self.hot = hit;
                let hwnd = self.hwnd();
                if hit.is_some() {
                    self.hint.arm(hwnd, HINT);
                    unsafe {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut track);
                    }
                } else {
                    self.hint.cancel(hwnd, HINT);
                }
                self.invalidate();
            }
            return;
        }
        self.hint.cancel(self.hwnd(), HINT);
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
            WM_LBUTTONDBLCLK if matches!(op, Op::Select(_)) => self.run(Op::Paste),
            WM_LBUTTONDOWN => {
                unsafe {
                    SetFocus(self.hwnd());
                }
                if let Op::Select(id) = op {
                    self.press_row(x, y, id, flags);
                } else {
                    self.run(op);
                }
            }
            WM_RBUTTONUP => match op {
                Op::Cell(i) => {
                    unsafe {
                        SetFocus(self.hwnd());
                    }
                    self.pick_cell(i, true);
                }
                Op::Label(id) => self.open_menu(menu::KindOfMenu::Label(id), (x, y), None),
                Op::Group(g) => self.open_menu(menu::KindOfMenu::Group(g), (x, y), None),
                Op::Select(id) => {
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
        if self.editor.prompt.is_some() || self.settings {
            return;
        }
        let step = if delta < 0 { 1 } else { -1 };
        if self.menu.is_some() {
            self.menu_step(step * 3);
            return;
        }
        if self.picker.is_none()
            && x >= (self.sides().1 as f64 * self.s) as i32
            && y >= (76. * self.s) as i32
        {
            return;
        }
        if x < (self.sides().0 as f64 * self.s) as i32 {
            self.history.group_row = self
                .history
                .group_row
                .saturating_add_signed(step)
                .min(self.nav_count().saturating_sub(self.group_rows()));
        } else if self.picker.is_some() {
            self.picker_scroll(
                x < ((self.sides().0 + 140) as f64 * self.s) as i32,
                step,
                false,
            );
            return;
        } else {
            let row = self
                .history
                .row
                .saturating_add_signed(step * 3)
                .min(self.history.page.items.len().saturating_sub(self.rows()));
            if self.history.row == row {
                self.turn(step > 0);
            } else {
                self.history.row = row;
            }
        }
        self.invalidate();
    }
    pub(super) fn local_reveal(&mut self, key: Key, repeat: bool) -> bool {
        use crate::activation::{self, Request, CLIP};
        if key.mods & 3 == 0 || view::MODEL.with_borrow(|m| m.disabled) {
            return false;
        }
        let Some(id) = crate::clip::PREFS.with_borrow(|prefs| prefs.open_binding(key)) else {
            return false;
        };
        if !repeat {
            if let Some(request) = Request::from_message(CLIP) {
                if space_platform::activation::can_focus(
                    self.hwnd(),
                    cfg!(test) || space_storage::isolated_station(),
                ) {
                    request.toggle().deliver(|| {
                        if self.invoke(id, None) {
                            activation::finish("已切换页面");
                        }
                    });
                }
            }
        }
        true
    }

    pub(super) fn key(&mut self, vk: u16, hwnd: HWND, repeat: bool) -> bool {
        self.hint.cancel(self.hwnd(), HINT);
        if self.busy || self.editor.writing {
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
        if crate::view::panel::pin_shortcut(vk) {
            self.run(Op::Pin);
            return true;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) < 0 };
        if vk == VK_ESCAPE {
            if self.editor.prompt.is_some() {
                self.run(Op::Cancel);
            } else if self.settings {
                self.run(Op::ClosePrefs);
            } else if self.picker.as_ref().is_some_and(|p| p.variants.is_some()) {
                self.run(Op::Back);
            } else if !self.batch.marked.is_empty() {
                self.run(Op::Unselect);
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
        // Global registrations are released inside SpaceTome. Resolve the
        // very same bindings locally after the recorder, IME and editor.
        let mods = settings::local_modifiers();
        if self.local_reveal(Key { mods, vk }, repeat) {
            return true;
        }
        if self.settings {
            return false;
        }
        if self.picker.is_some() {
            return self.picker_key(vk, hwnd, ctrl);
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
            69 if ctrl && self.history.query.shelf.collection() && !self.multiple() => {
                self.run(Op::EditPhrase)
            }
            VK_F2 if !self.multiple() => self.run(if self.item().is_some_and(|e| e.manual) {
                Op::EditPhrase
            } else {
                Op::Rename
            }),
            70 if ctrl => self.run(Op::Focus),
            67 if ctrl && hwnd == self.hwnd() => self.run(Op::Copy),
            VK_RETURN => self.run(Op::Paste),
            VK_DELETE if hwnd == self.hwnd() => self.run(Op::Delete),
            VK_UP | VK_DOWN if hwnd != self.controls.body => {
                self.navigate(if vk == VK_UP { -1 } else { 1 }, shift)
            }
            VK_NEXT | VK_PRIOR if hwnd != self.controls.body => self.navigate(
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
