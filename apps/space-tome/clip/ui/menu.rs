//! An anchored command list, inside the clip client. No TrackPopupMenu,
//! launcher zoom, modal message loop or second focus owner.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum KindOfMenu {
    Item,
    Selection,
    Slots,
    Groups,
    Label(u32),
    Collection,
    Faces,
    FaceCell,
    FaceGroup,
}
#[derive(Clone, Copy)]
pub(super) enum Command {
    Run(Op),
    Task(Prompt),
    Slot(u8),
    NewSlot,
    Tag(u32),
    Parent,
}
pub(super) struct Row {
    pub command: Command,
    pub label: String,
    pub icon: &'static str,
    pub hint: String,
    pub divider: bool,
    pub checked: bool,
}
impl Row {
    fn new(label: &str, icon: &'static str, command: Command) -> Self {
        Self {
            label: label.into(),
            icon,
            command,
            hint: String::new(),
            divider: false,
            checked: false,
        }
    }
    fn op(label: &str, icon: &'static str, op: Op) -> Self {
        Self::new(label, icon, Command::Run(op))
    }
    fn key(mut self, s: &str) -> Self {
        self.hint = s.into();
        self
    }
    fn split(mut self) -> Self {
        self.divider = true;
        self
    }
    fn marked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
    pub fn destructive(&self) -> bool {
        matches!(
            self.command,
            Command::Run(Op::Delete | Op::Face(Manage::Delete | Manage::Remove))
                | Command::Task(Prompt::RemoveLabel(_))
        )
    }
    pub fn branch(&self) -> bool {
        matches!(self.command, Command::Run(Op::Groups | Op::SlotList))
    }
}
pub(super) struct Actions {
    pub kind: KindOfMenu,
    pub rows: Vec<Row>,
    pub top: usize,
    pub focus: Option<usize>,
    pub anchor: (i32, i32),
    pub item: i64,
    pub parent: Option<usize>,
}
impl Actions {
    pub fn row_height(s: &State) -> i32 {
        (s.style.ui + 20).max(35)
    }
    pub fn capacity(&self, s: &State) -> usize {
        (((s.h - 196) / Self::row_height(s)).max(1) as usize).min(self.rows.len())
    }
    pub fn bounds(&self, s: &State) -> B {
        let n = self.capacity(s);
        let w = if self.kind == KindOfMenu::Groups {
            300
        } else {
            264
        } + (s.style.ui - 16).max(0) * 8;
        let h = n as i32 * Self::row_height(s) + 16 + if n < self.rows.len() { 40 } else { 0 };
        s.history_layout().menu(self.anchor, w, h)
    }
}
impl State {
    fn actions(&self, kind: KindOfMenu, parent: Option<usize>) -> Vec<Row> {
        use KindOfMenu::*;
        let mut rows = vec![];
        if parent.is_some() {
            rows.push(Row::new("返回操作", "\u{e72b}", Command::Parent));
        }
        match kind {
            Faces | FaceCell | FaceGroup => {
                let Some(p) = self.picker.as_ref() else {
                    return rows;
                };
                let Some(book) = p.book.as_ref() else {
                    return rows;
                };
                let command =
                    |action: Manage, icon| Row::op(action.label(), icon, Op::Face(action));
                let group = p.group != 0 || p.active().is_some();
                if kind == FaceCell {
                    rows.push(Row::op("复制", "\u{e8c8}", Op::CopyText).key("Ctrl+C"));
                    rows.push(Row::op("输入", "\u{e751}", Op::Use).key("Enter"));
                }
                if group {
                    rows.push(command(Manage::Add, "\u{e710}").key("Ctrl+N"));
                }
                if kind != FaceGroup && p.active().is_some() {
                    rows.push(command(Manage::Delete, "\u{e74d}").key("Del"));
                }
                if kind != FaceCell {
                    rows.push(command(Manage::New, "\u{e8f4}").key("Ctrl+Shift+N").split());
                    if group {
                        rows.push(command(Manage::Rename, "\u{e70f}").key("F2"));
                        if book.removable(p.face_group()) {
                            rows.push(command(Manage::Remove, "\u{e74d}"));
                        }
                    }
                    if book.restorable() {
                        rows.push(command(Manage::Restore, "\u{e777}").split());
                    }
                }
            }
            Label(id) => {
                if self.fixed_label(id) {
                    return Vec::new();
                }
                rows.push(Row::new(
                    "编辑分组",
                    "\u{e70f}",
                    Command::Task(Prompt::Label(id)),
                ));
                rows.push(
                    Row::new(
                        "移除分组",
                        "\u{e74d}",
                        Command::Task(Prompt::RemoveLabel(id)),
                    )
                    .split(),
                );
            }
            Collection => {
                rows.push(Row::op("新建短语", "\u{e70f}", Op::NewPhrase).key("Ctrl + N"));
                rows.push(Row::op("新建分组", "\u{e710}", Op::NewLabel));
                rows.push(Row::op("全部文匣", "\u{e734}", Op::Favorites).split());
                rows.push(Row::op("收藏", "\u{e735}", Op::Important));
                rows.push(Row::op("未分类", "\u{e8ec}", Op::Untagged));
                for (id, label, _) in &self.history.page.labels {
                    rows.push(Row::op(label, "\u{f12b}", Op::Label(*id)));
                }
            }
            Selection => {
                rows.push(Row::op("批量粘贴", "\u{e77f}", Op::Paste).key("Enter"));
                let (images, known) = self.batch_images();
                rows.push(Row::op("纯文本粘贴", "\u{e8e4}", Op::PastePlain).key("Ctrl + Enter"));
                rows.push(
                    Row::op("反转所选顺序", "\u{e8cb}", Op::Reverse).marked(self.batch.reverse),
                );
                rows.push(Row::op("合并复制", "\u{e8c8}", Op::Copy).key("Ctrl + C"));
                rows.push(Row::op("收藏到文匣", "\u{e734}", Op::Groups).split());
                if images || !known {
                    rows.push(Row::op("导出所选图片", "\u{e896}", Op::Export));
                }
                rows.push(
                    Row::op(self.remove_text().0, "\u{e74d}", Op::Delete)
                        .split()
                        .key("Delete"),
                );
            }
            Groups => {
                let multiple = self.multiple();
                let item = self.item().filter(|_| !multiple);
                if !multiple && item.is_none() {
                    return Vec::new();
                }
                let saved = item.is_some_and(|e| e.star);
                let important = item.is_some_and(|e| e.star && e.important);
                if !saved {
                    rows.push(
                        Row::op(
                            if multiple {
                                "仅加入文匣"
                            } else {
                                "未分类"
                            },
                            "\u{e734}",
                            Op::Collect,
                        )
                        .split(),
                    );
                }
                rows.push(
                    Row::op(
                        "收藏",
                        "\u{e735}",
                        if important {
                            Op::Mark
                        } else {
                            Op::CollectFavorite
                        },
                    )
                    .marked(important),
                );
                for (key, name, _) in &self.history.page.labels {
                    rows.push(
                        Row::new(name, "\u{f12b}", Command::Tag(*key))
                            .marked(item.is_some_and(|e| e.labels.contains(key))),
                    );
                }
                rows.push(
                    Row::new(
                        "新建分组并收藏",
                        "\u{e710}",
                        Command::Task(Prompt::CollectNew),
                    )
                    .split(),
                );
                if saved && !self.history.query.shelf.collection() {
                    rows.push(Row::op("移出文匣", "\u{e77a}", Op::Star));
                }
            }
            Slots | Item => {
                let Some(e) = self.item() else {
                    return Vec::new();
                };
                if kind == Slots {
                    let count = self.slot_count(&crate::clip::settings());
                    for pos in 1..=count {
                        let bound = e.slots.contains(&pos);
                        let name = if bound {
                            format!("清空位置 {pos}")
                        } else {
                            format!("存入位置 {pos}")
                        };
                        let hint = if bound {
                            "已存入"
                        } else if self.history.page.slot(pos) != 0 {
                            "替换"
                        } else {
                            "空闲"
                        };
                        let mut r = Row::new(&name, "\u{e8f1}", Command::Slot(pos))
                            .key(hint)
                            .marked(bound);
                        r.divider = pos == 1 && parent.is_some();
                        rows.push(r);
                    }
                    if count < settings::MAX_SLOTS {
                        rows.push(Row::new("新增位置并存入", "\u{e710}", Command::NewSlot).split());
                    }
                    rows.push(Row::op(
                        "管理独立位置",
                        "\u{e713}",
                        Op::Section(Section::Slots),
                    ));
                } else {
                    rows.push(Row::op("粘贴", "\u{e77f}", Op::Paste).key("Enter"));
                    if e.kind != Kind::Image {
                        rows.push(
                            Row::op("纯文本粘贴", "\u{e8e4}", Op::PastePlain).key("Ctrl + Enter"),
                        );
                    }
                    rows.push(Row::op("复制", "\u{e8c8}", Op::Copy).key("Ctrl + C"));
                    if self.history.query.shelf == Shelf::History && e.rank != 1 {
                        rows.push(Row::op("移到最前", "\u{e74a}", Op::Promote).key("Ctrl + Home"));
                    }
                    if let Some(dest) = self.cards.destinations.get(&e.id) {
                        rows.push(Row::op(
                            dest.label(),
                            dest.icon(),
                            Op::Card(e.id, actions::CardOp::Open),
                        ));
                    }
                    if e.kind == Kind::Image {
                        rows.push(Row::op("导出图片", "\u{e896}", Op::Export));
                    }
                    rows.push(Row::op("内容预览", "\u{e890}", Op::Preview).key("F3"));
                    if self.can_filter_source(e) {
                        rows.push(Row::op("只看此来源", "\u{e721}", Op::FilterSource));
                    }
                    rows.push(
                        Row::op(
                            if e.star {
                                "管理文匣分组"
                            } else {
                                "收藏到文匣"
                            },
                            "\u{e734}",
                            Op::Groups,
                        )
                        .split(),
                    );
                    rows.push(Row::op("独立存储", "\u{e8f1}", Op::SlotList));
                    if e.manual {
                        rows.push(Row::op("编辑短语", "\u{e70f}", Op::EditPhrase).key("Ctrl + E"));
                    }
                    rows.push(
                        Row::op(self.remove_text().0, "\u{e74d}", Op::Delete)
                            .split()
                            .key("Delete"),
                    );
                }
            }
        }
        rows
    }

