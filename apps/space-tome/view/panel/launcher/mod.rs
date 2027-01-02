//! One host-owned popup for quick launch, dashboard and settings. It lives on
//! Frame's STA. The existing tray, input engine and service own their actions.
use space_storage::protection::{
    Capacity, Cleanup, CleanupKind, Policy as BackupPolicy, Scope as BackupScope,
    CLEANUP_IDLE_SECONDS, PERSONAL_MINUTES, STATS_DAYS, STATS_MINUTES,
};
mod actions;
mod catalog;
mod content;
mod desk;
mod draw;
pub(super) use draw::Palette;
mod feedback;
mod files;
#[cfg(test)]
mod fixture;
mod geometry;
mod glass;
mod home;
#[cfg(test)]
pub(crate) use fixture::{
    exercise, fixture_controls, fixture_escape, fixture_scale, prepare_fixture,
};
mod interaction;
mod keys;
mod navigation;
pub(super) use navigation::{buttons, native_moved, NetworkTrail};
mod prefs;
mod recovery;
mod resume;
mod settings;
mod shortcuts;
mod sites;
mod trial;
pub(crate) use shortcuts::{file_bindings, refresh_bindings};
mod window;
pub(crate) use keys::{control, Keys};
pub use window::external_settings;
pub(super) use window::{create, Launcher};
pub(crate) use window::{
    data_settings, editor_done, filter, hwnd, invalidate, network_settings, open, open_module,
    preview, preview_changed, recovery_result, shortcut_busy, shown, toggle_pin, tray,
};

use super::*;
use crate::service;
use crate::shortcuts as hotkey;
use catalog::{Item, Row, Source};
use prefs::{Config, Metric, Revision, Rule, Shortcut};
use space_platform::window::FileIcon;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Shell::*;

