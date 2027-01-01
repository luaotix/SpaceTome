use super::*;
use crate::{native::wide, view};
use space_platform::{clipboard, window::Menu};
use windows_sys::Win32::UI::Controls::EM_REPLACESEL;

pub(super) fn disabled() -> bool {
    MODEL.with(|m| m.borrow().disabled)
}
pub(super) fn mode_commands() -> [(u16, &'static str, bool); 2] {
    use crate::commands::{title, THIRD, WORD};
    let modes = MODEL.with(|m| m.borrow().modes);
    [
        (WORD, title(WORD), modes.word),
        (THIRD, title(THIRD), modes.third),
    ]
}

pub(crate) fn menu(h: HWND, items: &[(u32, &str)]) -> u32 {
    unsafe {
        let menu = Menu::popup();
        if menu.raw() == 0 {
            return 0;
        }
        let (scale, custom) = context_style(h);
        let background = Object::solid(rgb(view::appearance::host().card));
        if custom {
            let info = MENUINFO {
                cbSize: size_of::<MENUINFO>() as _,
                fMask: MIM_BACKGROUND | MIM_STYLE,
                dwStyle: MNS_NOCHECK,
                hbrBack: background.raw(),
                ..zeroed()
            };
            SetMenuInfo(menu.raw(), &info);
        }
        for &(id, label) in items {
            AppendMenuW(
                menu.raw(),
                if id == 0 { MF_SEPARATOR } else { MF_STRING },
                id as _,
                wide(label).as_ptr(),
            );
            if custom && id != 0 {
                let info = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as _,
                    fMask: MIIM_FTYPE,
                    fType: MFT_OWNERDRAW,
                    ..zeroed()
                };
                SetMenuItemInfoW(menu.raw(), id, 0, &info);
            }
        }
        let previous = CONTEXT.replace(Some((
            scale,
            items
                .iter()
                .map(|&(id, name)| (id, name.to_owned()))
                .collect(),
        )));
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        let result = TrackPopupMenuEx(
            menu.raw(),
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            h,
            null(),
        ) as u32;
        CONTEXT.set(previous);
        drop(menu);
        result
    }
}
type ContextLabels = (f64, Vec<(u32, String)>);
thread_local! {static CONTEXT:RefCell<Option<ContextLabels>>=const{RefCell::new(None)};}
unsafe fn context_style(h: HWND) -> (f64, bool) {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as _,
        ..zeroed()
    };
    let custom = SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        hc.cbSize,
        (&mut hc as *mut HIGHCONTRASTW).cast(),
        0,
    ) != 0
        && hc.dwFlags & HCF_HIGHCONTRASTON == 0;
    (
        style().scale() * windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h).max(96) as f64 / 96.,
        custom,
    )
}
pub(crate) unsafe fn paint_menu(msg: u32, lp: isize) -> bool {
    use windows_sys::Win32::UI::Controls::{
        DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU,
    };
    if lp == 0 {
        return false;
    }
    CONTEXT.with_borrow(|ctx| {
        let Some((scale, items)) = ctx else {
            return false;
        };
        if msg == WM_MEASUREITEM {
            let item = &mut *(lp as *mut MEASUREITEMSTRUCT);
            if item.CtlType != ODT_MENU {
                return false;
            }
            let chars = items
                .iter()
                .map(|(_, t)| t.chars().count())
                .max()
                .unwrap_or(8);
            item.itemWidth = ((34 + 16 * chars.clamp(9, 27)) as f64 * scale).ceil() as u32;
            item.itemHeight = (36. * scale).ceil() as u32;
        } else {
            let item = &*(lp as *const DRAWITEMSTRUCT);
            if item.CtlType != ODT_MENU {
                return false;
            }
            let Some((_, name)) = items.iter().find(|(id, _)| *id == item.itemID) else {
                return false;
            };
            let r = item.rcItem;
            let dc = item.hDC;
            let saved = SaveDC(dc);
            SetViewportOrgEx(dc, r.left, r.top, std::ptr::null_mut());
            let c = Canvas::new(dc, *scale, false);
            let width = ((r.right - r.left) as f64 / scale).round() as i32;
            let p = view::appearance::host();
            let hot = item.itemState & ODS_SELECTED != 0;
            c.block(Box2(0, 0, width + 1, 37), p.card, 0);
            if let Some(stops) = p.surface(items.len() as i32 * 36) {
                SetViewportOrgEx(dc, 0, 0, std::ptr::null_mut());
                space_platform::gdi::menu_background(dc, r, stops);
                SetViewportOrgEx(dc, r.left, r.top, std::ptr::null_mut());
            }
            if p.tactile() {
                c.surface(Box2(7, 0, 1, 37), 0xd99c85, 0);
                c.surface(Box2(9, 35, width - 10, 1), p.paper, 0);
                if hot {
                    c.keycap(Box2(9, 2, width - 13, 31), space_theme::Finish::Mint, 5);
                }
            } else if hot {
                c.surface(Box2(4, 2, width - 8, 32), p.hover, 7)
            }
            label(
                &c,
                Box2(14, 0, width - 28, 36),
                name,
                14,
                if hot { p.strong } else { p.ink },
                DT_LEFT,
                false,
            );
            RestoreDC(dc, saved);
        }
        true
    })
}
impl State {
    pub(super) fn refresh(&mut self) {
        self.rebuild(0, false, false);
        self.focus();
    }
    pub(super) fn main_page(&mut self, tab: Option<Tab>) {
        if self.page == Page::Settings {
            self.origin = Origin::External;
            self.find_return = None;
        }
        self.remember();
        self.expanded = tab;
        self.page = Page::Main;
        self.scope = Scope::Auto;
        self.clear_filters();
        self.query.clear();
        window::set(self.edits[0], "");
        self.refresh();
    }
    fn escape(&mut self) {
        if self.decorating() {
            self.desk_action(desk::Action::Cancel);
        } else if self.desk_group().is_some() {
            self.desk_action(desk::Action::Close);
        } else if self.picker.take().is_some() {
            self.refresh();
        } else if self.page == Page::History {
            self.perform(Op::ToggleHistory);
        } else if self.page == Page::Settings {
            self.settings_back();
        } else if self.page != Page::Main || self.search() && self.expanded.is_some() {
            self.main_page(self.expanded);
        } else if self.display().is_some() {
            self.main_page(None);
        } else {
            self.dismiss(true);
        }
    }
    fn google(&mut self) {
        if self.term().trim().is_empty() {
            self.scope = if self.scope == Scope::Google {
                Scope::Auto
            } else {
                Scope::Google
            };
            self.picker = None;
            self.page = Page::Main;
            self.refresh();
        } else {
            self.dispatch(
                prefs::google(self.term()),
                false,
                None,
                "无法打开默认浏览器",
            );
        }
    }
    fn files(&mut self) {
        self.scope = if self.scope == Scope::Google {
            Scope::Auto
        } else if self.file_mode || self.scope == Scope::Files {
            if self.query.trim_start().starts_with('>') {
                self.query = self.term().to_string();
                window::set(self.edits[0], &self.query);
            }
            Scope::Apps
        } else {
            Scope::Files
        };
        self.page = Page::Main;
        self.picker = None;
        self.refresh();
    }
    pub(super) fn error(&mut self, message: &str) {
        self.notice = message.into();
        self.arrange(false);
    }
    fn command(&mut self, id: u16) {
        if self.preview.is_some()
            && !matches!(
                id,
                catalog::SETTINGS
                    | catalog::MACHINE
                    | catalog::DASHBOARD
                    | catalog::EXPAND
                    | catalog::RUN_STATE
                    | view::APPEARANCE
            )
        {
            let label = self
                .tool(id)
                .map(|row| row.name.clone())
                .unwrap_or_else(|| "功能模块".into());
            return self.preview_target(&label);
        }
        match id {
            catalog::CLIP
            | catalog::CLIP_EMOJI
            | catalog::CLIP_SYMBOLS
            | catalog::CLIP_KAOMOJI
            | catalog::SNIPPETS
            | catalog::NEW_SNIPPET
            | catalog::FAVORITES
            | catalog::CLIP_KEYS
            | catalog::SNIPPET_PREFS => {
                let target = self.previous;
                // Keep foreground until the destination is ready. Its paste
                // target belongs to the original application.
                crate::clip::launch(target, id);
                self.auto_hide(false);
            }
            catalog::SETTINGS => self.perform(Op::Settings),
            catalog::MACHINE => self.main_page(Some(Tab::Monitor)),
            catalog::DASHBOARD => self.perform(Op::Section(Section::Dashboard)),
            catalog::SITE => self.perform(Op::Edit(Editor::Site)),
            catalog::FILES => self.perform(Op::Edit(Editor::Type)),
            catalog::DISPLAY => self.perform(Op::MonitorSettings(1)),
            catalog::ADAPTER => self.perform(Op::MonitorSettings(2)),
            catalog::TRAFFIC => self.perform(Op::MonitorSettings(4)),
            catalog::HOTKEY => self.perform(Op::Section(Section::Keys)),
            catalog::KEY_MODES => self.perform(Op::Section(Section::Control)),
            catalog::EXPAND => self.main_page(Some(Tab::Today)),
            catalog::RUN_STATE => self.perform(Op::Section(Section::Dashboard)),
            view::SYS_SETTINGS => self.perform(Op::MonitorSettings(0)),
            view::SYS_ALERTS => self.perform(Op::MonitorSettings(3)),
            view::APPEARANCE => self.perform(Op::Section(Section::Appearance)),
            catalog::CLIP_STATS if self.service.is_some() && crate::clip::report() => {
                self.auto_hide(false)
            }
            catalog::WRITING | catalog::SOUND_HISTORY | catalog::CLIP_STATS | catalog::STORAGE => {
                let page = match id {
                    catalog::WRITING => service::Page::Writing,
                    catalog::CLIP_STATS => service::Page::Clipboard,
                    catalog::STORAGE => service::Page::Storage,
                    _ => service::Page::Sound,
                };
                let request = Request::Show {
                    visit: service::Visit::new((!self.pinned).then_some(self.previous)),
                    page,
                    checkpoint: !crate::space_input::paused(),
                };
                if self
                    .service
                    .as_ref()
                    .is_some_and(|tx| tx.send(request).is_ok())
                {
                    self.auto_hide(false);
                } else {
                    self.error("迹录服务当前不可用");
                }
            }
            view::PAUSE | view::KEY_PAUSE | view::SAVE_STATS | view::RELOAD => {
                unsafe {
                    frame::queue(id);
                }
                self.stats.last_input = None;
                self.invalidate();
            }
            _ if mode_commands().iter().any(|c| c.0 == id) => {
                unsafe {
                    frame::queue(id);
                }
                self.invalidate();
            }
            _ => {
                self.auto_hide(false);
                unsafe {
                    frame::queue(id);
                }
            }
        }
    }
    fn opened(&mut self, row: &Row) {
        if !matches!(row.source, Source::Disk(_)) {
            self.cfg.opened(&row.id, &self.query, &row.tokens);
        }
        if std::mem::take(&mut self.pending_query) {
            self.cfg.remember(&self.query);
        }
        self.persist();
    }
    fn launch(&mut self, row: Row) {
        if self.preview.is_some() && !matches!(row.source, Source::Tool(_)) {
            // Model a successful launch in the trial's own history. The next
            // visit to the card case should pick up the item just selected.
            self.opened(&row);
            self.desk.opened = None;
            self.main_page(None);
            self.preview_target(&row.name);
            return;
        }
        let path = match row.source {
            Source::SnippetTag { id, .. } => {
                let target = self.previous;
                self.opened(&row);
                crate::clip::open_label(target, id);
                self.auto_hide(false);
                return;
            }
            Source::Tool(id) => {
                self.opened(&row);
                self.command(id);
                return;
            }
            Source::App(_) => (catalog::supported(&row.path)
                || row.path.starts_with(r"shell:AppsFolder\"))
            .then(|| row.path.clone()),
            Source::Web { .. } => prefs::url(&row.path),
            Source::Disk(_) => Path::new(&row.path).is_absolute().then(|| row.path.clone()),
        };
        let error = if matches!(row.source, Source::Web { .. }) {
            "网址无效或无法打开默认浏览器"
        } else {
            "无法打开此项，请检查路径或在设置中重新扫描"
        };
        if let Some(path) = path {
            self.dispatch(path, false, Some(row), error);
        } else {
            self.error(error);
        }
    }
    fn locate(&mut self, row: &Row) {
        self.dispatch(row.path.clone(), true, None, "无法定位此项");
    }
    fn copy(&mut self, row: &Row) {
        if self.preview.is_some() {
            return self.preview_target(&row.name);
        }
        if let Some(data) = clipboard::Data::text(&row.path) {
            if let Some(clip) = clipboard::Opened::new(self.h) {
                if clip.empty() && clip.put(data) {
                    self.auto_hide(true);
                    return;
                }
            }
        }
        self.error("剪贴板暂时不可用");
    }
    fn pin(&mut self, row: &Row) {
        self.update(|cfg| {
            if cfg.pins.contains(&row.id) {
                cfg.unpin(&row.id);
            } else {
                if let Source::Disk(folder) = row.source {
                    cfg.file_pins.insert(row.path.clone(), folder);
                }
                cfg.pins.push(row.id.clone());
            }
        });
        self.index.sync(&self.cfg);
        self.rebuild(self.results.start, false, false);
    }
    pub(super) fn can_drag(&self, i: usize) -> bool {
        (self.page == Page::Pins || self.home() && i >= self.results.top)
            && i < self.results.rows.len()
    }
    pub(super) fn reorder(&mut self, i: usize, j: usize, after: bool) {
        if i == j || !self.can_drag(i) || !self.can_drag(j) {
            return;
        }
        let a = self.results.rows[i].clone();
        let b = self.results.rows[j].clone();
        self.update(|cfg| cfg.reorder(&a.id, &b.id, after));
        self.rebuild(self.results.start, false, false);
    }
    pub(super) fn context(&mut self, op: Op) {
        if op == Op::Settings {
            self.perform(Op::Theme);
            return;
        }
        let item = match op {
            Op::Row(i) => self.results.rows.get(i),
            Op::Command(id) => self.tool(id),
            _ => None,
        };
        let Some(row) = item.cloned() else { return };
        let mut actions = vec![
            (1, "打开"),
            (
                2,
                if self.cfg.pins.contains(&row.id) {
                    "取消固定"
                } else {
                    "固定到主面板"
                },
            ),
        ];
        if !matches!(row.source, Source::Disk(_)) {
            actions.push((3, "设置别名"));
        }
        if matches!(row.source, Source::Web { .. }) {
            actions.push((4, "编辑网页直达"));
            actions.push((6, "复制网址"));
            actions.push((8, "删除网页直达…"));
        } else if Path::new(&row.path).is_absolute() {
            actions.extend([(5, "打开所在位置"), (6, "复制路径")]);
        }
        if self.cfg.recent.contains(&row.id) {
            actions.push((7, "从最近使用移除"));
        }
        if self.preview.is_some() {
            actions.retain(|(id, _)| matches!(id, 1 | 2 | 7));
        }
        self.ask(interaction::Prompt::Context(row, actions));
    }
    pub(super) fn context_choice(&mut self, row: Row, id: u32) {
        match id {
            1 => self.launch(row),
            2 => self.pin(&row),
            3 => {
                self.perform(Op::Edit(Editor::Alias));
                self.options.alias = Some(row);
                self.perform(Op::ClearForm);
            }
            4 | 8 => {
                if let Some(i) = self.cfg.sites.iter().position(|s| s.key() == row.id) {
                    self.perform(Op::Edit(Editor::Site));
                    self.perform(Op::Manage(i));
                    if id == 8 {
                        self.perform(Op::Remove(i));
                    }
                }
            }
            5 => self.locate(&row),
            6 => self.copy(&row),
            7 => {
                self.update(|cfg| cfg.recent.retain(|s| s != &row.id));
                self.rebuild(self.results.start, false, false);
            }
            _ => {}
        }
    }
    pub(super) fn tool(&self, id: u16) -> Option<&Row> {
        self.index
            .tools
            .iter()
            .find(|item| matches!(item.source,Source::Tool(cmd) if cmd==id))
    }
    pub(super) fn choose_index(&mut self, i: usize) {
        if self.page == Page::Settings || i >= self.count() {
            return;
        }
        if let Some(picker) = self.picker.take() {
            let selected = self.choices[self.results.start + i].clone();
            match picker {
                Picker::Location => self.location = selected,
                Picker::Kind => self.kind = selected,
            }
            self.refresh();
        } else if self.page == Page::History {
            self.query = self.cfg.history[i].clone();
            self.pending_query = true;
            self.page = Page::Main;
            self.scope = Scope::Auto;
            self.clear_filters();
            window::set(self.edits[0], &self.query);
            self.refresh();
        } else if let Some(row) = self.results.rows.get(i).cloned() {
            self.launch(row);
        }
    }
    fn dashboard_arrow(&mut self, down: bool) {
        let mut entries: Vec<_> = self
            .hits
            .iter()
            .filter(|hit| hit.dashboard_entry)
            .map(|hit| hit.op)
            .collect();
        if !down {
            entries.reverse();
        }
        self.dashboard_key = entries
            .iter()
            .position(|&op| Some(op) == self.dashboard_key)
            .and_then(|i| entries.get(i + 1))
            .or_else(|| entries.first())
            .copied();
        self.hover = None;
        self.hour = None;
        self.invalidate();
    }
    pub(super) fn scroll(&mut self, next: bool) {
        if self.display() == Some(Tab::Tools) {
            let end = self.index.tools.len().saturating_sub(1) / 15;
            self.perform(Op::ToolPage(if next {
                (self.tool_page + 1).min(end)
            } else {
                self.tool_page.saturating_sub(1)
            }));
        } else if self.page == Page::Settings {
            self.settings_scroll(next);
        } else {
            self.change_page(next, false);
        }
    }
    pub(super) fn perform(&mut self, op: Op) {
        if self.recovery.applying() {
            return;
        }
        let returning = matches!(
            op,
            Op::Back
                | Op::Recovery(recovery::Action::Leave)
                | Op::Appearance(AppearancePage::Overview)
                | Op::About(AboutPage::Overview)
        ) || op == Op::ToggleHistory && self.page == Page::History
            || op == Op::ToggleExpand && self.expanded.is_some();
        self.track(returning, |s| s.apply(op));
    }
    fn apply(&mut self, op: Op) {
        if self.preview.is_some() && trial::external(op) {
            return self.preview_target("完整设置");
        }
        if matches!(op, Op::PrefixPart(_) | Op::TogglePrefix | Op::ApplyPrefix) {
            self.edit_prefix(op);
            return;
        }
        if self.options.prefix.take().is_some() {
            self.hover = None;
            self.change_generation();
            self.focus();
        }
        if !matches!(op, Op::ConfirmExchange) {
            self.options.held_space = None;
            self.options.recording = None;
            self.options.exchange = None;
        }
        self.notice.clear();
        match op {
            Op::Desk(action) => self.desk_action(action),
            Op::Back => self.escape(),
            Op::Settings => self.enter_settings(Section::Dashboard, 0),
            Op::Theme => {
                self.perform(Op::SelectTheme(space_theme::next(&self.theme).id));
            }
            Op::Google => self.google(),
            Op::Files => self.files(),
            Op::ToggleHistory => {
                if self.page == Page::History {
                    self.page = self.history_from;
                } else {
                    self.history_from = self.page;
                    self.picker = None;
                    self.page = Page::History;
                }
                self.refresh();
            }
            Op::ClearHistory => {
                self.visits.clear();
                self.pending_query = false;
                self.update(|cfg| cfg.history.clear());
                self.refresh();
            }
            Op::DeleteHistory(i) if i < self.cfg.history.len() => {
                if self.cfg.history[i] == self.query {
                    self.pending_query = false;
                }
                self.update(|cfg| {
                    cfg.history.remove(i);
                });
                self.refresh();
                self.results.selected = i.min(self.count().saturating_sub(1));
            }
            Op::ToggleExpand => {
                let flip = self.on_desk();
                self.main_page(self.expanded.is_none().then_some(Tab::Today));
                if flip {
                    self.animate_desk(desk::Event::Page)
                }
            }
            Op::Tab(t) => self.main_page(Some(t)),
            Op::Figure(i) => self.command(if i == 3 {
                catalog::WRITING
            } else {
                view::KEY_VIEW
            }),
            Op::Summary(i) => match self.cfg.summary[i] {
                Metric::Keys | Metric::Typed => self.main_page(Some(Tab::Today)),
                Metric::Writing => self.command(catalog::WRITING),
                Metric::Clicks => self.command(view::KEY_VIEW),
                _ => self.main_page(Some(Tab::Monitor)),
            },
            Op::ToolPage(i) => {
                self.tool_page = i;
                self.hover = None;
                self.dashboard_key = None;
                self.arrange(false);
            }
            Op::Period(all) => {
                self.cumulative = all;
                self.invalidate();
            }
            Op::Refresh => {
                self.fetch(true);
                self.invalidate();
            }
            Op::Command(id) => self.command(id),
            Op::Browse(page) => {
                self.page = page;
                self.refresh();
            }
            Op::Row(i) | Op::Filter(i) => self.choose_index(i),
            Op::Prev | Op::Next => self.scroll(op == Op::Next),
            Op::Retry => self.refresh(),
            Op::Plot => self.command(if self.expanded == Some(Tab::Monitor) {
                view::MONITOR
            } else {
                view::KEY_VIEW
            }),
            Op::Choose(picker) => {
                self.page = Page::Main;
                self.scope = Scope::Files;
                self.picker = (self.picker != Some(picker)).then_some(picker);
                self.choices = match picker {
                    Picker::Location => files::locations(&self.cfg.filters),
                    Picker::Kind => files::kinds(&self.cfg.filters),
                };
                self.refresh();
            }
            Op::QuickType(i) => {
                if let Some(rule) = files::kinds(&self.cfg.filters).get(i) {
                    self.scope = Scope::Files;
                    self.kind = rule.clone();
                    self.picker = None;
                    self.refresh();
                }
            }
            Op::ManageFilter(editor) => self.perform(Op::Edit(editor)),
            Op::ClearFilters => {
                self.clear_filters();
                self.refresh();
            }
            Op::Pin(id) => {
                if let Some(row) = self.tool(id).cloned() {
                    self.pin(&row);
                }
            }
            Op::Backups => self.open_backups(),
            Op::Recovery(action) => self.recovery_action(action),
            Op::OpenConfig => {
                self.dispatch(
                    editor::root().to_string_lossy().into_owned(),
                    false,
                    None,
                    "无法打开个人资料目录",
                );
            }
            other => self.setting(other),
        }
        if !self.issue().is_empty() {
            self.arrange(false);
        }
    }
}

pub(super) enum SpaceSource {
    Native,
    Hook { third: bool },
}

#[derive(Clone, Copy)]
pub(super) struct HeldSpace {
    key: u16,
    chord: u32,
    at: Instant,
    used: bool,
    repeated: bool,
    home: bool,
    down: usize,
}
impl HeldSpace {
    fn tap(self, delay: u32) -> bool {
        self.chord == prefs::SPACE
            && !self.used
            && !self.repeated
            && self.down == crate::popup::down_sequence()
            && self.at.elapsed().as_millis() < delay as u128
    }
}

#[test]
fn releasing_ctrl_first_cannot_convert_the_trial_prefix_to_a_space_tap() {
    let mut s = State::new(0, [0; 5], None);
    s.preview = Some(String::new());
    s.theme = "Desk".into();
    assert!(s.native_pick(VK_SPACE, true, 2, false));
    assert!(!s.native_pick(
        windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_LCONTROL,
        false,
        0,
        false
    ));
    let held = s.native_space.unwrap();
    assert_eq!(held.chord, s.number_masks()[1]);
    assert!(!held.tap(u32::MAX));
    assert!(s.native_pick(VK_SPACE, false, 0, false));
    assert!(s.native_space.is_none());
    assert!(s.native_pick(VK_SPACE, true, 0, false));
    assert!(s.native_space.unwrap().tap(u32::MAX));
    assert!(s.native_pick(VK_ESCAPE, true, 0, false));
    assert!(!s.native_space.unwrap().tap(u32::MAX));
    assert!(s.native_pick(VK_SPACE, false, 0, false));
}

#[test]
fn space_confirmation_only_on_an_empty_quick_grid() {
    let mut s = State::new(0, [0; 5], None);
    assert_eq!(s.quick_selection(), None);
    s.results.rows = catalog::tools(false);
    assert_eq!(s.quick_selection(), Some(Op::Row(0)));
    s.results.selected = 1;
    assert_eq!(s.quick_selection(), Some(Op::Row(1)));
    s.results.selected = s.results.rows.len() - 1;
    assert_eq!(s.quick_selection(), Some(Op::Row(s.results.rows.len() - 1)));
    s.results.selected = s.results.rows.len();
    assert_eq!(s.quick_selection(), None);
    s.results.selected = 0;
    for query in [" ", "\t", "  日", "A", ">"] {
        s.query = query.into();
        assert_eq!(s.quick_selection(), None);
    }
    s.query.clear();
    for scope in [Scope::Google, Scope::Files] {
        s.scope = scope;
        assert_eq!(s.quick_selection(), None);
    }
    s.scope = Scope::Apps;
    assert_eq!(s.quick_selection(), Some(Op::Row(0)));
    s.picker = Some(Picker::Kind);
    assert_eq!(s.quick_selection(), None);
    s.picker = None;
    s.expanded = Some(Tab::Today);
    assert_eq!(s.quick_selection(), None);
    s.expanded = None;
    for page in [
        Page::Settings,
        Page::History,
        Page::Recent,
        Page::Pins,
        Page::All,
    ] {
        s.page = page;
        assert_eq!(s.quick_selection(), None);
    }
}

impl State {
    pub(super) fn home_space(&self) -> bool {
        self.quick() && !self.decorating() && self.picker.is_none()
    }

    pub(super) fn ime_owns_space(&self) -> bool {
        self.composing
            || (!cfg!(test)
                && !space_storage::isolated_station()
                && (crate::popup::has_ime_composition(self.h)
                    || crate::native::is_composing(self.h)))
    }

    pub(super) fn quick_selection(&self) -> Option<Op> {
        if self.on_desk()
            && self
                .desk
                .opened
                .is_some_and(|g| self.desk_rows(g).is_empty())
        {
            return Some(Op::Browse(Page::All));
        }
        (self.home_space() && self.results.selected < self.results.rows.len())
            .then_some(Op::Row(self.results.selected))
    }

    // Just like Enter, use the keyboard selection, never the pointer hover.
    // Read the actual EDIT as well: its change notification may still be queued.
    pub(super) fn confirm_space(&mut self, source: SpaceSource) {
        let Some(op) = self.quick_selection() else {
            return;
        };
        if self.interaction_busy()
            || !self.visible
            || unsafe { GetFocus() != self.edits[0] || GetWindowTextLengthW(self.edits[0]) != 0 }
        {
            return;
        }
        // An external candidate window can precede WM_IME_STARTCOMPOSITION.
        // Preserve the normal space/third-candidate output only for that IME.
        if self.ime_owns_space() {
            let SpaceSource::Hook { third } = source else {
                return;
            };
            if self.preview.is_none() && !disabled() && unsafe { GetForegroundWindow() } == self.h {
                if let Err(error) = space_keys::output::chord(if third { "3" } else { "Space" }) {
                    self.error(&error);
                }
            }
            return;
        }
        self.perform(op);
    }

    // A bare space reaching the empty home edit belongs to the panel even
    // when the global hook is enabled. Only the owner of a down may confirm.
    fn native_pick(&mut self, vk: u16, down: bool, mods: u32, repeat: bool) -> bool {
        let masks = self.number_masks();
        // A standalone preview has no keyboard hook. Use physical key events
        // only while its own search box has focus, including Ctrl + Space.
        let preview = self.preview.is_some();
        let chord = if preview {
            prefs::SPACE | mods
        } else {
            prefs::SPACE
        };
        if let Some(held) = self.native_space {
            // Keep the original chord until its prefix is released. In
            // particular Ctrl-up can precede Space-up in the trial.
            if vk == held.key {
                if down {
                    self.native_space = Some(HeldSpace {
                        repeated: true,
                        ..held
                    });
                } else {
                    self.native_space = None;
                    self.layer(None);
                    if held.tap(self.cfg.number_delay) {
                        if held.home {
                            if mods == 0
                                && (space_storage::isolated_station()
                                    || unsafe { GetForegroundWindow() } == self.h)
                            {
                                self.confirm_space(SpaceSource::Native);
                            }
                        } else {
                            self.insert_space();
                        }
                    }
                }
                return true;
            }
            if let (Some(pos), Some(group)) =
                (keys::digit(vk), masks.iter().position(|&m| m == held.chord))
            {
                if down && !repeat && !held.used && held.down == crate::popup::down_sequence() {
                    self.native_space = Some(HeldSpace { used: true, ..held });
                    self.choose_number(group, pos);
                }
                return true;
            }
            if down {
                self.layer(None);
                if vk == VK_ESCAPE {
                    self.native_space = Some(HeldSpace { used: true, ..held });
                    return true;
                }
                self.native_space = None;
                if held.tap(self.cfg.number_delay) && !held.home {
                    self.insert_space();
                }
            }
        } else if (vk == VK_SPACE || vk == VK_F13 && MODEL.with(|m| m.borrow().modes.split)) && down
        {
            let home = self.home_space()
                && self.visible
                && unsafe {
                    GetFocus() == self.edits[0] && GetWindowTextLengthW(self.edits[0]) == 0
                };
            if !(mods == 0 && (home || preview || disabled()) || preview && masks.contains(&chord))
            {
                return false;
            }
            let group = masks.iter().position(|&m| m == chord);
            if self.ime_owns_space() {
                return false;
            }
            if repeat {
                // Focus can arrive midway through a physical hold.
                return home;
            }
            if group.is_some() || home {
                self.native_space = Some(HeldSpace {
                    key: vk,
                    chord,
                    at: Instant::now(),
                    used: false,
                    repeated: false,
                    home,
                    down: crate::popup::down_sequence(),
                });
                self.layer(group);
                return true;
            }
        }
        false
    }
    fn insert_space(&mut self) {
        unsafe {
            SendMessageW(self.edits[0], EM_REPLACESEL, 1, wide(" ").as_ptr() as _);
        }
        self.input_after_paste();
    }

    fn cycle(&mut self, next: bool) {
        let n = self.count();
        if n != 0 {
            self.results.selected = (self.results.selected + if next { 1 } else { n - 1 }) % n;
            self.desk_follow_selection();
        }
        self.invalidate();
    }
    fn input_after_paste(&mut self) {
        self.input(self.edits[0]);
    }
    pub(super) fn key(&mut self, vk: u16, down: bool, repeat: bool) -> bool {
        if self.decorating() {
            return down && self.desk_key(vk, repeat);
        }
        if self.composing || vk == VK_PROCESSKEY {
            return false;
        }
        let mods = modifiers();
        if down {
            self.dismiss_tip();
        }
        if self.page == Page::Settings {
            if self.options.prefix.is_some() && unsafe { GetFocus() } == self.h {
                return self.prefix_key(vk, mods, down, repeat);
            }
            if self.options.recording.is_some() && matches!(vk,16..=18|160..=165) {
                self.invalidate();
            }
            if !down && vk == VK_SPACE {
                if let (Some(id), Some(mask)) =
                    (self.options.recording, self.options.held_space.take())
                {
                    if unsafe { GetFocus() } == self.h && !self.finding() {
                        self.assign_function(id, prefs::key(mask, 32));
                    }
                    return true;
                }
            }
            return down && self.settings_key(vk, mods, repeat);
        }
        if self.native_pick(vk, down, mods, repeat) {
            return true;
        }
        let masks = self.number_masks();
        if matches!(vk,16..=18|160..=165)
            && masks.iter().any(|&m| m != 0 && m < prefs::SPACE)
            && !self
                .layer_slot()
                .is_some_and(|g| masks[g] & prefs::SPACE != 0)
        {
            // The hook owns Space prefixes. An ordinary Ctrl/Shift event
            // may arrive after its notification and must not overwrite it.
            self.layer(masks.iter().position(|&m| m != 0 && m == mods));
        }
        if !down {
            return false;
        }
        if mods != 0 {
            if let (Some(pos), Some(group)) =
                (keys::digit(vk), masks.iter().position(|&m| m == mods))
            {
                if !repeat {
                    self.choose_number(group, pos);
                }
                return true;
            }
        }
        if vk == VK_ESCAPE && self.layer_slot().is_some() {
            self.layer(None);
            return true;
        }
        if !matches!(vk,16..=18|160..=165) {
            self.layer(None);
        }
        self.local_key(prefs::key(mods, u32::from(vk)), repeat)
    }
    pub(super) fn local_key(&mut self, shortcut: Shortcut, repeat: bool) -> bool {
        let vk = shortcut.key_code as u16;
        let mods = shortcut.mods;
        let binding = hotkey::LOCAL
            .into_iter()
            .find(|&id| self.key_for(id) == shortcut);
        let op = match binding {
            _ if vk == VK_TAB && mods == 0 && self.picker.is_some() => {
                Op::Choose(if self.picker == Some(Picker::Kind) {
                    Picker::Location
                } else {
                    Picker::Kind
                })
            }
            Some(hotkey::WEB) => Op::Google,
            Some(hotkey::LOCATION) => Op::Choose(Picker::Location),
            Some(hotkey::KIND) => Op::Choose(Picker::Kind),
            Some(hotkey::RESET_FILTER) => Op::ClearFilters,
            Some(hotkey::OPTIONS) => Op::Settings,
            Some(hotkey::HISTORY) => Op::ToggleHistory,
            Some(hotkey::FILES) => Op::Files,
            Some(hotkey::OVERVIEW) if self.home() => Op::ToggleExpand,
            Some(id @ (hotkey::PREV | hotkey::NEXT))
                if self.display().is_none() && self.picker.is_none() =>
            {
                self.cycle(id == hotkey::NEXT);
                return true;
            }
            Some(hotkey::OPEN) if self.page == Page::Main && self.scope == Scope::Google => {
                if self.term().trim().is_empty() {
                    return true;
                }
                Op::Google
            }
            Some(hotkey::OPEN) if self.display().is_some() => {
                let Some(op) = self.dashboard_key.filter(|op| {
                    self.hits
                        .iter()
                        .any(|hit| hit.dashboard_entry && hit.op == *op)
                }) else {
                    return true;
                };
                op
            }
            Some(hotkey::OPEN) if self.on_desk() => {
                let Some(op) = self.quick_selection() else {
                    return true;
                };
                op
            }
            Some(hotkey::OPEN) => Op::Row(self.results.selected),
            Some(id @ (hotkey::LOCATE | hotkey::COPY_PATH))
                if self.file_mode && self.picker.is_none() =>
            {
                if shortcut == prefs::key(2, 67) && window::selection(self.edits[0]) {
                    return false;
                }
                if !repeat {
                    if let Some(row) = self.results.rows.get(self.results.selected).cloned() {
                        if id == hotkey::LOCATE {
                            self.locate(&row);
                        } else {
                            self.copy(&row);
                        }
                    }
                }
                return true;
            }
            _ => match (mods, vk) {
                (2, VK_A) => {
                    unsafe {
                        SendMessageW(
                            self.edits[0],
                            windows_sys::Win32::UI::Controls::EM_SETSEL,
                            0,
                            -1,
                        );
                    }
                    return true;
                }
                (0, VK_ESCAPE) => Op::Back,
                (0, VK_DELETE) if self.page == Page::History => {
                    Op::DeleteHistory(self.results.selected)
                }
                (0, VK_NEXT | VK_PRIOR) => {
                    self.scroll(vk == VK_NEXT);
                    return true;
                }
                (0, VK_UP | VK_DOWN) => {
                    if self.display().is_some() {
                        self.dashboard_arrow(vk == VK_DOWN);
                    } else {
                        self.arrow(vk == VK_DOWN);
                    }
                    return true;
                }
                (0, VK_RIGHT | VK_LEFT) if self.display().is_some() => {
                    let tabs = [Tab::Today, Tab::Monitor, Tab::Tools];
                    let i = tabs
                        .iter()
                        .position(|&t| self.expanded == Some(t))
                        .unwrap_or(0);
                    Op::Tab(tabs[(i + if vk == VK_RIGHT { 1 } else { 2 }) % tabs.len()])
                }
                (0, VK_RIGHT | VK_LEFT) if self.home() => {
                    self.results.selected = if vk == VK_LEFT {
                        self.results.selected.saturating_sub(1)
                    } else {
                        (self.results.selected + 1).min(self.count().saturating_sub(1))
                    };
                    self.desk_follow_selection();
                    self.invalidate();
                    return true;
                }
                _ => return false,
            },
        };
        if !repeat {
            self.perform(op);
        }
        true
    }
}