    pub(super) fn open_menu(
        &mut self,
        kind: KindOfMenu,
        anchor: (i32, i32),
        parent: Option<usize>,
    ) {
        if self.editor.prompt.is_some() || self.settings || self.busy || self.editor.writing {
            return;
        }
        self.close_preview();
        let rows = self.actions(kind, parent);
        if rows.is_empty() {
            return;
        }
        unsafe {
            SetFocus(self.hwnd());
        }
        self.hot = None;
        self.hint.cancel(self.hwnd(), HINT);
        self.menu = Some(Actions {
            kind,
            rows,
            anchor,
            parent,
            focus: None,
            top: 0,
            item: self.history.selected,
        });
        self.layout();
    }
    pub(super) fn menu_from_button(&mut self, op: Op) {
        let anchor = self
            .hits
            .iter()
            .find(|(_, item)| *item == op)
            .map_or((self.w - 45, 132), |(r, _)| (r.0 + r.2, r.1 + r.3 + 3));
        let kind = match op {
            Op::FaceMenu => KindOfMenu::Faces,
            Op::Groups => KindOfMenu::Groups,
            Op::SlotList => KindOfMenu::Slots,
            _ if self.multiple() => KindOfMenu::Selection,
            _ => KindOfMenu::Item,
        };
        self.open_menu(kind, anchor, None);
    }
    pub(super) fn dismiss_menu(&mut self) {
        if self.menu.take().is_some() {
            self.hot = None;
            self.hint.cancel(self.hwnd(), HINT);
            self.layout();
        }
    }
    fn parent_menu(&mut self) {
        let Some(m) = self.menu.as_ref() else { return };
        if let Some(i) = m.parent {
            self.open_menu(
                if self.multiple() {
                    KindOfMenu::Selection
                } else {
                    KindOfMenu::Item
                },
                m.anchor,
                None,
            );
            if let Some(m) = self.menu.as_mut() {
                m.focus = Some(i);
            }
        } else {
            self.dismiss_menu();
        }
    }
    pub(super) fn choose_command(&mut self, i: usize) {
        let Some(m) = self.menu.as_ref() else { return };
        let Some(row) = m.rows.get(i) else { return };
        let command = row.command;
        let target = m.item;
        let anchor = m.anchor;
        if row.branch() {
            let kind = if matches!(command, Command::Run(Op::SlotList)) {
                KindOfMenu::Slots
            } else {
                KindOfMenu::Groups
            };
            self.open_menu(kind, anchor, Some(i));
            return;
        }
        if matches!(command, Command::Parent) {
            self.parent_menu();
            return;
        }
        self.dismiss_menu();
        match command {
            Command::Run(op) => self.run(op),
            Command::Task(p) => self.prompt(p),
            Command::NewSlot => {
                if target > 0 && self.history.selected == target {
                    if let Some(pos) = self.resize_slots(true) {
                        self.update(Edit::Slot(pos, target));
                    }
                }
            }
            Command::Slot(pos) => {
                let stored = self.history.page.slot(pos);
                let id = if stored == target { 0 } else { target };
                if stored != 0 {
                    self.prompt(Prompt::Slot(pos, id))
                } else {
                    self.update(Edit::Slot(pos, id))
                }
            }
            Command::Tag(key) => {
                if !self.multiple()
                    && self
                        .item()
                        .is_some_and(|e| e.id == target && e.labels.contains(&key))
                {
                    self.update(Edit::Tag(target, key, false));
                } else {
                    self.collect_to(Shelf::Label(key));
                }
            }
            Command::Parent => {}
        }
    }
    pub(super) fn menu_step(&mut self, step: isize) {
        let Some(m) = self.menu.as_ref() else { return };
        let n = m.capacity(self);
        let end = m.rows.len().saturating_sub(n);
        let current = m.top;
        let m = self.menu.as_mut().unwrap();
        m.top = current.saturating_add_signed(step).min(end);
        m.focus = None;
        self.hot = None;
        self.invalidate();
    }
    pub(super) fn menu_key(&mut self, vk: u16) {
        let Some(m) = self.menu.as_ref() else { return };
        if m.kind == KindOfMenu::FaceCell {
            let op = match vk {
                VK_DELETE => Some(Op::Face(Manage::Delete)),
                67 if unsafe { GetKeyState(VK_CONTROL as i32) < 0 } => Some(Op::CopyText),
                VK_RETURN if m.focus.is_none() && !matches!(self.hot, Some(Op::MenuItem(_))) => {
                    Some(Op::Use)
                }
                _ => None,
            };
            if let Some(op) = op {
                self.dismiss_menu();
                self.run(op);
                return;
            }
        }
        let n = m.rows.len();
        let count = m.capacity(self);
        let focus = m.focus.or_else(|| {
            if let Some(Op::MenuItem(i)) = self.hot {
                Some(i)
            } else {
                None
            }
        });
        let next = match vk {
            VK_ESCAPE | VK_LEFT => return self.parent_menu(),
            VK_RETURN | VK_SPACE | VK_RIGHT => {
                if let Some(i) = focus {
                    if vk != VK_RIGHT || m.rows.get(i).is_some_and(Row::branch) {
                        self.choose_command(i);
                    }
                }
                return;
            }
            VK_UP => (focus.unwrap_or(0) + n - 1) % n,
            VK_DOWN | VK_TAB => focus.map_or(m.top, |i| (i + 1) % n),
            VK_HOME => 0,
            VK_END => n - 1,
            VK_PRIOR => focus.unwrap_or(m.top).saturating_sub(count),
            VK_NEXT => (focus.unwrap_or(m.top) + count).min(n - 1),
            _ => return,
        };
        let m = self.menu.as_mut().unwrap();
        m.focus = Some(next);
        m.top = m.top.min(next).max((next + 1).saturating_sub(count));
        self.hot = None;
        self.invalidate();
    }
}
