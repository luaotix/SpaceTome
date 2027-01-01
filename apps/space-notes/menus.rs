//! Native popup tracking, with the original paper palette and menu hierarchy.
use super::*;
use chrome::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU};

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum MenuKind {
    Files,
    Split,
    Font,
    Paper,
    More,
    Tab,
    Editor,
}

pub(super) enum MenuItem {
    Run(Action),
    Open(String),
    Replace(String),
    Append(String),
    Rename,
    MoveToTrash,
    RemovePane,
    CloseTab,
    NewPane,
    Search,
    ChoosePaper(usize),
    ParagraphGap(i32),
    FontSize(i32),
    UpdatePreset(String),
    ClearMarks,
    Bold,
    Clean,
    SavePreset,
    ApplyPreset([i32; 4]),
    RemovePreset(String),
    Undo,
    Redo,
    Copy,
    Cut,
    Paste,
    All,
    FocusPane(usize),
    OpenTrash,
    NewInCurrentPane,
    RenamePreset(String),
}
struct Entry {
    label: String,
    action: Option<MenuItem>,
    submenu: Vec<Entry>,
    enabled: bool,
    checked: bool,
    paper: Option<usize>,
}
impl Entry {
    fn command(label: impl Into<String>, action: MenuItem) -> Self {
        Self {
            label: label.into(),
            action: Some(action),
            submenu: vec![],
            enabled: true,
            checked: false,
            paper: None,
        }
    }
    fn group(label: impl Into<String>, items: Vec<Self>) -> Self {
        Self {
            label: label.into(),
            action: None,
            submenu: items,
            enabled: true,
            checked: false,
            paper: None,
        }
    }
    fn line() -> Self {
        Self::group("", vec![])
    }
    fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }
    fn enabled(mut self, value: bool) -> Self {
        self.enabled = value;
        self
    }
}