// The binding refresh can arrange the old controls before the host
// accepts and publishes the new modes. Recompute from the same layout
// immediately, even when a covered window receives no paint message.
pub(crate) fn sync_keyboard_targets() {
    window::use_state(|s| {
        if s.visible {
            s.hits = s.render(0);
        }
    });
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Page {
    Main,
    All,
    Pins,
    Recent,
    History,
    Settings,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scope {
    Auto,
    Apps,
    Files,
    Google,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Picker {
    Location,
    Kind,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Tab {
    Today,
    Monitor,
    Tools,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Section {
    Dashboard,
    Appearance,
    Search,
    Keys,
    Control,
    Input,
    Sound,
    Notes,
    Snippets,
    Layout,
    Monitor,
    Data,
    About,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Editor {
    None,
    Home,
    Site,
    Folder,
    Type,
    Filters,
    Apps,
    Alias,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Slots {
    Summary,
    Tools,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SearchLimit {
    Apps,
    Files,
    History,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AboutPage {
    Overview,
    Credits,
    Diagnostics(usize),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Op {
    Desk(desk::Action),
    Keyboard,
    Function(u8),
    ResetFunction(u8),
    ResetFunctions,
    ResetGroup,
    FilterKeys(KeyFilter),
    GoKey(KeyLine),
    NumberDelay(i32),
    ResumeFor(u32),
    PrefixPart(u32),
    TogglePrefix,
    ApplyPrefix,
    ConfirmExchange,
    CancelFunction,
    Back,
    Close,
    Settings,
    Theme,
    Google,
    Files,
    ToggleHistory,
    ClearHistory,
    DeleteHistory(usize),
    ToggleExpand,
    Tab(Tab),
    ToolPage(usize),
    Summary(usize),
    Figure(usize),
    Period(bool),
    Slot(Slots, usize),
    ToggleMetric(usize),
    Columns(bool, i32),
    PinRows(usize),
    ResetHome,
    ResetDashboard,
    Refresh,
    Command(u16),
    Browse(Page),
    Row(usize),
    Prev,
    Next,
    Retry,
    Choose(Picker),
    Filter(usize),
    QuickType(usize),
    ManageFilter(Editor),
    ClearFilters,
    Section(Section),
    Edit(Editor),
    Step(SearchLimit, i32),
    SelectTheme(&'static str),
    Motion(space_theme::Motion),
    Appearance(AppearancePage),
    ModulePage(usize),
    ThemePage(usize),
    ClearThemeSearch,
    FollowTheme(space_theme::Module, bool),
    PinTheme(space_theme::Module, &'static str),
    PaperMode(space_theme::Module, Option<space_theme::Scope>),
    ResetAppearance(space_theme::Module),
    MonitorSettings(usize),
    ToggleSummary,
    ToggleRecent,
    TogglePins,
    Readout,
    KeyScope(KeyGroup),
    OpenConfig,
    Backups,
    Recovery(recovery::Action),
    About(AboutPage),
    LicenseFolder,
    BudgetUnlimited(usize),
    Budget(usize, Capacity, bool),
    BudgetDefault,
    BudgetCancel,
    BudgetApply,
    Reindex,
    Add(bool),
    Manage(usize),
    Remove(usize),
    Up(usize),
    Down(usize),
    SiteFilter(Option<usize>),
    SiteMenu(sites::Menu),
    Commit,
    ClearForm,
    Pin(u16),
    SettingHit(usize),
    Plot,
}
#[derive(Clone)]
struct Hit {
    area: Box2,
    op: Op,
    dashboard_entry: bool,
    icon: bool,
}
struct Index {
    fixed: bool,
    apps: Vec<Row>,
    tools: Vec<Row>,
    sites: Vec<Row>,
    tags: Vec<Row>,
    tag_index: Vec<space_core::snippets::Tag>,
    clip_index_seen: bool,
    tag_badges: std::collections::BTreeMap<u32, space_core::snippets::Badge>,
    lookup: HashMap<String, Row>,
    pending: Option<Receiver<Vec<Row>>>,
    scanned: Option<Instant>,
}
type IconKey = (String, i32);
struct Icons {
    images: HashMap<IconKey, Option<FileIcon>>,
    queue: Option<mpsc::SyncSender<IconKey>>,
    reply: Receiver<(IconKey, Option<FileIcon>)>,
}
struct Results {
    rows: Vec<Row>,
    total: usize,
    start: usize,
    selected: usize,
    top: usize,
    empty: String,
    failed: bool,
    last: bool,
    restore: Option<resume::Position>,
    dispatched: bool,
}
impl Results {
    fn new() -> Self {
        Self {
            rows: vec![],
            total: 0,
            start: 0,
            selected: 0,
            top: 0,
            empty: String::new(),
            failed: false,
            last: false,
            restore: None,
            dispatched: false,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyGroup {
    Panel,
    Global,
    Windows,
}
impl KeyGroup {
    const ALL: [Self; 3] = [Self::Panel, Self::Global, Self::Windows];
    fn label(self) -> &'static str {
        match self {
            Self::Panel => "主面板",
            Self::Global => "全局",
            Self::Windows => "窗口与模块",
        }
    }
    fn ids(self) -> &'static [u8] {
        use hotkey::*;
        match self {
            Self::Panel => &[
                RECENT,
                FIXED,
                RESULTS,
                NEXT,
                PREV,
                OPEN,
                OVERVIEW,
                FILES,
                WEB,
                HISTORY,
                OPTIONS,
                LOCATION,
                KIND,
                RESET_FILTER,
                LOCATE,
                COPY_PATH,
            ],
            Self::Global => &[0, 54, 3, 40, 50, 51, 42, 41, 52, 53, 55, 47, 43],
            Self::Windows => &[PIN],
        }
    }
    fn for_action(id: u8) -> Self {
        Self::ALL
            .into_iter()
            .find(|g| g.ids().contains(&id))
            .unwrap_or(Self::Panel)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum KeyFilter {
    All,
    Modified,
    Empty,
    Conflict,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum KeyLine {
    Action(u8),
    Delay,
}
impl KeyLine {
    fn title(self) -> &'static str {
        use hotkey::*;
        match self {
            Self::Delay | Self::Action(RECENT | FIXED | RESULTS) => "数字直选",
            Self::Action(NEXT | PREV | OPEN | OVERVIEW) => "浏览与打开",
            Self::Action(WEB | FILES | HISTORY | OPTIONS) => "搜索与筛选",
            Self::Action(LOCATION | KIND | RESET_FILTER | LOCATE | COPY_PATH) => "文件操作",
            Self::Action(PIN) => "通用操作",
            Self::Action(0 | 54 | 3) => "基础操作",
            Self::Action(43 | 47) => "键控模式",
            Self::Action(_) => "调用模块",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AppearancePage {
    Overview,
    Typography,
    Choose(space_theme::Module),
}

const MODULES_PER_PAGE: usize = 8;
const THEMES_PER_PAGE: usize = 4;
#[derive(Clone)]
struct Options {
    about: AboutPage,
    requests: Vec<crate::activation::Entry>,
    backups: Option<Result<BackupPolicy, ()>>,
    recovery: Option<BackupScope>,
    budget: Option<[Cleanup; 2]>,
    appearance: AppearancePage,
    #[cfg(test)]
    sample_catalog: Vec<space_theme::Theme>,
    module_page: usize,
    section: Section,
    editor: Editor,
    direct: bool,
    at: Option<usize>,
    confirm: Option<usize>,
    site_folder: Option<String>,
    offset: usize,
    find: String,
    find_selected: usize,
    key_group: KeyGroup,
    key_filter: KeyFilter,
    key_offset: usize,
    highlight: Option<KeyLine>,
    held_space: Option<u32>,
    recording: Option<u8>,
    prefix: Option<shortcuts::PrefixDraft>,
    exchange: Option<shortcuts::Prompt>,
    alias: Option<Row>,
}
impl Options {
    fn themes(&self) -> impl Iterator<Item = &space_theme::Theme> {
        let catalog = space_theme::THEMES;
        #[cfg(test)]
        let catalog = if self.sample_catalog.is_empty() {
            catalog
        } else {
            &self.sample_catalog
        };
        space_theme::search_in(catalog, &self.find)
    }
    fn new() -> Self {
        Self {
            about: AboutPage::Overview,
            requests: Vec::new(),
            backups: None,
            recovery: None,
            budget: None,
            appearance: AppearancePage::Overview,
            #[cfg(test)]
            sample_catalog: Vec::new(),
            module_page: 0,
            section: Section::Dashboard,
            editor: Editor::None,
            direct: false,
            at: None,
            confirm: None,
            site_folder: None,
            offset: 0,
            find: String::new(),
            find_selected: 0,
            key_group: KeyGroup::Panel,
            key_filter: KeyFilter::All,
            key_offset: 0,
            highlight: None,
            held_space: None,
            recording: None,
            prefix: None,
            exchange: None,
            alias: None,
        }
    }
}
#[derive(Default)]
struct Stats {
    day: String,
    monitor: Option<Box<service::overview::Traffic>>,
    live: Option<space_monitor_core::config::Snapshot>,
    last_input: Option<Instant>,
    last_net: Option<Instant>,
    last_live: Option<Instant>,
    dashboard_requested: bool,
    traffic: Option<Receiver<Box<service::overview::Traffic>>>,
    readings: Option<Receiver<space_monitor_core::config::Reply>>,
    net_error: bool,
    live_error: bool,
}
enum Origin {
    Panel {
        page: Page,
        picker: Option<Picker>,
        position: resume::Position,
    },
    Network(Box<network::ReturnView>),
    External,
}
type FindReturn = (Options, usize, [String; 3]);
struct State {
    h: HWND,
    visits: space_platform::navigation::History<navigation::Visit>,
    navigating: bool,
    form_revision: usize,
    edits: [HWND; 5],
    glass: glass::Glass,
    buffer: buffer::Buffer,
    fonts: Vec<Object>,
    edit_heights: [i32; 2],
    brushes: Vec<Object>,
    style_key: (i32, String),
    path: PathBuf,
    cfg: Config,
    theme: String,
    appearance: space_storage::theme::Source,
    revision: Revision,
    hotkey: i32,
    bindings: crate::shortcuts::Bindings,
    notice: String,
    preview: Option<String>,
    page: Page,
    expanded: Option<Tab>,
    history_from: Page,
    options: Options,
    recovery: recovery::Browser,
    scope: Scope,
    query: String,
    pending_query: bool,
    query_queued: bool,
    picker: Option<Picker>,
    choices: Vec<Rule>,
    location: Rule,
    kind: Rule,
    file_mode: bool,
    client: Option<files::Client>,
    index: Index,
    results: Results,
    icons: Icons,
    stats: Stats,
    service: Option<service::Commands>,
    cumulative: bool,
    tool_page: usize,
    dashboard_key: Option<Op>,
    hour: Option<usize>,
    visible: bool,
    pinned: bool,
    previous: HWND,
    blurred: Option<Instant>,
    closed: Option<resume::Closed>,
    origin: Origin,
    find_return: Option<FindReturn>,
    native_page: Option<(editor::Page, usize)>,
    monitor_tab: usize,
    readout: editor::Readout,
    modal: bool,
    prompt: Option<interaction::Prompt>,
    close_after_modal: bool,
    launches: Vec<interaction::Launch>,
    composing: bool,
    hits: Vec<Hit>,
    hover: Option<Op>,
    down: Option<(Op, i32, i32)>,
    drag: bool,
    drop_at: Option<(usize, bool)>,
    scale: f64,
    dimensions: (i32, i32),
    generation: usize,
    feedback: feedback::Feedback,
    desk: desk::Scene,
    desk_draft: Option<desk::Arrangement>,
    native_space: Option<actions::HeldSpace>,
}

const RELOAD_CONFIG: &str = "面板配置已变化或无法读取，原文件已保留。请检查后从托盘重新加载。";

impl State {
    fn new(h: HWND, edits: [HWND; 5], service: Option<service::Commands>) -> Self {
        let path = editor::root().join("Config/SpaceKeys/launcher.json");
        let cfg = if cfg!(test) {
            Ok((Config::default(), Revision::Known(None)))
        } else {
            shortcuts::load(&path)
        };
        let (mut cfg, revision) =
            cfg.unwrap_or_else(|_| (Config::default(), Revision::Blocked(RELOAD_CONFIG.into())));
        let appearance =
            space_storage::theme::Source::open(&editor::root(), if cfg!(test) { 0 } else { h });
        let theme = appearance.settings().theme.clone();
        crate::view::appearance::install(appearance.settings());
        let index = Index::new(&cfg);
        if cfg.featured.iter().any(|id| {
            !catalog::ALL
                .iter()
                .any(|t| id.strip_prefix("spacetome:") == Some(t.slug))
        }) {
            cfg.featured = Config::default().featured;
        }
        Self {
            h,
            visits: Default::default(),
            navigating: false,
            form_revision: 0,
            edits,
            glass: glass::Glass::default(),
            buffer: buffer::Buffer::default(),
            desk: desk::Scene::default(),
            desk_draft: None,
            fonts: vec![],
            edit_heights: [0; 2],
            brushes: vec![],
            style_key: (0, String::new()),
            path,
            theme,
            appearance,
            cfg,
            revision,
            hotkey: 0,
            bindings: Default::default(),
            notice: String::new(),
            preview: None,
            page: Page::Main,
            expanded: None,
            history_from: Page::Main,
            options: Options::new(),
            recovery: recovery::Browser::default(),
            scope: Scope::Auto,
            query: String::new(),
            pending_query: false,
            query_queued: false,
            picker: None,
            choices: vec![],
            location: Rule::new("全部磁盘", ""),
            kind: Rule::new("全部", ""),
            file_mode: false,
            client: None,
            index,
            results: Results::new(),
            icons: Icons::new(h),
            stats: Stats::default(),
            service,
            cumulative: false,
            tool_page: 0,
            dashboard_key: None,
            hour: None,
            visible: false,
            pinned: false,
            previous: 0,
            blurred: None,
            closed: None,
            origin: Origin::External,
            find_return: None,
            native_page: None,
            monitor_tab: 0,
            readout: editor::Readout::default(),
            modal: false,
            prompt: None,
            close_after_modal: false,
            launches: Vec::new(),
            composing: false,
            hits: vec![],
            hover: None,
            down: None,
            drag: false,
            drop_at: None,
            scale: 1.0,
            dimensions: (0, 0),
            generation: 1,
            feedback: Default::default(),
            native_space: None,
        }
    }
    fn home(&self) -> bool {
        self.page == Page::Main
            && self.query.is_empty()
            && matches!(self.scope, Scope::Auto | Scope::Apps)
    }
    fn search(&self) -> bool {
        self.page == Page::Main && !self.home()
    }
    fn display(&self) -> Option<Tab> {
        if self.home() {
            self.expanded
        } else {
            None
        }
    }
    fn limit(&self) -> usize {
        match self.page {
            Page::History => self.cfg.history_rows,
            Page::All | Page::Pins | Page::Recent => 10,
            _ if self.picker.is_some() => 10,
            _ if self.file_mode => self.cfg.file_rows,
            _ => self.cfg.app_rows,
        }
    }
    fn issue(&self) -> &str {
        if !self.notice.is_empty() {
            &self.notice
        } else if let Some(reason) = self.revision.block_reason() {
            reason
        } else if self.hotkey == 0 {
            "主面板唤出键已被占用，请在「快捷键」中更换组合"
        } else {
            self.preview.as_deref().unwrap_or_default()
        }
    }
    fn typography(&self) -> Style {
        if self
            .native_target()
            .is_some_and(|(p, _)| p == editor::Page::Appearance)
        {
            if let Some(draft) = editor::preview() {
                return draft;
            }
        }
        style()
    }
    fn persist(&mut self) -> bool {
        let saved = self.revision.save(&self.path, &self.cfg).is_ok();
        self.publish_config_state();
        if !saved {
            self.notice = self
                .revision
                .block_reason()
                .unwrap_or("面板设置未保存，请检查配置文件和目录权限")
                .into();
        }
        saved
    }
    fn update(&mut self, f: impl FnOnce(&mut Config)) -> bool {
        let before = self.cfg.clone();
        f(&mut self.cfg);
        if !self.persist() {
            self.cfg = before;
            return false;
        }
        if before.sites != self.cfg.sites
            || before.filters != self.cfg.filters
            || before.aliases != self.cfg.aliases
        {
            self.form_revision = self.form_revision.wrapping_add(1);
        }
        true
    }
    fn invalidate(&self) {
        frame::invalidate(self.h);
    }
    fn change_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1).max(1);
        self.native_space = None;
        self.layer(None);
        self.dismiss_tip();
        self.publish_focus();
    }
    fn publish_focus(&self) {
        let editing = self.visible
            && !self.modal
            && self.page == Page::Settings
            && unsafe { GetFocus() } == self.h;
        keys::recording(editing && self.options.recording.is_some());
        keys::prefix_editor(if editing && self.options.prefix.is_some() {
            self.generation
        } else {
            0
        });
        let focused = self.visible
            && !self.modal
            && self.page != Page::Settings
            && unsafe { GetFocus() } == self.edits[0];
        if focused {
            keys::numbers(
                self.number_masks(),
                self.cfg.number_delay,
                self.quick_selection().is_some(),
            );
        }
        keys::editor(if !focused {
            0
        } else if self.composing {
            keys::IME
        } else {
            self.generation
        });
    }
}