struct MenuPaint {
    entries: Vec<Entry>,
    dpi: i32,
    font: HFONT,
    background: space_platform::gdi::Object,
}
thread_local! {static MENU:RefCell<Option<MenuPaint>>=const{RefCell::new(None)};}
impl MenuPaint {
    fn s(&self, n: i32) -> i32 {
        n * self.dpi / 96
    }
    unsafe fn build(&mut self, rows: Vec<Entry>) -> Option<space_platform::window::Menu> {
        let menu = space_platform::window::Menu::popup();
        let handle = menu.raw();
        if handle == 0 {
            return None;
        }
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND,
            hbrBack: self.background.raw(),
            ..zeroed()
        };
        SetMenuInfo(handle, &info);
        for mut entry in rows {
            if entry.label.is_empty() {
                AppendMenuW(handle, MF_SEPARATOR, 0, null());
                continue;
            }
            let mut flags = MF_OWNERDRAW;
            if !entry.enabled {
                flags |= MF_GRAYED;
            }
            let sub = if entry.submenu.is_empty() {
                None
            } else {
                flags |= MF_POPUP;
                Some(self.build(std::mem::take(&mut entry.submenu))?)
            };
            let id = self.entries.len() + 1;
            let command = sub.as_ref().map_or(id, |m| m.raw() as usize);
            if AppendMenuW(handle, flags, command, id as *const u16) == 0 {
                return None;
            }
            if let Some(sub) = sub {
                sub.into_raw();
            } // Parent menu now owns it.
            self.entries.push(entry);
        }
        Some(menu)
    }
    unsafe fn draw(&self, item: &DRAWITEMSTRUCT, row: &Entry) {
        let dc = item.hDC;
        let state = SaveDC(dc);
        SetBkMode(dc, TRANSPARENT as i32);
        let r = item.rcItem;
        let selected = item.itemState & ODS_SELECTED != 0 && row.enabled;
        fill(
            dc,
            r,
            if selected {
                canvas::blend(skin::ui().card, skin::ui().blue, 0.14)
            } else {
                skin::ui().card
            },
        );
        if let Some(stops) = skin::controls()
            .and_then(|p| p.surface(0))
            .filter(|_| !selected)
        {
            space_platform::gdi::menu_background(dc, r, stops);
        }
        paper_menu(dc, r, selected, |n| self.s(n));
        let mark = area(r.left, r.top, r.left + self.s(24), r.bottom);
        if row.checked {
            if let Some(v) = Vector::new(dc) {
                v.glyph(
                    mark,
                    self.dpi as f32 / 96.,
                    Glyph::Check,
                    skin::ui().accent,
                    false,
                );
            }
        }
        let mut left = mark.right + self.s(3);
        if let Some(which) = row.paper {
            let top = (r.top + r.bottom - self.s(18)) / 2;
            let swatch = area(left, top, left + self.s(18), top + self.s(18));
            canvas::background(dc, swatch, PAPERS[which].1, 0, 0);
            let brush = space_platform::gdi::Object::solid(rgb(skin::ui().line));
            FrameRect(dc, &swatch, brush.raw());
            left = swatch.right + self.s(8);
        }
        let color = if row.enabled {
            skin::ui().text
        } else {
            skin::ui().muted
        };
        let (label, shortcut) = row.label.split_once('\t').unwrap_or((&row.label, ""));
        let text = area(left, r.top, r.right - self.s(14), r.bottom);
        words(
            dc,
            self.font,
            text,
            label,
            color,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
        );
        if !shortcut.is_empty() {
            words(
                dc,
                self.font,
                text,
                shortcut,
                if selected {
                    skin::ui().accent
                } else {
                    skin::ui().muted
                },
                DT_RIGHT | DT_SINGLELINE | DT_VCENTER,
            );
        }
        RestoreDC(dc, state);
    }
}
// The native popup runs a nested loop while App is borrowed. Only a numeric
// item index travels through USER32. No document or App references cross it.
pub(super) unsafe fn owner_draw(h: HWND, m: u32, l: isize) -> Option<isize> {
    if l == 0 {
        return None;
    }
    MENU.with(|slot| {
        let borrow = slot.try_borrow().ok()?;
        let menu = borrow.as_ref()?;
        if m == WM_MEASUREITEM {
            let measure_item = &mut *(l as *mut MEASUREITEMSTRUCT);
            if measure_item.CtlType != ODT_MENU {
                return None;
            }
            let row = menu.entries.get(measure_item.itemData.checked_sub(1)?)?;
            let window_dc = space_platform::gdi::WindowDc::get(h);
            let dc = window_dc.raw();
            let mut width = menu.s(42 + if row.paper.is_some() { 26 } else { 0 });
            for (index, part) in row.label.split('\t').enumerate() {
                if index != 0 {
                    width += menu.s(30);
                }
                width += measure(dc, menu.font, part).cx;
            }
            measure_item.itemHeight = menu.s(27) as u32;
            measure_item.itemWidth = width.clamp(menu.s(88), menu.s(500)) as u32;
        } else {
            let item = &*(l as *const DRAWITEMSTRUCT);
            if item.CtlType != ODT_MENU {
                return None;
            }
            menu.draw(item, menu.entries.get(item.itemData.checked_sub(1)?)?);
        }
        Some(1)
    })
}
fn spacing(n: i32) -> String {
    let suffix = match n {
        0 => "（无间距）",
        25 => "（默认）",
        _ => "",
    };
    format!("{} pt{suffix}", n as f32 / 2.)
}

impl App {
    fn presets(&self) -> Vec<Entry> {
        use MenuItem::*;
        let mut items = vec![];
        if self.session.presets.is_empty() {
            items.push(Entry::group("暂无已保存的位置", vec![]).enabled(false));
        }
        let mut manage = vec![];
        for (name, &bounds) in &self.session.presets {
            items.push(
                Entry::command(
                    format!("{name}\t{}×{}", grouped(bounds[2]), grouped(bounds[3])),
                    ApplyPreset(bounds),
                )
                .checked(bounds == self.session.bounds),
            );
            manage.push(Entry::group(
                name,
                vec![
                    Entry::command("更新为当前位置和大小", UpdatePreset(name.clone())),
                    Entry::command("重命名…", RenamePreset(name.clone())),
                    Entry::command("删除…", RemovePreset(name.clone())),
                ],
            ));
        }
        items.push(Entry::line());
        items.push(Entry::command("保存当前位置和大小…", SavePreset));
        if !manage.is_empty() {
            items.push(Entry::group("管理已存位置", manage));
        }
        items.push(Entry::command("恢复默认位置与大小", ApplyPreset([0; 4])));
        items
    }
    fn options(&self, kind: MenuKind) -> std::io::Result<Vec<Entry>> {
        use MenuItem::*;
        let d = &self.docs[&self.current_file()];
        let tab = self.session.tab();
        let mut rows = vec![];
        match kind {
            MenuKind::Files => {
                rows.push(Entry::command("新建便笺…\tCtrl+N", Run(Action::New)));
                let files = self.store.list()?;
                if !files.is_empty() {
                    rows.push(Entry::line());
                }
                for f in files {
                    let open = self.session.tabs_using(&f).next().is_some();
                    rows.push(Entry::command(title(&f), Open(f.clone())).checked(open));
                }
                rows.push(Entry::line());
                rows.push(Entry::group(
                    "管理文件",
                    vec![
                        Entry::command("删除当前文件…", MoveToTrash)
                            .enabled(self.session.is_free_tab() && !self.helping),
                        Entry::command("打开便笺回收站", OpenTrash)
                            .enabled(self.store.trash.is_dir()),
                    ],
                ));
            }
            MenuKind::Split => {
                let count = tab.files.len();
                for (i, file) in tab.files.iter().enumerate() {
                    let side = match count {
                        1 => "当前文件",
                        2 => ["左栏", "右栏"][i],
                        _ => ["左栏", "中栏", "右栏"][i],
                    };
                    rows.push(
                        Entry::command(format!("{side}：{}", title(file)), FocusPane(i))
                            .checked(i == tab.active_pane),
                    );
                }
                rows.push(Entry::line());
                let files = self.store.list()?;
                let choices = |add: bool| {
                    let mut list = vec![Entry::command(
                        "新建便笺…",
                        if add { NewPane } else { NewInCurrentPane },
                    )];
                    if !files.is_empty() {
                        list.push(Entry::line());
                    }
                    for file in &files {
                        let used = tab.files.contains(file);
                        let suffix = if !add && *file == tab.files[tab.active_pane] {
                            "（当前栏）"
                        } else if used {
                            "（已在本标签）"
                        } else {
                            ""
                        };
                        let action = if add {
                            Append(file.clone())
                        } else {
                            Replace(file.clone())
                        };
                        list.push(
                            Entry::command(format!("{}{suffix}", title(file)), action)
                                .enabled(!used)
                                .checked(!used && self.session.tabs_using(file).next().is_some()),
                        );
                    }
                    list
                };
                if self.session.can_add_pane() {
                    rows.push(Entry::group("右侧加一栏", choices(true)));
                }
                rows.push(Entry::group("更换当前栏文件", choices(false)));
                if count > 1 {
                    rows.push(Entry::line());
                    rows.push(Entry::command(
                        if count == 2 {
                            "交换左右栏"
                        } else {
                            "轮换三栏位置"
                        },
                        Run(Action::Swap),
                    ));
                    rows.push(Entry::command("移出当前栏", RemovePane));
                }
            }
            MenuKind::Tab => {
                rows = vec![
                    Entry::command("重命名当前文件…\tF2", Rename),
                    Entry::command("删除当前文件…", MoveToTrash),
                    Entry::line(),
                    Entry::command("关闭标签\tCtrl+W", CloseTab),
                ]
            }
            MenuKind::Font => {
                for size in 12..=30 {
                    rows.push(
                        Entry::command(format!("{size} pt"), FontSize(size))
                            .checked(d.prefs.size == size),
                    );
                }
            }
            MenuKind::Paper if skin::reading().is_some() => {
                let mut hint = Entry::command(
                    "整窗跟随中 · 请在模块外观恢复纸张",
                    ChoosePaper(d.prefs.paper),
                );
                hint.enabled = false;
                rows.push(hint);
            }
            MenuKind::Paper => {
                for (i, (name, _)) in PAPERS.iter().enumerate() {
                    let mut item =
                        Entry::command(*name, ChoosePaper(i)).checked(d.prefs.paper == i);
                    item.paper = Some(i);
                    rows.push(item);
                }
            }
            MenuKind::More => {
                let mut steps = vec![0, 5, 10, 15, 20, 25, 30, 35, 40, 50, 60];
                let gap = d.prefs.gap;
                if !steps.contains(&gap) {
                    steps.push(gap);
                }
                let options = steps
                    .into_iter()
                    .map(|n| Entry::command(spacing(n), ParagraphGap(n)).checked(n == gap))
                    .collect();
                rows.push(
                    Entry::command("显示段号\tCtrl+Shift+L", Run(Action::Numbers))
                        .checked(!self.helping && d.prefs.numbers)
                        .enabled(!self.helping),
                );
                let title = if self.helping {
                    "段间距".into()
                } else {
                    format!("段间距（{}）", spacing(gap))
                };
                rows.push(Entry::group(title, options).enabled(!self.helping));
                rows.push(Entry::line());
                rows.push(Entry::group("便笺窗口位置", self.presets()));
            }
            MenuKind::Editor => {
                rows = vec![
                    Entry::command("保存当前栏\tCtrl+S", Run(Action::Save)),
                    Entry::line(),
                    Entry::command("撤销\tCtrl+Z", Undo),
                    Entry::command("重做\tCtrl+Y", Redo),
                    Entry::line(),
                    Entry::command("剪切\tCtrl+X", Cut),
                    Entry::command("复制\tCtrl+C", Copy),
                    Entry::command("粘贴\tCtrl+V", Paste),
                    Entry::command("全选\tCtrl+A", All),
                    Entry::line(),
                    Entry::command("加粗\tCtrl+B", Bold),
                    Entry::command("清理空白行\tCtrl+E", Clean),
                    Entry::command("查找\tCtrl+F", Search),
                    Entry::command("清除本栏段落标记", ClearMarks)
                        .enabled(!d.prefs.marks.is_empty()),
                    Entry::command("恢复默认字号", FontSize(16)),
                ];
            }
        }
        Ok(rows)
    }
    pub(super) unsafe fn show_menu(&mut self, kind: MenuKind) {
        self.hide_tip();
        let options = match self.options(kind) {
            Ok(items) => items,
            Err(e) => {
                self.alert(&e.to_string());
                return;
            }
        };
        let mut menu = MenuPaint {
            dpi: self.dpi,
            font: self.fonts.normal.raw(),
            entries: vec![],
            background: space_platform::gdi::Object::solid(rgb(skin::ui().card)),
        };
        let Some(handle) = menu.build(options) else {
            return;
        };
        let mut pt = zeroed();
        let mut flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        self.ensure_hits();
        let button = Action::Menu(kind);
        if let Some(&(r, _)) = self.hits.zones.iter().find(|(_, a)| *a == button) {
            let right = matches!(kind, MenuKind::More | MenuKind::Split);
            if right {
                flags |= TPM_RIGHTALIGN;
            }
            pt = POINT {
                x: if right { r.right } else { r.left },
                y: r.bottom,
            };
            ClientToScreen(self.h, &mut pt);
            self.pressed = Some(button);
            self.menu_open = true;
            let window_dc = space_platform::gdi::WindowDc::get(self.h);
            let dc = window_dc.raw();
            let width = client(self.h).right;
            let mut hits = std::mem::take(&mut self.hits);
            hits.zones.retain(|(r, _)| r.top >= self.toolbar);
            canvas::buffered(dc, width, self.toolbar, |dc| {
                self.compose_toolbar(&mut hits, dc, width, true)
            });
            self.hits = hits;
        } else {
            GetCursorPos(&mut pt);
        }
        MENU.with(|slot| slot.replace(Some(menu)));
        let choice = self.modal(|h| TrackPopupMenu(handle.raw(), flags, pt.x, pt.y, 0, h, null()));
        drop(handle);
        let menu = MENU.with(|slot| slot.take()).unwrap();
        self.pressed = None;
        self.menu_open = false;
        self.set_hover(None);
        self.repaint();
        if choice > 0 {
            if let Some(item) = menu
                .entries
                .into_iter()
                .nth(choice as usize - 1)
                .filter(|e| e.enabled)
                .and_then(|e| e.action)
            {
                self.run_menu_item(item);
            }
        }
    }
    pub(super) unsafe fn run_menu_item(&mut self, item: MenuItem) {
        use MenuItem::*;
        let file = self.current_file();
        let h = self.docs[&file].h;
        match item {
            Run(a) => self.action(a),
            Open(file) => self.open_file(file, OpenTarget::Tab),
            Append(file) => self.open_file(file, OpenTarget::AddPane),
            Replace(file) => self.open_file(file, OpenTarget::ReplacePane),
            NewPane => self.new_file(OpenTarget::AddPane),
            RemovePane => self.replace_current_pane(None),
            Rename => self.move_current_file(FileOperation::Rename),
            MoveToTrash => self.move_current_file(FileOperation::Recycle),
            CloseTab => self.close_tab(self.session.active_tab),
            Search => self.find_bar(true),
            ChoosePaper(paper) => {
                if skin::reading().is_some() {
                    return;
                }
                let doc = self.docs.get_mut(&file).unwrap();
                doc.prefs.paper = paper;
                doc.format(true);
                self.layout();
            }
            ParagraphGap(gap) => {
                for name in &self.session.tab().files {
                    let d = self.docs.get_mut(name).unwrap();
                    d.prefs.gap = gap;
                    d.reflow()
                }
                self.repaint();
            }
            ClearMarks => {
                let doc = self.docs.get_mut(&file).unwrap();
                doc.prefs.marks.clear();
                doc.format(true);
                self.repaint();
            }
            FontSize(size) => {
                self.set_font_size(&file, size);
                self.focus();
            }
            Bold => {
                edit::bold(h);
                self.changed(h);
            }
            Clean => {
                let (a, b) = edit::range(h);
                if let Some((a, b, text)) = edit::clean(&edit::raw(h), a, b) {
                    edit::replace(h, a, b, &text);
                    self.changed(h);
                }
            }
            SavePreset => {
                if let Some(key) = self.prompt("保存窗口预设", "") {
                    let key = key.trim();
                    if key.is_empty() {
                        return;
                    }
                    self.remember();
                    self.session.presets.insert(key.into(), self.session.bounds);
                }
            }
            ApplyPreset(v) => {
                let [x, y, w, t] = bounds(v);
                MoveWindow(self.h, x, y, w, t, 1);
                self.layout();
            }
            UpdatePreset(key) => {
                self.remember();
                if self.question(
                    &format!("用当前位置和大小更新「{key}」？"),
                    Question::UpdatePreset,
                ) == IDYES
                {
                    self.session.presets.insert(key, self.session.bounds);
                }
            }
            RemovePreset(key) => {
                if self.question(
                    &format!("删除已保存的位置「{key}」？\n不会删除便笺文件。"),
                    Question::DeletePreset,
                ) == IDYES
                {
                    self.session.presets.remove(&key);
                }
            }
            RenamePreset(key) => {
                if let Some(name) = self.prompt("重命名窗口预设", &key) {
                    let name = name.trim();
                    if !name.is_empty() && !self.session.presets.contains_key(name) {
                        if let Some(value) = self.session.presets.remove(&key) {
                            self.session.presets.insert(name.into(), value);
                        }
                    }
                }
            }
            FocusPane(i) => {
                self.session.tab_mut().active_pane = i;
                self.focus();
                self.repaint();
            }
            NewInCurrentPane => self.new_file(OpenTarget::ReplacePane),
            OpenTrash => {
                use std::os::windows::ffi::OsStrExt;
                let path = self
                    .store
                    .trash
                    .as_os_str()
                    .encode_wide()
                    .chain(Some(0))
                    .collect::<Vec<_>>();
                let result = windows_sys::Win32::UI::Shell::ShellExecuteW(
                    self.h,
                    wide("open").as_ptr(),
                    path.as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
                if result <= 32 {
                    self.alert("无法打开便笺回收站。")
                }
            }
            All => edit::select(h, 0, -1),
            Copy => {
                SendMessageW(h, WM_COPY, 0, 0);
            }
            Undo | Redo | Cut | Paste => {
                let code = match item {
                    Undo => WM_UNDO,
                    Redo => 0x454,
                    Cut => WM_CUT,
                    Paste => WM_PASTE,
                    _ => unreachable!(),
                };
                SendMessageW(h, code, 0, 0);
                self.changed(h);
            }
        }
        self.later(TIMER_SESSION, 600);
    }
    pub(super) unsafe fn adjust_font(&mut self, file: &str, delta: i32) {
        self.set_font_size(file, self.docs[file].prefs.size + delta)
    }
    unsafe fn set_font_size(&mut self, file: &str, size: i32) {
        if let Some(d) = self.docs.get_mut(file) {
            let size = size.clamp(12, 30);
            if size == d.prefs.size {
                return;
            }
            d.prefs.size = size;
            d.reflow();
            self.repaint();
            self.later(TIMER_SESSION, 600);
        }
    }
    pub unsafe fn show_context_menu(&mut self, h: HWND, x: i32, y: i32) {
        if self.ime || self.helping {
            return;
        }
        if let Some(i) = self
            .session
            .tab()
            .files
            .iter()
            .position(|s| self.docs[s].h == h)
        {
            self.session.tab_mut().active_pane = i;
            SetFocus(h);
            self.show_menu(MenuKind::Editor);
        } else if let Some(Action::Tab(i)) = self.zone(x, y) {
            if i >= 2 && self.switch_tab(i) {
                self.show_menu(MenuKind::Tab)
            }
        } else if let Some(Action::Menu(kind)) = self.zone(x, y) {
            self.show_menu(kind)
        }
    }
    pub unsafe fn middle_click(&mut self, x: i32, y: i32) {
        if !self.ime {
            if let Some(Action::Tab(i)) = self.zone(x, y) {
                self.close_tab(i)
            }
        }
    }
}
